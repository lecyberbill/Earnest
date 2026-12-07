//! Serveur HTTP local + acteur à file d'attente MPSC (Single-Writer FIFO) pour `earnest-bcpe`
//! adossé à `earnest-db`, permettant à plusieurs clients (`earnest-ide`, `earnest-core`, MCP)
//! d'écrire sans contention ni erreur de verrou.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::mpsc::{self, Sender, SyncSender};
use std::thread;

use chrono::Utc;
use earnest_db::{RecordId, Value as DbValue};
use serde_json::{json, Value};

use crate::db::BcpeEarnestStore;
use crate::error::{KbError, KbResult};

enum KbOp {
    Health,
    ListProducts,
    ListEntries { product: Option<String>, query: Option<String> },
    CreateProduct { product_id: String, name: String, version: String },
    CreateEntry { payload: Value },
    UpdateEntry { payload: Value },
    DeleteEntry { entry_id: i64 },
    AnnotateEntry { payload: Value },
    SearchFts { query: String, limit: usize },
}

struct KbJob {
    op: KbOp,
    reply: SyncSender<(u16, Value)>,
}

/// File d'attente FIFO sérialisant toutes les opérations sur l'unique propriétaire d'`EarnestDb`.
#[derive(Clone)]
pub struct KbQueue {
    tx: Sender<KbJob>,
}

impl KbQueue {
    /// Démarre l'acteur propriétaire d'`EarnestDb` dans `bcpe_dir` (importe `sqlite_path` si vide).
    pub fn start(bcpe_dir: &Path, sqlite_path: Option<&Path>) -> KbResult<Self> {
        let store = BcpeEarnestStore::open(bcpe_dir)?;
        if let Some(sq) = sqlite_path {
            if sq.is_file()
                && store
                    .db()
                    .scan_table("entries")
                    .map(|v| v.is_empty())
                    .unwrap_or(false)
            {
                if let Ok(conn) = crate::db::open(sq) {
                    let _ = store.import_from_sqlite(&conn);
                }
            }
        }
        let (tx, rx) = mpsc::channel::<KbJob>();
        thread::spawn(move || {
            while let Ok(job) = rx.recv() {
                let res = handle_op(&store, job.op);
                let _ = job.reply.send(res);
            }
        });
        Ok(Self { tx })
    }

    fn call(&self, op: KbOp) -> (u16, Value) {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        if self
            .tx
            .send(KbJob {
                op,
                reply: reply_tx,
            })
            .is_err()
        {
            return (
                503,
                json!({"status": "error", "error": "Serveur file BCPE arrêté"}),
            );
        }
        reply_rx.recv().unwrap_or_else(|_| {
            (
                500,
                json!({"status": "error", "error": "Réponse file BCPE interrompue"}),
            )
        })
    }
}

fn db_val_to_str(v: Option<&DbValue>) -> String {
    v.and_then(|x| x.as_str()).unwrap_or("").to_string()
}

fn db_val_to_i64(v: Option<&DbValue>) -> i64 {
    v.and_then(|x| x.as_i64()).unwrap_or(0)
}

fn doc_to_entry_json(doc: &earnest_db::Document) -> Value {
    let g = |k: &str| doc.data.get(k);
    json!({
        "entry_id": db_val_to_i64(g("entry_id")),
        "product_id": db_val_to_str(g("product_id")),
        "subject_key": db_val_to_str(g("subject_key")),
        "kind": db_val_to_str(g("kind")),
        "title": db_val_to_str(g("title")),
        "symptom": db_val_to_str(g("symptom")),
        "cause": db_val_to_str(g("cause")),
        "correction": db_val_to_str(g("correction")),
        "example": db_val_to_str(g("example")),
        "status": db_val_to_str(g("status")),
        "source": db_val_to_str(g("source")),
        "created_at": db_val_to_str(g("created_at")),
        "updated_at": db_val_to_str(g("updated_at")),
        "use_count": db_val_to_i64(g("use_count")),
        "fail_count": db_val_to_i64(g("fail_count")),
    })
}

