pub mod assets;

use std::sync::Arc;
use std::thread;
use std::path::PathBuf;
use std::fs;
use tiny_http::{Server, Response, Header, Method};
use serde_json::Value;

use assets::Asset;
use crate::db::connection::{get_connection, init_db};
use crate::db::memories::MemoryService;
use crate::llm::router::LLMRouter;
use crate::engine::react::ReActEngine;
use crate::tools::get_ide_tools_schemas;
use crate::tools::fs::{write_file, rename_file_or_dir, delete_file_or_dir, create_directory};
use crate::tools::search::{grep_search, list_files, list_directory_entries};
use crate::tools::git::{get_git_status, get_git_diff, git_commit};
use crate::tools::diagnostics::run_project_diagnostics;

pub fn start_http_server(host: &str, port: u16) {
    let addr = format!("{}:{}", host, port);
    let server = Arc::new(Server::http(&addr).expect("Impossible de lier le serveur Earnest IDE"));
    println!("🦀 Earnest IDE Server actif sur http://{}", addr);

    init_db(None).ok();
    std::thread::spawn(ensure_bcpe_http_daemon);

    for req in server.incoming_requests() {
        thread::spawn(move || {
            handle_request(req);
        });
    }
}

fn parse_query(url: &str) -> (String, std::collections::HashMap<String, String>) {
    let mut parts = url.splitn(2, '?');
    let path = parts.next().unwrap_or("/").to_string();
    let mut map = std::collections::HashMap::new();
    if let Some(q) = parts.next() {
        for pair in q.split('&') {
            let mut kv = pair.splitn(2, '=');
            if let Some(k) = kv.next() {
                let v = kv.next().unwrap_or("");
                map.insert(k.to_string(), url_decode(v));
            }
        }
    }
    (path, map)
}

