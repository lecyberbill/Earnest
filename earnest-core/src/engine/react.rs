use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;
use rusqlite::{params, Connection};
use serde::Serialize;
use serde_json::Value;

use crate::db::memories::MemoryService;
use crate::llm::client::ChatMessage;
use crate::llm::router::LLMRouter;
use crate::tools::terminal::execute_terminal;
use crate::tools::artifacts::create_artifact;
use crate::tools::web::{search_web, fetch_web_page};
use crate::tools::get_primitive_tools_schemas;

#[derive(Debug, Clone, Serialize)]
pub struct LiveLogEntry {
    pub id: u64,
    pub timestamp: String,
    pub level: String,
    pub message: String,
}

static LIVE_LOGS: OnceLock<Mutex<(u64, VecDeque<LiveLogEntry>)>> = OnceLock::new();

pub fn push_live_log(level: &str, message: &str) {
    let lock = LIVE_LOGS.get_or_init(|| Mutex::new((0, VecDeque::with_capacity(512))));
    if let Ok(mut guard) = lock.lock() {
        guard.0 += 1;
        let id = guard.0;
        let ts = chrono::Local::now().format("%H:%M:%S").to_string();
        if guard.1.len() >= 500 {
            guard.1.pop_front();
        }
        guard.1.push_back(LiveLogEntry {
            id,
            timestamp: ts,
            level: level.to_string(),
            message: log_sanitizer::sanitize_text(message),
        });
    }
}

pub fn get_live_logs(since_id: u64) -> Vec<LiveLogEntry> {
    let lock = LIVE_LOGS.get_or_init(|| Mutex::new((0, VecDeque::with_capacity(512))));
    if let Ok(guard) = lock.lock() {
        guard.1.iter().filter(|e| e.id > since_id).cloned().collect()
    } else {
        Vec::new()
    }
}

pub fn clear_live_logs() {
    let lock = LIVE_LOGS.get_or_init(|| Mutex::new((0, VecDeque::with_capacity(512))));
    if let Ok(mut guard) = lock.lock() {
        guard.1.clear();
    }
}

pub struct ReActResult {
    pub run_id: String,
    pub status: String,
    pub answer: String,
    pub steps_count: usize,
    pub total_tokens: usize,
    pub duration_ms: u128,
}

pub struct ReActEngine<'a> {
    pub conn: &'a Connection,
    pub router: &'a LLMRouter,
    pub project_id: String,
    pub max_steps: usize,
    pub think_effort: String,
    pub output_dir: Option<String>,
    pub paranoid_mode: bool,
    pub goal_mode: bool,
    pub preferred_provider_id: Option<String>,
    pub max_context_chars: Option<usize>,
}

impl<'a> ReActEngine<'a> {
    pub fn new(conn: &'a Connection, router: &'a LLMRouter, project_id: &str) -> Self {
        Self {
            conn,
            router,
            project_id: project_id.to_string(),
            max_steps: 0, // 0 = illimité (protégé par anti-loop et compaction)
            think_effort: "off".to_string(),
            output_dir: None,
            paranoid_mode: false,
            goal_mode: false,
            preferred_provider_id: None,
            max_context_chars: None,
        }
    }

