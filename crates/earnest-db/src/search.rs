//! Index de recherche : FTS par trigrammes + scoring BM25, et index vectoriel
//! cosinus f32. Les index sont **en mémoire** et reconstruits à `open()` en
//! balayant les catalogues `meta:tables` / `meta:cat:<table>` (le moteur WAL
//! n'expose aucune itération de clés).

use crate::doc::{DocError, tables};
use crate::value::{valid_ident, RecordId, Value};
use kv_wal_engine::Engine;
use std::collections::BTreeMap;
use std::fmt;

/// Une occurrence de recherche plein texte.
#[derive(Debug, Clone, PartialEq)]
pub struct FtsHit {
    /// Document trouvé.
    pub doc: RecordId,
    /// Score BM25 (plus grand = meilleur).
    pub score: f64,
}

/// Une occurrence vectorielle.
#[derive(Debug, Clone, PartialEq)]
pub struct VecHit {
    /// Document trouvé.
    pub doc: RecordId,
    /// Similarité cosinus [-1, 1].
    pub score: f32,
}

/// Erreurs de recherche.
#[derive(Debug)]
pub enum SearchError {
    /// Erreur document/moteur.
    Doc(DocError),
    /// Identifiant invalide.
    InvalidId(String),
}

impl fmt::Display for SearchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Doc(err) => write!(f, "{err}"),
            Self::InvalidId(reason) => write!(f, "invalid id: {reason}"),
        }
    }
}

impl std::error::Error for SearchError {}

impl From<DocError> for SearchError {
    fn from(err: DocError) -> Self {
        Self::Doc(err)
    }
}

/// Tokenisation : minuscules, découpage sur tout ce qui n'est pas alphanumérique.
pub fn tokenize(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Extrait les trigrammes caractères d'un texte (avec bornes de chaîne).
fn trigrams_of(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() < 3 {
        if chars.is_empty() {
            return Vec::new();
        }
        return vec![chars.iter().collect::<String>()];
    }
    chars
        .windows(3)
        .map(|window| window.iter().collect::<String>())
        .collect()
}

/// Index FTS trigrammes + BM25.
#[derive(Debug, Default)]
pub struct FtsIndex {
    /// trigramme -> document -> nombre d'occurrences.
    postings: BTreeMap<String, BTreeMap<RecordId, usize>>,
    /// document -> longueur (nb de trigrammes).
    lengths: BTreeMap<RecordId, usize>,
}

/// Index vectoriel cosinus.
#[derive(Debug, Default)]
pub struct VecIndex {
    /// document -> vecteur normalisé f32.
    vectors: BTreeMap<RecordId, Vec<f32>>,
}

/// Texte indexable d'un document : union de toutes ses chaînes.
pub(crate) fn document_text(doc: &Value) -> String {
    let mut out = String::new();
    collect_strings(doc, &mut out);
    out
}

fn collect_strings(value: &Value, out: &mut String) {
    match value {
        Value::Str(s) => {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(s);
        }
        Value::Bytes(b) => {
            if let Ok(s) = std::str::from_utf8(b) {
                if !out.is_empty() {
                    out.push(' ');
                }
                out.push_str(s);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_strings(item, out);
            }
        }
        Value::Object(map) => {
            for (key, value) in map {
                out.push_str(key);
                out.push(' ');
                collect_strings(value, out);
            }
        }
        _ => {}
    }
}

pub(crate) fn extract_vector(doc: &Value, field: &str) -> Option<Vec<f32>> {
    let value = doc.get(field)?;
    let items = value.as_array()?;
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        if let Some(n) = item.as_f64() {
            out.push(n as f32);
        } else {
            return None;
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() {
        return 0.0;
    }
    let mut dot = 0.0f32;
    let mut na = 0.0f32;
    let mut nb = 0.0f32;
    for (x, y) in a.iter().zip(b) {
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        dot / (na.sqrt() * nb.sqrt())
    }
}

/// BM25 : somme des idf de chaque trigramme requis, pondéré par saturation.
fn bm25(index: &FtsIndex, doc: &RecordId, query: &str) -> f64 {
    let Some(length) = index.lengths.get(doc).copied() else {
        return 0.0;
    };
    let n = index.lengths.len() as f64;
    let avgdl = if index.lengths.is_empty() {
        1.0
    } else {
        index.lengths.values().sum::<usize>() as f64 / n
    };
    const K1: f64 = 1.2;
    const B: f64 = 0.75;
    let mut score = 0.0;
    for trigram in trigrams_of(query) {
        let Some(posterior) = index.postings.get(&trigram) else {
            continue;
        };
        let df = posterior.len() as f64;
        let tf = posterior.get(doc).copied().unwrap_or(0) as f64;
        if tf == 0.0 {
            continue;
        }
        let idf = ((n - df + 0.5) / (df + 0.5)).max(0.0).ln() + 1.0;
        score += idf * (tf * (K1 + 1.0)) / (tf + K1 * (1.0 - B + B * length as f64 / avgdl));
    }
    score
}

impl FtsIndex {
    /// Reconstruit l'index complet en balayant toutes les tables.
    pub fn rebuild(engine: &Engine) -> Result<Self, DocError> {
        let mut index = Self::default();
        for table in tables(engine)? {
            if !valid_ident(&table) {
                continue;
            }
            for doc in crate::doc::scan_table(engine, &table)? {
                index.index_document(&doc.id, &document_text(&doc.to_value()));
            }
        }
        Ok(index)
    }

    /// Ajoute un document à l'index.
    pub fn index_document(&mut self, doc: &RecordId, text: &str) {
        for trigram in trigrams_of(text) {
            *self.postings.entry(trigram).or_default().entry(doc.clone()).or_insert(0) += 1;
        }
        self.lengths.insert(doc.clone(), trigrams_of(text).len());
    }

    /// Retire un document de l'index.
    pub fn remove_document(&mut self, doc: &RecordId) {
        self.lengths.remove(doc);
        self.postings.retain(|_, map| {
            map.remove(doc);
            !map.is_empty()
        });
    }

    /// Recherche : documents dont le score BM25 est > 0, triés par score décroissant.
    pub fn search(&self, query: &str, limit: usize) -> Vec<FtsHit> {
        let mut hits: Vec<FtsHit> = self
            .lengths
            .keys()
            .filter_map(|doc| {
                let score = bm25(self, doc, query);
                (score > 0.0).then_some(FtsHit { doc: doc.clone(), score })
            })
            .collect();
        hits.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.doc.cmp(&b.doc)));
        hits.truncate(limit);
        hits
    }
}

