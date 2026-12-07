//! CRUD transactionnel de documents au-dessus de `kv_wal_engine::Engine`.
//!
//! Clés préfixées : documents `doc:<table>:<id>`, catalogues `meta:cat:<table>`,
//! liste des tables `meta:tables`.

use crate::value::{RecordId, Value, ValueError};
use kv_wal_engine::{Engine, EngineError};
use std::collections::BTreeMap;
use std::fmt;

/// Erreurs de la couche document.
#[derive(Debug)]
pub enum DocError {
    /// Erreur du moteur WAL.
    Engine(EngineError),
    /// Erreur de valeur / encodage.
    Value(ValueError),
    /// Document déjà existant (opération `create`).
    DuplicateDocument(RecordId),
    /// Identifiant invalide.
    InvalidId(String),
}

impl fmt::Display for DocError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Engine(err) => write!(f, "engine error: {err}"),
            Self::Value(err) => write!(f, "value error: {err}"),
            Self::DuplicateDocument(id) => write!(f, "document already exists: {id}"),
            Self::InvalidId(reason) => write!(f, "invalid id: {reason}"),
        }
    }
}

impl std::error::Error for DocError {}

impl From<EngineError> for DocError {
    fn from(err: EngineError) -> Self {
        Self::Engine(err)
    }
}

impl From<ValueError> for DocError {
    fn from(err: ValueError) -> Self {
        Self::Value(err)
    }
}

/// Un document : identifiant + données.
#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    /// Identifiant du record.
    pub id: RecordId,
    /// Données du document.
    pub data: BTreeMap<String, Value>,
}

impl Document {
    /// Champ du document.
    pub fn get(&self, field: &str) -> Option<&Value> {
        self.data.get(field)
    }

    /// Convertit en `Value::Object`.
    pub fn to_value(&self) -> Value {
        Value::Object(self.data.clone())
    }
}

/// Filtre simple pour `query_where`.
#[derive(Debug, Clone, PartialEq)]
pub enum Filter {
    /// Égalité (comparaison numérique cross Int/Float).
    Eq(String, Value),
    /// Contient (tableau ou chaîne).
    Contains(String, Value),
    /// Strictement supérieur.
    Gt(String, Value),
    /// Strictement inférieur.
    Lt(String, Value),
}

/// Requête : filtres AND, offset puis limit.
#[derive(Debug, Clone, Default)]
pub struct Query {
    /// Filtres cumulés (AND).
    pub filters: Vec<Filter>,
    /// Nombre maximum de résultats.
    pub limit: Option<usize>,
    /// Décalage.
    pub offset: usize,
}

impl Query {
    /// Requête vide.
    pub fn new() -> Self {
        Self::default()
    }

    /// Ajoute un filtre d'égalité.
    pub fn where_eq(mut self, field: &str, value: Value) -> Self {
        self.filters.push(Filter::Eq(field.to_owned(), value));
        self
    }

    /// Ajoute un filtre « contient ».
    pub fn where_contains(mut self, field: &str, value: Value) -> Self {
        self.filters.push(Filter::Contains(field.to_owned(), value));
        self
    }

    /// Ajoute un filtre « supérieur ».
    pub fn where_gt(mut self, field: &str, value: Value) -> Self {
        self.filters.push(Filter::Gt(field.to_owned(), value));
        self
    }

    /// Ajoute un filtre « inférieur ».
    pub fn where_lt(mut self, field: &str, value: Value) -> Self {
        self.filters.push(Filter::Lt(field.to_owned(), value));
        self
    }

    /// Limite le nombre de résultats.
    pub fn limit(mut self, n: usize) -> Self {
        self.limit = Some(n);
        self
    }

    /// Décale les résultats.
    pub fn offset(mut self, n: usize) -> Self {
        self.offset = n;
        self
    }
}

/// Clé de la liste des tables : `meta:tables`.
pub const TABLES_KEY: &[u8] = b"meta:tables";

/// Clé d'un document : `doc:<table>:<id>`.
pub fn doc_key(id: &RecordId) -> Vec<u8> {
    let mut key = b"doc:".to_vec();
    key.extend_from_slice(id.table.as_bytes());
    key.push(b':');
    key.extend_from_slice(id.id.as_bytes());
    key
}