    pub fn resolve_output_dir(custom: Option<&str>) -> std::path::PathBuf {
        let dir = if let Some(s) = custom.map(str::trim).filter(|s| !s.is_empty()) {
            std::path::PathBuf::from(s)
        } else if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
            std::path::PathBuf::from(home).join("Documents").join("Earnest")
        } else {
            std::path::PathBuf::from("Earnest")
        };
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    fn ensure_checkpoint_table(&self) {
        let _ = self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS run_checkpoints (
                run_id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                prompt TEXT NOT NULL,
                messages_json TEXT NOT NULL,
                step_order INTEGER NOT NULL,
                total_tokens INTEGER NOT NULL,
                updated_at TEXT NOT NULL
            );",
        );
    }

    fn save_checkpoint(&self, run_id: &str, prompt: &str, messages: &[ChatMessage], step_order: usize, total_tokens: usize) {
        self.ensure_checkpoint_table();
        if let Ok(json) = serde_json::to_string(messages) {
            let _ = self.conn.execute(
                "INSERT INTO run_checkpoints (run_id, project_id, prompt, messages_json, step_order, total_tokens, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, CURRENT_TIMESTAMP)
                 ON CONFLICT(run_id) DO UPDATE SET
                   messages_json = excluded.messages_json,
                   step_order = excluded.step_order,
                   total_tokens = excluded.total_tokens,
                   updated_at = CURRENT_TIMESTAMP",
                params![run_id, self.project_id, prompt, json, step_order as i64, total_tokens as i64],
            );
        }
    }

    fn clear_checkpoint(&self, run_id: &str) {
        let _ = self.conn.execute("DELETE FROM run_checkpoints WHERE run_id = ?1", params![run_id]);
    }

    fn record_trace(
        &self,
        run_id: &str,
        step_order: usize,
        step_type: &str,
        tool_name: Option<&str>,
        payload: &str,
    ) {
        self.conn.execute(
            "INSERT INTO run_traces (run_id, step_order, step_type, tool_name, payload) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![run_id, step_order as i64, step_type, tool_name, payload],
        ).ok();
    }

    fn dispatch_tool(&self, name: &str, args: &Value, run_id: &str) -> String {
        if self.paranoid_mode
            && matches!(
                name,
                "terminal_exec"
                    | "read_file"
                    | "edit_file"
                    | "write_file"
                    | "find_files"
                    | "delete_file"
                    | "move_file"
                    | "read_pdf"
                    | "read_docx"
                    | "read_xlsx"
                    | "read_pptx"
                    | "read_image"
                    | "list_dir"
                    | "list_files"
                    | "grep_search"
                    | "symbol_search"
                    | "workspace_map"
                    | "read_symbol"
                    | "git_status"
                    | "git_diff"
                    | "git_rollback"
                    | "git_commit"
                    | "git_branch"
                    | "restore_snapshot"
                    | "verify_tests"
                    | "check_diagnostics"
                    | "browser_open"
                    | "browser_click"
                    | "browser_type"
                    | "browser_screenshot"
                    | "browser_close"
                    | "browser_scroll"
                    | "browser_wait"
                    | "browser_eval"
                    | "check_js_syntax"
                    | "create_docx"
                    | "create_xlsx"
                    | "create_pptx"
                    | "zip_create"
                    | "zip_extract"
                    | "create_pdf"
                    | "pdf_merge"
                    | "pdf_split"
                    | "pdf_crop"
                    | "pdf_rotate"
                    | "create_svg"
                    | "transcribe_media"
                    | "send_email"
                    | "schedule_task"
            )
        {
            return serde_json::json!({
                "status": "blocked",
                "error": "Mode Paranoïaque actif : aucun accès au disque ou au terminal n'est autorisé."
            })
            .to_string();
        }
        match name {
            "transcribe_media" => {
                let source = args["source"].as_str().unwrap_or("").trim();
                let language = args["language"].as_str().unwrap_or("auto");
                let format = args["format"].as_str().unwrap_or("md");
                let default_name = match format {
                    "srt" => "transcription.srt",
                    "txt" => "transcription.txt",
                    _ => "transcription.md",
                };
                let raw_out = args["output_path"].as_str().unwrap_or(default_name);
                let mut out_path = Self::resolve_output_dir(self.output_dir.as_deref());
                let p = std::path::Path::new(raw_out);
                if p.is_absolute() {
                    out_path = p.to_path_buf();
                } else {
                    out_path = out_path.join(p);
                }
                match crate::tools::transcribe::transcribe_media(source, language, format, &out_path) {
                    Ok(val) => val.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "create_svg" => {
                let raw_path = args["path"].as_str().unwrap_or("graphic.svg");
                let mut out_path = Self::resolve_output_dir(self.output_dir.as_deref());
                let p = std::path::Path::new(raw_path);
                if p.is_absolute() {
                    out_path = p.to_path_buf();
                } else {
                    out_path = out_path.join(p);
                }
                match parse_svg_spec(args) {
                    Ok(spec) => match earnest_svg::create_svg(&out_path, &spec) {
                        Ok(bytes) => serde_json::json!({"status": "ok", "path": out_path.display().to_string(), "bytes": bytes}).to_string(),
                        Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                    },
                    Err(e) => serde_json::json!({"status": "error", "error": format!("Paramètres SvgSpec invalides: {}", e)}).to_string(),
                }
            }
            "create_pdf" => {
                let raw_path = args["path"].as_str().unwrap_or("document.pdf");
                let mut out_path = Self::resolve_output_dir(self.output_dir.as_deref());
                let p = std::path::Path::new(raw_path);
                if p.is_absolute() {
                    out_path = p.to_path_buf();
                } else {
                    out_path = out_path.join(p);
                }
                if let Some(parent) = out_path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                match parse_pdf_spec(args) {
                    Ok(spec) => {
                        let base_dir = out_path.parent().unwrap_or_else(|| std::path::Path::new("."));
                        match parse_pdf_images(args, base_dir, self.output_dir.as_deref()) {
                            Ok(images) => {
                                let options = earnest_pdf::PdfOptions {
                                    include_toc: args["include_toc"].as_bool().unwrap_or(false),
                                    images,
                                };
                                match earnest_pdf::create_pdf_with_options(&out_path, &spec, &options) {
                                    Ok(bytes) => serde_json::json!({"status": "ok", "path": out_path.display().to_string(), "bytes": bytes}).to_string(),
                                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                                }
                            }
                            Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                        }
                    }
                    Err(e) => serde_json::json!({"status": "error", "error": format!("Paramètres PdfSpec invalides: {}", e)}).to_string(),
                }
            }
            "create_docx" => {
                let raw_path = args["path"].as_str().unwrap_or("rapport.docx");
                let mut out_path = Self::resolve_output_dir(self.output_dir.as_deref());
                let p = std::path::Path::new(raw_path);
                if p.is_absolute() {
                    out_path = p.to_path_buf();
                } else {
                    out_path = out_path.join(p);
                }
                match serde_json::from_value::<earnest_office::DocxSpec>(args.clone()) {
                    Ok(mut spec) => {
                        let base_dir = out_path.parent().unwrap_or_else(|| std::path::Path::new("."));
                        let mut prep_err: Option<String> = None;
                        for sec in &mut spec.sections {
                            if let Err(e) = prepare_docx_images(&mut sec.images, base_dir, self.output_dir.as_deref()) {
                                prep_err = Some(e);
                                break;
                            }
                        }
                        if prep_err.is_none() {
                            if let Err(e) = prepare_docx_images(&mut spec.images, base_dir, self.output_dir.as_deref()) {
                                prep_err = Some(e);
                            }
                        }
                        if let Some(e) = prep_err {
                            serde_json::json!({"status": "error", "error": e}).to_string()
                        } else {
                            match earnest_office::create_docx(&out_path, &spec) {
                                Ok(bytes) => serde_json::json!({"status": "ok", "path": out_path.display().to_string(), "bytes": bytes}).to_string(),
                                Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                            }
                        }
                    }
                    Err(e) => serde_json::json!({"status": "error", "error": format!("Paramètres DocxSpec invalides: {}", e)}).to_string(),
                }
            }
            "create_xlsx" => {
                let raw_path = args["path"].as_str().unwrap_or("tableau.xlsx");
                let mut out_path = Self::resolve_output_dir(self.output_dir.as_deref());
                let p = std::path::Path::new(raw_path);
                if p.is_absolute() {
                    out_path = p.to_path_buf();
                } else {
                    out_path = out_path.join(p);
                }
                match serde_json::from_value::<earnest_office::XlsxSpec>(args.clone()) {
                    Ok(spec) => match earnest_office::create_xlsx(&out_path, &spec) {
                        Ok(bytes) => serde_json::json!({"status": "ok", "path": out_path.display().to_string(), "bytes": bytes}).to_string(),
                        Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                    },
                    Err(e) => serde_json::json!({"status": "error", "error": format!("Paramètres XlsxSpec invalides: {}", e)}).to_string(),
                }
            }
            "create_pptx" => {
                let raw_path = args["path"].as_str().unwrap_or("presentation.pptx");
                let mut out_path = Self::resolve_output_dir(self.output_dir.as_deref());
                let p = std::path::Path::new(raw_path);
                if p.is_absolute() {
                    out_path = p.to_path_buf();
                } else {
                    out_path = out_path.join(p);
                }
                match serde_json::from_value::<earnest_office::PptxSpec>(args.clone()) {
                    Ok(spec) => match earnest_office::create_pptx(&out_path, &spec) {
                        Ok(bytes) => serde_json::json!({"status": "ok", "path": out_path.display().to_string(), "bytes": bytes}).to_string(),
                        Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                    },
                    Err(e) => serde_json::json!({"status": "error", "error": format!("Paramètres PptxSpec invalides: {}", e)}).to_string(),
                }
            }
            "send_email" => {
                let to = args["to"].as_str();
                let subject = args["subject"].as_str().unwrap_or("Message Earnest");
                let body_txt = args["body"].as_str().unwrap_or("");
                let atts: Vec<String> = args["attachments"]
                    .as_array()
                    .map(|arr| arr.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect())
                    .unwrap_or_default();
                match crate::tools::email::send_smtp_email(self.conn, to, subject, body_txt, &atts) {
                    Ok(msg) => serde_json::json!({"status": "ok", "message": msg}).to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "check_js_syntax" => {
                let path = args["path"].as_str().unwrap_or("");
                js_syntax_check::check_file(std::path::Path::new(path)).to_json()
            }
            "web_search" => {
                let query = args["query"].as_str().unwrap_or("");
                let max = args["max_results"].as_u64().unwrap_or(5) as usize;
                match search_web(query, max) {
                    Ok(res) => res.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "fact_check" => {
                let query = args["query"].as_str().unwrap_or("");
                let max = args["max_results"].as_u64().unwrap_or(3) as usize;
                let deep_fetch = args["deep_fetch"].as_bool().unwrap_or(true);
                let synthesize = args["synthesize"].as_bool().unwrap_or(true);
                let router_opt = if synthesize { Some(self.router) } else { None };
                match crate::tools::web::fact_check(query, max, deep_fetch, router_opt) {
                    Ok(res) => res.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "web_fetch" => {
                let url = args["url"].as_str().unwrap_or("");
                let max = args["max_chars"].as_u64().unwrap_or(6000) as usize;
                match fetch_web_page(url, max) {
                    Ok(res) => res.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "terminal_exec" => {
                let cmd = args["command"].as_str().unwrap_or("");
                let timeout = args["timeout_sec"].as_u64().unwrap_or(30);
                match execute_terminal(cmd, timeout) {
                    Ok(res) => res.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "read_file" => {
                let path = args["path"].as_str().or_else(|| args["file_path"].as_str()).unwrap_or("");
                let start = args["start_line"].as_u64().map(|n| n as usize);
                let end = args["end_line"].as_u64().map(|n| n as usize);
                match crate::tools::fs::read_file_tool(path, start, end) {
                    Ok(res) => res.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "edit_file" => {
                let path = args["path"].as_str().or_else(|| args["file_path"].as_str()).unwrap_or("");
                save_file_snapshot(path);
                let result = if let Some(arr) = args["edits"].as_array() {
                    let mut pairs = Vec::with_capacity(arr.len());
                    let mut parse_err = None;
                    for (idx, item) in arr.iter().enumerate() {
                        let (Some(t), Some(r)) = (item["target"].as_str(), item["replacement"].as_str()) else {
                            parse_err = Some(format!("edit[{}]: champs 'target' et 'replacement' (string) requis.", idx));
                            break;
                        };
                        pairs.push((t.to_string(), r.to_string()));
                    }
                    match parse_err {
                        Some(msg) => Err(msg),
                        None => crate::tools::fs::edit_file_multi_tool(path, &pairs),
                    }
                } else {
                    let target = args["target"].as_str().unwrap_or("");
                    let replacement = args["replacement"].as_str().unwrap_or("");
                    crate::tools::fs::edit_file_tool(path, target, replacement)
                };
                match result {
                    Ok(mut res) => {
                        if let Some(check) = post_edit_check(path) {
                            res["auto_check"] = check;
                        }
                        res.to_string()
                    }
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "write_file" => {
                let path = args["path"].as_str().or_else(|| args["file_path"].as_str()).unwrap_or("");
                let content = args["content"].as_str().unwrap_or("");
                let append = args["append"].as_bool().unwrap_or(false);
                if !append {
                    save_file_snapshot(path);
                }
                match crate::tools::fs::write_file_tool(path, content, append) {
                    Ok(mut res) => {
                        if let Some(check) = post_edit_check(path) {
                            res["auto_check"] = check;
                        }
                        res.to_string()
                    }
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "schedule_task" => {
                let action = args["action"].as_str().unwrap_or("list").trim().to_ascii_lowercase();
                match action.as_str() {
                    "list" => {
                        match self.conn.prepare(
                            "SELECT id, name, prompt, cron_expr, project_id, is_active, last_run_at FROM scheduled_tasks ORDER BY rowid DESC"
                        ) {
                            Ok(mut stmt) => {
                                let rows = stmt.query_map([], |row| {
                                    Ok(serde_json::json!({
                                        "id": row.get::<_, String>(0)?,
                                        "name": row.get::<_, String>(1)?,
                                        "prompt": row.get::<_, String>(2)?,
                                        "cron_expr": row.get::<_, String>(3)?,
                                        "project_id": row.get::<_, String>(4)?,
                                        "is_active": row.get::<_, i32>(5)? != 0,
                                        "last_run_at": row.get::<_, Option<String>>(6)?
                                    }))
                                });
                                match rows {
                                    Ok(iter) => {
                                        let tasks: Vec<Value> = iter.flatten().collect();
                                        serde_json::json!({"status": "ok", "count": tasks.len(), "tasks": tasks}).to_string()
                                    }
                                    Err(e) => serde_json::json!({"status": "error", "error": format!("Lecture scheduled_tasks: {}", e)}).to_string(),
                                }
                            }
                            Err(e) => serde_json::json!({"status": "error", "error": format!("Préparation scheduled_tasks: {}", e)}).to_string(),
                        }
                    }
                    "create" => {
                        let name = args["name"].as_str().unwrap_or("").trim();
                        let prompt = args["prompt"].as_str().unwrap_or("").trim();
                        let cron_expr = args["cron_expr"].as_str().unwrap_or("").trim();
                        let proj_id = args["project_id"].as_str().unwrap_or("default_workspace").trim();
                        if name.is_empty() || prompt.is_empty() || cron_expr.is_empty() {
                            serde_json::json!({"status": "error", "error": "Champs 'name', 'prompt' et 'cron_expr' obligatoires pour action='create'."}).to_string()
                        } else {
                            match cron_pulse::CronSchedule::parse(cron_expr) {
                                Ok(sched) => {
                                    let task_id = format!("task_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
                                    match self.conn.execute(
                                        "INSERT INTO scheduled_tasks (id, name, prompt, cron_expr, project_id) VALUES (?1, ?2, ?3, ?4, ?5)",
                                        rusqlite::params![task_id, name, prompt, cron_expr, proj_id],
                                    ) {
                                        Ok(_) => serde_json::json!({
                                            "status": "ok",
                                            "task_id": task_id,
                                            "name": name,
                                            "cron_expr": cron_expr,
                                            "cron_desc": sched.describe_fr()
                                        }).to_string(),
                                        Err(e) => serde_json::json!({"status": "error", "error": format!("Insertion scheduled_tasks: {}", e)}).to_string(),
                                    }
                                }
                                Err(e) => serde_json::json!({"status": "error", "error": format!("Expression cron invalide ('{}') : {}", cron_expr, e)}).to_string(),
                            }
                        }
                    }
                    "toggle" => {
                        let id = args["task_id"].as_str().or_else(|| args["id"].as_str()).unwrap_or("").trim();
                        let Some(is_active) = args["is_active"].as_bool() else {
                            return serde_json::json!({"status": "error", "error": "Champ booléen 'is_active' obligatoire pour action='toggle'."}).to_string();
                        };
                        if id.is_empty() {
                            serde_json::json!({"status": "error", "error": "Champ 'task_id' obligatoire pour action='toggle'."}).to_string()
                        } else {
                            match self.conn.execute(
                                "UPDATE scheduled_tasks SET is_active = ?1 WHERE id = ?2",
                                rusqlite::params![i32::from(is_active), id],
                            ) {
                                Ok(0) => serde_json::json!({"status": "error", "error": format!("Tâche introuvable : '{}'", id)}).to_string(),
                                Ok(_) => serde_json::json!({"status": "ok", "task_id": id, "is_active": is_active}).to_string(),
                                Err(e) => serde_json::json!({"status": "error", "error": format!("Mise à jour scheduled_tasks: {}", e)}).to_string(),
                            }
                        }
                    }
                    "delete" => {
                        let id = args["task_id"].as_str().or_else(|| args["id"].as_str()).unwrap_or("").trim();
                        if id.is_empty() {
                            serde_json::json!({"status": "error", "error": "Champ 'task_id' obligatoire pour action='delete'."}).to_string()
                        } else {
                            match self.conn.execute("DELETE FROM scheduled_tasks WHERE id = ?1", rusqlite::params![id]) {
                                Ok(0) => serde_json::json!({"status": "error", "error": format!("Tâche introuvable : '{}'", id)}).to_string(),
                                Ok(_) => serde_json::json!({"status": "ok", "deleted": id}).to_string(),
                                Err(e) => serde_json::json!({"status": "error", "error": format!("Suppression scheduled_tasks: {}", e)}).to_string(),
                            }
                        }
                    }
                    other => serde_json::json!({"status": "error", "error": format!("Action schedule_task inconnue '{}' (attendu: list, create, toggle, delete).", other)}).to_string(),
                }
            }
            "read_symbol" => dispatch_read_symbol(args),
            "git_status" => dispatch_git_status(args),
            "git_diff" => dispatch_git_diff(args),
            "git_rollback" => dispatch_git_rollback(args),
            "restore_snapshot" => dispatch_restore_snapshot(args),
            "verify_tests" => dispatch_verify_tests(args),
            "find_files" => {
                let path = args["path"].as_str().unwrap_or(".");
                let pattern = args["pattern"].as_str().unwrap_or("**/*");
                let max_results = args["max_results"].as_u64().unwrap_or(100) as usize;
                match crate::tools::fs::find_files_tool(path, pattern, max_results) {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "delete_file" => {
                let path = args["path"].as_str().unwrap_or("");
                match crate::tools::fs::delete_file_tool(path) {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "move_file" => {
                let from = args["from"].as_str().unwrap_or("");
                let to = args["to"].as_str().unwrap_or("");
                match crate::tools::fs::move_file_tool(from, to) {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "read_pdf" => {
                let path = args["path"].as_str().unwrap_or("");
                let max_chars = args["max_chars"].as_u64().unwrap_or(12000) as usize;
                match crate::tools::docs_read::read_pdf_tool(path, max_chars) {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "read_docx" => {
                let path = args["path"].as_str().unwrap_or("");
                let max_chars = args["max_chars"].as_u64().unwrap_or(12000) as usize;
                match crate::tools::docs_read::read_docx_tool(path, max_chars) {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "read_xlsx" => {
                let path = args["path"].as_str().unwrap_or("");
                let max_rows = args["max_rows_per_sheet"].as_u64().unwrap_or(100) as usize;
                match crate::tools::docs_read::read_xlsx_tool(path, max_rows) {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "read_pptx" => {
                let path = args["path"].as_str().unwrap_or("");
                let max_chars = args["max_chars"].as_u64().unwrap_or(12000) as usize;
                match crate::tools::docs_read::read_pptx_tool(path, max_chars) {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "zip_create" => {
                let sources: Vec<String> = args["source_paths"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                let output = args["output_zip"].as_str().unwrap_or("archive.zip");
                match crate::tools::archive::zip_create(&sources, output) {
                    Ok((bytes, entries)) => serde_json::json!({
                        "status": "ok",
                        "path": output,
                        "bytes": bytes,
                        "entries": entries
                    })
                    .to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "zip_extract" => {
                let zip_path = args["zip_path"].as_str().unwrap_or("");
                let dest_dir = args["dest_dir"].as_str().unwrap_or("");
                match crate::tools::archive::zip_extract(zip_path, dest_dir) {
                    Ok((files, bytes)) => serde_json::json!({
                        "status": "ok",
                        "dest_dir": dest_dir,
                        "files": files,
                        "bytes": bytes
                    })
                    .to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "pdf_merge" => {
                let inputs_raw: Vec<String> = args["inputs"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
                    .unwrap_or_default();
                let output_raw = args["output"].as_str().unwrap_or("merged.pdf");
                let res = (|| -> Result<Value, String> {
                    let mut paths = Vec::with_capacity(inputs_raw.len());
                    for raw in &inputs_raw {
                        paths.push(crate::tools::archive::guard_path(raw, true)?);
                    }
                    let out_path = crate::tools::archive::guard_path(output_raw, false)?;
                    let refs: Vec<&std::path::Path> = paths.iter().map(|p| p.as_path()).collect();
                    let pages = earnest_pdf::merge_pdfs(&refs, &out_path)?;
                    Ok(serde_json::json!({
                        "status": "ok",
                        "output": out_path.to_string_lossy(),
                        "pages": pages,
                        "inputs_count": paths.len()
                    }))
                })();
                match res {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "pdf_split" => {
                let input_raw = args["input"].as_str().unwrap_or("");
                let page_spec = args["page_spec"].as_str().unwrap_or("");
                let output_raw = args["output"].as_str().unwrap_or("split.pdf");
                let res = (|| -> Result<Value, String> {
                    let in_path = crate::tools::archive::guard_path(input_raw, true)?;
                    let out_path = crate::tools::archive::guard_path(output_raw, false)?;
                    let pages = earnest_pdf::split_pdf(&in_path, page_spec, &out_path)?;
                    Ok(serde_json::json!({
                        "status": "ok",
                        "output": out_path.to_string_lossy(),
                        "pages": pages
                    }))
                })();
                match res {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "pdf_crop" => {
                let input_raw = args["input"].as_str().unwrap_or("");
                let output_raw = args["output"].as_str().unwrap_or("cropped.pdf");
                let page_spec = args["page_spec"].as_str();
                let x0 = args["x0"].as_f64();
                let y0 = args["y0"].as_f64();
                let x1 = args["x1"].as_f64();
                let y1 = args["y1"].as_f64();
                let res = (|| -> Result<Value, String> {
                    let (Some(x0), Some(y0), Some(x1), Some(y1)) = (x0, y0, x1, y1) else {
                        return Err("pdf_crop: paramètres numériques 'x0', 'y0', 'x1', 'y1' (en points PDF) requis.".to_string());
                    };
                    let in_path = crate::tools::archive::guard_path(input_raw, true)?;
                    let out_path = crate::tools::archive::guard_path(output_raw, false)?;
                    let pages = earnest_pdf::crop_pdf(&in_path, [x0, y0, x1, y1], page_spec, &out_path)?;
                    Ok(serde_json::json!({
                        "status": "ok",
                        "output": out_path.to_string_lossy(),
                        "pages": pages,
                        "box": [x0, y0, x1, y1]
                    }))
                })();
                match res {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "pdf_rotate" => {
                let input_raw = args["input"].as_str().unwrap_or("");
                let output_raw = args["output"].as_str().unwrap_or("rotated.pdf");
                let page_spec = args["page_spec"].as_str();
                let degrees = args["degrees"].as_i64().and_then(|v| i32::try_from(v).ok());
                let res = (|| -> Result<Value, String> {
                    let Some(deg) = degrees else {
                        return Err("pdf_rotate: parametre 'degrees' (90, 180 ou 270) requis.".to_string());
                    };
                    let in_path = crate::tools::archive::guard_path(input_raw, true)?;
                    let out_path = crate::tools::archive::guard_path(output_raw, false)?;
                    let pages = earnest_pdf::rotate_pdf(&in_path, deg, page_spec, &out_path)?;
                    Ok(serde_json::json!({
                        "status": "ok",
                        "output": out_path.to_string_lossy(),
                        "pages": pages,
                        "degrees": deg
                    }))
                })();
                match res {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "read_image" => {
                let path = args["path"].as_str().unwrap_or("");
                let question = args["question"].as_str();
                match crate::tools::docs_read::read_image_tool(path, question, self.router) {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "update_plan" => dispatch_update_plan(args),
            "ask_user" => {
                let question = args["question"].as_str().unwrap_or("").trim();
                if question.is_empty() {
                    serde_json::json!({"status": "error", "error": "ask_user: question vide"}).to_string()
                } else {
                    let options: Vec<String> = args["options"]
                        .as_array()
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
                                .filter(|s| !s.is_empty())
                                .collect()
                        })
                        .unwrap_or_default();
                    let context = args["context"].as_str();
                    crate::tools::terminal::ask_user_live(question, &options, context).to_string()
                }
            }
            "spawn_subagent" => self.dispatch_spawn_subagent(args),
            "eval_expr" => dispatch_eval_expr(args),
            "browser_scroll" => {
                let dir = args["direction"].as_str().unwrap_or("down");
                let px = args["pixels"].as_i64().unwrap_or(600);
                match earnest_browser::browser_scroll(dir, px) {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "browser_wait" => {
                let sel = args["selector"].as_str();
                let ms = args["timeout_ms"].as_u64().unwrap_or(5000);
                match earnest_browser::browser_wait(sel, ms) {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "browser_eval" => {
                let script = args["script"].as_str().unwrap_or("");
                match earnest_browser::browser_eval(script) {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "git_commit" => dispatch_git_commit(args),
            "git_branch" => dispatch_git_branch(args),
            "check_diagnostics" => dispatch_check_diagnostics(args),
            "browser_open" => {
                let url = args["url"].as_str().unwrap_or("");
                let visible = args["visible"].as_bool().unwrap_or(false);
                match earnest_browser::browser_open(url, visible) {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "browser_click" => {
                let target = args["target"]
                    .as_str()
                    .map(str::to_string)
                    .or_else(|| args["target"].as_u64().map(|n| n.to_string()))
                    .or_else(|| args["ref_id"].as_u64().map(|n| n.to_string()))
                    .unwrap_or_default();
                match earnest_browser::browser_click(&target) {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "browser_type" => {
                let target = args["target"]
                    .as_str()
                    .map(str::to_string)
                    .or_else(|| args["target"].as_u64().map(|n| n.to_string()))
                    .or_else(|| args["ref_id"].as_u64().map(|n| n.to_string()))
                    .unwrap_or_default();
                let text = args["text"].as_str().unwrap_or("");
                let submit = args["submit"].as_bool().unwrap_or(false);
                match earnest_browser::browser_type(&target, text, submit) {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "browser_screenshot" => {
                let raw_path = args["path"].as_str().unwrap_or("browser_capture.png");
                let mut out_path = Self::resolve_output_dir(self.output_dir.as_deref());
                let p = std::path::Path::new(raw_path);
                if p.is_absolute() {
                    out_path = p.to_path_buf();
                } else {
                    out_path = out_path.join(p);
                }
                match earnest_browser::browser_screenshot(&out_path) {
                    Ok(bytes) => serde_json::json!({"status": "ok", "path": out_path.display().to_string(), "bytes": bytes}).to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "browser_close" => match earnest_browser::browser_close() {
                Ok(_) => serde_json::json!({"status": "ok"}).to_string(),
                Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
            },
            "list_dir" => {
                let path = args["path"].as_str().unwrap_or(".");
                let max_entries = args["max_entries"].as_u64().unwrap_or(80) as usize;
                match crate::tools::fs::list_dir_tool(path, max_entries) {
                    Ok(res) => res.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "grep_search" => {
                let query = args["query"].as_str().unwrap_or("");
                let path = args["path"].as_str().unwrap_or(".");
                let max_results = args["max_results"].as_u64().unwrap_or(30) as usize;
                let case_sensitive = args["case_sensitive"].as_bool().unwrap_or(false);
                match crate::tools::fs::grep_search_tool(query, path, max_results, case_sensitive) {
                    Ok(res) => res.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "symbol_search" => {
                let query = args["query"].as_str().unwrap_or("");
                let root_str = args["path"].as_str()
                    .or_else(|| args["root_path"].as_str())
                    .or_else(|| args["file_path"].as_str())
                    .or_else(|| args["target_file"].as_str())
                    .unwrap_or(".");
                let root = std::path::Path::new(root_str);
                if tool_guard::path::is_system_sensitive(root) {
                    let err = tool_guard::error::GuardError::SystemPath { requested: root_str.to_string() };
                    return serde_json::json!({"status": "error", "error": err.to_string()}).to_string();
                }
                let limit = args["limit"].as_u64().unwrap_or(8).clamp(1, 25) as usize;
                let include_snippet = args["include_snippet"].as_bool().unwrap_or(true);
                match symbol_index::SymbolIndex::build(root) {
                    Ok(idx) => {
                        let hits: Vec<Value> = idx
                            .search(query, limit)
                            .into_iter()
                            .map(|entry| {
                                let snippet = if include_snippet {
                                    let full = root.join(&entry.file);
                                    symbol_index::read_symbol_snippet(&full, entry.line, 2, 8)
                                        .ok()
                                        .map(|s| s.content)
                                } else {
                                    None
                                };
                                serde_json::json!({
                                    "name": entry.name,
                                    "kind": format!("{:?}", entry.kind),
                                    "file": entry.file.to_string_lossy(),
                                    "line": entry.line,
                                    "signature": entry.signature,
                                    "snippet": snippet,
                                })
                            })
                            .collect();
                        serde_json::json!({
                            "status": "ok",
                            "total_indexed": idx.len(),
                            "matches": hits,
                        })
                        .to_string()
                    }
                    Err(e) => serde_json::json!({"status": "error", "error": e.to_string()}).to_string(),
                }
            }
            "workspace_map" => {
                let root_str = args["path"].as_str()
                    .or_else(|| args["root_path"].as_str())
                    .or_else(|| args["file_path"].as_str())
                    .or_else(|| args["target_file"].as_str())
                    .unwrap_or(".");
                let root = std::path::Path::new(root_str);
                if tool_guard::path::is_system_sensitive(root) {
                    let err = tool_guard::error::GuardError::SystemPath { requested: root_str.to_string() };
                    return serde_json::json!({"status": "error", "error": err.to_string()}).to_string();
                }
                let max_files = args["max_files"].as_u64().unwrap_or(25).clamp(1, 100) as usize;
                let max_symbols = args["max_symbols_per_file"].as_u64().unwrap_or(8).clamp(1, 30) as usize;
                match symbol_index::workspace_map(root, max_files, max_symbols) {
                    Ok(map) => serde_json::json!({
                        "status": "ok",
                        "map": map,
                    })
                    .to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e.to_string()}).to_string(),
                }
            }
            "create_artifact" => {
                let title = args["title"].as_str().unwrap_or("livrable");
                let content = args["content"].as_str().unwrap_or("");
                let a_type = args["artifact_type"].as_str().unwrap_or("markdown");
                let file_path = args["file_path"].as_str();
                if let Some(fp) = file_path {
                    let lower = fp.to_ascii_lowercase();
                    if lower.ends_with(".docx") || lower.ends_with(".xlsx") || lower.ends_with(".pptx") || lower.ends_with(".pdf") {
                        return serde_json::json!({
                            "status": "error",
                            "error": "create_artifact écrit du texte brut. Utilise les outils natifs create_docx, create_xlsx, create_pptx ou create_pdf pour générer un vrai fichier."
                        }).to_string();
                    }
                }
                match create_artifact(&self.project_id, title, content, a_type, file_path) {
                    Ok(res) => res.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "store_memory" => {
                let key = args["key"].as_str().unwrap_or("");
                let content = args["content"].as_str().unwrap_or("");
                let scope = args["scope"].as_str().unwrap_or("project");
                let mem = MemoryService::new(self.conn);
                match mem.store_memory(&self.project_id, key, content, scope, Some(run_id)) {
                    Ok(msg) => serde_json::json!({"status": "ok", "message": msg}).to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e.to_string()}).to_string(),
                }
            }
            "recall_memory" => {
                let key = args["key"].as_str().unwrap_or("");
                let mem = MemoryService::new(self.conn);
                match mem.recall_memory(&self.project_id, key, Some(run_id)) {
                    Ok(val) => serde_json::json!({"key": key, "found": val.is_some(), "content": val}).to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e.to_string()}).to_string(),
                }
            }
            "list_skills" => crate::tools::skills::list_skills_tool().to_string(),
            "read_skill" => {
                let name = args["name"].as_str().unwrap_or("");
                match crate::tools::skills::read_skill_tool(name) {
                    Ok(res) => res.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "kb_list_products" => call_kb_mcp_tool("kb_list_products", &serde_json::json!({})),
            "kb_search" => {
                let pid = args["product_id"].as_str().unwrap_or("earnest");
                let q = args["query"].as_str().unwrap_or("");
                call_kb_mcp_tool("kb_search", &serde_json::json!({ "product_id": pid, "query": q }))
            }
            "kb_propose" => {
                let pid = args["product_id"].as_str().unwrap_or("earnest");
                let subject_key = args["subject_key"].as_str().unwrap_or("");
                let kind = args["kind"].as_str().unwrap_or("piege");
                let title = args["title"].as_str().unwrap_or("");
                let correction = args["correction"].as_str().unwrap_or("");
                let db_path = crate::tools::resolve_kb_db_path();
                if let Ok(conn) = rusqlite::Connection::open(&db_path) {
                    let _ = conn.execute(
                        "INSERT OR IGNORE INTO products (product_id, name, current_version) VALUES (?, ?, '1.0.0')",
                        rusqlite::params![pid, pid],
                    );
                }
                let mut propose_args = serde_json::json!({
                    "product_id": pid,
                    "subject_key": subject_key,
                    "kind": kind,
                    "source": "agent_discovery",
                    "title": title,
                    "correction": correction
                });
                if let Some(s) = args["symptom"].as_str() { propose_args["symptom"] = serde_json::json!(s); }
                if let Some(c) = args["cause"].as_str() { propose_args["cause"] = serde_json::json!(c); }
                if let Some(e) = args["example"].as_str() { propose_args["example"] = serde_json::json!(e); }
                call_kb_mcp_tool("kb_propose", &propose_args)
            }
            "kb_get" => call_kb_mcp_tool("kb_get", args),
            "kb_report_incident" => call_kb_mcp_tool("kb_report_incident", args),
            "kb_record_outcome" => call_kb_mcp_tool("kb_record_outcome", args),
            "kb_confirm" => call_kb_mcp_tool("kb_confirm", args),
            n if n.starts_with("mcp__") => {
                match crate::mcp::client::call_prefixed_mcp_tool(self.conn, n, args) {
                    Ok(res) => res.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            _ => serde_json::json!({"status": "error", "error": format!("Outil inconnu : {}", name)}).to_string(),
        }
    }

    pub fn run_with_callback<F>(&self, prompt: &str, mut on_trace: F) -> Result<ReActResult, String>
    where
        F: FnMut(&str, usize, &str, Option<&str>, &str, &str),
    {
        let start = Instant::now();
        let run_id = format!("run_{}", &uuid::Uuid::new_v4().to_string().replace('-', "")[..12]);

        // Initialisation du run
        push_live_log("INFO", &format!("🚀 Run {} démarré (projet={}, effort={})", run_id, self.project_id, self.think_effort));
        self.conn.execute(
            "INSERT INTO runs (id, project_id, prompt, provider, model, status, created_at) VALUES (?1, ?2, ?3, 'rust-native', 'rust-react-engine', 'running', CURRENT_TIMESTAMP)",
            params![run_id, self.project_id, prompt],
        ).map_err(|e| e.to_string())?;

        let env_context = detect_runtime_environment();
        let output_dir = Self::resolve_output_dir(self.output_dir.as_deref());
        let skills_summary = crate::tools::skills::skills_prompt_summary();
        let earnest_md = crate::tools::skills::load_earnest_md(std::path::Path::new("."));
        let now_str = chrono::Local::now().format("%Y-%m-%d %H:%M (%:z)").to_string();
        let goal_note = if self.goal_mode {
            " MODE GOAL ACTIF : ne t'arrête jamais sur une réponse partielle. Découpe l'objectif en jalons, vérifie chaque livrable sur disque ou par tests, et termine uniquement quand 100 % de l'objectif est atteint."
        } else {
            ""
        };
        let system_prompt = format!(
            "Tu es Earnest, un système agentique autonome propulsé par un moteur Rust natif ultra-robuste. \
Date et heure actuelles : {}. \
Tu résous la tâche pas à pas (ReAct). Tu disposes d'un accès complet à Internet, au web et au pilotage de navigateur via 'web_search', 'web_fetch', 'browser_open', 'browser_click', 'browser_type', 'browser_screenshot', 'browser_close'. \
Utilise également les autres outils mis à disposition (read_file, read_symbol, edit_file, list_dir, grep_search, workspace_map, symbol_search, git_status, git_diff, git_rollback, restore_snapshot, verify_tests, terminal_exec, create_artifact, create_docx, create_xlsx, create_pptx, create_pdf, create_svg, check_js_syntax, store_memory, recall_memory, list_skills, read_skill) quand nécessaire. \
{} \
Environnement réel capturé : {}. \
Dossier de sortie des livrables : {}. Sauf indication contraire explicite dans la consigne, écris tous les fichiers livrables et scripts générés dans ce dossier (jamais dans target\\release ou un dossier système). \
Adapte tes commandes au shell et à l'OS indiqués ci-dessus. \
En cours de mission, n'émets pas de phrase d'annonce sans appel d'outil : appelle directement l'outil suivant. \
Quand ta mission est entièrement accomplie et vérifiée sur disque, fournis directement ta réponse finale complète sans appel d'outil.{}{}",
            now_str,
            skills_summary,
            env_context,
            output_dir.display(),
            goal_note,
            earnest_md
        );

        let mut messages = vec![
            ChatMessage { role: "system".to_string(), content: system_prompt.to_string(), images: None },
            ChatMessage { role: "user".to_string(), content: prompt.to_string(), images: None },
        ];

        let mut tools = get_primitive_tools_schemas();
        let all_mcp = crate::mcp::client::discover_all_mcp_tools(self.conn);
        for mcp_tool in filter_mcp_tools_for_prompt(prompt, &all_mcp) {
            tools.push(crate::mcp::client::to_openai_tool_schema(&mcp_tool));
        }
        let mut step_order = 1;
        let mut total_tokens = 0;
        let mut final_answer = String::new();
        let mut active_backend_name = String::new();
        static GLOBAL_TOOL_CACHE: OnceLock<Mutex<tool_output_cache::ToolCache>> = OnceLock::new();
        let cache_mutex = GLOBAL_TOOL_CACHE.get_or_init(|| Mutex::new(tool_output_cache::ToolCache::new(128)));
        let mut llm_budget = retry_budget::RetryBudget::new(10, 5);

        let mut step_budget_chars = self.router.backends.first()
            .map(|b| self.router.estimate_context_chars(&b.id))
            .unwrap_or(60_000);
        let mut last_backend_id = String::new();
        let mut empty_tool_nudges: usize = 0;
        let mut goal_verifications: usize = 0;
        let mut unverified_code_edit = false;
        let mut receipt = RunReceipt::default();
        let mut last_error_sig: Option<(String, String)> = None;
        let mut last_tool_sig = String::new();
        let mut repeat_tool_count: usize = 0;
        let mut consecutive_web_calls: usize = 0;
        let mut loop_detector = loop_detector::LoopDetector::new(
            loop_detector::Config::new(24, 3, 5, 2).unwrap_or_default(),
        );
        let mut step_idx = 0usize;
        let mut tool_history: Vec<(String, String)> = Vec::new();
        let task_mgr = crate::tools::tasks::TaskManager::new();
        crate::llm::client::reset_cancel();
        loop {
            if crate::llm::client::is_cancelled() {
                push_live_log("WARN", "🛑 Run interrompu par l'utilisateur.");
                self.save_checkpoint(&run_id, prompt, &messages, step_order, total_tokens);
                final_answer = "⚠️ Run interrompu par l'utilisateur (checkpoint sauvegardé).".to_string();
                break;
            }
            for ev in task_mgr.drain_completed_events() {
                let note = format!(
                    "[TÂCHE DE FOND TERMINÉE {}] status={} exit_code={} duration_ms={}\n{}",
                    ev.task_id, ev.status, ev.exit_code, ev.duration_ms, ev.tail
                );
                self.record_trace(&run_id, step_order, "tool_output", Some("manage_task"), &note);
                on_trace(&run_id, step_order, "tool_output", Some("manage_task"), &note, &active_backend_name);
                step_order += 1;
                messages.push(ChatMessage { role: "user".to_string(), content: note, images: None });
            }
            if step_idx > 0 && step_idx % 5 == 0 {
                self.save_checkpoint(&run_id, prompt, &messages, step_order, total_tokens);
            }
            if self.max_steps > 0 && step_idx >= self.max_steps {
                break;
            }
            step_idx += 1;
            let effective_budget = self.max_context_chars.unwrap_or(step_budget_chars).max(16_000);
            compact_messages(&mut messages, effective_budget);
            compact_messages_by_tokens(&mut messages, effective_budget);
            let used_chars: usize = messages.iter().map(|m| m.content.len()).sum();
            if used_chars > effective_budget {
                let msg = format!(
                    "Budget de contexte insuffisant ({} car. > {} car.) : augmentez le slider de contexte ou choisissez un modèle avec une plus grande fenêtre.",
                    used_chars, effective_budget
                );
                on_trace(&run_id, step_order, "context_warning", None, &msg, &active_backend_name);
                return Err(msg);
            }
            if used_chars > effective_budget * 85 / 100 {
                let pct = (used_chars * 100) / effective_budget.max(1);
                let warn_msg = format!(
                    "⚠️ Contexte saturé à {}% ({}/{} car.) — compaction active.",
                    pct, used_chars, effective_budget
                );
                on_trace(&run_id, step_order, "context_warning", None, &warn_msg, &active_backend_name);
                step_order += 1;
            }
            if !llm_budget.is_retry_allowed() {
                return Err("Circuit breaker LLM ouvert : trop d'échecs consécutifs dans la fenêtre glissante.".to_string());
            }
            let (chat_res, active_backend) = match self.router.chat_completion_with_fallback_for(
                &messages,
                Some(&tools),
                &self.think_effort,
                self.preferred_provider_id.as_deref(),
            ) {
                Ok(res) => {
                    llm_budget.record_success();
                    res
                }
                Err(e) => {
                    llm_budget.record_failure();
                    return Err(e);
                }
            };
            if active_backend != last_backend_id {
                step_budget_chars = self.router.estimate_context_chars(&active_backend);
                last_backend_id = active_backend.clone();
            }
            active_backend_name = active_backend;
            total_tokens += chat_res.total_tokens;

            if let Some(ref reasoning) = chat_res.reasoning_content {
                if !reasoning.trim().is_empty() {
                    push_live_log("THOUGHT", &format!("[{}] {}", active_backend_name, context_trimmer::truncate_tool_output(reasoning, 300)));
                    self.record_trace(&run_id, step_order, "thought", None, reasoning);
                    on_trace(&run_id, step_order, "thought", None, reasoning, &active_backend_name);
                    step_order += 1;
                }
            }

            let is_final_answer = chat_res.tool_calls.is_empty()
                && !(empty_tool_nudges < 5 && looks_like_unfinished_thought(&chat_res.content));

            if !chat_res.content.is_empty() {
                if !is_final_answer {
                    push_live_log("THOUGHT", &format!("[{}] {}", active_backend_name, context_trimmer::truncate_tool_output(&chat_res.content, 300)));
                    self.record_trace(&run_id, step_order, "thought", None, &chat_res.content);
                    on_trace(&run_id, step_order, "thought", None, &chat_res.content, &active_backend_name);
                    step_order += 1;
                }
                messages.push(ChatMessage { role: "assistant".to_string(), content: chat_res.content.clone(), images: None });
            }

            // S'il n'y a aucun appel d'outil, vérifier si le modèle s'est juste arrêté sur une annonce intermédiaire (tolérance 5 tours)
            if chat_res.tool_calls.is_empty() {
                if task_mgr.has_running_tasks() {
                    let wait_msg = "⏳ Tâche(s) en cours en arrière-plan, mise en veille réactive jusqu'à fin d'exécution...";
                    self.record_trace(&run_id, step_order, "thought", None, wait_msg);
                    on_trace(&run_id, step_order, "thought", None, wait_msg, &active_backend_name);
                    step_order += 1;
                    loop {
                        if crate::llm::client::is_cancelled() {
                            break;
                        }
                        if let Some(ev) = task_mgr.wait_for_event(std::time::Duration::from_secs(2)) {
                            let note = format!(
                                "[TÂCHE DE FOND TERMINÉE {}] status={} exit_code={} duration_ms={}\n{}",
                                ev.task_id, ev.status, ev.exit_code, ev.duration_ms, ev.tail
                            );
                            self.record_trace(&run_id, step_order, "tool_output", Some("manage_task"), &note);
                            on_trace(&run_id, step_order, "tool_output", Some("manage_task"), &note, &active_backend_name);
                            step_order += 1;
                            messages.push(ChatMessage { role: "user".to_string(), content: note, images: None });
                            break;
                        }
                        if !task_mgr.has_running_tasks() {
                            break;
                        }
                    }
                    empty_tool_nudges = 0;
                    continue;
                }
                if empty_tool_nudges < 5 && looks_like_unfinished_thought(&chat_res.content) {
                    empty_tool_nudges += 1;
                    push_live_log("WARN", &format!("🔄 [ANTI-STALL] Annonce/réflexion sans outil ({}/5), relance automatique", empty_tool_nudges));
                    eprintln!("  🔄 [ANTI-STALL] Annonce/réflexion sans outil ({}/5), relance automatique...", empty_tool_nudges);
                    messages.push(ChatMessage {
                        role: "user".to_string(),
                        content: "Continue : n'annonce pas ton action en texte seul, appelle immédiatement l'outil nécessaire (ou fournis ta réponse finale complète si toute la mission est terminée et vérifiée).".to_string(),
                        images: None,
                    });
                    continue;
                }
                if self.goal_mode && (goal_verifications < 2 || (unverified_code_edit && goal_verifications < 3)) {
                    goal_verifications += 1;
                    let gate_msg = if unverified_code_edit {
                        "GOAL GATE (Stop-Hook Tests) : Tu as modifié du code avec `edit_file` sans validation verte de `verify_tests`. Lance `verify_tests` (ou corrige les erreurs) avant de conclure."
                    } else {
                        "GOAL GATE : Avant de conclure, vérifie factuellement (sur disque ou via tests/outils) que 100 % de l'objectif initial est accompli et complet. S'il manque quoi que ce soit, corrige-le immédiatement avec tes outils ; sinon, fournis ta réponse finale définitive."
                    };
                    push_live_log("GOAL", &format!("🎯 [GOAL GATE {}] Vérification d'achèvement...", goal_verifications));
                    messages.push(ChatMessage {
                        role: "user".to_string(),
                        content: gate_msg.to_string(),
                        images: None,
                    });
                    continue;
                }
                final_answer = chat_res.content;
                if !receipt.is_empty() {
                    let receipt_md = receipt.format_markdown();
                    push_live_log("RECEIPT", &receipt.format_compact());
                    final_answer.push_str("\n\n");
                    final_answer.push_str(&receipt_md);
                }
                push_live_log("ANSWER", &format!("✅ Run {} terminé ({} tokens)", run_id, total_tokens));
                self.record_trace(&run_id, step_order, "answer", None, &final_answer);
                on_trace(&run_id, step_order, "answer", None, &final_answer, &active_backend_name);
                break;
            }
            empty_tool_nudges = 0;

            // Exécution des outils demandés (dédupliqués sur le tour)
            let mut seen_calls = std::collections::HashSet::new();
            for call in chat_res.tool_calls {
                if !seen_calls.insert((call.name.clone(), call.arguments.to_string())) {
                    continue;
                }
                let fn_name = &call.name;
                let fn_args = &call.arguments;
                tool_history.push((fn_name.clone(), fn_args.to_string()));

                self.record_trace(&run_id, step_order, "tool_call", Some(fn_name), &fn_args.to_string());
                on_trace(&run_id, step_order, "tool_call", Some(fn_name), &fn_args.to_string(), &active_backend_name);
                step_order += 1;

                push_live_log("TOOL", &format!("⚡ {} {}", fn_name, context_trimmer::truncate_tool_output(&fn_args.to_string(), 220)));
                eprintln!("  ⚡ [OUTIL RUST] {} {:?}", fn_name, fn_args);
                let args_key = fn_args.to_string();
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                std::hash::Hash::hash(&args_key, &mut hasher);
                let args_hash = std::hash::Hasher::finish(&hasher);
                loop_detector.observe(fn_name, args_hash);
                let sig = format!("{}:{}", fn_name, args_key);
                if sig == last_tool_sig {
                    repeat_tool_count += 1;
                } else {
                    last_tool_sig = sig;
                    repeat_tool_count = 1;
                }
                if matches!(fn_name.as_str(), "web_search" | "web_fetch") {
                    consecutive_web_calls += 1;
                    if consecutive_web_calls >= 18 {
                        let err = "Arrêt anti-boucle : 18 recherches web consécutives sans production d'artefact.".to_string();
                        push_live_log("WARN", &err);
                        return Err(err);
                    }
                    if consecutive_web_calls == 12 {
                        messages.push(ChatMessage {
                            role: "user".to_string(),
                            content: "STOP web_search/web_fetch : tu as déjà suffisamment de sources. Produis immédiatement le fichier/livrable demandé dans le dossier de sortie.".to_string(),
                            images: None,
                        });
                    }
                } else {
                    consecutive_web_calls = 0;
                }
                let is_cacheable_read = matches!(fn_name.as_str(), "recall_memory" | "read_file" | "read_symbol" | "read_skill" | "list_skills" | "list_dir" | "list_files" | "grep_search" | "web_fetch" | "symbol_search" | "workspace_map");
                let raw_output = if fn_name == "terminal_exec" {
                    let cmd = fn_args["command"].as_str().unwrap_or("");
                    let timeout = fn_args["timeout_sec"].as_u64().unwrap_or(600);
                    let wait_ms = fn_args["wait_ms"].as_u64().unwrap_or(10_000);
                    match crate::tools::terminal::execute_terminal_with_tasks(
                        cmd,
                        timeout,
                        Some(wait_ms),
                        Some(&task_mgr),
                    ) {
                        Ok(val) => val.to_string(),
                        Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                    }
                } else if fn_name == "manage_task" {
                    let action = fn_args["action"].as_str().unwrap_or("list");
                    let tid = fn_args["task_id"].as_str();
                    task_mgr.manage_task(action, tid).to_string()
                } else if is_cacheable_read {
                    let hit = cache_mutex.lock().ok().and_then(|mut c| c.get(fn_name, &args_key).map(|s| s.to_string()));
                    if let Some(cached) = hit {
                        push_live_log("CACHE", &format!("♻️ HIT {}", fn_name));
                        eprintln!("  ♻️ [TOOL CACHE] HIT {} {}", fn_name, args_key);
                        cached
                    } else {
                        self.dispatch_tool(fn_name, fn_args, &run_id)
                    }
                } else {
                    self.dispatch_tool(fn_name, fn_args, &run_id)
                };
                let sanitized_output = log_sanitizer::sanitize_text(&raw_output);
                let tool_output = context_trimmer::truncate_tool_output(&sanitized_output, 16_000);
                push_live_log("OUTPUT", &format!("← {} : {}", fn_name, context_trimmer::truncate_tool_output(&tool_output, 220)));
                let is_tool_error = raw_output.contains("\"status\":\"error\"") || raw_output.contains("\"status\": \"error\"");
                if is_cacheable_read && !is_tool_error {
                    let path_hint = fn_args["path"].as_str().or_else(|| fn_args["key"].as_str());
                    if let Ok(mut c) = cache_mutex.lock() {
                        c.insert(fn_name, &args_key, tool_output.clone(), path_hint);
                    }
                } else if matches!(fn_name.as_str(), "store_memory" | "create_artifact" | "create_pdf" | "pdf_merge" | "pdf_split" | "pdf_crop" | "pdf_rotate" | "create_svg" | "create_docx" | "create_xlsx" | "create_pptx" | "zip_create" | "zip_extract" | "edit_file" | "write_file" | "schedule_task" | "git_rollback" | "restore_snapshot" | "verify_tests" | "sandbox_exec" | "terminal_exec" | "execute_terminal") {
                    loop_detector.reset_progress();
                    if !is_tool_error {
                        if let Some(p) = fn_args["path"].as_str().or_else(|| fn_args["file_path"].as_str()).or_else(|| fn_args["output"].as_str()) {
                            if matches!(fn_name.as_str(), "edit_file" | "write_file" | "create_artifact" | "create_pdf" | "pdf_merge" | "pdf_split" | "pdf_crop" | "pdf_rotate" | "create_svg" | "create_docx" | "create_xlsx" | "create_pptx") {
                                receipt.record_file(p);
                            }
                        }
                    }
                    if fn_name == "edit_file" && !is_tool_error {
                        unverified_code_edit = true;
                        if let Ok(v) = serde_json::from_str::<Value>(&raw_output) {
                            if let Some(ok) = v["auto_check"]["ok"].as_bool() {
                                let key = fn_args["path"].as_str().unwrap_or("edit").to_string();
                                let diag = v["auto_check"]["diagnostic"].as_str().unwrap_or("").to_string();
                                if ok {
                                    receipt.auto_checks_ok += 1;
                                    if let Some((err_key, err_diag)) = last_error_sig.take() {
                                        if err_key == key {
                                            let mem = MemoryService::new(self.conn);
                                            let _ = mem.store_memory(
                                                &self.project_id,
                                                &format!("fix:{}", key),
                                                &format!("Erreur résolue sur {} : {}", key, err_diag),
                                                "episodic",
                                                Some(&run_id),
                                            );
                                        }
                                    }
                                } else {
                                    receipt.auto_checks_failed += 1;
                                    last_error_sig = Some((key, diag));
                                }
                            }
                        }
                    } else if fn_name == "verify_tests" {
                        if let Ok(v) = serde_json::from_str::<Value>(&raw_output) {
                            let passed = v["passed"].as_bool() == Some(true);
                            let has_integrity_warn = v["integrity_warning"].as_str().is_some();
                            if has_integrity_warn {
                                receipt.integrity_warnings += 1;
                            }
                            if passed && !has_integrity_warn {
                                unverified_code_edit = false;
                                receipt.verify_tests_passed += 1;
                                if let Some((err_key, err_diag)) = last_error_sig.take() {
                                    let mem = MemoryService::new(self.conn);
                                    let _ = mem.store_memory(
                                        &self.project_id,
                                        &format!("test_fix:{}", err_key),
                                        &format!("Tests réparés ({}) après : {}", err_key, err_diag),
                                        "episodic",
                                        Some(&run_id),
                                    );
                                }
                            } else {
                                receipt.verify_tests_failed += 1;
                                let cmd = fn_args["command"].as_str().unwrap_or("tests").to_string();
                                let err_txt = v["stderr"].as_str().unwrap_or("échec tests");
                                last_error_sig = Some((cmd, context_trimmer::truncate_tool_output(err_txt, 300)));
                            }
                        }
                    }
                    if let Some(hint) = fn_args["path"].as_str().or_else(|| fn_args["key"].as_str()) {
                        if let Ok(mut c) = cache_mutex.lock() {
                            c.invalidate_path(hint);
                        }
                    }
                }

                self.record_trace(&run_id, step_order, "tool_output", Some(fn_name), &tool_output);
                on_trace(&run_id, step_order, "tool_output", Some(fn_name), &tool_output, &active_backend_name);
                step_order += 1;

                messages.push(ChatMessage {
                    role: "user".to_string(),
                    content: format_tool_observation(fn_name, fn_args, &tool_output),
                    images: None,
                });
            }

            if repeat_tool_count >= 6 {
                push_live_log("WARN", "🛑 [ANTI-LOOP] Même appel d'outil répété 6 fois de suite, arrêt de sécurité.");
                final_answer = "⚠️ Arrêt de sécurité [ANTI-LOOP] : le modèle répète exactement le même appel d'outil en boucle.".to_string();
                break;
            } else if repeat_tool_count == 4 {
                push_live_log("WARN", "🔁 [ANTI-LOOP] Répétition détectée (4x), rappel envoyé au modèle.");
                messages.push(ChatMessage {
                    role: "user".to_string(),
                    content: "Attention [ANTI-LOOP] : tu viens d'appeler exactement le même outil avec les mêmes arguments 4 fois de suite. Change d'approche ou conclus ta mission.".to_string(),
                    images: None,
                });
            } else if let loop_detector::Verdict::LoopDetected { rule, confidence } = loop_detector.evaluate() {
                push_live_log("WARN", &format!("🔁 [LOOP-DETECTOR] Règle '{}' déclenchée (score {}).", rule, confidence));
                messages.push(ChatMessage {
                    role: "user".to_string(),
                    content: format!("Attention [ANTI-LOOP:{}] : motif répétitif ou cyclique détecté (score {}). Change de stratégie ou conclus.", rule, confidence),
                    images: None,
                });
                loop_detector.reset_progress();
            }
        }

        if final_answer.is_empty() && self.max_steps > 0 {
            let mut synth_msgs = messages.clone();
            synth_msgs.push(ChatMessage {
                role: "user".to_string(),
                content: "Tu as atteint la limite d'étapes. Synthétise immédiatement ta réponse finale complète en français à partir des informations déjà collectées, sans appeler d'outil.".to_string(),
                images: None,
            });
            if let Ok((synth_res, _)) = self.router.chat_completion_with_fallback(&synth_msgs, None, &self.think_effort) {
                if !synth_res.content.trim().is_empty() {
                    final_answer = synth_res.content;
                    total_tokens += synth_res.total_tokens;
                }
            }
            if final_answer.is_empty() {
                final_answer = format!("⚠️ Limite de {} tours atteinte sans réponse finale.", self.max_steps);
            }
        }

        let duration_ms = start.elapsed().as_millis();
        if !crate::llm::client::is_cancelled() {
            self.clear_checkpoint(&run_id);
            if let Some(sug) = react_resilience::suggest_wfl_from_tool_trace(&run_id, &tool_history) {
                let dir = std::path::Path::new(".wf").join("suggestions");
                if std::fs::create_dir_all(&dir).is_ok() {
                    let path = dir.join(format!("{}.wf.yaml", run_id));
                    if std::fs::write(&path, &sug.yaml).is_ok() {
                        let note = format!(
                            "💡 Brouillon WFL proposé ({} x{}) → {}",
                            sug.pattern_summary,
                            sug.repetitions,
                            path.display()
                        );
                        push_live_log("INFO", &note);
                        self.record_trace(&run_id, step_order, "wfl_suggestion", None, &note);
                        on_trace(&run_id, step_order, "wfl_suggestion", None, &note, &active_backend_name);
                    }
                }
            }
        }

        let saved_answer = context_trimmer::truncate_tool_output(&final_answer, 4_000);
        self.conn.execute(
            "UPDATE runs SET status = 'success', completed_at = CURRENT_TIMESTAMP, duration_ms = ?1, total_tokens = ?2, final_answer = ?4 WHERE id = ?3",
            params![duration_ms as i64, total_tokens as i64, run_id, saved_answer],
        ).ok();

        Ok(ReActResult {
            run_id,
            status: "success".to_string(),
            answer: final_answer,
            steps_count: step_order,
            total_tokens,
            duration_ms,
        })
    }

    /// Reprend un run interrompu depuis son dernier checkpoint SQLite (`run_checkpoints`).
    pub fn resume_with_callback<F>(&self, run_id: &str, mut on_trace: F) -> Result<ReActResult, String>
    where
        F: FnMut(&str, usize, &str, Option<&str>, &str, &str),
    {
        self.ensure_checkpoint_table();
        let (prompt, messages_json, mut step_order, mut total_tokens): (String, String, i64, i64) = self
            .conn
            .query_row(
                "SELECT prompt, messages_json, step_order, total_tokens FROM run_checkpoints WHERE run_id = ?1",
                params![run_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .map_err(|_| format!("Aucun checkpoint trouvé pour '{}'", run_id))?;

        let mut messages: Vec<ChatMessage> = serde_json::from_str(&messages_json)
            .map_err(|e| format!("Checkpoint corrompu: {}", e))?;
        messages.push(ChatMessage {
            role: "user".to_string(),
            content: "Reprise après interruption : continue exactement à partir de l'état ci-dessus sans refaire ce qui est déjà validé.".to_string(),
            images: None,
        });

        let start = Instant::now();
        let mut tools = get_primitive_tools_schemas();
        let all_mcp = crate::mcp::client::discover_all_mcp_tools(self.conn);
        for mcp_tool in filter_mcp_tools_for_prompt(&prompt, &all_mcp) {
            tools.push(crate::mcp::client::to_openai_tool_schema(&mcp_tool));
        }

        let mut step_budget_chars = self.router.backends.first()
            .map(|b| self.router.estimate_context_chars(&b.id))
            .unwrap_or(60_000);
        let mut empty_tool_nudges = 0usize;
        let mut goal_verifications = 0usize;
        let unverified_code_edit = false;
        let mut final_answer = String::new();
        let mut step_idx = 0usize;
        crate::llm::client::reset_cancel();

        loop {
            if crate::llm::client::is_cancelled() {
                self.save_checkpoint(run_id, &prompt, &messages, step_order as usize, total_tokens as usize);
                final_answer = "⚠️ Run interrompu (checkpoint mis à jour).".to_string();
                break;
            }
            if self.max_steps > 0 && step_idx >= self.max_steps {
                break;
            }
            step_idx += 1;
            if step_idx % 5 == 0 {
                self.save_checkpoint(run_id, &prompt, &messages, step_order as usize, total_tokens as usize);
            }
            compact_messages(&mut messages, step_budget_chars);
            compact_messages_by_tokens(&mut messages, step_budget_chars);

            let (chat_res, active_backend) = self.router.chat_completion_with_fallback(&messages, Some(&tools), &self.think_effort)?;
            step_budget_chars = self.router.estimate_context_chars(&active_backend);
            total_tokens += chat_res.total_tokens as i64;
            if let Some(ref reasoning) = chat_res.reasoning_content {
                if !reasoning.trim().is_empty() {
                    self.record_trace(run_id, step_order as usize, "thought", None, reasoning);
                    on_trace(run_id, step_order as usize, "thought", None, reasoning, &active_backend);
                    step_order += 1;
                }
            }
            let is_final_answer = chat_res.tool_calls.is_empty()
                && !(empty_tool_nudges < 3 && looks_like_unfinished_thought(&chat_res.content));
            if !chat_res.content.is_empty() {
                if !is_final_answer {
                    self.record_trace(run_id, step_order as usize, "thought", None, &chat_res.content);
                    on_trace(run_id, step_order as usize, "thought", None, &chat_res.content, &active_backend);
                    step_order += 1;
                }
                messages.push(ChatMessage { role: "assistant".to_string(), content: chat_res.content.clone(), images: None });
            }
            if chat_res.tool_calls.is_empty() {
                if empty_tool_nudges < 3 && looks_like_unfinished_thought(&chat_res.content) {
                    empty_tool_nudges += 1;
                    messages.push(ChatMessage { role: "user".to_string(), content: "Continue : appelle immédiatement l'outil suivant.".to_string(), images: None });
                    continue;
                }
                if self.goal_mode && (goal_verifications < 2 || (unverified_code_edit && goal_verifications < 3)) {
                    goal_verifications += 1;
                    let gate_msg = if unverified_code_edit {
                        "GOAL GATE (Stop-Hook Tests) : Tu as modifié du code avec `edit_file` sans validation verte de `verify_tests`. Lance `verify_tests` (ou corrige les erreurs) avant de conclure."
                    } else {
                        "GOAL GATE : Avant de conclure, vérifie factuellement (sur disque ou via tests/outils) que 100 % de l'objectif initial est accompli et complet. S'il manque quoi que ce soit, corrige-le immédiatement avec tes outils ; sinon, fournis ta réponse finale définitive."
                    };
                    push_live_log("GOAL", &format!("🎯 [GOAL GATE {}] Vérification d'achèvement...", goal_verifications));
                    messages.push(ChatMessage {
                        role: "user".to_string(),
                        content: gate_msg.to_string(),
                        images: None,
                    });
                    continue;
                }
                final_answer = chat_res.content;
                self.record_trace(run_id, step_order as usize, "answer", None, &final_answer);
                on_trace(run_id, step_order as usize, "answer", None, &final_answer, &active_backend);
                break;
            }
            empty_tool_nudges = 0;
            let mut seen_calls = std::collections::HashSet::new();
            for call in chat_res.tool_calls {
                if !seen_calls.insert((call.name.clone(), call.arguments.to_string())) {
                    continue;
                }
                let output = self.dispatch_tool(&call.name, &call.arguments, run_id);
                self.record_trace(run_id, step_order as usize, "tool_output", Some(&call.name), &output);
                on_trace(run_id, step_order as usize, "tool_output", Some(&call.name), &output, &active_backend);
                step_order += 1;
                messages.push(ChatMessage { role: "tool".to_string(), content: context_trimmer::truncate_tool_output(&output, 4000), images: None });
            }
        }

        if !crate::llm::client::is_cancelled() {
            self.clear_checkpoint(run_id);
        }
        let duration_ms = start.elapsed().as_millis();
        Ok(ReActResult {
            run_id: run_id.to_string(),
            status: "success".to_string(),
            answer: final_answer,
            steps_count: step_order as usize,
            total_tokens: total_tokens as usize,
            duration_ms,
        })
    }

    pub fn run(&self, prompt: &str) -> Result<ReActResult, String> {
        self.run_with_callback(prompt, |_, _, _, _, _, _| {})
    }

    /// Pipeline Multi-Agents : Architecte (plan) -> Worker (ReAct outils) -> Critique (revue).
    pub fn run_multiagent_with_callback<F>(&self, prompt: &str, mut on_trace: F) -> Result<ReActResult, String>
    where
        F: FnMut(&str, usize, &str, Option<&str>, &str, &str),
    {
        push_live_log("INFO", "🧠 [MULTI-AGENT] Phase 1/3 : Architecte (planification)...");
        let arch_msgs = vec![
            ChatMessage {
                role: "system".to_string(),
                content: "Tu es l'Architecte. Rédige un plan d'action court (4 à 6 étapes numérotées) et les vérifications disque/mémoire obligatoires pour accomplir la mission ci-dessous.".to_string(),
                images: None,
            },
            ChatMessage { role: "user".to_string(), content: prompt.to_string(), images: None },
        ];
        let arch_pref = self.router.provider_id_for_role("architect");
        let plan = match self.router.chat_completion_with_fallback_for(&arch_msgs, None, &self.think_effort, arch_pref) {
            Ok((res, backend)) => {
                on_trace("multiagent", 0, "thought", None, &format!("🧠 [Architecte]\n{}", res.content), &backend);
                push_live_log("THOUGHT", &format!("🧠 [Architecte] {}", context_trimmer::truncate_tool_output(&res.content, 240)));
                res.content
            }
            Err(_) => String::new(),
        };

        let worker_prompt = if plan.is_empty() {
            prompt.to_string()
        } else {
            format!("{}\n\n--- PLAN DE L'ARCHITECTE ---\n{}", prompt, plan)
        };

        push_live_log("INFO", "⚙️ [MULTI-AGENT] Phase 2/3 : Worker (exécution)...");
        let worker_pref = self
            .preferred_provider_id
            .clone()
            .or_else(|| self.router.provider_id_for_role("worker").map(|s| s.to_string()));
        let worker_engine = ReActEngine {
            conn: self.conn,
            router: self.router,
            project_id: self.project_id.clone(),
            max_steps: self.max_steps,
            think_effort: self.think_effort.clone(),
            output_dir: self.output_dir.clone(),
            paranoid_mode: self.paranoid_mode,
            goal_mode: self.goal_mode,
            preferred_provider_id: worker_pref.clone(),
            max_context_chars: self.max_context_chars,
        };
        let mut result = worker_engine.run_with_callback(&worker_prompt, &mut on_trace)?;

        if crate::llm::client::is_cancelled() {
            return Ok(result);
        }

        push_live_log("INFO", "🔍 [MULTI-AGENT] Phase 3/3 : Critique (revue finale)...");
        let critic_msgs = vec![
            ChatMessage {
                role: "system".to_string(),
                content: "Tu es le Critique qualité. Vérifie si la réponse du Worker répond à TOUTES les exigences de la consigne. Réponds par 'VALIDÉ' suivi d'un court verdict, ou par 'INCOMPLET:' suivi des points exacts manquants.".to_string(),
                images: None,
            },
            ChatMessage {
                role: "user".to_string(),
                content: format!("Consigne:\n{}\n\nRéponse du Worker:\n{}", prompt, result.answer),
                images: None,
            },
        ];
        let critic_pref = self
            .router
            .provider_id_for_role("critic")
            .or_else(|| self.router.provider_id_for_role("architect"));
        if let Ok((crit, backend)) = self.router.chat_completion_with_fallback_for(&critic_msgs, None, &self.think_effort, critic_pref) {
            on_trace(&result.run_id, result.steps_count + 1, "thought", None, &format!("🔍 [Critique]\n{}", crit.content), &backend);
            push_live_log("THOUGHT", &format!("🔍 [Critique] {}", context_trimmer::truncate_tool_output(&crit.content, 240)));
            result.total_tokens += crit.total_tokens;
            if crit.content.to_uppercase().contains("INCOMPLET:") {
                push_live_log("WARN", "🔧 [MULTI-AGENT] Critique INCOMPLET, passe de correction Worker...");
                let fix_engine = ReActEngine {
                    conn: self.conn,
                    router: self.router,
                    project_id: self.project_id.clone(),
                    max_steps: 6,
                    think_effort: self.think_effort.clone(),
                    output_dir: self.output_dir.clone(),
                    paranoid_mode: self.paranoid_mode,
                    goal_mode: self.goal_mode,
                    preferred_provider_id: self.preferred_provider_id.clone(),
                    max_context_chars: self.max_context_chars,
                };
                let fix_prompt = format!("{}\n\n--- RETOUR CRITIQUE À CORRIGER ---\n{}", prompt, crit.content);
                if let Ok(fix_res) = fix_engine.run_with_callback(&fix_prompt, &mut on_trace) {
                    result.answer = fix_res.answer;
                    result.total_tokens += fix_res.total_tokens;
                    result.steps_count += fix_res.steps_count;
                }
            }
        }
        Ok(result)
    }
}

/// Filtre les outils MCP selon l'intention du prompt via `react_resilience`.
fn filter_mcp_tools_for_prompt(
    prompt: &str,
    tools: &[crate::mcp::client::McpToolInfo],
) -> Vec<crate::mcp::client::McpToolInfo> {
    match react_resilience::decide_mcp_servers_for_prompt(prompt, tools.len()) {
        react_resilience::McpFilterDecision::All => tools.to_vec(),
        react_resilience::McpFilterDecision::None => Vec::new(),
        react_resilience::McpFilterDecision::AllowServers(servers) => tools
            .iter()
            .filter(|t| servers.iter().any(|s| *s == t.server_name))
            .cloned()
            .collect(),
    }
}

fn to_resilience_msgs(messages: &[ChatMessage]) -> Vec<react_resilience::CompactionMessage> {
    messages
        .iter()
        .map(|m| react_resilience::CompactionMessage {
            role: m.role.clone(),
            content: m.content.clone(),
            has_images: m.images.is_some(),
        })
        .collect()
}

fn apply_resilience_msgs(messages: &mut Vec<ChatMessage>, compacted: Vec<react_resilience::CompactionMessage>) {
    if compacted.len() == messages.len()
        && compacted.iter().zip(messages.iter()).all(|(a, b)| a.role == b.role && a.content == b.content)
    {
        return;
    }
    *messages = compacted
        .into_iter()
        .map(|m| ChatMessage {
            role: m.role,
            content: m.content,
            images: None,
        })
        .collect();
}

/// Compacte l'historique `messages` avec Rolling Working Memory via `react_resilience`.
fn compact_messages(messages: &mut Vec<ChatMessage>, soft_limit: usize) {
    let mut tmp = to_resilience_msgs(messages);
    react_resilience::compact_with_rolling_memory(&mut tmp, soft_limit);
    apply_resilience_msgs(messages, tmp);
}

/// Filet de sécurité par budget de tokens (`react_resilience` + `token-compactor`).
fn compact_messages_by_tokens(messages: &mut Vec<ChatMessage>, max_chars: usize) {
    let mut tmp = to_resilience_msgs(messages);
    react_resilience::compact_by_tokens(&mut tmp, max_chars);
    apply_resilience_msgs(messages, tmp);
}

/// Détecte si une réponse texte sans `tool_calls` ressemble à une annonce intermédiaire.
fn looks_like_unfinished_thought(content: &str) -> bool {
    react_resilience::looks_like_unfinished_thought(content)
}

/// Capture dynamiquement l'environnement système réel (OS, version, architecture,
/// shell d'exécution de `terminal_exec`, runtimes disponibles et répertoire courant).
/// Les sondes lentes (version OS, runtimes) sont mises en cache via `OnceLock`.
pub fn detect_runtime_environment() -> String {
    static STATIC_ENV: OnceLock<String> = OnceLock::new();
    let base = STATIC_ENV.get_or_init(|| {
        let os = std::env::consts::OS;
        let arch = std::env::consts::ARCH;

        let os_version = if cfg!(target_os = "windows") {
            let mut c = std::process::Command::new("cmd");
            c.args(["/C", "ver"]);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                c.creation_flags(0x0800_0000);
            }
            c.output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Windows".to_string())
        } else {
            std::process::Command::new("uname")
                .args(["-sr"])
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| os.to_string())
        };

        let shell = if cfg!(target_os = "windows") {
            "PowerShell (séparateur ';' ; commandes PowerShell/Windows natives)"
        } else {
            "sh/bash (POSIX)"
        };

        let mut runtimes = Vec::new();
        for (bin, arg, label) in [
            ("python", "--version", "Python"),
            ("cargo", "--version", "Cargo"),
            ("git", "--version", "Git"),
        ] {
            let mut c = std::process::Command::new(bin);
            c.arg(arg);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                c.creation_flags(0x0800_0000);
            }
            if let Ok(out) = c.output() {
                if out.status.success() {
                    let ver = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    let first_line = ver.lines().next().unwrap_or(label).trim();
                    runtimes.push(first_line.to_string());
                }
            }
        }
        let rt_str = if runtimes.is_empty() {
            "aucun détecté".to_string()
        } else {
            runtimes.join(", ")
        };

        format!(
            "OS={} ({}, {}), Shell={}, Runtimes=[{}]",
            os, arch, os_version, shell, rt_str
        )
    });

    let cwd = std::env::current_dir()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| ".".to_string());
    format!("{}, CWD={}", base, cwd)
}

fn call_kb_mcp_tool(raw_name: &str, args: &Value) -> String {
    let kb_exe = crate::tools::resolve_kb_exe_path();
    let kb_db = crate::tools::resolve_kb_db_path();
    let cfg = crate::mcp::client::McpServerConfig {
        name: "bcpe".to_string(),
        command: kb_exe.to_string_lossy().to_string(),
        args: vec![
            "serve".to_string(),
            "--db".to_string(),
            kb_db.to_string_lossy().to_string(),
        ],
    };
    match crate::mcp::client::McpStdioClient::spawn(&cfg) {
        Ok(mut client) => match client.call_tool(raw_name, args) {
            Ok(res) => res.to_string(),
            Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
        },
        Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_runtime_environment_captures_real_host_info() {
        let env = detect_runtime_environment();
        assert!(env.contains(&format!("OS={}", std::env::consts::OS)));
        assert!(env.contains("Shell="));
        assert!(env.contains("CWD="));
    }

    #[test]
    fn unfinished_thought_detected_for_mid_run_announcements() {
        assert!(looks_like_unfinished_thought(
            "L'environnement d'exécution est PowerShell lui-même. Je vais utiliser le séparateur PowerShell `;`."
        ));
        assert!(looks_like_unfinished_thought("Let me run the script:"));
        assert!(looks_like_unfinished_thought(
            "Le serveur est cohérent : il rejette un kind non admis. Je relance avec un kind valide."
        ));
        assert!(looks_like_unfinished_thought(
            "Simulation réussie (3 transferts simulés). Je scelle maintenant le workflow."
        ));
        assert!(!looks_like_unfinished_thought(
            "Mission terminée : 33 fiches HTML générées dans D:\\Projet\\Hernest\\projects_test\\models_g_html\\index.html."
        ));
    }

    #[test]
    fn compact_messages_preserves_head_and_tail_over_limit() {
        let mut msgs: Vec<ChatMessage> = (0..30)
            .map(|i| ChatMessage {
                role: if i == 0 { "system" } else { "user" }.to_string(),
                content: "x".repeat(3_000),
                images: None,
            })
            .collect();
        compact_messages(&mut msgs, 60_000);
        // 2 head + 1 marker + 16 tail = 19
        assert_eq!(msgs.len(), 19);
        assert!(msgs[2].content.contains("ROLLING WORKING MEMORY"));
    }

    #[test]
    fn filter_mcp_tools_targets_relevant_server_or_broad_prompts() {
        use crate::mcp::client::McpToolInfo;
        let mut tools = Vec::new();
        for i in 0..5 {
            tools.push(McpToolInfo {
                server_name: "wfl".into(),
                raw_name: format!("wfl_{}", i),
                full_name: format!("mcp__wfl__wfl_{}", i),
                description: String::new(),
                input_schema: serde_json::json!({}),
            });
            tools.push(McpToolInfo {
                server_name: "bcpe".into(),
                raw_name: format!("kb_{}", i),
                full_name: format!("mcp__bcpe__kb_{}", i),
                description: String::new(),
                input_schema: serde_json::json!({}),
            });
        }
        let wf_only = filter_mcp_tools_for_prompt("Crée un workflow YAML", &tools);
        assert_eq!(wf_only.len(), 5);
        assert!(wf_only.iter().all(|t| t.server_name == "wfl"));

        let broad = filter_mcp_tools_for_prompt("Fais une auto-évaluation", &tools);
        assert_eq!(broad.len(), 10);

        let none = filter_mcp_tools_for_prompt("Calcule 2+2", &tools);
        assert!(none.is_empty());
    }

    #[test]
    fn checkpoint_roundtrip_saves_and_clears_in_sqlite() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        let router = LLMRouter { backends: vec![] };
        let engine = ReActEngine::new(&conn, &router, "proj");
        let msgs = vec![ChatMessage {
            role: "user".into(),
            content: "hello".into(),
            images: None,
        }];
        engine.save_checkpoint("run_chk_1", "hello", &msgs, 4, 120);
        let cnt: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM run_checkpoints WHERE run_id = 'run_chk_1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(cnt, 1);
        engine.clear_checkpoint("run_chk_1");
        let cnt_after: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM run_checkpoints WHERE run_id = 'run_chk_1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(cnt_after, 0);
    }

    #[test]
    fn push_live_log_redacts_secrets() {
        push_live_log("INFO", "Authorization: Bearer secret_jwt_token_12345678 sk-proj-abcdef1234567890");
        let logs = get_live_logs(0);
        let last = logs.last().expect("expected a live log entry");
        assert!(!last.message.contains("secret_jwt_token_12345678"));
        assert!(!last.message.contains("sk-proj-abcdef1234567890"));
        assert!(last.message.contains("[REDACTED:BEARER_TOKEN]"));
        assert!(last.message.contains("[REDACTED:API_KEY]"));
    }

    #[test]
    fn symbol_search_tool_finds_earnest_symbols_with_snippet() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        let router = LLMRouter::from_db(&conn);
        let engine = ReActEngine {
            conn: &conn,
            router: &router,
            project_id: "test".to_string(),
            max_steps: 2,
            think_effort: "low".to_string(),
            output_dir: None,
            paranoid_mode: false,
            goal_mode: false,
            preferred_provider_id: None,
            max_context_chars: None,
        };
        let args = serde_json::json!({
            "query": "SymbolIndex",
            "path": "../crates/symbol-index",
            "limit": 3,
            "include_snippet": true
        });
        let raw = engine.dispatch_tool("symbol_search", &args, "run_test");
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed["status"], "ok");
        let matches = parsed["matches"].as_array().unwrap();
        assert!(!matches.is_empty());
        assert_eq!(matches[0]["name"], "SymbolIndex");
        assert!(matches[0]["snippet"].as_str().unwrap().contains("SymbolIndex"));
    }

    #[test]
    fn workspace_map_tool_returns_compact_map() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        let router = LLMRouter::from_db(&conn);
        let engine = ReActEngine {
            conn: &conn,
            router: &router,
            project_id: "test".to_string(),
            max_steps: 2,
            think_effort: "low".to_string(),
            output_dir: None,
            paranoid_mode: false,
            goal_mode: false,
            preferred_provider_id: None,
            max_context_chars: None,
        };
        let args = serde_json::json!({
            "path": "../crates/symbol-index",
            "max_files": 5,
            "max_symbols_per_file": 4
        });
        let raw = engine.dispatch_tool("workspace_map", &args, "run_test");
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed["status"], "ok");
        let map = parsed["map"].as_str().unwrap();
        assert!(map.contains("src/indexer.rs:"));
        assert!(map.contains("struct SymbolIndex("));
    }

    #[test]
    fn format_tool_observation_preserves_tool_args_without_imitation() {
        let args = serde_json::json!({
            "path": "src/main.rs",
            "target": "old_fn()",
            "replacement": "new_fn()"
        });
        let obs = super::format_tool_observation("edit_file", &args, "{\"status\":\"ok\"}");
        assert!(obs.contains("Résultat de l'outil 'edit_file'"));
        assert!(obs.contains("src/main.rs"));
        assert!(obs.contains("new_fn()"));
        assert!(!obs.contains("[Appel outil:"));
    }

    #[test]
    fn create_pdf_and_create_svg_dispatch_and_paranoid_block() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        let router = LLMRouter::from_db(&conn);
        let tmp = std::env::temp_dir().join(format!("earnest_doc_tools_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let engine = ReActEngine {
            conn: &conn,
            router: &router,
            project_id: "test".to_string(),
            max_steps: 2,
            think_effort: "low".to_string(),
            output_dir: Some(tmp.display().to_string()),
            paranoid_mode: false,
            goal_mode: false,
            preferred_provider_id: None,
            max_context_chars: None,
        };

        let pdf_raw = engine.dispatch_tool(
            "create_pdf",
            &serde_json::json!({
                "path": "test.pdf",
                "title": "Test PDF",
                "sections": [{ "heading": "S1", "paragraphs": ["Contenu test"] }]
            }),
            "run_test",
        );
        let pdf_res: serde_json::Value = serde_json::from_str(&pdf_raw).unwrap();
        assert_eq!(pdf_res["status"], "ok");
        let pdf_bytes = std::fs::read(tmp.join("test.pdf")).unwrap();
        assert!(pdf_bytes.starts_with(b"%PDF-1.4"));

        let svg_raw = engine.dispatch_tool(
            "create_svg",
            &serde_json::json!({
                "path": "chart.svg",
                "kind": "bar",
                "title": "Ventes",
                "items": [{ "label": "A", "value": 10 }, { "label": "B", "value": 25 }]
            }),
            "run_test",
        );
        let svg_res: serde_json::Value = serde_json::from_str(&svg_raw).unwrap();
        assert_eq!(svg_res["status"], "ok");
        let svg_txt = std::fs::read_to_string(tmp.join("chart.svg")).unwrap();
        assert!(svg_txt.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\""));

        let paranoid = ReActEngine { paranoid_mode: true, ..engine };
        let blk_pdf: serde_json::Value =
            serde_json::from_str(&paranoid.dispatch_tool("create_pdf", &serde_json::json!({}), "run_test")).unwrap();
        let blk_svg: serde_json::Value =
            serde_json::from_str(&paranoid.dispatch_tool("create_svg", &serde_json::json!({}), "run_test")).unwrap();
        assert_eq!(blk_pdf["status"], "blocked");
        assert_eq!(blk_svg["status"], "blocked");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn pdf_merge_split_crop_dispatch_and_paranoid_block() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        let router = LLMRouter::from_db(&conn);
        let tmp = std::env::temp_dir().join(format!("earnest_pdf_ops_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let engine = ReActEngine {
            conn: &conn,
            router: &router,
            project_id: "test".to_string(),
            max_steps: 2,
            think_effort: "low".to_string(),
            output_dir: Some(tmp.display().to_string()),
            paranoid_mode: false,
            goal_mode: false,
            preferred_provider_id: None,
            max_context_chars: None,
        };

        let a = tmp.join("a.pdf");
        let b = tmp.join("b.pdf");
        earnest_pdf::create_pdf(
            &a,
            &earnest_pdf::PdfSpec {
                title: "Doc A".to_string(),
                subtitle: None,
                author: None,
                sections: vec![earnest_pdf::PdfSection {
                    heading: None,
                    level: 1,
                    paragraphs: vec!["Alpha".to_string()],
                    bullets: vec![],
                    table: None,
                }],
            },
        )
        .unwrap();
        earnest_pdf::create_pdf(
            &b,
            &earnest_pdf::PdfSpec {
                title: "Doc B".to_string(),
                subtitle: None,
                author: None,
                sections: vec![earnest_pdf::PdfSection {
                    heading: None,
                    level: 1,
                    paragraphs: vec!["Bravo".to_string()],
                    bullets: vec![],
                    table: None,
                }],
            },
        )
        .unwrap();

        let merged = tmp.join("merged.pdf");
        let m_res: serde_json::Value = serde_json::from_str(&engine.dispatch_tool(
            "pdf_merge",
            &serde_json::json!({ "inputs": [a, b], "output": merged }),
            "run_test",
        ))
        .unwrap();
        assert_eq!(m_res["status"], "ok");
        assert_eq!(m_res["pages"], 2);

        let split = tmp.join("split.pdf");
        let s_res: serde_json::Value = serde_json::from_str(&engine.dispatch_tool(
            "pdf_split",
            &serde_json::json!({ "input": merged, "page_spec": "2", "output": split }),
            "run_test",
        ))
        .unwrap();
        assert_eq!(s_res["status"], "ok");
        assert_eq!(s_res["pages"], 1);

        let cropped = tmp.join("cropped.pdf");
        let c_res: serde_json::Value = serde_json::from_str(&engine.dispatch_tool(
            "pdf_crop",
            &serde_json::json!({
                "input": merged,
                "x0": 30.0,
                "y0": 40.0,
                "x1": 520.0,
                "y1": 780.0,
                "page_spec": "1",
                "output": cropped
            }),
            "run_test",
        ))
        .unwrap();
        assert_eq!(c_res["status"], "ok");
        assert_eq!(c_res["pages"], 2);

        let rotated = tmp.join("rotated.pdf");
        let r_res: serde_json::Value = serde_json::from_str(&engine.dispatch_tool(
            "pdf_rotate",
            &serde_json::json!({ "input": merged, "degrees": 90, "page_spec": "1", "output": rotated }),
            "run_test",
        ))
        .unwrap();
        assert_eq!(r_res["status"], "ok", "pdf_rotate doit dispatcher : {r_res}");
        assert_eq!(r_res["pages"], 2);
        assert_eq!(r_res["degrees"], 90);
        let rot_bytes = std::fs::read(&rotated).unwrap();
        let rot_text = String::from_utf8_lossy(&rot_bytes);
        assert!(rot_text.contains("/Rotate 90"), "/Rotate 90 attendu dans le PDF pivote");

        let bad_deg: serde_json::Value = serde_json::from_str(&engine.dispatch_tool(
            "pdf_rotate",
            &serde_json::json!({ "input": merged, "degrees": 45, "output": tmp.join("rot_bad.pdf") }),
            "run_test",
        ))
        .unwrap();
        assert_eq!(bad_deg["status"], "error", "un angle de 45 degres doit etre rejete");

        let paranoid = ReActEngine { paranoid_mode: true, ..engine };
        for tool in ["pdf_merge", "pdf_split", "pdf_crop", "pdf_rotate"] {
            let blk: serde_json::Value = serde_json::from_str(&paranoid.dispatch_tool(tool, &serde_json::json!({}), "run_test")).unwrap();
            assert_eq!(blk["status"], "blocked", "{tool} doit etre bloque en paranoid_mode");
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn post_edit_check_and_new_harness_tools_work() {
        let tmp = std::env::temp_dir().join(format!("earnest_harness_tools_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let bad_json = tmp.join("bad.json");
        std::fs::write(&bad_json, "{ \"a\": 1, }").unwrap();
        let chk_json = super::post_edit_check(&bad_json.display().to_string()).unwrap();
        assert_eq!(chk_json["ok"], false);

        let good_js = tmp.join("ok.js");
        std::fs::write(&good_js, "export function add(a, b) { return a + b; }\n").unwrap();
        let chk_js = super::post_edit_check(&good_js.display().to_string()).unwrap();
        assert_eq!(chk_js["ok"], true);

        let bad_esm_js = tmp.join("bad_esm.js");
        std::fs::write(&bad_esm_js, "export function sum(a, b) { return a + ; }\n").unwrap();
        let chk_bad_esm = super::post_edit_check(&bad_esm_js.display().to_string()).unwrap();
        assert_eq!(chk_bad_esm["ok"], false);

        let conn = rusqlite::Connection::open_in_memory().unwrap();
        let router = LLMRouter::from_db(&conn);
        let engine = ReActEngine {
            conn: &conn,
            router: &router,
            project_id: "test".to_string(),
            max_steps: 2,
            think_effort: "low".to_string(),
            output_dir: None,
            paranoid_mode: false,
            goal_mode: false,
            preferred_provider_id: None,
            max_context_chars: None,
        };

        let sym_raw = engine.dispatch_tool(
            "read_symbol",
            &serde_json::json!({ "symbol": "SymbolIndex", "path": "../crates/symbol-index", "after": 10 }),
            "run_test",
        );
        let sym_res: serde_json::Value = serde_json::from_str(&sym_raw).unwrap();
        assert_eq!(sym_res["status"], "ok");
        assert!(sym_res["content"].as_str().unwrap().contains("SymbolIndex"));

        let ver_raw = engine.dispatch_tool(
            "verify_tests",
            &serde_json::json!({ "command": "echo tests_ok", "workdir": tmp.display().to_string() }),
            "run_test",
        );
        let ver_res: serde_json::Value = serde_json::from_str(&ver_raw).unwrap();
        assert_eq!(ver_res["status"], "ok");
        assert_eq!(ver_res["passed"], true);

        // Test snapshot & restore sur un fichier non suivi par Git
        let snap_file = tmp.join("scratch_note.txt");
        std::fs::write(&snap_file, "version_1").unwrap();
        let edit_raw = engine.dispatch_tool(
            "edit_file",
            &serde_json::json!({
                "path": snap_file.display().to_string(),
                "target": "version_1",
                "replacement": "version_2"
            }),
            "run_test",
        );
        let edit_res: serde_json::Value = serde_json::from_str(&edit_raw).unwrap();
        assert_eq!(edit_res["status"], "ok");
        assert_eq!(std::fs::read_to_string(&snap_file).unwrap(), "version_2");

        let rest_raw = engine.dispatch_tool(
            "restore_snapshot",
            &serde_json::json!({ "path": snap_file.display().to_string() }),
            "run_test",
        );
        let rest_res: serde_json::Value = serde_json::from_str(&rest_raw).unwrap();
        assert_eq!(rest_res["status"], "ok");
        assert_eq!(std::fs::read_to_string(&snap_file).unwrap(), "version_1");

        // Test diff_integrity_guard sur un diff affaiblissant des assertions
        let suspicious = "+++ b/tests/foo_test.rs\n-    assert_eq!(a, b);\n+#[ignore]\n";
        assert!(super::inspect_test_diff_for_weakening(suspicious).is_some());
        let clean = "+++ b/src/lib.rs\n+    let x = 1;\n";
        assert!(super::inspect_test_diff_for_weakening(clean).is_none());

        let _ = std::fs::remove_dir_all(&tmp);
    }
}

fn format_tool_observation(fn_name: &str, fn_args: &Value, tool_output: &str) -> String {
    let args_preview = context_trimmer::truncate_tool_output(&fn_args.to_string(), 1_200);
    format!(
        "Résultat de l'outil '{}' (arguments soumis: {}) : {}",
        fn_name, args_preview, tool_output
    )
}

fn json_str_array(val: &Value) -> Vec<String> {
    val.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn svg_fontdb() -> &'static std::sync::Arc<resvg::usvg::fontdb::Database> {
    static DB: std::sync::OnceLock<std::sync::Arc<resvg::usvg::fontdb::Database>> = std::sync::OnceLock::new();
    DB.get_or_init(|| {
        let mut db = resvg::usvg::fontdb::Database::new();
        db.load_system_fonts();
        std::sync::Arc::new(db)
    })
}

fn is_svg_payload(path: &std::path::Path, bytes: &[u8]) -> bool {
    if path.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("svg")).unwrap_or(false) {
        return true;
    }
    let head = std::str::from_utf8(&bytes[..bytes.len().min(256)]).unwrap_or("");
    let t = head.trim_start();
    t.starts_with("<svg") || (t.starts_with("<?xml") && t.contains("<svg"))
}

fn svg_to_png_bytes(svg: &[u8]) -> Result<Vec<u8>, String> {
    let mut opt = resvg::usvg::Options::default();
    opt.fontdb = std::sync::Arc::clone(svg_fontdb());
    let tree = resvg::usvg::Tree::from_data(svg, &opt)
        .map_err(|e| format!("Parsing SVG impossible : {}", e))?;
    let size = tree.size();
    let scale = 2.0f32;
    let w = (size.width() * scale).ceil().max(1.0) as u32;
    let h = (size.height() * scale).ceil().max(1.0) as u32;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h)
        .ok_or_else(|| "Allocation Pixmap SVG impossible".to_string())?;
    pixmap.fill(resvg::tiny_skia::Color::WHITE);
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    pixmap
        .encode_png()
        .map_err(|e| format!("Encodage PNG depuis SVG impossible : {}", e))
}

fn prepare_docx_images(
    images: &mut [earnest_office::DocxImage],
    out_parent: &std::path::Path,
    output_dir: Option<&str>,
) -> Result<(), String> {
    for img in images {
        let resolved = resolve_doc_image_path(&img.path, out_parent, output_dir);
        let bytes = std::fs::read(&resolved)
            .map_err(|e| format!("Lecture image '{}' impossible : {}", resolved.display(), e))?;
        if is_svg_payload(&resolved, &bytes) {
            img.bytes = Some(svg_to_png_bytes(&bytes)?);
        } else {
            img.path = resolved.display().to_string();
        }
    }
    Ok(())
}

fn resolve_doc_image_path(
    raw: &str,
    out_parent: &std::path::Path,
    output_dir: Option<&str>,
) -> std::path::PathBuf {
    let p = std::path::Path::new(raw);
    if p.is_absolute() {
        return p.to_path_buf();
    }
    let cand1 = out_parent.join(p);
    if cand1.exists() {
        return cand1;
    }
    let cand2 = ReActEngine::resolve_output_dir(output_dir).join(p);
    if cand2.exists() {
        return cand2;
    }
    cand1
}

fn png_paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = i32::from(a) + i32::from(b) - i32::from(c);
    let pa = (p - i32::from(a)).abs();
    let pb = (p - i32::from(b)).abs();
    let pc = (p - i32::from(c)).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

fn png_to_ergb(png: &[u8]) -> Result<Vec<u8>, String> {
    use std::io::{Read, Write};
    if png.len() < 33 || &png[0..8] != b"\x89PNG\r\n\x1a\n" {
        return Err("Signature PNG invalide".to_string());
    }
    let mut i = 8usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut bit_depth = 0u8;
    let mut color_type = 0u8;
    let mut palette: Vec<[u8; 3]> = Vec::new();
    let mut idat = Vec::new();
    while i + 12 <= png.len() {
        let len = u32::from_be_bytes([png[i], png[i + 1], png[i + 2], png[i + 3]]) as usize;
        let kind = &png[i + 4..i + 8];
        if i + 12 + len > png.len() {
            break;
        }
        let payload = &png[i + 8..i + 8 + len];
        match kind {
            b"IHDR" if len >= 13 => {
                width = u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]);
                height = u32::from_be_bytes([payload[4], payload[5], payload[6], payload[7]]);
                bit_depth = payload[8];
                color_type = payload[9];
                if payload[12] != 0 {
                    return Err("PNG entrelacé (Adam7) non supporté".to_string());
                }
            }
            b"PLTE" => {
                for chunk in payload.chunks_exact(3) {
                    palette.push([chunk[0], chunk[1], chunk[2]]);
                }
            }
            b"IDAT" => idat.extend_from_slice(payload),
            b"IEND" => break,
            _ => {}
        }
        i += 12 + len;
    }
    if width == 0 || height == 0 || bit_depth != 8 {
        return Err("PNG 8-bit requis pour embarquement PDF".to_string());
    }
    let bpp: usize = match color_type {
        0 => 1,
        2 => 3,
        3 => 1,
        4 => 2,
        6 => 4,
        _ => return Err(format!("Type couleur PNG {} non supporté", color_type)),
    };
    let mut dec = flate2::read::ZlibDecoder::new(&idat[..]);
    let mut raw = Vec::new();
    dec.read_to_end(&mut raw)
        .map_err(|e| format!("Décompression PNG IDAT impossible : {}", e))?;

    let stride = (width as usize) * bpp;
    let expected = (height as usize) * (stride + 1);
    if raw.len() < expected {
        return Err("Données PNG tronquées".to_string());
    }
    let mut prev = vec![0u8; stride];
    let mut curr = vec![0u8; stride];
    let mut rgb = Vec::with_capacity((width as usize) * (height as usize) * 3);
    for y in 0..(height as usize) {
        let row_start = y * (stride + 1);
        let ftype = raw[row_start];
        let src = &raw[row_start + 1..row_start + 1 + stride];
        for x in 0..stride {
            let a = if x >= bpp { curr[x - bpp] } else { 0 };
            let b = prev[x];
            let c = if x >= bpp { prev[x - bpp] } else { 0 };
            curr[x] = match ftype {
                0 => src[x],
                1 => src[x].wrapping_add(a),
                2 => src[x].wrapping_add(b),
                3 => src[x].wrapping_add(((u16::from(a) + u16::from(b)) / 2) as u8),
                4 => src[x].wrapping_add(png_paeth(a, b, c)),
                _ => return Err(format!("Filtre PNG inconnu : {}", ftype)),
            };
        }
        match color_type {
            0 => {
                for &g in &curr {
                    rgb.extend_from_slice(&[g, g, g]);
                }
            }
            2 => rgb.extend_from_slice(&curr),
            3 => {
                for &idx in &curr {
                    let c = palette.get(idx as usize).copied().unwrap_or([0, 0, 0]);
                    rgb.extend_from_slice(&c);
                }
            }
            4 => {
                for px in curr.chunks_exact(2) {
                    let a = u16::from(px[1]);
                    let g = ((u16::from(px[0]) * a + 255 * (255 - a)) / 255) as u8;
                    rgb.extend_from_slice(&[g, g, g]);
                }
            }
            6 => {
                for px in curr.chunks_exact(4) {
                    let a = u16::from(px[3]);
                    let r = ((u16::from(px[0]) * a + 255 * (255 - a)) / 255) as u8;
                    let g = ((u16::from(px[1]) * a + 255 * (255 - a)) / 255) as u8;
                    let b = ((u16::from(px[2]) * a + 255 * (255 - a)) / 255) as u8;
                    rgb.extend_from_slice(&[r, g, b]);
                }
            }
            _ => {}
        }
        std::mem::swap(&mut prev, &mut curr);
    }

    let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(&rgb).map_err(|e| e.to_string())?;
    let zlib_rgb = enc.finish().map_err(|e| e.to_string())?;
    let mut out = Vec::with_capacity(12 + zlib_rgb.len());
    out.extend_from_slice(b"ERGB");
    out.extend_from_slice(&width.to_be_bytes());
    out.extend_from_slice(&height.to_be_bytes());
    out.extend_from_slice(&zlib_rgb);
    Ok(out)
}

fn push_pdf_image_items(
    arr: Option<&Vec<Value>>,
    out: &mut Vec<earnest_pdf::PdfImage>,
    out_parent: &std::path::Path,
    output_dir: Option<&str>,
) -> Result<(), String> {
    let Some(items) = arr else {
        return Ok(());
    };
    for item in items {
        let Some(raw_path) = item["path"].as_str().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let resolved = resolve_doc_image_path(raw_path, out_parent, output_dir);
        let bytes = std::fs::read(&resolved)
            .map_err(|e| format!("Lecture image '{}' impossible : {}", resolved.display(), e))?;
        let data = if is_svg_payload(&resolved, &bytes) {
            let png = svg_to_png_bytes(&bytes)?;
            png_to_ergb(&png)?
        } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            png_to_ergb(&bytes)?
        } else if bytes.starts_with(&[0xFF, 0xD8]) {
            bytes
        } else {
            return Err(format!("Format image non supporté pour PDF (PNG/JPEG/SVG requis) : '{}'", resolved.display()));
        };
        out.push(earnest_pdf::PdfImage {
            data,
            caption: item["caption"].as_str().map(str::to_string),
            max_width_pt: item["max_width_pt"].as_f64().map(|v| v as f32),
        });
    }
    Ok(())
}

fn parse_pdf_images(
    args: &Value,
    out_parent: &std::path::Path,
    output_dir: Option<&str>,
) -> Result<Vec<earnest_pdf::PdfImage>, String> {
    let mut out = Vec::new();
    if let Some(secs) = args["sections"].as_array() {
        for s in secs {
            push_pdf_image_items(s["images"].as_array(), &mut out, out_parent, output_dir)?;
        }
    }
    push_pdf_image_items(args["images"].as_array(), &mut out, out_parent, output_dir)?;
    Ok(out)
}

fn parse_pdf_spec(args: &Value) -> Result<earnest_pdf::PdfSpec, String> {
    let title = args["title"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "champ 'title' requis".to_string())?
        .to_string();
    let subtitle = args["subtitle"].as_str().map(str::to_string);
    let author = args["author"].as_str().map(str::to_string);
    let mut sections = Vec::new();
    if let Some(arr) = args["sections"].as_array() {
        for s in arr {
            let heading = s["heading"].as_str().map(str::to_string);
            let level = s["level"].as_u64().unwrap_or(1).min(3) as u8;
            let paragraphs = json_str_array(&s["paragraphs"]);
            let bullets = json_str_array(&s["bullets"]);
            let table = s.get("table").filter(|t| t.is_object()).map(|t| {
                let headers = json_str_array(&t["headers"]);
                let rows = t["rows"]
                    .as_array()
                    .map(|r| r.iter().map(json_str_array).collect())
                    .unwrap_or_default();
                earnest_pdf::PdfTable { headers, rows }
            });
            sections.push(earnest_pdf::PdfSection {
                heading,
                level,
                paragraphs,
                bullets,
                table,
            });
        }
    }
    Ok(earnest_pdf::PdfSpec {
        title,
        subtitle,
        author,
        sections,
    })
}

fn json_f64_array(val: &Value) -> Vec<f64> {
    val.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse::<f64>().ok())))
                .collect()
        })
        .unwrap_or_default()
}

fn parse_chart_spec(args: &Value) -> Result<earnest_svg::ChartSpec, String> {
    let mut labels = json_str_array(&args["labels"]);
    let mut series = Vec::new();

    if let Some(arr) = args["series"].as_array() {
        for (idx, s) in arr.iter().enumerate() {
            let name = s["name"]
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| format!("Série {}", idx + 1));
            let values = json_f64_array(&s["values"]);
            if !values.is_empty() {
                series.push(earnest_svg::ChartSeries { name, values });
            }
        }
    }

    if series.is_empty() {
        let direct_vals = json_f64_array(&args["values"]);
        if !direct_vals.is_empty() {
            series.push(earnest_svg::ChartSeries {
                name: args["series_name"].as_str().unwrap_or("Valeurs").to_string(),
                values: direct_vals,
            });
        }
    }

    // Tolérance pour les petits modèles qui envoient `items: [{ label, value }]`
    if (labels.is_empty() || series.is_empty()) && args["items"].is_array() {
        if let Some(items) = args["items"].as_array() {
            let mut item_labels = Vec::with_capacity(items.len());
            let mut item_vals = Vec::with_capacity(items.len());
            for item in items {
                if let (Some(l), Some(v)) = (item["label"].as_str(), item["value"].as_f64()) {
                    item_labels.push(l.to_string());
                    item_vals.push(v);
                }
            }
            if !item_labels.is_empty() {
                labels = item_labels;
                series = vec![earnest_svg::ChartSeries {
                    name: "Valeurs".to_string(),
                    values: item_vals,
                }];
            }
        }
    }

    if labels.is_empty() || series.is_empty() {
        return Err("champs 'labels' et 'values' (ou 'series' / 'items') requis".to_string());
    }

    let unit = args["unit"].as_str().map(str::to_string);
    Ok(earnest_svg::ChartSpec { labels, series, unit })
}

fn parse_diagram_spec(args: &Value) -> Result<earnest_svg::DiagramSpec, String> {
    let direction = match args["direction"].as_str().unwrap_or("lr").to_ascii_lowercase().as_str() {
        "tb" | "td" | "vertical" | "top-to-bottom" => earnest_svg::DiagramDirection::TopToBottom,
        _ => earnest_svg::DiagramDirection::LeftToRight,
    };

    let mut nodes = Vec::new();
    if let Some(arr) = args["nodes"].as_array() {
        for (idx, n) in arr.iter().enumerate() {
            if let Some(text) = n.as_str() {
                nodes.push(earnest_svg::DiagramNode {
                    id: text.to_string(),
                    label: text.to_string(),
                    sublabel: None,
                    color: None,
                });
            } else if n.is_object() {
                let label = n["label"]
                    .as_str()
                    .or_else(|| n["name"].as_str())
                    .or_else(|| n["id"].as_str())
                    .unwrap_or("Nœud")
                    .to_string();
                let id = n["id"]
                    .as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("n{}", idx + 1));
                nodes.push(earnest_svg::DiagramNode {
                    id,
                    label,
                    sublabel: n["sublabel"].as_str().map(str::to_string),
                    color: n["color"].as_str().map(str::to_string),
                });
            }
        }
    }
    if nodes.is_empty() {
        return Err("champ 'nodes' requis pour un diagramme".to_string());
    }

    let mut edges = Vec::new();
    if let Some(arr) = args["edges"].as_array() {
        for e in arr {
            if let (Some(from), Some(to)) = (e["from"].as_str(), e["to"].as_str()) {
                edges.push(earnest_svg::DiagramEdge {
                    from: from.to_string(),
                    to: to.to_string(),
                    label: e["label"].as_str().map(str::to_string),
                });
            }
        }
    }

    Ok(earnest_svg::DiagramSpec { direction, nodes, edges })
}

fn parse_gauge_spec(args: &Value) -> Result<earnest_svg::GaugeSpec, String> {
    let value = args["value"]
        .as_f64()
        .or_else(|| args["value"].as_str().and_then(|s| s.parse::<f64>().ok()))
        .ok_or_else(|| "champ numérique 'value' requis pour une jauge".to_string())?;
    let max = args["max"]
        .as_f64()
        .or_else(|| args["max"].as_str().and_then(|s| s.parse::<f64>().ok()))
        .unwrap_or(100.0);
    Ok(earnest_svg::GaugeSpec {
        value,
        max,
        label: args["label"].as_str().map(str::to_string),
        unit: args["unit"].as_str().map(str::to_string),
    })
}

fn parse_scatter_spec(args: &Value) -> Result<earnest_svg::ScatterSpec, String> {
    let mut points = Vec::new();
    if let Some(arr) = args["points"].as_array() {
        for p in arr {
            if let (Some(x), Some(y)) = (p["x"].as_f64(), p["y"].as_f64()) {
                points.push(earnest_svg::ScatterPoint {
                    x,
                    y,
                    label: p["label"].as_str().map(str::to_string),
                });
            }
        }
    }
    if points.is_empty() {
        return Err("champ 'points: [{ x, y }]' requis pour un nuage de points".to_string());
    }
    Ok(earnest_svg::ScatterSpec {
        points,
        x_label: args["x_label"].as_str().map(str::to_string),
        y_label: args["y_label"].as_str().map(str::to_string),
    })
}

fn parse_svg_spec(args: &Value) -> Result<earnest_svg::SvgSpec, String> {
    let title = args["title"].as_str().map(str::to_string);
    let subtitle = args["subtitle"].as_str().map(str::to_string);
    let theme = match args["theme"].as_str().unwrap_or("dark").to_ascii_lowercase().as_str() {
        "light" | "clair" => earnest_svg::SvgTheme::Light,
        "editorial" | "corem" | "magazine" | "report" => earnest_svg::SvgTheme::Editorial,
        _ => earnest_svg::SvgTheme::Dark,
    };

    let kind_raw = args["kind"]
        .as_str()
        .unwrap_or_else(|| {
            if args["events"].is_array() {
                "timeline"
            } else if args["cards"].is_array() {
                "kpi_grid"
            } else if args["layers"].is_array() {
                "layers"
            } else if args["nodes"].is_array() {
                "diagram"
            } else if args["points"].is_array() {
                "scatter"
            } else if args["value"].is_number() {
                "gauge"
            } else {
                "bar"
            }
        })
        .to_ascii_lowercase();

    let content = match kind_raw.as_str() {
        "bar" | "bars" | "barres" => earnest_svg::SvgContent::Bar(parse_chart_spec(args)?),
        "line" | "lines" | "courbe" | "courbes" => earnest_svg::SvgContent::Line(parse_chart_spec(args)?),
        "pie" | "camembert" => earnest_svg::SvgContent::Pie(parse_chart_spec(args)?),
        "donut" | "anneau" => earnest_svg::SvgContent::Donut(parse_chart_spec(args)?),
        "gauge" | "jauge" => earnest_svg::SvgContent::Gauge(parse_gauge_spec(args)?),
        "scatter" | "nuage" => earnest_svg::SvgContent::Scatter(parse_scatter_spec(args)?),
        "diagram" | "diagramme" | "flow" | "flowchart" | "architecture" => {
            earnest_svg::SvgContent::Diagram(parse_diagram_spec(args)?)
        }
        "timeline" | "frise" | "chronologie" => {
            earnest_svg::SvgContent::Timeline(parse_timeline_spec(args)?)
        }
        "kpi_grid" | "kpi" | "cards" | "cartes" | "chiffres" => {
            earnest_svg::SvgContent::KpiGrid(parse_kpi_grid_spec(args)?)
        }
        "layers" | "couches" | "stack" => {
            earnest_svg::SvgContent::Layers(parse_layers_spec(args)?)
        }
        other => {
            return Err(format!(
                "kind '{}' non supporté (attendu: bar, line, pie, donut, gauge, scatter, diagram, timeline, kpi_grid, layers)",
                other
            ))
        }
    };

    Ok(earnest_svg::SvgSpec {
        title,
        subtitle,
        theme,
        content,
    })
}

fn parse_timeline_spec(args: &Value) -> Result<earnest_svg::TimelineSpec, String> {
    let arr = args["events"]
        .as_array()
        .ok_or_else(|| "timeline : champ 'events' requis (tableau)".to_string())?;
    let events = arr
        .iter()
        .map(|v| earnest_svg::TimelineEvent {
            date: v["date"].as_str().unwrap_or("").to_string(),
            title: v["title"].as_str().unwrap_or("Étape").to_string(),
            body: v["body"].as_str().map(str::to_string),
            tag: v["tag"].as_str().map(str::to_string),
            accent: v["accent"].as_str().map(str::to_string),
        })
        .collect();
    Ok(earnest_svg::TimelineSpec {
        kicker: args["kicker"].as_str().map(str::to_string),
        footer: args["footer"].as_str().map(str::to_string),
        events,
    })
}

fn parse_kpi_grid_spec(args: &Value) -> Result<earnest_svg::KpiGridSpec, String> {
    let arr = args["cards"]
        .as_array()
        .ok_or_else(|| "kpi_grid : champ 'cards' requis (tableau)".to_string())?;
    let cards = arr
        .iter()
        .map(|v| earnest_svg::KpiCard {
            num: v["num"].as_str().map(str::to_string),
            value: v["value"].as_str().map(str::to_string),
            title: v["title"].as_str().unwrap_or("Indicateur").to_string(),
            body: v["body"].as_str().map(str::to_string),
            tag: v["tag"].as_str().map(str::to_string),
            accent: v["accent"].as_str().map(str::to_string),
        })
        .collect();
    Ok(earnest_svg::KpiGridSpec {
        kicker: args["kicker"].as_str().map(str::to_string),
        footer: args["footer"].as_str().map(str::to_string),
        columns: args["columns"].as_u64().unwrap_or(2) as usize,
        cards,
    })
}

fn parse_layers_spec(args: &Value) -> Result<earnest_svg::LayersSpec, String> {
    let arr = args["layers"]
        .as_array()
        .ok_or_else(|| "layers : champ 'layers' requis (tableau)".to_string())?;
    let layers = arr
        .iter()
        .map(|v| {
            let items = v["items"]
                .as_array()
                .map(|ia| {
                    ia.iter()
                        .map(|iv| earnest_svg::LayerItem {
                            title: iv["title"].as_str().unwrap_or("Bloc").to_string(),
                            body: iv["body"].as_str().map(str::to_string),
                            tag: iv["tag"].as_str().map(str::to_string),
                        })
                        .collect()
                })
                .unwrap_or_default();
            earnest_svg::LayerBand {
                name: v["name"].as_str().unwrap_or("Couche").to_string(),
                badge: v["badge"].as_str().map(str::to_string),
                accent: v["accent"].as_str().map(str::to_string),
                items,
            }
        })
        .collect();
    Ok(earnest_svg::LayersSpec {
        kicker: args["kicker"].as_str().map(str::to_string),
        footer: args["footer"].as_str().map(str::to_string),
        layers,
    })
}

fn post_edit_check(path_str: &str) -> Option<Value> {
    let p = std::path::Path::new(path_str);
    let lower = path_str.to_ascii_lowercase();
    if lower.ends_with(".js") || lower.ends_with(".mjs") || lower.ends_with(".cjs") || lower.ends_with(".html") {
        let chk = js_syntax_check::check_file(p);
        let diag = if chk.ok {
            "Syntaxe JS valide".to_string()
        } else {
            format!(
                "L{}: {}",
                chk.line.unwrap_or(0),
                chk.error.unwrap_or_else(|| "Erreur de syntaxe JS".to_string())
            )
        };
        return Some(serde_json::json!({
            "checker": "js-syntax-check",
            "ok": chk.ok,
            "diagnostic": diag,
        }));
    }
    if lower.ends_with(".json") {
        let raw = std::fs::read_to_string(p).ok()?;
        return match serde_json::from_str::<Value>(&raw) {
            Ok(_) => Some(serde_json::json!({ "checker": "json", "ok": true, "diagnostic": "JSON valide" })),
            Err(e) => Some(serde_json::json!({ "checker": "json", "ok": false, "diagnostic": e.to_string() })),
        };
    }
    if lower.ends_with(".py") {
        let out = std::process::Command::new("python")
            .args(["-m", "py_compile", path_str])
            .output()
            .ok()?;
        let ok = out.status.success();
        let diag = if ok {
            "Syntaxe Python valide".to_string()
        } else {
            context_trimmer::truncate_tool_output(&String::from_utf8_lossy(&out.stderr), 1_000)
        };
        return Some(serde_json::json!({ "checker": "py_compile", "ok": ok, "diagnostic": diag }));
    }
    if lower.ends_with(".rs") {
        let mut dir = p.parent();
        let mut manifest = None;
        while let Some(d) = dir {
            let cand = d.join("Cargo.toml");
            if cand.exists() {
                manifest = Some(cand);
                break;
            }
            dir = d.parent();
        }
        if let Some(m) = manifest {
            if let Ok(out) = std::process::Command::new("cargo")
                .args(["check", "--manifest-path"])
                .arg(&m)
                .args(["--message-format=short"])
                .output()
            {
                let ok = out.status.success();
                let diag = if ok {
                    "cargo check OK".to_string()
                } else {
                    context_trimmer::truncate_tool_output(&String::from_utf8_lossy(&out.stderr), 1_500)
                };
                return Some(serde_json::json!({ "checker": "cargo_check", "ok": ok, "diagnostic": diag }));
            }
        }
    }
    None
}

fn dispatch_read_symbol(args: &Value) -> String {
    let symbol = args["symbol"].as_str().unwrap_or("").trim();
    if symbol.is_empty() {
        return serde_json::json!({"status": "error", "error": "champ 'symbol' requis"}).to_string();
    }
    let root_str = args["path"].as_str().unwrap_or(".");
    let root = std::path::Path::new(root_str);
    if tool_guard::path::is_system_sensitive(root) {
        let err = tool_guard::error::GuardError::SystemPath { requested: root_str.to_string() };
        return serde_json::json!({"status": "error", "error": err.to_string()}).to_string();
    }
    let before = args["before"].as_u64().unwrap_or(2).min(20) as usize;
    let after = args["after"].as_u64().unwrap_or(45).clamp(5, 150) as usize;
    match symbol_index::SymbolIndex::build(root) {
        Ok(idx) => {
            let matches = idx.search(symbol, 1);
            let Some(entry) = matches.first() else {
                return serde_json::json!({"status": "error", "error": format!("Symbole '{}' introuvable sous {}", symbol, root_str)}).to_string();
            };
            let full = root.join(&entry.file);
            match symbol_index::read_symbol_snippet(&full, entry.line, before, after) {
                Ok(snip) => serde_json::json!({
                    "status": "ok",
                    "symbol": entry.name,
                    "kind": format!("{:?}", entry.kind),
                    "file": full.display().to_string(),
                    "start_line": snip.start_line,
                    "end_line": snip.end_line,
                    "total_lines": snip.total_lines,
                    "content": snip.content,
                })
                .to_string(),
                Err(e) => serde_json::json!({"status": "error", "error": e.to_string()}).to_string(),
            }
        }
        Err(e) => serde_json::json!({"status": "error", "error": e.to_string()}).to_string(),
    }
}

fn dispatch_git_status(args: &Value) -> String {
    let root = args["path"].as_str().unwrap_or(".");
    if tool_guard::path::is_system_sensitive(std::path::Path::new(root)) {
        return serde_json::json!({"status": "error", "error": "Chemin système interdit"}).to_string();
    }
    let branch = std::process::Command::new("git")
        .args(["-C", root, "branch", "--show-current"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    match std::process::Command::new("git").args(["-C", root, "status", "--short"]).output() {
        Ok(o) if o.status.success() => serde_json::json!({
            "status": "ok",
            "branch": branch,
            "changes": context_trimmer::truncate_tool_output(&String::from_utf8_lossy(&o.stdout), 3_000),
        })
        .to_string(),
        Ok(o) => serde_json::json!({"status": "error", "error": String::from_utf8_lossy(&o.stderr).to_string()}).to_string(),
        Err(e) => serde_json::json!({"status": "error", "error": e.to_string()}).to_string(),
    }
}

fn dispatch_git_diff(args: &Value) -> String {
    let mut cmd = std::process::Command::new("git");
    cmd.arg("diff");
    if let Some(p) = args["path"].as_str().filter(|s| !s.trim().is_empty()) {
        if tool_guard::path::is_system_sensitive(std::path::Path::new(p)) {
            return serde_json::json!({"status": "error", "error": "Chemin système interdit"}).to_string();
        }
        cmd.arg("--").arg(p);
    }
    match cmd.output() {
        Ok(o) if o.status.success() => serde_json::json!({
            "status": "ok",
            "diff": context_trimmer::truncate_tool_output(&String::from_utf8_lossy(&o.stdout), 3_500),
        })
        .to_string(),
        Ok(o) => serde_json::json!({"status": "error", "error": String::from_utf8_lossy(&o.stderr).to_string()}).to_string(),
        Err(e) => serde_json::json!({"status": "error", "error": e.to_string()}).to_string(),
    }
}

fn dispatch_git_rollback(args: &Value) -> String {
    let path = args["path"].as_str().unwrap_or("").trim();
    if path.is_empty() || path == "." || path == "*" {
        return serde_json::json!({"status": "error", "error": "Chemin relatif exact requis (jamais '.' ou '*')"}).to_string();
    }
    if tool_guard::path::is_system_sensitive(std::path::Path::new(path)) {
        return serde_json::json!({"status": "error", "error": "Chemin système interdit"}).to_string();
    }
    match std::process::Command::new("git").args(["checkout", "--", path]).output() {
        Ok(o) if o.status.success() => serde_json::json!({"status": "ok", "rolled_back": path}).to_string(),
        Ok(o) => serde_json::json!({"status": "error", "error": String::from_utf8_lossy(&o.stderr).to_string()}).to_string(),
        Err(e) => serde_json::json!({"status": "error", "error": e.to_string()}).to_string(),
    }
}

fn dispatch_verify_tests(args: &Value) -> String {
    let command = args["command"].as_str().unwrap_or("").trim();
    if command.is_empty() {
        return serde_json::json!({"status": "error", "error": "champ 'command' requis"}).to_string();
    }
    let workdir = args["workdir"].as_str().map(str::trim).filter(|s| !s.is_empty() && *s != ".");
    let full_cmd = if let Some(dir) = workdir {
        if tool_guard::path::is_system_sensitive(std::path::Path::new(dir)) {
            return serde_json::json!({"status": "error", "passed": false, "error": "Répertoire système interdit"}).to_string();
        }
        #[cfg(target_os = "windows")]
        {
            format!("Set-Location -LiteralPath '{}'; {}", dir.replace('\'', "''"), command)
        }
        #[cfg(not(target_os = "windows"))]
        {
            format!("cd '{}' && {}", dir.replace('\'', "'\\''"), command)
        }
    } else {
        command.to_string()
    };
    match crate::tools::terminal::execute_terminal(&full_cmd, 120) {
        Ok(res) => {
            let exit_code = res["exit_code"].as_i64().unwrap_or(-1);
            let passed = exit_code == 0;
            let mut out = serde_json::json!({
                "status": "ok",
                "passed": passed,
                "exit_code": exit_code,
                "stdout": res["stdout"],
                "stderr": res["stderr"],
            });
            if passed {
                if let Some(warn) = diff_integrity_guard(workdir) {
                    out["integrity_warning"] = Value::String(warn);
                }
            }
            out.to_string()
        }
        Err(e) => serde_json::json!({"status": "error", "passed": false, "error": e}).to_string(),
    }
}

#[derive(Default)]
struct RunReceipt {
    files_modified: Vec<String>,
    auto_checks_ok: usize,
    auto_checks_failed: usize,
    verify_tests_passed: usize,
    verify_tests_failed: usize,
    integrity_warnings: usize,
}

impl RunReceipt {
    fn record_file(&mut self, path: &str) {
        let trimmed = path.trim();
        if !trimmed.is_empty() && !self.files_modified.iter().any(|f| f == trimmed) {
            self.files_modified.push(trimmed.to_string());
        }
    }

    fn is_empty(&self) -> bool {
        self.files_modified.is_empty()
            && self.auto_checks_ok == 0
            && self.auto_checks_failed == 0
            && self.verify_tests_passed == 0
            && self.verify_tests_failed == 0
    }

    fn format_compact(&self) -> String {
        format!(
            "📄 {} fichier(s) | auto_check: {} OK / {} KO | verify_tests: {} OK / {} KO | alertes intégrité: {}",
            self.files_modified.len(),
            self.auto_checks_ok,
            self.auto_checks_failed,
            self.verify_tests_passed,
            self.verify_tests_failed,
            self.integrity_warnings
        )
    }

    fn format_markdown(&self) -> String {
        let files = if self.files_modified.is_empty() {
            "aucun".to_string()
        } else {
            self.files_modified.join(", ")
        };
        format!(
            "---\n### Reçu de preuve déterministe (Harness)\n- **Fichiers touchés** : `{}`\n- **Auto-checks post-édition** : {} OK / {} KO\n- **verify_tests** : {} OK / {} KO\n- **Alertes intégrité tests** : {}",
            files,
            self.auto_checks_ok,
            self.auto_checks_failed,
            self.verify_tests_passed,
            self.verify_tests_failed,
            self.integrity_warnings
        )
    }
}

fn file_snapshots() -> &'static Mutex<std::collections::HashMap<String, Vec<u8>>> {
    static SNAPSHOTS: OnceLock<Mutex<std::collections::HashMap<String, Vec<u8>>>> = OnceLock::new();
    SNAPSHOTS.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

fn save_file_snapshot(path: &str) {
    let p = std::path::Path::new(path);
    if !p.is_file() || tool_guard::path::is_system_sensitive(p) {
        return;
    }
    if let Ok(bytes) = std::fs::read(p) {
        if bytes.len() <= 2 * 1024 * 1024 {
            if let Ok(mut map) = file_snapshots().lock() {
                map.insert(path.to_string(), bytes);
            }
        }
    }
}

fn dispatch_restore_snapshot(args: &Value) -> String {
    let path = args["path"].as_str().unwrap_or("").trim();
    if path.is_empty() {
        return serde_json::json!({"status": "error", "error": "champ 'path' requis"}).to_string();
    }
    if tool_guard::path::is_system_sensitive(std::path::Path::new(path)) {
        return serde_json::json!({"status": "error", "error": "Chemin système interdit"}).to_string();
    }
    let prev = file_snapshots()
        .lock()
        .ok()
        .and_then(|mut m| m.remove(path));
    let Some(bytes) = prev else {
        return serde_json::json!({"status": "error", "error": format!("Aucun instantané pré-édition pour '{}'", path)}).to_string();
    };
    match std::fs::write(path, &bytes) {
        Ok(_) => serde_json::json!({"status": "ok", "restored": path, "bytes": bytes.len()}).to_string(),
        Err(e) => serde_json::json!({"status": "error", "error": e.to_string()}).to_string(),
    }
}

fn diff_integrity_guard(workdir: Option<&str>) -> Option<String> {
    let root = workdir.unwrap_or(".");
    let out = std::process::Command::new("git")
        .args(["-C", root, "diff", "--unified=0"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let diff = String::from_utf8_lossy(&out.stdout);
    inspect_test_diff_for_weakening(&diff)
}

fn inspect_test_diff_for_weakening(diff: &str) -> Option<String> {
    let mut in_test_file = false;
    let mut flags = Vec::new();
    for line in diff.lines() {
        if let Some(rest) = line.strip_prefix("+++ b/") {
            let lower = rest.to_ascii_lowercase();
            in_test_file = lower.contains("test") || lower.contains("spec");
            continue;
        }
        if !in_test_file {
            continue;
        }
        let trimmed = line.trim();
        if trimmed.starts_with('-') && !trimmed.starts_with("---") {
            if trimmed.contains("#[test]") || trimmed.contains("assert") || trimmed.contains("expect(") {
                flags.push("suppression de test ou d'assertion");
            }
        } else if trimmed.starts_with('+') && !trimmed.starts_with("+++") {
            if trimmed.contains("#[ignore]") || trimmed.contains(".skip(") || trimmed.contains("xit(") {
                flags.push("désactivation de test (#[ignore] / .skip)");
            }
        }
    }
    if flags.is_empty() {
        None
    } else {
        flags.sort_unstable();
        flags.dedup();
        Some(format!(
            "ALERTE INTÉGRITÉ : modification suspecte dans un fichier de test ({}). Vérifie que les tests n'ont pas été affaiblis.",
            flags.join(", ")
        ))
    }
}

fn dispatch_update_plan(args: &Value) -> String {
    let Some(arr) = args["steps"].as_array() else {
        return serde_json::json!({"status": "error", "error": "update_plan: tableau 'steps' requis"}).to_string();
    };
    let mut steps = Vec::with_capacity(arr.len().min(20));
    let mut done_count = 0usize;
    let mut in_progress_count = 0usize;
    for item in arr.iter().take(20) {
        let title = item["title"].as_str().unwrap_or("").trim();
        if title.is_empty() {
            continue;
        }
        let status = match item["status"].as_str().unwrap_or("pending").trim() {
            "in_progress" => {
                in_progress_count += 1;
                "in_progress"
            }
            "done" => {
                done_count += 1;
                "done"
            }
            "failed" => "failed",
            "skipped" => "skipped",
            _ => "pending",
        };
        steps.push(serde_json::json!({
            "title": title,
            "status": status
        }));
    }
    let note = args["note"].as_str().unwrap_or("").trim();
    let payload = serde_json::json!({
        "steps": steps,
        "note": note,
        "done_count": done_count,
        "total_count": steps.len()
    });
    crate::tools::terminal::emit_live_sse("plan_update", &payload);
    push_live_log(
        "PLAN",
        &format!("Plan mis à jour ({}/{} terminées)", done_count, steps.len()),
    );
    serde_json::json!({
        "status": "ok",
        "steps_count": steps.len(),
        "done": done_count,
        "in_progress": in_progress_count
    })
    .to_string()
}

thread_local! {
    static SUBAGENT_DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

struct SubagentDepthGuard;
impl Drop for SubagentDepthGuard {
    fn drop(&mut self) {
        SUBAGENT_DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
    }
}

impl<'a> ReActEngine<'a> {
    fn dispatch_spawn_subagent(&self, args: &Value) -> String {
        let task = args["task"].as_str().unwrap_or("").trim();
        if task.is_empty() {
            return serde_json::json!({"status": "error", "error": "spawn_subagent: 'task' requis"}).to_string();
        }
        let depth = SUBAGENT_DEPTH.with(|d| d.get());
        if depth >= 2 {
            return serde_json::json!({
                "status": "error",
                "error": "Profondeur maximale de sous-agents atteinte (max 2)."
            })
            .to_string();
        }
        SUBAGENT_DEPTH.with(|d| d.set(depth + 1));
        let _guard = SubagentDepthGuard;

        let role = args["role"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("specialist");
        let context = args["context"].as_str().map(str::trim).unwrap_or("");
        let max_steps = args["max_steps"].as_u64().unwrap_or(12).clamp(1, 25) as usize;

        let mut sub_engine = ReActEngine::new(self.conn, self.router, &self.project_id);
        sub_engine.max_steps = max_steps;
        sub_engine.think_effort = self.think_effort.clone();
        sub_engine.output_dir = self.output_dir.clone();
        sub_engine.paranoid_mode = self.paranoid_mode;
        sub_engine.goal_mode = false;

        let sub_prompt = if context.is_empty() {
            format!(
                "RÔLE SOUS-AGENT : {}\nTÂCHE DÉLÉGUÉE :\n{}\n\nTravaille de manière autonome et concisément. Termine par un résumé factuel (fichiers lus/modifiés, vérifications et résultats).",
                role, task
            )
        } else {
            format!(
                "RÔLE SOUS-AGENT : {}\nCONTEXTE :\n{}\n\nTÂCHE DÉLÉGUÉE :\n{}\n\nTravaille de manière autonome et concisément. Termine par un résumé factuel (fichiers lus/modifiés, vérifications et résultats).",
                role, context, task
            )
        };

        push_live_log("SUBAGENT", &format!("🚀 Démarrage sous-agent '{}' (max_steps={})", role, max_steps));
        let role_owned = role.to_string();
        let cb = move |_rid: &str, step_order: usize, step_type: &str, tool_name: Option<&str>, payload: &str, backend: &str| {
            let tag = format!("[subagent:{}] {}", role_owned, payload);
            push_live_log("SUBAGENT", &tag);
            let trace_obj = serde_json::json!({
                "step_order": step_order,
                "step_type": step_type,
                "tool_name": tool_name.map(|t| format!("{}:{}", role_owned, t)),
                "payload": tag,
                "active_backend": backend,
                "timestamp": ""
            });
            crate::tools::terminal::emit_live_sse("trace", &trace_obj);
        };

        match sub_engine.run_with_callback(&sub_prompt, cb) {
            Ok(res) => serde_json::json!({
                "status": res.status,
                "role": role,
                "run_id": res.run_id,
                "steps_count": res.steps_count,
                "total_tokens": res.total_tokens,
                "answer": res.answer
            })
            .to_string(),
            Err(e) => serde_json::json!({
                "status": "error",
                "role": role,
                "error": e
            })
            .to_string(),
        }
    }
}

fn json_to_expr_val(v: &Value) -> expr_eval::Value {
    match v {
        Value::Null => expr_eval::Value::Null,
        Value::Bool(b) => expr_eval::Value::Bool(*b),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                expr_eval::Value::Int(i)
            } else {
                expr_eval::Value::Float(n.as_f64().unwrap_or(0.0))
            }
        }
        Value::String(s) => expr_eval::Value::Str(s.clone()),
        Value::Array(arr) => expr_eval::Value::List(arr.iter().map(json_to_expr_val).collect()),
        Value::Object(map) => {
            let mut m = std::collections::BTreeMap::new();
            for (k, val) in map {
                m.insert(k.clone(), json_to_expr_val(val));
            }
            expr_eval::Value::Map(m)
        }
    }
}

fn expr_val_to_json(v: expr_eval::Value) -> Value {
    match v {
        expr_eval::Value::Null => Value::Null,
        expr_eval::Value::Bool(b) => Value::Bool(b),
        expr_eval::Value::Int(i) => serde_json::json!(i),
        expr_eval::Value::Float(f) => serde_json::json!(f),
        expr_eval::Value::Str(s) => Value::String(s),
        expr_eval::Value::List(arr) => Value::Array(arr.into_iter().map(expr_val_to_json).collect()),
        expr_eval::Value::Map(map) => {
            let mut obj = serde_json::Map::new();
            for (k, val) in map {
                obj.insert(k, expr_val_to_json(val));
            }
            Value::Object(obj)
        }
    }
}

fn dispatch_eval_expr(args: &Value) -> String {
    let expr_str = args["expression"].as_str().unwrap_or("").trim();
    if expr_str.is_empty() {
        return serde_json::json!({"status": "error", "error": "eval_expr: 'expression' requis"}).to_string();
    }
    let compiled = match expr_eval::compile(expr_str) {
        Ok(c) => c,
        Err(e) => return serde_json::json!({"status": "error", "error": e.to_string()}).to_string(),
    };
    let mut ctx = expr_eval::EvalContext::new();
    if let Some(vars) = args["variables"].as_object() {
        for (k, v) in vars {
            ctx.set_variable(k.clone(), json_to_expr_val(v));
        }
    }
    match compiled.eval(&ctx) {
        Ok(res) => serde_json::json!({
            "status": "ok",
            "expression": expr_str,
            "result": expr_val_to_json(res)
        })
        .to_string(),
        Err(e) => serde_json::json!({"status": "error", "error": e.to_string()}).to_string(),
    }
}

fn dispatch_git_commit(args: &Value) -> String {
    let msg = args["message"].as_str().unwrap_or("").trim();
    if msg.is_empty() {
        return serde_json::json!({"status": "error", "error": "git_commit: 'message' requis"}).to_string();
    }
    let workdir = args["workdir"].as_str().unwrap_or(".");
    if let Some(files) = args["files"].as_array() {
        let paths: Vec<&str> = files.iter().filter_map(|v| v.as_str()).filter(|s| !s.trim().is_empty()).collect();
        if !paths.is_empty() {
            let mut add_cmd = std::process::Command::new("git");
            add_cmd.arg("-C").arg(workdir).arg("add").arg("--");
            for p in &paths {
                add_cmd.arg(p);
            }
            if let Ok(out) = add_cmd.output() {
                if !out.status.success() {
                    return serde_json::json!({"status": "error", "error": String::from_utf8_lossy(&out.stderr).trim()}).to_string();
                }
            }
        }
    } else {
        let _ = std::process::Command::new("git")
            .args(["-C", workdir, "add", "-u"])
            .output();
    }
    match std::process::Command::new("git")
        .args(["-C", workdir, "commit", "-m", msg])
        .output()
    {
        Ok(out) => serde_json::json!({
            "status": if out.status.success() { "ok" } else { "error" },
            "stdout": String::from_utf8_lossy(&out.stdout).trim(),
            "stderr": String::from_utf8_lossy(&out.stderr).trim()
        })
        .to_string(),
        Err(e) => serde_json::json!({"status": "error", "error": e.to_string()}).to_string(),
    }
}

fn dispatch_git_branch(args: &Value) -> String {
    let action = args["action"].as_str().unwrap_or("list").trim();
    let workdir = args["workdir"].as_str().unwrap_or(".");
    let name = args["name"].as_str().unwrap_or("").trim();
    let mut cmd = std::process::Command::new("git");
    cmd.arg("-C").arg(workdir);
    match action {
        "create" => {
            if name.is_empty() {
                return serde_json::json!({"status": "error", "error": "git_branch: 'name' requis pour create"}).to_string();
            }
            cmd.args(["checkout", "-b", name]);
        }
        "switch" => {
            if name.is_empty() {
                return serde_json::json!({"status": "error", "error": "git_branch: 'name' requis pour switch"}).to_string();
            }
            cmd.args(["checkout", name]);
        }
        _ => {
            cmd.args(["branch", "--list"]);
        }
    }
    match cmd.output() {
        Ok(out) => serde_json::json!({
            "status": if out.status.success() { "ok" } else { "error" },
            "action": action,
            "output": String::from_utf8_lossy(&out.stdout).trim(),
            "stderr": String::from_utf8_lossy(&out.stderr).trim()
        })
        .to_string(),
        Err(e) => serde_json::json!({"status": "error", "error": e.to_string()}).to_string(),
    }
}

fn dispatch_check_diagnostics(args: &Value) -> String {
    let raw_path = args["path"].as_str().unwrap_or(".").trim();
    let p = std::path::Path::new(raw_path);
    if tool_guard::path::is_system_sensitive(p) {
        return serde_json::json!({"status": "error", "error": "Chemin système interdit"}).to_string();
    }
    let req_kind = args["kind"].as_str().unwrap_or("auto").trim();
    let kind = if req_kind != "auto" {
        req_kind
    } else if raw_path.ends_with(".rs") || p.join("Cargo.toml").exists() {
        "rust"
    } else if raw_path.ends_with(".ts") || raw_path.ends_with(".tsx") || p.join("tsconfig.json").exists() {
        "ts"
    } else if raw_path.ends_with(".py") {
        "python"
    } else if raw_path.ends_with(".js") || raw_path.ends_with(".mjs") {
        "js"
    } else {
        return serde_json::json!({"status": "error", "error": "Type de projet non détecté automatiquement (précise kind: rust/ts/js/python)"}).to_string();
    };

    if kind == "js" {
        return js_syntax_check::check_file(p).to_json().to_string();
    }

    let output = match kind {
        "rust" => {
            let manifest = if p.is_dir() && p.join("Cargo.toml").exists() {
                p.join("Cargo.toml")
            } else {
                std::path::PathBuf::from("Cargo.toml")
            };
            std::process::Command::new("cargo")
                .args(["check", "--message-format=short", "--manifest-path"])
                .arg(&manifest)
                .output()
        }
        "ts" => {
            let dir = if p.is_dir() { p } else { p.parent().unwrap_or(std::path::Path::new(".")) };
            std::process::Command::new("npx")
                .args(["tsc", "--noEmit"])
                .current_dir(dir)
                .output()
        }
        "python" => std::process::Command::new("python")
            .args(["-m", "py_compile", raw_path])
            .output(),
        other => {
            return serde_json::json!({"status": "error", "error": format!("kind inconnu: {}", other)}).to_string();
        }
    };

    match output {
        Ok(out) => {
            let ok = out.status.success();
            let combined = format!(
                "{}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            let lines: Vec<&str> = combined
                .lines()
                .map(str::trim_end)
                .filter(|l| !l.trim().is_empty())
                .take(60)
                .collect();
            serde_json::json!({
                "status": if ok { "ok" } else { "diagnostics" },
                "ok": ok,
                "kind": kind,
                "exit_code": out.status.code(),
                "diagnostics": lines
            })
            .to_string()
        }
        Err(e) => serde_json::json!({"status": "error", "kind": kind, "error": e.to_string()}).to_string(),
    }
}
