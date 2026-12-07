//! Pont de migration et stockage hybride BCPE au-dessus de `earnest-db`
//! (Documents + Graphe `depends_on`/`linked_to` + FTS trigrammes BM25 sur WAL crash-safe).

use std::collections::BTreeMap;
use std::path::Path;

use earnest_db::{EarnestDb, FtsHit, RecordId, Value};
use rusqlite::Connection;

use crate::error::{KbError, KbResult};

/// Statistiques d'import depuis SQLite (`kb.db`) vers `earnest-db`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportStats {
    pub products: usize,
    pub entries: usize,
    pub dependencies: usize,
    pub incidents: usize,
}

/// Magasin BCPE adossé à `earnest-db` (`Arc<RwLock<...>>` + verrou OS exclusif `earnest.lock`).
pub struct BcpeEarnestStore {
    db: EarnestDb,
}

impl BcpeEarnestStore {
    /// Ouvre ou crée le store `earnest-db` dans `dir`.
    pub fn open(dir: &Path) -> KbResult<Self> {
        let db = EarnestDb::open(dir).map_err(|e| KbError::invalid(e.to_string()))?;
        Ok(Self { db })
    }

    pub fn db(&self) -> &EarnestDb {
        &self.db
    }

    /// Importe les produits, entrées, dépendances et incidents depuis un `kb.db` SQLite existant.
    pub fn import_from_sqlite(&self, conn: &Connection) -> KbResult<ImportStats> {
        let mut stats = ImportStats::default();

        // 1. Produits
        {
            let mut stmt = conn
                .prepare("SELECT product_id, name, COALESCE(current_version, '') FROM products")
                .map_err(KbError::Db)?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                })
                .map_err(KbError::Db)?;
            for row in rows {
                let (pid, name, ver) = row.map_err(KbError::Db)?;
                let mut m = BTreeMap::new();
                m.insert("product_id".into(), Value::Str(pid.clone()));
                m.insert("name".into(), Value::Str(name));
                m.insert("current_version".into(), Value::Str(ver));
                let rid = RecordId::new("products", &pid)
                    .map_err(|e| KbError::invalid(e.to_string()))?;
                self.db
                    .insert(rid, Value::Object(m))
                    .map_err(|e| KbError::invalid(e.to_string()))?;
                stats.products += 1;
            }
        }

        // 2. Entrées BCPE
        {
            let mut stmt = conn
                .prepare(
                    "SELECT entry_id, product_id, subject_key, kind, title,
                            COALESCE(symptom, ''), COALESCE(cause, ''),
                            COALESCE(correction, ''), COALESCE(example, ''), status
                     FROM entries",
                )
                .map_err(KbError::Db)?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?,
                        r.get::<_, String>(7)?,
                        r.get::<_, String>(8)?,
                        r.get::<_, String>(9)?,
                    ))
                })
                .map_err(KbError::Db)?;
            for row in rows {
                let (eid, pid, sk, kind, title, symptom, cause, correction, example, status) =
                    row.map_err(KbError::Db)?;
                let mut m = BTreeMap::new();
                m.insert("entry_id".into(), Value::Int(eid));
                m.insert("product_id".into(), Value::Str(pid.clone()));
                m.insert("subject_key".into(), Value::Str(sk));
                m.insert("kind".into(), Value::Str(kind));
                m.insert("title".into(), Value::Str(title));
                m.insert("symptom".into(), Value::Str(symptom));
                m.insert("cause".into(), Value::Str(cause));
                m.insert("correction".into(), Value::Str(correction));
                m.insert("example".into(), Value::Str(example));
                m.insert("status".into(), Value::Str(status));
                let rid = RecordId::new("entries", &eid.to_string())
                    .map_err(|e| KbError::invalid(e.to_string()))?;
                self.db
                    .insert(rid.clone(), Value::Object(m))
                    .map_err(|e| KbError::invalid(e.to_string()))?;
                let prod_rid = RecordId::new("products", &pid)
                    .map_err(|e| KbError::invalid(e.to_string()))?;
                let _ = self.db.relate(&rid, "belongs_to", &prod_rid, Value::Null);
                stats.entries += 1;
            }
        }

        // 3. Dépendances entre entrées (graphe orienté)
        {
            let mut stmt = conn
                .prepare("SELECT entry_id, depends_on_id FROM entry_deps")
                .map_err(KbError::Db)?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))
                .map_err(KbError::Db)?;
            for row in rows {
                let (from_id, to_id) = row.map_err(KbError::Db)?;
                let from_rid = RecordId::new("entries", &from_id.to_string())
                    .map_err(|e| KbError::invalid(e.to_string()))?;
                let to_rid = RecordId::new("entries", &to_id.to_string())
                    .map_err(|e| KbError::invalid(e.to_string()))?;
                self.db
                    .relate(&from_rid, "depends_on", &to_rid, Value::Null)
                    .map_err(|e| KbError::invalid(e.to_string()))?;
                stats.dependencies += 1;
            }
        }

        // 4. Incidents liés aux entrées
        {
            let mut stmt = conn
                .prepare(
                    "SELECT incident_id, product_id, COALESCE(entry_id, 0), expected, observed, COALESCE(log_excerpt, ''), state
                     FROM incidents",
                )
                .map_err(KbError::Db)?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?,
                    ))
                })
                .map_err(KbError::Db)?;
            for row in rows {
                let (iid, pid, eid, expected, observed, excerpt, state) = row.map_err(KbError::Db)?;
                let mut m = BTreeMap::new();
                m.insert("incident_id".into(), Value::Int(iid));
                m.insert("product_id".into(), Value::Str(pid));
                m.insert("expected".into(), Value::Str(expected));
                m.insert("observed".into(), Value::Str(observed));
                m.insert("log_excerpt".into(), Value::Str(excerpt));
                m.insert("state".into(), Value::Str(state));
                let inc_rid = RecordId::new("incidents", &iid.to_string())
                    .map_err(|e| KbError::invalid(e.to_string()))?;
                self.db
                    .insert(inc_rid.clone(), Value::Object(m))
                    .map_err(|e| KbError::invalid(e.to_string()))?;
                if eid > 0 {
                    let entry_rid = RecordId::new("entries", &eid.to_string())
                        .map_err(|e| KbError::invalid(e.to_string()))?;
                    self.db
                        .relate(&inc_rid, "linked_to", &entry_rid, Value::Null)
                        .map_err(|e| KbError::invalid(e.to_string()))?;
                }
                stats.incidents += 1;
            }
        }

        Ok(stats)
    }

    /// Recherche FTS BM25 sur trigrammes via `earnest-db`.
    pub fn search_fts(&self, query: &str, limit: usize) -> Vec<FtsHit> {
        self.db.search_fts(query, limit)
    }

    /// Traversée BFS des dépendances `depends_on` d'une entrée BCPE.
    pub fn dependencies_bfs(&self, entry_id: i64, max_depth: usize) -> KbResult<Vec<RecordId>> {
        let start = RecordId::new("entries", &entry_id.to_string())
            .map_err(|e| KbError::invalid(e.to_string()))?;
        self.db
            .traverse_bfs(&start, "depends_on", max_depth)
            .map_err(|e| KbError::invalid(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_sqlite_kb_into_earnest_db_with_graph_and_fts() {
        let dir = tempfile::tempdir().expect("tempdir");
        let conn = crate::db::open_in_memory().expect("sqlite mem");
        crate::db::init(&conn).expect("schema init");

        conn.execute(
            "INSERT INTO products(product_id, name, current_version) VALUES ('rust', 'Rust', '1.95')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO entries(entry_id, product_id, subject_key, kind, title, symptom, correction, status, source, validated_by, validated_at, created_at, updated_at)
             VALUES (1, 'rust', 'wal-crc', 'piege', 'WAL CRC32 framing', 'tail corruption on crash', 'truncate incomplete record', 'valide', 'test', 'human', '2026-12-07', '2026-12-07', '2026-12-07')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO entries(entry_id, product_id, subject_key, kind, title, symptom, correction, status, source, validated_by, validated_at, created_at, updated_at)
             VALUES (2, 'rust', 'earnest-db-lock', 'regle', 'Exclusive OS lock', 'double open corrupts wal', 'use File::try_lock', 'valide', 'test', 'human', '2026-12-07', '2026-12-07', '2026-12-07')",
            [],
        )
        .unwrap();
        conn.execute("INSERT INTO entry_deps(entry_id, depends_on_id) VALUES (2, 1)", [])
            .unwrap();

        let store = BcpeEarnestStore::open(&dir.path().join("bcpe_db")).expect("open earnest-db");
        let stats = store.import_from_sqlite(&conn).expect("import");
        assert_eq!(
            stats,
            ImportStats {
                products: 1,
                entries: 2,
                dependencies: 1,
                incidents: 0,
            }
        );

        let deps = store.dependencies_bfs(2, 2).expect("bfs");
        assert_eq!(deps, vec![RecordId::new("entries", "1").unwrap()]);

        let hits = store.search_fts("corruption crash", 5);
        assert!(!hits.is_empty());
        assert_eq!(hits[0].doc, RecordId::new("entries", "1").unwrap());
    }
}
