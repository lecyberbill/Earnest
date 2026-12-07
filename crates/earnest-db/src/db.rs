//! Façade thread-safe `EarnestDb` : verrou rwlock sur le moteur WAL,
//! index FTS/BM25 et vectoriels maintenus en mémoire et reconstruits à
//! l'ouverture (le moteur n'expose aucune itération de clés).

use crate::doc::{self, DocError, Document, Query};
use crate::graph::{self, Edge, GraphError};
use crate::search::{FtsHit, FtsIndex, VecHit, VecIndex};
use crate::value::{RecordId, Value, ValueError};
use kv_wal_engine::{Engine, EngineError};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

/// Erreurs de la façade.
#[derive(Debug)]
pub enum DbError {
    /// Erreur document / moteur.
    Doc(DocError),
    /// Erreur graphe.
    Graph(GraphError),
    /// Erreur de valeur / encodage.
    Value(ValueError),
    /// Entrée I/O.
    Io(std::io::Error),
    /// Base déjà ouverte en écriture par un autre handle / processus.
    Locked(String),
    /// Identifiant ou commande invalide.
    Invalid(String),
}

impl fmt::Display for DbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Doc(err) => write!(f, "doc error: {err}"),
            Self::Graph(err) => write!(f, "graph error: {err}"),
            Self::Value(err) => write!(f, "value error: {err}"),
            Self::Io(err) => write!(f, "io error: {err}"),
            Self::Locked(path) => write!(f, "database locked: {path}"),
            Self::Invalid(reason) => write!(f, "invalid input: {reason}"),
        }
    }
}

impl std::error::Error for DbError {}
impl From<DocError> for DbError {
    fn from(err: DocError) -> Self {
        Self::Doc(err)
    }
}
impl From<GraphError> for DbError {
    fn from(err: GraphError) -> Self {
        Self::Graph(err)
    }
}
impl From<ValueError> for DbError {
    fn from(err: ValueError) -> Self {
        Self::Value(err)
    }
}
impl From<EngineError> for DbError {
    fn from(err: EngineError) -> Self {
        Self::Doc(DocError::Engine(err))
    }
}
impl From<std::io::Error> for DbError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}
impl From<crate::doc::Document> for DbError {
    fn from(_: crate::doc::Document) -> Self {
        Self::Invalid("unused".to_owned())
    }
}

/// État partagé : moteur WAL + index de recherche en mémoire.
#[derive(Debug)]
struct Inner {
    engine: Engine,
    fts: FtsIndex,
    vectors: VecIndex,
}

/// Base embarquée hybride Document + Graphe + FTS + Vecteurs.
#[derive(Debug)]
pub struct EarnestDb {
    inner: Arc<RwLock<Inner>>,
    path: PathBuf,
    _lock_file: std::fs::File,
}

