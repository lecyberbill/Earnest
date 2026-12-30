pub mod assets;

use std::sync::{mpsc, Arc};
use std::thread;
use std::io::Cursor;
use std::path::Path;
use std::fs;
use tiny_http::{Server, Response, Header, Method};
use serde_json::Value;

use assets::Asset;
use crate::db::connection::{get_connection, init_db, get_data_dir};
use crate::db::memories::MemoryService;
use crate::llm::router::LLMRouter;
use crate::engine::react::ReActEngine;
use crate::tools::get_primitive_tools_schemas;

pub fn start_http_server(host: &str, port: u16) {
    let addr = format!("{}:{}", host, port);
    let server = Arc::new(Server::http(&addr).expect("Impossible de lier le serveur HTTP"));
    println!("🦀 Earnest Cockpit Natif Rust actif sur http://{}", addr);

    // Initialisation schéma SQLite
    init_db(None).ok();

    // Démon planificateur périodique UTC (scheduled_tasks + workflows WFL scellés)
    crate::scheduler::start_background_scheduler();

    // Pool de threads pour requêtes concurrentes non-bloquantes
    for _ in 0..4 {
        let server = server.clone();
        thread::spawn(move || {
            for req in server.incoming_requests() {
                handle_request(req);
            }
        });
    }

    // Boucle d'attente principale
    loop {
        thread::park();
    }
}

pub(crate) fn discover_wf_workspace() -> std::path::PathBuf {
    let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    for anc in cwd.ancestors().take(6) {
        if anc.join(".wf").join("wf.db").exists() {
            return anc.to_path_buf();
        }
    }
    cwd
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
                // Décodage minimal %xx
                let decoded_val = percent_decode(v);
                map.insert(k.to_string(), decoded_val);
            }
        }
    }
    (path, map)
}

fn percent_decode(s: &str) -> String {
    let mut bytes = Vec::new();
    let mut chars = s.bytes();
    while let Some(b) = chars.next() {
        if b == b'%' {
            let h1 = chars.next().unwrap_or(b'0');
            let h2 = chars.next().unwrap_or(b'0');
            if let Ok(byte) = u8::from_str_radix(&format!("{}{}", h1 as char, h2 as char), 16) {
                bytes.push(byte);
            }
        } else if b == b'+' {
            bytes.push(b' ');
        } else {
            bytes.push(b);
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Nom du binaire `earnest-deliveries` (`.exe` sous Windows).
pub fn deliveries_binary_name() -> &'static str {
    if cfg!(windows) { "earnest-deliveries.exe" } else { "earnest-deliveries" }
}

/// Résout `earnest-deliveries` : d'abord à côté de l'exe courant, sinon via `PATH`
/// (représenté ici par le nom nu, laissé à la recherche du système).
pub fn resolve_deliveries_binary() -> std::path::PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join(deliveries_binary_name());
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    std::path::PathBuf::from(deliveries_binary_name())
}

/// Valide et retourne le JSON brut de `earnest-deliveries audit --format json`.
pub fn parse_audit_json(stdout: &[u8]) -> Result<Value, String> {
    let text = std::str::from_utf8(stdout).map_err(|e| format!("sortie non UTF-8 : {e}"))?;
    serde_json::from_str(text.trim())
        .map_err(|e| format!("JSON d'audit invalide : {e}"))
}

/// Exécute `earnest-deliveries audit --format json` et retourne son JSON parsé.
pub fn run_deliveries_audit() -> Result<Value, (u16, String)> {
    let bin = resolve_deliveries_binary();
    let output = crate::hidden_command(&bin)
        .args(["audit", "--format", "json"])
        .output()
        .map_err(|e| (502u16, format!("earnest-deliveries introuvable ({}): {e}", bin.display())))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err((502, format!("earnest-deliveries audit a échoué ({}): {}", output.status, stderr.trim())));
    }
    parse_audit_json(&output.stdout).map_err(|e| (502, e))
}

