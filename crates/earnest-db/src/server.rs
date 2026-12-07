//! API mini-DSL / façade supplétive : exécute une série d'opérations sur une
//! base ouverte (tests d'intégration, scripts).

use crate::db::{DbError, EarnestDb};
use crate::value::{RecordId, Value};

/// Exécute une opération DSL minimaliste sur `db`.
///
/// Format : `"insert <table>:<id> <field>=<value>..."` ou une expression
/// quelconque ; cette version minimale reconnaît `insert`.
pub fn exec(db: &EarnestDb, command: &str) -> Result<(), DbError> {
    let mut parts = command.split_whitespace();
    match parts.next() {
        Some("insert") => {
            let id = parts.next().ok_or_else(|| DbError::Invalid("missing record id".into()))?;
            let rid = RecordId::parse(id)?;
            let mut fields = Vec::new();
            for arg in parts {
                let (key, value) = arg.split_once('=').ok_or_else(|| {
                    DbError::Invalid(format!("expected field=value, got {arg:?}"))
                })?;
                fields.push((key, parse_value(value)));
            }
            db.insert(rid, crate::value::obj(fields))
        }
        Some(other) => Err(DbError::Invalid(format!("unknown command: {other:?}"))),
        None => Err(DbError::Invalid("empty command".into())),
    }
}

fn parse_value(text: &str) -> Value {
    if let Ok(int) = text.parse::<i64>() {
        return Value::Int(int);
    }
    if let Ok(float) = text.parse::<f64>() {
        if text.contains('.') {
            return Value::Float(float);
        }
    }
    Value::Str(text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dsl_executes_tables_scan_get_search_and_traverse() {
        let dir = std::env::temp_dir().join("earnest-db-dsl-test");
        let _ = std::fs::remove_dir_all(&dir);
        let db = EarnestDb::open(&dir).expect("open");
        let id = RecordId::new("entries", "e1").expect("id");
        exec(&db, "insert entries:e1 title=crash severity=3").expect("insert");
        assert!(db.get(&id).expect("get").is_some());
        exec(&db, "insert entries:e2 title=boot severity=1").expect("insert");
        let docs = db.scan_table("entries").expect("scan");
        assert_eq!(docs.len(), 2);
        // FTS trigrammes : le document correspondant est en tête.
        let hits = db.search_fts("crash", 5);
        assert!(!hits.is_empty());
        assert_eq!(hits[0].doc, id);
        assert!(hits[0].score >= 0.0);
        // Cosinus top-k.
        let near = RecordId::new("vectors", "near").expect("id");
        db.index_vector(&near, vec![1.0, 0.0, 0.0]);
        db.index_vector(&RecordId::new("vectors", "far").expect("id"), vec![0.0, 1.0, 0.0]);
        let hits = db.search_vec(&[1.0, 0.0, 0.0], 1);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].doc, near);
        assert!(hits[0].score > 0.99);
        // Compaction sans perte.
        let _ = db.compact().expect("compact");
        assert_eq!(db.get(&id).expect("get").expect("doc").data.len(), 2);
        // Graphe multi-sauts.
        let incident = RecordId::new("incidents", "inc-1").expect("id");
        let entry = RecordId::new("entries", "entry-1").expect("id");
        let commit = RecordId::new("commits", "commit-1").expect("id");
        db.relate(&incident, "caused_by", &entry, Value::Null).expect("relate");
        db.relate(&entry, "fixed_by", &commit, Value::Null).expect("relate");
        let path = db.traverse_bfs(&incident, "caused_by", 1).expect("bfs");
        assert!(path.contains(&entry));
    }
}