/// Clé du catalogue d'une table : `meta:cat:<table>`.
pub fn catalog_key(table: &str) -> Vec<u8> {
    let mut key = b"meta:cat:".to_vec();
    key.extend_from_slice(table.as_bytes());
    key
}

fn decode_object(bytes: &[u8]) -> Result<BTreeMap<String, Value>, DocError> {
    match Value::decode(bytes)? {
        Value::Object(map) => Ok(map),
        other => Err(DocError::InvalidId(format!("unexpected value shape: {other:?}"))),
    }
}

/// Liste des tables connues (triée), reconstruite depuis `meta:tables`.
pub fn tables(engine: &Engine) -> Result<Vec<String>, DocError> {
    match engine.get(TABLES_KEY) {
        None => Ok(Vec::new()),
        Some(bytes) => match Value::decode(bytes)? {
            Value::Array(items) => {
                let mut names: Vec<String> = items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect();
                names.sort();
                Ok(names)
            }
            _ => Ok(Vec::new()),
        },
    }
}

/// Charge le catalogue (ids de `table`) trié.
pub fn load_catalog(engine: &Engine, table: &str) -> Result<Vec<String>, DocError> {
    match engine.get(&catalog_key(table)) {
        None => Ok(Vec::new()),
        Some(bytes) => match Value::decode(bytes)? {
            Value::Array(items) => {
                let mut ids: Vec<String> = items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect();
                ids.sort();
                Ok(ids)
            }
            _ => Ok(Vec::new()),
        },
    }
}

fn encode_id_list(ids: &[String]) -> Vec<u8> {
    Value::Array(ids.iter().cloned().map(Value::Str).collect()).encode()
}

/// Écriture atomique : document + catalogue + liste de tables en un seul batch.
pub fn upsert(engine: &mut Engine, id: &RecordId, data: BTreeMap<String, Value>) -> Result<(), DocError> {
    // 1) LECTURES AVANT begin_tx (aucun `?` après begin_tx => jamais de tx fuitée).
    let mut ids = load_catalog(engine, &id.table)?;
    let mut tabs = tables(engine)?;
    let needs_cat = !ids.contains(&id.id);
    let needs_tab = !tabs.contains(&id.table);
    // 2) batch unique.
    let mut tx = engine.begin_tx();
    tx.put(doc_key(id), Value::Object(data).encode());
    if needs_cat {
        ids.push(id.id.clone());
        ids.sort();
        tx.put(catalog_key(&id.table), encode_id_list(&ids));
    }
    if needs_tab {
        tabs.push(id.table.clone());
        tabs.sort();
        tx.put(TABLES_KEY, encode_id_list(&tabs));
    }
    // 3) commit_tx décrémente open_transactions dans tous les cas.
    engine.commit_tx(tx).map(|_| ()).map_err(DocError::Engine)
}

/// Création stricte : échoue si le document existe déjà.
pub fn create(engine: &mut Engine, id: &RecordId, data: BTreeMap<String, Value>) -> Result<(), DocError> {
    if engine.get(&doc_key(id)).is_some() {
        return Err(DocError::DuplicateDocument(id.clone()));
    }
    upsert(engine, id, data)
}

/// Lecture d'un document.
pub fn get(engine: &Engine, id: &RecordId) -> Result<Option<Document>, DocError> {
    match engine.get(&doc_key(id)) {
        None => Ok(None),
        Some(bytes) => Ok(Some(Document { id: id.clone(), data: decode_object(bytes)? })),
    }
}

/// Suppression : retire le document et met à jour le catalogue.
pub fn delete(engine: &mut Engine, id: &RecordId) -> Result<bool, DocError> {
    let mut ids = load_catalog(engine, &id.table)?;
    let Some(position) = ids.iter().position(|existing| existing == &id.id) else {
        return Ok(false);
    };
    ids.remove(position);
    let mut tx = engine.begin_tx();
    tx.delete(doc_key(id));
    tx.put(catalog_key(&id.table), encode_id_list(&ids));
    engine.commit_tx(tx).map(|_| ()).map_err(DocError::Engine)?;
    Ok(true)
}

