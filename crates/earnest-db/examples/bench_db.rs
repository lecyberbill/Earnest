//! Benchmark haute vitesse : remplissage, recherche FTS/vecteurs, compaction et vidage complet.
#![forbid(unsafe_code)]

use earnest_db::{obj, EarnestDb, Query, RecordId, Value};
use std::time::Instant;

fn main() {
    let dir = std::env::temp_dir().join(format!("earnest-db-bench-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let db = EarnestDb::open(&dir).expect("open");

    let n: usize = 2_000;
    let t_fill = Instant::now();
    for i in 0..n {
        let id = RecordId::new("bench", &format!("item-{i:05}")).expect("id");
        let tag = if i % 50 == 0 { "critical_oom" } else { "routine_ok" };
        let doc = obj(vec![
            ("seq", Value::Int(i as i64)),
            (
                "title",
                Value::Str(format!("Entry {i} {tag} wal crc32 lock")),
            ),
            (
                "embedding",
                Value::Array(vec![
                    Value::Float((i % 97) as f64 / 97.0),
                    Value::Float(0.5),
                    Value::Float(0.25),
                ]),
            ),
        ]);
        db.insert(id, doc).expect("insert");
    }
    let fill_ms = t_fill.elapsed().as_secs_f64() * 1000.0;
    let fill_ops = (n as f64) / (fill_ms / 1000.0);

    // Arêtes graphe sur 200 paires
    let t_rel = Instant::now();
    for i in 0..200 {
        let a = RecordId::new("bench", &format!("item-{i:05}")).expect("a");
        let b = RecordId::new("bench", &format!("item-{:05}", i + 1)).expect("b");
        db.relate(&a, "next", &b, Value::Null).expect("relate");
    }
    let rel_ms = t_rel.elapsed().as_secs_f64() * 1000.0;
    let rel_ops = 200.0 / (rel_ms / 1000.0);

    let t_get = Instant::now();
    for i in 0..1_000 {
        let id = RecordId::new("bench", &format!("item-{:05}", i % n)).expect("id");
        assert!(db.get(&id).expect("get").is_some());
    }
    let get_ms = t_get.elapsed().as_secs_f64() * 1000.0;
    let get_ops = 1_000.0 / (get_ms / 1000.0);

    let t_where = Instant::now();
    let q = Query::new().where_gt("seq", Value::Int(1900)).limit(20);
    let mut where_hits = 0usize;
    for _ in 0..20 {
        where_hits += db.query_where("bench", &q).expect("where").len();
    }
    let where_ms = t_where.elapsed().as_secs_f64() * 1000.0;
    let where_ops = 20.0 / (where_ms / 1000.0);

    let t_bfs = Instant::now();
    let mut bfs_nodes = 0usize;
    let start_id = RecordId::new("bench", "item-00000").expect("start");
    for _ in 0..200 {
        bfs_nodes += db.traverse_bfs(&start_id, "next", 5).expect("bfs").len();
    }
    let bfs_ms = t_bfs.elapsed().as_secs_f64() * 1000.0;
    let bfs_ops = 200.0 / (bfs_ms / 1000.0);

    let t_fts = Instant::now();
    let mut hits_total = 0usize;
    for _ in 0..200 {
        hits_total += db.search_fts("critical_oom", 10).len();
    }
    let fts_ms = t_fts.elapsed().as_secs_f64() * 1000.0;
    let fts_ops = 200.0 / (fts_ms / 1000.0);

    let t_vec = Instant::now();
    let mut vec_total = 0usize;
    for _ in 0..200 {
        vec_total += db.search_vec(&[0.5, 0.5, 0.25], 5).len();
    }
    let vec_ms = t_vec.elapsed().as_secs_f64() * 1000.0;
    let vec_ops = 200.0 / (vec_ms / 1000.0);

    let t_compact = Instant::now();
    db.compact().expect("compact");
    let compact_ms = t_compact.elapsed().as_secs_f64() * 1000.0;

    let t_drain = Instant::now();
    for i in 0..n {
        let id = RecordId::new("bench", &format!("item-{i:05}")).expect("id");
        assert!(db.delete(&id).expect("delete"));
    }
    let drain_ms = t_drain.elapsed().as_secs_f64() * 1000.0;
    let drain_ops = (n as f64) / (drain_ms / 1000.0);

    let remaining = db.scan_table("bench").expect("scan").len();
    assert_eq!(remaining, 0);

    println!("=== EARNEST-DB BENCHMARK ({n} docs) ===");
    println!("Fill (insert+WAL+FTS+Vec):  {fill_ms:.2} ms ({fill_ops:.0} ops/s)");
    println!("Relate (200 graph edges):   {rel_ms:.2} ms ({rel_ops:.0} ops/s)");
    println!("Point Get (1000 reads):     {get_ms:.2} ms ({get_ops:.0} ops/s)");
    println!("Query Where (20 scans):     {where_ms:.2} ms ({where_ops:.0} q/s, hits={where_hits})");
    println!("Graph BFS depth=5 (200x):   {bfs_ms:.2} ms ({bfs_ops:.0} q/s, nodes={bfs_nodes})");
    println!("FTS BM25 (200 queries):     {fts_ms:.2} ms ({fts_ops:.0} q/s, hits={hits_total})");
    println!("Vec Cosine (200 queries):   {vec_ms:.2} ms ({vec_ops:.0} q/s, hits={vec_total})");
    println!("Compact:                    {compact_ms:.2} ms");
    println!("Drain (delete+WAL+index):   {drain_ms:.2} ms ({drain_ops:.0} ops/s, remaining={remaining})");

    drop(db);
    let _ = std::fs::remove_dir_all(&dir);
}