fn handle_op(store: &BcpeEarnestStore, op: KbOp) -> (u16, Value) {
    let db = store.db();
    match op {
        KbOp::Health => (
            200,
            json!({"status": "ok", "engine": "earnest-db", "queue": "mpsc-fifo"}),
        ),
        KbOp::ListProducts => match db.scan_table("products") {
            Ok(docs) => {
                let mut counts: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
                if let Ok(entries) = db.scan_table("entries") {
                    for e in entries {
                        let pid = db_val_to_str(e.data.get("product_id"));
                        let st = db_val_to_str(e.data.get("status"));
                        let c = counts.entry(pid).or_default();
                        match st.as_str() {
                            "valide" => c.0 += 1,
                            "a_revoir" => c.2 += 1,
                            _ => c.1 += 1,
                        }
                    }
                }
                let list: Vec<Value> = docs
                    .iter()
                    .map(|d| {
                        let pid = db_val_to_str(d.data.get("product_id"));
                        let (v, nt, ar) = counts.get(&pid).copied().unwrap_or((0, 0, 0));
                        json!({
                            "product_id": pid,
                            "name": db_val_to_str(d.data.get("name")),
                            "display_name": db_val_to_str(d.data.get("name")),
                            "current_version": db_val_to_str(d.data.get("current_version")),
                            "entry_count": v + nt + ar,
                            "counts": { "valide": v, "non_teste": nt, "a_revoir": ar }
                        })
                    })
                    .collect();
                (200, json!({"products": list}))
            }
            Err(e) => (500, json!({"status": "error", "error": e.to_string()})),
        },
        KbOp::ListEntries { product, query } => match db.scan_table("entries") {
            Ok(docs) => {
                let q_low = query.unwrap_or_default().trim().to_lowercase();
                let prod_f = product.unwrap_or_default().trim().to_string();
                let mut list: Vec<Value> = docs
                    .iter()
                    .filter(|d| {
                        if !prod_f.is_empty() && prod_f != "all" {
                            if db_val_to_str(d.data.get("product_id")) != prod_f {
                                return false;
                            }
                        }
                        if !q_low.is_empty() {
                            let hay = format!(
                                "{} {} {} {}",
                                db_val_to_str(d.data.get("title")),
                                db_val_to_str(d.data.get("symptom")),
                                db_val_to_str(d.data.get("correction")),
                                db_val_to_str(d.data.get("subject_key")),
                            )
                            .to_lowercase();
                            if !hay.contains(&q_low) {
                                return false;
                            }
                        }
                        true
                    })
                    .map(doc_to_entry_json)
                    .collect();
                list.sort_by(|a, b| {
                    b["entry_id"]
                        .as_i64()
                        .unwrap_or(0)
                        .cmp(&a["entry_id"].as_i64().unwrap_or(0))
                });
                let total = list.len();
                (200, json!({"entries": list, "total": total}))
            }
            Err(e) => (500, json!({"status": "error", "error": e.to_string()})),
        },
        KbOp::CreateProduct {
            product_id,
            name,
            version,
        } => {
            if product_id.trim().is_empty() {
                return (400, json!({"status": "error", "error": "product_id requis"}));
            }
            let Ok(rid) = RecordId::new("products", product_id.trim()) else {
                return (400, json!({"status": "error", "error": "product_id invalide"}));
            };
            let mut m = BTreeMap::new();
            m.insert("product_id".into(), DbValue::Str(product_id.trim().to_string()));
            m.insert(
                "name".into(),
                DbValue::Str(if name.trim().is_empty() {
                    product_id.trim().to_string()
                } else {
                    name.trim().to_string()
                }),
            );
            m.insert(
                "current_version".into(),
                DbValue::Str(if version.trim().is_empty() {
                    "1.0.0".to_string()
                } else {
                    version.trim().to_string()
                }),
            );
            match db.insert(rid, DbValue::Object(m)) {
                Ok(()) => (200, json!({"status": "CREATED", "product_id": product_id.trim()})),
                Err(e) => (500, json!({"status": "error", "error": e.to_string()})),
            }
        }
        KbOp::CreateEntry { payload } => {
            let pid = payload["product_id"].as_str().unwrap_or("earnest").trim();
            let kind = payload["kind"].as_str().unwrap_or("regle").trim();
            let title = payload["title"].as_str().unwrap_or("").trim();
            let correction = payload["correction"].as_str().unwrap_or("").trim();
            if title.is_empty() || correction.is_empty() {
                return (
                    400,
                    json!({"status": "error", "error": "titre et solution obligatoires"}),
                );
            }
            let eid = match db.next_id("entries") {
                Ok(n) => n as i64,
                Err(e) => return (500, json!({"status": "error", "error": e.to_string()})),
            };
            let now = Utc::now().to_rfc3339();
            let sk = payload["subject_key"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| format!("entry-{}", eid));
            let mut m = BTreeMap::new();
            m.insert("entry_id".into(), DbValue::Int(eid));
            m.insert("product_id".into(), DbValue::Str(pid.to_string()));
            m.insert("subject_key".into(), DbValue::Str(sk));
            m.insert("kind".into(), DbValue::Str(kind.to_string()));
            m.insert("title".into(), DbValue::Str(title.to_string()));
            m.insert(
                "symptom".into(),
                DbValue::Str(payload["symptom"].as_str().unwrap_or("").trim().to_string()),
            );
            m.insert(
                "cause".into(),
                DbValue::Str(payload["cause"].as_str().unwrap_or("").trim().to_string()),
            );
            m.insert("correction".into(), DbValue::Str(correction.to_string()));
            m.insert(
                "example".into(),
                DbValue::Str(payload["example"].as_str().unwrap_or("").trim().to_string()),
            );
            m.insert("status".into(), DbValue::Str("non_teste".to_string()));
            m.insert(
                "source".into(),
                DbValue::Str(payload["author"].as_str().unwrap_or("human_expert").to_string()),
            );
            m.insert("created_at".into(), DbValue::Str(now.clone()));
            m.insert("updated_at".into(), DbValue::Str(now));
            m.insert("use_count".into(), DbValue::Int(0));
            m.insert("fail_count".into(), DbValue::Int(0));

            let Ok(rid) = RecordId::new("entries", &eid.to_string()) else {
                return (500, json!({"status": "error", "error": "RecordId invalide"}));
            };
            match db.insert(rid.clone(), DbValue::Object(m)) {
                Ok(()) => {
                    if let Ok(prod_rid) = RecordId::new("products", pid) {
                        if db.get(&prod_rid).ok().flatten().is_none() {
                            let mut pm = BTreeMap::new();
                            pm.insert("product_id".into(), DbValue::Str(pid.to_string()));
                            pm.insert("name".into(), DbValue::Str(pid.to_string()));
                            pm.insert("current_version".into(), DbValue::Str("1.0.0".to_string()));
                            let _ = db.insert(prod_rid.clone(), DbValue::Object(pm));
                        }
                        let _ = db.relate(&rid, "belongs_to", &prod_rid, DbValue::Null);
                    }
                    (200, json!({"status": "CREATED", "entry_id": eid}))
                }
                Err(e) => (500, json!({"status": "error", "error": e.to_string()})),
            }
        }
        KbOp::UpdateEntry { payload } => {
            let eid = payload["entry_id"].as_i64().unwrap_or(0);
            let title = payload["title"].as_str().unwrap_or("").trim();
            let correction = payload["correction"].as_str().unwrap_or("").trim();
            if eid <= 0 || title.is_empty() || correction.is_empty() {
                return (
                    400,
                    json!({"status": "error", "error": "entry_id, titre et solution obligatoires"}),
                );
            }
            let Ok(rid) = RecordId::new("entries", &eid.to_string()) else {
                return (400, json!({"status": "error", "error": "entry_id invalide"}));
            };
            let existing = match db.get(&rid) {
                Ok(Some(d)) => d,
                Ok(None) => return (404, json!({"status": "error", "error": "Entrée introuvable"})),
                Err(e) => return (500, json!({"status": "error", "error": e.to_string()})),
            };
            let mut m = existing.data;
            // product_id reste immuable sur update
            if let Some(k) = payload["kind"].as_str() {
                m.insert("kind".into(), DbValue::Str(k.to_string()));
            }
            m.insert("title".into(), DbValue::Str(title.to_string()));
            m.insert(
                "symptom".into(),
                DbValue::Str(payload["symptom"].as_str().unwrap_or("").trim().to_string()),
            );
            m.insert(
                "cause".into(),
                DbValue::Str(payload["cause"].as_str().unwrap_or("").trim().to_string()),
            );
            m.insert("correction".into(), DbValue::Str(correction.to_string()));
            m.insert(
                "example".into(),
                DbValue::Str(payload["example"].as_str().unwrap_or("").trim().to_string()),
            );
            m.insert("updated_at".into(), DbValue::Str(Utc::now().to_rfc3339()));
            match db.insert(rid, DbValue::Object(m)) {
                Ok(()) => (200, json!({"status": "UPDATED", "entry_id": eid})),
                Err(e) => (500, json!({"status": "error", "error": e.to_string()})),
            }
        }
        KbOp::DeleteEntry { entry_id } => {
            if entry_id <= 0 {
                return (400, json!({"status": "error", "error": "entry_id invalide"}));
            }
            let Ok(rid) = RecordId::new("entries", &entry_id.to_string()) else {
                return (400, json!({"status": "error", "error": "entry_id invalide"}));
            };
            match db.delete(&rid) {
                Ok(true) => (200, json!({"status": "DELETED", "entry_id": entry_id})),
                Ok(false) => (404, json!({"status": "error", "error": "Entrée introuvable"})),
                Err(e) => (500, json!({"status": "error", "error": e.to_string()})),
            }
        }
        KbOp::AnnotateEntry { payload } => {
            let eid = payload["entry_id"].as_i64().unwrap_or(0);
            let raw_status = payload["status"]
                .as_str()
                .or_else(|| payload["action"].as_str())
                .unwrap_or("")
                .trim();
            let Ok(rid) = RecordId::new("entries", &eid.to_string()) else {
                return (400, json!({"status": "error", "error": "entry_id invalide"}));
            };
            let existing = match db.get(&rid) {
                Ok(Some(d)) => d,
                Ok(None) => return (404, json!({"status": "error", "error": "Entrée introuvable"})),
                Err(e) => return (500, json!({"status": "error", "error": e.to_string()})),
            };
            let mut m = existing.data;
            let new_status = match raw_status {
                "valide" | "approve" => "valide",
                "a_revoir" | "reject" => "a_revoir",
                "archive" => "archive",
                "non_teste" => "non_teste",
                _ => return (400, json!({"status": "error", "error": "statut/action invalide"})),
            };
            let now = Utc::now().to_rfc3339();
            m.insert("status".into(), DbValue::Str(new_status.to_string()));
            if new_status == "valide" {
                let by = payload["annotator"].as_str().unwrap_or("human_expert");
                m.insert("validated_by".into(), DbValue::Str(by.to_string()));
                m.insert("validated_at".into(), DbValue::Str(now.clone()));
            }
            m.insert("updated_at".into(), DbValue::Str(now));
            match db.insert(rid, DbValue::Object(m)) {
                Ok(()) => (200, json!({"status": "OK", "new_status": new_status})),
                Err(e) => (500, json!({"status": "error", "error": e.to_string()})),
            }
        }
        KbOp::SearchFts { query, limit } => {
            let hits: Vec<Value> = store
                .search_fts(&query, limit.max(1))
                .into_iter()
                .map(|h| json!({"id": h.doc.as_key(), "score": h.score}))
                .collect();
            (200, json!({"hits": hits}))
        }
    }
}