/// Balaye une table (trié par id).
pub fn scan_table(engine: &Engine, table: &str) -> Result<Vec<Document>, DocError> {
    let ids = load_catalog(engine, table)?;
    let mut docs = Vec::with_capacity(ids.len());
    for id in ids {
        let rid = RecordId::new(table, &id)?;
        if let Some(doc) = get(engine, &rid)? {
            docs.push(doc);
        }
    }
    docs.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(docs)
}

/// Égalité stricte ou numérique cross.
pub fn value_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => x == y,
        (Value::Int(x), Value::Float(y)) => (*x as f64) == *y,
        (Value::Float(x), Value::Int(y)) => *x == (*y as f64),
        (Value::Float(x), Value::Float(y)) => x == y,
        _ => a == b,
    }
}

/// Ordre numérique cross ou lexicographique, sinon `false`.
fn value_order(a: &Value, b: &Value) -> Option<std::cmp::Ordering> {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => Some(x.cmp(y)),
        (Value::Int(x), Value::Float(y)) => Some((*x as f64).partial_cmp(y)?),
        (Value::Float(x), Value::Int(y)) => Some(x.partial_cmp(&(*y as f64))?),
        (Value::Float(x), Value::Float(y)) => Some(x.partial_cmp(y)?),
        (Value::Str(x), Value::Str(y)) => Some(x.cmp(y)),
        _ => None,
    }
}

/// Évalue un filtre contre un document.
pub fn matches(doc: &Document, filter: &Filter) -> bool {
    let Some(field) = filter_field(filter) else { return false };
    let Some(actual) = doc.get(field) else { return false };
    match filter {
        Filter::Eq(_, expected) => value_eq(actual, expected),
        Filter::Contains(_, expected) => match (actual, expected) {
            (Value::Array(items), Value::Str(needle)) => {
                items.iter().any(|item| value_eq(item, &Value::Str(needle.clone())))
            }
            (Value::Str(haystack), Value::Str(needle)) => haystack.contains(needle.as_str()),
            _ => false,
        },
        Filter::Gt(_, expected) => value_order(actual, expected) == Some(std::cmp::Ordering::Greater),
        Filter::Lt(_, expected) => value_order(actual, expected) == Some(std::cmp::Ordering::Less),
    }
}

fn filter_field(filter: &Filter) -> Option<&str> {
    match filter {
        Filter::Eq(field, _)
        | Filter::Contains(field, _)
        | Filter::Gt(field, _)
        | Filter::Lt(field, _) => Some(field),
    }
}

/// Requête : filtre (AND), trie, offset puis limit.
pub fn query_where(engine: &Engine, table: &str, query: &Query) -> Result<Vec<Document>, DocError> {
    let mut docs = scan_table(engine, table)?;
    if !query.filters.is_empty() {
        docs.retain(|doc| query.filters.iter().all(|filter| matches(doc, filter)));
    }
    docs.sort_by(|a, b| a.id.cmp(&b.id));
    let start = query.offset.min(docs.len());
    let end = query.limit.map(|n| start + n).unwrap_or(docs.len());
    docs.truncate(end);
    docs.drain(..start);
    Ok(docs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::obj;

    #[test]
    fn filters_compare_values_correctly() {
        let doc = Document {
            id: RecordId::new("entries", "1").expect("id"),
            data: obj(vec![("severity", Value::Int(3)), ("tags", Value::Array(vec![Value::Str("red".into())]))])
                .as_object()
                .expect("object")
                .clone(),
        };
        assert!(matches(&doc, &Filter::Eq("severity".into(), Value::Int(3))));
        assert!(matches(&doc, &Filter::Eq("severity".into(), Value::Float(3.0))));
        assert!(matches(&doc, &Filter::Contains("tags".into(), Value::Str("red".into()))));
        assert!(matches(&doc, &Filter::Gt("severity".into(), Value::Int(2))));
        assert!(matches(&doc, &Filter::Lt("severity".into(), Value::Int(4))));
        assert!(!matches(&doc, &Filter::Gt("severity".into(), Value::Int(3))));
        assert!(!matches(&doc, &Filter::Lt("severity".into(), Value::Int(3))));
    }
}