impl EarnestDb {
    /// Ouvre (ou crée) la base dans `dir` sous verrou OS exclusif et reconstruit les index.
    pub fn open(dir: impl AsRef<Path>) -> Result<Self, DbError> {
        let dir = dir.as_ref().to_path_buf();
        std::fs::create_dir_all(&dir)?;
        let lock_path = dir.join("earnest.lock");
        let lock_file = std::fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&lock_path)?;
        lock_file
            .try_lock()
            .map_err(|e| DbError::Locked(format!("{} ({e})", lock_path.display())))?;
        let engine = Engine::open(dir.join("earnest.wal"))?;
        let db = Self {
            inner: Arc::new(RwLock::new(Inner {
                engine,
                fts: FtsIndex::default(),
                vectors: VecIndex::default(),
            })),
            path: dir,
            _lock_file: lock_file,
        };
        db.rebuild_indexes()?;
        Ok(db)
    }

    /// Incrémente et persiste atomiquement un compteur séquentiel (1, 2, 3...) pour `table`.
    pub fn next_id(&self, table: &str) -> Result<u64, DbError> {
        if !crate::value::valid_ident(table) {
            return Err(DbError::Invalid(format!("bad table name: {table}")));
        }
        let key = format!("meta:seq:{table}");
        let mut inner = self.write_engine();
        let current = match inner.engine.get(key.as_bytes()) {
            Some(bytes) => match Value::decode(bytes)? {
                Value::Int(n) if n >= 0 => n as u64,
                _ => 0,
            },
            None => 0,
        };
        let next = current + 1;
        let mut tx = inner.engine.begin_tx();
        tx.put(key.into_bytes(), Value::Int(next as i64).encode());
        inner.engine.commit_tx(tx)?;
        Ok(next)
    }

    fn rebuild_indexes(&self) -> Result<(), DbError> {
        let mut inner = self.inner.write().expect("rwlock poisoned");
        let mut fts = FtsIndex::default();
        let mut vectors = VecIndex::default();
        for table in doc::tables(&inner.engine)? {
            for document in doc::scan_table(&inner.engine, &table)? {
                let text = crate::search::document_text(&document.to_value());
                fts.index_document(&document.id, &text);
                if let Some(vector) = crate::search::extract_vector(&document.to_value(), "embedding") {
                    vectors.index_vector(&document.id, vector);
                }
            }
        }
        inner.fts = fts;
        inner.vectors = vectors;
        Ok(())
    }

    /// Chemin du répertoire de la base.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Manette de table (mini-DSL).
    pub fn table(&self, table: &str) -> TableHandle<'_> {
        TableHandle {
            db: self,
            table: table.to_owned(),
        }
    }

    /// Insertion (upsert) ; maintient l'index FTS.
    pub fn insert(&self, id: RecordId, data: Value) -> Result<(), DbError> {
        if !crate::value::valid_ident(&id.table) {
            return Err(DbError::Invalid(format!("bad table name: {}", id.table)));
        }
        let map = match data {
            Value::Object(map) => map,
            other => std::iter::once(("value".to_owned(), other)).collect(),
        };
        let value = Value::Object(map.clone());
        let text = crate::search::document_text(&value);
        let vector = crate::search::extract_vector(&value, "embedding");
        let mut inner = self.write_engine();
        doc::upsert(&mut inner.engine, &id, map)?;
        inner.fts.index_document(&id, &text);
        if let Some(vector) = vector {
            inner.vectors.index_vector(&id, vector);
        }
        Ok(())
    }

    /// Lecture d'un document.
    pub fn get(&self, id: &RecordId) -> Result<Option<Document>, DbError> {
        let inner = self.inner.read().expect("rwlock poisoned");
        Ok(doc::get(&inner.engine, id)?)
    }

    /// Suppression ; retire aussi le document de l'index FTS.
    pub fn delete(&self, id: &RecordId) -> Result<bool, DbError> {
        let removed = {
            let mut inner = self.write_engine();
            doc::delete(&mut inner.engine, id)?
        };
        if removed {
            let mut inner = self.inner.write().expect("rwlock poisoned");
            inner.fts.remove_document(id);
            inner.vectors.remove_vector(id);
        }
        Ok(removed)
    }

    /// Balayage d'une table (trié par id).
    pub fn scan_table(&self, table: &str) -> Result<Vec<Document>, DbError> {
        let inner = self.inner.read().expect("rwlock poisoned");
        Ok(doc::scan_table(&inner.engine, table)?)
    }

    /// Requête filtrée (AND), offset puis limit.
    pub fn query_where(&self, table: &str, query: &Query) -> Result<Vec<Document>, DbError> {
        let inner = self.inner.read().expect("rwlock poisoned");
        Ok(doc::query_where(&inner.engine, table, query)?)
    }

    /// Liste des tables connues (triée).
    pub fn snapshot_tables(&self) -> Result<Vec<String>, DbError> {
        let inner = self.inner.read().expect("rwlock poisoned");
        Ok(doc::tables(&inner.engine)?)
    }
    /// Crée une arête orientée.
    pub fn relate(&self, from: &RecordId, label: &str, to: &RecordId, props: Value) -> Result<(), DbError> {
        let mut inner = self.write_engine();
        Ok(graph::relate(&mut inner.engine, from, label, to, props)?)
    }

    /// Supprime l'arête `from -[label]-> to`. `true` si supprimée.
    pub fn unrelate(&self, from: &RecordId, label: &str, to: &RecordId) -> Result<bool, DbError> {
        let mut inner = self.write_engine();
        Ok(graph::unrelate(&mut inner.engine, from, label, to)?)
    }

    /// Voisins sortants d'un nœud via un label.
    pub fn neighbors_out(&self, node: &RecordId, label: &str) -> Result<Vec<Edge>, DbError> {
        let inner = self.inner.read().expect("rwlock poisoned");
        let edges = graph::edges_from(&inner.engine, node)?;
        Ok(edges
            .into_iter()
            .filter(|edge| edge.label == label)
            .collect())
    }

    /// Voisins entrants d'un nœud via un label.
    pub fn neighbors_in(&self, node: &RecordId, label: &str) -> Result<Vec<Edge>, DbError> {
        let inner = self.inner.read().expect("rwlock poisoned");
        let edges = graph::edges_to(&inner.engine, node)?;
        Ok(edges.into_iter().filter(|edge| edge.label == label).collect())
    }

    /// BFS multi-label ; retourne (profondeur, label, nœud) hors point de départ.
    pub fn traverse_bfs(
        &self,
        start: &RecordId,
        label: &str,
        max_depth: usize,
    ) -> Result<Vec<RecordId>, DbError> {
        let inner = self.inner.read().expect("rwlock poisoned");
        Ok(graph::traverse_bfs(&inner.engine, start, &[label], max_depth)?
            .into_iter()
            .map(|(_, _, node)| node)
            .collect())
    }

    /// Indexe un vecteur associé à `id`.
    pub fn index_vector(&self, id: &RecordId, vector: Vec<f32>) {
        self.inner.write().expect("rwlock poisoned").vectors.index_vector(id, vector);
    }

    /// Recherche cosinus top-k.
    pub fn search_vec(&self, query: &[f32], k: usize) -> Vec<VecHit> {
        self.inner.read().expect("rwlock poisoned").vectors.search(query, k)
    }

    /// Recherche plein texte BM25 top-k.
    pub fn search_fts(&self, query: &str, k: usize) -> Vec<FtsHit> {
        self.inner.read().expect("rwlock poisoned").fts.search(query, k)
    }

    /// Compaction déléguée au moteur WAL.
    pub fn compact(&self) -> Result<PathBuf, DbError> {
        let mut inner = self.inner.write().expect("rwlock poisoned");
        Ok(inner.engine.compact()?)
    }

    fn write_engine(&self) -> std::sync::RwLockWriteGuard<'_, Inner> {
        self.inner.write().expect("rwlock poisoned")
    }
}

/// Manette de table (mini-DSL).
#[derive(Debug)]
pub struct TableHandle<'a> {
    db: &'a EarnestDb,
    table: String,
}

impl<'a> TableHandle<'a> {
    /// Nom de la table.
    pub fn table(&self) -> &str {
        &self.table
    }

    /// Insertion (upsert).
    pub fn insert(&self, id: &str, data: Value) -> Result<(), DbError> {
        let rid = RecordId::new(&self.table, id)?;
        self.db.insert(rid, data)
    }

    /// Lecture.
    pub fn get(&self, id: &str) -> Result<Option<Document>, DbError> {
        let rid = RecordId::new(&self.table, id)?;
        self.db.get(&rid)
    }

    /// Suppression.
    pub fn delete(&self, id: &str) -> Result<bool, DbError> {
        let rid = RecordId::new(&self.table, id)?;
        self.db.delete(&rid)
    }

    /// Balayage complet.
    pub fn scan(&self) -> Result<Vec<Document>, DbError> {
        self.db.scan_table(&self.table)
    }

    /// Requête filtrée.
    pub fn query(&self, query: &Query) -> Result<Vec<Document>, DbError> {
        self.db.query_where(&self.table, query)
    }
}