/// Lance le serveur HTTP local mono-propriétaire avec queue FIFO sur `addr`.
pub fn run_http_server(addr: &str, bcpe_dir: &Path, sqlite_path: Option<&Path>) -> KbResult<()> {
    let queue = KbQueue::start(bcpe_dir, sqlite_path)?;
    let listener = TcpListener::bind(addr).map_err(KbError::Io)?;
    if let Ok(local) = listener.local_addr() {
        eprintln!("[earnest-bcpe] HTTP + queue MPSC sur http://{} (earnest-db)", local);
    }
    serve_listener(listener, queue)
}

pub fn serve_listener(listener: TcpListener, queue: KbQueue) -> KbResult<()> {
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let q = queue.clone();
        thread::spawn(move || handle_http_conn(stream, &q));
    }
    Ok(())
}

fn parse_query_param<'a>(query: &'a str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == key {
                return Some(v.replace('+', " "));
            }
        }
    }
    None
}

fn handle_http_conn(mut stream: TcpStream, queue: &KbQueue) {
    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });
    let mut req_line = String::new();
    if reader.read_line(&mut req_line).unwrap_or(0) == 0 {
        return;
    }
    let parts: Vec<&str> = req_line.split_whitespace().collect();
    if parts.len() < 2 {
        return;
    }
    let method = parts[0];
    let target = parts[1];
    let (path, query) = target.split_once('?').unwrap_or((target, ""));

    let mut content_len: usize = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let tr = line.trim();
        if tr.is_empty() {
            break;
        }
        if let Some((k, v)) = tr.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                content_len = v.trim().parse().unwrap_or(0);
            }
        }
    }

    let mut body = vec![0u8; content_len.min(4 * 1024 * 1024)];
    if !body.is_empty() && reader.read_exact(&mut body).is_err() {
        return;
    }
    let payload: Value = if body.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&body).unwrap_or_else(|_| json!({}))
    };

    let (status, resp_json) = match (method, path) {
        ("GET", "/health") => queue.call(KbOp::Health),
        ("GET", "/products") => queue.call(KbOp::ListProducts),
        ("GET", "/entries") => queue.call(KbOp::ListEntries {
            product: parse_query_param(query, "product"),
            query: parse_query_param(query, "q"),
        }),
        ("GET", "/search") => queue.call(KbOp::SearchFts {
            query: parse_query_param(query, "q").unwrap_or_default(),
            limit: parse_query_param(query, "limit")
                .and_then(|s| s.parse().ok())
                .unwrap_or(10),
        }),
        ("POST", "/products/create") => queue.call(KbOp::CreateProduct {
            product_id: payload["product_id"].as_str().unwrap_or("").to_string(),
            name: payload["name"].as_str().unwrap_or("").to_string(),
            version: payload["current_version"].as_str().unwrap_or("1.0.0").to_string(),
        }),
        ("POST", "/entries/create") => queue.call(KbOp::CreateEntry { payload }),
        ("POST", "/entries/update") => queue.call(KbOp::UpdateEntry { payload }),
        ("POST", "/entries/delete") => queue.call(KbOp::DeleteEntry {
            entry_id: payload["entry_id"].as_i64().unwrap_or(0),
        }),
        ("POST", "/entries/annotate") => queue.call(KbOp::AnnotateEntry { payload }),
        _ => (404, json!({"status": "error", "error": "Route introuvable"})),
    };

    let body_str = resp_json.to_string();
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        503 => "Service Unavailable",
        _ => "Internal Server Error",
    };
    let head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        status,
        reason,
        body_str.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body_str.as_bytes());
    let _ = stream.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_serializes_concurrent_http_clients_without_errors() {
        let dir = tempfile::tempdir().expect("tempdir");
        let queue = KbQueue::start(&dir.path().join("bcpe_db"), None).expect("queue start");
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().unwrap();
        let q_srv = queue.clone();
        thread::spawn(move || {
            let _ = serve_listener(listener, q_srv);
        });

        let results = thread::scope(|s| {
            let mut hs = Vec::new();
            for t in 0..8 {
                hs.push(s.spawn(move || {
                    for i in 0..5 {
                        let mut stream = TcpStream::connect(addr).expect("connect");
                        let body = json!({
                            "product_id": "rust",
                            "kind": "regle",
                            "title": format!("Rule t{t}-i{i}"),
                            "correction": "Use File::try_lock"
                        })
                        .to_string();
                        let req = format!(
                            "POST /entries/create HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        stream.write_all(req.as_bytes()).unwrap();
                        let mut resp = String::new();
                        stream.read_to_string(&mut resp).unwrap();
                        assert!(resp.starts_with("HTTP/1.1 200 OK"), "unexpected resp: {resp}");
                        assert!(resp.contains("\"CREATED\""), "missing CREATED: {resp}");
                    }
                }));
            }
            hs.into_iter().map(|h| h.join()).collect::<Vec<_>>()
        });
        assert!(results.iter().all(|r| r.is_ok()));

        let (st, entries_val) = queue.call(KbOp::ListEntries {
            product: None,
            query: None,
        });
        assert_eq!(st, 200);
        assert_eq!(entries_val["entries"].as_array().unwrap().len(), 40);
    }
}
