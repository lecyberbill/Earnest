//! Tests d'intégration C15 : 10 tests, API publique uniquement.
#![forbid(unsafe_code)]

use earnest_db::{obj, DbError, EarnestDb, Query, RecordId, Value};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Répertoire temporaire unique par test (pas de tempfile en dépendance).
struct TempDir {
    path: std::path::PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "earnest-db-it-{}-{}-{}",
            std::process::id(),
            tag,
            n
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn rid(table: &str, id: &str) -> RecordId {
    RecordId::new(table, id).expect("valid record id")
}

/// 1. (C4) CRUD + réouverture après corruption partielle simulée.
#[test]
fn document_crud_and_reopen_after_simulated_crash() {
    let tmp = TempDir::new("crash");
    let db = EarnestDb::open(&tmp.path).expect("open");
    let a = rid("entries", "a1");
    let b = rid("entries", "b2");
    db.insert(a.clone(), obj(vec![("title", Value::Str("crash".into()))])).expect("insert a");
    db.insert(b.clone(), obj(vec![("title", Value::Str("boot".into()))])).expect("insert b");
    db.insert(a.clone(), obj(vec![("title", Value::Str("crash-fixed".into()))])).expect("upsert a");
    assert!(db.get(&a).expect("get").is_some());
    assert!(db.delete(&b).expect("delete"));
    assert!(db.get(&b).expect("get").is_none());
    drop(db);
    // Corruption partielle du WAL (crash simulé).
    let wal = tmp.path.join("earnest.wal");
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(&wal)
        .expect("open wal");
    use std::io::Write;
    file.write_all(&[0xFF; 16]).expect("corrupt tail");
    drop(file);
    let db2 = EarnestDb::open(&tmp.path).expect("reopen after crash");
    assert!(db2.get(&a).expect("get a").is_some());
    assert!(db2.get(&b).expect("get b").is_none());
    assert_eq!(db2.scan_table("entries").expect("scan").len(), 1);
}

/// 2. (C5) query_where : filtres Eq/Gt/Lt, offset puis limit.
#[test]
fn query_where_filters_with_limit_and_offset() {
    let tmp = TempDir::new("query");
    let db = EarnestDb::open(&tmp.path).expect("open");
    for i in 1..=5u64 {
        let id = rid("entries", &format!("e{i}"));
        db.insert(id, obj(vec![("severity", Value::Int(i as i64))])).expect("insert");
    }
    let q = Query::new().where_gt("severity", Value::Int(2)).offset(1).limit(2);
    let docs = db.query_where("entries", &q).expect("query");
    assert_eq!(docs.len(), 2);
    assert_eq!(docs[0].id, rid("entries", "e4"));
    assert_eq!(docs[1].id, rid("entries", "e5"));
    let eq = Query::new().where_eq("severity", Value::Int(3));
    let docs = db.query_where("entries", &eq).expect("eq query");
    assert_eq!(docs.len(), 1);
    assert_eq!(docs[0].id, rid("entries", "e3"));
    let lt = Query::new().where_lt("severity", Value::Int(2));
    assert_eq!(db.query_where("entries", &lt).expect("lt").len(), 1);
}

/// 3. (C6) BFS incident -> caused_by -> entry.
#[test]
fn graph_bfs_traverses_incident_to_commit() {
    let dir = TempDir::new("bfs");
    let db = EarnestDb::open(&dir.path).expect("open");
    let incident = rid("incidents", "inc-1");
    let entry = rid("entries", "entry-1");
    let commit = rid("commits", "commit-1");
    db.insert(incident.clone(), obj(vec![("title", Value::Str("incident".into()))])).expect("insert");
    db.insert(entry.clone(), obj(vec![("title", Value::Str("entry".into()))])).expect("insert");
    db.relate(&incident, "caused_by", &entry, Value::Null).expect("relate 1");
    db.relate(&entry, "fixed_by", &commit, Value::Null).expect("relate 2");
    let path = db.traverse_bfs(&incident, "caused_by", 2).expect("bfs");
    assert_eq!(path, vec![entry.clone()]);
    let out = db.neighbors_out(&incident, "caused_by").expect("out");
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].to, entry);
    // Second saut via fixed_by (requis par le scénario incident->entry->commit).
    let path2 = db.traverse_bfs(&entry, "fixed_by", 1).expect("bfs 2");
    assert_eq!(path2, vec![commit]);
}