fn url_decode(s: &str) -> String {
    let mut bytes = Vec::new();
    let mut chars = s.bytes();
    while let Some(b) = chars.next() {
        if b == b'%' {
            if let (Some(h1), Some(h2)) = (chars.next(), chars.next()) {
                if let Ok(val) = u8::from_str_radix(&format!("{}{}", h1 as char, h2 as char), 16) {
                    bytes.push(val);
                }
            }
        } else if b == b'+' {
            bytes.push(b' ');
        } else {
            bytes.push(b);
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn handle_request(mut req: tiny_http::Request) {
    let raw_url = req.url().to_string();
    let (path, query) = parse_query(&raw_url);

    let json_header = Header::from_bytes(&b"Content-Type"[..], &b"application/json; charset=utf-8"[..]).unwrap();
    let cors_header = Header::from_bytes(&b"Access-Control-Allow-Origin"[..], &b"*"[..]).unwrap();
    let cors_methods = Header::from_bytes(&b"Access-Control-Allow-Methods"[..], &b"GET, POST, OPTIONS"[..]).unwrap();
    let cors_headers = Header::from_bytes(&b"Access-Control-Allow-Headers"[..], &b"Content-Type"[..]).unwrap();

    let method = req.method().clone();

    if method == Method::Options {
        let resp = Response::empty(204)
            .with_header(cors_header)
            .with_header(cors_methods)
            .with_header(cors_headers);
        req.respond(resp).ok();
        return;
    }

    // 1. ENDPOINTS GET
    if method == Method::Get {
        if path == "/api/ide/tree" {
            let root = query.get("root").map(|s| s.as_str()).unwrap_or(".");
            match list_directory_entries(root) {
                Ok(val) => {
                    let resp = Response::from_string(val.to_string()).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({"error": e}).to_string()).with_status_code(400).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
            }
            return;
        }

        if path == "/api/ide/all_files" {
            let root = query.get("root").map(|s| s.as_str()).unwrap_or(".");
            match list_files(root, Some(8)) {
                Ok(val) => {
                    let resp = Response::from_string(val.to_string()).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({"error": e}).to_string()).with_status_code(400).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
            }
            return;
        }

        if path == "/api/ide/git/status" {
            let root = query.get("root").map(|s| s.as_str()).unwrap_or(".");
            match get_git_status(root) {
                Ok(val) => {
                    let resp = Response::from_string(val.to_string()).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({"error": e}).to_string()).with_status_code(400).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
            }
            return;
        }

        if path == "/api/ide/git/diff" {
            let root = query.get("root").map(|s| s.as_str()).unwrap_or(".");
            let file = query.get("file").map(|s| s.as_str());
            match get_git_diff(root, file) {
                Ok(val) => {
                    let resp = Response::from_string(val.to_string()).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({"error": e}).to_string()).with_status_code(400).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
            }
            return;
        }

        if path == "/api/ide/diagnostics" {
            let root = query.get("root").map(|s| s.as_str()).unwrap_or(".");
            match run_project_diagnostics(root) {
                Ok(val) => {
                    let resp = Response::from_string(val.to_string()).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({"error": e}).to_string()).with_status_code(400).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
            }
            return;
        }

        if path == "/api/ide/file" {
            let file_path = query.get("path").map(|s| s.as_str()).unwrap_or("");
            let p = std::path::Path::new(file_path);
            if let Ok(metadata) = std::fs::metadata(p) {
                // Plafond de 10 Mo pour éviter de saturer la mémoire du navigateur sur gros binaires/fichiers
                if metadata.len() > 10 * 1024 * 1024 {
                    let resp = Response::from_string(serde_json::json!({
                        "error": format!("Fichier trop volumineux ({:.2} Mo). La limite d'édition directe est de 10 Mo.", metadata.len() as f64 / 1_048_576.0)
                    }).to_string()).with_status_code(413).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                    return;
                }
            }
            match std::fs::read_to_string(file_path) {
                Ok(content) => {
                    let mtime = std::fs::metadata(file_path).and_then(|m| m.modified()).map(|t| {
                        t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
                    }).unwrap_or(0);
                    let resp = Response::from_string(serde_json::json!({"path": file_path, "content": content, "mtime": mtime}).to_string())
                        .with_header(json_header)
                        .with_header(cors_header);
                    req.respond(resp).ok();
                }
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({"error": e.to_string()}).to_string())
                        .with_status_code(404)
                        .with_header(json_header)
                        .with_header(cors_header);
                    req.respond(resp).ok();
                }
            }
            return;
        }

        if path == "/api/ide/file/status" {
            let file_path = query.get("path").map(|s| s.as_str()).unwrap_or("");
            if file_path.is_empty() {
                let resp = Response::from_string(serde_json::json!({"error": "path manquant"}).to_string())
                    .with_status_code(400)
                    .with_header(json_header)
                    .with_header(cors_header);
                req.respond(resp).ok();
                return;
            }

            let mtime = std::fs::metadata(file_path).and_then(|m| m.modified()).map(|t| {
                t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
            }).unwrap_or(0);

            let resp = Response::from_string(serde_json::json!({
                "path": file_path,
                "exists": std::path::Path::new(file_path).exists(),
                "mtime": mtime
            }).to_string())
            .with_header(json_header)
            .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/tools" {
            let tools = get_ide_tools_schemas();
            let resp = Response::from_string(serde_json::json!(tools).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/models" || path == "/api/model_providers" {
            let conn = get_connection(None).unwrap();
            let mut list = Vec::new();
            if let Ok(mut stmt) = conn.prepare("SELECT id, name, provider_type, base_url, model, (api_key IS NOT NULL AND api_key != '') as has_key, is_enabled, priority, api_key FROM model_providers ORDER BY priority ASC, created_at ASC") {
                if let Ok(rows) = stmt.query_map([], |row| {
                    let id: String = row.get(0)?;
                    let name: String = row.get(1)?;
                    let provider_type: String = row.get(2)?;
                    let base_url: String = row.get(3)?;
                    let model: String = row.get(4)?;
                    let has_key = row.get::<_, i32>(5)? == 1;
                    let is_enabled = row.get::<_, i32>(6)? == 1;
                    let priority: i32 = row.get(7)?;
                    let api_key: Option<String> = row.get(8)?;

                    // Ping rapide avec timeout court (600ms) pour refléter l'état réel (en ligne vs hors-ligne)
                    let is_online = if is_enabled {
                        let ping_client = reqwest::blocking::Client::builder()
                            .timeout(std::time::Duration::from_millis(600))
                            .build()
                            .unwrap_or_else(|_| reqwest::blocking::Client::new());
                        let ping_url = if provider_type == "ollama" {
                            format!("{}/api/tags", base_url.trim_end_matches('/'))
                        } else {
                            let b = base_url.trim().trim_end_matches('/');
                            if b.ends_with("/v1") || b.contains("/v1/") {
                                format!("{b}/models")
                            } else {
                                format!("{b}/v1/models")
                            }
                        };
                        let mut req = ping_client.get(&ping_url);
                        if let Some(ref k) = api_key {
                            req = req.header("Authorization", format!("Bearer {}", k));
                        }
                        req.send().map(|res| res.status().is_success()).unwrap_or(false)
                    } else {
                        false
                    };

                    Ok(serde_json::json!({
                        "id": id,
                        "name": name,
                        "provider_type": provider_type,
                        "base_url": base_url,
                        "model": model,
                        "has_key": has_key,
                        "is_enabled": is_enabled,
                        "is_online": is_online,
                        "priority": priority
                    }))
                }) {
                    for r in rows.flatten() {
                        list.push(r);
                    }
                }
            }
            let resp = Response::from_string(serde_json::json!(list).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/settings" {
            let conn = get_connection(None).unwrap();
            let mut settings = serde_json::Map::new();
            if let Ok(mut stmt) = conn.prepare("SELECT key, value, is_secret FROM app_settings") {
                if let Ok(rows) = stmt.query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, i32>(2)? == 1))
                }) {
                    for r in rows.flatten() {
                        let (k, v, is_secret) = r;
                        settings.insert(k, serde_json::json!(if is_secret { "***" } else { &v }));
                    }
                }
            }
            let resp = Response::from_string(serde_json::json!(settings).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/mcp/servers" {
            let conn = get_connection(None).unwrap();
            let servers_json = conn.query_row("SELECT value FROM app_settings WHERE key = 'mcp_servers_config'", [], |r| r.get::<_, String>(0))
                .unwrap_or_else(|_| "[]".to_string());
            let servers: Value = serde_json::from_str(&servers_json).unwrap_or_else(|_| serde_json::json!([]));
            let resp = Response::from_string(servers.to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/memories" {
            let conn = get_connection(None).unwrap();
            let project = query.get("project").map(|s| s.as_str()).unwrap_or("earnest_ide");
            let mem = MemoryService::new(&conn);
            let items = mem.list_memories(project).unwrap_or_default();
            let resp = Response::from_string(serde_json::json!(items).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/pty/stream" {
            let pty_id = query.get("id").cloned().unwrap_or_else(|| "term-1".to_string());
            let cols = query.get("cols").and_then(|s| s.parse::<u16>().ok()).unwrap_or(100);
            let rows = query.get("rows").and_then(|s| s.parse::<u16>().ok()).unwrap_or(24);
            let (snapshot, rx) = match crate::pty::PtyManager::global().subscribe(&pty_id, cols, rows) {
                Ok(v) => v,
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({"error": e}).to_string())
                        .with_status_code(500)
                        .with_header(json_header)
                        .with_header(cors_header);
                    req.respond(resp).ok();
                    return;
                }
            };

            use std::io::Write;
            let mut raw = req.into_writer();
            if write!(
                raw,
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nCache-Control: no-cache\r\nConnection: close\r\nAccess-Control-Allow-Origin: *\r\n\r\n: connected\n\n"
            ).is_err() || raw.flush().is_err() {
                return;
            }
            if !snapshot.is_empty() {
                let msg = serde_json::json!({"b64": crate::pty::encode_base64(&snapshot)});
                if writeln!(raw, "data: {}\n", msg).is_err() || raw.flush().is_err() {
                    return;
                }
            }
            loop {
                match rx.recv_timeout(std::time::Duration::from_secs(15)) {
                    Ok(chunk) => {
                        let msg = serde_json::json!({"b64": crate::pty::encode_base64(&chunk)});
                        if writeln!(raw, "data: {}\n", msg).is_err() || raw.flush().is_err() {
                            break;
                        }
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                        if writeln!(raw, ": keepalive\n").is_err() || raw.flush().is_err() {
                            break;
                        }
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
            return;
        }

        if path == "/api/ide/logs" {
            let since = query
                .get("since")
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            let logs = crate::engine::react::get_live_logs(since);
            let resp = Response::from_string(serde_json::to_string(&logs).unwrap_or_else(|_| "[]".to_string()))
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/lsp/catalog" {
            let conn = get_connection(None).ok();
            let read_bool = |key: &str, default: bool| -> bool {
                conn.as_ref()
                    .and_then(|c| c.query_row("SELECT value FROM app_settings WHERE key = ?", [key], |r| r.get::<_, String>(0)).ok())
                    .map(|v| v != "false" && v != "0")
                    .unwrap_or(default)
            };
            let out = serde_json::json!({
                "enabled": read_bool("lsp_enabled", true),
                "auto_prompt": read_bool("lsp_auto_prompt", true),
                "servers": crate::lsp::client::LspManager::global().status_list(),
            });
            let resp = Response::from_string(out.to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/lsp/status" {
            let lang = query.get("lang").map(|s| s.as_str()).unwrap_or("");
            let conn = get_connection(None).ok();
            let read_bool = |key: &str, default: bool| -> bool {
                conn.as_ref()
                    .and_then(|c| c.query_row("SELECT value FROM app_settings WHERE key = ?", [key], |r| r.get::<_, String>(0)).ok())
                    .map(|v| v != "false" && v != "0")
                    .unwrap_or(default)
            };
            let enabled = read_bool("lsp_enabled", true);
            let auto_prompt = read_bool("lsp_auto_prompt", true);
            let out = if let Some(entry) = crate::lsp::client::catalog_for(lang) {
                let installed = crate::lsp::client::resolve_lsp_command(entry).is_some();
                serde_json::json!({
                    "language": lang,
                    "supported": true,
                    "installed": installed,
                    "display_name": entry.display_name,
                    "binary": entry.binary,
                    "install_cmd": entry.install_cmd,
                    "enabled": enabled,
                    "auto_prompt": auto_prompt,
                })
            } else {
                serde_json::json!({
                    "language": lang,
                    "supported": false,
                    "installed": false,
                    "enabled": enabled,
                    "auto_prompt": auto_prompt,
                })
            };
            let resp = Response::from_string(out.to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/stats/deliveries" {
            let exclude_default = query.get("exclude_default").map(|v| v == "true" || v == "1").unwrap_or(true);
            let conn = match get_connection(None) {
                Ok(c) => c,
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({"error": e.to_string()}).to_string())
                        .with_status_code(500).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                    return;
                }
            };
            let sql = if exclude_default {
                "SELECT project_id, COALESCE(status,''), COALESCE(model,''), COALESCE(total_tokens,0), COALESCE(duration_ms,0), COALESCE(created_at,'') FROM runs WHERE project_id <> 'default_workspace'"
            } else {
                "SELECT project_id, COALESCE(status,''), COALESCE(model,''), COALESCE(total_tokens,0), COALESCE(duration_ms,0), COALESCE(created_at,'') FROM runs"
            };
            #[derive(Default)]
            struct Acc {
                runs: usize,
                success: usize,
                failed: usize,
                awaiting: usize,
                running: usize,
                tokens: i64,
                duration_ms: i64,
                models: std::collections::BTreeMap<String, usize>,
                first_run: String,
                last_run: String,
            }
            let mut by_proj: std::collections::BTreeMap<String, Acc> = std::collections::BTreeMap::new();
            let mut global_models: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
            if let Ok(mut stmt) = conn.prepare(sql) {
                if let Ok(rows) = stmt.query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, i64>(4)?,
                        r.get::<_, String>(5)?,
                    ))
                }) {
                    for row in rows.flatten() {
                        let (pid, status, model, tok, dur, created) = row;
                        let acc = by_proj.entry(pid).or_default();
                        acc.runs += 1;
                        match status.as_str() {
                            "success" => acc.success += 1,
                            "failed" => acc.failed += 1,
                            "awaiting_approval" => acc.awaiting += 1,
                            "running" => acc.running += 1,
                            _ => {}
                        }
                        acc.tokens += tok;
                        acc.duration_ms += dur;
                        if !model.is_empty() && model != "earnest-ide-engine" && model != "rust-react-engine" {
                            *acc.models.entry(model.clone()).or_insert(0) += 1;
                            *global_models.entry(model).or_insert(0) += 1;
                        }
                        if !created.is_empty() {
                            if acc.first_run.is_empty() || created < acc.first_run { acc.first_run = created.clone(); }
                            if acc.last_run.is_empty() || created > acc.last_run { acc.last_run = created; }
                        }
                    }
                }
            }
            let mut projects: Vec<serde_json::Value> = Vec::with_capacity(by_proj.len());
            let mut delivered_count = 0usize;
            let mut delivered_tokens = 0i64;
            let mut total_runs = 0usize;
            for (pid, acc) in &by_proj {
                let delivered = acc.success > 0;
                if delivered {
                    delivered_count += 1;
                    delivered_tokens += acc.tokens;
                }
                total_runs += acc.runs;
                let primary_model = acc.models.iter().max_by_key(|(_, c)| *c).map(|(m, _)| m.clone());
                projects.push(serde_json::json!({
                    "project_id": pid,
                    "delivered": delivered,
                    "runs": acc.runs,
                    "success": acc.success,
                    "failed": acc.failed,
                    "awaiting": acc.awaiting,
                    "running": acc.running,
                    "tokens": acc.tokens,
                    "duration_ms": acc.duration_ms,
                    "primary_model": primary_model,
                    "first_run": acc.first_run,
                    "last_run": acc.last_run,
                }));
            }
            projects.sort_by(|a, b| b["last_run"].as_str().unwrap_or("").cmp(a["last_run"].as_str().unwrap_or("")));
            let total_projects = projects.len();
            let avg_tokens_per_delivered = if delivered_count > 0 { delivered_tokens as f64 / delivered_count as f64 } else { 0.0 };
            let avg_runs_per_project = if total_projects > 0 { total_runs as f64 / total_projects as f64 } else { 0.0 };
            let out = serde_json::json!({
                "summary": {
                    "total_projects": total_projects,
                    "delivered_projects": delivered_count,
                    "undelivered_projects": total_projects.saturating_sub(delivered_count),
                    "avg_tokens_per_delivered": avg_tokens_per_delivered,
                    "avg_runs_per_project": avg_runs_per_project,
                    "models": global_models,
                },
                "projects": projects,
            });
            let resp = Response::from_string(out.to_string()).with_header(json_header).with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/stats/project" {
            let pid = query.get("project_id").map(|s| s.as_str()).unwrap_or("");
            if pid.is_empty() {
                let resp = Response::from_string(serde_json::json!({"error": "project_id requis"}).to_string())
                    .with_status_code(400).with_header(json_header).with_header(cors_header);
                req.respond(resp).ok();
                return;
            }
            let conn = match get_connection(None) {
                Ok(c) => c,
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({"error": e.to_string()}).to_string())
                        .with_status_code(500).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                    return;
                }
            };
            let mut runs = Vec::new();
            if let Ok(mut stmt) = conn.prepare(
                "SELECT id, COALESCE(status,''), COALESCE(model,''), COALESCE(total_tokens,0), COALESCE(duration_ms,0), COALESCE(created_at,''), substr(COALESCE(prompt,''), 1, 160) FROM runs WHERE project_id = ?1 ORDER BY rowid DESC LIMIT 100"
            ) {
                if let Ok(rows) = stmt.query_map([pid], |r| {
                    Ok(serde_json::json!({
                        "id": r.get::<_, String>(0)?,
                        "status": r.get::<_, String>(1)?,
                        "model": r.get::<_, String>(2)?,
                        "tokens": r.get::<_, i64>(3)?,
                        "duration_ms": r.get::<_, i64>(4)?,
                        "created_at": r.get::<_, String>(5)?,
                        "prompt": r.get::<_, String>(6)?,
                    }))
                }) {
                    for row in rows.flatten() {
                        runs.push(row);
                    }
                }
            }
            let resp = Response::from_string(serde_json::json!({"project_id": pid, "runs": runs}).to_string())
                .with_header(json_header).with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/feature/reset" {
            let ws_root = query
                .get("workspace")
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from(".")));
            let ide_dir = ws_root.join(".ide");
            if ide_dir.exists() {
                let _ = std::fs::remove_dir_all(&ide_dir);
            }
            if let Ok(conn) = get_connection(None) {
                let ws_str = ws_root.to_string_lossy().to_string();
                let reset_key = format!("feature_reset_at:{}", ws_str);
                let _ = conn.execute(
                    "INSERT INTO app_settings (key, value, is_secret, updated_at) VALUES (?1, CURRENT_TIMESTAMP, 0, CURRENT_TIMESTAMP) ON CONFLICT(key) DO UPDATE SET value = CURRENT_TIMESTAMP, updated_at = CURRENT_TIMESTAMP",
                    rusqlite::params![reset_key],
                );
            }
            let resp = serde_json::json!({ "status": "ok" });
            req.respond(Response::from_string(resp.to_string()).with_header(json_header).with_header(cors_header)).ok();
            return;
        }

        if path == "/api/ide/doctor" {
            let ws_root = query
                .get("workspace")
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from(".")));
            let exe = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.join("earnest-doctor.exe")))
                .filter(|p| p.is_file())
                .unwrap_or_else(|| {
                    let dev = std::path::PathBuf::from(r"D:\Projet\earnest-doctor\target\release\earnest-doctor.exe");
                    if dev.is_file() { dev } else { std::path::PathBuf::from("earnest-doctor") }
                });
            let resp = match crate::hidden_command(exe.to_string_lossy().as_ref())
                .arg("--path")
                .arg(&ws_root)
                .arg("--format")
                .arg("json")
                .output()
            {
                Ok(out) => {
                    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
                    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
                    let report = serde_json::from_str::<serde_json::Value>(&stdout)
                        .unwrap_or_else(|_| serde_json::Value::String(stdout));
                    serde_json::json!({
                        "status": if out.status.success() { "ok" } else { "fail" },
                        "exit_code": out.status.code(),
                        "report": report,
                        "stderr": stderr
                    })
                }
                Err(e) => serde_json::json!({
                    "status": "error",
                    "error": format!("Impossible de lancer earnest-doctor: {}", e)
                }),
            };
            req.respond(Response::from_string(resp.to_string()).with_header(json_header).with_header(cors_header)).ok();
            return;
        }

        if path == "/api/ide/update/check" {
            let current = env!("CARGO_PKG_VERSION");
            let mut latest: Option<String> = None;
            let mut download_url: Option<String> = None;
            let mut release_notes = String::new();

            if let Ok(client) = reqwest::blocking::Client::builder()
                .timeout(std::time::Duration::from_secs(4))
                .user_agent("earnest-ide")
                .build()
            {
                if let Ok(resp) = client
                    .get("https://api.github.com/repos/lecyberbill/Earnest/releases/latest")
                    .send()
                {
                    if resp.status().is_success() {
                        if let Ok(j) = resp.json::<serde_json::Value>() {
                            if let Some(tag) = j["tag_name"].as_str() {
                                latest = Some(tag.trim_start_matches('v').to_string());
                            }
                            release_notes = j["body"].as_str().unwrap_or("").chars().take(400).collect();
                            if let Some(assets) = j["assets"].as_array() {
                                for a in assets {
                                    let name = a["name"].as_str().unwrap_or("");
                                    if name.ends_with(".exe") || name.ends_with(".zip") {
                                        download_url = a["browser_download_url"].as_str().map(str::to_string);
                                        if name.ends_with(".exe") {
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            if latest.is_none() {
                let local_meta = std::path::Path::new(r"P:\Documents\EARNEST_SUITE\version.json");
                if let Ok(raw) = std::fs::read_to_string(local_meta) {
                    if let Ok(j) = serde_json::from_str::<serde_json::Value>(&raw) {
                        latest = j["version"].as_str().map(|s| s.trim_start_matches('v').to_string());
                        download_url = j["download_url"].as_str().map(str::to_string);
                        release_notes = j["notes"].as_str().unwrap_or("").to_string();
                    }
                }
            }

            let update_available = latest
                .as_deref()
                .map(|l| is_newer_semver(l, current))
                .unwrap_or(false);

            let out = serde_json::json!({
                "current_version": current,
                "latest_version": latest,
                "update_available": update_available,
                "download_url": download_url,
                "release_notes": release_notes,
            });
            let resp = Response::from_string(out.to_string()).with_header(json_header).with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/atlas/file" {
            let root = query.get("root").map(|s| s.as_str()).unwrap_or(".");
            let file_path = query.get("path").map(|s| s.as_str()).unwrap_or("");
            let Some(lang) = crate::lsp::client::detect_lang_for_path(file_path) else {
                let resp = Response::from_string(serde_json::json!({
                    "file": file_path,
                    "symbols": [],
                    "error": "Langage non supporté par l'atlas LSP pour ce fichier."
                }).to_string()).with_header(json_header).with_header(cors_header);
                req.respond(resp).ok();
                return;
            };
            let code = match fs::read_to_string(file_path) {
                Ok(c) => c,
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({
                        "file": file_path,
                        "symbols": [],
                        "error": format!("Lecture fichier impossible: {}", e)
                    }).to_string()).with_status_code(404).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                    return;
                }
            };
            let out = match crate::lsp::client::LspManager::global().document_symbols(lang, root, file_path, &code) {
                Ok(symbols) => serde_json::json!({ "file": file_path, "language": lang, "symbols": symbols }),
                Err(err) => serde_json::json!({ "file": file_path, "language": lang, "symbols": [], "error": err }),
            };
            let resp = Response::from_string(out.to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/checkpoints" {
            let ws_root = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
            let mut ids = Vec::new();
            if ws_root.join(".git").exists() {
                if let Ok(out) = crate::hidden_command("git")
                    .args(["for-each-ref", "--format=%(refname:short)", "refs/earnest/checkpoints/"])
                    .current_dir(&ws_root)
                    .output()
                {
                    let txt = String::from_utf8_lossy(&out.stdout);
                    for line in txt.lines() {
                        if let Some(run_id) = line.trim().strip_prefix("earnest/checkpoints/") {
                            ids.push(run_id.to_string());
                        }
                    }
                }
            }
            let resp = Response::from_string(serde_json::json!({ "checkpoints": ids }).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/history" {
            let conn = get_connection(None).unwrap();
            let project = query.get("project").map(|s| s.as_str()).unwrap_or("earnest_ide");
            let mut list = Vec::new();
            if let Ok(mut stmt) = conn.prepare("SELECT id, prompt, status, model, total_tokens, duration_ms, created_at FROM runs WHERE project_id = ? ORDER BY created_at DESC, rowid DESC LIMIT 20") {
                if let Ok(rows) = stmt.query_map([project], |row| {
                    Ok(serde_json::json!({
                        "id": row.get::<_, String>(0)?,
                        "prompt": row.get::<_, String>(1)?,
                        "status": row.get::<_, String>(2)?,
                        "model": row.get::<_, String>(3)?,
                        "total_tokens": row.get::<_, Option<i64>>(4)?.unwrap_or(0),
                        "duration_ms": row.get::<_, Option<i64>>(5)?.unwrap_or(0),
                        "created_at": row.get::<_, Option<String>>(6)?.unwrap_or_default()
                    }))
                }) {
                    for r in rows.flatten() {
                        list.push(r);
                    }
                }
            }
            let resp = Response::from_string(serde_json::json!(list).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/run_detail" {
            let conn = get_connection(None).unwrap();
            let run_id = query.get("run_id").map(|s| s.as_str()).unwrap_or("");
            let mut traces = Vec::new();
            if let Ok(mut stmt) = conn.prepare("SELECT step_order, step_type, tool_name, payload, created_at FROM run_traces WHERE run_id = ? ORDER BY step_order ASC") {
                if let Ok(rows) = stmt.query_map([run_id], |row| {
                    Ok(serde_json::json!({
                        "step_order": row.get::<_, i64>(0)?,
                        "step_type": row.get::<_, String>(1)?,
                        "tool_name": row.get::<_, Option<String>>(2)?,
                        "payload": row.get::<_, String>(3)?,
                        "created_at": row.get::<_, Option<String>>(4)?.unwrap_or_default()
                    }))
                }) {
                    for r in rows.flatten() {
                        traces.push(r);
                    }
                }
            }
            let resp = Response::from_string(serde_json::json!({
                "run_id": run_id,
                "traces": traces
            }).to_string())
            .with_header(json_header)
            .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/runs/recent" {
            let project = query.get("project").map(|s| s.as_str()).unwrap_or("");
            let limit = query.get("limit").and_then(|s| s.parse::<i64>().ok()).unwrap_or(5).clamp(1, 50);
            let offset = query.get("offset").and_then(|s| s.parse::<i64>().ok()).unwrap_or(0).max(0);
            let conn = get_connection(None).unwrap();
            let mut items = Vec::new();
            let sql = if project.is_empty() {
                "SELECT id, project_id, prompt, final_answer, status, total_tokens, duration_ms, created_at FROM runs ORDER BY rowid DESC LIMIT ?1 OFFSET ?2"
            } else {
                "SELECT id, project_id, prompt, final_answer, status, total_tokens, duration_ms, created_at FROM runs WHERE project_id = ?1 ORDER BY rowid DESC LIMIT ?2 OFFSET ?3"
            };
            if let Ok(mut stmt) = conn.prepare(sql) {
                let mapper = |row: &rusqlite::Row| {
                    Ok(serde_json::json!({
                        "id": row.get::<_, String>(0)?,
                        "project_id": row.get::<_, String>(1)?,
                        "prompt": row.get::<_, String>(2)?,
                        "final_answer": row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                        "status": row.get::<_, String>(4)?,
                        "total_tokens": row.get::<_, Option<i64>>(5)?.unwrap_or(0),
                        "duration_ms": row.get::<_, Option<i64>>(6)?.unwrap_or(0),
                        "created_at": row.get::<_, Option<String>>(7)?.unwrap_or_default(),
                    }))
                };
                let rows = if project.is_empty() {
                    stmt.query_map(rusqlite::params![limit, offset], mapper)
                } else {
                    stmt.query_map(rusqlite::params![project, limit, offset], mapper)
                };
                if let Ok(r_iter) = rows {
                    for r in r_iter.flatten() {
                        items.push(r);
                    }
                }
            }
            items.reverse();
            let resp = Response::from_string(serde_json::json!({"runs": items}).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/kv_state" {
            let wal_path = std::path::Path::new(".ide").join("ide_state.wal");
            let key = req.url().split("key=").nth(1).unwrap_or("").split('&').next().unwrap_or("");
            let key_decoded = urlencoding::decode(key).unwrap_or_default();
            let resp = match kv_wal_engine::Engine::open(&wal_path) {
                Ok(engine) => {
                    let mut val = engine.get(key_decoded.as_bytes()).map(|b| String::from_utf8_lossy(b).to_string());
                    if val.is_none() && key_decoded == "earnest_gov_llm_pair" {
                        if let Ok(conn) = get_connection(None) {
                            val = conn.query_row(
                                "SELECT value FROM app_settings WHERE key = 'earnest_gov_llm_pair'",
                                [],
                                |r| r.get::<_, String>(0),
                            ).ok();
                        }
                    }
                    serde_json::json!({ "status": "ok", "key": key_decoded, "value": val })
                }
                Err(e) => serde_json::json!({ "status": "error", "error": e.to_string() }),
            };
            let cors = tiny_http::Header::from_bytes(&b"Access-Control-Allow-Origin"[..], &b"*"[..]).unwrap();
            let _ = req.respond(tiny_http::Response::from_string(resp.to_string()).with_header(json_header).with_header(cors));
            return;
        }

        if path == "/api/ide/bootstrap" {
            let wal_path = std::path::Path::new(".ide").join("ide_state.wal");
            let (last_project_id, ui_lang) = match kv_wal_engine::Engine::open(&wal_path) {
                Ok(engine) => (
                    engine.get(b"earnest_last_project_id").map(|b| String::from_utf8_lossy(b).to_string()),
                    engine.get(b"earnest_ui_lang").map(|b| String::from_utf8_lossy(b).to_string()),
                ),
                Err(_) => (None, None),
            };
            let resp = serde_json::json!({
                "status": "ok",
                "last_project_id": last_project_id,
                "ui_lang": ui_lang,
            });
            let cors = tiny_http::Header::from_bytes(&b"Access-Control-Allow-Origin"[..], &b"*"[..]).unwrap();
            let _ = req.respond(tiny_http::Response::from_string(resp.to_string()).with_header(json_header).with_header(cors));
            return;
        }

        if path == "/api/ide/browse_folder" {
            let output = crate::hidden_command("powershell")
                .args([
                    "-NoProfile",
                    "-STA",
                    "-Command",
                    "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.FolderBrowserDialog; $d.Description = 'Select Project Root Folder'; if ($d.ShowDialog() -eq 'OK') { Write-Output $d.SelectedPath }",
                ])
                .output();
            let resp = match output {
                Ok(out) => {
                    let selected = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if selected.is_empty() {
                        serde_json::json!({ "status": "cancelled" })
                    } else {
                        serde_json::json!({ "status": "ok", "path": selected })
                    }
                }
                Err(e) => serde_json::json!({ "status": "error", "error": e.to_string() }),
            };
            let cors = tiny_http::Header::from_bytes(&b"Access-Control-Allow-Origin"[..], &b"*"[..]).unwrap();
            let _ = req.respond(tiny_http::Response::from_string(resp.to_string()).with_header(json_header).with_header(cors));
            return;
        }

        if path == "/api/ide/projects" {
            let conn = get_connection(None).unwrap();
            let pinned_json: String = conn
                .query_row(
                    "SELECT value FROM app_settings WHERE key = 'earnest_pinned_projects'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or_else(|_| "[]".to_string());
            let pinned_ids: Vec<String> = serde_json::from_str(&pinned_json).unwrap_or_default();

            let mut list = Vec::new();
            if let Ok(mut stmt) = conn.prepare("SELECT id, name, root_path, description, created_at, updated_at FROM projects ORDER BY updated_at DESC") {
                if let Ok(rows) = stmt.query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                        row.get::<_, Option<String>>(4)?.unwrap_or_default(),
                        row.get::<_, Option<String>>(5)?.unwrap_or_default(),
                    ))
                }) {
                    for (id, name, root_path, description, created_at, updated_at) in rows.flatten() {
                        let meta = inspect_project_meta(&conn, &id, &root_path);
                        let pinned = pinned_ids.iter().any(|p| p == &id);
                        list.push(serde_json::json!({
                            "id": id,
                            "name": name,
                            "root_path": root_path,
                            "description": description,
                            "created_at": created_at,
                            "updated_at": updated_at,
                            "pinned": pinned,
                            "meta": meta
                        }));
                    }
                }
            }
            let resp = Response::from_string(serde_json::json!(list).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/settings" {
            let conn = get_connection(None).unwrap();
            let mut map = serde_json::Map::new();
            if let Ok(mut stmt) = conn.prepare("SELECT key, value, is_secret FROM app_settings") {
                if let Ok(rows) = stmt.query_map([], |row| {
                    let k: String = row.get(0)?;
                    let v: String = row.get(1)?;
                    let is_sec: i32 = row.get(2)?;
                    Ok((k, v, is_sec))
                }) {
                    for r in rows.flatten() {
                        let val = if r.2 == 1 { "***".to_string() } else { r.1 };
                        map.insert(r.0, Value::String(val));
                    }
                }
            }
            let resp = Response::from_string(Value::Object(map).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        // --- GOUVERNANCE PAR INVARIANTS : ENDPOINT STATUS ---
        if path == "/api/ide/governance/status" {
            let root_str = query.get("root").map(|s| s.as_str()).unwrap_or(".");
            let root_path = PathBuf::from(root_str);
            let pm = crate::governance::PolicyManager::new(&root_path);
            let policy = pm.load_or_init(None).unwrap_or_default();

            let inv_candidates = if root_str == "." || root_str.is_empty() {
                vec![
                    root_path.join(&policy.invariants_file),
                    PathBuf::from(&policy.invariants_file),
                    PathBuf::from(".ide/invariants.json"),
                    PathBuf::from("../../.ide/invariants.json"),
                    PathBuf::from("invariants.json"),
                ]
            } else {
                vec![root_path.join(&policy.invariants_file)]
            };

            let inv_path = inv_candidates.into_iter().find(|p| p.exists())
                .unwrap_or_else(|| root_path.join(&policy.invariants_file));

            let lock_candidates = if root_str == "." || root_str.is_empty() {
                vec![
                    root_path.join(&policy.lock_file),
                    PathBuf::from(&policy.lock_file),
                    PathBuf::from(".ide/invariants.lock"),
                    PathBuf::from("../../.ide/invariants.lock"),
                    PathBuf::from("invariants.lock"),
                ]
            } else {
                vec![root_path.join(&policy.lock_file)]
            };

            let lock_path = lock_candidates.into_iter().find(|p| p.exists())
                .unwrap_or_else(|| root_path.join(&policy.lock_file));

            let lock_exists = lock_path.exists();
            let inv_exists = inv_path.exists();

            let integrity_status = if inv_exists && lock_exists {
                match crate::governance::invariants::verify_invariants_lock(&root_path, &policy.invariants_file, &policy.lock_file) {
                    Ok(hash) => serde_json::json!({"status": "verified", "sha256": hash}),
                    Err(e) => serde_json::json!({"status": "corrupted", "error": e}),
                }
            } else {
                serde_json::json!({"status": "unsealed", "message": "Invariants non scellés ou fichiers absents"})
            };

            let contracts_summary = if inv_exists {
                if let Ok(c) = fs::read_to_string(&inv_path) {
                    let f: Result<crate::governance::InvariantsFile, _> = serde_json::from_str(&c);
                    f.map(|file| serde_json::json!({
                        "count": file.contracts.len(),
                        "contracts": file.contracts.iter().map(|item| serde_json::json!({
                            "id": item.id,
                            "target_file": item.target_file,
                            "criticality": item.criticality,
                            "probes_count": item.probes.len()
                        })).collect::<Vec<_>>()
                    })).unwrap_or_else(|_| {
                        // Fallback si structure standard invariants
                        let val: Result<Value, _> = serde_json::from_str(&c);
                        if let Ok(v) = val {
                            let list = v.get("invariants").and_then(|arr| arr.as_array()).cloned().unwrap_or_default();
                            serde_json::json!({
                                "count": list.len(),
                                "contracts": list.iter().map(|item| serde_json::json!({
                                    "id": item.get("id").and_then(|s| s.as_str()).unwrap_or(""),
                                    "target_file": item.get("component").and_then(|s| s.as_str()).unwrap_or(""),
                                    "criticality": "high",
                                    "probes_count": 1
                                })).collect::<Vec<_>>()
                            })
                        } else {
                            serde_json::json!({"count": 0, "contracts": []})
                        }
                    })
                } else {
                    serde_json::json!({"count": 0, "contracts": []})
                }
            } else {
                serde_json::json!({"count": 0, "contracts": []})
            };

            let logger = crate::governance::AuditLogger::new(&root_path, &policy.audit_log);
            let audit_entries = logger.read_entries().unwrap_or_default();

            let (mode1_bicephale, mode1_phase) = get_connection(None)
                .ok()
                .map(|conn| {
                    let pair = crate::engine::react::read_dual_head_pair_json(&conn, &root_path);
                    let enabled = pair
                        .as_ref()
                        .map(|v| {
                            let arch = v["arch_model"].as_str().map(str::trim).unwrap_or("");
                            let real = v["real_model"].as_str().map(str::trim).unwrap_or("");
                            v["mode1_bicephale"].as_bool().unwrap_or(false) && !arch.is_empty() && !real.is_empty() && arch != real
                        })
                        .unwrap_or(false);
                    let phase = if !enabled {
                        "off"
                    } else if crate::engine::react::get_mode1_delegation_state(&conn).active {
                        "executing"
                    } else {
                        "framing"
                    };
                    (enabled, phase)
                })
                .unwrap_or((false, "off"));

            let passed_contracts: Vec<String> = fs::read_to_string(root_path.join(".ide").join("passed_contracts.json"))
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();
            let active_shadow_rel = fs::read_to_string(root_path.join(".ide").join("active_shadow"))
                .ok()
                .map(|s| s.trim().replace('\\', "/"))
                .filter(|s| s.starts_with(".ide/shadows/") && !s.contains(".."))
                .unwrap_or_else(|| policy.shadow_env.path.clone());
            let shadow_pending_files: Vec<String> = if root_path.join(&active_shadow_rel).is_dir() {
                crate::governance::ShadowRunner::new(&root_path, &active_shadow_rel, policy.shadow_env.timeout_ms)
                    .list_shadow_staged_files()
            } else {
                Vec::new()
            };

            let (pending_approval, active_run) = get_connection(None)
                .ok()
                .and_then(|conn| {
                    conn.query_row(
                        "SELECT id, status, COALESCE(final_answer, ''), prompt FROM runs WHERE project_id = ?1 ORDER BY rowid DESC LIMIT 1",
                        rusqlite::params![root_str],
                        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?)),
                    ).ok()
                })
                .map(|(rid, st, ans, pr)| {
                    if st == "awaiting_approval" {
                        let parsed = serde_json::from_str::<serde_json::Value>(&ans)
                            .ok()
                            .filter(|v| v["status"].as_str() == Some("awaiting_approval"));
                        (parsed, None)
                    } else if st == "running" {
                        (None, Some(serde_json::json!({ "id": rid, "prompt": pr })))
                    } else {
                        (None, None)
                    }
                })
                .unwrap_or((None, None));

            let out = serde_json::json!({
                "mode": policy.mode,
                "version": policy.version,
                "invariants_file": policy.invariants_file,
                "lock_file": policy.lock_file,
                "audit_log": policy.audit_log,
                "integrity": integrity_status,
                "contracts": contracts_summary,
                "passed_contracts": passed_contracts,
                "shadow_pending_files": shadow_pending_files,
                "active_shadow_path": active_shadow_rel,
                "pending_approval": pending_approval,
                "active_run": active_run,
                "audit_entries_count": audit_entries.len(),
                "shadow_env": policy.shadow_env,
                "guardrails": policy.guardrails,
                "mode1_bicephale": mode1_bicephale,
                "mode1_phase": mode1_phase
            });

            let resp = Response::from_string(out.to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/governance/shadow_diff" {
            let root_str = query.get("root").map(|s| s.as_str()).unwrap_or(".");
            let root_pb = PathBuf::from(root_str);
            let active_rel = fs::read_to_string(root_pb.join(".ide").join("active_shadow"))
                .ok()
                .map(|s| s.trim().replace('\\', "/"))
                .filter(|s| s.starts_with(".ide/shadows/") && !s.contains(".."))
                .unwrap_or_else(|| ".ide/shadow_worktree".to_string());
            let shadow_dir = root_pb.join(active_rel);
            let out = if shadow_dir.exists() {
                let status_out = crate::hidden_command("git")
                    .args(["status", "--porcelain", "-uall"])
                    .current_dir(&shadow_dir)
                    .output()
                    .ok()
                    .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
                    .unwrap_or_default();
                let diff_out = crate::hidden_command("git")
                    .args(["diff", "--no-color"])
                    .current_dir(&shadow_dir)
                    .output()
                    .ok()
                    .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
                    .unwrap_or_default();
                let files: Vec<String> = status_out
                    .lines()
                    .map(|l| l.trim().to_string())
                    .filter(|l| !l.is_empty())
                    .collect();
                serde_json::json!({
                    "shadow_exists": true,
                    "files": files,
                    "diff": diff_out
                })
            } else {
                serde_json::json!({
                    "shadow_exists": false,
                    "files": [],
                    "diff": ""
                })
            };
            let resp = Response::from_string(out.to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        // --- GOUVERNANCE PAR INVARIANTS : AUDIT LOG ---
        if path == "/api/ide/governance/audit" {
            let root_str = query.get("root").map(|s| s.as_str()).unwrap_or(".");
            let root_path = PathBuf::from(root_str);
            let pm = crate::governance::PolicyManager::new(&root_path);
            let policy = pm.load_or_init(None).unwrap_or_default();
            let logger = crate::governance::AuditLogger::new(&root_path, &policy.audit_log);
            let entries = logger.read_entries().unwrap_or_default();

            let resp = Response::from_string(serde_json::json!(entries).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        // --- COMPATIBILITÉ COCKPIT : RUNS, RUN DETAILS & TELEMETRY ---
        if path == "/api/runs" {
            let db_candidates = vec![
                PathBuf::from("data.db"),
                PathBuf::from("../../data.db"),
                PathBuf::from("../data.db"),
            ];
            let db_path = db_candidates.into_iter().find(|p| p.exists()).unwrap_or_else(|| PathBuf::from("data.db"));
            let proj_id = query.get("project_id").map(|s| s.as_str()).unwrap_or("default_workspace");

            let mut runs = Vec::new();
            if let Ok(conn) = rusqlite::Connection::open(&db_path) {
                if let Ok(mut stmt) = conn.prepare("SELECT id, project_id, prompt, status, model, total_tokens, execution_time_ms, created_at, finished_at FROM runs WHERE project_id = ? ORDER BY created_at DESC LIMIT 30") {
                    let rows = stmt.query_map(rusqlite::params![proj_id], |row| {
                        Ok(serde_json::json!({
                            "id": row.get::<_, String>(0)?,
                            "project_id": row.get::<_, String>(1)?,
                            "prompt": row.get::<_, String>(2)?,
                            "status": row.get::<_, String>(3)?,
                            "model": row.get::<_, Option<String>>(4)?.unwrap_or_else(|| "default".to_string()),
                            "total_tokens": row.get::<_, Option<i64>>(5)?.unwrap_or(0),
                            "execution_time_ms": row.get::<_, Option<i64>>(6)?.unwrap_or(0),
                            "created_at": row.get::<_, Option<String>>(7)?.unwrap_or_default(),
                            "finished_at": row.get::<_, Option<String>>(8)?,
                        }))
                    });
                    if let Ok(mapped) = rows {
                        for r in mapped.flatten() {
                            runs.push(r);
                        }
                    }
                }
            }

            let resp = Response::from_string(serde_json::json!(runs).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/run_details" {
            let db_candidates = vec![
                PathBuf::from("data.db"),
                PathBuf::from("../../data.db"),
                PathBuf::from("../data.db"),
            ];
            let db_path = db_candidates.into_iter().find(|p| p.exists()).unwrap_or_else(|| PathBuf::from("data.db"));
            let run_id = query.get("run_id").map(|s| s.as_str()).unwrap_or("");

            let mut run_val = serde_json::Value::Null;
            let mut traces = Vec::new();

            if let Ok(conn) = rusqlite::Connection::open(&db_path) {
                if let Ok(mut stmt) = conn.prepare("SELECT id, project_id, prompt, status, model, total_tokens, execution_time_ms, created_at, finished_at FROM runs WHERE id = ?") {
                    if let Ok(mut rows) = stmt.query(rusqlite::params![run_id]) {
                        if let Ok(Some(row)) = rows.next() {
                            run_val = serde_json::json!({
                                "id": row.get::<_, String>(0).unwrap_or_default(),
                                "project_id": row.get::<_, String>(1).unwrap_or_default(),
                                "prompt": row.get::<_, String>(2).unwrap_or_default(),
                                "status": row.get::<_, String>(3).unwrap_or_default(),
                                "model": row.get::<_, Option<String>>(4).unwrap_or(None).unwrap_or_else(|| "default".to_string()),
                                "total_tokens": row.get::<_, Option<i64>>(5).unwrap_or(None).unwrap_or(0),
                                "execution_time_ms": row.get::<_, Option<i64>>(6).unwrap_or(None).unwrap_or(0),
                                "created_at": row.get::<_, Option<String>>(7).unwrap_or(None).unwrap_or_default(),
                                "finished_at": row.get::<_, Option<String>>(8).unwrap_or(None),
                            });
                        }
                    }
                }

                if let Ok(mut stmt) = conn.prepare("SELECT trace_id, run_id, step_order, step_type, tool_name, payload, timestamp FROM run_traces WHERE run_id = ? ORDER BY step_order ASC") {
                    let rows = stmt.query_map(rusqlite::params![run_id], |row| {
                        Ok(serde_json::json!({
                            "trace_id": row.get::<_, String>(0)?,
                            "run_id": row.get::<_, String>(1)?,
                            "step_order": row.get::<_, i64>(2)?,
                            "step_type": row.get::<_, String>(3)?,
                            "tool_name": row.get::<_, Option<String>>(4)?,
                            "payload": row.get::<_, String>(5)?,
                            "timestamp": row.get::<_, String>(6)?,
                        }))
                    });
                    if let Ok(mapped) = rows {
                        for t in mapped.flatten() {
                            traces.push(t);
                        }
                    }
                }
            }

            let resp = Response::from_string(serde_json::json!({
                "run": run_val,
                "traces": traces
            }).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/telemetry" {
            let db_candidates = vec![
                PathBuf::from("data.db"),
                PathBuf::from("../../data.db"),
                PathBuf::from("../data.db"),
            ];
            let db_path = db_candidates.into_iter().find(|p| p.exists()).unwrap_or_else(|| PathBuf::from("data.db"));

            let mut total_runs = 0;
            let mut success_runs = 0;
            let mut total_memories = 0;
            let mut total_tools = 0;

            if let Ok(conn) = rusqlite::Connection::open(&db_path) {
                total_runs = conn.query_row("SELECT COUNT(*) FROM runs", [], |r| r.get::<_, i64>(0)).unwrap_or(0);
                success_runs = conn.query_row("SELECT COUNT(*) FROM runs WHERE status = 'success'", [], |r| r.get::<_, i64>(0)).unwrap_or(0);
                total_memories = conn.query_row("SELECT COUNT(*) FROM memories", [], |r| r.get::<_, i64>(0)).unwrap_or(0);
                total_tools = conn.query_row("SELECT COUNT(*) FROM tools WHERE is_enabled = 1", [], |r| r.get::<_, i64>(0)).unwrap_or(0);
            }

            let resp = Response::from_string(serde_json::json!({
                "total_runs": total_runs,
                "success_runs": success_runs,
                "total_memories": total_memories,
                "active_tools": total_tools + 6,
                "backends": []
            }).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        // --- GOUVERNANCE PAR INVARIANTS : LISTING DES CONTRATS & INVARIANTS ---
        if path == "/api/ide/invariants" {
            let root_str = query.get("root").map(|s| s.as_str()).unwrap_or(".");
            let root_path = PathBuf::from(root_str);
            let pm = crate::governance::PolicyManager::new(&root_path);
            let policy = pm.load_or_init(None).unwrap_or_default();

            let inv_candidates = if root_str == "." || root_str.is_empty() {
                vec![
                    root_path.join(&policy.invariants_file),
                    PathBuf::from(&policy.invariants_file),
                    PathBuf::from(".ide/invariants.json"),
                    PathBuf::from("../../.ide/invariants.json"),
                    PathBuf::from("invariants.json"),
                ]
            } else {
                vec![root_path.join(&policy.invariants_file)]
            };

            let inv_path = inv_candidates.into_iter().find(|p| p.exists());

            let res_json = if let Some(path) = inv_path {
                if let Ok(c) = fs::read_to_string(&path) {
                    serde_json::from_str::<Value>(&c).unwrap_or_else(|_| serde_json::json!({ "invariants": [], "contracts": [] }))
                } else {
                    serde_json::json!({ "invariants": [], "contracts": [] })
                }
            } else {
                serde_json::json!({ "invariants": [], "contracts": [] })
            };

            let resp = Response::from_string(res_json.to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        // --- BASE DE CONNAISSANCES D'EXPÉRIENCE (BCPE) : PRODUITS ---
        if path == "/api/ide/kb/products" {
            if let Some((st, body)) = try_proxy_bcpe_http("GET", "/products", None) {
                let resp = Response::from_string(body)
                    .with_status_code(st)
                    .with_header(json_header)
                    .with_header(cors_header);
                req.respond(resp).ok();
                return;
            }
            let kb_path = resolve_kb_db_path();

            let mut products = Vec::new();
            if kb_path.exists() {
                if let Ok(conn) = rusqlite::Connection::open(&kb_path) {
                    let sql = "SELECT p.product_id, p.name, COALESCE(p.current_version, ''), COUNT(e.entry_id) FROM products p LEFT JOIN entries e ON e.product_id = p.product_id GROUP BY p.product_id ORDER BY p.product_id ASC";
                    if let Ok(mut stmt) = conn.prepare(sql) {
                        if let Ok(rows) = stmt.query_map([], |row| {
                            Ok(serde_json::json!({
                                "product_id": row.get::<_, String>(0)?,
                                "name": row.get::<_, String>(1)?,
                                "current_version": row.get::<_, String>(2)?,
                                "entry_count": row.get::<_, i64>(3)?
                            }))
                        }) {
                            for r in rows.flatten() {
                                products.push(r);
                            }
                        }
                    }
                }
            }
            let resp = Response::from_string(serde_json::json!({ "products": products }).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        // --- BASE DE CONNAISSANCES D'EXPÉRIENCE (BCPE) : LISTE & RECHERCHE ---
        if path == "/api/ide/kb/entries" {
            let q_raw = query.get("q").map(|s| s.as_str()).unwrap_or("");
            let p_raw = query.get("product").map(|s| s.as_str()).unwrap_or("");
            if !q_raw.is_empty() || !p_raw.is_empty() || try_proxy_bcpe_http("GET", "/health", None).is_some() {
                let target = format!("/entries?product={}&q={}", p_raw, q_raw);
                if let Some((st, body)) = try_proxy_bcpe_http("GET", &target, None) {
                    let resp = Response::from_string(body)
                        .with_status_code(st)
                        .with_header(json_header)
                        .with_header(cors_header);
                    req.respond(resp).ok();
                    return;
                }
            }
            let q_filter = query.get("q").map(|s| s.to_lowercase()).unwrap_or_default();
            let kind_filter = query.get("kind").map(|s| s.as_str()).unwrap_or("");
            let status_filter = query.get("status").map(|s| s.as_str()).unwrap_or("");

            let kb_path = resolve_kb_db_path();

            if !kb_path.exists() {
                let resp = Response::from_string(serde_json::json!({
                    "entries": [],
                    "total": 0,
                    "kb_path": kb_path.to_string_lossy(),
                    "warning": "Base de connaissances kb.db non trouvée."
                }).to_string())
                .with_header(json_header)
                .with_header(cors_header);
                req.respond(resp).ok();
                return;
            }

            let mut items = Vec::new();
            if let Ok(conn) = rusqlite::Connection::open(&kb_path) {
                let sql = "SELECT entry_id, product_id, subject_key, kind, title, symptom, cause, correction, example, status, source, validated_by, validated_at, use_count, fail_count, updated_at FROM entries ORDER BY entry_id DESC";
                if let Ok(mut stmt) = conn.prepare(sql) {
                    let rows = stmt.query_map([], |row| {
                        Ok(serde_json::json!({
                            "entry_id": row.get::<_, i64>(0)?,
                            "product_id": row.get::<_, String>(1)?,
                            "subject_key": row.get::<_, String>(2)?,
                            "kind": row.get::<_, String>(3)?,
                            "title": row.get::<_, String>(4)?,
                            "symptom": row.get::<_, Option<String>>(5)?,
                            "cause": row.get::<_, Option<String>>(6)?,
                            "correction": row.get::<_, String>(7)?,
                            "example": row.get::<_, Option<String>>(8)?,
                            "status": row.get::<_, String>(9)?,
                            "source": row.get::<_, String>(10)?,
                            "validated_by": row.get::<_, Option<String>>(11)?,
                            "validated_at": row.get::<_, Option<String>>(12)?,
                            "use_count": row.get::<_, i64>(13)?,
                            "fail_count": row.get::<_, i64>(14)?,
                            "updated_at": row.get::<_, String>(15)?,
                        }))
                    });

                    if let Ok(mapped) = rows {
                        for item in mapped.flatten() {
                            let title = item["title"].as_str().unwrap_or("").to_lowercase();
                            let symptom = item["symptom"].as_str().unwrap_or("").to_lowercase();
                            let cause = item["cause"].as_str().unwrap_or("").to_lowercase();
                            let correction = item["correction"].as_str().unwrap_or("").to_lowercase();
                            let item_kind = item["kind"].as_str().unwrap_or("");
                            let item_status = item["status"].as_str().unwrap_or("");

                            // Filtres
                            if !kind_filter.is_empty() && item_kind != kind_filter {
                                continue;
                            }
                            if !status_filter.is_empty() && item_status != status_filter {
                                continue;
                            }
                            if !q_filter.is_empty() && !title.contains(&q_filter) && !symptom.contains(&q_filter) && !cause.contains(&q_filter) && !correction.contains(&q_filter) {
                                continue;
                            }

                            items.push(item);
                        }
                    }
                }
            }

            let resp = Response::from_string(serde_json::json!({
                "entries": items,
                "total": items.len(),
                "kb_path": kb_path.to_string_lossy()
            }).to_string())
            .with_header(json_header)
            .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }
    }

    // 2. ENDPOINTS POST
    if method == Method::Post {
        let mut body = String::new();
        req.as_reader().read_to_string(&mut body).ok();
        let payload: Value = serde_json::from_str(&body).unwrap_or(serde_json::json!({}));

        if path == "/api/ide/save_file" {
            let file_path = payload["path"].as_str().unwrap_or("");
            let content = payload["content"].as_str().unwrap_or("");
            match write_file(file_path, content) {
                Ok(res) => {
                    let mtime = std::fs::metadata(file_path).and_then(|m| m.modified()).map(|t| {
                        t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
                    }).unwrap_or(0);
                    let mut obj = res.as_object().cloned().unwrap_or_default();
                    obj.insert("mtime".to_string(), serde_json::json!(mtime));
                    let resp = Response::from_string(serde_json::json!(obj).to_string()).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({"error": e}).to_string()).with_status_code(500).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
            }
            return;
        }

        if path == "/api/ide/rename" {
            let old_path = payload["old_path"].as_str().unwrap_or("");
            let new_path = payload["new_path"].as_str().unwrap_or("");
            match rename_file_or_dir(old_path, new_path) {
                Ok(res) => {
                    let resp = Response::from_string(res.to_string()).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({"error": e}).to_string()).with_status_code(400).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
            }
            return;
        }

        if path == "/api/ide/delete" {
            let file_path = payload["path"].as_str().unwrap_or("");
            match delete_file_or_dir(file_path) {
                Ok(res) => {
                    let resp = Response::from_string(res.to_string()).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({"error": e}).to_string()).with_status_code(400).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
            }
            return;
        }

        if path == "/api/ide/create_item" {
            let file_path = payload["path"].as_str().unwrap_or("");
            let is_dir = payload["is_dir"].as_bool().unwrap_or(false);
            let res = if is_dir {
                create_directory(file_path)
            } else {
                write_file(file_path, "")
            };
            match res {
                Ok(r) => {
                    let resp = Response::from_string(r.to_string()).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({"error": e}).to_string()).with_status_code(400).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
            }
            return;
        }

        if path == "/api/ide/git/commit" {
            let root = payload["root"].as_str().unwrap_or(".");
            let message = payload["message"].as_str().unwrap_or("Mise à jour Earnest IDE");
            match git_commit(root, message) {
                Ok(val) => {
                    let resp = Response::from_string(val.to_string()).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({"error": e}).to_string()).with_status_code(400).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
            }
            return;
        }

        if path == "/api/ide/ai/inline_edit" {
            let prompt = payload["prompt"].as_str().unwrap_or("");
            let file_path = payload["file_path"].as_str().unwrap_or("");
            let selected_code = payload["selected_code"].as_str().unwrap_or("");
            let entire_content = payload["entire_content"].as_str().unwrap_or("");

            let conn = match get_connection(None) {
                Ok(c) => c,
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({"error": e.to_string()}).to_string()).with_status_code(500).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                    return;
                }
            };
            let router = LLMRouter::from_db(&conn);

            let sys_prompt = "Tu es un assistant de transformation de code ultra-précis (style Cursor Ctrl+K). \
L'utilisateur te donne un extrait de code sélectionné et une consigne d'édition. \
Tu dois retourner UNIQUEMENT le bloc de code modifié qui remplacera la sélection, SANS explications, SANS markdown ``` ou balises de code autour. \
Garde l'indentation appropriée.";

            let user_msg = format!(
                "Fichier : {}\nInstruction : {}\nCode sélectionné à modifier :\n{}\n\nContexte global du fichier :\n{}",
                file_path, prompt, selected_code, entire_content
            );

            let messages = vec![
                crate::llm::client::ChatMessage { role: "system".to_string(), content: sys_prompt.to_string(), images: None },
                crate::llm::client::ChatMessage { role: "user".to_string(), content: user_msg, images: None },
            ];

            match router.chat_completion_with_fallback(&messages, None) {
                Ok((res, backend)) => {
                    let clean_replacement = res.content.trim_matches('`').trim();
                    let resp = Response::from_string(serde_json::json!({
                        "status": "success",
                        "replacement": clean_replacement,
                        "backend": backend
                    }).to_string()).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({"error": e.to_string()}).to_string()).with_status_code(500).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
            }
            return;
        }

        if path == "/api/ide/model_providers" || path == "/api/model_providers" {
            let conn = get_connection(None).unwrap();
            ensure_model_metadata_columns(&conn);
            let p_id = payload["id"].as_str().map(|s| s.to_string()).unwrap_or_else(|| format!("provider_{}", &uuid::Uuid::new_v4().to_string().replace('-', "")[..8]));
            let name = payload["name"].as_str().unwrap_or("Nouveau Modèle");
            let provider_type = payload["provider_type"].as_str().unwrap_or("openai");
            let base_url = payload["base_url"].as_str().unwrap_or("http://127.0.0.1:1234").trim_end_matches('/');
            let model = payload["model"].as_str().unwrap_or("default");
            let raw_key = payload["api_key"].as_str();
            let is_enabled = if payload["is_enabled"].as_bool().unwrap_or(true) { 1 } else { 0 };

            let (thinking_vals, default_thinking, context_chars) = probe_model_capabilities(provider_type, base_url, model);
            let thinking_json = serde_json::to_string(&thinking_vals).unwrap_or_else(|_| "[\"off\"]".to_string());

            conn.execute(
                "INSERT INTO model_providers (id, name, provider_type, base_url, model, api_key, is_enabled, thinking_values, default_thinking, context_chars, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, CURRENT_TIMESTAMP) ON CONFLICT(id) DO UPDATE SET name=excluded.name, provider_type=excluded.provider_type, base_url=excluded.base_url, model=excluded.model, api_key=COALESCE(excluded.api_key, model_providers.api_key), is_enabled=excluded.is_enabled, thinking_values=excluded.thinking_values, default_thinking=excluded.default_thinking, context_chars=excluded.context_chars, updated_at=CURRENT_TIMESTAMP",
                rusqlite::params![p_id, name, provider_type, base_url, model, raw_key, is_enabled, thinking_json, default_thinking, context_chars as i64],
            ).ok();

            let resp = Response::from_string(serde_json::json!({
                "status": "saved",
                "id": p_id,
                "thinking_values": thinking_vals,
                "default_thinking": default_thinking,
                "context_chars": context_chars
            }).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/model_providers/test" || path == "/api/model_providers/test" {
            let conn = get_connection(None).unwrap();
            let p_id = payload["id"].as_str().unwrap_or("");
            let row = conn.query_row(
                "SELECT provider_type, base_url, api_key FROM model_providers WHERE id = ?",
                [p_id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?)),
            );
            let body = match row {
                Ok((provider_type, base_url, api_key)) => {
                    let ping_url = if provider_type == "ollama" {
                        format!("{}/api/tags", base_url.trim().trim_end_matches('/'))
                    } else {
                        let b = base_url.trim().trim_end_matches('/');
                        if b.ends_with("/v1") || b.contains("/v1/") {
                            format!("{b}/models")
                        } else {
                            format!("{b}/v1/models")
                        }
                    };
                    let start = std::time::Instant::now();
                    let client = match reqwest::blocking::Client::builder()
                        .timeout(std::time::Duration::from_secs(5))
                        .build()
                    {
                        Ok(c) => c,
                        Err(e) => {
                            let resp = Response::from_string(
                                serde_json::json!({"status": "error", "error": format!("Client HTTP invalide : {e}"), "url": ping_url}).to_string(),
                            )
                            .with_status_code(500)
                            .with_header(json_header)
                            .with_header(cors_header);
                            req.respond(resp).ok();
                            return;
                        }
                    };
                    let mut http_req = client.get(&ping_url);
                    if let Some(ref k) = api_key {
                        if !k.trim().is_empty() {
                            http_req = http_req.header("Authorization", format!("Bearer {}", k));
                        }
                    }
                    match http_req.send() {
                        Ok(res) if res.status().is_success() => serde_json::json!({
                            "status": "ok",
                            "latency_ms": start.elapsed().as_millis(),
                            "url": ping_url
                        }),
                        Ok(res) => serde_json::json!({
                            "status": "error",
                            "error": format!("Statut HTTP non valide : {}", res.status()),
                            "url": ping_url
                        }),
                        Err(e) => serde_json::json!({
                            "status": "error",
                            "error": e.to_string(),
                            "url": ping_url
                        }),
                    }
                }
                Err(e) => serde_json::json!({
                    "status": "error",
                    "error": format!("Provider '{}' introuvable : {e}", p_id)
                }),
            };
            let resp = Response::from_string(body.to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/model_providers/toggle" || path == "/api/model_providers/toggle" {
            let conn = get_connection(None).unwrap();
            let p_id = payload["id"].as_str().unwrap_or("");
            let mut new_val = 1;
            if let Ok(curr) = conn.query_row("SELECT is_enabled FROM model_providers WHERE id = ?", [p_id], |r| r.get::<_, i32>(0)) {
                new_val = if curr == 1 { 0 } else { 1 };
                conn.execute("UPDATE model_providers SET is_enabled = ?, updated_at = CURRENT_TIMESTAMP WHERE id = ?", rusqlite::params![new_val, p_id]).ok();
            }
            let resp = Response::from_string(serde_json::json!({"status": "updated", "id": p_id, "is_enabled": new_val == 1}).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/model_providers/delete" || path == "/api/model_providers/delete" {
            let conn = get_connection(None).unwrap();
            let p_id = payload["id"].as_str().unwrap_or("");
            conn.execute("DELETE FROM model_providers WHERE id = ?", [p_id]).ok();
            let resp = Response::from_string(serde_json::json!({"status": "deleted", "id": p_id}).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/settings" {
            let conn = get_connection(None).unwrap();
            if let Some(obj) = payload.as_object() {
                for (k, v) in obj {
                    let val_str = v.as_str().unwrap_or("");
                    if val_str != "***" {
                        conn.execute(
                            "INSERT INTO app_settings (key, value, is_secret, updated_at) VALUES (?, ?, 0, CURRENT_TIMESTAMP) ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=CURRENT_TIMESTAMP",
                            rusqlite::params![k, val_str],
                        ).ok();
                    }
                }
            }
            let resp = Response::from_string(serde_json::json!({"status": "ok"}).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/mcp/servers" {
            let conn = get_connection(None).unwrap();
            let servers = payload.get("servers").cloned().unwrap_or_else(|| serde_json::json!([]));
            let json_str = serde_json::to_string(&servers).unwrap_or_else(|_| "[]".to_string());
            conn.execute(
                "INSERT INTO app_settings (key, value, is_secret, updated_at) VALUES ('mcp_servers_config', ?, 0, CURRENT_TIMESTAMP) ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=CURRENT_TIMESTAMP",
                rusqlite::params![json_str],
            ).ok();
            let resp = Response::from_string(serde_json::json!({"status": "ok"}).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/bootstrap" {
            let wal_path = std::path::Path::new(".ide").join("ide_state.wal");
            let (last_project_id, ui_lang) = match kv_wal_engine::Engine::open(&wal_path) {
                Ok(engine) => (
                    engine.get(b"earnest_last_project_id").map(|b| String::from_utf8_lossy(b).to_string()),
                    engine.get(b"earnest_ui_lang").map(|b| String::from_utf8_lossy(b).to_string()),
                ),
                Err(_) => (None, None),
            };
            let resp = serde_json::json!({
                "status": "ok",
                "last_project_id": last_project_id,
                "ui_lang": ui_lang,
            });
            let cors = tiny_http::Header::from_bytes(&b"Access-Control-Allow-Origin"[..], &b"*"[..]).unwrap();
            let _ = req.respond(tiny_http::Response::from_string(resp.to_string()).with_header(json_header).with_header(cors));
            return;
        }

        if path == "/api/ide/browse_folder" {
            let output = crate::hidden_command("powershell")
                .args([
                    "-NoProfile",
                    "-STA",
                    "-Command",
                    "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.FolderBrowserDialog; $d.Description = 'Select Project Root Folder'; if ($d.ShowDialog() -eq 'OK') { Write-Output $d.SelectedPath }",
                ])
                .output();
            let resp = match output {
                Ok(out) => {
                    let selected = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if selected.is_empty() {
                        serde_json::json!({ "status": "cancelled" })
                    } else {
                        serde_json::json!({ "status": "ok", "path": selected })
                    }
                }
                Err(e) => serde_json::json!({ "status": "error", "error": e.to_string() }),
            };
            let cors = tiny_http::Header::from_bytes(&b"Access-Control-Allow-Origin"[..], &b"*"[..]).unwrap();
            let _ = req.respond(tiny_http::Response::from_string(resp.to_string()).with_header(json_header).with_header(cors));
            return;
        }

        if path == "/api/ide/projects" {
            let conn = get_connection(None).unwrap();
            let p_id = payload["id"].as_str().map(|s| s.to_string()).unwrap_or_else(|| format!("proj_{}", &uuid::Uuid::new_v4().to_string().replace('-', "")[..8]));
            let name = payload["name"].as_str().unwrap_or("Nouveau Projet");
            let root_path = payload["root_path"].as_str().unwrap_or(".");
            let desc = payload["description"].as_str().unwrap_or("");
            let template = payload["template"].as_str().unwrap_or("empty");
            let init_git = payload["init_git"].as_bool().unwrap_or(false);

            if !root_path.is_empty() && root_path != "." {
                if let Err(e) = std::fs::create_dir_all(root_path) {
                    let resp = Response::from_string(serde_json::json!({"status": "error", "error": format!("Impossible de créer le dossier {}: {}", root_path, e)}).to_string())
                        .with_status_code(500)
                        .with_header(json_header)
                        .with_header(cors_header);
                    req.respond(resp).ok();
                    return;
                }
                scaffold_project_template(std::path::Path::new(root_path), name, template);
                if init_git && !std::path::Path::new(root_path).join(".git").exists() {
                    let _ = crate::hidden_command("git").arg("init").current_dir(root_path).output();
                }
            }

            if let Err(e) = conn.execute(
                "INSERT INTO projects (id, name, root_path, description, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP) ON CONFLICT(id) DO UPDATE SET name=excluded.name, root_path=excluded.root_path, description=excluded.description, updated_at=CURRENT_TIMESTAMP",
                rusqlite::params![p_id, name, root_path, desc],
            ) {
                let resp = Response::from_string(serde_json::json!({"status": "error", "error": format!("Erreur SQLite: {}", e)}).to_string())
                    .with_status_code(500)
                    .with_header(json_header)
                    .with_header(cors_header);
                req.respond(resp).ok();
                return;
            }

            let resp = Response::from_string(serde_json::json!({"status": "saved", "id": p_id, "name": name, "root_path": root_path}).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/projects/action" {
            let conn = get_connection(None).unwrap();
            let action = payload["action"].as_str().unwrap_or("");
            let p_id = payload["id"].as_str().unwrap_or("");
            let root_path = payload["root_path"].as_str().unwrap_or("");
            let result = match action {
                "toggle_pin" => {
                    let cur: String = conn
                        .query_row(
                            "SELECT value FROM app_settings WHERE key = 'earnest_pinned_projects'",
                            [],
                            |r| r.get(0),
                        )
                        .unwrap_or_else(|_| "[]".to_string());
                    let mut ids: Vec<String> = serde_json::from_str(&cur).unwrap_or_default();
                    let pinned = if let Some(pos) = ids.iter().position(|x| x == p_id) {
                        ids.remove(pos);
                        false
                    } else {
                        if !p_id.is_empty() {
                            ids.push(p_id.to_string());
                        }
                        true
                    };
                    let val = serde_json::to_string(&ids).unwrap_or_else(|_| "[]".to_string());
                    let _ = conn.execute(
                        "INSERT INTO app_settings (key, value) VALUES ('earnest_pinned_projects', ?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                        rusqlite::params![val],
                    );
                    serde_json::json!({"status": "ok", "pinned": pinned})
                }
                "clean_shadow" => {
                    let rp = std::path::Path::new(root_path);
                    let mut cleaned = Vec::new();
                    for sub in [".ide/shadow_worktree", ".ide/shadow_target"] {
                        let target = rp.join(sub);
                        if target.exists() && std::fs::remove_dir_all(&target).is_ok() {
                            cleaned.push(sub);
                        }
                    }
                    serde_json::json!({"status": "ok", "cleaned": cleaned})
                }
                "git_init" => {
                    let out = crate::hidden_command("git").arg("init").current_dir(root_path).output();
                    match out {
                        Ok(o) if o.status.success() => serde_json::json!({"status": "ok"}),
                        Ok(o) => serde_json::json!({"status": "error", "error": String::from_utf8_lossy(&o.stderr).to_string()}),
                        Err(e) => serde_json::json!({"status": "error", "error": e.to_string()}),
                    }
                }
                "open_explorer" => {
                    #[cfg(target_os = "windows")]
                    let res = std::process::Command::new("explorer").arg(root_path).spawn();
                    #[cfg(not(target_os = "windows"))]
                    let res = std::process::Command::new("xdg-open").arg(root_path).spawn();
                    match res {
                        Ok(_) => serde_json::json!({"status": "ok"}),
                        Err(e) => serde_json::json!({"status": "error", "error": e.to_string()}),
                    }
                }
                _ => serde_json::json!({"status": "error", "error": "action inconnue"}),
            };
            let resp = Response::from_string(result.to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/projects/delete" {
            let conn = get_connection(None).unwrap();
            let p_id = payload["id"].as_str().unwrap_or("");
            conn.execute("DELETE FROM traces WHERE run_id IN (SELECT id FROM runs WHERE project_id = ?)", [p_id]).ok();
            conn.execute("DELETE FROM runs WHERE project_id = ?", [p_id]).ok();
            conn.execute("DELETE FROM memories WHERE project_id = ?", [p_id]).ok();
            conn.execute("DELETE FROM projects WHERE id = ?", [p_id]).ok();
            let resp = Response::from_string(serde_json::json!({"status": "deleted", "id": p_id}).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/lsp/complete" {
            let lang = payload["language"].as_str().unwrap_or("plaintext");
            let code = payload["code"].as_str().unwrap_or("");
            let line = payload["line"].as_u64().unwrap_or(1);
            let column = payload["column"].as_u64().unwrap_or(1);
            let file_path = payload["path"].as_str().unwrap_or("unknown");

            // Chercher l'interpréteur python configuré
            let conn = get_connection(None).unwrap();
            let py_interp: Option<String> = conn.query_row("SELECT value FROM app_settings WHERE key = 'python_interpreter'", [], |r| r.get(0)).ok();

            let res = crate::lsp::handle_lsp_complete(lang, code, line, column, file_path, py_interp);
            let out = match res {
                Ok(val) => val,
                Err(err) => serde_json::json!({"error": err, "items": []})
            };

            let resp = Response::from_string(out.to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/update/apply" {
            let url = payload["download_url"].as_str().unwrap_or("").trim().to_string();
            let allowed = url.starts_with("https://github.com/lecyberbill/Earnest/")
                || url.starts_with("https://objects.githubusercontent.com/")
                || url.starts_with(r"P:\Documents\EARNEST_SUITE\");
            if !allowed {
                let resp = Response::from_string(serde_json::json!({"error": "URL de mise à jour non autorisée"}).to_string())
                    .with_status_code(400).with_header(json_header).with_header(cors_header);
                req.respond(resp).ok();
                return;
            }
            let tmp_dir = std::env::temp_dir().join("earnest_update");
            let _ = std::fs::create_dir_all(&tmp_dir);
            let is_zip = url.to_ascii_lowercase().ends_with(".zip");
            let dest_file = tmp_dir.join(if is_zip { "Earnest-Suite-Setup.zip" } else { "Earnest-Suite-Setup.exe" });

            if url.starts_with("https://") {
                let dl_res = reqwest::blocking::Client::builder()
                    .timeout(std::time::Duration::from_secs(120))
                    .user_agent("earnest-ide")
                    .build()
                    .and_then(|c| c.get(&url).send())
                    .and_then(|r| r.bytes());
                match dl_res {
                    Ok(bytes) => {
                        if let Err(e) = std::fs::write(&dest_file, &bytes) {
                            let resp = Response::from_string(serde_json::json!({"error": e.to_string()}).to_string())
                                .with_status_code(500).with_header(json_header).with_header(cors_header);
                            req.respond(resp).ok();
                            return;
                        }
                    }
                    Err(e) => {
                        let resp = Response::from_string(serde_json::json!({"error": format!("Téléchargement échoué: {}", e)}).to_string())
                            .with_status_code(502).with_header(json_header).with_header(cors_header);
                        req.respond(resp).ok();
                        return;
                    }
                }
            } else if let Err(e) = std::fs::copy(&url, &dest_file) {
                let resp = Response::from_string(serde_json::json!({"error": e.to_string()}).to_string())
                    .with_status_code(500).with_header(json_header).with_header(cors_header);
                req.respond(resp).ok();
                return;
            }

            if is_zip {
                let ps_cmd = format!(
                    "Expand-Archive -Path '{}' -DestinationPath '{}' -Force; $exe = Get-ChildItem '{}' -Filter '*.exe' -Recurse | Where-Object {{ $_.Name -match 'Setup' }} | Select-Object -First 1; if ($exe) {{ Start-Process $exe.FullName -ArgumentList '/SILENT','/CLOSEAPPLICATIONS','/RESTARTAPPLICATIONS' }}",
                    dest_file.display(), tmp_dir.display(), tmp_dir.display()
                );
                let _ = crate::hidden_command("powershell")
                    .args(["-NoProfile", "-Command", &ps_cmd])
                    .spawn();
            } else {
                let _ = crate::hidden_command(&dest_file)
                    .args(["/SILENT", "/CLOSEAPPLICATIONS", "/RESTARTAPPLICATIONS"])
                    .spawn();
            }

            let resp = Response::from_string(serde_json::json!({"status": "launching", "path": dest_file.display().to_string()}).to_string())
                .with_header(json_header).with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/lsp/hover" {
            let lang = payload["language"].as_str().unwrap_or("plaintext");
            let code = payload["code"].as_str().unwrap_or("");
            let line = payload["line"].as_u64().unwrap_or(1);
            let column = payload["column"].as_u64().unwrap_or(1);
            let file_path = payload["path"].as_str().unwrap_or("unknown");

            let conn = get_connection(None).unwrap();
            let py_interp: Option<String> = conn.query_row("SELECT value FROM app_settings WHERE key = 'python_interpreter'", [], |r| r.get(0)).ok();

            let res = crate::lsp::handle_lsp_hover(lang, code, line, column, file_path, py_interp);
            let out = match res {
                Ok(val) => val,
                Err(err) => serde_json::json!({"error": err, "contents": []})
            };

            let resp = Response::from_string(out.to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/atlas/refs" {
            let root = payload["root"].as_str().unwrap_or(".");
            let file_path = payload["path"].as_str().unwrap_or("");
            let line = payload["line"].as_u64().unwrap_or(1);
            let col = payload["column"].as_u64().unwrap_or(1);
            let Some(lang) = crate::lsp::client::detect_lang_for_path(file_path) else {
                let resp = Response::from_string(serde_json::json!({
                    "references": [],
                    "error": "Langage non supporté par l'atlas LSP."
                }).to_string()).with_header(json_header).with_header(cors_header);
                req.respond(resp).ok();
                return;
            };
            let code = payload["code"]
                .as_str()
                .map(|s| s.to_string())
                .unwrap_or_else(|| fs::read_to_string(file_path).unwrap_or_default());
            let out = match crate::lsp::client::LspManager::global().references(lang, root, file_path, &code, line, col) {
                Ok(refs) => serde_json::json!({ "references": refs }),
                Err(err) => serde_json::json!({ "references": [], "error": err }),
            };
            let resp = Response::from_string(out.to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/lsp/definition" {
            let lang = payload["language"].as_str().unwrap_or("plaintext");
            let root = payload["root"].as_str().unwrap_or(".");
            let path_str = payload["path"].as_str().unwrap_or("unknown");
            let symbol = payload["symbol"].as_str().unwrap_or("");
            let code = payload["code"].as_str().unwrap_or("");
            let line = payload["line"].as_u64().unwrap_or(1);
            let column = payload["column"].as_u64().unwrap_or(1);

            let conn = get_connection(None).unwrap();
            let py_interp: Option<String> = conn.query_row("SELECT value FROM app_settings WHERE key = 'python_interpreter'", [], |r| r.get(0)).ok();

            let res = crate::lsp::handle_lsp_definition(lang, root, path_str, symbol, code, line, column, py_interp);
            let out = match res {
                Ok(val) => val,
                Err(err) => serde_json::json!({"error": err, "definitions": []})
            };

            let resp = Response::from_string(out.to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/lsp/install" {
            let lang = payload["language"].as_str().unwrap_or("");
            match crate::lsp::client::LspManager::global().install_language(lang) {
                Ok(output) => {
                    let out = serde_json::json!({
                        "status": "ok",
                        "language": lang,
                        "output": output,
                    });
                    let resp = Response::from_string(out.to_string())
                        .with_header(json_header)
                        .with_header(cors_header);
                    req.respond(resp).ok();
                }
                Err(err) => {
                    let out = serde_json::json!({
                        "status": "error",
                        "language": lang,
                        "error": err,
                    });
                    let resp = Response::from_string(out.to_string())
                        .with_status_code(500)
                        .with_header(json_header)
                        .with_header(cors_header);
                    req.respond(resp).ok();
                }
            }
            return;
        }

        if path == "/api/ide/lsp/diagnostics" {
            let lang = payload["language"].as_str().unwrap_or("plaintext");
            let root = payload["root"].as_str().unwrap_or(".");
            let file_path = payload["path"].as_str().unwrap_or("unknown");
            let code = payload["code"].as_str().unwrap_or("");
            let diags = crate::lsp::client::LspManager::global().diagnostics_for(lang, root, file_path, code);
            let resp = Response::from_string(serde_json::json!({ "diagnostics": diags }).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/lsp/signatures" {
            let lang = payload["language"].as_str().unwrap_or("plaintext");
            let code = payload["code"].as_str().unwrap_or("");
            let line = payload["line"].as_u64().unwrap_or(1);
            let column = payload["column"].as_u64().unwrap_or(1);
            let file_path = payload["path"].as_str().unwrap_or("unknown");

            let conn = get_connection(None).unwrap();
            let py_interp: Option<String> = conn.query_row("SELECT value FROM app_settings WHERE key = 'python_interpreter'", [], |r| r.get(0)).ok();

            let res = crate::lsp::handle_lsp_signatures(lang, code, line, column, file_path, py_interp);
            let out = match res {
                Ok(val) => val,
                Err(err) => serde_json::json!({"error": err, "signatures": []})
            };

            let resp = Response::from_string(out.to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/settings" {
            let conn = get_connection(None).unwrap();
            if let Some(obj) = payload.as_object() {
                for (k, v) in obj {
                    let str_val = v.as_str().map(|s| s.to_string()).unwrap_or_else(|| v.to_string());
                    let is_sec = if k.to_lowercase().contains("key") || k.to_lowercase().contains("secret") || k.to_lowercase().contains("token") { 1 } else { 0 };
                    conn.execute(
                        "INSERT INTO app_settings (key, value, is_secret, updated_at) VALUES (?, ?, ?, CURRENT_TIMESTAMP) ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=CURRENT_TIMESTAMP",
                        rusqlite::params![k, str_val, is_sec],
                    ).ok();
                    if k == "default_model" && !str_val.is_empty() {
                        let _ = conn.execute("UPDATE model_providers SET priority = 10 WHERE id != ?", rusqlite::params![str_val]);
                        let _ = conn.execute("UPDATE model_providers SET priority = 0 WHERE id = ?", rusqlite::params![str_val]);
                    }
                }
            }
            let resp = Response::from_string(serde_json::json!({"status": "ok"}).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/models/capabilities" {
            let model_id = payload["model"].as_str().unwrap_or("");
            let conn = get_connection(None).unwrap();
            ensure_model_metadata_columns(&conn);
            let router = crate::llm::router::LLMRouter::from_db(&conn);
            let backend = router.backends.iter()
                .find(|b| b.id == model_id || b.name == model_id || b.model == model_id)
                .or_else(|| router.backends.first());

            let mut values = vec!["off".to_string()];
            let mut default_val = "off".to_string();

            if let Some(b) = backend {
                let cached: Option<(Option<String>, Option<String>)> = conn
                    .query_row(
                        "SELECT thinking_values, default_thinking FROM model_providers WHERE id = ?",
                        [&b.id],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .ok();

                let mut loaded_from_cache = false;
                if let Some((Some(tv_json), def_opt)) = cached {
                    if let Ok(parsed) = serde_json::from_str::<Vec<String>>(&tv_json) {
                        if !parsed.is_empty() {
                            values = parsed;
                            default_val = def_opt.unwrap_or_else(|| "off".to_string());
                            loaded_from_cache = true;
                        }
                    }
                }

                if !loaded_from_cache {
                    let (probed_vals, probed_def, ctx_chars) = probe_model_capabilities(&b.provider_type, &b.base_url, &b.model);
                    values = probed_vals;
                    default_val = probed_def;
                    if let Ok(tv_json) = serde_json::to_string(&values) {
                        let _ = conn.execute(
                            "UPDATE model_providers SET thinking_values = ?, default_thinking = ?, context_chars = ? WHERE id = ?",
                            rusqlite::params![tv_json, default_val, ctx_chars as i64, b.id],
                        );
                    }
                }
            }

            let res = serde_json::json!({ "values": values, "default": default_val });
            let resp = Response::from_string(res.to_string()).with_header(json_header).with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/run/cancel" {
            ReActEngine::request_cancel();
            let resp = Response::from_string(serde_json::json!({"status": "cancelling"}).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/run/escalate_architect" {
            ReActEngine::request_architect_escalation();
            let resp = Response::from_string(serde_json::json!({"status": "escalating"}).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/models/probe_dialect" {
            let model_id = payload["model"].as_str().unwrap_or("");
            let conn = get_connection(None).unwrap();
            ensure_model_metadata_columns(&conn);
            let router = crate::llm::router::LLMRouter::from_db(&conn);
            let Some(b) = router.backends.iter()
                .find(|b| b.id == model_id || b.name == model_id || b.model == model_id)
                .or_else(|| router.backends.first())
                .cloned()
            else {
                let resp = Response::from_string(serde_json::json!({"status": "error", "error": "Modèle introuvable"}).to_string())
                    .with_status_code(404).with_header(json_header).with_header(cors_header);
                req.respond(resp).ok();
                return;
            };

            let client = crate::llm::client::LLMClient::new(&b.provider_type, &b.base_url, &b.model, b.api_key.clone());
            let probe_tools = vec![serde_json::json!({
                "type": "function",
                "function": {
                    "name": "edit_file",
                    "description": "Edit a block in a file",
                    "parameters": {
                        "type": "object",
                        "properties": {
                            "path": { "type": "string" },
                            "target": { "type": "string" },
                            "replacement": { "type": "string" }
                        },
                        "required": ["path", "target", "replacement"]
                    }
                }
            })];
            let probe_msgs = vec![
                crate::llm::client::ChatMessage {
                    role: "system".to_string(),
                    content: "Call edit_file immediately to replace `let x = 1;` with `let x = 2;` in `src/main.rs`.".to_string(),
                    images: None,
                },
                crate::llm::client::ChatMessage {
                    role: "user".to_string(),
                    content: "Change `let x = 1;` to `let x = 2;` in `src/main.rs`.".to_string(),
                    images: None,
                },
            ];

            let mut aliases = serde_json::Map::new();
            let mut patch_style = "target_replacement".to_string();
            let mut observed_tool = String::new();
            let mut probe_ok = false;

            if let Ok(res) = client.chat_completion(&probe_msgs, Some(&probe_tools)) {
                if let Some(tc) = res.tool_calls.first() {
                    probe_ok = true;
                    observed_tool = tc.name.clone();
                    if let Some(obj) = tc.arguments.as_object() {
                        if obj.contains_key("file_path") && !obj.contains_key("path") {
                            aliases.insert("file_path".to_string(), serde_json::json!("path"));
                        }
                        if obj.contains_key("old_string") && !obj.contains_key("target") {
                            aliases.insert("old_string".to_string(), serde_json::json!("target"));
                        }
                        if obj.contains_key("new_string") && !obj.contains_key("replacement") {
                            aliases.insert("new_string".to_string(), serde_json::json!("replacement"));
                        }
                        if let Some(p) = obj.get("patch").and_then(|v| v.as_str()) {
                            if p.contains("*** Begin Patch") {
                                patch_style = "begin_patch".to_string();
                            }
                        }
                    }
                }
            }

            let profile = serde_json::json!({
                "probe_ok": probe_ok,
                "observed_tool": observed_tool,
                "patch_style": patch_style,
                "aliases": aliases,
                "probed_at": chrono::Utc::now().to_rfc3339()
            });
            let _ = conn.execute(
                "UPDATE model_providers SET dialect_profile = ?1 WHERE id = ?2",
                rusqlite::params![profile.to_string(), b.id],
            );
            let resp = Response::from_string(serde_json::json!({"status": "ok", "model_id": b.id, "dialect_profile": profile}).to_string())
                .with_header(json_header).with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/terminal" {
            static TERMINAL_CWDS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, std::path::PathBuf>>> = std::sync::OnceLock::new();
            let cwds = TERMINAL_CWDS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
            let tab_id = payload["tab_id"].as_str().unwrap_or("default").to_string();
            let cmd = payload["command"].as_str().unwrap_or("").trim();
            let timeout = payload["timeout_secs"].as_u64().unwrap_or(30);
            let _ = timeout;

            let cur_cwd = {
                let mut map = cwds.lock().unwrap_or_else(|e| e.into_inner());
                map.entry(tab_id.clone())
                    .or_insert_with(|| std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from(".")))
                    .clone()
            };

            if cmd == "cd" || cmd.starts_with("cd ") {
                let target = cmd.strip_prefix("cd").unwrap_or("").trim().trim_matches('"');
                let next = if target.is_empty() {
                    cur_cwd.clone()
                } else if std::path::Path::new(target).is_absolute() {
                    std::path::PathBuf::from(target)
                } else {
                    cur_cwd.join(target)
                };
                if let Ok(canon) = std::fs::canonicalize(&next) {
                    if canon.is_dir() {
                        if let Ok(mut map) = cwds.lock() { map.insert(tab_id, canon.clone()); }
                        let res = serde_json::json!({"status": "ok", "stdout": format!("cwd: {}\n", canon.display()), "stderr": "", "exit_code": 0, "cwd": canon.to_string_lossy()});
                        let resp = Response::from_string(res.to_string()).with_header(json_header).with_header(cors_header);
                        req.respond(resp).ok();
                        return;
                    }
                }
                let res = serde_json::json!({"status": "error", "stdout": "", "stderr": format!("Dossier introuvable: {}\n", next.display()), "exit_code": 1});
                let resp = Response::from_string(res.to_string()).with_header(json_header).with_header(cors_header);
                req.respond(resp).ok();
                return;
            }

            let out = if cfg!(target_os = "windows") {
                crate::hidden_command("powershell").args(["-NoProfile", "-Command", cmd]).current_dir(&cur_cwd).output()
            } else {
                crate::hidden_command("sh").args(["-c", cmd]).current_dir(&cur_cwd).output()
            };
            match out {
                Ok(o) => {
                    let res = serde_json::json!({
                        "status": if o.status.success() { "ok" } else { "error" },
                        "stdout": String::from_utf8_lossy(&o.stdout),
                        "stderr": String::from_utf8_lossy(&o.stderr),
                        "exit_code": o.status.code().unwrap_or(-1),
                        "cwd": cur_cwd.to_string_lossy()
                    });
                    let resp = Response::from_string(res.to_string()).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({"error": e.to_string(), "status": "error"}).to_string()).with_status_code(400).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
            }
            return;
        }

        if path == "/api/ide/grep" {
            let query = payload["query"].as_str().unwrap_or("");
            let root = payload["root"].as_str().unwrap_or(".");
            match grep_search(root, query, Some(50)) {
                Ok(res) => {
                    let resp = Response::from_string(res.to_string()).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({"error": e}).to_string()).with_status_code(400).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
            }
            return;
        }

        // Exécution de l'agent de programmation en flux SSE
        if path == "/api/ide/run/stream" {
            let prompt = payload["prompt"].as_str().unwrap_or("").to_string();
            let project = payload["project"].as_str().unwrap_or("earnest_ide_workspace").to_string();
            let effort = payload["effort"].as_str().unwrap_or("medium").to_string();
            let images: Vec<String> = payload["images"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str())
                        .map(|s| {
                            s.split_once(";base64,")
                                .map(|(_, b64)| b64.to_string())
                                .unwrap_or_else(|| s.to_string())
                        })
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            ReActEngine::set_think_effort(&effort);

            let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
            let _ = tx.send(format!("event: init\ndata: {}\n\n", serde_json::json!({"status": "started"})).into_bytes());
            let phase_state = std::sync::Arc::new(std::sync::Mutex::new(("🧠 Initialisation…".to_string(), 0usize)));
            let phase_state_cb = std::sync::Arc::clone(&phase_state);

            thread::spawn(move || {
                let tx_panic = tx.clone();
                let res_outer = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                let conn = match get_connection(None) {
                    Ok(c) => c,
                    Err(e) => {
                        let _ = tx.send(
                            format!(
                                "event: error\ndata: {}\n\n",
                                serde_json::json!({"error": format!("Base SQLite inaccessible: {}", e)})
                            )
                            .into_bytes(),
                        );
                        return;
                    }
                };
                let project_path = PathBuf::from(&project);
                if let Ok(policy) = crate::governance::PolicyManager::new(&project_path).load_or_init(None) {
                    sync_dual_head_active_model(&conn, &project_path, &policy.mode);
                }
                let router = LLMRouter::from_db(&conn);
                let engine = ReActEngine::new(&conn, &router, &project);
                let _hitl_guard = crate::tools::hitl::attach_live_stream(tx.clone());
                let tx_trace = tx.clone();

                let res = engine.run_with_callback_and_images(&prompt, &images, |r_id, step, s_type, t_name, pay, backend| {
                    if let Ok(mut st) = phase_state_cb.lock() {
                        st.1 = step;
                        st.0 = match (s_type, t_name) {
                            ("tool_call", Some("shadow_check")) => "🧪 Compilation & tests (shadow_check)…".to_string(),
                            ("tool_call", Some("shadow_validate_and_merge")) => "🔀 Validation & fusion shadow…".to_string(),
                            ("tool_call", Some("ask_architect")) => "🏛️ Escalade Architecte…".to_string(),
                            ("tool_call", Some(t)) => format!("🔧 {}…", t),
                            ("tool_output", _) => "🧠 Analyse du résultat…".to_string(),
                            ("token", Some("thinking")) | ("thought", _) => "💭 Réflexion…".to_string(),
                            ("token", _) => "✍️ Rédaction…".to_string(),
                            _ => "⏳ Traitement…".to_string(),
                        };
                    }
                    let trace_json = serde_json::json!({
                        "run_id": r_id,
                        "step": step,
                        "step_type": s_type,
                        "tool_name": t_name,
                        "payload": pay,
                        "backend": backend
                    });
                    let _ = tx_trace.send(format!("event: trace\ndata: {}\n\n", trace_json).into_bytes());
                });

                match res {
                    Ok(r) => {
                        let comp_json = serde_json::json!({
                            "status": r.status,
                            "run_id": r.run_id,
                            "answer": r.answer,
                            "tokens": r.total_tokens,
                            "local_tokens": r.local_tokens,
                            "cloud_tokens": r.cloud_tokens,
                            "duration_ms": r.duration_ms,
                            "backend": r.backend_used
                        });
                        let _ = tx.send(format!("event: completed\ndata: {}\n\n", comp_json).into_bytes());
                    }
                    Err(e) => {
                        let _ = tx.send(format!("event: error\ndata: {}\n\n", serde_json::json!({"error": e})).into_bytes());
                    }
                }
                }));
                if let Err(panic_err) = res_outer {
                    let msg = panic_err
                        .downcast_ref::<&str>()
                        .map(|s| (*s).to_string())
                        .or_else(|| panic_err.downcast_ref::<String>().cloned())
                        .unwrap_or_else(|| "Panic interne du moteur ReAct".to_string());
                    let _ = tx_panic.send(
                        format!(
                            "event: error\ndata: {}\n\n",
                            serde_json::json!({"error": format!("Crash thread moteur: {}", msg)})
                        )
                        .into_bytes(),
                    );
                }
            });

            use std::io::Write;
            let mut writer = req.into_writer();
            let headers = b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nCache-Control: no-cache\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n";
            if writer.write_all(headers).is_ok() {
                let _ = writer.flush();
                let run_started = std::time::Instant::now();
                loop {
                    match rx.recv_timeout(std::time::Duration::from_secs(2)) {
                        Ok(chunk) => {
                            if writer.write_all(&chunk).is_err() {
                                break;
                            }
                            let _ = writer.flush();
                        }
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                            let (phase, step) = phase_state
                                .lock()
                                .map(|g| (g.0.clone(), g.1))
                                .unwrap_or_else(|_| ("⏳ En cours…".to_string(), 0));
                            let hb = serde_json::json!({
                                "phase": phase,
                                "step": step,
                                "elapsed_s": run_started.elapsed().as_secs()
                            });
                            let msg = format!("event: heartbeat\ndata: {}\n\n", hb);
                            if writer.write_all(msg.as_bytes()).is_err() {
                                break;
                            }
                            let _ = writer.flush();
                        }
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
            }
            return;
        }
        if path == "/api/ide/run/answer" {
            let question_id = payload["question_id"].as_str().unwrap_or("");
            let answer = payload["answer"].as_str().unwrap_or("");
            let resolved = crate::tools::hitl::resolve_pending_question(question_id, answer);
            let resp = Response::from_string(serde_json::json!({
                "status": "ok",
                "resolved": resolved
            }).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        // --- GOUVERNANCE PAR INVARIANTS : INITIALISATION DU MODE ---
        if path == "/api/ide/governance/init_mode" {
            let root_str = payload["root"].as_str().unwrap_or(".");
            let mode_str = payload["mode"].as_str().unwrap_or("normal");
            let root_path = PathBuf::from(root_str);

            let requested_mode = match mode_str {
                "architecture" | "archi" => crate::governance::GovernanceMode::Architecture,
                "constrained" => crate::governance::GovernanceMode::Constrained,
                _ => crate::governance::GovernanceMode::Normal,
            };

            let pm = crate::governance::PolicyManager::new(&root_path);
            match pm.load_or_init(Some(requested_mode)) {
                Ok(policy) => {
                    let resp = Response::from_string(serde_json::json!({
                        "status": "success",
                        "mode": policy.mode,
                        "policy": policy
                    }).to_string()).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({"status": "error", "error": e}).to_string())
                        .with_status_code(500).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
            }
            return;
        }

        // --- GOUVERNANCE PAR INVARIANTS : REVALIDATION DES INVARIANTS (EXECUTION SONDES) ---
        if path == "/api/ide/governance/check_invariants" {
            let root_str = payload["root"].as_str().or_else(|| query.get("root").map(|s| s.as_str())).unwrap_or(".");
            let root_path = PathBuf::from(root_str);

            let python_bin = if cfg!(windows) { "python" } else { "python3" };
            let script_candidates = vec![
                root_path.join("tests/validate_invariants.py"),
                PathBuf::from("tests/validate_invariants.py"),
                PathBuf::from("../tests/validate_invariants.py"),
            ];

            let script_path = script_candidates.into_iter().find(|p| p.exists())
                .unwrap_or_else(|| PathBuf::from("tests/validate_invariants.py"));

            let output = crate::hidden_command(python_bin)
                .arg(&script_path)
                .current_dir(&root_path)
                .output();

            let (success, out_str) = match output {
                Ok(out) => {
                    let combined = format!(
                        "{}\n{}",
                        String::from_utf8_lossy(&out.stdout),
                        String::from_utf8_lossy(&out.stderr)
                    ).trim().to_string();
                    (out.status.success(), combined)
                }
                Err(e) => (false, format!("Erreur exécution python: {}", e)),
            };

            let resp = Response::from_string(serde_json::json!({
                "success": success,
                "output": out_str
            }).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/pty/write" {
            let pty_id = payload["id"].as_str().unwrap_or("term-1");
            let data = payload["data"].as_str().unwrap_or("");
            let res = match crate::pty::PtyManager::global().write(pty_id, data.as_bytes()) {
                Ok(_) => serde_json::json!({"status": "ok"}),
                Err(e) => serde_json::json!({"status": "error", "error": e}),
            };
            let resp = Response::from_string(res.to_string()).with_header(json_header).with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/pty/resize" {
            let pty_id = payload["id"].as_str().unwrap_or("term-1");
            let cols = payload["cols"].as_u64().unwrap_or(100) as u16;
            let rows = payload["rows"].as_u64().unwrap_or(24) as u16;
            let res = match crate::pty::PtyManager::global().resize(pty_id, cols, rows) {
                Ok(_) => serde_json::json!({"status": "ok"}),
                Err(e) => serde_json::json!({"status": "error", "error": e}),
            };
            let resp = Response::from_string(res.to_string()).with_header(json_header).with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/pty/restart" {
            let pty_id = payload["id"].as_str().unwrap_or("term-1");
            let cols = payload["cols"].as_u64().unwrap_or(100) as u16;
            let rows = payload["rows"].as_u64().unwrap_or(24) as u16;
            let res = match crate::pty::PtyManager::global().restart(pty_id, cols, rows) {
                Ok(_) => serde_json::json!({"status": "ok"}),
                Err(e) => serde_json::json!({"status": "error", "error": e}),
            };
            let resp = Response::from_string(res.to_string()).with_header(json_header).with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/logs/clear" {
            crate::engine::react::clear_live_logs();
            let resp = Response::from_string(serde_json::json!({"status": "cleared"}).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/checkpoint/restore" {
            let ws_root = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
            let run_id = payload["run_id"].as_str().unwrap_or("");
            if !ws_root.join(".git").exists() {
                let resp = Response::from_string(serde_json::json!({"status": "error", "error": "Dépôt Git requis pour les checkpoints"}).to_string())
                    .with_status_code(400)
                    .with_header(json_header)
                    .with_header(cors_header);
                req.respond(resp).ok();
                return;
            }
            let target_ref = if run_id.is_empty() {
                "earnest-checkpoint-latest".to_string()
            } else {
                format!("refs/earnest/checkpoints/{}", run_id)
            };
            let verify = crate::hidden_command("git")
                .args(["rev-parse", "--verify", &target_ref])
                .current_dir(&ws_root)
                .output();
            let sha = match verify {
                Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).trim().to_string(),
                _ => {
                    let resp = Response::from_string(serde_json::json!({"status": "error", "error": format!("Checkpoint '{}' introuvable", target_ref)}).to_string())
                        .with_status_code(404)
                        .with_header(json_header)
                        .with_header(cors_header);
                    req.respond(resp).ok();
                    return;
                }
            };
            let checkout = crate::hidden_command("git")
                .args(["checkout", &sha, "--", "."])
                .current_dir(&ws_root)
                .output();
            let resp_json = match checkout {
                Ok(o) if o.status.success() => serde_json::json!({
                    "status": "restored",
                    "run_id": run_id,
                    "commit": sha
                }),
                Ok(o) => serde_json::json!({
                    "status": "error",
                    "error": String::from_utf8_lossy(&o.stderr).trim().to_string()
                }),
                Err(e) => serde_json::json!({"status": "error", "error": e.to_string()}),
            };
            let resp = Response::from_string(resp_json.to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        // --- GOUVERNANCE : CHANGEMENT DE MODE MANUEL ---
        if path == "/api/ide/runs/recent" {
            let project = query.get("project").map(|s| s.as_str()).unwrap_or("");
            let limit = query.get("limit").and_then(|s| s.parse::<i64>().ok()).unwrap_or(5).clamp(1, 50);
            let offset = query.get("offset").and_then(|s| s.parse::<i64>().ok()).unwrap_or(0).max(0);
            let conn = get_connection(None).unwrap();
            let mut items = Vec::new();
            let sql = if project.is_empty() {
                "SELECT id, project_id, prompt, final_answer, status, total_tokens, duration_ms, created_at FROM runs ORDER BY rowid DESC LIMIT ?1 OFFSET ?2"
            } else {
                "SELECT id, project_id, prompt, final_answer, status, total_tokens, duration_ms, created_at FROM runs WHERE project_id = ?1 ORDER BY rowid DESC LIMIT ?2 OFFSET ?3"
            };
            if let Ok(mut stmt) = conn.prepare(sql) {
                let mapper = |row: &rusqlite::Row| {
                    Ok(serde_json::json!({
                        "id": row.get::<_, String>(0)?,
                        "project_id": row.get::<_, String>(1)?,
                        "prompt": row.get::<_, String>(2)?,
                        "final_answer": row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                        "status": row.get::<_, String>(4)?,
                        "total_tokens": row.get::<_, Option<i64>>(5)?.unwrap_or(0),
                        "duration_ms": row.get::<_, Option<i64>>(6)?.unwrap_or(0),
                        "created_at": row.get::<_, Option<String>>(7)?.unwrap_or_default(),
                    }))
                };
                let rows = if project.is_empty() {
                    stmt.query_map(rusqlite::params![limit, offset], mapper)
                } else {
                    stmt.query_map(rusqlite::params![project, limit, offset], mapper)
                };
                if let Ok(r_iter) = rows {
                    for r in r_iter.flatten() {
                        items.push(r);
                    }
                }
            }
            items.reverse();
            let resp = Response::from_string(serde_json::json!({"runs": items}).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/kv_state" {
            let wal_path = std::path::Path::new(".ide").join("ide_state.wal");
            if let Some(parent) = wal_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if req.method().as_str() == "GET" {
                let key = req.url().split("key=").nth(1).unwrap_or("").split('&').next().unwrap_or("");
                let key_decoded = urlencoding::decode(key).unwrap_or_default();
                let resp = match kv_wal_engine::Engine::open(&wal_path) {
                    Ok(engine) => {
                        let val = engine.get(key_decoded.as_bytes()).map(|b| String::from_utf8_lossy(b).to_string());
                        serde_json::json!({ "status": "ok", "key": key_decoded, "value": val })
                    }
                    Err(e) => serde_json::json!({ "status": "error", "error": e.to_string() }),
                };
                let cors = tiny_http::Header::from_bytes(&b"Access-Control-Allow-Origin"[..], &b"*"[..]).unwrap();
                let _ = req.respond(tiny_http::Response::from_string(resp.to_string()).with_header(json_header).with_header(cors));
                return;
            } else if req.method().as_str() == "POST" {
                let key = payload["key"].as_str().unwrap_or("");
                let value = payload["value"].as_str().unwrap_or("");
                if key == "earnest_gov_llm_pair" && !value.trim().is_empty() {
                    if let Ok(conn) = get_connection(None) {
                        let _ = conn.execute(
                            "INSERT INTO app_settings (key, value, is_secret, updated_at) VALUES ('earnest_gov_llm_pair', ?, 0, CURRENT_TIMESTAMP) ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=CURRENT_TIMESTAMP",
                            rusqlite::params![value],
                        );
                    }
                }
                let resp = match kv_wal_engine::Engine::open(&wal_path) {
                    Ok(mut engine) => match engine.put(key.as_bytes(), value.as_bytes()) {
                        Ok(ts) => serde_json::json!({ "status": "ok", "key": key, "commit_ts": ts }),
                        Err(e) => serde_json::json!({ "status": "error", "error": e.to_string() }),
                    },
                    Err(e) => serde_json::json!({ "status": "error", "error": e.to_string() }),
                };
                let cors = tiny_http::Header::from_bytes(&b"Access-Control-Allow-Origin"[..], &b"*"[..]).unwrap();
                let _ = req.respond(tiny_http::Response::from_string(resp.to_string()).with_header(json_header).with_header(cors));
                return;
            }
        }

        if path == "/api/ide/bootstrap" {
            let wal_path = std::path::Path::new(".ide").join("ide_state.wal");
            let (last_project_id, ui_lang) = match kv_wal_engine::Engine::open(&wal_path) {
                Ok(engine) => (
                    engine.get(b"earnest_last_project_id").map(|b| String::from_utf8_lossy(b).to_string()),
                    engine.get(b"earnest_ui_lang").map(|b| String::from_utf8_lossy(b).to_string()),
                ),
                Err(_) => (None, None),
            };
            let resp = serde_json::json!({
                "status": "ok",
                "last_project_id": last_project_id,
                "ui_lang": ui_lang,
            });
            let cors = tiny_http::Header::from_bytes(&b"Access-Control-Allow-Origin"[..], &b"*"[..]).unwrap();
            let _ = req.respond(tiny_http::Response::from_string(resp.to_string()).with_header(json_header).with_header(cors));
            return;
        }

        if path == "/api/ide/browse_folder" {
            let output = crate::hidden_command("powershell")
                .args([
                    "-NoProfile",
                    "-STA",
                    "-Command",
                    "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.FolderBrowserDialog; $d.Description = 'Select Project Root Folder'; if ($d.ShowDialog() -eq 'OK') { Write-Output $d.SelectedPath }",
                ])
                .output();
            let resp = match output {
                Ok(out) => {
                    let selected = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if selected.is_empty() {
                        serde_json::json!({ "status": "cancelled" })
                    } else {
                        serde_json::json!({ "status": "ok", "path": selected })
                    }
                }
                Err(e) => serde_json::json!({ "status": "error", "error": e.to_string() }),
            };
            let cors = tiny_http::Header::from_bytes(&b"Access-Control-Allow-Origin"[..], &b"*"[..]).unwrap();
            let _ = req.respond(tiny_http::Response::from_string(resp.to_string()).with_header(json_header).with_header(cors));
            return;
        }

        if path == "/api/ide/governance/set_mode" {
            let root_str = payload["root"].as_str().unwrap_or(".");
            let mode_str = payload["mode"].as_str().unwrap_or("architecture");
            let root_path = PathBuf::from(root_str);
            let pm = crate::governance::PolicyManager::new(&root_path);
            let mut policy = pm.load_or_init(None).unwrap_or_default();
            policy.mode = match mode_str {
                "normal" => crate::governance::GovernanceMode::Normal,
                "constrained" => crate::governance::GovernanceMode::Constrained,
                _ => crate::governance::GovernanceMode::Architecture,
            };
            match pm.save(&policy) {
                Ok(_) => {
                    let active_model = get_connection(None).ok().and_then(|conn| {
                        if policy.mode != crate::governance::GovernanceMode::Normal {
                            crate::engine::react::set_mode1_delegation_state(
                                &conn,
                                &crate::engine::react::Mode1DelegationState::default(),
                            );
                        }
                        sync_dual_head_active_model(&conn, &root_path, &policy.mode)
                    });
                    let resp = Response::from_string(serde_json::json!({
                        "status": "ok",
                        "mode": policy.mode,
                        "active_model": active_model
                    }).to_string()).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({
                        "status": "error",
                        "error": format!("Erreur sauvegarde policy: {}", e)
                    }).to_string()).with_status_code(500).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
            }
            return;
        }

        if path == "/api/ide/governance/mode1_delegate_approve" {
            let root_path = PathBuf::from(payload["root"].as_str().unwrap_or("."));
            let st = crate::engine::react::Mode1DelegationState {
                active: true,
                brief: payload["brief"].as_str().unwrap_or("").trim().to_string(),
                target_files: payload["target_files"].as_str().unwrap_or("").trim().to_string(),
                verification_cmd: payload["verification_cmd"].as_str().unwrap_or("").trim().to_string(),
            };
            let active_model = get_connection(None).ok().and_then(|conn| {
                crate::engine::react::set_mode1_delegation_state(&conn, &st);
                sync_dual_head_active_model(&conn, &root_path, &crate::governance::GovernanceMode::Normal)
            });
            let resp = Response::from_string(serde_json::json!({
                "status": "DELEGATED",
                "active_model": active_model
            }).to_string()).with_header(json_header).with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/governance/mode1_delegate_cancel" {
            let root_path = PathBuf::from(payload["root"].as_str().unwrap_or("."));
            let active_model = get_connection(None).ok().and_then(|conn| {
                crate::engine::react::set_mode1_delegation_state(
                    &conn,
                    &crate::engine::react::Mode1DelegationState::default(),
                );
                sync_dual_head_active_model(&conn, &root_path, &crate::governance::GovernanceMode::Normal)
            });
            let resp = Response::from_string(serde_json::json!({
                "status": "CANCELLED",
                "active_model": active_model
            }).to_string()).with_header(json_header).with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        // --- GOUVERNANCE PAR INVARIANTS : APPROBATION REVUE ARCHITECTURE (Mode 3 -> Mode 2) ---
        if path == "/api/ide/governance/review_approve" {
            let root_str = payload["root"].as_str().unwrap_or(".");
            let root_path = PathBuf::from(root_str);
            let pm = crate::governance::PolicyManager::new(&root_path);
            let mut policy = pm.load_or_init(None).unwrap_or_default();

            let inv_path = root_path.join(&policy.invariants_file);
            let _lock_path = root_path.join(&policy.lock_file);

            if !inv_path.exists() {
                let resp = Response::from_string(serde_json::json!({
                    "status": "error",
                    "error": format!("Fichier {} introuvable pour scellement", policy.invariants_file)
                }).to_string()).with_status_code(400).with_header(json_header).with_header(cors_header);
                req.respond(resp).ok();
                return;
            }

            // Lire les invariants et sceller cryptographiquement avec chmod 444 (set_readonly(true))
            let inv_content = fs::read_to_string(&inv_path).unwrap_or_default();
            let inv_file: crate::governance::InvariantsFile = match serde_json::from_str(&inv_content) {
                Ok(f) => f,
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({
                        "status": "error",
                        "error": format!("Erreur parse JSON invariants: {}", e)
                    }).to_string()).with_status_code(400).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                    return;
                }
            };

            // Scellement
            match crate::governance::invariants::seal_invariants(&root_path, &policy.invariants_file, &policy.lock_file, &inv_file) {
                Ok(sealed_hash) => {
                    // Transition d'état : Passage en Mode 2 Contraint
                    policy.mode = crate::governance::GovernanceMode::Constrained;
                    pm.save(&policy).ok();
                    let _ = fs::write(root_path.join(".ide").join("passed_contracts.json"), "[]");
                    let active_model = get_connection(None)
                        .ok()
                        .and_then(|conn| sync_dual_head_active_model(&conn, &root_path, &policy.mode));

                    // Journal d'audit
                    let logger = crate::governance::AuditLogger::new(&root_path, &policy.audit_log);
                    let entry = crate::governance::AuditEntry {
                        event_id: format!("seal_{}", &uuid::Uuid::new_v4().to_string().replace('-', "")[..8]),
                        timestamp: chrono::Utc::now().to_rfc3339(),
                        initiator: "developer_ui".to_string(),
                        target_invariant_id: "ALL_CONTRACTS".to_string(),
                        reason: "Approbation de l'architecture initiale et scellement SHA-256 (Mode 3 -> Mode 2)".to_string(),
                        previous_hash: "NONE".to_string(),
                        new_hash: sealed_hash.clone(),
                        diff: "Initial Seal".to_string(),
                        approved_by: "developer".to_string(),
                    };
                    logger.append(&entry).ok();

                    let resp = Response::from_string(serde_json::json!({
                        "status": "SEALED",
                        "new_mode": "constrained",
                        "sealed_hash": sealed_hash,
                        "contracts_count": inv_file.contracts.len(),
                        "active_model": active_model
                    }).to_string()).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({"status": "error", "error": e}).to_string())
                        .with_status_code(500).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
            }
            return;
        }

        // --- GOUVERNANCE PAR INVARIANTS : APPROBATION MUTATION CONTRAT (Mode 2) ---
        if path == "/api/ide/governance/mutation_approve" {
            let root_str = payload["root"].as_str().unwrap_or(".");
            let target_contract_id = payload["target_contract_id"].as_str().unwrap_or("");
            let reason = payload["reason"].as_str().unwrap_or("Mutation approuvée par le développeur");
            let diff_str = payload["diff"].as_str().unwrap_or("");
            let root_path = PathBuf::from(root_str);

            let pm = crate::governance::PolicyManager::new(&root_path);
            let policy = pm.load_or_init(None).unwrap_or_default();

            // Récupérer l'ancien hash
            let prev_hash = crate::governance::invariants::verify_invariants_lock(&root_path, &policy.invariants_file, &policy.lock_file)
                .unwrap_or_else(|_| "UNKNOWN".to_string());

            // Déverrouillage explicite (set_readonly(false)), modification et re-scellement immédiat (Contrainte 3)
            let mutate_result = crate::governance::invariants::mutate_invariants(
                &root_path,
                &policy.invariants_file,
                &policy.lock_file,
                |inv_file| {
                    // Si des updated_probes ou contract sont fournis dans le payload
                    if let Some(probes_val) = payload.get("updated_probes").and_then(|v| v.as_array()) {
                        if let Some(target_contract) = inv_file.contracts.iter_mut().find(|c| c.id == target_contract_id) {
                            let mut new_probes: Vec<crate::governance::ProbeSpec> = Vec::new();
                            for pv in probes_val {
                                if let Ok(probe) = serde_json::from_value(pv.clone()) {
                                    new_probes.push(probe);
                                }
                            }
                            if !new_probes.is_empty() {
                                target_contract.probes = new_probes;
                            }
                        }
                    }
                    Ok(())
                }
            );

            match mutate_result {
                Ok(new_hash) => {
                    // Journal d'audit append-only
                    let logger = crate::governance::AuditLogger::new(&root_path, &policy.audit_log);
                    let entry = crate::governance::AuditEntry {
                        event_id: format!("mut_{}", &uuid::Uuid::new_v4().to_string().replace('-', "")[..8]),
                        timestamp: chrono::Utc::now().to_rfc3339(),
                        initiator: payload["initiator"].as_str().unwrap_or("developer").to_string(),
                        target_invariant_id: target_contract_id.to_string(),
                        reason: reason.to_string(),
                        previous_hash: prev_hash,
                        new_hash: new_hash.clone(),
                        diff: diff_str.to_string(),
                        approved_by: "developer".to_string(),
                    };
                    logger.append(&entry).ok();

                    let resp = Response::from_string(serde_json::json!({
                        "status": "MUTATION_SEALED",
                        "new_hash": new_hash,
                        "target_contract_id": target_contract_id
                    }).to_string()).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({"status": "error", "error": e}).to_string())
                        .with_status_code(500).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
            }
            return;
        }

        // --- SHELL-GUARD : DÉBLOCAGE TEMPORAIRE (SESSION EN COURS + DOSSIER ACTIF UNIQUEMENT) ---
        if path == "/api/ide/shell_guard/allow" {
            let root = payload["root"].as_str().unwrap_or(".");
            let full_cmd = payload["full_command"].as_str().unwrap_or("");
            let cmd_name = payload["command_name"].as_str().unwrap_or("");
            let kind = payload["kind"].as_str().unwrap_or("interactive");
            let scope = if kind == "dangerous" {
                shell_guard::AllowScope::ExactCommand
            } else {
                shell_guard::AllowScope::ProgramName
            };
            shell_guard::allow_for_session(std::path::Path::new(root), full_cmd, cmd_name, scope);
            let resp = Response::from_string(serde_json::json!({
                "status": "ALLOWED_FOR_SESSION",
                "workspace": root,
                "command": full_cmd
            }).to_string()).with_header(json_header).with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        // --- BASE DE CONNAISSANCES D'EXPÉRIENCE (BCPE) : ANNOTATION & VALIDATION ---
        if path == "/api/ide/kb/annotate" {
            if let Some((st, body)) = try_proxy_bcpe_http("POST", "/entries/annotate", Some(&payload)) {
                let resp = Response::from_string(body)
                    .with_status_code(st)
                    .with_header(json_header)
                    .with_header(cors_header);
                req.respond(resp).ok();
                return;
            }
            let entry_id = payload["entry_id"].as_i64().unwrap_or(0);
            let new_status = payload["status"].as_str().unwrap_or("valide");
            let annotator = payload["annotator"].as_str().unwrap_or("developer");
            let correction = payload["correction"].as_str();

            let kb_path = resolve_kb_db_path();

            if let Ok(conn) = rusqlite::Connection::open(&kb_path) {
                let now = chrono::Utc::now().to_rfc3339();
                let res = if let Some(corr) = correction {
                    conn.execute(
                        "UPDATE entries SET status = ?, validated_by = ?, validated_at = ?, correction = ?, updated_at = ? WHERE entry_id = ?",
                        rusqlite::params![new_status, annotator, now, corr, now, entry_id],
                    )
                } else {
                    conn.execute(
                        "UPDATE entries SET status = ?, validated_by = ?, validated_at = ?, updated_at = ? WHERE entry_id = ?",
                        rusqlite::params![new_status, annotator, now, now, entry_id],
                    )
                };

                match res {
                    Ok(affected) => {
                        let resp = Response::from_string(serde_json::json!({
                            "status": "OK",
                            "affected": affected,
                            "entry_id": entry_id,
                            "new_status": new_status,
                            "validated_by": annotator,
                            "validated_at": now
                        }).to_string()).with_header(json_header).with_header(cors_header);
                        req.respond(resp).ok();
                        return;
                    }
                    Err(e) => {
                        let resp = Response::from_string(serde_json::json!({"status": "error", "error": e.to_string()}).to_string())
                            .with_status_code(500).with_header(json_header).with_header(cors_header);
                        req.respond(resp).ok();
                        return;
                    }
                }
            }

            let resp = Response::from_string(serde_json::json!({"status": "error", "error": "kb.db inaccessible"}).to_string())
                .with_status_code(500).with_header(json_header).with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        // --- BASE DE CONNAISSANCES D'EXPÉRIENCE (BCPE) : CRÉATION / MISE À JOUR PRODUIT ---
        if path == "/api/ide/kb/products" {
            if let Some((st, body)) = try_proxy_bcpe_http("POST", "/products/create", Some(&payload)) {
                let resp = Response::from_string(body)
                    .with_status_code(st)
                    .with_header(json_header)
                    .with_header(cors_header);
                req.respond(resp).ok();
                return;
            }
            let raw_id = payload["product_id"].as_str().unwrap_or("").trim().to_lowercase();
            let product_id: String = raw_id
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
                .collect();
            let product_id = product_id.trim_matches('-').to_string();
            let name = payload["name"].as_str().unwrap_or("").trim();
            let display_name = if name.is_empty() { product_id.as_str() } else { name };
            let current_version = payload["current_version"].as_str().unwrap_or("1.0.0").trim();
            let version_opt = if current_version.is_empty() { None } else { Some(current_version) };

            if product_id.is_empty() {
                let resp = Response::from_string(serde_json::json!({"status": "error", "error": "L'identifiant du produit est obligatoire"}).to_string())
                    .with_status_code(400).with_header(json_header).with_header(cors_header);
                req.respond(resp).ok();
                return;
            }

            let kb_path = resolve_kb_db_path();

            if let Ok(conn) = rusqlite::Connection::open(&kb_path) {
                match conn.execute(
                    "INSERT INTO products (product_id, name, current_version) VALUES (?, ?, ?) ON CONFLICT(product_id) DO UPDATE SET name = excluded.name, current_version = excluded.current_version",
                    rusqlite::params![product_id, display_name, version_opt],
                ) {
                    Ok(_) => {
                        let resp = Response::from_string(serde_json::json!({
                            "status": "CREATED",
                            "product": {
                                "product_id": product_id,
                                "name": display_name,
                                "current_version": current_version
                            }
                        }).to_string()).with_header(json_header).with_header(cors_header);
                        req.respond(resp).ok();
                        return;
                    }
                    Err(e) => {
                        let resp = Response::from_string(serde_json::json!({"status": "error", "error": format!("{}", e)}).to_string())
                            .with_status_code(500).with_header(json_header).with_header(cors_header);
                        req.respond(resp).ok();
                        return;
                    }
                }
            }
            let resp = Response::from_string(serde_json::json!({"status": "error", "error": "Impossible d'ouvrir kb.db"}).to_string())
                .with_status_code(500).with_header(json_header).with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        // --- BASE DE CONNAISSANCES D'EXPÉRIENCE (BCPE) : MISE À JOUR D'UNE ENTRÉE ---
        if path == "/api/ide/kb/update" {
            if let Some((st, body)) = try_proxy_bcpe_http("POST", "/entries/update", Some(&payload)) {
                let resp = Response::from_string(body)
                    .with_status_code(st)
                    .with_header(json_header)
                    .with_header(cors_header);
                req.respond(resp).ok();
                return;
            }
            let entry_id = payload["entry_id"].as_i64().unwrap_or(0);
            let _product_id = payload["product_id"].as_str().unwrap_or("earnest").trim();
            let kind = payload["kind"].as_str().unwrap_or("regle");
            let title = payload["title"].as_str().unwrap_or("").trim();
            let symptom = payload["symptom"].as_str().unwrap_or("").trim();
            let cause = payload["cause"].as_str().unwrap_or("").trim();
            let correction = payload["correction"].as_str().unwrap_or("").trim();
            let example = payload["example"].as_str().unwrap_or("").trim();

            if entry_id <= 0 || title.is_empty() || correction.is_empty() {
                let resp = Response::from_string(serde_json::json!({"status": "error", "error": "entry_id, titre et solution sont obligatoires"}).to_string())
                    .with_status_code(400).with_header(json_header).with_header(cors_header);
                req.respond(resp).ok();
                return;
            }
            let kb_path = resolve_kb_db_path();
            let now = chrono::Utc::now().to_rfc3339();
            if let Ok(conn) = rusqlite::Connection::open(&kb_path) {
                match conn.execute(
                    "UPDATE entries SET kind = ?, title = ?, symptom = ?, cause = ?, correction = ?, example = ?, updated_at = ? WHERE entry_id = ?",
                    rusqlite::params![
                        kind,
                        title,
                        if symptom.is_empty() { None } else { Some(symptom) },
                        if cause.is_empty() { None } else { Some(cause) },
                        correction,
                        if example.is_empty() { None } else { Some(example) },
                        now,
                        entry_id
                    ],
                ) {
                    Ok(n) if n > 0 => {
                        let resp = Response::from_string(serde_json::json!({"status": "UPDATED", "entry_id": entry_id}).to_string())
                            .with_header(json_header).with_header(cors_header);
                        req.respond(resp).ok();
                        return;
                    }
                    Ok(_) => {
                        let resp = Response::from_string(serde_json::json!({"status": "error", "error": "Entrée introuvable"}).to_string())
                            .with_status_code(404).with_header(json_header).with_header(cors_header);
                        req.respond(resp).ok();
                        return;
                    }
                    Err(e) => {
                        let resp = Response::from_string(serde_json::json!({"status": "error", "error": format!("{}", e)}).to_string())
                            .with_status_code(500).with_header(json_header).with_header(cors_header);
                        req.respond(resp).ok();
                        return;
                    }
                }
            }
            let resp = Response::from_string(serde_json::json!({"status": "error", "error": "Impossible d'ouvrir kb.db"}).to_string())
                .with_status_code(500).with_header(json_header).with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        // --- BASE DE CONNAISSANCES D'EXPÉRIENCE (BCPE) : SUPPRESSION D'UNE ENTRÉE ---
        if path == "/api/ide/kb/delete" {
            if let Some((st, body)) = try_proxy_bcpe_http("POST", "/entries/delete", Some(&payload)) {
                let resp = Response::from_string(body)
                    .with_status_code(st)
                    .with_header(json_header)
                    .with_header(cors_header);
                req.respond(resp).ok();
                return;
            }
            let entry_id = payload["entry_id"].as_i64().unwrap_or(0);
            if entry_id <= 0 {
                let resp = Response::from_string(serde_json::json!({"status": "error", "error": "entry_id invalide"}).to_string())
                    .with_status_code(400).with_header(json_header).with_header(cors_header);
                req.respond(resp).ok();
                return;
            }
            let kb_path = resolve_kb_db_path();
            if let Ok(conn) = rusqlite::Connection::open(&kb_path) {
                match conn.execute("DELETE FROM entries WHERE entry_id = ?", rusqlite::params![entry_id]) {
                    Ok(n) if n > 0 => {
                        let resp = Response::from_string(serde_json::json!({"status": "DELETED", "entry_id": entry_id}).to_string())
                            .with_header(json_header).with_header(cors_header);
                        req.respond(resp).ok();
                        return;
                    }
                    Ok(_) => {
                        let resp = Response::from_string(serde_json::json!({"status": "error", "error": "Entrée introuvable"}).to_string())
                            .with_status_code(404).with_header(json_header).with_header(cors_header);
                        req.respond(resp).ok();
                        return;
                    }
                    Err(e) => {
                        let resp = Response::from_string(serde_json::json!({"status": "error", "error": format!("{}", e)}).to_string())
                            .with_status_code(500).with_header(json_header).with_header(cors_header);
                        req.respond(resp).ok();
                        return;
                    }
                }
            }
            let resp = Response::from_string(serde_json::json!({"status": "error", "error": "Impossible d'ouvrir kb.db"}).to_string())
                .with_status_code(500).with_header(json_header).with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        // --- BASE DE CONNAISSANCES D'EXPÉRIENCE (BCPE) : CRÉATION D'UNE RÈGLE/PIÈGE ---
        if path == "/api/ide/preview/stop" {
            let old = preview_proc_slot().lock().ok().and_then(|mut g| g.take());
            let stopped = if let Some((_, mut child)) = old {
                let _ = child.kill();
                let _ = child.wait();
                true
            } else {
                false
            };
            let resp = Response::from_string(serde_json::json!({ "status": "stopped", "was_running": stopped }).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/ide/preview/start" {
            let root_str = payload["root"].as_str().unwrap_or(".");
            let root_path = PathBuf::from(root_str);
            if let Some((_, mut old)) = preview_proc_slot().lock().ok().and_then(|mut g| g.take()) {
                let _ = old.kill();
                let _ = old.wait();
            }

            let port: u16 = payload["port"]
                .as_u64()
                .and_then(|p| u16::try_from(p).ok())
                .filter(|&p| p > 0)
                .unwrap_or_else(|| {
                    std::net::TcpListener::bind("127.0.0.1:0")
                        .ok()
                        .and_then(|l| l.local_addr().ok().map(|a| a.port()))
                        .unwrap_or(3456)
                });

            let pkg_path = root_path.join("package.json");
            let has_pkg_start = fs::read_to_string(&pkg_path)
                .ok()
                .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
                .and_then(|v| v["scripts"]["start"].as_str().map(|st| !st.trim().is_empty()))
                .unwrap_or(false);

            let (mut cmd, label, workdir) = if root_path.join("src").join("server.js").exists() {
                let mut c = crate::hidden_command("node");
                c.arg("src/server.js");
                (c, "node src/server.js".to_string(), root_path.clone())
            } else if root_path.join("server.js").exists() {
                let mut c = crate::hidden_command("node");
                c.arg("server.js");
                (c, "node server.js".to_string(), root_path.clone())
            } else if has_pkg_start {
                let c = if cfg!(target_os = "windows") {
                    let mut w = crate::hidden_command("cmd");
                    w.args(["/C", "npm", "start"]);
                    w
                } else {
                    let mut u = crate::hidden_command("npm");
                    u.arg("start");
                    u
                };
                (c, "npm start".to_string(), root_path.clone())
            } else if root_path.join("Cargo.toml").exists() && root_path.join("src").join("main.rs").exists() {
                let mut c = crate::hidden_command("cargo");
                c.args(["run", "--quiet"]);
                (c, format!("cargo run (port {})", port), root_path.clone())
            } else if root_path.join("public").join("index.html").exists() {
                let mut c = crate::hidden_command("py");
                c.args(["-3", "-m", "http.server", &port.to_string()]);
                (c, format!("http.server {}", port), root_path.join("public"))
            } else if root_path.join("index.html").exists() {
                let mut c = crate::hidden_command("py");
                c.args(["-3", "-m", "http.server", &port.to_string()]);
                (c, format!("http.server {}", port), root_path.clone())
            } else {
                let resp = Response::from_string(serde_json::json!({
                    "status": "error",
                    "error": "Aucun point d'entrée web détecté (src/server.js, server.js, package.json scripts.start, ou index.html)."
                }).to_string()).with_status_code(400).with_header(json_header).with_header(cors_header);
                req.respond(resp).ok();
                return;
            };

            cmd.current_dir(&workdir)
                .env("PORT", port.to_string())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());

            match cmd.spawn() {
                Ok(mut child) => {
                    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
                    let mut ready = false;
                    let mut exited_status: Option<std::process::ExitStatus> = None;
                    let max_polls = if label.starts_with("cargo ") { 60 } else { 20 };
                    for _ in 0..max_polls {
                        if let Ok(Some(st)) = child.try_wait() {
                            exited_status = Some(st);
                            break;
                        }
                        if std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(150)).is_ok() {
                            ready = true;
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(100));
                    }
                    if let Some(st) = exited_status {
                        let resp = Response::from_string(serde_json::json!({
                            "status": "error",
                            "error": format!("Le serveur '{}' s'est arrêté immédiatement (code {:?}).", label, st.code())
                        }).to_string()).with_status_code(500).with_header(json_header).with_header(cors_header);
                        req.respond(resp).ok();
                        return;
                    }
                    if let Ok(mut guard) = preview_proc_slot().lock() {
                        *guard = Some((port, child));
                    }
                    let url = format!("http://127.0.0.1:{}", port);
                    let resp = Response::from_string(serde_json::json!({
                        "status": "running",
                        "url": url,
                        "port": port,
                        "cmd": label,
                        "ready": ready
                    }).to_string()).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({
                        "status": "error",
                        "error": format!("Impossible de démarrer '{}' : {}", label, e)
                    }).to_string()).with_status_code(500).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
            }
            return;
        }

        if path == "/api/ide/kb/create" {
            if let Some((st, body)) = try_proxy_bcpe_http("POST", "/entries/create", Some(&payload)) {
                let resp = Response::from_string(body)
                    .with_status_code(st)
                    .with_header(json_header)
                    .with_header(cors_header);
                req.respond(resp).ok();
                return;
            }
            let product_id = payload["product_id"].as_str().unwrap_or("earnest");
            let kind = payload["kind"].as_str().unwrap_or("regle");
            let title = payload["title"].as_str().unwrap_or("").trim();
            let symptom = payload["symptom"].as_str().unwrap_or("").trim();
            let cause = payload["cause"].as_str().unwrap_or("").trim();
            let correction = payload["correction"].as_str().unwrap_or("").trim();
            let example = payload["example"].as_str().unwrap_or("").trim();
            let author = payload["author"].as_str().unwrap_or("developer");

            if title.is_empty() || correction.is_empty() {
                let resp = Response::from_string(serde_json::json!({"status": "error", "error": "Le titre et la solution sont obligatoires"}).to_string())
                    .with_status_code(400).with_header(json_header).with_header(cors_header);
                req.respond(resp).ok();
                return;
            }

            let kb_path = resolve_kb_db_path();

            let subject_key = format!("usr_{}", &uuid::Uuid::new_v4().to_string().replace('-', "")[..10]);
            let now = chrono::Utc::now().to_rfc3339();

            if let Ok(conn) = rusqlite::Connection::open(&kb_path) {
                conn.execute(
                    "INSERT OR IGNORE INTO products (product_id, name, current_version) VALUES (?, ?, ?)",
                    rusqlite::params![product_id, product_id, "1.0.0"],
                ).ok();

                let res = conn.execute(
                    "INSERT INTO entries (product_id, subject_key, kind, title, symptom, cause, correction, example, status, source, validated_by, validated_at, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'valide', 'human_expert', ?, ?, ?, ?)",
                    rusqlite::params![
                        product_id,
                        subject_key,
                        kind,
                        title,
                        if symptom.is_empty() { None } else { Some(symptom) },
                        if cause.is_empty() { None } else { Some(cause) },
                        correction,
                        if example.is_empty() { None } else { Some(example) },
                        author,
                        now,
                        now,
                        now
                    ],
                );

                match res {
                    Ok(_) => {
                        let last_id = conn.last_insert_rowid();
                        let resp = Response::from_string(serde_json::json!({
                            "status": "CREATED",
                            "entry_id": last_id,
                            "subject_key": subject_key
                        }).to_string()).with_header(json_header).with_header(cors_header);
                        req.respond(resp).ok();
                        return;
                    }
                    Err(e) => {
                        let resp = Response::from_string(serde_json::json!({"status": "error", "error": e.to_string()}).to_string())
                            .with_status_code(500).with_header(json_header).with_header(cors_header);
                        req.respond(resp).ok();
                        return;
                    }
                }
            }

            let resp = Response::from_string(serde_json::json!({"status": "error", "error": "kb.db inaccessible"}).to_string())
                .with_status_code(500).with_header(json_header).with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

    }

    // 3. FICHIERS STATIQUES (UI EMBARQUÉE OU SERVIE)
    serve_static_asset(req, &path);
}

fn serve_static_asset(req: tiny_http::Request, path: &str) {
    let asset_path = if path == "/" || path.is_empty() {
        "index.html".to_string()
    } else {
        path.trim_start_matches('/').to_string()
    };

    let mime_type = match asset_path.split('.').last().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" => "application/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "ttf" => "font/ttf",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        _ => "text/plain; charset=utf-8",
    };

    let content_type = Header::from_bytes(&b"Content-Type"[..], mime_type.as_bytes()).unwrap();

    // 1. Essai de lecture directe sur disque (pour live dev sans recompile)
    let local_fs_path = PathBuf::from("earnest-ide/ui").join(&asset_path);
    if local_fs_path.exists() && local_fs_path.is_file() {
        if let Ok(bytes) = fs::read(&local_fs_path) {
            let resp = Response::from_data(bytes).with_header(content_type);
            req.respond(resp).ok();
            return;
        }
    }

    // 2. Fallback sur l'asset embarqué
    if let Some(file) = Asset::get(&asset_path) {
        let resp = Response::from_data(file.data.into_owned()).with_header(content_type);
        req.respond(resp).ok();
        return;
    }

    // Si la ressource demandée était un asset statique (.js, .css, .json, .ttf, etc.) non trouvé, renvoyer 404 au lieu du HTML
    if asset_path.contains('.') {
        req.respond(Response::empty(404)).ok();
        return;
    }

    // 3. Fallback SPA index.html (uniquement pour les routes de navigation sans extension)
    if let Some(file) = Asset::get("index.html") {
        let html_type = Header::from_bytes(&b"Content-Type"[..], &b"text/html; charset=utf-8"[..]).unwrap();
        let resp = Response::from_data(file.data.into_owned()).with_header(html_type);
        req.respond(resp).ok();
        return;
    }

    req.respond(Response::empty(404)).ok();
}

fn ensure_model_metadata_columns(conn: &rusqlite::Connection) {
    let _ = conn.execute("ALTER TABLE model_providers ADD COLUMN thinking_values TEXT", []);
    let _ = conn.execute("ALTER TABLE model_providers ADD COLUMN default_thinking TEXT", []);
    let _ = conn.execute("ALTER TABLE model_providers ADD COLUMN context_chars INTEGER", []);
    let _ = conn.execute("ALTER TABLE model_providers ADD COLUMN dialect_profile TEXT", []);
}

fn probe_model_capabilities(provider_type: &str, base_url: &str, model: &str) -> (Vec<String>, String, usize) {
    let mut values = vec!["off".to_string()];
    let mut default_val = "off".to_string();
    let mut context_chars = if base_url.contains("deepseek") {
        160_000usize
    } else if base_url.contains("127.0.0.1") || base_url.contains("localhost") {
        24_000usize
    } else {
        60_000usize
    };

    if provider_type != "ollama" && !base_url.contains("deepseek") {
        values = vec![
            "off".to_string(),
            "low".to_string(),
            "medium".to_string(),
            "high".to_string(),
            "xhigh".to_string(),
            "max".to_string(),
        ];
    }

    if provider_type == "ollama" {
        let show_url = format!("{}/api/show", base_url.trim_end_matches('/'));
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(6))
            .build()
            .unwrap_or_else(|_| reqwest::blocking::Client::new());
        if let Ok(resp) = client.post(&show_url).json(&serde_json::json!({ "model": model })).send() {
            if let Ok(data) = resp.json::<serde_json::Value>() {
                if let Some(params) = data["parameters"].as_str() {
                    for line in params.lines() {
                        if line.trim_start().starts_with("num_ctx") {
                            if let Some(n) = line.split_whitespace().last().and_then(|s| s.parse::<usize>().ok()) {
                                context_chars = (n * 3).clamp(16_000, 180_000);
                            }
                        }
                    }
                }
                if let Some(arr) = data["thinking"]["values"].as_array() {
                    for v in arr {
                        if let Some(s) = v.as_str() {
                            if !values.contains(&s.to_string()) {
                                values.push(s.to_string());
                            }
                        }
                    }
                    default_val = data["thinking"]["default"].as_str().unwrap_or("medium").to_string();
                } else if data.get("thinking").is_some()
                    || data["capabilities"].as_array().map(|c| c.iter().any(|x| x.as_str() == Some("thinking"))).unwrap_or(false)
                {
                    values.push("on".to_string());
                    default_val = "on".to_string();
                }
            }
        }
    } else {
        let m_low = model.to_lowercase();
        let url_low = base_url.to_lowercase();
        if url_low.contains("deepseek") || m_low.contains("deepseek") {
            values = vec!["off".into(), "low".into(), "medium".into(), "high".into()];
            default_val = if m_low.contains("reasoner") { "medium" } else { "off" }.into();
        } else if m_low.starts_with("o1") || m_low.starts_with("o3") || m_low.contains("thinking") {
            values = vec!["low".into(), "medium".into(), "high".into()];
            default_val = "medium".into();
        }
    }

    (values, default_val, context_chars)
}

fn inspect_project_meta(
    conn: &rusqlite::Connection,
    project_id: &str,
    root_path: &str,
) -> serde_json::Value {
    let rp = std::path::Path::new(root_path);
    let exists = rp.is_dir();
    let stack = if !exists {
        "Missing"
    } else if rp.join("Cargo.toml").is_file() {
        "Rust"
    } else if rp.join("package.json").is_file() {
        "Node.js"
    } else if rp.join("pyproject.toml").is_file() || rp.join("requirements.txt").is_file() {
        "Python"
    } else if rp.join("go.mod").is_file() {
        "Go"
    } else if rp.join("index.html").is_file() || rp.join("public/index.html").is_file() {
        "Web"
    } else {
        "Other"
    };

    let git_branch = std::fs::read_to_string(rp.join(".git/HEAD"))
        .ok()
        .map(|s| {
            let t = s.trim();
            t.strip_prefix("ref: refs/heads/").unwrap_or(t).to_string()
        })
        .unwrap_or_default();

    let gov_mode = std::fs::read_to_string(rp.join(".ide/policy.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v["mode"].as_str().map(|m| m.to_string()))
        .unwrap_or_else(|| "normal".to_string());

    let invariants_count = std::fs::read_to_string(rp.join(".ide/invariants.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v["contracts"].as_array().map(|a| a.len()))
        .unwrap_or(0);

    let shadow_exists = rp.join(".ide/shadow_worktree").exists() || rp.join(".ide/shadow_target").exists();

    let (runs_count, total_tokens): (i64, i64) = conn
        .query_row(
            "SELECT COUNT(*), COALESCE(SUM(total_tokens), 0) FROM runs WHERE project_id = ?1",
            rusqlite::params![project_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or((0, 0));

    let last_run_status: String = conn
        .query_row(
            "SELECT status FROM runs WHERE project_id = ?1 ORDER BY created_at DESC LIMIT 1",
            rusqlite::params![project_id],
            |r| r.get(0),
        )
        .unwrap_or_default();

    serde_json::json!({
        "exists": exists,
        "stack": stack,
        "git_branch": git_branch,
        "gov_mode": gov_mode,
        "invariants_count": invariants_count,
        "shadow_exists": shadow_exists,
        "runs_count": runs_count,
        "total_tokens": total_tokens,
        "last_run_status": last_run_status,
    })
}

fn scaffold_project_template(root: &std::path::Path, name: &str, template: &str) {
    let slug: String = name
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let pkg = if slug.is_empty() { "app".to_string() } else { slug };
    match template {
        "rust_std" if !root.join("Cargo.toml").exists() => {
            let _ = std::fs::create_dir_all(root.join("src"));
            let _ = std::fs::write(
                root.join("Cargo.toml"),
                format!("[package]\nname = \"{}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\n", pkg),
            );
            let _ = std::fs::write(
                root.join("src/main.rs"),
                format!("fn main() {{\n    println!(\"Hello from {}!\");\n}}\n", name),
            );
        }
        "node_esm" if !root.join("package.json").exists() => {
            let _ = std::fs::create_dir_all(root.join("src"));
            let _ = std::fs::write(
                root.join("package.json"),
                format!("{{\n  \"name\": \"{}\",\n  \"version\": \"0.1.0\",\n  \"type\": \"module\",\n  \"private\": true,\n  \"scripts\": {{ \"start\": \"node src/index.js\", \"test\": \"node --test\" }}\n}}\n", pkg),
            );
            let _ = std::fs::write(root.join("src/index.js"), format!("console.log('Hello from {}');\n", name));
        }
        "python" if !root.join("pyproject.toml").exists() => {
            let _ = std::fs::write(root.join("pyproject.toml"), format!("[project]\nname = \"{}\"\nversion = \"0.1.0\"\n", pkg));
            let _ = std::fs::write(root.join("main.py"), format!("if __name__ == '__main__':\n    print('Hello from {}')\n", name));
        }
        "web_vanilla" if !root.join("index.html").exists() => {
            let _ = std::fs::write(
                root.join("index.html"),
                format!("<!DOCTYPE html>\n<html lang=\"fr\">\n<head><meta charset=\"utf-8\"><title>{}</title></head>\n<body><h1>{}</h1><script type=\"module\" src=\"app.js\"></script></body>\n</html>\n", name, name),
            );
            let _ = std::fs::write(root.join("app.js"), "console.log('App ready');\n");
        }
        _ => {}
    }
}

fn ensure_bcpe_http_daemon() {
    let base = std::env::var("EARNEST_BCPE_HTTP_URL")
        .unwrap_or_else(|_| "http://127.0.0.1:4190".to_string());
    let host_port = base
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .split('/')
        .next()
        .unwrap_or("127.0.0.1:4190")
        .to_string();

    if let Ok(addr) = host_port.parse::<std::net::SocketAddr>() {
        if std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(150)).is_ok() {
            return;
        }
    }

    let kb_db = resolve_kb_db_path();
    let exe_name = if cfg!(target_os = "windows") { "kb.exe" } else { "kb" };
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join(exe_name));
        }
    }
    if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
        candidates.push(PathBuf::from(local_app).join("Earnest").join("bin").join(exe_name));
    }
    if let Some(repo_bin) = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .map(|root| root.join("earnest-bcpe").join("target").join("release").join(exe_name))
    {
        candidates.push(repo_bin);
    }

    let bin = candidates.into_iter().find(|p| p.is_file()).unwrap_or_else(|| PathBuf::from(exe_name));
    let mut cmd = crate::hidden_command(bin);
    cmd.arg("--db")
        .arg(&kb_db)
        .arg("http-serve")
        .arg("--addr")
        .arg(&host_port)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let _ = cmd.spawn();
}

fn try_proxy_bcpe_http(
    method: &str,
    path_and_query: &str,
    body: Option<&serde_json::Value>,
) -> Option<(u16, String)> {
    let base = std::env::var("EARNEST_BCPE_HTTP_URL")
        .unwrap_or_else(|_| "http://127.0.0.1:4190".to_string());
    let url = format!("{}{}", base.trim_end_matches('/'), path_and_query);
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(std::time::Duration::from_millis(250))
        .timeout(std::time::Duration::from_secs(3))
        .build()
        .ok()?;
    let req = if method.eq_ignore_ascii_case("POST") {
        client.post(&url).json(body.unwrap_or(&serde_json::json!({})))
    } else {
        client.get(&url)
    };
    let resp = req.send().ok()?;
    let status = resp.status().as_u16();
    let text = resp.text().ok()?;
    Some((status, text))
}

fn resolve_kb_db_path() -> PathBuf {
    crate::tools::resolve_kb_db_path()
}

/// Synchronizes `app_settings.default_model` and `model_providers.priority` with the
/// configured dual-head pair (`arch_model` in Mode 3 / Mode 1 framing, `real_model` in Mode 2 / Mode 1 execution).
fn sync_dual_head_active_model(
    conn: &rusqlite::Connection,
    root_path: &std::path::Path,
    mode: &crate::governance::GovernanceMode,
) -> Option<String> {
    let val = crate::engine::react::read_dual_head_pair_json(conn, root_path)?;
    let arch = val["arch_model"].as_str().map(str::trim).unwrap_or("");
    let real = val["real_model"].as_str().map(str::trim).unwrap_or("");
    if arch.is_empty() || real.is_empty() || arch == real {
        return None;
    }

    let wanted = match mode {
        crate::governance::GovernanceMode::Architecture => arch,
        crate::governance::GovernanceMode::Constrained => real,
        crate::governance::GovernanceMode::Normal => {
            if !val["mode1_bicephale"].as_bool().unwrap_or(false) {
                return None;
            }
            if crate::engine::react::get_mode1_delegation_state(conn).active {
                real
            } else {
                // Respect the model explicitly selected by the user in #chat-model-select
                // during Mode 1 framing instead of silently overriding it with `arch`.
                return None;
            }
        }
    };
    let resolved_id: String = match conn.query_row(
        "SELECT id FROM model_providers WHERE is_enabled = 1 AND (id = ?1 OR model = ?1 OR name = ?1) LIMIT 1",
        rusqlite::params![wanted],
        |r| r.get(0),
    ) {
        Ok(id) => id,
        Err(_) => {
            eprintln!(
                "[dual-head] Bascule ignorée : le provider '{}' est introuvable ou désactivé (is_enabled = 0).",
                wanted
            );
            return None;
        }
    };

    let _ = conn.execute(
        "INSERT INTO app_settings (key, value, is_secret, updated_at) VALUES ('default_model', ?, 0, CURRENT_TIMESTAMP) ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=CURRENT_TIMESTAMP",
        rusqlite::params![resolved_id],
    );
    let _ = conn.execute("UPDATE model_providers SET priority = 10 WHERE id != ?", rusqlite::params![resolved_id]);
    let _ = conn.execute("UPDATE model_providers SET priority = 0 WHERE id = ?", rusqlite::params![resolved_id]);
    Some(resolved_id)
}

fn preview_proc_slot() -> &'static std::sync::Mutex<Option<(u16, std::process::Child)>> {
    static PREVIEW_PROC: std::sync::OnceLock<std::sync::Mutex<Option<(u16, std::process::Child)>>> =
        std::sync::OnceLock::new();
    PREVIEW_PROC.get_or_init(|| std::sync::Mutex::new(None))
}

fn is_newer_semver(latest: &str, current: &str) -> bool {
    let parse = |s: &str| -> (u64, u64, u64) {
        let clean = s.trim().trim_start_matches('v').split('-').next().unwrap_or("");
        let mut parts = clean.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
        (
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
        )
    };
    parse(latest) > parse(current)
}

#[cfg(test)]
mod update_tests {
    use super::is_newer_semver;

    #[test]
    fn is_newer_semver_compares_versions() {
        assert!(is_newer_semver("0.2.0", "0.1.0"));
        assert!(is_newer_semver("v1.0.1", "1.0.0"));
        assert!(!is_newer_semver("0.1.0", "0.1.0"));
        assert!(!is_newer_semver("0.1.0", "0.2.0"));
    }
}