impl VecIndex {
    /// Reconstruit l'index vectoriel en balayant toutes les tables.
    pub fn rebuild(engine: &Engine, field: &str) -> Result<Self, DocError> {
        let mut index = Self::default();
        for table in tables(engine)? {
            if !valid_ident(&table) {
                continue;
            }
            for doc in crate::doc::scan_table(engine, &table)? {
                if let Some(vector) = extract_vector(&doc.to_value(), field) {
                    index.index_vector(&doc.id, vector);
                }
            }
        }
        Ok(index)
    }

    /// Ajoute un vecteur.
    pub fn index_vector(&mut self, doc: &RecordId, vector: Vec<f32>) {
        self.vectors.insert(doc.clone(), vector);
    }

    /// Retire un vecteur.
    pub fn remove_vector(&mut self, doc: &RecordId) {
        self.vectors.remove(doc);
    }

    /// Recherche cosinus top-k.
    pub fn search(&self, query: &[f32], limit: usize) -> Vec<VecHit> {
        let mut hits: Vec<VecHit> = self
            .vectors
            .iter()
            .map(|(doc, vector)| VecHit { doc: doc.clone(), score: cosine(query, vector) })
            .collect();
        hits.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.doc.cmp(&b.doc)));
        hits.truncate(limit);
        hits
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::obj;

    #[test]
    fn trigram_and_bm25_rank() {
        let mut index = FtsIndex::default();
        let a = RecordId::new("t", "a").expect("id");
        let b = RecordId::new("t", "b").expect("id");
        index.index_document(&a, "database engine write ahead log");
        index.index_document(&b, "unrelated content");
        let hits = index.search("database", 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].doc, a);
        assert!(hits[0].score > 0.0);
    }

    #[test]
    fn cosine_top_k() {
        let mut index = VecIndex::default();
        let near = RecordId::new("v", "near").expect("id");
        let far = RecordId::new("v", "far").expect("id");
        index.index_vector(&near, vec![1.0, 0.0, 0.0]);
        index.index_vector(&far, vec![0.0, 1.0, 0.0]);
        let hits = index.search(&[0.9, 0.1, 0.0], 1);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].doc, near);
        let _ = obj(vec![]);
    }
}