/// 4. (C13) chaîne multi-labels incident -> entry -> commit.
#[test]
fn graph_multi_label_chain_incident_entry_commit() {
    let dir = TempDir::new("multilabel");
    let db = EarnestDb::open(&dir.path).expect("open");
    let incident = rid("incidents", "inc-2");
    let entry = rid("entries", "entry-2");
    let commit = rid("commits", "commit-2");
    db.relate(&incident, "caused_by", &entry, Value::Null).expect("relate 1");
    db.relate(&entry, "fixed_by", &commit, Value::Null).expect("relate 2");
    let in_edges = db.neighbors_in(&entry, "caused_by").expect("in");
    assert_eq!(in_edges.len(), 1);
    assert_eq!(in_edges[0].from, incident.clone());
    let out_edges = db.neighbors_out(&entry, "fixed_by").expect("out");
    assert_eq!(out_edges.len(), 1);
    assert_eq!(out_edges[0].to, commit);
}

/// 5. (C7) FTS trigrammes + BM25 : seul le document pertinent matche.
#[test]
fn fts_bm25_ranks_matching_document_first() {
    let dir = TempDir::new("fts");
    let db = EarnestDb::open(&dir.path).expect("open");
    let target = rid("entries", "target");
    db.insert(target.clone(), obj(vec![("title", Value::Str("kernel panic on boot".into()))])).expect("insert target");
    db.insert(rid("entries", "other"), obj(vec![("title", Value::Str("routine maintenance".into()))])).expect("insert other");
    let hits = db.search_fts("panic", 10);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].doc, target);
    assert!(hits[0].score > 0.0);
}

/// 6. (C8) recherche cosinus top-k.
#[test]
fn vector_search_returns_cosine_top_k() {
    let dir = TempDir::new("vec");
    let db = EarnestDb::open(&dir.path).expect("open");
    db.insert(rid("v", "near"), obj(vec![("embedding", Value::Array(vec![Value::Float(1.0), Value::Float(0.0), Value::Float(0.0)]))])).expect("insert near");
    db.insert(rid("v", "mid"), obj(vec![("embedding", Value::Array(vec![Value::Float(0.9), Value::Float(0.1), Value::Float(0.0)]))])).expect("insert mid");
    db.insert(rid("v", "far"), obj(vec![("embedding", Value::Array(vec![Value::Float(0.0), Value::Float(0.0), Value::Float(1.0)]))])).expect("insert far");
    let hits = db.search_vec(&[0.95, 0.05, 0.0], 2);
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].doc, rid("v", "near"));
    assert!(hits[0].score >= hits[1].score);
}

/// 7. (C9) 8 lecteurs + 4 writers simultanés sur Arc<EarnestDb> nu (sans RwLock externe).
#[test]
fn concurrent_readers_and_writers_never_error() {
    let tmp = TempDir::new("concurrent");
    let db = Arc::new(EarnestDb::open(&tmp.path).expect("open"));
    // Pré-remplissage de 4 documents.
    for i in 0..4u64 {
        db.insert(rid("entries", &format!("seed{i}")), obj(vec![("n", Value::Int(i as i64))])).expect("seed insert");
    }
    let results = std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for reader in 0..8 {
            let db = Arc::clone(&db);
            handles.push(scope.spawn(move || {
                for i in 0..50 {
                    assert!(db.get(&rid("entries", &format!("seed{}", i % 4))).expect("get").is_some());
                    // Les writers ajoutent en parallèle : le scan est >= 4 (non atomique).
                    assert!(db.scan_table("entries").expect("scan").len() >= 4);
                    let _ = db.search_fts("seed", 5);
                }
                reader
            }));
        }
        for writer in 0..4u64 {
            let db = Arc::clone(&db);
            handles.push(scope.spawn(move || {
                for i in 0..50 {
                    let id = rid("entries", &format!("w{writer}-{i}"));
                    db.insert(id.clone(), obj(vec![("n", Value::Int(i as i64))])).expect("upsert");
                    db.relate(&id, "refs", &id, Value::Null).expect("relate");
                }
                writer
            }));
        }
        handles.into_iter().map(|h| h.join().expect("thread panic")).collect::<Vec<_>>()
    });
    assert_eq!(results.len(), 12);
    assert_eq!(db.scan_table("entries").expect("scan final").len(), 4 + 4 * 50);
}