fn handle_request(mut req: tiny_http::Request) {
    let raw_url = req.url().to_string();
    let (path, query) = parse_query(&raw_url);

    let json_header = Header::from_bytes(&b"Content-Type"[..], &b"application/json; charset=utf-8"[..]).unwrap();
    let cors_header = Header::from_bytes(&b"Access-Control-Allow-Origin"[..], &b"*"[..]).unwrap();

    let method = req.method().clone();

    if method == Method::Options {
        let allow_methods = Header::from_bytes(&b"Access-Control-Allow-Methods"[..], &b"GET, POST, OPTIONS, DELETE"[..]).unwrap();
        let allow_headers = Header::from_bytes(&b"Access-Control-Allow-Headers"[..], &b"Content-Type, Authorization"[..]).unwrap();
        let resp = Response::from_string("")
            .with_status_code(204)
            .with_header(cors_header)
            .with_header(allow_methods)
            .with_header(allow_headers);
        req.respond(resp).ok();
        return;
    }

    // ==========================================
    // 1. ENDPOINTS GET
    // ==========================================
    if method == Method::Get {
        if path == "/api/settings" {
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

        if path == "/api/model_providers" {
            let conn = get_connection(None).unwrap();
            let mut list = Vec::new();
            if let Ok(mut stmt) = conn.prepare("SELECT id, name, provider_type, base_url, model, (api_key IS NOT NULL AND api_key != '') as has_key, is_enabled, priority, updated_at, COALESCE(role, 'worker') FROM model_providers ORDER BY priority ASC, created_at ASC") {
                if let Ok(rows) = stmt.query_map([], |row| {
                    Ok(serde_json::json!({
                        "id": row.get::<_, String>(0)?,
                        "name": row.get::<_, String>(1)?,
                        "provider_type": row.get::<_, String>(2)?,
                        "base_url": row.get::<_, String>(3)?,
                        "model": row.get::<_, String>(4)?,
                        "has_key": row.get::<_, i32>(5)? == 1,
                        "is_enabled": row.get::<_, i32>(6)? == 1,
                        "priority": row.get::<_, i32>(7)?,
                        "updated_at": row.get::<_, Option<String>>(8)?.unwrap_or_default(),
                        "role": row.get::<_, Option<String>>(9)?.unwrap_or_else(|| "worker".to_string())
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

        if path == "/api/models/effort" {
            let routing = query.get("routing").map(|s| s.as_str()).unwrap_or("auto");
            let conn = get_connection(None).unwrap();
            let mut providers: Vec<(String, String, String)> = Vec::new(); // (provider_type, base_url, model)
            if let Ok(mut stmt) = conn.prepare("SELECT provider_type, base_url, model FROM model_providers WHERE is_enabled = 1 ORDER BY priority ASC, created_at ASC") {
                if let Ok(rows) = stmt.query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                }) {
                    for r in rows.flatten() {
                        providers.push(r);
                    }
                }
            }

            let chosen = match routing {
                "ollama_forced" => providers.iter().find(|(pt, _, _)| pt.eq_ignore_ascii_case("ollama")),
                "lmstudio" => providers.iter().find(|(pt, _, _)| pt.eq_ignore_ascii_case("lmstudio")),
                "cloud" | "multiagent" => providers.iter().find(|(pt, _, _)| {
                    !pt.eq_ignore_ascii_case("ollama") && !pt.eq_ignore_ascii_case("lmstudio")
                }),
                _ => providers.iter().find(|(pt, _, _)| pt.eq_ignore_ascii_case("ollama")).or(providers.first()),
            }.or_else(|| providers.first());

            let payload = if let Some((pt, base_url, model)) = chosen {
                if pt.eq_ignore_ascii_case("ollama") {
                    let (vals, default_eff) = crate::llm::client::inspect_ollama_think_caps(base_url, model);
                    let mut levels = vec!["off".to_string()];
                    if vals.is_empty() {
                        levels.push("on".to_string());
                    } else {
                        for v in vals {
                            if v != "off" && !levels.contains(&v) {
                                levels.push(v);
                            }
                        }
                    }
                    serde_json::json!({
                        "model": model,
                        "provider_type": pt,
                        "levels": levels,
                        "default": default_eff.unwrap_or_else(|| "off".to_string())
                    })
                } else if base_url.to_lowercase().contains("deepseek") || model.to_lowercase().contains("deepseek") {
                    serde_json::json!({
                        "model": model,
                        "provider_type": pt,
                        "levels": ["off", "high"],
                        "default": "off"
                    })
                } else {
                    serde_json::json!({
                        "model": model,
                        "provider_type": pt,
                        "levels": ["off", "low", "medium", "high"],
                        "default": "off"
                    })
                }
            } else {
                serde_json::json!({
                    "model": "",
                    "provider_type": "",
                    "levels": ["off", "low", "medium", "high"],
                    "default": "off"
                })
            };

            let resp = Response::from_string(payload.to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/vault/secrets" {
            let tenant = query.get("tenant").map(|s| s.as_str()).unwrap_or("default");
            let vaults_dir = chromatix_vault::resolve_vaults_dir();
            let resp = match chromatix_vault::TenantVault::from_env(&vaults_dir) {
                Ok(vault) => {
                    let keys = vault.list_keys(tenant).unwrap_or_default();
                    Response::from_string(serde_json::json!({
                        "status": "ok",
                        "host_key_configured": true,
                        "vaults_dir": vaults_dir.to_string_lossy(),
                        "tenant": tenant,
                        "keys": keys
                    }).to_string())
                }
                Err(err) => Response::from_string(serde_json::json!({
                    "status": "ok",
                    "host_key_configured": false,
                    "vaults_dir": vaults_dir.to_string_lossy(),
                    "tenant": tenant,
                    "keys": [],
                    "warning": err
                }).to_string()),
            };
            req.respond(resp.with_header(json_header).with_header(cors_header)).ok();
            return;
        }

        if path == "/api/workflows" {
            let ws = discover_wf_workspace();
            let resp = match wf_core::WfStore::open(&ws.join(".wf").join("wf.db")) {
                Ok(store) => {
                    let _ = store.scan_workflows_dir(&ws.join("workflows"));
                    let workflows = store.list_workflows().unwrap_or_default();
                    let runs = store.list_runs(None, 20).unwrap_or_default();
                    Response::from_string(serde_json::json!({
                        "workspace": ws.to_string_lossy(),
                        "workflows": workflows,
                        "runs": runs
                    }).to_string())
                }
                Err(e) => Response::from_string(serde_json::json!({"error": e}).to_string()).with_status_code(500),
            };
            req.respond(resp.with_header(json_header).with_header(cors_header)).ok();
            return;
        }

        if path == "/api/workflows/detail" {
            let ws = discover_wf_workspace();
            let name = query.get("name").map(|s| s.as_str()).unwrap_or("");
            let resp = match wf_core::WfStore::open(&ws.join(".wf").join("wf.db")) {
                Ok(store) => match store.get_workflow(name) {
                    Ok(Some(rec)) => {
                        let yaml_src = std::fs::read_to_string(&rec.file_path).unwrap_or_default();
                        let spec = wf_core::parse_workflow_yaml(&yaml_src).ok();
                        let runs = store.list_runs(Some(name), 15).unwrap_or_default();
                        Response::from_string(serde_json::json!({
                            "status": "ok",
                            "workflow": rec,
                            "spec": spec,
                            "yaml": yaml_src,
                            "runs": runs
                        }).to_string())
                    }
                    Ok(None) => Response::from_string(serde_json::json!({"status": "error", "error": format!("Workflow '{}' introuvable", name)}).to_string()).with_status_code(404),
                    Err(e) => Response::from_string(serde_json::json!({"status": "error", "error": e}).to_string()).with_status_code(500),
                },
                Err(e) => Response::from_string(serde_json::json!({"status": "error", "error": e}).to_string()).with_status_code(500),
            };
            req.respond(resp.with_header(json_header).with_header(cors_header)).ok();
            return;
        }

        if path == "/api/tools" {
            let mut tools = Vec::new();
            // Primitives système
            let primitives = get_primitive_tools_schemas();
            for p in primitives {
                let func = &p["function"];
                let name = func["name"].as_str().unwrap_or("");
                let desc = func["description"].as_str().unwrap_or("");
                let params = &func["parameters"];
                tools.push(serde_json::json!({
                    "id": format!("primitive_{}", name),
                    "name": name,
                    "description": desc,
                    "execution_type": "builtin",
                    "schema_json": params.to_string(),
                    "entrypoint": "earnest-core",
                    "is_enabled": 1,
                    "is_auto_generated": 0
                }));
            }
            // Outils personnalisés & serveurs MCP depuis DB
            if let Ok(conn) = get_connection(None) {
                if let Ok(mut stmt) = conn.prepare("SELECT id, name, description, schema_json, execution_type, entrypoint, is_enabled, is_auto_generated FROM tools WHERE is_enabled = 1") {
                    if let Ok(rows) = stmt.query_map([], |row| {
                        Ok(serde_json::json!({
                            "id": row.get::<_, String>(0)?,
                            "name": row.get::<_, String>(1)?,
                            "description": row.get::<_, String>(2)?,
                            "schema_json": row.get::<_, String>(3)?,
                            "execution_type": row.get::<_, String>(4)?,
                            "entrypoint": row.get::<_, String>(5)?,
                            "is_enabled": row.get::<_, i32>(6)?,
                            "is_auto_generated": row.get::<_, i32>(7)?
                        }))
                    }) {
                        for r in rows.flatten() {
                            tools.push(r);
                        }
                    }
                }
                for mcp_tool in crate::mcp::client::discover_all_mcp_tools(&conn) {
                    tools.push(serde_json::json!({
                        "id": mcp_tool.full_name,
                        "name": mcp_tool.full_name,
                        "description": mcp_tool.description,
                        "execution_type": "mcp",
                        "schema_json": mcp_tool.input_schema.to_string(),
                        "entrypoint": format!("mcp:{}", mcp_tool.server_name),
                        "is_enabled": 1,
                        "is_auto_generated": 0
                    }));
                }
            }
            let resp = Response::from_string(serde_json::json!(tools).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/mcp/servers" {
            let conn = get_connection(None).unwrap();
            let mut servers: Value = serde_json::json!([]);
            if let Ok(mut stmt) = conn.prepare("SELECT value FROM app_settings WHERE key = 'mcp_servers_config'") {
                if let Ok(val) = stmt.query_row([], |r| r.get::<_, String>(0)) {
                    servers = serde_json::from_str(&val).unwrap_or(serde_json::json!([]));
                }
            }
            let resp = Response::from_string(servers.to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/memories" {
            let conn = get_connection(None).unwrap();
            let proj_id = query.get("project_id").map(|s| s.as_str()).unwrap_or("default_workspace");
            let svc = MemoryService::new(&conn);
            let list = svc.list_memories(proj_id).unwrap_or_default();
            let resp = Response::from_string(serde_json::json!(list).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/chat/sessions" {
            let conn = get_connection(None).unwrap();
            let proj_id = query.get("project_id").map(|s| s.as_str()).unwrap_or("default_workspace");
            let mut list = Vec::new();
            if let Ok(mut stmt) = conn.prepare("SELECT id, title, project_id, created_at, updated_at FROM chat_sessions WHERE project_id = ? ORDER BY updated_at DESC") {
                if let Ok(rows) = stmt.query_map([proj_id], |row| {
                    Ok(serde_json::json!({
                        "id": row.get::<_, String>(0)?,
                        "title": row.get::<_, String>(1)?,
                        "project_id": row.get::<_, String>(2)?,
                        "created_at": row.get::<_, String>(3)?,
                        "updated_at": row.get::<_, String>(4)?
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

        if path == "/api/chat/messages" {
            let conn = get_connection(None).unwrap();
            let session_id = query.get("session_id").map(|s| s.as_str()).unwrap_or("");
            let mut list = Vec::new();
            if let Ok(mut stmt) = conn.prepare("SELECT id, session_id, role, content, created_at FROM chat_messages WHERE session_id = ? ORDER BY id ASC") {
                if let Ok(rows) = stmt.query_map([session_id], |row| {
                    Ok(serde_json::json!({
                        "id": row.get::<_, i64>(0)?,
                        "session_id": row.get::<_, String>(1)?,
                        "role": row.get::<_, String>(2)?,
                        "content": row.get::<_, String>(3)?,
                        "created_at": row.get::<_, String>(4)?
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

        if path == "/api/artifacts" {
            let proj_id = query.get("project_id").map(|s| s.as_str()).unwrap_or("default_workspace");
            let art_dir = get_data_dir().join("artifacts").join(proj_id);
            let mut list = Vec::new();
            if art_dir.exists() {
                if let Ok(entries) = fs::read_dir(art_dir) {
                    for entry in entries.flatten() {
                        if let Ok(meta) = entry.metadata() {
                            if meta.is_file() {
                                let name = entry.file_name().to_string_lossy().to_string();
                                let path_str = entry.path().to_string_lossy().to_string();
                                let size_kb = (meta.len() as f64 / 1024.0 * 10.0).round() / 10.0;
                                let mtime = meta.modified()
                                    .ok()
                                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                                    .map(|d| d.as_secs_f64())
                                    .unwrap_or(0.0);
                                list.push(serde_json::json!({
                                    "name": name,
                                    "path": path_str,
                                    "size_kb": size_kb,
                                    "modified_at": mtime
                                }));
                            }
                        }
                    }
                }
            }
            let resp = Response::from_string(serde_json::json!(list).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/artifacts/raw" {
            let file_path = query.get("path").map(|s| s.as_str()).unwrap_or("");
            let p = Path::new(file_path);
            if !p.is_file() {
                let resp = Response::from_string(serde_json::json!({"error": "Fichier introuvable"}).to_string())
                    .with_status_code(404)
                    .with_header(json_header)
                    .with_header(cors_header);
                req.respond(resp).ok();
                return;
            }
            match fs::read(p) {
                Ok(bytes) => {
                    let lower = file_path.to_ascii_lowercase();
                    let mime = if lower.ends_with(".pdf") {
                        "application/pdf"
                    } else if lower.ends_with(".svg") {
                        "image/svg+xml"
                    } else if lower.ends_with(".png") {
                        "image/png"
                    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
                        "image/jpeg"
                    } else {
                        "application/octet-stream"
                    };
                    let ct_header = Header::from_bytes(&b"Content-Type"[..], mime.as_bytes()).unwrap();
                    let len = bytes.len();
                    let resp = Response::empty(200)
                        .with_data(Cursor::new(bytes), Some(len))
                        .with_header(ct_header)
                        .with_header(cors_header);
                    req.respond(resp).ok();
                }
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({"error": e.to_string()}).to_string())
                        .with_status_code(500)
                        .with_header(json_header)
                        .with_header(cors_header);
                    req.respond(resp).ok();
                }
            }
            return;
        }

        if path == "/api/artifacts/content" {
            let file_path = query.get("path").map(|s| s.as_str()).unwrap_or("");
            let p = Path::new(file_path);
            if !p.exists() {
                let resp = Response::from_string(serde_json::json!({"error": "Fichier introuvable"}).to_string())
                    .with_status_code(404)
                    .with_header(json_header)
                    .with_header(cors_header);
                req.respond(resp).ok();
                return;
            }
            match fs::read_to_string(p) {
                Ok(content) => {
                    let resp = Response::from_string(serde_json::json!({
                        "content": content,
                        "path": file_path,
                        "name": p.file_name().and_then(|n| n.to_str()).unwrap_or("")
                    }).to_string())
                        .with_header(json_header)
                        .with_header(cors_header);
                    req.respond(resp).ok();
                }
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({"error": e.to_string()}).to_string())
                        .with_status_code(500)
                        .with_header(json_header)
                        .with_header(cors_header);
                    req.respond(resp).ok();
                }
            }
            return;
        }

        if path == "/api/tasks" {
            let conn = get_connection(None).unwrap();
            let proj_id = query.get("project_id").map(|s| s.as_str()).unwrap_or("default_workspace");
            let now_secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let mut list = Vec::new();
            if let Ok(mut stmt) = conn.prepare("SELECT id, name, prompt, cron_expr, project_id, is_active, last_run_at, created_at FROM scheduled_tasks WHERE project_id = ? ORDER BY created_at DESC") {
                if let Ok(rows) = stmt.query_map([proj_id], |row| {
                    let cron_expr: String = row.get(3)?;
                    let is_active = row.get::<_, i32>(5)? == 1;
                    let (cron_desc, next_run_utc) = match cron_pulse::CronSchedule::parse(&cron_expr) {
                        Ok(sched) => {
                            let next_str = if is_active && now_secs > 0 {
                                sched.next_after(now_secs).map(crate::scheduler::format_utc_minute)
                            } else {
                                None
                            };
                            (Some(sched.describe_fr()), next_str)
                        }
                        Err(e) => (Some(format!("Invalide : {}", e)), None),
                    };
                    Ok(serde_json::json!({
                        "id": row.get::<_, String>(0)?,
                        "name": row.get::<_, String>(1)?,
                        "prompt": row.get::<_, String>(2)?,
                        "cron_expr": cron_expr,
                        "cron_desc": cron_desc,
                        "next_run_utc": next_run_utc,
                        "project_id": row.get::<_, String>(4)?,
                        "is_active": is_active,
                        "last_run_at": row.get::<_, Option<String>>(6)?,
                        "created_at": row.get::<_, String>(7)?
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

        if path == "/api/runs" {
            let conn = get_connection(None).unwrap();
            let proj_id = query.get("project_id").map(|s| s.as_str()).unwrap_or("default_workspace");
            let mut runs = Vec::new();
            if let Ok(mut stmt) = conn.prepare("SELECT id, project_id, prompt, status, model, total_tokens, duration_ms, created_at FROM runs WHERE project_id = ? ORDER BY ROWID DESC LIMIT 50") {
                if let Ok(rows) = stmt.query_map([proj_id], |row| {
                    Ok(serde_json::json!({
                        "id": row.get::<_, String>(0)?,
                        "project_id": row.get::<_, String>(1)?,
                        "prompt": row.get::<_, String>(2)?,
                        "status": row.get::<_, String>(3)?,
                        "model": row.get::<_, String>(4)?,
                        "total_tokens": row.get::<_, Option<i64>>(5)?.unwrap_or(0),
                        "duration_ms": row.get::<_, Option<i64>>(6)?.unwrap_or(0),
                        "created_at": row.get::<_, Option<String>>(7)?.unwrap_or_default(),
                    }))
                }) {
                    for r in rows.flatten() {
                        runs.push(r);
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
            let conn = get_connection(None).unwrap();
            let run_id = query.get("run_id").map(|s| s.as_str()).unwrap_or("");
            let mut run_val: Option<Value> = None;
            if let Ok(mut stmt) = conn.prepare("SELECT id, project_id, prompt, status, model, total_tokens, duration_ms, created_at FROM runs WHERE id = ?") {
                if let Ok(mut rows) = stmt.query([run_id]) {
                    if let Ok(Some(row)) = rows.next() {
                        run_val = Some(serde_json::json!({
                            "id": row.get::<_, String>(0).unwrap_or_default(),
                            "project_id": row.get::<_, String>(1).unwrap_or_default(),
                            "prompt": row.get::<_, String>(2).unwrap_or_default(),
                            "status": row.get::<_, String>(3).unwrap_or_default(),
                            "model": row.get::<_, String>(4).unwrap_or_default(),
                            "total_tokens": row.get::<_, Option<i64>>(5).unwrap_or_default().unwrap_or(0),
                            "duration_ms": row.get::<_, Option<i64>>(6).unwrap_or_default().unwrap_or(0),
                            "created_at": row.get::<_, Option<String>>(7).unwrap_or_default().unwrap_or_default(),
                        }));
                    }
                }
            }
            let mut traces = Vec::new();
            if let Ok(mut stmt) = conn.prepare("SELECT step_order, step_type, tool_name, payload, created_at FROM run_traces WHERE run_id = ? ORDER BY step_order ASC") {
                if let Ok(rows) = stmt.query_map([run_id], |row| {
                    Ok(serde_json::json!({
                        "step_order": row.get::<_, i64>(0)?,
                        "step_type": row.get::<_, String>(1)?,
                        "tool_name": row.get::<_, Option<String>>(2)?,
                        "payload": row.get::<_, Option<String>>(3)?,
                        "created_at": row.get::<_, String>(4)?
                    }))
                }) {
                    for t in rows.flatten() {
                        traces.push(t);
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

        if path == "/api/backups" {
            let backup_dir = get_data_dir().join("backups");
            let mut list = Vec::new();
            if backup_dir.exists() {
                if let Ok(entries) = fs::read_dir(backup_dir) {
                    for e in entries.flatten() {
                        if let Ok(meta) = e.metadata() {
                            let fname = e.file_name().to_string_lossy().to_string();
                            let fpath = e.path().to_string_lossy().to_string();
                            let size_kb = (meta.len() as f64 / 1024.0 * 10.0).round() / 10.0;
                            let created_at = meta.modified()
                                .ok()
                                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                                .map(|d| d.as_secs_f64())
                                .unwrap_or(0.0);
                            list.push(serde_json::json!({
                                "filename": fname,
                                "path": fpath,
                                "size_kb": size_kb,
                                "created_at": created_at
                            }));
                        }
                    }
                }
            }
            let resp = Response::from_string(serde_json::json!(list).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/evals/history" {
            let conn = get_connection(None).unwrap();
            let mut list = Vec::new();
            if let Ok(mut stmt) = conn.prepare("SELECT id, scenario_id, category, backend, model, status, score, duration_ms, steps_count, total_tokens, tools_used, details, created_at FROM benchmark_eval_runs ORDER BY id DESC LIMIT 50") {
                if let Ok(rows) = stmt.query_map([], |row| {
                    let raw_tools: Option<String> = row.get(10)?;
                    let tools_val: Value = raw_tools.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(serde_json::json!([]));
                    let raw_det: Option<String> = row.get(11)?;
                    let det_val: Value = raw_det.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(serde_json::json!({}));
                    Ok(serde_json::json!({
                        "id": row.get::<_, i64>(0)?,
                        "scenario_id": row.get::<_, String>(1)?,
                        "category": row.get::<_, String>(2)?,
                        "backend": row.get::<_, String>(3)?,
                        "model": row.get::<_, String>(4)?,
                        "status": row.get::<_, String>(5)?,
                        "score": row.get::<_, f64>(6)?,
                        "duration_ms": row.get::<_, i64>(7)?,
                        "steps_count": row.get::<_, i64>(8)?,
                        "total_tokens": row.get::<_, i64>(9)?,
                        "tools_used": tools_val,
                        "details": det_val,
                        "created_at": row.get::<_, String>(12)?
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

        if path == "/api/telemetry" {
            let conn = get_connection(None).unwrap();
            let total_runs: i64 = conn.query_row("SELECT COUNT(*) FROM runs", [], |r| r.get(0)).unwrap_or(0);
            let success_runs: i64 = conn.query_row("SELECT COUNT(*) FROM runs WHERE status = 'success'", [], |r| r.get(0)).unwrap_or(0);
            let total_mem: i64 = conn.query_row("SELECT COUNT(*) FROM memories", [], |r| r.get(0)).unwrap_or(0);
            let total_tools: i64 = conn.query_row("SELECT COUNT(*) FROM tools WHERE is_enabled = 1", [], |r| r.get(0)).unwrap_or(0);

            let router = LLMRouter::from_db(&conn);
            let probes = router.probe_all();
            let current_model = probes
                .iter()
                .find(|p| p.is_online)
                .map(|p| p.model.clone())
                .unwrap_or_else(|| "aucun".to_string());

            let json = serde_json::json!({
                "total_runs": total_runs,
                "success_runs": success_runs,
                "total_memories": total_mem,
                "active_tools": total_tools + 6,
                "backends": probes,
                "gpu_target": "Moteur Rust Natif Déployé",
                "current_model": current_model
            });

            let resp = Response::from_string(json.to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/audit" {
            let (status, body) = match run_deliveries_audit() {
                Ok(value) => (200u16, value.to_string()),
                Err((status, msg)) => (status, serde_json::json!({ "error": msg }).to_string()),
            };
            let resp = Response::from_string(body)
                .with_status_code(status)
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/logs" {
            let since: u64 = query.get("since").and_then(|s| s.parse().ok()).unwrap_or(0);
            let logs = crate::engine::react::get_live_logs(since);
            let resp = Response::from_string(serde_json::json!({ "logs": logs }).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }
    }

    // ==========================================
    // 2. ENDPOINTS POST
    // ==========================================
    if path == "/api/transcribe/status" {
        let wdir = get_data_dir().join("whisper");
        let bin_name = if cfg!(windows) { "whisper-server.exe" } else { "whisper-server" };
        let has_bin = wdir.join(bin_name).exists() && (!cfg!(windows) || (wdir.join("ggml.dll").exists() && wdir.join("ggml-cuda.dll").exists()));
        let has_model = wdir.join("ggml-large-v3-turbo-q5_0.bin").exists();
        let installed = has_bin && has_model;
        let err_msg = fs::read_to_string(wdir.join("install_error.txt")).ok().filter(|s| !s.trim().is_empty());
        let mut total_bytes: u64 = 0;
        for f in ["whisper-bin-x64.zip", bin_name, "ggml-large-v3-turbo-q5_0.bin"] {
            if let Ok(m) = fs::metadata(wdir.join(f)) {
                total_bytes += m.len();
            }
        }
        let downloaded_mb = total_bytes / (1024 * 1024);
        let stage = if !has_bin { "bin" } else if !has_model { "model" } else { "done" };
        let _ = req.respond(
            Response::from_string(serde_json::json!({
                "installed": installed,
                "error": err_msg,
                "downloaded_mb": downloaded_mb,
                "stage": stage,
                "dir": wdir.display().to_string()
            }).to_string())
            .with_status_code(200)
            .with_header(Header::from_bytes("Content-Type", "application/json").unwrap())
            .with_header(Header::from_bytes("Access-Control-Allow-Origin", "*").unwrap()),
        );
        return;
    }

    if path == "/api/transcribe/install" {
        let wdir = get_data_dir().join("whisper");
        if let Err(e) = fs::create_dir_all(&wdir) {
            let _ = req.respond(Response::from_string(serde_json::json!({"status": "error", "error": e.to_string()}).to_string()).with_status_code(500));
            return;
        }
        let _ = fs::remove_file(wdir.join("install_error.txt"));
        thread::spawn(move || {
            let bin_name = if cfg!(windows) { "whisper-server.exe" } else { "whisper-server" };
            if !wdir.join(bin_name).exists() || (cfg!(windows) && (!wdir.join("ggml.dll").exists() || !wdir.join("ggml-cuda.dll").exists())) {
                let zip_path = wdir.join("whisper-bin-x64.zip");
                let ps_cmd = format!(
                    "$ErrorActionPreference='Stop'; [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; try {{ Invoke-WebRequest -Uri 'https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-win-cuda-12.4.0-x64.zip' -OutFile '{}' -UseBasicParsing; Expand-Archive -Path '{}' -DestinationPath '{}' -Force; Remove-Item '{}' -Force; Get-ChildItem -Path '{}' -Recurse -Include 'whisper-server.exe','whisper-cli.exe','*.dll' | ForEach-Object {{ Move-Item $_.FullName -Destination '{}' -Force -ErrorAction SilentlyContinue }} }} catch {{ $_.Exception.Message | Out-File -FilePath '{}' -Encoding utf8 }}",
                    zip_path.display(), zip_path.display(), wdir.display(), zip_path.display(), wdir.display(), wdir.display(), wdir.join("install_error.txt").display()
                );
                let mut cmd = std::process::Command::new("powershell");
                cmd.args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps_cmd]);
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    cmd.creation_flags(0x08000000);
                }
                let _ = cmd.output();
            }
            if !wdir.join("ggml-large-v3-turbo-q5_0.bin").exists() {
                let model_path = wdir.join("ggml-large-v3-turbo-q5_0.bin");
                let ps_cmd = format!(
                    "$ErrorActionPreference='Stop'; [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; try {{ Invoke-WebRequest -Uri 'https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin' -OutFile '{}' -UseBasicParsing }} catch {{ $_.Exception.Message | Out-File -FilePath '{}' -Encoding utf8 }}",
                    model_path.display(), wdir.join("install_error.txt").display()
                );
                let mut cmd = std::process::Command::new("powershell");
                cmd.args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps_cmd]);
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    cmd.creation_flags(0x08000000);
                }
                let _ = cmd.output();
            }
        });
        let _ = req.respond(
            Response::from_string(serde_json::json!({"status": "installing"}).to_string())
                .with_status_code(200)
                .with_header(Header::from_bytes("Content-Type", "application/json").unwrap())
                .with_header(Header::from_bytes("Access-Control-Allow-Origin", "*").unwrap()),
        );
        return;
    }

    if method == Method::Post {
        let mut body_str = String::new();
        req.as_reader().read_to_string(&mut body_str).ok();
        let body: Value = serde_json::from_str(&body_str).unwrap_or(serde_json::json!({}));

        if path == "/api/logs/clear" {
            crate::engine::react::clear_live_logs();
            let resp = Response::from_string(serde_json::json!({"status": "ok"}).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/settings/test_email" {
            let conn = get_connection(None).unwrap();
            let to = body["to"].as_str();
            let res = crate::tools::email::send_smtp_email(
                &conn,
                to,
                "Earnest — Test SMTP",
                "Ceci est un message de test envoyé depuis les Settings d'Earnest.",
                &[],
            );
            let resp = match res {
                Ok(msg) => Response::from_string(serde_json::json!({"status": "ok", "message": msg}).to_string()),
                Err(e) => Response::from_string(serde_json::json!({"status": "error", "error": e}).to_string()).with_status_code(400),
            };
            req.respond(resp.with_header(json_header).with_header(cors_header)).ok();
            return;
        }

        if path == "/api/settings" {
            let conn = get_connection(None).unwrap();
            if let Some(obj) = body.as_object() {
                for (k, v) in obj {
                    let str_val = v.as_str().map(|s| s.to_string()).unwrap_or_else(|| v.to_string());
                    let is_sec = if k.to_lowercase().contains("key") || k.to_lowercase().contains("secret") || k.to_lowercase().contains("token") || k.to_lowercase().contains("password") { 1 } else { 0 };
                    if is_sec == 1 && str_val == "***" {
                        continue;
                    }
                    let db_val = if is_sec == 1 && !str_val.is_empty() {
                        let vaults_dir = chromatix_vault::resolve_vaults_dir();
                        if let Ok(vault) = chromatix_vault::TenantVault::from_env(&vaults_dir) {
                            if vault.set("default", k, &str_val).is_ok() {
                                "__vault__".to_string()
                            } else {
                                str_val
                            }
                        } else {
                            str_val
                        }
                    } else {
                        str_val
                    };
                    conn.execute(
                        "INSERT INTO app_settings (key, value, is_secret, updated_at) VALUES (?, ?, ?, CURRENT_TIMESTAMP) ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=CURRENT_TIMESTAMP",
                        rusqlite::params![k, db_val, is_sec],
                    ).ok();
                }
            }
            let resp = Response::from_string(serde_json::json!({"status": "ok"}).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/settings/test_email" {
            let conn = get_connection(None).unwrap();
            let to = body["to"].as_str();
            let res = crate::tools::email::send_smtp_email(
                &conn,
                to,
                "Earnest — Test SMTP",
                "Ceci est un message de test envoyé depuis les Settings d'Earnest.",
                &[],
            );
            let resp = match res {
                Ok(msg) => Response::from_string(serde_json::json!({"status": "ok", "message": msg}).to_string()),
                Err(e) => Response::from_string(serde_json::json!({"status": "error", "error": e}).to_string()).with_status_code(400),
            };
            req.respond(resp.with_header(json_header).with_header(cors_header)).ok();
            return;
        }

        if path == "/api/model_providers" {
            let conn = get_connection(None).unwrap();
            let p_id = body["id"].as_str().map(|s| s.to_string()).unwrap_or_else(|| format!("provider_{}", &uuid::Uuid::new_v4().to_string().replace('-', "")[..8]));
            let name = body["name"].as_str().unwrap_or("Nouveau Modèle");
            let provider_type = body["provider_type"].as_str().unwrap_or("openai");
            let base_url = crate::llm::client::normalize_base_url(
                body["base_url"].as_str().unwrap_or("http://127.0.0.1:1234"),
            );
            let model = body["model"].as_str().unwrap_or("default");
            let raw_key = body["api_key"].as_str();
            let is_enabled = if body["is_enabled"].as_bool().unwrap_or(true) { 1 } else { 0 };
            let role = match body["role"].as_str().unwrap_or("worker").trim().to_lowercase().as_str() {
                "architect" => "architect",
                "critic" => "critic",
                _ => "worker",
            };

            conn.execute(
                "INSERT INTO model_providers (id, name, provider_type, base_url, model, api_key, is_enabled, role, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, CURRENT_TIMESTAMP) ON CONFLICT(id) DO UPDATE SET name=excluded.name, provider_type=excluded.provider_type, base_url=excluded.base_url, model=excluded.model, api_key=COALESCE(excluded.api_key, model_providers.api_key), is_enabled=excluded.is_enabled, role=excluded.role, updated_at=CURRENT_TIMESTAMP",
                rusqlite::params![p_id, name, provider_type, base_url, model, raw_key, is_enabled, role],
            ).ok();

            let resp = Response::from_string(serde_json::json!({"status": "saved", "id": p_id}).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/model_providers/role" {
            let conn = get_connection(None).unwrap();
            let p_id = body["id"].as_str().unwrap_or("");
            let role = match body["role"].as_str().unwrap_or("worker").trim().to_lowercase().as_str() {
                "architect" => "architect",
                "critic" => "critic",
                _ => "worker",
            };
            conn.execute(
                "UPDATE model_providers SET role = ?, updated_at = CURRENT_TIMESTAMP WHERE id = ?",
                rusqlite::params![role, p_id],
            ).ok();
            let resp = Response::from_string(serde_json::json!({"status": "updated", "id": p_id, "role": role}).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/model_providers/toggle" {
            let conn = get_connection(None).unwrap();
            let p_id = body["id"].as_str().unwrap_or("");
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

        if path == "/api/model_providers/delete" {
            let conn = get_connection(None).unwrap();
            let p_id = body["id"].as_str().unwrap_or("");
            conn.execute("DELETE FROM model_providers WHERE id = ?", [p_id]).ok();
            let resp = Response::from_string(serde_json::json!({"status": "deleted", "id": p_id}).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/model_providers/test" {
            let conn = get_connection(None).unwrap();
            let p_id = body["id"].as_str().unwrap_or("").trim();
            let (provider_type, base_url, model, api_key) = if !p_id.is_empty()
                && body["base_url"].as_str().map(|s| s.trim().is_empty()).unwrap_or(true)
            {
                conn.query_row(
                    "SELECT provider_type, base_url, model, api_key FROM model_providers WHERE id = ?",
                    [p_id],
                    |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, Option<String>>(3)?,
                        ))
                    },
                )
                .unwrap_or_else(|_| {
                    (
                        body["provider_type"].as_str().unwrap_or("openai").to_string(),
                        body["base_url"].as_str().unwrap_or("http://127.0.0.1:1234").to_string(),
                        body["model"].as_str().unwrap_or("default").to_string(),
                        body["api_key"].as_str().map(|s| s.to_string()),
                    )
                })
            } else {
                (
                    body["provider_type"].as_str().unwrap_or("openai").to_string(),
                    body["base_url"].as_str().unwrap_or("http://127.0.0.1:1234").to_string(),
                    body["model"].as_str().unwrap_or("default").to_string(),
                    body["api_key"].as_str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
                )
            };

            let client = crate::llm::client::LLMClient::new(
                &provider_type,
                &base_url,
                &model,
                api_key,
            );
            let body_json = match client.ping() {
                Ok(latency_ms) => {
                    serde_json::json!({
                        "ok": true,
                        "latency_ms": latency_ms,
                        "error": serde_json::Value::Null,
                        "models": [],
                    })
                }
                Err(err) => serde_json::json!({
                    "ok": false,
                    "latency_ms": serde_json::Value::Null,
                    "error": err,
                    "models": [],
                }),
            };
            let resp = Response::from_string(body_json.to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/artifacts/save" {
            let file_path = body["path"].as_str().unwrap_or("");
            let content = body["content"].as_str().unwrap_or("");
            let p = Path::new(file_path);
            if let Some(parent) = p.parent() {
                fs::create_dir_all(parent).ok();
            }
            match fs::write(p, content) {
                Ok(_) => {
                    let size_kb = (content.len() as f64 / 1024.0 * 10.0).round() / 10.0;
                    let resp = Response::from_string(serde_json::json!({"status": "saved", "path": file_path, "size_kb": size_kb}).to_string())
                        .with_header(json_header)
                        .with_header(cors_header);
                    req.respond(resp).ok();
                }
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({"error": e.to_string()}).to_string())
                        .with_status_code(500)
                        .with_header(json_header)
                        .with_header(cors_header);
                    req.respond(resp).ok();
                }
            }
            return;
        }

        if path == "/api/artifacts/delete" {
            let file_path = body["path"].as_str().unwrap_or("");
            let p = Path::new(file_path);
            if p.exists() {
                fs::remove_file(p).ok();
            }
            let resp = Response::from_string(serde_json::json!({"status": "deleted", "path": file_path}).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/mcp/servers" {
            let conn = get_connection(None).unwrap();
            let servers = &body["servers"];
            let json_str = servers.to_string();
            conn.execute(
                "INSERT INTO app_settings (key, value, is_secret, updated_at) VALUES ('mcp_servers_config', ?, 0, CURRENT_TIMESTAMP) ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=CURRENT_TIMESTAMP",
                [&json_str],
            ).ok();
            let resp = Response::from_string(serde_json::json!({"status": "ok"}).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/settings/test_email" {
            let conn = get_connection(None).unwrap();
            let to = body["to"].as_str();
            let res = crate::tools::email::send_smtp_email(
                &conn,
                to,
                "Earnest — Test SMTP",
                "Ceci est un message de test envoyé depuis les Settings d'Earnest.",
                &[],
            );
            let resp = match res {
                Ok(msg) => Response::from_string(serde_json::json!({"status": "ok", "message": msg}).to_string()),
                Err(e) => Response::from_string(serde_json::json!({"status": "error", "error": e}).to_string()).with_status_code(400),
            };
            req.respond(resp.with_header(json_header).with_header(cors_header)).ok();
            return;
        }

        if path == "/api/mcp/test" {
            let cfg = crate::mcp::client::McpServerConfig {
                name: body["name"].as_str().unwrap_or("test").to_string(),
                command: body["command"].as_str().unwrap_or("").to_string(),
                args: body["args"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
                    .unwrap_or_default(),
            };
            let resp = match crate::mcp::client::McpStdioClient::spawn(&cfg)
                .and_then(|mut c| c.list_tools())
            {
                Ok(tools) => {
                    let list: Vec<Value> = tools
                        .into_iter()
                        .map(|t| serde_json::json!({"name": t.raw_name, "description": t.description}))
                        .collect();
                    Response::from_string(serde_json::json!({"status": "ok", "tools": list}).to_string())
                }
                Err(e) => Response::from_string(serde_json::json!({"status": "error", "error": e}).to_string())
                    .with_status_code(500),
            };
            req.respond(resp.with_header(json_header).with_header(cors_header)).ok();
            return;
        }

        if path == "/api/workflows/action" {
            let ws = discover_wf_workspace();
            let action = body["action"].as_str().unwrap_or("");
            let name = body["name"].as_str().unwrap_or("");
            let resp = match wf_core::WfStore::open(&ws.join(".wf").join("wf.db")) {
                Ok(store) => {
                    let res: Result<Value, String> = match action {
                        "dry_run" => store.execute_and_record(name, wf_core::ExecutionOptions { dry_run: true, ..Default::default() })
                            .map(|(run_id, report)| serde_json::json!({"run_id": run_id, "report": report})),
                        "run" => store.execute_and_record(name, wf_core::ExecutionOptions { dry_run: false, ..Default::default() })
                            .map(|(run_id, report)| serde_json::json!({"run_id": run_id, "report": report})),
                        "seal" => store.seal_workflow(name).map(|r| serde_json::json!(r)),
                        "set_enabled" => {
                            let en = body["enabled"].as_bool().unwrap_or(true);
                            store.set_workflow_enabled(name, en).map(|_| serde_json::json!({"status": "ok", "enabled": en}))
                        }
                        "set_folder" => {
                            let folder = body["folder"].as_str().unwrap_or("General");
                            store.set_workflow_folder(name, folder).map(|_| serde_json::json!({"status": "ok", "folder": folder}))
                        }
                        "set_cron" => {
                            let cron = body["cron_expr"].as_str();
                            store.set_workflow_cron(name, cron).map(|_| serde_json::json!({"status": "ok", "cron_expr": cron}))
                        }
                        "inspect_run" => {
                            let rid = body["run_id"].as_str().unwrap_or("");
                            store.inspect_run(rid).map(|d| serde_json::json!({"run": d}))
                        }
                        other => Err(format!("Action workflow inconnue: '{}'", other)),
                    };
                    match res {
                        Ok(v) => Response::from_string(serde_json::json!({"status": "ok", "data": v}).to_string()),
                        Err(e) => Response::from_string(serde_json::json!({"status": "error", "error": e}).to_string()).with_status_code(400),
                    }
                }
                Err(e) => Response::from_string(serde_json::json!({"status": "error", "error": e}).to_string()).with_status_code(500),
            };
            req.respond(resp.with_header(json_header).with_header(cors_header)).ok();
            return;
        }

        if path == "/api/workflows/validate" {
            let parsed_spec: Result<wf_core::WorkflowSpec, String> = if let Some(y) = body["yaml"].as_str() {
                wf_core::parse_workflow_yaml(y)
            } else {
                serde_json::from_value::<wf_core::WorkflowSpec>(body["spec"].clone())
                    .map_err(|e| format!("Schéma WFL invalide : {}", e))
            };
            let resp = match parsed_spec {
                Ok(spec) => {
                    let report = wf_core::validate_workflow(&spec);
                    let yaml_str = wf_core::serialize_workflow_yaml(&spec).unwrap_or_default();
                    Response::from_string(serde_json::json!({
                        "status": "ok",
                        "report": report,
                        "spec": spec,
                        "yaml": yaml_str
                    }).to_string())
                }
                Err(e) => Response::from_string(serde_json::json!({
                    "status": "error",
                    "error": e
                }).to_string()).with_status_code(400),
            };
            req.respond(resp.with_header(json_header).with_header(cors_header)).ok();
            return;
        }

        if path == "/api/vault/secrets" {
            let tenant = body["tenant"].as_str().unwrap_or("default");
            let key = body["key"].as_str().unwrap_or("").trim();
            let value = body["value"].as_str().unwrap_or("");
            let vaults_dir = chromatix_vault::resolve_vaults_dir();
            let resp = if key.is_empty() {
                Response::from_string(serde_json::json!({"status": "error", "error": "Nom de clé requis"}).to_string()).with_status_code(400)
            } else {
                match chromatix_vault::TenantVault::from_env(&vaults_dir) {
                    Ok(vault) => match vault.set(tenant, key, value) {
                        Ok(()) => {
                            let keys = vault.list_keys(tenant).unwrap_or_default();
                            Response::from_string(serde_json::json!({
                                "status": "ok",
                                "tenant": tenant,
                                "key": key,
                                "keys": keys
                            }).to_string())
                        }
                        Err(e) => Response::from_string(serde_json::json!({"status": "error", "error": e}).to_string()).with_status_code(500),
                    },
                    Err(e) => Response::from_string(serde_json::json!({"status": "error", "error": e}).to_string()).with_status_code(400),
                }
            };
            req.respond(resp.with_header(json_header).with_header(cors_header)).ok();
            return;
        }

        if path == "/api/vault/import_dotenv" {
            let tenant = body["tenant"].as_str().unwrap_or("default");
            let content = body["content"].as_str().unwrap_or("");
            let vaults_dir = chromatix_vault::resolve_vaults_dir();
            let resp = match dotenv_shield::parse_dotenv(content) {
                Ok(mut entries) => {
                    dotenv_shield::resolve_entries(&mut entries);
                    let masked_template = dotenv_shield::mask_dotenv_template(content).unwrap_or_default();
                    match chromatix_vault::TenantVault::from_env(&vaults_dir) {
                        Ok(vault) => {
                            let mut imported = 0usize;
                            let mut first_err: Option<String> = None;
                            for entry in &entries {
                                match vault.set(tenant, &entry.key, &entry.value) {
                                    Ok(()) => imported += 1,
                                    Err(e) => {
                                        first_err = Some(e);
                                        break;
                                    }
                                }
                            }
                            if let Some(e) = first_err {
                                Response::from_string(serde_json::json!({"status": "error", "error": e}).to_string()).with_status_code(500)
                            } else {
                                let keys = vault.list_keys(tenant).unwrap_or_default();
                                Response::from_string(serde_json::json!({
                                    "status": "ok",
                                    "tenant": tenant,
                                    "imported_count": imported,
                                    "keys": keys,
                                    "masked_template": masked_template
                                }).to_string())
                            }
                        }
                        Err(e) => Response::from_string(serde_json::json!({"status": "error", "error": e}).to_string()).with_status_code(400),
                    }
                }
                Err(e) => Response::from_string(serde_json::json!({
                    "status": "error",
                    "error": format!("Fichier .env invalide (ligne {}) : {}", e.line(), e)
                }).to_string()).with_status_code(400),
            };
            req.respond(resp.with_header(json_header).with_header(cors_header)).ok();
            return;
        }

        if path == "/api/vault/delete" {
            let tenant = body["tenant"].as_str().unwrap_or("default");
            let key = body["key"].as_str().unwrap_or("").trim();
            let vaults_dir = chromatix_vault::resolve_vaults_dir();
            let resp = match chromatix_vault::TenantVault::from_env(&vaults_dir) {
                Ok(vault) => match vault.delete(tenant, key) {
                    Ok(deleted) => {
                        let keys = vault.list_keys(tenant).unwrap_or_default();
                        Response::from_string(serde_json::json!({
                            "status": "ok",
                            "deleted": deleted,
                            "keys": keys
                        }).to_string())
                    }
                    Err(e) => Response::from_string(serde_json::json!({"status": "error", "error": e}).to_string()).with_status_code(500),
                },
                Err(e) => Response::from_string(serde_json::json!({"status": "error", "error": e}).to_string()).with_status_code(400),
            };
            req.respond(resp.with_header(json_header).with_header(cors_header)).ok();
            return;
        }

        if path == "/api/workflows/save" {
            let ws = discover_wf_workspace();
            let parsed_spec: Result<wf_core::WorkflowSpec, String> = if let Some(y) = body["yaml"].as_str() {
                wf_core::parse_workflow_yaml(y)
            } else {
                serde_json::from_value::<wf_core::WorkflowSpec>(body["spec"].clone())
                    .map_err(|e| format!("Schéma WFL invalide : {}", e))
            };
            let resp = match parsed_spec {
                Ok(spec) => {
                    let report = wf_core::validate_workflow(&spec);
                    if !report.valid {
                        let msg = report.errors.iter().map(|e| format!("{}: {}", e.path, e.message)).collect::<Vec<_>>().join(" | ");
                        Response::from_string(serde_json::json!({
                            "status": "error",
                            "error": msg,
                            "report": report
                        }).to_string()).with_status_code(400)
                    } else {
                        let wf_dir = ws.join("workflows");
                        let _ = std::fs::create_dir_all(&wf_dir);
                        let safe_name: String = spec.name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
                        let file_path = wf_dir.join(format!("{}.wf.yaml", if safe_name.is_empty() { "workflow" } else { &safe_name }));
                        match wf_core::WfStore::open(&ws.join(".wf").join("wf.db")) {
                            Ok(store) => match store.save_draft(&spec, &file_path) {
                                Ok(rec) => {
                                    if let Some(folder) = body["folder"].as_str() {
                                        let _ = store.set_workflow_folder(&spec.name, folder);
                                    }
                                    Response::from_string(serde_json::json!({
                                        "status": "ok",
                                        "workflow": rec,
                                        "spec": spec,
                                        "report": report
                                    }).to_string())
                                }
                                Err(e) => Response::from_string(serde_json::json!({"status": "error", "error": e}).to_string()).with_status_code(400),
                            },
                            Err(e) => Response::from_string(serde_json::json!({"status": "error", "error": e}).to_string()).with_status_code(500),
                        }
                    }
                }
                Err(e) => Response::from_string(serde_json::json!({"status": "error", "error": e}).to_string()).with_status_code(400),
            };
            req.respond(resp.with_header(json_header).with_header(cors_header)).ok();
            return;
        }

        if path == "/api/tools/test" {
            let tool_name = body["name"].as_str().unwrap_or("");
            let args = &body["args"];
            let conn = get_connection(None).unwrap();
            let resp = if tool_name.starts_with("mcp__") {
                match crate::mcp::client::call_prefixed_mcp_tool(&conn, tool_name, args) {
                    Ok(res) => Response::from_string(serde_json::json!({"status": "ok", "result": res}).to_string()),
                    Err(e) => Response::from_string(serde_json::json!({"status": "error", "error": e}).to_string())
                        .with_status_code(500),
                }
            } else {
                Response::from_string(serde_json::json!({"status": "error", "error": format!("Test unitaire HTTP supporté pour les outils mcp__* (reçu '{}')", tool_name)}).to_string())
                    .with_status_code(400)
            };
            req.respond(resp.with_header(json_header).with_header(cors_header)).ok();
            return;
        }

        if path == "/api/memories" {
            let conn = get_connection(None).unwrap();
            let svc = MemoryService::new(&conn);
            let proj_id = body["project_id"].as_str().unwrap_or("default_workspace");
            let key = body["key"].as_str().unwrap_or("");
            let content = body["content"].as_str().unwrap_or("");
            let scope = body["scope"].as_str().unwrap_or("project");
            let res = svc.store_memory(proj_id, key, content, scope, None);
            let resp = match res {
                Ok(id) => Response::from_string(serde_json::json!({"status": "stored", "id": id}).to_string()),
                Err(e) => Response::from_string(serde_json::json!({"error": e.to_string()}).to_string()).with_status_code(500),
            };
            req.respond(resp.with_header(json_header).with_header(cors_header)).ok();
            return;
        }

        if path == "/api/tasks" {
            let conn = get_connection(None).unwrap();
            let task_id = body["id"].as_str().map(|s| s.to_string()).unwrap_or_else(|| format!("task_{}", &uuid::Uuid::new_v4().to_string().replace('-', "")[..8]));
            let name = body["name"].as_str().unwrap_or("").trim();
            let prompt = body["prompt"].as_str().unwrap_or("").trim();
            let cron_expr = body["cron_expr"].as_str().unwrap_or("").trim();
            let proj_id = body["project_id"].as_str().unwrap_or("default_workspace");

            let sched = match cron_pulse::CronSchedule::parse(cron_expr) {
                Ok(s) => s,
                Err(e) => {
                    let resp = Response::from_string(
                        serde_json::json!({
                            "status": "error",
                            "error": format!("Expression cron invalide ('{}') : {}", cron_expr, e)
                        })
                        .to_string(),
                    )
                    .with_status_code(400)
                    .with_header(json_header)
                    .with_header(cors_header);
                    req.respond(resp).ok();
                    return;
                }
            };

            conn.execute(
                "INSERT INTO scheduled_tasks (id, name, prompt, cron_expr, project_id) VALUES (?, ?, ?, ?, ?)",
                rusqlite::params![task_id, name, prompt, cron_expr, proj_id],
            ).ok();

            let resp = Response::from_string(serde_json::json!({
                "status": "ok",
                "task_id": task_id,
                "cron_desc": sched.describe_fr()
            }).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/tasks/toggle" {
            let conn = get_connection(None).unwrap();
            let id = body["id"].as_str().unwrap_or("");
            let is_active = body["is_active"].as_bool().unwrap_or(true);
            conn.execute(
                "UPDATE scheduled_tasks SET is_active = ?1 WHERE id = ?2",
                rusqlite::params![i32::from(is_active), id],
            ).ok();
            let resp = Response::from_string(serde_json::json!({"status": "ok", "id": id, "is_active": is_active}).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/tasks/delete" {
            let conn = get_connection(None).unwrap();
            let id = body["id"].as_str().unwrap_or("");
            conn.execute("DELETE FROM scheduled_tasks WHERE id = ?1", rusqlite::params![id]).ok();
            let resp = Response::from_string(serde_json::json!({"status": "ok", "deleted": id}).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }

        if path == "/api/chat" {
            let conn = get_connection(None).unwrap();
            let messages = body["messages"].as_array();
            let mut session_id = body["session_id"].as_str().map(|s| s.to_string()).unwrap_or_default();
            let proj_id = body["project_id"].as_str().unwrap_or("default_workspace");

            if session_id.is_empty() {
                session_id = format!("chat_{}", &uuid::Uuid::new_v4().to_string().replace('-', "")[..8]);
                let title = messages
                    .and_then(|m| m.first())
                    .and_then(|f| f["content"].as_str())
                    .unwrap_or("Nouvelle conversation");
                let preview: String = title.chars().take(40).collect();
                conn.execute(
                    "INSERT INTO chat_sessions (id, title, project_id) VALUES (?, ?, ?)",
                    rusqlite::params![session_id, preview, proj_id],
                ).ok();
            }

            // Persister le message utilisateur
            if let Some(m_arr) = messages {
                if let Some(last) = m_arr.last() {
                    if last["role"].as_str() == Some("user") {
                        let c = last["content"].as_str().unwrap_or("");
                        conn.execute(
                            "INSERT INTO chat_messages (session_id, role, content) VALUES (?, 'user', ?)",
                            rusqlite::params![session_id, c],
                        ).ok();
                    }
                }
            }

            let mut router = LLMRouter::from_db(&conn);
            let chat_backend = body["backend"].as_str().unwrap_or("auto");
            if !chat_backend.is_empty() && chat_backend != "auto" {
                let needle = chat_backend.to_lowercase();
                router.backends.sort_by_key(|b| {
                    let m = b.id.to_lowercase() == needle
                        || b.model.to_lowercase().contains(&needle)
                        || b.provider_type.to_lowercase() == needle
                        || b.name.to_lowercase().contains(&needle);
                    if m { 0 } else { 1 }
                });
            }
            let mut req_msgs = Vec::new();
            if let Some(m_arr) = messages {
                for m in m_arr {
                    req_msgs.push(crate::llm::client::ChatMessage {
                        role: m["role"].as_str().unwrap_or("user").to_string(),
                        content: m["content"].as_str().unwrap_or("").to_string(),
                        images: None,
                    });
                }
            }

            let chat_effort = body["think_effort"].as_str().unwrap_or("off");
            match router.chat_completion_with_fallback(&req_msgs, None, chat_effort) {
                Ok((res, backend_id)) => {
                    let assistant_content = res.content;
                    conn.execute(
                        "INSERT INTO chat_messages (session_id, role, content) VALUES (?, 'assistant', ?)",
                        rusqlite::params![session_id, assistant_content],
                    ).ok();
                    conn.execute(
                        "UPDATE chat_sessions SET updated_at = CURRENT_TIMESTAMP WHERE id = ?",
                        rusqlite::params![session_id],
                    ).ok();

                    let resp = Response::from_string(serde_json::json!({
                        "content": assistant_content,
                        "session_id": session_id,
                        "backend": backend_id
                    }).to_string())
                        .with_header(json_header)
                        .with_header(cors_header);
                    req.respond(resp).ok();
                }
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({"error": e}).to_string())
                        .with_status_code(500)
                        .with_header(json_header)
                        .with_header(cors_header);
                    req.respond(resp).ok();
                }
            }
            return;
        }

        if path == "/api/transcribe" && method == Method::Post {
            let wdir = get_data_dir().join("whisper");
            let bin_name = if cfg!(windows) { "whisper-server.exe" } else { "whisper-server" };
            let bin_path = wdir.join(bin_name);
            let model_path = wdir.join("ggml-large-v3-turbo-q5_0.bin");
            if !bin_path.exists() || !model_path.exists() {
                let _ = req.respond(Response::from_string(serde_json::json!({"status": "error", "error": "Whisper non installé"}).to_string()).with_status_code(400));
                return;
            }
            let b64_raw = body["audio_base64"].as_str().unwrap_or("");
            let b64_data = b64_raw.split(',').nth(1).unwrap_or(b64_raw);
            let mut bytes = Vec::with_capacity(b64_data.len() * 3 / 4);
            let mut val: u32 = 0;
            let mut valb: i32 = -8;
            for c in b64_data.bytes() {
                if c == b'=' || c.is_ascii_whitespace() { continue; }
                let d = match c {
                    b'A'..=b'Z' => c - b'A',
                    b'a'..=b'z' => c - b'a' + 26,
                    b'0'..=b'9' => c - b'0' + 52,
                    b'+' => 62,
                    b'/' => 63,
                    _ => continue,
                } as u32;
                val = (val << 6) + d;
                valb += 6;
                if valb >= 0 {
                    bytes.push(((val >> valb) & 0xFF) as u8);
                    valb -= 8;
                }
            }
            let wav_path = std::env::temp_dir().join("earnest_voice.wav");
            if let Err(e) = fs::write(&wav_path, &bytes) {
                let _ = req.respond(Response::from_string(serde_json::json!({"status": "error", "error": e.to_string()}).to_string()).with_status_code(500));
                return;
            }
            // Démarrer whisper-server.exe sur 127.0.0.1:8089 si pas déjà en écoute
            if std::net::TcpStream::connect("127.0.0.1:8089").is_err() {
                let mut srv = std::process::Command::new(&bin_path);
                srv.args(["-m", &model_path.to_string_lossy(), "--port", "8089", "-l", "auto", "-t", "8"]);
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    srv.creation_flags(0x08000000);
                }
                let _ = srv.spawn();
                for _ in 0..40 {
                    if std::net::TcpStream::connect("127.0.0.1:8089").is_ok() {
                        break;
                    }
                    thread::sleep(std::time::Duration::from_millis(250));
                }
            }
            let mut cmd = std::process::Command::new("curl.exe");
            cmd.args([
                "-s",
                "-F",
                &format!("file=@{}", wav_path.to_string_lossy()),
                "-F",
                "response_format=json",
                "http://127.0.0.1:8089/inference",
            ]);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000);
            }
            let out = cmd.output();
            let _ = fs::remove_file(&wav_path);
            match out {
                Ok(o) if o.status.success() => {
                    let raw = String::from_utf8_lossy(&o.stdout).to_string();
                    let text = serde_json::from_str::<Value>(&raw)
                        .ok()
                        .and_then(|v| v["text"].as_str().map(|s| s.trim().to_string()))
                        .unwrap_or_else(|| raw.trim().to_string());
                    let _ = req.respond(
                        Response::from_string(serde_json::json!({"status": "ok", "text": text}).to_string())
                            .with_status_code(200)
                            .with_header(Header::from_bytes("Content-Type", "application/json").unwrap())
                            .with_header(Header::from_bytes("Access-Control-Allow-Origin", "*").unwrap()),
                    );
                }
                Ok(o) => {
                    let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
                    let _ = req.respond(Response::from_string(serde_json::json!({"status": "error", "error": err}).to_string()).with_status_code(500));
                }
                Err(e) => {
                    let _ = req.respond(Response::from_string(serde_json::json!({"status": "error", "error": e.to_string()}).to_string()).with_status_code(500));
                }
            }
            return;
        }

        if path == "/api/run/stream" {
            let mut prompt = body["prompt"].as_str().unwrap_or("").to_string();
            if let (Some(att_name), Some(att_data)) = (
                body["attachment"]["name"].as_str(),
                body["attachment"]["data"].as_str(),
            ) {
                let safe_name: String = att_name
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '_' })
                    .collect();
                if !safe_name.is_empty() {
                    let b64 = att_data.split_once(',').map(|(_, b)| b).unwrap_or(att_data);
                    if let Some(bytes) = decode_base64_simple(b64.trim()) {
                        let att_dir = std::env::temp_dir().join("earnest_attachments");
                        let _ = std::fs::create_dir_all(&att_dir);
                        let att_path = att_dir.join(&safe_name);
                        if std::fs::write(&att_path, &bytes).is_ok() {
                            prompt = format!("[Fichier joint : {}]\n\n{}", att_path.display(), prompt);
                        }
                    }
                }
            }
            let project_id = body["project_id"].as_str().unwrap_or("default_workspace").to_string();
            let think_effort = body["think_effort"].as_str().unwrap_or("off").to_string();
            let backend_choice = body["backend"].as_str().unwrap_or("auto").to_string();
            let preferred_provider_id = body["provider_id"]
                .as_str()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty() && s != "auto")
                .or_else(|| {
                    if backend_choice != "auto" && backend_choice != "multiagent" {
                        Some(backend_choice.clone())
                    } else {
                        None
                    }
                });
            let max_context_chars = body["max_context_chars"]
                .as_u64()
                .map(|v| (v as usize).clamp(8_000, 4_000_000));
            let output_dir = body["output_dir"].as_str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
            let paranoid_mode = body["paranoid_mode"].as_bool().unwrap_or(false);
            let goal_mode = body["goal_mode"].as_bool().unwrap_or(false);
            let notify_email = body["notify_email"].as_bool().unwrap_or(false);

            let (tx, rx) = mpsc::channel::<Vec<u8>>();
            let _ = tx.send(format!("event: init\ndata: {}\n\n", serde_json::json!({
                "run_id": "run_starting",
                "backend": backend_choice,
                "reason": "Moteur Rust Natif Déployé (Streaming Live)"
            })).into_bytes());

            thread::spawn(move || {
                let conn = get_connection(None).unwrap();
                let mut router = LLMRouter::from_db(&conn);
                if backend_choice != "auto" && backend_choice != "multiagent" {
                    let needle = match backend_choice.as_str() {
                        "ollama_forced" => "ollama",
                        "lmstudio" => "lmstudio",
                        "cloud" => "deepseek",
                        other => other,
                    };
                    let filtered: Vec<_> = router
                        .backends
                        .iter()
                        .filter(|b| {
                            b.id.to_lowercase().contains(needle)
                                || b.provider_type.to_lowercase() == needle
                                || b.name.to_lowercase().contains(needle)
                        })
                        .cloned()
                        .collect();
                    if !filtered.is_empty() {
                        router.backends = filtered;
                    }
                }
                let mut engine = ReActEngine::new(&conn, &router, &project_id);
                engine.think_effort = think_effort;
                engine.output_dir = output_dir;
                engine.paranoid_mode = paranoid_mode;
                engine.goal_mode = goal_mode;
                engine.preferred_provider_id = preferred_provider_id;
                engine.max_context_chars = max_context_chars;

                let _approval_guard = crate::tools::terminal::attach_live_approval_stream(tx.clone());
                let tx_trace = tx.clone();
                let cb = move |_run_id: &str, step_order: usize, step_type: &str, tool_name: Option<&str>, payload: &str, backend: &str| {
                    let trace_obj = serde_json::json!({
                        "step_order": step_order,
                        "step_type": step_type,
                        "tool_name": tool_name,
                        "payload": payload,
                        "active_backend": backend,
                        "timestamp": ""
                    });
                    let _ = tx_trace.send(format!("event: trace\ndata: {}\n\n", trace_obj).into_bytes());
                };

                let res = if backend_choice == "multiagent" {
                    engine.run_multiagent_with_callback(&prompt, cb)
                } else {
                    engine.run_with_callback(&prompt, cb)
                };

                match res {
                    Ok(r) => {
                        let _ = tx.send(format!("event: completed\ndata: {}\n\n", serde_json::json!({
                            "run_id": r.run_id,
                            "status": "success",
                            "answer": r.answer,
                            "usage": {
                                "total_tokens": r.total_tokens,
                                "duration_ms": r.duration_ms
                            },
                            "backend": backend_choice
                        })).into_bytes());
                        if notify_email || crate::tools::email::load_smtp_config(&conn).auto_notify {
                            let run_id_m = r.run_id.clone();
                            let prompt_m = prompt.clone();
                            let answer_m = r.answer.clone();
                            let dur_m = r.duration_ms;
                            let tok_m = r.total_tokens;
                            thread::spawn(move || {
                                if let Ok(mail_conn) = get_connection(None) {
                                    let subj = format!("Earnest — Run {} terminé", run_id_m);
                                    let mail_body = format!(
                                        "Prompt : {}\nStatut : Succès ({} ms, {} tokens)\n\n{}",
                                        prompt_m, dur_m, tok_m, answer_m
                                    );
                                    match crate::tools::email::send_smtp_email(&mail_conn, None, &subj, &mail_body, &[]) {
                                        Ok(msg) => crate::engine::react::push_live_log("EMAIL", &format!("✅ {}", msg)),
                                        Err(e) => crate::engine::react::push_live_log("EMAIL", &format!("⚠️ Échec email fin de run : {}", e)),
                                    }
                                }
                            });
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(format!("event: error\ndata: {}\n\n", serde_json::json!({
                            "error": e
                        })).into_bytes());
                    }
                }
            });

            let mut writer = req.into_writer();
            let headers = b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nCache-Control: no-cache\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n";
            if writer.write_all(headers).is_ok() {
                let _ = writer.flush();
                while let Ok(chunk) = rx.recv() {
                    if writer.write_all(&chunk).is_err() {
                        break;
                    }
                    let _ = writer.flush();
                }
            }
            return;
        }

        if path == "/api/run" {
            let prompt = body["prompt"].as_str().unwrap_or("");
            let project_id = body["project_id"].as_str().unwrap_or("default_workspace");
            let think_effort = body["think_effort"].as_str().unwrap_or("off");

            let conn = get_connection(None).unwrap();
            let router = LLMRouter::from_db(&conn);
            let mut engine = ReActEngine::new(&conn, &router, project_id);
            engine.think_effort = think_effort.to_string();

            match engine.run(prompt) {
                Ok(res) => {
                    let json = serde_json::json!({
                        "status": "success",
                        "run_id": res.run_id,
                        "answer": res.answer,
                        "steps_count": res.steps_count,
                        "total_tokens": res.total_tokens,
                        "duration_ms": res.duration_ms
                    });
                    let resp = Response::from_string(json.to_string())
                        .with_header(json_header)
                        .with_header(cors_header);
                    req.respond(resp).ok();
                }
                Err(e) => {
                    let json = serde_json::json!({"status": "error", "error": e});
                    let resp = Response::from_string(json.to_string())
                        .with_status_code(500)
                        .with_header(json_header)
                        .with_header(cors_header);
                    req.respond(resp).ok();
                }
            }
            return;
        }

        if path == "/api/runs/resume" {
            let run_id = body["run_id"].as_str().unwrap_or("").trim();
            if run_id.is_empty() {
                let resp = Response::from_string(serde_json::json!({"status": "error", "error": "run_id manquant"}).to_string())
                    .with_status_code(400)
                    .with_header(json_header)
                    .with_header(cors_header);
                req.respond(resp).ok();
                return;
            }
            let project_id = body["project_id"].as_str().unwrap_or("default_workspace");
            let think_effort = body["think_effort"].as_str().unwrap_or("off");
            let conn = get_connection(None).unwrap();
            let router = LLMRouter::from_db(&conn);
            let mut engine = ReActEngine::new(&conn, &router, project_id);
            engine.think_effort = think_effort.to_string();

            match engine.resume_with_callback(run_id, |_, _, _, _, _, _| {}) {
                Ok(res) => {
                    let json = serde_json::json!({
                        "status": "success",
                        "run_id": res.run_id,
                        "answer": res.answer,
                        "steps_count": res.steps_count,
                        "total_tokens": res.total_tokens,
                        "duration_ms": res.duration_ms
                    });
                    let resp = Response::from_string(json.to_string()).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
                Err(e) => {
                    let json = serde_json::json!({"status": "error", "error": e});
                    let resp = Response::from_string(json.to_string()).with_status_code(500).with_header(json_header).with_header(cors_header);
                    req.respond(resp).ok();
                }
            }
            return;
        }

        if path == "/api/pipeline/run" {
            let proj_id = body["project_id"].as_str().unwrap_or("default_workspace");
            let max_steps = body["max_steps"].as_u64().unwrap_or(20) as usize;
            let max_concurrency = body["max_concurrency"].as_u64().unwrap_or(1) as usize;
            let specs: Vec<crate::engine::pipeline::PipelineTaskSpec> = match serde_json::from_value(body["tasks"].clone()) {
                Ok(s) => s,
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({"status": "error", "error": format!("Format tasks invalide: {}", e)}).to_string())
                        .with_status_code(400)
                        .with_header(json_header)
                        .with_header(cors_header);
                    req.respond(resp).ok();
                    return;
                }
            };
            let conn = get_connection(None).unwrap();
            let router = LLMRouter::from_db(&conn);
            let mut engine = ReActEngine::new(&conn, &router, proj_id);
            engine.max_steps = max_steps;
            match crate::engine::pipeline::execute_dag_pipeline(&specs, max_concurrency, |spec, upstream_ctx| {
                let full_prompt = if upstream_ctx.is_empty() {
                    spec.prompt.clone()
                } else {
                    format!("{}\n\n[Contexte amont]{}", spec.prompt, upstream_ctx)
                };
                engine.run(&full_prompt).map(|r| r.answer)
            }) {
                Ok(report) => {
                    let resp = Response::from_string(serde_json::json!({"status": "ok", "report": report}).to_string())
                        .with_header(json_header)
                        .with_header(cors_header);
                    req.respond(resp).ok();
                }
                Err(e) => {
                    let resp = Response::from_string(serde_json::json!({"status": "error", "error": e}).to_string())
                        .with_status_code(400)
                        .with_header(json_header)
                        .with_header(cors_header);
                    req.respond(resp).ok();
                }
            }
            return;
        }

        // Endpoint générique OK pour les actions HITL / Abort
        if path == "/api/run/abort" {
            crate::llm::client::request_cancel();
            let resp = Response::from_string(serde_json::json!({"status": "aborted"}).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }
        if path == "/api/run/approve" {
            let approval_id = body["approval_id"].as_str().unwrap_or("");
            let approved = body["approved"].as_bool().unwrap_or(false);
            let resolved = crate::tools::terminal::resolve_pending_approval(approval_id, approved);
            let resp = Response::from_string(serde_json::json!({
                "status": "ok",
                "resolved": resolved,
                "approved": approved
            }).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }
        if path == "/api/run/answer" {
            let question_id = body["question_id"].as_str().unwrap_or("");
            let answer = body["answer"].as_str().unwrap_or("");
            let resolved = crate::tools::terminal::resolve_pending_question(question_id, answer);
            let resp = Response::from_string(serde_json::json!({
                "status": "ok",
                "resolved": resolved
            }).to_string())
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
            return;
        }
    }

    // ==========================================
    // 3. FICHIERS STATIQUES EMBARQUÉS (rust-embed)
    // ==========================================
    let asset_path = if path == "/" || path.is_empty() {
        "index.html"
    } else {
        path.trim_start_matches('/')
    };

    match Asset::get(asset_path) {
        Some(content) => {
            let mime = if asset_path.ends_with(".html") {
                "text/html; charset=utf-8"
            } else if asset_path.ends_with(".css") {
                "text/css; charset=utf-8"
            } else if asset_path.ends_with(".js") {
                "application/javascript; charset=utf-8"
            } else if asset_path.ends_with(".svg") {
                "image/svg+xml"
            } else if asset_path.ends_with(".png") {
                "image/png"
            } else {
                "application/octet-stream"
            };

            let header = Header::from_bytes(&b"Content-Type"[..], mime.as_bytes()).unwrap();
            let data: Vec<u8> = content.data.into_owned();
            let len = data.len();
            let resp = Response::empty(200)
                .with_data(Cursor::new(data), Some(len))
                .with_header(header)
                .with_header(cors_header);
            req.respond(resp).ok();
        }
        None => {
            let resp = Response::from_string(serde_json::json!({"error": "404 Not Found", "path": path}).to_string())
                .with_status_code(404)
                .with_header(json_header)
                .with_header(cors_header);
            req.respond(resp).ok();
        }
    }
}

fn decode_base64_simple(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b'\r' | b'\n' | b' ' | b'\t' => continue,
            _ => return None,
        };
        buf = (buf << 6) | (val as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parse_audit_json_ok() {
        let out = br#"{"total_runs": 849, "total_duration_ms": 206584025, "total_tokens": 455938697, "orphan_runs_direct": 849}"#;
        let v = parse_audit_json(out).unwrap();
        assert_eq!(v["total_runs"], 849);
    }
    #[test]
    fn parse_audit_json_rejects_invalid() {
        assert!(parse_audit_json(b"not json").is_err());
        assert!(parse_audit_json(b"not-json").is_err());
    }
    #[test]
    fn binary_name_windows_suffix() {
        #[cfg(windows)]
        assert_eq!(deliveries_binary_name(), "earnest-deliveries.exe");
        #[cfg(not(windows))]
        assert_eq!(deliveries_binary_name(), "earnest-deliveries");
    }
}