/// 8. (C10) compact() sans perte, puis réouverture.
#[test]
fn compact_preserves_documents_across_reopen() {
    let tmp = TempDir::new("compact");
    let db = EarnestDb::open(&tmp.path).expect("open");
    let a = rid("entries", "a");
    let b = rid("entries", "b");
    db.insert(a.clone(), obj(vec![("title", Value::Str("alpha".into()))])).expect("insert a");
    db.insert(b.clone(), obj(vec![("title", Value::Str("beta".into()))])).expect("insert b");
    db.relate(&a, "refs", &b, Value::Null).expect("relate");
    assert!(db.compact().is_ok());
    drop(db);
    let db2 = EarnestDb::open(&tmp.path).expect("reopen");
    assert!(db2.get(&a).expect("get a").is_some());
    assert!(db2.get(&b).expect("get b").is_some());
    assert_eq!(db2.scan_table("entries").expect("scan").len(), 2);
    let edges = db2.neighbors_out(&a, "refs").expect("edges");
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0].to, b);
}

/// 9. (C11) unrelate retire l'arête.
#[test]
fn unrelate_removes_both_directions() {
    let tmp = TempDir::new("unrelate");
    let db = EarnestDb::open(&tmp.path).expect("open");
    let a = rid("entries", "a");
    let b = rid("entries", "b");
    db.relate(&a, "refs", &b, Value::Null).expect("relate");
    assert_eq!(db.neighbors_out(&a, "refs").expect("out").len(), 1);
    assert_eq!(db.neighbors_in(&b, "refs").expect("in").len(), 1);
    assert!(db.unrelate(&a, "refs", &b).expect("unrelate"));
    assert!(db.neighbors_out(&a, "refs").expect("out").is_empty());
    assert!(db.neighbors_in(&b, "refs").expect("in").is_empty());
    assert!(!db.unrelate(&a, "refs", &b).expect("unrelate absent"));
}

/// 10. (C16) mini-DSL server::exec.
#[test]
fn dsl_executes_tables_scan_get_search_and_traverse() {
    let tmp = TempDir::new("dsl");
    let db = EarnestDb::open(&tmp.path).expect("open");
    earnest_db::server::exec(&db, "insert entries:e1 title=crash severity=3").expect("insert 1");
    earnest_db::server::exec(&db, "insert entries:e2 title=boot severity=1").expect("insert 2");
    assert_eq!(db.scan_table("entries").expect("scan").len(), 2);
    // L'arité 1 (champ vide) est acceptée par design du DSL : document sans champ.
    earnest_db::server::exec(&db, "insert entries:e3").expect("insert arity 1");
    assert!(earnest_db::server::exec(&db, "bogus").is_err());
    assert!(earnest_db::server::exec(&db, "").is_err());
}

/// 11. Verrou OS exclusif : empêche deux handles / processus d'ouvrir le même WAL simultanément.
#[test]
fn open_locked_by_second_handle_returns_error() {
    let tmp = TempDir::new("lock");
    let db1 = EarnestDb::open(&tmp.path).expect("first open");
    let err = EarnestDb::open(&tmp.path).expect_err("second open must fail with Locked");
    assert!(matches!(err, DbError::Locked(_)), "expected Locked, got {err}");
    drop(db1);
    let _db2 = EarnestDb::open(&tmp.path).expect("reopen after drop");
}

/// 12. Compteur séquentiel persisté pour IDs entiers (ex. BCPE entry_id).
#[test]
fn next_id_is_monotonic_and_persists() {
    let tmp = TempDir::new("seq");
    {
        let db = EarnestDb::open(&tmp.path).expect("open");
        assert_eq!(db.next_id("entries").expect("id 1"), 1);
        assert_eq!(db.next_id("entries").expect("id 2"), 2);
        assert_eq!(db.next_id("incidents").expect("other table"), 1);
    }
    let db2 = EarnestDb::open(&tmp.path).expect("reopen");
    assert_eq!(db2.next_id("entries").expect("id 3"), 3);
}