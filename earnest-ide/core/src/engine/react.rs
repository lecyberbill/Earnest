use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};

static CANCEL_RUN: AtomicBool = AtomicBool::new(false);
static ESCALATE_ARCHITECT_NOW: AtomicBool = AtomicBool::new(false);
static THINK_EFFORT: OnceLock<Mutex<String>> = OnceLock::new();
static LIVE_LOGS: OnceLock<Mutex<(u64, VecDeque<LiveLogEntry>)>> = OnceLock::new();

#[derive(Clone, serde::Serialize)]
pub struct LiveLogEntry {
    pub id: u64,
    pub timestamp: String,
    pub level: String,
    pub message: String,
}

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
        return guard.1.iter().filter(|e| e.id > since_id).cloned().collect();
    }
    Vec::new()
}

pub fn clear_live_logs() {
    let lock = LIVE_LOGS.get_or_init(|| Mutex::new((0, VecDeque::with_capacity(512))));
    if let Ok(mut guard) = lock.lock() {
        guard.1.clear();
    }
}
use rusqlite::{params, Connection};
use serde_json::Value;

use crate::db::memories::MemoryService;
use crate::llm::client::ChatMessage;
use crate::llm::router::LLMRouter;
use crate::tools::fs::{read_file, write_file, edit_file};
use crate::tools::search::{grep_search, list_files};
use crate::tools::terminal::{execute_terminal, execute_terminal_with_approval};
use crate::tools::web::{search_web, fetch_web_page};
use crate::tools::{get_ide_tools_schemas, get_governance_tools_schemas};

fn looks_like_fake_tool_json(content: &str) -> bool {
    let t = content.trim();
    if t.is_empty() {
        return false;
    }
    let lower = t.to_ascii_lowercase();
    lower.contains("tool_use_group")
        || lower.contains("<tool_call>")
        || lower.contains("too many tokens per day")
        || (t.starts_with('{')
            && (lower.contains("\"name\"") && lower.contains("\"input\"")
                || lower.contains("\"target_contract_id\"")
                || lower.contains("\"action\":\"architecture_review\"")))
}
use crate::governance::{
    GovernanceMode, PolicyManager, PolicyConfig,
    InvariantsFile, verify_invariants_lock,
    ShadowRunner
};

fn prioritize_router_for_model(base: &LLMRouter, model_hint: Option<&str>) -> LLMRouter {
    let mut cloned = base.clone();
    let Some(hint) = model_hint.map(str::trim).filter(|s| !s.is_empty()) else {
        return cloned;
    };
    let needle = hint.to_ascii_lowercase();
    cloned.backends.sort_by_key(|b| {
        let is_local = needle == "local"
            && matches!(b.provider_type.to_ascii_lowercase().as_str(), "ollama" | "lmstudio");
        let matches_hint = is_local
            || b.id.to_ascii_lowercase().contains(&needle)
            || b.provider_type.to_ascii_lowercase().contains(&needle)
            || b.name.to_ascii_lowercase().contains(&needle)
            || b.model.to_ascii_lowercase().contains(&needle);
        if matches_hint { 0 } else { 1 }
    });
    cloned
}

pub struct ReActResult {
    pub run_id: String,
    pub status: String,
    pub answer: String,
    pub steps_count: usize,
    pub total_tokens: usize,
    pub local_tokens: usize,
    pub cloud_tokens: usize,
    pub duration_ms: u128,
    pub backend_used: String,
}

fn record_passed_contracts(
    workspace_root: &Path,
    inv_file: &InvariantsFile,
    primary_contract_id: &str,
    primary_target_file: &str,
    merged_files: &[String],
) {
    let path = workspace_root.join(".ide").join("passed_contracts.json");
    let mut list: Vec<String> = std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let primary = primary_contract_id.trim();
    if !primary.is_empty() && !list.iter().any(|x| x == primary) {
        list.push(primary.to_string());
    }
    let primary_tf_norm = primary_target_file.trim().replace('\\', "/");
    for c in &inv_file.contracts {
        let tf = c.target_file.trim().replace('\\', "/");
        if tf.is_empty() {
            continue;
        }
        let non_empty_on_disk = std::fs::metadata(workspace_root.join(&tf))
            .map(|m| m.is_file() && m.len() > 0)
            .unwrap_or(false);
        if !non_empty_on_disk {
            continue;
        }
        let touched = tf == primary_tf_norm
            || merged_files.iter().any(|mf| {
                let m = mf.trim().replace('\\', "/");
                m == tf || (m.ends_with('/') && tf.starts_with(&m))
            });
        if touched && !list.iter().any(|x| x == &c.id) {
            list.push(c.id.clone());
        }
    }
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(&list) {
        let _ = std::fs::write(&path, json);
    }
}

fn strip_shadow_prefix(rel: &str, active_shadow: &str) -> String {
    let norm = rel.trim().replace('\\', "/");
    let active_norm = active_shadow.trim().trim_end_matches('/').replace('\\', "/");
    for prefix in [active_norm.as_str(), ".ide/shadow_worktree"] {
        if !prefix.is_empty() {
            let with_slash = format!("{}/", prefix);
            if let Some(rest) = norm.strip_prefix(&with_slash) {
                return rest.to_string();
            }
        }
    }
    norm
}

fn rewrite_shadow_worktree_alias(workspace_root: &Path, raw: &str) -> String {
    let active_shadow = match std::fs::read_to_string(workspace_root.join(".ide").join("active_shadow")) {
        Ok(s) => {
            let trimmed = s.trim().replace('\\', "/");
            if trimmed.starts_with(".ide/shadows/") && !trimmed.contains("..") {
                trimmed
            } else {
                return raw.to_string();
            }
        }
        Err(_) => return raw.to_string(),
    };

    let raw_trimmed = raw.trim();
    let raw_norm = raw_trimmed.replace('\\', "/");
    let ws_norm = workspace_root
        .to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_string();

    let (was_abs, rel) = if !ws_norm.is_empty()
        && raw_norm
            .to_ascii_lowercase()
            .starts_with(&format!("{}/", ws_norm.to_ascii_lowercase()))
    {
        (true, raw_norm[ws_norm.len() + 1..].to_string())
    } else {
        (false, raw_norm)
    };

    let rewritten = if rel == ".ide/shadow_worktree" {
        active_shadow
    } else if let Some(rest) = rel.strip_prefix(".ide/shadow_worktree/") {
        format!("{}/{}", active_shadow, rest)
    } else {
        return raw.to_string();
    };

    if was_abs {
        format!("{}/{}", ws_norm, rewritten)
    } else {
        rewritten
    }
}

pub struct ReActEngine<'a> {
    pub conn: &'a Connection,
    pub router: &'a LLMRouter,
    pub project_id: String,
    pub workspace_root: PathBuf,
    pub max_steps: usize,
    auto_mutations_count: std::cell::Cell<usize>,
    initial_prompt: std::cell::RefCell<String>,
    active_shadow_path: std::cell::RefCell<Option<String>>,
    allowed_tools: Option<Vec<String>>,
}

impl<'a> ReActEngine<'a> {
    pub fn new(conn: &'a Connection, router: &'a LLMRouter, project_id: &str) -> Self {
        // Déterminer la racine du workspace : si project_id correspond à un chemin de dossier existant
        let ws_path = if Path::new(project_id).exists() {
            PathBuf::from(project_id)
        } else {
            // Chercher dans la table projects si configuré
            let found_path: Option<String> = conn.query_row(
                "SELECT root_path FROM projects WHERE id = ?1",
                params![project_id],
                |r| r.get(0),
            ).ok();
            found_path.map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
        };

        Self {
            conn,
            router,
            project_id: project_id.to_string(),
            workspace_root: ws_path,
            max_steps: 80,
            auto_mutations_count: std::cell::Cell::new(0),
            initial_prompt: std::cell::RefCell::new(String::new()),
            active_shadow_path: std::cell::RefCell::new(None),
            allowed_tools: None,
        }
    }

    /// Retourne le chemin relatif du shadow worktree isolé pour le run courant (`.ide/shadows/<run_id>`),
    /// ou retombe sur `policy.shadow_env.path` hors d'un run.
    fn effective_shadow_path(&self, policy: &crate::governance::policy::PolicyConfig) -> String {
        self.active_shadow_path
            .borrow()
            .clone()
            .unwrap_or_else(|| policy.shadow_env.path.clone())
    }

    pub fn with_workspace(mut self, root: impl AsRef<Path>) -> Self {
        self.workspace_root = root.as_ref().to_path_buf();
        self
    }

    pub fn with_allowed_tools(mut self, tools: Vec<String>, max_steps: usize) -> Self {
        self.allowed_tools = Some(tools);
        self.max_steps = max_steps.max(1);
        self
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

    /// Dispatch des outils classiques & gouvernance
    fn dispatch_tool(
        &self,
        name: &str,
        args: &Value,
        policy: &PolicyConfig,
        failure_counts: &mut HashMap<String, usize>,
    ) -> (String, Option<String>) {
        if let Some(trunc_err) = args.get("__truncated_error").and_then(|v| v.as_str()) {
            return (serde_json::json!({"status": "error", "error": trunc_err}).to_string(), None);
        }
        if let Some(ref allow) = self.allowed_tools {
            if name == "spawn_subagent" || !allow.iter().any(|t| t == name) {
                return (
                    serde_json::json!({
                        "status": "error",
                        "error": format!("Outil '{}' non autorisé pour ce sous-agent lecture seule.", name)
                    })
                    .to_string(),
                    None,
                );
            }
        }
        match name {
            // === OUTILS DE GOUVERNANCE ===

            // 1. write_code (Mode 2 - Sandbox Shadow)
            "write_code" => {
                let raw_target_file = args["target_file"].as_str().unwrap_or("");
                let target_file_owned = match ShadowRunner::normalize_rel_path(&self.workspace_root, raw_target_file) {
                    Ok(rel) => rel,
                    Err(e) => return (serde_json::json!({"status": "error", "error": e}).to_string(), None),
                };
                let target_file = target_file_owned.as_str();
                let patch = args["patch"].as_str().unwrap_or("");
                let parsed_files_owned: Option<Vec<Value>> = args["files"]
                    .as_array()
                    .cloned()
                    .or_else(|| {
                        args["files"]
                            .as_str()
                            .and_then(|s| serde_json::from_str::<Vec<Value>>(s.trim()).ok())
                    });
                let files_slice = parsed_files_owned.as_deref().filter(|a| !a.is_empty());
                let is_stage_only = args["stage_only"].as_bool().unwrap_or(false)
                    || files_slice
                        .map(|arr| arr.iter().any(|it| it["stage_only"].as_bool().unwrap_or(false)))
                        .unwrap_or(false);

                // Vérification cryptographique stricte du SHA-256 vs invariants.lock
                if let Err(e) = verify_invariants_lock(&self.workspace_root, &policy.invariants_file, &policy.lock_file) {
                    return (serde_json::json!({
                        "status": "INTEGRITY_VIOLATION",
                        "error": format!("Arrêt immédiat : Violation de l'intégrité cryptographique du scellement d'invariants : {}", e)
                    }).to_string(), None);
                }

                // Charger le contrat correspondant (optionnel en stage_only, ou auto-inféré par fichier)
                let inv_path = self.workspace_root.join(&policy.invariants_file);
                let inv_content = match std::fs::read_to_string(&inv_path) {
                    Ok(c) => c,
                    Err(e) => return (serde_json::json!({"status": "error", "error": format!("Lecture invariants.json: {}", e)}).to_string(), None),
                };
                let inv_file: InvariantsFile = match serde_json::from_str(&inv_content) {
                    Ok(f) => f,
                    Err(e) => return (serde_json::json!({"status": "error", "error": format!("Parse invariants.json: {}", e)}).to_string(), None),
                };

                let mut target_contract_id = args["target_contract_id"]
                    .as_str()
                    .or_else(|| args["contract_id"].as_str())
                    .unwrap_or("")
                    .to_string();
                if target_contract_id.is_empty() {
                    if let Some(arr) = files_slice {
                        if let Some(cid) = arr.iter().find_map(|it| {
                            it["target_contract_id"]
                                .as_str()
                                .or_else(|| it["contract_id"].as_str())
                                .filter(|s| !s.is_empty())
                        }) {
                            target_contract_id = cid.to_string();
                        }
                    }
                }
                if target_contract_id.is_empty() && !target_file.is_empty() {
                    if let Some(c) = inv_file.contracts.iter().find(|c| c.target_file == target_file) {
                        target_contract_id = c.id.clone();
                    }
                }

                let read_existing_file = |file_rel: &str| -> Result<String, String> {
                    let shadow_candidate = self.workspace_root.join(self.effective_shadow_path(policy)).join(file_rel);
                    let abs_path = if shadow_candidate.is_file() {
                        shadow_candidate
                    } else {
                        self.workspace_root.join(file_rel)
                    };
                    std::fs::read_to_string(&abs_path)
                        .map_err(|e| format!("Édition ciblée impossible sur '{}': {}", file_rel, e))
                };

                let apply_single_edit = |content: &str, file_rel: &str, item: &Value| -> Result<String, String> {
                    if let (Some(sl), Some(el)) = (item["start_line"].as_u64(), item["end_line"].as_u64()) {
                        let rep = item["replacement"]
                            .as_str()
                            .or_else(|| item["patch"].as_str())
                            .unwrap_or("");
                        let mut lines: Vec<&str> = content.split('\n').collect();
                        // Normalize trailing empty line if file ended with \n
                        let had_trailing_nl = content.ends_with('\n');
                        if had_trailing_nl && lines.last() == Some(&"") {
                            lines.pop();
                        }
                        let total = lines.len();
                        let s_idx = (sl as usize).saturating_sub(1);
                        let e_idx = (el as usize).min(total);
                        if sl == 0 || s_idx >= total || e_idx <= s_idx {
                            return Err(format!(
                                "Plage de lignes invalide ({}..={}) sur '{}' ({} lignes).",
                                sl, el, file_rel, total
                            ));
                        }
                        let mut out = Vec::with_capacity(total + 8);
                        out.extend(lines[..s_idx].iter().copied());
                        if !rep.is_empty() {
                            out.push(rep.trim_end_matches('\n'));
                        }
                        out.extend(lines[e_idx..].iter().copied());
                        let mut joined = out.join("\n");
                        if had_trailing_nl && !joined.ends_with('\n') {
                            joined.push('\n');
                        }
                        return Ok(joined);
                    }
                    let target = item["target"].as_str().unwrap_or("");
                    let replacement = item["replacement"].as_str().unwrap_or("");
                    if target.is_empty() {
                        return Err(format!("Édition sur '{}' sans 'target' ni 'start_line'/'end_line'.", file_rel));
                    }
                    match atomic_patch::apply_patch(content, target, replacement) {
                        Ok(patched) => Ok(patched),
                        Err(m) => match m.status {
                            atomic_patch::MatchStatus::Ambiguous => Err(format!(
                                "Bloc 'target' ambigu dans '{}': {}",
                                file_rel,
                                m.context.unwrap_or_default()
                            )),
                            _ => Err(format!(
                                "Bloc 'target' introuvable dans '{}' pour l'édition ciblée. {}",
                                file_rel,
                                m.context.unwrap_or_default()
                            )),
                        },
                    }
                };

                let resolve_patch = |file_rel: &str, raw_patch: &str, item: &Value| -> Result<String, String> {
                    if let Some(edits_arr) = item["edits"].as_array().filter(|a| !a.is_empty()) {
                        let initial = read_existing_file(file_rel)?;
                        let mut cur = initial.clone();
                        for (idx, ed) in edits_arr.iter().enumerate() {
                            cur = apply_single_edit(&cur, file_rel, ed)
                                .map_err(|e| format!("Édition #{}: {}", idx + 1, e))?;
                        }
                        check_rust_delimiters_if_previously_balanced(file_rel, &initial, &cur)?;
                        return Ok(cur);
                    }
                    if (item["start_line"].as_u64().is_some() && item["end_line"].as_u64().is_some())
                        || (item["target"].as_str().map(|s| !s.is_empty()).unwrap_or(false)
                            && item["replacement"].as_str().is_some())
                    {
                        let cur = read_existing_file(file_rel)?;
                        let next = apply_single_edit(&cur, file_rel, item)?;
                        check_rust_delimiters_if_previously_balanced(file_rel, &cur, &next)?;
                        return Ok(next);
                    }
                    if !raw_patch.is_empty() {
                        let trimmed = raw_patch.trim();
                        let lower = trimmed.to_lowercase();
                        if trimmed.len() < 120
                            && (lower == "noop"
                                || lower == "no-op"
                                || lower.starts_with("# no-op")
                                || lower.starts_with("// no-op"))
                        {
                            return Err(format!(
                                "Contenu factice '{}' refusé sur '{}' : pour valider sans écraser le fichier, appelez write_code avec stage_only: false et patch: \"\".",
                                trimmed, file_rel
                            ));
                        }
                        if trimmed.starts_with("*** Begin Patch")
                            || trimmed.starts_with("*** Update File:")
                            || trimmed.starts_with("*** Add File:")
                        {
                            let existing = read_existing_file(file_rel).unwrap_or_default();
                            return apply_begin_patch_hunks(&existing, raw_patch, file_rel);
                        }
                        if trimmed.starts_with("--- ") && trimmed.contains("\n+++ ") && trimmed.contains("\n@@") {
                            return Err(format!(
                                "Format unified diff (`--- / +++ / @@`) non supporté dans `patch` sur '{}'. Utilise `edits`, `start_line`/`end_line` ou `target` + `replacement`.",
                                file_rel
                            ));
                        }
                        if item["append"].as_bool().unwrap_or(false) {
                            let existing = read_existing_file(file_rel).unwrap_or_default();
                            let sep = if !existing.is_empty() && !existing.ends_with('\n') && !raw_patch.starts_with('\n') {
                                "\n"
                            } else {
                                ""
                            };
                            return Ok(format!("{}{}{}", existing, sep, raw_patch));
                        }
                        let existing = read_existing_file(file_rel).unwrap_or_default();
                        if let Err(msg) = check_write_code_clobber(&existing, raw_patch, file_rel) {
                            return Err(msg);
                        }
                        return Ok(raw_patch.to_string());
                    }
                    Ok(String::new())
                };

                // Exécution dans le shadow worktree (mono-fichier ou multi-fichiers atomique via `files`)
                let shadow_rel = self.effective_shadow_path(policy);
                let runner = ShadowRunner::new(&self.workspace_root, &shadow_rel, policy.shadow_env.timeout_ms);
                let shadow_root = self.workspace_root.join(&shadow_rel);
                let stage_into_shadow = || -> Result<Vec<String>, String> {
                    runner.prepare_shadow_worktree()?;
                    if shadow_rel.starts_with(".ide/shadows/") {
                        let active_file = self.workspace_root.join(".ide").join("active_shadow");
                        if let Some(p) = active_file.parent() { let _ = std::fs::create_dir_all(p); }
                        let _ = std::fs::write(&active_file, &shadow_rel);
                    }
                    let mut staged = Vec::new();
                    if let Some(files_arr) = files_slice {
                        for item in files_arr {
                            let raw_f = item["target_file"].as_str().or_else(|| item["path"].as_str()).unwrap_or("");
                            let f_owned = ShadowRunner::normalize_rel_path(&self.workspace_root, raw_f)?;
                            let f = f_owned.as_str();
                            let p = item["patch"].as_str().or_else(|| item["content"].as_str()).unwrap_or("");
                            if !f.is_empty() {
                                let resolved = resolve_patch(f, p, item)?;
                                let dest = shadow_root.join(f);
                                if let Some(parent) = dest.parent() { std::fs::create_dir_all(parent).ok(); }
                                std::fs::write(&dest, resolved).map_err(|e| e.to_string())?;
                                staged.push(f.to_string());
                            }
                        }
                    } else if !target_file.is_empty() {
                        let resolved = resolve_patch(target_file, patch, args)?;
                        let dest = shadow_root.join(target_file);
                        if let Some(parent) = dest.parent() { std::fs::create_dir_all(parent).ok(); }
                        std::fs::write(&dest, resolved).map_err(|e| e.to_string())?;
                        staged.push(target_file.to_string());
                    }
                    Ok(staged)
                };

                if is_stage_only {
                    let staged = match stage_into_shadow() {
                        Ok(s) => s,
                        Err(e) => return (serde_json::json!({"status": "error", "error": e}).to_string(), None),
                    };
                    let staged_line_counts: serde_json::Map<String, Value> = staged
                        .iter()
                        .filter_map(|f| {
                            std::fs::read_to_string(shadow_root.join(f))
                                .ok()
                                .map(|c| (f.clone(), Value::from(c.lines().count())))
                        })
                        .collect();
                    return (serde_json::json!({
                        "status": "STAGED",
                        "staged_files": staged,
                        "staged_total_lines": staged_line_counts,
                        "message": "Fichier(s) écrit(s) dans le shadow actif sans exécution des sondes. Utilise `shadow_check` pour tester ou `shadow_validate_and_merge` / `write_code` (sans `stage_only`) pour valider et fusionner."
                    }).to_string(), None);
                }

                // Si des `mod foo;` sont déjà déclarés dans src/lib.rs ou src/main.rs mais absents du shadow worktree,
                // on stage automatiquement sans lancer `cargo test` (évite les faux échecs E0583 pendant le staging).
                let has_pending_patch = files_slice.is_some()
                    || !patch.is_empty()
                    || args["target"].as_str().is_some()
                    || args["edits"].as_array().is_some();
                if has_pending_patch {
                    if let Ok(staged) = stage_into_shadow() {
                        let missing = missing_declared_rust_modules(&shadow_root, &self.workspace_root);
                        if !missing.is_empty() {
                            return (serde_json::json!({
                                "status": "STAGED_INCOMPLETE_CRATE",
                                "staged_files": staged,
                                "missing_modules": missing,
                                "message": format!(
                                    "Modules Rust déclarés mais encore absents ({}) : écriture stagée dans shadow_worktree sans lancer cargo_test ni compter d'échec. Crée d'abord ces modules.",
                                    missing.join(", ")
                                )
                            }).to_string(), None);
                        }
                    }
                }

                let target_contract = match inv_file.contracts.iter().find(|c| c.id == target_contract_id) {
                    Some(c) => c,
                    None => return (serde_json::json!({
                        "status": "error",
                        "error": format!("Contrat d'invariants '{}' introuvable dans .ide/invariants.json", target_contract_id)
                    }).to_string(), None),
                };

                let exec_result = if let Some(files_arr) = files_slice {
                    let mut owned_pairs: Vec<(String, String)> = Vec::with_capacity(files_arr.len());
                    for item in files_arr {
                        let raw_f = item["target_file"].as_str().or_else(|| item["path"].as_str()).unwrap_or("");
                        let f_owned = match ShadowRunner::normalize_rel_path(&self.workspace_root, raw_f) {
                            Ok(rel) => rel,
                            Err(e) => return (serde_json::json!({"status": "error", "error": e}).to_string(), None),
                        };
                        let f = f_owned.as_str();
                        let p = item["patch"].as_str().or_else(|| item["content"].as_str()).unwrap_or("");
                        if !f.is_empty() {
                            match resolve_patch(f, p, item) {
                                Ok(resolved) => owned_pairs.push((f.to_string(), resolved)),
                                Err(e) => return (serde_json::json!({"status": "error", "error": e}).to_string(), None),
                            }
                        }
                    }
                    let pairs: Vec<(&str, &str)> = owned_pairs.iter().map(|(f, p)| (f.as_str(), p.as_str())).collect();
                    let primary = if !target_file.is_empty() {
                        target_file
                    } else {
                        pairs.first().map(|(f, _)| *f).unwrap_or("")
                    };
                    runner.execute_contract_patches(target_contract, &pairs, primary)
                } else if patch.is_empty() && args["target"].as_str().is_none() {
                    // Validation pure de ce qui est déjà stagé dans le shadow worktree
                    runner.execute_contract_patches(target_contract, &[], target_file)
                } else {
                    let resolved_patch = match resolve_patch(target_file, patch, args) {
                        Ok(p) => p,
                        Err(e) => return (serde_json::json!({"status": "error", "error": e}).to_string(), None),
                    };
                    runner.execute_contract_patch(target_contract, target_file, &resolved_patch)
                };

                if exec_result.success {
                    // Réinitialiser les échecs consécutifs pour les sondes de ce contrat
                    for p in &target_contract.probes {
                        failure_counts.remove(&p.probe_id);
                    }
                    let merged_files = runner.list_shadow_staged_files();
                    let _ = runner.cleanup_shadow_worktree();
                    let _ = std::fs::remove_file(self.workspace_root.join(".ide").join("active_shadow"));
                    let _ = std::fs::remove_file(self.workspace_root.join(".ide").join("SESSION_HANDOFF.md"));
                    record_passed_contracts(&self.workspace_root, &inv_file, &target_contract_id, target_file, &merged_files);
                    self.run_ide_hooks("post_write_code");
                    (serde_json::json!({
                        "status": "SUCCESS",
                        "contract_id": target_contract_id,
                        "merged_to_workspace": true,
                        "message": format!("Patch validé avec succès sur 100% des sondes et fusionné dans le projet réel ({})", target_file),
                        "probes": exec_result.probes
                    }).to_string(), None)
                } else {
                    // Échec d'au moins une sonde : trouver la sonde défaillante et incrémenter son compteur
                    let mut failed_probe_id = String::new();
                    for p in &exec_result.probes {
                        if !p.passed {
                            failed_probe_id = p.probe_id.clone();
                            let count = failure_counts.entry(p.probe_id.clone()).or_insert(0);
                            *count += 1;
                            break;
                        }
                    }

                    let cur_count = if !failed_probe_id.is_empty() {
                        *failure_counts.get(&failed_probe_id).unwrap_or(&1)
                    } else { 1 };

                    if cur_count >= policy.guardrails.max_consecutive_failures {
                        let alert_msg = format!(
                            "SEUIL CRITIQUE ATTEINT : {} échecs consécutifs sur la sonde '{}'. Appelle 'ask_architect' pour obtenir un plan de déblocage, ou 'ask_user_question' pour demander explicitement à l'utilisateur dans le chat comment poursuivre.",
                            cur_count, failed_probe_id
                        );
                        (serde_json::json!({
                            "status": "FAILURE_THRESHOLD_EXCEEDED",
                            "consecutive_failures": cur_count,
                            "failed_probe_id": failed_probe_id,
                            "failure_reason": exec_result.failure_reason,
                            "probes": exec_result.probes,
                            "directive": alert_msg
                        }).to_string(), None)
                    } else {
                        let architect_advice = if cur_count == 2 && self.resolve_architect_pair().is_some() {
                            let err_txt = exec_result.failure_reason.as_deref().unwrap_or("");
                            let raw_res = self.tool_ask_architect(&serde_json::json!({
                                "problem": format!("2 échecs consécutifs sur la sonde '{}' (contrat {}, fichier '{}'). Donne la correction exacte pour débloquer immédiatement.", failed_probe_id, target_contract_id, target_file),
                                "error_output": err_txt,
                                "tried": format!("write_code sur {}", target_file)
                            }));
                            serde_json::from_str::<Value>(&raw_res)
                                .ok()
                                .and_then(|v| v["guidance"].as_str().or_else(|| v["advice"].as_str()).map(|s| s.to_string()))
                        } else {
                            None
                        };
                        (serde_json::json!({
                            "status": "PROBE_FAILED",
                            "consecutive_failures": cur_count,
                            "failed_probe_id": failed_probe_id,
                            "failure_reason": exec_result.failure_reason,
                            "probes": exec_result.probes,
                            "architect_advice": architect_advice,
                            "message": "Le patch a échoué en sandbox shadow worktree (tes fichiers restent conservés dans .ide/shadow_worktree pour correction ciblée ; le projet réel est intact)."
                        }).to_string(), None)
                    }
                }
            }

            // 2a. add_invariant (Formulaire plat — Mode 3 Architecture)
            "add_invariant" => {
                let inv_path = self.workspace_root.join(&policy.invariants_file);
                if let Some(parent) = inv_path.parent() {
                    std::fs::create_dir_all(parent).ok();
                }
                let mut inv_val: serde_json::Value = std::fs::read_to_string(&inv_path)
                    .ok()
                    .and_then(|s| serde_json::from_str(&s).ok())
                    .unwrap_or_else(|| serde_json::json!({
                        "schema_version": "1.0",
                        "project_id": self.workspace_root.file_name().and_then(|n| n.to_str()).unwrap_or("project"),
                        "contracts": []
                    }));

                let existing_len = inv_val["contracts"].as_array().map(|a| a.len()).unwrap_or(0);
                let cid = args["id"].as_str().filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| format!("C{}", existing_len + 1));
                let title = args["title"].as_str().unwrap_or(&cid).to_string();
                let statement = args["statement"].as_str().or_else(|| args["description"].as_str()).unwrap_or(&title).to_string();
                let target_file = args["target_file"].as_str().unwrap_or("src/lib.rs").to_string();
                let test_query = args["test_query"].as_str().or_else(|| args["query"].as_str()).unwrap_or(&title).to_string();
                let runner = args["runner"].as_str().filter(|r| *r == "cargo_test" || *r == "static").unwrap_or("cargo_test").to_string();
                let criticality = args["criticality"].as_str().unwrap_or("high").to_string();

                let contract = serde_json::json!({
                    "id": cid,
                    "title": title,
                    "statement": statement,
                    "criticality": criticality,
                    "target_file": target_file,
                    "probes": [{
                        "probe_id": format!("{}-P1", cid),
                        "runner": runner,
                        "query": test_query,
                        "command": serde_json::Value::Null,
                        "expect": "pass"
                    }]
                });
                if let Some(arr) = inv_val.get_mut("contracts").and_then(|c| c.as_array_mut()) {
                    if let Some(pos) = arr.iter().position(|c| c["id"].as_str() == Some(cid.as_str())) {
                        arr[pos] = contract;
                    } else {
                        arr.push(contract);
                    }
                }
                let total = inv_val["contracts"].as_array().map(|a| a.len()).unwrap_or(0);
                let json_str = serde_json::to_string_pretty(&inv_val).unwrap_or_default();
                crate::governance::invariants::set_file_readonly(&inv_path, false).ok();
                if let Err(e) = std::fs::write(&inv_path, &json_str) {
                    return (serde_json::json!({
                        "status": "error",
                        "error": format!("Écriture .ide/invariants.json échouée: {}", e)
                    }).to_string(), None);
                }
                let sha256 = crate::governance::invariants::sha256_hex(json_str.as_bytes());
                return (serde_json::json!({
                    "status": "ok",
                    "contract_id": cid,
                    "total_contracts": total,
                    "sha256": sha256,
                    "message": "Contract persisted in .ide/invariants.json. Call request_architecture_review when all contracts are ready."
                }).to_string(), None);
            }

            // 2. submit_invariants (Mode 3 Architecture)
            "submit_invariants" => {
                let mut invariants_val = args["invariants"].clone();
                if let Some(obj) = invariants_val.as_object_mut() {
                    if !obj.contains_key("schema_version") {
                        obj.insert("schema_version".into(), serde_json::json!("1.0"));
                    }
                    if let Some(contracts) = obj.get_mut("contracts").and_then(|c| c.as_array_mut()) {
                        for (c_idx, c) in contracts.iter_mut().enumerate() {
                            if let Some(c_obj) = c.as_object_mut() {
                                let cid = c_obj.get("id").and_then(|v| v.as_str()).map(|s| s.to_string()).unwrap_or_else(|| format!("C{}", c_idx + 1));
                                if !c_obj.contains_key("title") {
                                    if let Some(name) = c_obj.get("name").cloned() {
                                        c_obj.insert("title".into(), name);
                                    } else {
                                        c_obj.insert("title".into(), serde_json::json!(cid));
                                    }
                                }
                                if !c_obj.contains_key("statement") {
                                    if let Some(desc) = c_obj.get("description").cloned() {
                                        c_obj.insert("statement".into(), desc);
                                    }
                                }
                                if !c_obj.contains_key("probes") {
                                    if let Some(probs) = c_obj.remove("probs") {
                                        c_obj.insert("probes".into(), probs);
                                    }
                                }
                                let default_target = c_obj.get("target_file").and_then(|v| v.as_str()).unwrap_or("src/lib.rs").to_string();
                                if let Some(syms) = c_obj.get_mut("symbols").and_then(|s| s.as_array_mut()) {
                                    for sym in syms.iter_mut() {
                                        if let Some(s) = sym.as_str().map(|s| s.to_string()) {
                                            *sym = serde_json::json!({
                                                "name": s,
                                                "kind": "function",
                                                "file": default_target
                                            });
                                        }
                                    }
                                }
                                if let Some(probes) = c_obj.get_mut("probes").and_then(|p| p.as_array_mut()) {
                                    for (p_idx, p) in probes.iter_mut().enumerate() {
                                        if let Some(s) = p.as_str().map(|s| s.to_string()) {
                                            let is_static = s.starts_with("static");
                                            let q = s.trim_start_matches("cargo test ").trim_start_matches("test::").trim().to_string();
                                            *p = serde_json::json!({
                                                "probe_id": format!("{}-P{}", cid, p_idx + 1),
                                                "kind": "unit",
                                                "target_file": default_target,
                                                "test_query": q,
                                                "runner": if is_static { "static" } else { "cargo_test" },
                                                "expected": "pass"
                                            });
                                        }
                                        if let Some(p_obj) = p.as_object_mut() {
                                            if !p_obj.contains_key("probe_id") {
                                                let pid = p_obj.get("id").and_then(|v| v.as_str()).map(|s| s.to_string())
                                                    .unwrap_or_else(|| format!("{}-P{}", cid, p_idx + 1));
                                                p_obj.insert("probe_id".into(), serde_json::json!(pid));
                                            }
                                            if !p_obj.contains_key("test_query") {
                                                if let Some(q) = p_obj.get("query").cloned() {
                                                    p_obj.insert("test_query".into(), q);
                                                }
                                            }
                                            if !p_obj.contains_key("target_file") {
                                                p_obj.insert("target_file".into(), serde_json::json!(default_target));
                                            }
                                            if !p_obj.contains_key("runner") {
                                                let kind = p_obj.get("kind").and_then(|v| v.as_str()).unwrap_or("");
                                                let r = if kind.contains("static") { "static" } else { "cargo_test" };
                                                p_obj.insert("runner".into(), serde_json::json!(r));
                                            } else if let Some(r) = p_obj.get("runner").and_then(|v| v.as_str()).map(|s| s.to_string()) {
                                                if r.contains('|') {
                                                    let fixed = if r.contains("cargo_test") { "cargo_test" } else { "static" };
                                                    p_obj.insert("runner".into(), serde_json::json!(fixed));
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                let invariants_val = &invariants_val;
                if let Err(e) = serde_json::from_value::<InvariantsFile>(invariants_val.clone()) {
                    return (serde_json::json!({
                        "status": "error",
                        "error": format!("Schéma InvariantsFile invalide: {}.", e),
                        "expected_schema": {
                            "project_id": "string",
                            "contracts": [{
                                "id": "C1",
                                "title": "string",
                                "statement": "string",
                                "criticality": "critical|high|medium",
                                "target_file": "path/to/file.rs",
                                "probes": [{
                                    "probe_id": "C1-P1",
                                    "runner": "cargo_test|cli|static",
                                    "query": "test_name_or_regex_or_null",
                                    "command": "cli_cmd_or_null",
                                    "expect": "pass"
                                }]
                            }]
                        }
                    }).to_string(), None);
                }
                let inv_path = self.workspace_root.join(&policy.invariants_file);
                if let Some(parent) = inv_path.parent() {
                    std::fs::create_dir_all(parent).ok();
                }

                // Déverrouiller temporairement si existant
                crate::governance::invariants::set_file_readonly(&inv_path, false).ok();
                match serde_json::to_string_pretty(invariants_val) {
                    Ok(json_str) => match std::fs::write(&inv_path, &json_str) {
                        Ok(_) => {
                            let hash = crate::governance::invariants::sha256_hex(json_str.as_bytes());
                            (serde_json::json!({
                                "status": "submitted",
                                "file": policy.invariants_file,
                                "sha256": hash,
                                "message": "Invariants enregistrés dans .ide/invariants.json. Vous devez maintenant appeler 'request_architecture_review' pour soumettre à l'approbation humaine."
                            }).to_string(), None)
                        }
                        Err(e) => (serde_json::json!({"status": "error", "error": format!("Écriture invariants: {}", e)}).to_string(), None),
                    },
                    Err(e) => (serde_json::json!({"status": "error", "error": format!("Sérialisation invariants: {}", e)}).to_string(), None),
                }
            }

            // 3. request_architecture_review (Interruption asynchrone pour revue humaine)
            "request_architecture_review" => {
                let summary = args["summary"].as_str().unwrap_or("");
                if !summary.trim().is_empty() {
                    let roadmap_path = self.workspace_root.join(".ide/ARCHITECTURE_ROADMAP.md");
                    if let Some(parent) = roadmap_path.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    let _ = std::fs::write(&roadmap_path, summary);
                    if self.is_real_worker_local() {
                        let _ = shard_roadmap_to_steps(&self.workspace_root, summary);
                    }
                }
                let inv_path = self.workspace_root.join(&policy.invariants_file);
                if !inv_path.is_file() {
                    return (serde_json::json!({
                        "status": "error",
                        "error": "Aucun fichier .ide/invariants.json trouvé : appelle d'abord l'outil `add_invariant` (vrai appel d'outil JSON, pas du texte libre) avant `request_architecture_review`."
                    }).to_string(), None);
                }
                let computed_hash = std::fs::read(&inv_path)
                    .ok()
                    .map(|bytes| crate::governance::invariants::sha256_hex(&bytes))
                    .unwrap_or_default();
                let hash = if !computed_hash.is_empty() {
                    computed_hash
                } else {
                    args["invariants_hash"].as_str().unwrap_or("").to_string()
                };
                let modal_summary = if summary.chars().count() > 4_000 {
                    let head: String = summary.chars().take(4_000).collect();
                    format!("{}\n\n*(Feuille de route complète enregistrée dans `.ide/ARCHITECTURE_ROADMAP.md`)*", head)
                } else {
                    summary.to_string()
                };
                (serde_json::json!({
                    "status": "awaiting_approval",
                    "action": "architecture_review",
                    "summary": modal_summary,
                    "invariants_hash": hash,
                    "message": "Revue d'architecture demandée. En attente de confirmation humaine dans l'UI Earnest IDE..."
                }).to_string(), Some("AwaitingArchitectureReview".to_string()))
            }

            // 4. query_invariants (Mode 2)
            "query_invariants" => {
                let target = args["target_file_or_symbol"].as_str().or_else(|| args["contract_id"].as_str()).unwrap_or("");
                let inv_path = self.workspace_root.join(&policy.invariants_file);
                if !inv_path.exists() {
                    return (serde_json::json!({"status": "not_found", "message": "Aucun fichier invariants.json trouvé"}).to_string(), None);
                }
                match std::fs::read_to_string(&inv_path) {
                    Ok(content) => {
                        let inv_file: Result<InvariantsFile, _> = serde_json::from_str(&content);
                        match inv_file {
                            Ok(f) => {
                                if target.is_empty() {
                                    (serde_json::json!({
                                        "status": "success",
                                        "project_id": f.project_id,
                                        "contracts": f.contracts
                                    }).to_string(), None)
                                } else {
                                    let matched: Vec<_> = f.contracts.into_iter().filter(|c| {
                                        c.id == target || c.target_file == target || c.symbols.iter().any(|s| s.name == target)
                                    }).collect();
                                    (serde_json::json!({
                                        "status": "success",
                                        "query": target,
                                        "matched_contracts": matched
                                    }).to_string(), None)
                                }
                            }
                            Err(e) => (serde_json::json!({"status": "error", "error": format!("Parse: {}", e)}).to_string(), None),
                        }
                    }
                    Err(e) => (serde_json::json!({"status": "error", "error": format!("Lecture: {}", e)}).to_string(), None),
                }
            }

            // 5. request_contract_mutation (Autonomie Architecte si bicéphale + autonomie étendue, sinon HITL)
            "request_contract_mutation" => {
                let contract_id = args["target_contract_id"].as_str().or_else(|| args["contract_id"].as_str()).unwrap_or("");
                let reason = args["reason"].as_str().or_else(|| args["justification"].as_str()).unwrap_or("");
                let diff = args["diff"].as_str().unwrap_or("");
                let updated_probes = args.get("updated_probes").filter(|v| !v.is_null());
                match self.try_architect_autonomous_mutation(contract_id, reason, diff, updated_probes, policy) {
                    Ok((res_json, interrupt)) => (res_json, interrupt),
                    Err(escalate_note) => {
                        let combined_reason = if escalate_note.is_empty() {
                            reason.to_string()
                        } else {
                            format!("{}\n\n[Escalade Architecte] {}", reason, escalate_note)
                        };
                        let architect_opinion = self.review_mutation_for_human(contract_id, reason, diff);
                        (serde_json::json!({
                            "status": "awaiting_approval",
                            "action": "contract_mutation",
                            "target_contract_id": contract_id,
                            "reason": combined_reason,
                            "diff": diff,
                            "updated_probes": updated_probes,
                            "architect_opinion": architect_opinion,
                            "message": "Demande de mutation de contrat soumise. En attente de confirmation humaine dans l'UI..."
                        }).to_string(), Some("AwaitingContractMutation".to_string()))
                    }
                }
            }

            // === OUTILS STANDARDS ===
            "ask_user_question" => {
                let question = args["question"].as_str().unwrap_or("").trim();
                if question.is_empty() {
                    return (
                        serde_json::json!({"status": "error", "error": "Paramètre 'question' vide"}).to_string(),
                        None,
                    );
                }
                let mut md = format!("❓ **Clarification souhaitée**\n\n{}", question);
                if let Some(opts) = args["options"].as_array() {
                    let valid_opts: Vec<&str> = opts
                        .iter()
                        .filter_map(|v| v.as_str().map(str::trim))
                        .filter(|s| !s.is_empty())
                        .collect();
                    if !valid_opts.is_empty() {
                        md.push_str("\n\n");
                        for (idx, opt) in valid_opts.iter().enumerate() {
                            md.push_str(&format!("{}. {}\n", idx + 1, opt));
                        }
                    }
                }
                (md.trim_end().to_string(), Some("user_question".to_string()))
            }
            "web_search" => {
                let query = args["query"].as_str().unwrap_or("");
                let max = args["max_results"].as_u64().unwrap_or(5) as usize;
                match search_web(query, max) {
                    Ok(res) => (res.to_string(), None),
                    Err(e) => (serde_json::json!({"status": "error", "error": e}).to_string(), None),
                }
            }
            "fact_check" => {
                let query = args["query"].as_str().unwrap_or("");
                let max = args["max_results"].as_u64().unwrap_or(3) as usize;
                let deep_fetch = args["deep_fetch"].as_bool().unwrap_or(true);
                let synthesize = args["synthesize"].as_bool().unwrap_or(true);
                let router_opt = if synthesize { Some(self.router) } else { None };
                match crate::tools::web::fact_check(query, max, deep_fetch, router_opt) {
                    Ok(res) => (res.to_string(), None),
                    Err(e) => (serde_json::json!({"status": "error", "error": e}).to_string(), None),
                }
            }
            "web_fetch" => {
                let url = args["url"].as_str().unwrap_or("");
                let max = args["max_chars"].as_u64().unwrap_or(6000) as usize;
                match fetch_web_page(url, max) {
                    Ok(res) => (res.to_string(), None),
                    Err(e) => (serde_json::json!({"status": "error", "error": e}).to_string(), None),
                }
            }
            "shadow_check" => {
                let filter = args["filter"].as_str();
                let check_only = args["check_only"].as_bool().unwrap_or(false);
                let clippy = args["clippy"].as_bool().unwrap_or(false);
                let shadow_rel = self.effective_shadow_path(policy);
                let runner = ShadowRunner::new(&self.workspace_root, &shadow_rel, policy.shadow_env.timeout_ms);
                let manifest_path = args["manifest_path"].as_str();
                match runner.run_shadow_check_with_manifest(filter, check_only, clippy, manifest_path) {
                    Ok(res) => {
                        let status = res["status"].as_str().unwrap_or("unknown");
                        let cmd = res["command"].as_str().unwrap_or("");
                        let code = res["exit_code"].as_i64().unwrap_or(-1);
                        let stdout = res["stdout"].as_str().unwrap_or("");
                        let stderr = res["stderr"].as_str().unwrap_or("");
                        let staged = runner.list_shadow_staged_files();
                        let summary_tail: String = format!("{}\n{}", stdout, stderr)
                            .lines()
                            .filter(|l| {
                                l.contains("test result:")
                                    || l.contains("FAILED")
                                    || l.contains(" ... ok")
                                    || l.contains("error[")
                                    || l.contains("panicked at")
                            })
                            .take(18)
                            .collect::<Vec<_>>()
                            .join("\n");
                        let handoff = format!(
                            "# Session Handoff (auto)\n- Dernier shadow_check: `{status}` (exit `{code}`)\n- Commande: `{cmd}`\n- Fichiers stagés ({}): {}\n\n## Extrait brut\n```\n{}\n```\n",
                            staged.len(),
                            staged.join(", "),
                            summary_tail
                        );
                        let handoff_path = self.workspace_root.join(".ide").join("SESSION_HANDOFF.md");
                        if let Some(parent) = handoff_path.parent() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                        let _ = std::fs::write(&handoff_path, handoff);
                        (res.to_string(), None)
                    }
                    Err(e) => (serde_json::json!({"status": "error", "error": e}).to_string(), None),
                }
            }
            "shadow_copy" => {
                let raw_from = args["from_path"].as_str().unwrap_or("");
                let raw_to = args["to_path"].as_str().unwrap_or("");
                let from_rel = match ShadowRunner::normalize_rel_path(&self.workspace_root, raw_from) {
                    Ok(r) => r,
                    Err(e) => return (serde_json::json!({"status": "error", "error": e}).to_string(), None),
                };
                let to_rel = match ShadowRunner::normalize_rel_path(&self.workspace_root, raw_to) {
                    Ok(r) => r,
                    Err(e) => return (serde_json::json!({"status": "error", "error": e}).to_string(), None),
                };
                let shadow_rel = self.effective_shadow_path(policy);
                let runner = ShadowRunner::new(&self.workspace_root, &shadow_rel, policy.shadow_env.timeout_ms);
                if let Err(e) = runner.prepare_shadow_worktree() {
                    return (serde_json::json!({"status": "error", "error": e}).to_string(), None);
                }
                if shadow_rel.starts_with(".ide/shadows/") {
                    let active_file = self.workspace_root.join(".ide").join("active_shadow");
                    if let Some(p) = active_file.parent() { let _ = std::fs::create_dir_all(p); }
                    let _ = std::fs::write(&active_file, &shadow_rel);
                }
                let shadow_root = self.workspace_root.join(&shadow_rel);
                let clean_from = strip_shadow_prefix(&from_rel, &shadow_rel);
                let clean_to = strip_shadow_prefix(&to_rel, &shadow_rel);
                let src_shadow = shadow_root.join(&clean_from);
                let src_path = if src_shadow.is_file() { src_shadow } else { self.workspace_root.join(&clean_from) };
                if !src_path.is_file() {
                    return (serde_json::json!({"status": "error", "error": format!("Fichier source introuvable: {}", from_rel)}).to_string(), None);
                }
                let dst_path = shadow_root.join(&clean_to);
                if let Some(parent) = dst_path.parent() {
                    std::fs::create_dir_all(parent).ok();
                }
                let same_file = src_path == dst_path
                    || (src_path.canonicalize().ok().zip(dst_path.canonicalize().ok()).map_or(false, |(a, b)| a == b));
                if same_file {
                    let bytes = std::fs::metadata(&src_path).map(|m| m.len()).unwrap_or(0);
                    return (serde_json::json!({
                        "status": "STAGED",
                        "from": clean_from,
                        "to": clean_to,
                        "bytes": bytes,
                        "message": "Fichier déjà présent dans le shadow actif (aucune copie nécessaire)."
                    }).to_string(), None);
                }
                match std::fs::copy(&src_path, &dst_path) {
                    Ok(bytes) => (serde_json::json!({
                        "status": "STAGED",
                        "from": clean_from,
                        "to": clean_to,
                        "bytes": bytes,
                        "message": "Fichier copié dans le shadow actif sans consommer de tokens. Vous pouvez l'éditer avec write_code (target/replacement) ou le valider."
                    }).to_string(), None),
                    Err(e) => (serde_json::json!({"status": "error", "error": e.to_string()}).to_string(), None),
                }
            }
            "shadow_validate_and_merge" => {
                let target_contract_id = args["target_contract_id"].as_str().or_else(|| args["contract_id"].as_str()).unwrap_or("");
                if let Err(e) = verify_invariants_lock(&self.workspace_root, &policy.invariants_file, &policy.lock_file) {
                    return (serde_json::json!({
                        "status": "INTEGRITY_VIOLATION",
                        "error": format!("Arrêt immédiat : Violation de l'intégrité cryptographique du scellement d'invariants : {}", e)
                    }).to_string(), None);
                }
                let inv_path = self.workspace_root.join(&policy.invariants_file);
                let inv_content = match std::fs::read_to_string(&inv_path) {
                    Ok(c) => c,
                    Err(e) => return (serde_json::json!({"status": "error", "error": format!("Lecture invariants.json: {}", e)}).to_string(), None),
                };
                let inv_file: InvariantsFile = match serde_json::from_str(&inv_content) {
                    Ok(f) => f,
                    Err(e) => return (serde_json::json!({"status": "error", "error": format!("Parse invariants.json: {}", e)}).to_string(), None),
                };
                let target_contract = match inv_file.contracts.iter().find(|c| c.id == target_contract_id) {
                    Some(c) => c,
                    None => return (serde_json::json!({
                        "status": "error",
                        "error": format!("Contrat d'invariants '{}' introuvable dans .ide/invariants.json", target_contract_id)
                    }).to_string(), None),
                };
                let raw_target_file = args["target_file"].as_str().unwrap_or(&target_contract.target_file);
                let target_file = match ShadowRunner::normalize_rel_path(&self.workspace_root, raw_target_file) {
                    Ok(rel) => rel,
                    Err(e) => return (serde_json::json!({"status": "error", "error": e}).to_string(), None),
                };
                let shadow_rel = self.effective_shadow_path(policy);
                let runner = ShadowRunner::new(&self.workspace_root, &shadow_rel, policy.shadow_env.timeout_ms);
                let exec_result = runner.execute_contract_patches(target_contract, &[], &target_file);
                if exec_result.success {
                    for p in &target_contract.probes {
                        failure_counts.remove(&p.probe_id);
                    }
                    let merged_files = runner.list_shadow_staged_files();
                    let _ = runner.cleanup_shadow_worktree();
                    let _ = std::fs::remove_file(self.workspace_root.join(".ide").join("active_shadow"));
                    let _ = std::fs::remove_file(self.workspace_root.join(".ide").join("SESSION_HANDOFF.md"));
                    record_passed_contracts(&self.workspace_root, &inv_file, &target_contract_id, &target_file, &merged_files);
                    self.run_ide_hooks("post_write_code");
                    (serde_json::json!({
                        "status": "SUCCESS",
                        "contract_id": target_contract_id,
                        "merged_to_workspace": true,
                        "message": "Fichiers shadow validés à 100% et matérialisés dans le projet réel sans coût token.",
                        "probes": exec_result.probes
                    }).to_string(), None)
                } else {
                    let mut failed_probe_id = String::new();
                    for p in &exec_result.probes {
                        if !p.passed {
                            failed_probe_id = p.probe_id.clone();
                            let count = failure_counts.entry(p.probe_id.clone()).or_insert(0);
                            *count += 1;
                            break;
                        }
                    }
                    let cur_count = if !failed_probe_id.is_empty() { *failure_counts.get(&failed_probe_id).unwrap_or(&1) } else { 1 };
                    let architect_advice = if cur_count == 2 && self.resolve_architect_pair().is_some() {
                        let err_txt = exec_result.failure_reason.as_deref().unwrap_or("");
                        let raw_res = self.tool_ask_architect(&serde_json::json!({
                            "problem": format!("2 échecs consécutifs sur la sonde '{}' lors de shadow_validate_and_merge (contrat {}). Donne la correction exacte.", failed_probe_id, target_contract_id),
                            "error_output": err_txt,
                            "tried": format!("shadow_validate_and_merge {}", target_contract_id)
                        }));
                        serde_json::from_str::<Value>(&raw_res)
                            .ok()
                            .and_then(|v| v["advice"].as_str().map(|s| s.to_string()))
                    } else {
                        None
                    };
                    (serde_json::json!({
                        "status": if cur_count >= policy.guardrails.max_consecutive_failures { "FAILURE_THRESHOLD_EXCEEDED" } else { "PROBE_FAILED" },
                        "consecutive_failures": cur_count,
                        "failed_probe_id": failed_probe_id,
                        "failure_reason": exec_result.failure_reason,
                        "probes": exec_result.probes,
                        "architect_advice": architect_advice,
                        "message": "Validation shadow échouée (fichiers conservés dans .ide/shadow_worktree). Utilisez `shadow_check` ou corrigez directement avec `write_code` (`edits`/`target`)."
                    }).to_string(), None)
                }
            }
            "read_file" | "grep_search" | "list_files" | "atlas_query" => {
                (Self::exec_readonly_tool(&self.workspace_root, name, args, policy), None)
            }
            "finish_task" => {
                let summary = args["summary"].as_str().unwrap_or("").trim();
                if summary.is_empty() {
                    (serde_json::json!({
                        "status": "error",
                        "error": "champ 'summary' requis pour finish_task"
                    }).to_string(), None)
                } else {
                    (summary.to_string(), Some("finish_task".to_string()))
                }
            }
            "mcp_list_tools" => (self.tool_mcp_list_tools(args), None),
            "mcp_call_tool" => (self.tool_mcp_call_tool(args), None),
            "earnest_doctor" => (self.tool_earnest_doctor(args), None),
            "register_hook" => (self.tool_register_hook(args), None),
            "list_hooks" => (self.tool_list_hooks(), None),
            "remove_hook" => (self.tool_remove_hook(args), None),
            "register_slash_command" => (self.tool_register_slash_command(args), None),
            "list_slash_commands" => (self.tool_list_slash_commands(), None),
            "remove_slash_command" => (self.tool_remove_slash_command(args), None),
            "spawn_subagent" => (self.tool_spawn_subagent(args), None),
            "spawn_subagents_batch" => (self.tool_spawn_subagents_batch(args), None),
            "delegate_worker_batch" => (self.tool_delegate_worker_batch(args, policy), None),
            "ask_architect" => (self.tool_ask_architect(args), None),
            "delegate_to_worker" => {
                if policy.mode != GovernanceMode::Normal {
                    return (serde_json::json!({
                        "status": "error",
                        "error": "'delegate_to_worker' est réservé au Mode 1 (Normal) Bicéphale."
                    }).to_string(), None);
                }
                let brief = args["brief"].as_str().unwrap_or("").trim();
                if brief.is_empty() {
                    return (serde_json::json!({"status": "error", "error": "champ 'brief' requis"}).to_string(), None);
                }
                let target_files = args["target_files"].as_str().unwrap_or("").trim().to_string();
                let verification_cmd = args["verification_cmd"].as_str().unwrap_or("").trim().to_string();
                let worker_model = self.resolve_architect_pair().map(|(_, r)| r).unwrap_or_default();
                let payload = serde_json::json!({
                    "status": "awaiting_approval",
                    "action": "mode1_delegate",
                    "brief": brief,
                    "target_files": target_files,
                    "verification_cmd": verification_cmd,
                    "worker_model": worker_model,
                    "message": "Cadrage terminé. En attente de confirmation pour déléguer l'exécution autonome au modèle Worker."
                });
                (payload.to_string(), Some("mode1_delegate".to_string()))
            }
            "edit_file" => {
                if policy.mode == GovernanceMode::Architecture {
                    return (serde_json::json!({
                        "status": "error",
                        "error": "Outil 'edit_file' strictement interdit en Mode 3 Architecture. Vous devez uniquement formaliser les invariants avec 'submit_invariants' et 'request_architecture_review'."
                    }).to_string(), None);
                }
                let path = args["path"].as_str().unwrap_or("");
                let (resolved, shadow_rel_opt) = if policy.mode == GovernanceMode::Constrained {
                    if let Err(e) = verify_invariants_lock(&self.workspace_root, &policy.invariants_file, &policy.lock_file) {
                        return (serde_json::json!({
                            "status": "INTEGRITY_VIOLATION",
                            "error": format!("Arrêt immédiat : Violation de l'intégrité cryptographique du scellement d'invariants : {}", e)
                        }).to_string(), None);
                    }
                    let clean_rel = match ShadowRunner::normalize_rel_path(&self.workspace_root, path) {
                        Ok(r) if !r.is_empty() => r,
                        Ok(_) => return (serde_json::json!({"status": "error", "error": "Chemin 'path' vide."}).to_string(), None),
                        Err(e) => return (serde_json::json!({"status": "error", "error": e}).to_string(), None),
                    };
                    if clean_rel.starts_with(".ide/") || matches!(clean_rel.as_str(), "invariants.json" | "invariants.lock") {
                        return (serde_json::json!({"status": "error", "error": format!("Modification interdite en Mode 2 : '{}'", clean_rel)}).to_string(), None);
                    }
                    let shadow_rel = self.effective_shadow_path(policy);
                    let runner = ShadowRunner::new(&self.workspace_root, &shadow_rel, policy.shadow_env.timeout_ms);
                    if let Err(e) = runner.prepare_shadow_worktree() {
                        return (serde_json::json!({"status": "error", "error": format!("Initialisation shadow worktree: {}", e)}).to_string(), None);
                    }
                    if shadow_rel.starts_with(".ide/shadows/") {
                        let active_file = self.workspace_root.join(".ide").join("active_shadow");
                        if let Some(p) = active_file.parent() { let _ = std::fs::create_dir_all(p); }
                        let _ = std::fs::write(&active_file, &shadow_rel);
                    }
                    let dst = self.workspace_root.join(&shadow_rel).join(&clean_rel);
                    if let Some(parent) = dst.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    (dst, Some(clean_rel))
                } else {
                    let dst = if Path::new(path).is_absolute() {
                        PathBuf::from(path)
                    } else {
                        self.workspace_root.join(path)
                    };
                    (dst, None)
                };
                let target = args["target"].as_str().unwrap_or("");
                let replacement = args["replacement"].as_str().unwrap_or("");
                let result = if let Some(arr) = args["edits"].as_array() {
                    let parsed: Vec<(String, String)> = arr
                        .iter()
                        .map(|item| {
                            let t = item["target"]
                                .as_str()
                                .or_else(|| item["old_string"].as_str())
                                .or_else(|| item["old_str"].as_str())
                                .unwrap_or("")
                                .to_string();
                            let r = item["replacement"]
                                .as_str()
                                .or_else(|| item["new_string"].as_str())
                                .or_else(|| item["new_str"].as_str())
                                .unwrap_or("")
                                .to_string();
                            (t, r)
                        })
                        .collect();
                    crate::tools::fs::edit_file_multi(resolved.to_str().unwrap_or(path), &parsed)
                } else {
                    edit_file(resolved.to_str().unwrap_or(path), target, replacement)
                };
                match result {
                    Ok(mut res) => {
                        if let Some(clean_rel) = shadow_rel_opt {
                            if let Some(obj) = res.as_object_mut() {
                                obj.insert("sandbox".to_string(), serde_json::json!("shadow"));
                                obj.insert("path".to_string(), serde_json::json!(clean_rel));
                                obj.insert("note".to_string(), serde_json::json!("Modifié dans le shadow worktree (isolé). Valide et fusionne avec shadow_check / shadow_validate_and_merge."));
                            }
                        }
                        (res.to_string(), None)
                    }
                    Err(e) => (serde_json::json!({"status": "error", "error": e}).to_string(), None),
                }
            }
            "write_file" => {
                if policy.mode == GovernanceMode::Architecture {
                    return (serde_json::json!({
                        "status": "error",
                        "error": "Outil 'write_file' strictement interdit en Mode 3 Architecture. Zéro écriture de code autorisée avant scellement formel des invariants."
                    }).to_string(), None);
                }
                let path = args["path"].as_str().unwrap_or("");
                let (resolved, shadow_rel_opt) = if policy.mode == GovernanceMode::Constrained {
                    if let Err(e) = verify_invariants_lock(&self.workspace_root, &policy.invariants_file, &policy.lock_file) {
                        return (serde_json::json!({
                            "status": "INTEGRITY_VIOLATION",
                            "error": format!("Arrêt immédiat : Violation de l'intégrité cryptographique du scellement d'invariants : {}", e)
                        }).to_string(), None);
                    }
                    let clean_rel = match ShadowRunner::normalize_rel_path(&self.workspace_root, path) {
                        Ok(r) if !r.is_empty() => r,
                        Ok(_) => return (serde_json::json!({"status": "error", "error": "Chemin 'path' vide."}).to_string(), None),
                        Err(e) => return (serde_json::json!({"status": "error", "error": e}).to_string(), None),
                    };
                    if clean_rel.starts_with(".ide/") || matches!(clean_rel.as_str(), "invariants.json" | "invariants.lock") {
                        return (serde_json::json!({"status": "error", "error": format!("Écriture interdite en Mode 2 : '{}'", clean_rel)}).to_string(), None);
                    }
                    let shadow_rel = self.effective_shadow_path(policy);
                    let runner = ShadowRunner::new(&self.workspace_root, &shadow_rel, policy.shadow_env.timeout_ms);
                    if let Err(e) = runner.prepare_shadow_worktree() {
                        return (serde_json::json!({"status": "error", "error": format!("Initialisation shadow worktree: {}", e)}).to_string(), None);
                    }
                    if shadow_rel.starts_with(".ide/shadows/") {
                        let active_file = self.workspace_root.join(".ide").join("active_shadow");
                        if let Some(p) = active_file.parent() { let _ = std::fs::create_dir_all(p); }
                        let _ = std::fs::write(&active_file, &shadow_rel);
                    }
                    let dst = self.workspace_root.join(&shadow_rel).join(&clean_rel);
                    if let Some(parent) = dst.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    (dst, Some(clean_rel))
                } else {
                    let dst = if Path::new(path).is_absolute() {
                        PathBuf::from(path)
                    } else {
                        self.workspace_root.join(path)
                    };
                    (dst, None)
                };
                let content = args["content"].as_str().unwrap_or("");
                let final_content = if args["append"].as_bool().unwrap_or(false) {
                    let existing = std::fs::read_to_string(&resolved).unwrap_or_default();
                    let sep = if !existing.is_empty() && !existing.ends_with('\n') && !content.starts_with('\n') {
                        "\n"
                    } else {
                        ""
                    };
                    format!("{}{}{}", existing, sep, content)
                } else {
                    content.to_string()
                };
                match write_file(resolved.to_str().unwrap_or(path), &final_content) {
                    Ok(mut res) => {
                        if let Some(clean_rel) = shadow_rel_opt {
                            if let Some(obj) = res.as_object_mut() {
                                obj.insert("sandbox".to_string(), serde_json::json!("shadow"));
                                obj.insert("path".to_string(), serde_json::json!(clean_rel));
                                obj.insert("note".to_string(), serde_json::json!("Écrit dans le shadow worktree (isolé). Valide et fusionne avec shadow_check / shadow_validate_and_merge."));
                            }
                        }
                        (res.to_string(), None)
                    }
                    Err(e) => (serde_json::json!({"status": "error", "error": e}).to_string(), None),
                }
            }
            "terminal_exec" => {
                if policy.mode == GovernanceMode::Architecture {
                    return (serde_json::json!({
                        "status": "error",
                        "error": "Outil 'terminal_exec' interdit en Mode 3 Architecture."
                    }).to_string(), None);
                }
                let cmd = args["command"].as_str().unwrap_or("");
                let timeout = args["timeout_sec"].as_u64().unwrap_or(60);
                let (res, interrupt) = execute_terminal_with_approval(cmd, timeout, Some(&self.workspace_root), true);
                match res {
                    Ok(val) => (val.to_string(), interrupt),
                    Err(e) => (serde_json::json!({"status": "error", "error": e}).to_string(), None),
                }
            }
            "store_memory" => {
                let key = args["key"].as_str().unwrap_or("");
                let content = args["content"].as_str().unwrap_or("");
                let scope = args["scope"].as_str().unwrap_or("project");
                let mem = MemoryService::new(self.conn);
                match mem.store_memory(&self.project_id, key, content, scope, None) {
                    Ok(msg) => (serde_json::json!({"status": "success", "message": msg}).to_string(), None),
                    Err(e) => (serde_json::json!({"status": "error", "error": e.to_string()}).to_string(), None),
                }
            }
            "recall_memory" => {
                let key = args["key"].as_str().unwrap_or("");
                let mem = MemoryService::new(self.conn);
                match mem.recall_memory(&self.project_id, key, None) {
                    Ok(Some(val)) => (serde_json::json!({"status": "success", "key": key, "content": val}).to_string(), None),
                    Ok(None) => (serde_json::json!({"status": "not_found", "message": format!("Aucune mémoire pour '{}'", key)}).to_string(), None),
                    Err(e) => (serde_json::json!({"status": "error", "error": e.to_string()}).to_string(), None),
                }
            }
            "recall_recent_runs" => {
                let query = args["query"].as_str().unwrap_or("").trim();
                let limit = args["limit"].as_u64().unwrap_or(5).clamp(1, 20) as i64;
                let mut results = Vec::new();
                if query.is_empty() {
                    if let Ok(mut stmt) = self.conn.prepare(
                        "SELECT id, status, prompt, COALESCE(final_answer, ''), created_at FROM runs WHERE project_id = ?1 ORDER BY rowid DESC LIMIT ?2"
                    ) {
                        if let Ok(rows) = stmt.query_map(params![self.project_id, limit], |r| {
                            Ok(serde_json::json!({
                                "run_id": r.get::<_, String>(0)?,
                                "status": r.get::<_, String>(1)?,
                                "prompt": context_trimmer::truncate_tool_output(&r.get::<_, String>(2)?, 300),
                                "final_answer": context_trimmer::truncate_tool_output(&r.get::<_, String>(3)?, 500),
                                "created_at": r.get::<_, String>(4)?,
                            }))
                        }) {
                            for item in rows.flatten() { results.push(item); }
                        }
                    }
                } else {
                    let pattern = format!("%{}%", query);
                    if let Ok(mut stmt) = self.conn.prepare(
                        "SELECT DISTINCT r.id, r.status, r.prompt, COALESCE(r.final_answer, ''), r.created_at FROM runs r LEFT JOIN run_traces t ON t.run_id = r.id WHERE r.project_id = ?1 AND (r.prompt LIKE ?2 OR r.final_answer LIKE ?2 OR t.payload LIKE ?2) ORDER BY r.rowid DESC LIMIT ?3"
                    ) {
                        if let Ok(rows) = stmt.query_map(params![self.project_id, pattern, limit], |r| {
                            Ok(serde_json::json!({
                                "run_id": r.get::<_, String>(0)?,
                                "status": r.get::<_, String>(1)?,
                                "prompt": context_trimmer::truncate_tool_output(&r.get::<_, String>(2)?, 300),
                                "final_answer": context_trimmer::truncate_tool_output(&r.get::<_, String>(3)?, 500),
                                "created_at": r.get::<_, String>(4)?,
                            }))
                        }) {
                            for item in rows.flatten() { results.push(item); }
                        }
                    }
                }
                (serde_json::json!({"status": "success", "count": results.len(), "runs": results}).to_string(), None)
            }
            "invoke_subagent" => {
                let role = args["role"].as_str().unwrap_or("Specialized Subagent");
                let task = args["task"].as_str().unwrap_or("");
                let readonly = args["readonly"].as_bool().unwrap_or(false);
                let model_hint = args["model"].as_str().map(str::trim).filter(|s| !s.is_empty());

                let sub_router = prioritize_router_for_model(self.router, model_hint);
                let active_model = sub_router
                    .backends
                    .first()
                    .map(|b| format!("{}/{}", b.provider_type, b.model))
                    .unwrap_or_else(|| "default".to_string());

                let sub_engine = SubAgentRunner {
                    conn: self.conn,
                    router: &sub_router,
                    project_id: format!("{}/sub_{}", self.project_id, &uuid::Uuid::new_v4().to_string().replace('-', "")[..6]),
                    role: role.to_string(),
                    readonly,
                    max_steps: 5,
                };

                match sub_engine.run(task) {
                    Ok(report) => (serde_json::json!({
                        "status": "success",
                        "subagent_role": role,
                        "model_used": active_model,
                        "report": report
                    }).to_string(), None),
                    Err(e) => (serde_json::json!({
                        "status": "error",
                        "subagent_role": role,
                        "model_used": active_model,
                        "error": e
                    }).to_string(), None),
                }
            }
            "kb_list_products" => {
                let mcp = kb_mcp_client();
                match mcp.call_tool("kb_list_products", &serde_json::json!({})) {
                    Ok(res) => (res.to_string(), None),
                    Err(e) => (serde_json::json!({"status": "error", "error": e}).to_string(), None),
                }
            }
            "kb_search" => {
                let pid = args["product_id"].as_str().unwrap_or("earnest");
                let q = args["query"].as_str().unwrap_or("");
                let mcp = kb_mcp_client();
                let call_args = serde_json::json!({ "product_id": pid, "query": q });
                match mcp.call_tool("kb_search", &call_args) {
                    Ok(res) => (res.to_string(), None),
                    Err(e) => (serde_json::json!({"status": "error", "error": e}).to_string(), None),
                }
            }
            "kb_propose" => {
                let pid = args["product_id"].as_str().unwrap_or("earnest");
                let subject_key = args["subject_key"].as_str().unwrap_or("");
                let kind = args["kind"].as_str().unwrap_or("piege");
                let title = args["title"].as_str().unwrap_or("");
                let symptom = args["symptom"].as_str();
                let cause = args["cause"].as_str();
                let correction = args["correction"].as_str().unwrap_or("");
                let example = args["example"].as_str();

                let db_path = crate::tools::resolve_kb_db_path();
                if let Ok(conn) = rusqlite::Connection::open(&db_path) {
                    let _ = conn.execute(
                        "INSERT OR IGNORE INTO products (product_id, name, current_version) VALUES (?, ?, '1.0.0')",
                        rusqlite::params![pid, pid],
                    );
                }

                let mcp = kb_mcp_client();
                mcp.call_tool("kb_search", &serde_json::json!({ "product_id": pid, "query": subject_key })).ok();

                let mut propose_args = serde_json::json!({
                    "product_id": pid,
                    "subject_key": subject_key,
                    "kind": kind,
                    "source": "agent_discovery",
                    "title": title,
                    "correction": correction
                });

                if let Some(s) = symptom { propose_args["symptom"] = serde_json::json!(s); }
                if let Some(c) = cause { propose_args["cause"] = serde_json::json!(c); }
                if let Some(e) = example { propose_args["example"] = serde_json::json!(e); }

                match mcp.call_tool("kb_propose", &propose_args) {
                    Ok(res) => (res.to_string(), None),
                    Err(e) => (serde_json::json!({"status": "error", "error": e}).to_string(), None),
                }
            }
            "symbol_search" => {
                let query = args["query"].as_str().unwrap_or("");
                let sub_path = args["path"].as_str().unwrap_or("");
                let limit = args["limit"].as_u64().unwrap_or(8).clamp(1, 25) as usize;
                let include_snippet = args["include_snippet"].as_bool().unwrap_or(true);
                let root = if sub_path.is_empty() || sub_path == "." {
                    self.workspace_root.clone()
                } else {
                    self.workspace_root.join(sub_path)
                };
                match symbol_index::SymbolIndex::build(&root) {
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
                        (
                            serde_json::json!({
                                "status": "ok",
                                "total_indexed": idx.len(),
                                "matches": hits,
                            })
                            .to_string(),
                            None,
                        )
                    }
                    Err(e) => (
                        serde_json::json!({"status": "error", "error": e.to_string()}).to_string(),
                        None,
                    ),
                }
            }
            "workspace_map" => {
                let sub_path = args["path"].as_str().unwrap_or("");
                let max_files = args["max_files"].as_u64().unwrap_or(25).clamp(1, 100) as usize;
                let max_symbols = args["max_symbols_per_file"].as_u64().unwrap_or(8).clamp(1, 30) as usize;
                let root = if sub_path.is_empty() || sub_path == "." {
                    self.workspace_root.clone()
                } else {
                    self.workspace_root.join(sub_path)
                };
                match symbol_index::workspace_map(&root, max_files, max_symbols) {
                    Ok(map) => (
                        serde_json::json!({
                            "status": "ok",
                            "map": map,
                        })
                        .to_string(),
                        None,
                    ),
                    Err(e) => (
                        serde_json::json!({"status": "error", "error": e.to_string()}).to_string(),
                        None,
                    ),
                }
            }
            "find_files" => {
                let raw_path = args["path"].as_str().unwrap_or(".");
                let aliased = rewrite_shadow_worktree_alias(&self.workspace_root, raw_path);
                let pattern = args["pattern"].as_str().unwrap_or("**/*");
                let max_results = args["max_results"].as_u64().unwrap_or(100) as usize;
                let s = match crate::tools::fs::find_files_tool(&aliased, pattern, max_results) {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                };
                (s, None)
            }
            "delete_file" => {
                if policy.mode == GovernanceMode::Architecture {
                    return (serde_json::json!({"status": "error", "error": "BLOQUÉ en Mode Architecture (lecture seule)"}).to_string(), None);
                }
                let path = args["path"].as_str().unwrap_or("");
                let s = match crate::tools::fs::delete_file_tool(path) {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                };
                (s, None)
            }
            "move_file" => {
                if policy.mode == GovernanceMode::Architecture {
                    return (serde_json::json!({"status": "error", "error": "BLOQUÉ en Mode Architecture (lecture seule)"}).to_string(), None);
                }
                let from = args["from"].as_str().unwrap_or("");
                let to = args["to"].as_str().unwrap_or("");
                let s = match crate::tools::fs::move_file_tool(from, to) {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                };
                (s, None)
            }
            "eval_expr" => (dispatch_eval_expr_ide(args), None),
            "read_pdf" => {
                let path = args["path"].as_str().unwrap_or("");
                let max_chars = args["max_chars"].as_u64().unwrap_or(12000) as usize;
                let s = match crate::tools::docs_read::read_pdf_tool(path, max_chars) {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                };
                (s, None)
            }
            "read_docx" => {
                let path = args["path"].as_str().unwrap_or("");
                let max_chars = args["max_chars"].as_u64().unwrap_or(12000) as usize;
                let s = match crate::tools::docs_read::read_docx_tool(path, max_chars) {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                };
                (s, None)
            }
            "read_image" => {
                let path = args["path"].as_str().unwrap_or("");
                let question = args["question"].as_str();
                let s = match crate::tools::docs_read::read_image_tool(path, question, self.router) {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                };
                (s, None)
            }
            "browser_open" => {
                let url = args["url"].as_str().unwrap_or("");
                let visible = args["visible"].as_bool().unwrap_or(false);
                let s = match earnest_browser::browser_open(url, visible) {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                };
                (s, None)
            }
            "browser_click" => {
                let target = args["target"].as_str().unwrap_or("");
                let s = match earnest_browser::browser_click(target) {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                };
                (s, None)
            }
            "browser_type" => {
                let target = args["target"].as_str().unwrap_or("");
                let text = args["text"].as_str().unwrap_or("");
                let submit = args["submit"].as_bool().unwrap_or(false);
                let s = match earnest_browser::browser_type(target, text, submit) {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                };
                (s, None)
            }
            "browser_scroll" => {
                let dir = args["direction"].as_str().unwrap_or("down");
                let px = args["pixels"].as_i64().unwrap_or(600);
                let s = match earnest_browser::browser_scroll(dir, px) {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                };
                (s, None)
            }
            "browser_wait" => {
                let sel = args["selector"].as_str();
                let ms = args["timeout_ms"].as_u64().unwrap_or(5000);
                let s = match earnest_browser::browser_wait(sel, ms) {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                };
                (s, None)
            }
            "browser_eval" => {
                let script = args["script"].as_str().unwrap_or("");
                let s = match earnest_browser::browser_eval(script) {
                    Ok(v) => v.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                };
                (s, None)
            }
            "browser_screenshot" => {
                let path = args["path"].as_str().unwrap_or("screenshot.png");
                let s = match earnest_browser::browser_screenshot(std::path::Path::new(path)) {
                    Ok(bytes) => serde_json::json!({"status": "ok", "path": path, "bytes": bytes}).to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                };
                (s, None)
            }
            "browser_close" => {
                let s = match earnest_browser::browser_close() {
                    Ok(_) => serde_json::json!({"status": "ok"}).to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                };
                (s, None)
            }
            "update_plan" => (dispatch_update_plan_ide(args), None),
            "ask_user" => {
                let question = args["question"].as_str().unwrap_or("").trim();
                let s = if question.is_empty() {
                    serde_json::json!({"status": "error", "error": "ask_user: question vide"}).to_string()
                } else {
                    let options: Vec<String> = args["options"]
                        .as_array()
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|v| v.as_str().map(|x| x.trim().to_string()))
                                .filter(|x| !x.is_empty())
                                .collect()
                        })
                        .unwrap_or_default();
                    let context = args["context"].as_str();
                    crate::tools::hitl::ask_user_live(question, &options, context).to_string()
                };
                (s, None)
            }
            _ => (serde_json::json!({"status": "error", "error": format!("Outil inconnu : {}", name)}).to_string(), None),
        }
    }

    fn exec_readonly_tool(workspace_root: &Path, name: &str, args: &Value, policy: &PolicyConfig) -> String {
        match name {
            "read_file" => {
                let raw_input_path = args["path"]
                    .as_str()
                    .or_else(|| args["file_path"].as_str())
                    .or_else(|| args["target_file"].as_str())
                    .unwrap_or("")
                    .trim();
                let aliased_path = rewrite_shadow_worktree_alias(workspace_root, raw_input_path);
                let path = aliased_path.as_str();
                if path.is_empty() {
                    let err = tool_guard::error::GuardError::EmptyPath;
                    return serde_json::json!({"status": "error", "error": err.to_string()}).to_string();
                }
                let raw_p = Path::new(path);
                if tool_guard::path::has_traversal(raw_p) {
                    let err = tool_guard::error::GuardError::PathTraversal {
                        requested: path.to_string(),
                        allowed_root: workspace_root.display().to_string(),
                    };
                    return serde_json::json!({"status": "error", "error": err.to_string()}).to_string();
                }
                if tool_guard::path::is_system_sensitive(raw_p) {
                    let err = tool_guard::error::GuardError::SystemPath { requested: path.to_string() };
                    return serde_json::json!({"status": "error", "error": err.to_string()}).to_string();
                }
                let rel_for_shadow = if raw_p.is_absolute() {
                    raw_p.strip_prefix(workspace_root).ok()
                } else {
                    Some(raw_p)
                };
                let (resolved, read_source) = if let Some(rel) = rel_for_shadow {
                    let active_shadow = std::fs::read_to_string(workspace_root.join(".ide").join("active_shadow"))
                        .ok()
                        .map(|s| s.trim().replace('\\', "/"))
                        .filter(|s| s.starts_with(".ide/shadows/") && !s.contains(".."))
                        .unwrap_or_else(|| policy.shadow_env.path.clone());
                    let shadow_candidate = workspace_root.join(&active_shadow).join(rel);
                    if policy.mode == GovernanceMode::Constrained && shadow_candidate.is_file() {
                        (shadow_candidate, "shadow")
                    } else if raw_p.is_absolute() {
                        let src = if path.contains(".ide/shadows/") || path.contains(".ide\\shadows\\") { "shadow" } else { "workspace" };
                        (PathBuf::from(path), src)
                    } else {
                        let src = if aliased_path.starts_with(".ide/shadows/") { "shadow" } else { "workspace" };
                        (workspace_root.join(rel), src)
                    }
                } else {
                    (PathBuf::from(path), "workspace")
                };
                if let Ok(meta) = std::fs::metadata(&resolved) {
                    if let Err(err) = tool_guard::file::enforce_size_bound(meta.len()) {
                        return serde_json::json!({"status": "error", "error": err.to_string()}).to_string();
                    }
                    if meta.is_file() {
                        if let Ok(mut f) = std::fs::File::open(&resolved) {
                            use std::io::Read;
                            let mut buf = [0u8; 4096];
                            if let Ok(n) = f.read(&mut buf) {
                                if tool_guard::file::is_binary(&buf[..n]) {
                                    let err = tool_guard::error::GuardError::BinaryFile { path: path.to_string() };
                                    return serde_json::json!({"status": "error", "error": err.to_string()}).to_string();
                                }
                            }
                        }
                    }
                }
                let start_line = args["start_line"].as_u64().map(|v| v as usize);
                let mut end_line = args["end_line"].as_u64().map(|v| v as usize);
                if policy.mode == GovernanceMode::Architecture {
                    let s = start_line.unwrap_or(1).max(1);
                    let max_end = s.saturating_add(149);
                    end_line = Some(end_line.map(|e| e.min(max_end)).unwrap_or(max_end));
                }
                match read_file(resolved.to_str().unwrap_or(path), start_line, end_line) {
                    Ok(mut res) => {
                        if let Some(obj) = res.as_object_mut() {
                            obj.insert("source".to_string(), Value::String(read_source.to_string()));
                        }
                        res.to_string()
                    }
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "grep_search" => {
                let query = args["query"].as_str().unwrap_or("");
                let raw_root = args["root_path"].as_str().unwrap_or(".");
                let aliased_root = rewrite_shadow_worktree_alias(workspace_root, raw_root);
                let resolved_root = if Path::new(&aliased_root).is_absolute() {
                    PathBuf::from(&aliased_root)
                } else {
                    workspace_root.join(&aliased_root)
                };
                let root = resolved_root.to_str().unwrap_or(&aliased_root);
                let max = args["max_results"].as_u64().map(|v| v as usize);
                match grep_search(root, query, max) {
                    Ok(res) => res.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "list_files" => {
                let raw_root = args["root_path"].as_str().unwrap_or(".");
                let aliased_root = rewrite_shadow_worktree_alias(workspace_root, raw_root);
                let resolved_root = if Path::new(&aliased_root).is_absolute() {
                    PathBuf::from(&aliased_root)
                } else {
                    workspace_root.join(&aliased_root)
                };
                let root = resolved_root.to_str().unwrap_or(&aliased_root);
                let depth = args["max_depth"].as_u64().map(|v| v as usize);
                match list_files(root, depth) {
                    Ok(res) => res.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "atlas_query" => {
                let raw_path = args["path"].as_str().unwrap_or("").trim();
                if raw_path.is_empty() {
                    return serde_json::json!({"status": "error", "error": "champ 'path' requis"}).to_string();
                }
                let action = args["action"].as_str().unwrap_or("file").trim();
                let aliased = rewrite_shadow_worktree_alias(workspace_root, raw_path);
                let (resolved, read_source) = if policy.mode == GovernanceMode::Constrained {
                    let active_shadow = std::fs::read_to_string(workspace_root.join(".ide").join("active_shadow"))
                        .ok()
                        .map(|s| s.trim().replace('\\', "/"))
                        .filter(|s| s.starts_with(".ide/shadows/") && !s.contains(".."))
                        .unwrap_or_else(|| policy.shadow_env.path.clone());
                    let shadow_candidate = workspace_root.join(&active_shadow).join(&aliased);
                    if shadow_candidate.is_file() {
                        (shadow_candidate, "shadow")
                    } else if Path::new(&aliased).is_absolute() {
                        (PathBuf::from(&aliased), "workspace")
                    } else {
                        (workspace_root.join(&aliased), "workspace")
                    }
                } else if Path::new(&aliased).is_absolute() {
                    (PathBuf::from(&aliased), "workspace")
                } else {
                    (workspace_root.join(&aliased), "workspace")
                };
                let code = match std::fs::read_to_string(&resolved) {
                    Ok(c) => c,
                    Err(e) => {
                        return serde_json::json!({
                            "status": "error",
                            "error": format!("impossible de lire '{}': {}", resolved.display(), e)
                        }).to_string();
                    }
                };
                let abs_str = resolved.to_string_lossy().replace('\\', "/");
                let Some(lang) = crate::lsp::client::detect_lang_for_path(&abs_str) else {
                    return serde_json::json!({
                        "status": "error",
                        "error": format!("aucun serveur LSP configuré pour '{}'", raw_path)
                    }).to_string();
                };
                let root_str = workspace_root.to_string_lossy().replace('\\', "/");
                let lsp = crate::lsp::client::LspManager::global();
                match action {
                    "file" => match lsp.document_symbols(lang, &root_str, &abs_str, &code) {
                        Ok(mut symbols) => {
                            if let Some(q) = args["query"].as_str().map(str::trim).filter(|q| !q.is_empty()) {
                                let needle = q.to_lowercase();
                                fn filter_syms(items: Vec<Value>, needle: &str) -> Vec<Value> {
                                    let mut out = Vec::new();
                                    for mut item in items {
                                        let name_match = item["name"].as_str().unwrap_or("").to_lowercase().contains(needle);
                                        let children = item["children"].as_array().cloned().unwrap_or_default();
                                        let filtered_children = filter_syms(children, needle);
                                        if name_match || !filtered_children.is_empty() {
                                            if let Some(obj) = item.as_object_mut() {
                                                obj.insert("children".to_string(), Value::Array(filtered_children));
                                            }
                                            out.push(item);
                                        }
                                    }
                                    out
                                }
                                symbols = filter_syms(symbols, &needle);
                            }
                            serde_json::json!({
                                "status": "ok",
                                "action": "file",
                                "language": lang,
                                "source": read_source,
                                "path": raw_path,
                                "symbols": symbols
                            }).to_string()
                        }
                        Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                    },
                    "hover" | "definition" | "references" => {
                        let Some(line) = args["line"].as_u64().filter(|&l| l >= 1) else {
                            return serde_json::json!({
                                "status": "error",
                                "error": format!("champ 'line' (>= 1) requis pour action='{}'", action)
                            }).to_string();
                        };
                        let col = args["column"].as_u64().unwrap_or(1).max(1);
                        match action {
                            "hover" => serde_json::json!({
                                "status": "ok",
                                "action": "hover",
                                "language": lang,
                                "contents": lsp.hover(lang, &root_str, &abs_str, &code, line, col).unwrap_or_default()
                            }).to_string(),
                            "definition" => serde_json::json!({
                                "status": "ok",
                                "action": "definition",
                                "language": lang,
                                "locations": lsp.definition(lang, &root_str, &abs_str, &code, line, col).unwrap_or_default()
                            }).to_string(),
                            "references" => match lsp.references(lang, &root_str, &abs_str, &code, line, col) {
                                Ok(refs) => serde_json::json!({
                                    "status": "ok",
                                    "action": "references",
                                    "language": lang,
                                    "references": refs
                                }).to_string(),
                                Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                            },
                            _ => unreachable!(),
                        }
                    }
                    other => serde_json::json!({
                        "status": "error",
                        "error": format!("action atlas_query inconnue '{}' (attendu: file, hover, definition, references)", other)
                    }).to_string(),
                }
            }
            _ => serde_json::json!({"status": "error", "error": format!("Outil inconnu : {}", name)}).to_string(),
        }
    }

    /// Filtrage strict des outils exposés au LLM selon la Machine à États (Section 2 du CDC)
    pub fn get_tools_for_policy(&self, policy: &PolicyConfig) -> Vec<Value> {
        let std_tools = get_ide_tools_schemas();
        let gov_tools = get_governance_tools_schemas();

        if let Some(ref allow) = self.allowed_tools {
            return std_tools
                .into_iter()
                .chain(gov_tools)
                .filter(|t| {
                    let name = t["function"]["name"].as_str().unwrap_or("");
                    name != "spawn_subagent" && allow.iter().any(|a| a == name)
                })
                .collect();
        }

        match policy.mode {
            // Mode 1 (Normal) : Outils classiques ouverts (+ delegate_to_worker en phase cadrage bicéphale)
            GovernanceMode::Normal => {
                let mut tools = std_tools;
                tools.push(serde_json::json!({
                    "type": "function",
                    "function": {
                        "name": "earnest_doctor",
                        "description": "Exécute earnest-doctor sur le workspace pour auditer en une passe les secrets, .env, diff git, clippy, tests et tsc. Retourne un bilan JSON.",
                        "parameters": {
                            "type": "object",
                            "properties": {
                                "only": { "type": "string", "description": "Liste de checks à exécuter (optionnel, séparés par des virgules)." },
                                "skip": { "type": "string", "description": "Liste de checks à ignorer (optionnel, séparés par des virgules)." }
                            }
                        }
                    }
                }));
                tools.push(serde_json::json!({
                    "type": "function",
                    "function": {
                        "name": "mcp_list_tools",
                        "description": "Liste les serveurs MCP externes configurés dans l'IDE et leurs outils disponibles (ex: qpyt-image-gen pour générer des images).",
                        "parameters": {
                            "type": "object",
                            "properties": {
                                "server_name": { "type": "string", "description": "Nom exact du serveur MCP (optionnel ; si omis, liste tous les serveurs configurés)." }
                            }
                        }
                    }
                }));
                tools.push(serde_json::json!({
                    "type": "function",
                    "function": {
                        "name": "mcp_call_tool",
                        "description": "Appelle un outil sur un serveur MCP externe configuré dans l'IDE (ex: server_name='qpyt-image-gen'). Utilise mcp_list_tools d'abord pour connaître le nom exact de l'outil et ses arguments.",
                        "parameters": {
                            "type": "object",
                            "properties": {
                                "server_name": { "type": "string", "description": "Nom du serveur MCP configuré." },
                                "tool_name": { "type": "string", "description": "Nom de l'outil MCP à appeler." },
                                "arguments": { "type": "object", "description": "Arguments JSON de l'outil." }
                            },
                            "required": ["server_name", "tool_name"]
                        }
                    }
                }));
                if self.is_mode1_bicephale_enabled() {
                    if !get_mode1_delegation_state(self.conn).active {
                        tools.push(serde_json::json!({
                            "type": "function",
                            "function": {
                                "name": "delegate_to_worker",
                                "description": "En Mode 1 Bicéphale (Phase 1 Cadrage), soumet le brief validé avec l'utilisateur pour déléguer l'exécution autonome au modèle Worker local sous supervision.",
                                "parameters": {
                                    "type": "object",
                                    "properties": {
                                        "brief": { "type": "string", "description": "Plan d'action complet, clair et directement exécutable par le Worker." },
                                        "target_files": { "type": "string", "description": "Liste des fichiers concernés (optionnel)." },
                                        "verification_cmd": { "type": "string", "description": "Commande de test/vérification attendue avant livraison (ex: cargo test, pytest, node --check)." }
                                    },
                                    "required": ["brief"]
                                }
                            }
                        }));
                    } else if self.resolve_architect_pair().is_some() {
                        if let Some(ask_tool) = gov_tools
                            .into_iter()
                            .find(|t| t["function"]["name"].as_str() == Some("ask_architect"))
                        {
                            tools.push(ask_tool);
                        }
                    }
                }
                tools
            }

            // Mode 3 (Architecture / Spec-First) : STRICTEMENT AUCUN write_file / edit_file / terminal_exec
            // Contrainte 2 : kb_search et consultation autorisés
            GovernanceMode::Architecture => {
                let allowed_std = ["read_file", "list_files", "find_files", "grep_search", "workspace_map", "atlas_query", "web_search", "fact_check", "web_fetch", "read_pdf", "read_docx", "read_image", "eval_expr", "update_plan", "ask_user", "ask_user_question", "store_memory", "recall_memory", "recall_recent_runs", "kb_list_products", "kb_search", "list_hooks", "list_slash_commands", "register_hook", "register_slash_command", "spawn_subagents_batch"];
                let allowed_gov = ["add_invariant", "submit_invariants", "request_architecture_review", "symbol_search"];

                let mut tools: Vec<Value> = std_tools.into_iter()
                    .filter(|t| allowed_std.contains(&t["function"]["name"].as_str().unwrap_or("")))
                    .collect();

                let has_arch = self.resolve_architect_pair().is_some();
                let mut g: Vec<Value> = gov_tools.into_iter()
                    .filter(|t| {
                        let name = t["function"]["name"].as_str().unwrap_or("");
                        allowed_gov.contains(&name) && (name != "ask_architect" || has_arch)
                    })
                    .collect();

                tools.append(&mut g);
                tools
            }

            // Mode 2 (Contraint / Invariants & Shadow Sandbox)
            GovernanceMode::Constrained => {
                let allowed_std = ["read_file", "write_file", "edit_file", "list_files", "find_files", "grep_search", "workspace_map", "atlas_query", "finish_task", "web_search", "fact_check", "web_fetch", "read_pdf", "read_docx", "read_image", "eval_expr", "browser_open", "browser_click", "browser_type", "browser_scroll", "browser_wait", "browser_eval", "browser_screenshot", "browser_close", "update_plan", "ask_user", "ask_user_question", "store_memory", "recall_memory", "recall_recent_runs", "kb_list_products", "kb_search", "kb_propose", "register_hook", "list_hooks", "remove_hook", "register_slash_command", "list_slash_commands", "remove_slash_command", "spawn_subagent", "spawn_subagents_batch", "delegate_worker_batch"];
                let allowed_gov = ["write_code", "shadow_check", "shadow_copy", "shadow_validate_and_merge", "query_invariants", "request_contract_mutation", "ask_architect", "symbol_search"];

                let mut tools: Vec<Value> = std_tools.into_iter()
                    .filter(|t| allowed_std.contains(&t["function"]["name"].as_str().unwrap_or("")))
                    .collect();

                let has_arch = self.resolve_architect_pair().is_some();
                let mut g: Vec<Value> = gov_tools.into_iter()
                    .filter(|t| {
                        let name = t["function"]["name"].as_str().unwrap_or("");
                        allowed_gov.contains(&name) && (name != "ask_architect" || has_arch)
                    })
                    .collect();

                tools.append(&mut g);
                tools
            }
        }
    }

    pub fn set_think_effort(effort: &str) {
        let lock = THINK_EFFORT.get_or_init(|| std::sync::Mutex::new("low".to_string()));
        if let Ok(mut guard) = lock.lock() {
            *guard = effort.to_string();
        }
    }

    pub fn request_cancel() {
        CANCEL_RUN.store(true, Ordering::SeqCst);
        crate::llm::client::CANCEL_LLM.store(true, Ordering::SeqCst);
    }

    pub fn request_architect_escalation() {
        ESCALATE_ARCHITECT_NOW.store(true, Ordering::SeqCst);
    }

    pub fn run_with_callback<F>(&self, prompt: &str, on_trace: F) -> Result<ReActResult, String>
    where
        F: FnMut(&str, usize, &str, Option<&str>, &str, &str),
    {
        self.run_with_callback_and_images(prompt, &[], on_trace)
    }

    pub fn run_with_callback_and_images<F>(
        &self,
        prompt: &str,
        images: &[String],
        mut on_trace: F,
    ) -> Result<ReActResult, String>
    where
        F: FnMut(&str, usize, &str, Option<&str>, &str, &str),
    {
        self.auto_mutations_count.set(0);
        *self.initial_prompt.borrow_mut() = prompt.to_string();
        if prompt.trim() == "/recall" {
            let out = crate::hidden_command("git")
                .args(["checkout", "earnest-checkpoint-latest", "--", "."])
                .current_dir(&self.workspace_root)
                .output()
                .map_err(|e| format!("Erreur /recall git: {}", e))?;
            let msg = if out.status.success() {
                "⏪ Checkpoint restauré (`earnest-checkpoint-latest`).".to_string()
            } else {
                format!("⚠️ Aucun checkpoint trouvé ou erreur git: {}", String::from_utf8_lossy(&out.stderr))
            };
            return Ok(ReActResult {
                run_id: uuid::Uuid::new_v4().to_string(),
                status: "success".to_string(),
                answer: msg,
                steps_count: 0,
                total_tokens: 0,
                local_tokens: 0,
                cloud_tokens: 0,
                duration_ms: 0,
                backend_used: String::new(),
            });
        }

        let trimmed_prompt = prompt.trim();
        if trimmed_prompt == "/commands" || trimmed_prompt == "/help" {
            return Ok(ReActResult {
                run_id: uuid::Uuid::new_v4().to_string(),
                status: "success".to_string(),
                answer: self.format_slash_commands_help(),
                steps_count: 0,
                total_tokens: 0,
                local_tokens: 0,
                cloud_tokens: 0,
                duration_ms: 0,
                backend_used: String::new(),
            });
        }

        let expanded_slash_prompt: Option<String>;
        if let Some(rest) = trimmed_prompt.strip_prefix('/') {
            let mut parts = rest.splitn(2, char::is_whitespace);
            let cmd_name = parts.next().unwrap_or("").trim();
            let cmd_args = parts.next().unwrap_or("").trim();
            match self.try_dispatch_custom_slash(cmd_name, cmd_args) {
                Some(Ok(SlashDispatch::DirectAnswer(ans))) => {
                    return Ok(ReActResult {
                        run_id: uuid::Uuid::new_v4().to_string(),
                        status: "success".to_string(),
                        answer: ans,
                        steps_count: 0,
                        total_tokens: 0,
                        local_tokens: 0,
                        cloud_tokens: 0,
                        duration_ms: 0,
                        backend_used: String::new(),
                    });
                }
                Some(Ok(SlashDispatch::ExpandedPrompt(expanded))) => {
                    expanded_slash_prompt = Some(expanded);
                }
                Some(Err(e)) => {
                    return Ok(ReActResult {
                        run_id: uuid::Uuid::new_v4().to_string(),
                        status: "error".to_string(),
                        answer: format!("❌ Erreur commande `/{}` : {}", cmd_name, e),
                        steps_count: 0,
                        total_tokens: 0,
                        local_tokens: 0,
                        cloud_tokens: 0,
                        duration_ms: 0,
                        backend_used: String::new(),
                    });
                }
                None => {
                    expanded_slash_prompt = None;
                }
            }
        } else {
            expanded_slash_prompt = None;
        }
        let prompt: &str = expanded_slash_prompt.as_deref().unwrap_or(prompt);

        CANCEL_RUN.store(false, Ordering::SeqCst);
        crate::llm::client::CANCEL_LLM.store(false, Ordering::SeqCst);
        let start = Instant::now();
        let run_id = format!("run_{}", &uuid::Uuid::new_v4().to_string().replace('-', "")[..12]);
        let active_shadow_file = self.workspace_root.join(".ide").join("active_shadow");
        let reused_shadow = std::fs::read_to_string(&active_shadow_file)
            .ok()
            .map(|s| s.trim().replace('\\', "/"))
            .filter(|s| s.starts_with(".ide/shadows/") && !s.contains("..") && self.workspace_root.join(s).is_dir());
        let shadow_rel = if let Some(existing_rel) = reused_shadow {
            existing_rel
        } else {
            let fresh = format!(".ide/shadows/{}", run_id);
            if let Some(parent) = active_shadow_file.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(&active_shadow_file, &fresh);
            fresh
        };
        self.active_shadow_path.replace(Some(shadow_rel));
        push_live_log("INFO", &format!("🚀 Run {} démarré (projet={})", run_id, self.project_id));

        // Initialisation du run en base avant les hooks/git pour garantir la traçabilité
        self.conn.execute(
            "INSERT INTO runs (id, project_id, prompt, provider, model, status, created_at) VALUES (?1, ?2, ?3, 'rust-native', 'earnest-ide-engine', 'running', CURRENT_TIMESTAMP)",
            params![run_id, self.project_id, prompt],
        ).map_err(|e| e.to_string())?;

        self.run_ide_hooks("pre_run");
        self.create_checkpoint(&run_id);

        // Charger ou initialiser la politique du projet (avec garde-fou Contrainte 4)
        let pm = PolicyManager::new(&self.workspace_root);
        let policy = pm.load_or_init(None).unwrap_or_default();

        // Rappel automatique des mémoires du projet pour enrichir le contexte
        let mem = MemoryService::new(self.conn);
        let project_mems = mem.list_memories(&self.project_id).unwrap_or_default();
        let mut memory_context = String::new();
        if !project_mems.is_empty() {
            memory_context.push_str("\n\n[MÉMOIRES ET DÉCISIONS PERSISTÉES DU PROJET] :\n");
            for m in project_mems.iter().take(10) {
                memory_context.push_str(&format!("- {}: {}\n", m.key, m.content));
            }
        }

        let mode1_bi = policy.mode == GovernanceMode::Normal && self.is_mode1_bicephale_enabled();
        let mode1_deleg = if mode1_bi {
            get_mode1_delegation_state(self.conn)
        } else {
            Mode1DelegationState::default()
        };

        // Prompt système adapté selon le Mode de gouvernance
        let mode_desc = match policy.mode {
            GovernanceMode::Normal if mode1_bi && mode1_deleg.active => format!(
                "MODE 1 BICÉPHALE (PHASE 2 — EXÉCUTION AUTONOME) : Exécute le brief validé ci-dessous avec les outils libres (`write_file`, `edit_file`, `terminal_exec`), garde ta réflexion très courte, vérifie avec la commande attendue puis résume le résultat. Si tu bloques sur une erreur persistante, appelle `ask_architect` pour consulter l'Architecte.\n\n[BRIEF ARCHITECTE]\n{}\n{}{}",
                mode1_deleg.brief,
                if mode1_deleg.target_files.is_empty() { String::new() } else { format!("\n[FICHIERS CIBLES] {}", mode1_deleg.target_files) },
                if mode1_deleg.verification_cmd.is_empty() { String::new() } else { format!("\n[VÉRIFICATION ATTENDUE] {}", mode1_deleg.verification_cmd) },
            ),
            GovernanceMode::Normal if mode1_bi => "MODE 1 BICÉPHALE (PHASE 1 — CADRAGE / VIBE CODING) : Tu es l'Architecte. Échange librement avec l'utilisateur pour explorer le code, lever les ambiguïtés (`ask_user_question` si besoin) et border l'objectif. Ne fais PAS encore de gros chantiers d'implémentation toi-même : dès que l'utilisateur valide le plan (ou te demande de déléguer), appelle `delegate_to_worker(brief, target_files, verification_cmd)` pour passer la main au Worker local.".to_string(),
            GovernanceMode::Normal => "MODE 1 (NORMAL) : Tu as un accès libre aux outils de développement usuels. Garde ta réflexion (thinking) très courte (quelques lignes max, JAMAIS de brouillons de code complets dedans) et passe immédiatement à l'action avec 'write_file' / 'edit_file' fichier par fichier, puis vérifie avec 'terminal_exec'.".to_string(),
            GovernanceMode::Architecture => {
                let mut base = "MODE 3 (ARCHITECTURE / SPEC-FIRST) : Garde ta réflexion (thinking) très courte et factuelle. Interdiction FORMELLE d'écrire ou modifier du code source directement. Conçois uniquement l'architecture et formalise les contrats d'invariants ('add_invariant' avec id, title, statement, target_file, test_query) puis demande la validation humaine via 'request_architecture_review'. IMPORTANT : dans `request_architecture_review(summary)`, rédige une FEUILLE DE ROUTE EXÉCUTABLE et auto-suffisante pour un petit modèle en Mode 2 (fichiers exacts à créer, packages/versions exacts vérifiés via web_search/web_fetch si besoin, signatures/endpoints exacts, étapes ordonnées et commandes de test) afin qu'il n'ait qu'à dérouler sans poser aucune question. ANTI-CONTOURNEMENT CONTRATS : ne pose jamais d'assertion conditionnelle (`if (!flag) assert(...)`) sans valider la légitimité du flag, et privilégie des oracles indépendants ou des comptes exacts sur cas limites. ÉCONOMIE DE TOKENS : localise avec grep_search/atlas_query puis lis par tranches de ≤150 lignes (jamais un fichier entier). PRIORITÉ ABSOLUE : réponds uniquement à la demande utilisateur actuelle en ignorant les anciennes briques terminées.".to_string();
                if self.is_real_worker_local() {
                    base.push_str(" WORKER LOCAL DÉTECTÉ : découpe clairement la feuille de route par sections `## Étape N — ...` (1 module/fichier par section, en posant `src/lib.rs` / points d'entrée en dernier ou en rappelant `stage_only: true` jusqu'à complétion) ; elles seront automatiquement extraites en fiches `.ide/steps/step_XX.md` pour que le Worker local reste focalisé étape par étape.");
                }
                base
            }
            GovernanceMode::Constrained => "MODE 2 (CONTRAINT PAR INVARIANTS) : Garde ta réflexion (thinking) très courte et factuelle ; passe directement aux appels d'outils. Suis étape par étape la `[FEUILLE DE ROUTE D'ARCHITECTURE VALIDÉE]` ci-dessous sans poser de question. Toute modification de code passe IMPÉRATIVEMENT par 'write_code' et est validée en sandbox isolée (shadow worktree) par les sondes scellées. Modifie UN seul fichier à la fois : utilise 'target'/'replacement' (sans 'patch') pour les éditions ciblées, ou 'stage_only: true' fichier par fichier puis 'shadow_check(check_only: true)' pour vérifier la compilation avant 'shadow_validate_and_merge'. Pendant une correction multi-fichiers, passe TOUJOURS 'stage_only: true' jusqu'à ce que 'shadow_check' soit vert. Les fichiers déjà présents sur le disque ou stagés dans le shadow worktree sont conservés. Dès que la fusion réussit et les sondes passent, fournis ta réponse finale sans appel inutile. Si tu coinces sur une erreur persistante, appelle `ask_architect` pour consulter le modèle Architecte, ou `request_contract_mutation` si un contrat est bloquant.".to_string(),
        };

        let runtime_env_context = format!("\n\n[ENVIRONNEMENT RUNTIME DÉTECTÉ]\n{}\n", detect_runtime_environment());
        let workspace_map_context = match symbol_index::workspace_map(&self.workspace_root, 15, 5) {
            Ok(map) if !map.trim().is_empty() => {
                let bounded: String = map.chars().take(2_000).collect();
                format!("\n\n[CARTE WORKSPACE (symbol-index)]\n{}\n", bounded)
            }
            _ => String::new(),
        };

        let shadow_context = if policy.mode == GovernanceMode::Constrained {
            let mut ctx = String::new();
            let roadmap_path = self.workspace_root.join(".ide/ARCHITECTURE_ROADMAP.md");
            if let Ok(roadmap) = std::fs::read_to_string(&roadmap_path) {
                if !roadmap.trim().is_empty() {
                    let bounded: String = roadmap.chars().take(4_500).collect();
                    ctx.push_str("\n\n[FEUILLE DE ROUTE D'ARCHITECTURE VALIDÉE — EXÉCUTE SANS POSER DE QUESTION]\n");
                    ctx.push_str(&bounded);
                    ctx.push('\n');
                }
            }
            let steps_dir = self.workspace_root.join(".ide/steps");
            if let Ok(entries) = std::fs::read_dir(&steps_dir) {
                let mut step_files: Vec<String> = entries
                    .flatten()
                    .filter_map(|e| e.file_name().to_str().map(|s| format!(".ide/steps/{}", s)))
                    .collect();
                step_files.sort();
                if !step_files.is_empty() {
                    ctx.push_str(&format!(
                        "\n[FICHES D'ÉTAPES DISPONIBLES ({}) : {}]\n(Lis la fiche de ton étape courante via `read_file` si la roadmap est tronquée.)\n",
                        step_files.len(),
                        step_files.join(", ")
                    ));
                }
            }
            let shadow_rel = self.effective_shadow_path(&policy);
            let runner = ShadowRunner::new(&self.workspace_root, &shadow_rel, policy.shadow_env.timeout_ms);
            let staged = runner.list_shadow_staged_files();
            if !staged.is_empty() {
                ctx.push_str(&format!(
                    "\n\n[SHADOW WORKTREE ACTIF ({} fichier(s) déjà stagé(s))]\n{}\n(Utilise `shadow_check` pour compiler/tester en sandbox sans tout relire, ou `read_file` qui lit automatiquement la version shadow.)",
                    staged.len(),
                    staged.iter().take(25).cloned().collect::<Vec<_>>().join(", ")
                ));
            }
            let handoff_path = self.workspace_root.join(".ide").join("SESSION_HANDOFF.md");
            if let Ok(h) = std::fs::read_to_string(&handoff_path) {
                let compact = h.chars().take(1200).collect::<String>();
                if !compact.trim().is_empty() {
                    ctx.push_str(&format!(
                        "\n\n[RELAIS SESSION PRÉCÉDENTE — NE RELIS PAS TOUT LE DÉPÔT]\n{}\n",
                        compact
                    ));
                }
            }
            ctx
        } else {
            String::new()
        };

        let earnest_md_context = if policy.mode == GovernanceMode::Normal {
            let mut parts = Vec::new();
            let global_dir = std::env::var("EARNEST_HOME")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .map(std::path::PathBuf::from)
                .or_else(|| {
                    #[cfg(windows)]
                    {
                        std::env::var("APPDATA").ok().map(|p| std::path::PathBuf::from(p).join("Earnest"))
                    }
                    #[cfg(not(windows))]
                    {
                        std::env::var("HOME").ok().map(|p| std::path::PathBuf::from(p).join(".earnest"))
                    }
                });
            if let Some(gdir) = global_dir {
                if let Ok(raw) = std::fs::read_to_string(gdir.join("EARNEST.md")) {
                    let t = raw.trim();
                    if !t.is_empty() {
                        let bounded: String = t.chars().take(4_000).collect();
                        parts.push(format!("[EARNEST.md GLOBAL]\n{}", bounded));
                    }
                }
            }
            for rel in ["EARNEST.md", ".earnest/EARNEST.md"] {
                if let Ok(raw) = std::fs::read_to_string(self.workspace_root.join(rel)) {
                    let t = raw.trim();
                    if !t.is_empty() {
                        let bounded: String = t.chars().take(4_000).collect();
                        parts.push(format!("[EARNEST.md PROJET ({})]\n{}", rel, bounded));
                        break;
                    }
                }
            }
            if parts.is_empty() { String::new() } else { format!("\n\n{}", parts.join("\n\n")) }
        } else {
            String::new()
        };

        let system_prompt = format!(
            "Tu es Earnest IDE, un ingénieur logiciel agentique d'élite encadré par un système déterministe de gouvernance par invariants cryptographiques.\n\
            Politique active : {}\n\n\
            Règles impératives :\n\
            1. Avant de coder sur une technologie de niche, consulte 'kb_search'.\n\
            2. Examine scrupuleusement le code existant avec 'atlas_query' (carte LSP exacte des symboles, plages de lignes, signatures et références), 'read_file' et 'list_files' avant de modifier.\n\
            3. En cas de bug, découverte ou piège résolu, transmets-le dans la base d'expérience via 'kb_propose'.\n\
            4. Respecte strictement les règles du mode de gouvernance actif.\n\
            5. Mémoire projet : consulte '.ide/atlas.md' avec 'read_file' s'il existe (en Mode 1 Normal, tu peux le mettre à jour aux jalons ; en Mode 2 Contraint, utilise plutôt 'store_memory' sans détourner 'write_code' pour de la documentation hors contrat).\n\
            6. En cas d'ambiguïté fonctionnelle majeure dans la demande utilisateur (plusieurs interprétations contradictoires possibles), ne boucle pas dans ta réflexion pour deviner : appelle 'ask_user_question' avec une question courte et directe.\n\
            7. Discipline de boucle : chaque tour de travail DOIT appeler un outil. Les réponses texte sans appel d'outil sont strictement réservées aux échanges ou questions directes à l'utilisateur. Dès que ta tâche est terminée et vérifiée, appelle obligatoirement 'finish_task(summary)'.{}{}{}{}\n",
            mode_desc,
            memory_context,
            format!("{}{}", runtime_env_context, workspace_map_context),
            shadow_context,
            earnest_md_context
        );

        let mut messages = vec![
            ChatMessage { role: "system".to_string(), content: system_prompt, images: None },
        ];

        // Injection de l'historique multi-tours récent UNIQUEMENT hors Mode 3 (Architecture)
        // et uniquement pour les runs postérieurs au dernier reset Feature (`🆕 Feature`).
        // En Mode 3, une spec part toujours d'une page vierge (code réel sur disque uniquement),
        // afin d'éviter toute contamination par d'anciennes briques ou la compaction rolling-memory.
        let mut has_history = false;
        if policy.mode != GovernanceMode::Architecture {
            let reset_key = format!("feature_reset_at:{}", self.project_id);
            let reset_at: String = self
                .conn
                .query_row(
                    "SELECT value FROM app_settings WHERE key = ?1",
                    params![reset_key],
                    |row| row.get(0),
                )
                .unwrap_or_default();
            let hist_sql = if reset_at.is_empty() {
                "SELECT prompt, final_answer FROM runs WHERE project_id = ?1 AND status IN ('success', 'awaiting_approval') AND final_answer IS NOT NULL AND final_answer != '' ORDER BY rowid DESC LIMIT 3"
            } else {
                "SELECT prompt, final_answer FROM runs WHERE project_id = ?1 AND status IN ('success', 'awaiting_approval') AND final_answer IS NOT NULL AND final_answer != '' AND created_at >= ?2 ORDER BY rowid DESC LIMIT 3"
            };
            if let Ok(mut stmt) = self.conn.prepare(hist_sql) {
                let mapper = |row: &rusqlite::Row<'_>| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                };
                let rows_res = if reset_at.is_empty() {
                    stmt.query_map(params![self.project_id], mapper)
                } else {
                    stmt.query_map(params![self.project_id, reset_at], mapper)
                };
                if let Ok(rows) = rows_res {
                    let mut history: Vec<(String, String)> = rows.filter_map(|r| r.ok()).collect();
                    history.reverse();
                    has_history = !history.is_empty();
                    for (prev_prompt, prev_answer) in history {
                        messages.push(ChatMessage { role: "user".to_string(), content: prev_prompt, images: None });
                        messages.push(ChatMessage { role: "assistant".to_string(), content: prev_answer, images: None });
                    }
                }
            }
        }

        let mut preload_ctx = String::new();
        if !has_history {
            if let Ok(files_val) = list_files(&self.workspace_root.to_string_lossy(), Some(2)) {
                let files_str = context_trimmer::truncate_tool_output(&files_val.to_string(), 3_000);
                preload_ctx.push_str(&format!("\n\n[CONTEXTE PROJET PRÉ-CHARGÉ — list_files depth=2]\n{}", files_str));
            }
            for manifest in ["Cargo.toml", "package.json", "pyproject.toml"] {
                let mpath = self.workspace_root.join(manifest);
                if mpath.exists() {
                    if let Ok(mcontent) = std::fs::read_to_string(&mpath) {
                        let trimmed = context_trimmer::truncate_tool_output(&mcontent, 2_000);
                        preload_ctx.push_str(&format!("\n\n[MANIFESTE {}]\n{}", manifest, trimmed));
                    }
                }
            }
        }

        let initial_images = if images.is_empty() {
            None
        } else {
            Some(images.to_vec())
        };
        messages.push(ChatMessage {
            role: "user".to_string(),
            content: format!("{}{}", prompt, preload_ctx),
            images: initial_images,
        });

        let tools = self.get_tools_for_policy(&policy);
        let mut step_order = 1;
        let mut total_tokens = 0usize;
        let mut prompt_tokens_acc = 0usize;
        let mut completion_tokens_acc = 0usize;
        let mut local_tokens = 0usize;
        let mut cloud_tokens = 0usize;
        let mut final_answer = String::new();
        let mut active_backend_name = String::new();
        let mut context_budget_chars: usize = 120_000;
        let mut failure_counts: HashMap<String, usize> = HashMap::new();
        static GLOBAL_TOOL_CACHE: std::sync::OnceLock<std::sync::Mutex<tool_output_cache::ToolCache>> = std::sync::OnceLock::new();
        let cache_mutex = GLOBAL_TOOL_CACHE.get_or_init(|| std::sync::Mutex::new(tool_output_cache::ToolCache::new(128)));
        let mut tool_cache = cache_mutex.lock().unwrap_or_else(|e| e.into_inner());
        let mut llm_budget = retry_budget::RetryBudget::new(10, 5);
        let mut last_tool_sig: Option<String> = None;
        let mut repeat_count: usize = 0;
        let mut loop_detector = loop_detector::LoopDetector::new(
            loop_detector::Config::new(24, 3, 5, 2).unwrap_or_default(),
        );
        let mut empty_tool_nudges: usize = 0;
        let mut consecutive_malformed_write_code: usize = 0;
        let mut arch_supervisions: usize = 0;
        let mut merged_successfully = false;
        let mut staged_in_run = false;
        let mut used_any_tool_in_run = false;
        let mut stalled_out = false;
        let mut has_failed_gate = false;
        let mut last_probe_summary = String::new();
        let mut wrote_files_mode1: Vec<String> = Vec::new();
        let mut last_terminal_summary = String::new();

        'react_loop: for _ in 0..self.max_steps {
            if CANCEL_RUN.load(Ordering::SeqCst) {
                final_answer = "⏹️ Run annulé par l'utilisateur.".to_string();
                self.record_trace(&run_id, step_order, "answer", None, &final_answer);
                on_trace(&run_id, step_order, "answer", None, &final_answer, &active_backend_name);
                println!("  ⏹️ [IDE GOVERNANCE] Run annulé par l'utilisateur.");
                break;
            }
            if ESCALATE_ARCHITECT_NOW.swap(false, Ordering::SeqCst)
                && self.resolve_architect_pair().is_some()
                && (policy.mode == GovernanceMode::Constrained || (mode1_bi && mode1_deleg.active))
            {
                let esc_res = if policy.mode == GovernanceMode::Constrained {
                    self.supervise_dual_head_end_of_run(
                        &policy,
                        "(Escalade manuelle demandée par l'utilisateur en plein run)",
                        empty_tool_nudges,
                        merged_successfully,
                        staged_in_run,
                        &last_probe_summary,
                    )
                } else {
                    self.supervise_mode1_end_of_run(
                        &mode1_deleg,
                        "(Escalade manuelle demandée par l'utilisateur en plein run)",
                        empty_tool_nudges,
                        &wrote_files_mode1,
                        &last_terminal_summary,
                    )
                };
                if let Ok((verdict, arch_name, arch_toks, arch_is_local)) = esc_res {
                    total_tokens += arch_toks;
                    if arch_is_local { local_tokens += arch_toks; } else { cloud_tokens += arch_toks; }
                    let instr = match verdict {
                        SupervisorVerdict::Continue { instruction } => instruction,
                        SupervisorVerdict::Delivered { message } => message.unwrap_or_else(|| "Vérifie l'état et conclus.".to_string()),
                        SupervisorVerdict::NeedsUser { question } => question,
                    };
                    let log_msg = format!("🏛️ [ESCALADE MANUELLE → {}] {}", arch_name, instr);
                    push_live_log("ARCH", &log_msg);
                    self.record_trace(&run_id, step_order, "thought", None, &log_msg);
                    on_trace(&run_id, step_order, "thought", None, &log_msg, &active_backend_name);
                    step_order += 1;
                    messages.push(ChatMessage {
                        role: "user".to_string(),
                        content: format!("[INTERVENTION ARCHITECTE DEMANDÉE PAR L'UTILISATEUR]\n{}", instr),
                        images: None,
                    });
                }
            }
            if !llm_budget.is_retry_allowed() {
                return Err("Circuit breaker LLM ouvert : trop d'échecs consécutifs dans la fenêtre glissante.".to_string());
            }
            compact_messages_if_needed(&mut messages, context_budget_chars);
            let base_effort = THINK_EFFORT
                .get_or_init(|| std::sync::Mutex::new("low".to_string()))
                .lock()
                .map(|g| g.clone())
                .unwrap_or_else(|_| "low".to_string());
            let think_effort = effective_think_effort_after_stalls(&base_effort, empty_tool_nudges);
            if empty_tool_nudges > 0 && think_effort != base_effort {
                println!(
                    "  ⚡ [ANTI-STALL] Réduction auto de l'effort {} → {} (relance #{})",
                    base_effort, think_effort, empty_tool_nudges
                );
            }
            let mut stream_cb = |kind: &str, chunk: &str| {
                on_trace(&run_id, step_order, "token", Some(kind), chunk, &active_backend_name);
            };
            let (chat_res, active_backend) = match self.router.chat_completion_with_fallback_stream(&messages, Some(&tools), &think_effort, &mut stream_cb) {
                Ok(res) => {
                    llm_budget.record_success();
                    res
                }
                Err(e) => {
                    llm_budget.record_failure();
                    return Err(e);
                }
            };
            if active_backend != active_backend_name {
                context_budget_chars = self.router.estimate_context_chars(&active_backend);
                println!("  🤖 [LLM] Backend actif : {} (budget contexte: {} chars)", active_backend, context_budget_chars);
                push_live_log("STEP", &format!("🤖 Tour {} [{}] (budget {} chars)", step_order + 1, active_backend, context_budget_chars));
            }
            active_backend_name = active_backend;
            total_tokens += chat_res.total_tokens;
            prompt_tokens_acc += chat_res.prompt_tokens;
            completion_tokens_acc += chat_res.completion_tokens;
            let active_is_local = self.router.backends.iter()
                .find(|b| b.name == active_backend_name || b.id == active_backend_name || b.model == active_backend_name)
                .map(|b| is_local_backend(&b.provider_type, &b.base_url))
                .unwrap_or_else(|| active_backend_name.to_lowercase().contains("ollama"));
            if active_is_local {
                local_tokens += chat_res.total_tokens;
            } else {
                cloud_tokens += chat_res.total_tokens;
            }

            if let Some(ref rc) = chat_res.reasoning_content {
                if !rc.trim().is_empty() {
                    self.record_trace(&run_id, step_order, "thought", None, rc);
                    on_trace(&run_id, step_order, "thought", None, rc, &active_backend_name);
                    step_order += 1;
                }
            }

            let truncated_in_thought = chat_res.content.trim().is_empty()
                && chat_res.reasoning_content.as_deref().map(|r| !r.trim().is_empty()).unwrap_or(false);
            let has_code_fence = chat_res.content.contains("```");
            let fake_tool_json = looks_like_fake_tool_json(&chat_res.content);
            let unfinished_announcement = react_resilience::looks_like_unfinished_thought(&chat_res.content);
            let max_stalls = if self.resolve_architect_pair().is_some() { 3 } else { 5 };
            let normal_stalled = chat_res.tool_calls.is_empty()
                && policy.mode == GovernanceMode::Normal
                && empty_tool_nudges < max_stalls
                && (chat_res.content.matches("```").count() % 2 == 1
                    || truncated_in_thought
                    || fake_tool_json
                    || unfinished_announcement
                    || (used_any_tool_in_run && !chat_res.content.trim().ends_with('?')));
            let arch_stalled = chat_res.tool_calls.is_empty()
                && policy.mode == GovernanceMode::Architecture
                && empty_tool_nudges < max_stalls;
            let constrained_stalled = chat_res.tool_calls.is_empty()
                && policy.mode == GovernanceMode::Constrained
                && empty_tool_nudges < max_stalls
                && (fake_tool_json
                    || (used_any_tool_in_run
                        && !chat_res.content.trim().ends_with('?')
                        && chat_res.content.chars().count() < 200)
                    || (!merged_successfully
                        && (truncated_in_thought
                            || has_code_fence
                            || staged_in_run
                            || unfinished_announcement
                            || has_failed_gate
                            || chat_res.content.chars().count() < 500)));
            let is_final_answer = chat_res.tool_calls.is_empty()
                && !normal_stalled
                && !arch_stalled
                && !constrained_stalled;

            if !chat_res.content.is_empty() {
                if !is_final_answer {
                    self.record_trace(&run_id, step_order, "thought", None, &chat_res.content);
                    on_trace(&run_id, step_order, "thought", None, &chat_res.content, &active_backend_name);
                    step_order += 1;
                }
                if (is_final_answer || empty_tool_nudges == 0) && !fake_tool_json {
                    messages.push(ChatMessage { role: "assistant".to_string(), content: chat_res.content.clone(), images: None });
                }
                if fake_tool_json && messages.len() > 8 {
                    let keep_tail = messages.len().saturating_sub(4);
                    messages.drain(2..keep_tail);
                }
            }

            // S'il n'y a aucun appel d'outil, conclusion (tolérance 5 tours de réflexion/transition avant arrêt)
            if chat_res.tool_calls.is_empty() {
                if normal_stalled {
                    empty_tool_nudges += 1;
                    let has_unclosed_fence = chat_res.content.matches("```").count() % 2 == 1;
                    println!("  🔄 [ANTI-STALL] Transition/réflexion sans outil en Mode 1 ({}/5 consécutifs), relance automatique...", empty_tool_nudges);
                    let msg = if has_unclosed_fence || truncated_in_thought {
                        "Ta réponse précédente a été tronquée avant d'appeler un outil. N'écris pas le code en texte libre : appelle immédiatement `write_file` (avec `append: true` si tu écris un gros fichier en plusieurs morceaux) ou `edit_file`."
                    } else {
                        "ERREUR PROTOCOLE : tu n'as appelé aucun outil (les réponses texte sans outil sont réservées aux questions à l'utilisateur). N'écris pas de phrase d'annonce : émets IMMEDIATEMENT un appel d'outil JSON (`terminal_exec`, `grep_search`, `read_file`, `edit_file`...), ou appelle `finish_task(summary)` si tout est terminé."
                    };
                    messages.push(ChatMessage {
                        role: "user".to_string(),
                        content: msg.to_string(),
                        images: None,
                    });
                    continue;
                }
                if arch_stalled {
                    empty_tool_nudges += 1;
                    println!("  🔄 [ANTI-STALL] Réflexion sans outil en Mode 3 ({}/5 consécutifs), relance automatique...", empty_tool_nudges);
                    let msg = if chat_res.content.is_empty() {
                        "Ta réflexion a été tronquée avant d'appeler un outil. Quand ton plan est prêt, appelle `add_invariant` pour chaque contrat, puis `request_architecture_review`."
                    } else {
                        "En Mode 3 Architecture, dès que ta réflexion d'architecture est prête, appelle `add_invariant` pour formaliser chaque contrat (id, title, statement, target_file, test_query), puis `request_architecture_review` pour soumettre le plan à validation (ou `ask_user_question` si la consigne est ambiguë)."
                    };
                    messages.push(ChatMessage {
                        role: "user".to_string(),
                        content: msg.to_string(),
                        images: None,
                    });
                    continue;
                }
                if constrained_stalled {
                    empty_tool_nudges += 1;
                    println!("  🔄 [ANTI-STALL] Transition/réflexion sans outil en Mode 2 ({}/5 consécutifs), relance automatique...", empty_tool_nudges);
                    let msg = if chat_res.content.contains("architecture_review") {
                        "Tu es déjà en Mode 2 Contraint (l'architecture est scellée) : `architecture_review` n'existe pas ici et ne doit pas être écrit en texte libre. Appelle un outil réel : `write_code`, `shadow_check`, `shadow_validate_and_merge` ou `ask_architect`."
                    } else if truncated_in_thought {
                        "Ta réflexion a été interrompue avant d'appeler un outil. Garde ta réflexion très brève (1 phrase) et n'écris PAS un gros fichier d'un seul bloc : appelle immédiatement `write_code` (`stage_only: true`, max ~35 lignes) pour écrire uniquement le premier bloc (ou un seul test), puis utilise `append: true` pour ajouter la suite morceau par morceau."
                    } else if merged_successfully {
                        "Poursuis : si tous les contrats sont fusionnés et vérifiés, appelle `finish_task(summary)` avec le bilan complet (fichiers, contrats, résultats des tests). Sinon appelle ton prochain outil (`write_code`, `shadow_check`, `shadow_validate_and_merge`)."
                    } else {
                        "Poursuis : appelle l'outil suivant (`write_code`, `shadow_check`, ou `shadow_validate_and_merge` si les fichiers sont déjà stagés dans le shadow worktree, ou `ask_user_question` en cas d'ambiguïté)."
                    };
                    messages.push(ChatMessage {
                        role: "user".to_string(),
                        content: msg.to_string(),
                        images: None,
                    });
                    continue;
                }
                if empty_tool_nudges >= max_stalls {
                    stalled_out = true;
                    let preview: String = chat_res.content.trim().chars().take(160).collect();
                    final_answer = format!(
                        "⚠️ Arrêt : le modèle a répondu {} fois de suite sans appel d'outil ni `finish_task` (dernier message : « {} »). Tu peux demander « Continue ».",
                        empty_tool_nudges, preview
                    );
                    self.record_trace(&run_id, step_order, "answer", None, &final_answer);
                    on_trace(&run_id, step_order, "answer", None, &final_answer, &active_backend_name);
                    break;
                }
                let supervisor_res = if policy.mode == GovernanceMode::Constrained
                    && arch_supervisions < 3
                    && self.resolve_architect_pair().is_some()
                {
                    Some(self.supervise_dual_head_end_of_run(
                        &policy,
                        &chat_res.content,
                        empty_tool_nudges,
                        merged_successfully,
                        staged_in_run,
                        &last_probe_summary,
                    ))
                } else if mode1_bi
                    && mode1_deleg.active
                    && arch_supervisions < 3
                    && self.resolve_architect_pair().is_some()
                {
                    Some(self.supervise_mode1_end_of_run(
                        &mode1_deleg,
                        &chat_res.content,
                        empty_tool_nudges,
                        &wrote_files_mode1,
                        &last_terminal_summary,
                    ))
                } else {
                    None
                };

                if let Some(res) = supervisor_res {
                    match res {
                        Ok((SupervisorVerdict::Continue { instruction }, arch_name, arch_toks, arch_local)) => {
                            total_tokens += arch_toks;
                            if arch_local { local_tokens += arch_toks; } else { cloud_tokens += arch_toks; }
                            arch_supervisions += 1;
                            empty_tool_nudges = 0;
            used_any_tool_in_run = true;
                            let log_msg = format!(
                                "🏛️ [SUPERVISEUR ARCHITECTE {}/3 ({}) → CONTINUE] {}",
                                arch_supervisions, arch_name, instruction
                            );
                            println!("  {}", log_msg);
                            push_live_log("ARCH", &log_msg);
                            self.record_trace(&run_id, step_order, "thought", None, &log_msg);
                            on_trace(&run_id, step_order, "thought", None, &log_msg, &active_backend_name);
                            step_order += 1;
                            messages.push(ChatMessage {
                                role: "user".to_string(),
                                content: format!(
                                    "[SUPERVISION ARCHITECTE {}/3 — RELANCE AUTOMATIQUE]\n{}",
                                    arch_supervisions, instruction
                                ),
                                images: None,
                            });
                            continue;
                        }
                        Ok((SupervisorVerdict::NeedsUser { question }, arch_name, arch_toks, arch_local)) => {
                            total_tokens += arch_toks;
                            if arch_local { local_tokens += arch_toks; } else { cloud_tokens += arch_toks; }
                            if mode1_bi && mode1_deleg.active {
                                set_mode1_delegation_state(self.conn, &Mode1DelegationState::default());
                            }
                            let msg = format!("🏛️ **Arbitrage Architecte ({}) :**\n\n{}", arch_name, question);
                            final_answer = msg;
                            self.record_trace(&run_id, step_order, "answer", None, &final_answer);
                            on_trace(&run_id, step_order, "answer", None, &final_answer, &active_backend_name);
                            break;
                        }
                        Ok((SupervisorVerdict::Delivered { message }, arch_name, arch_toks, arch_local)) => {
                            total_tokens += arch_toks;
                            if arch_local { local_tokens += arch_toks; } else { cloud_tokens += arch_toks; }
                            if mode1_bi && mode1_deleg.active {
                                set_mode1_delegation_state(self.conn, &Mode1DelegationState::default());
                            }
                            let arch_log = format!("🏛️ [SUPERVISEUR ARCHITECTE ({}) → DELIVERED]", arch_name);
                            push_live_log("ARCH", &arch_log);
                            self.record_trace(&run_id, step_order, "thought", None, &arch_log);
                            on_trace(&run_id, step_order, "thought", None, &arch_log, &active_backend_name);
                            step_order += 1;
                            let worker_trimmed = chat_res.content.trim();
                            let worker_incomplete = worker_trimmed.is_empty()
                                || worker_trimmed.ends_with(':')
                                || react_resilience::looks_like_unfinished_thought(worker_trimmed);
                            final_answer = if !worker_incomplete {
                                chat_res.content
                            } else {
                                message.unwrap_or_else(|| "✅ Livraison validée par le superviseur Architecte.".to_string())
                            };
                            self.record_trace(&run_id, step_order, "answer", None, &final_answer);
                            on_trace(&run_id, step_order, "answer", None, &final_answer, &active_backend_name);
                            break;
                        }
                        Err(e) => {
                            println!("  ⚠️ [SUPERVISEUR ARCHITECTE] Indisponible ({}), sortie standard.", e);
                        }
                    }
                }
                final_answer = chat_res.content;
                self.record_trace(&run_id, step_order, "answer", None, &final_answer);
                on_trace(&run_id, step_order, "answer", None, &final_answer, &active_backend_name);
                break;
            }
            empty_tool_nudges = 0;
            used_any_tool_in_run = true;

            // Exécution des outils demandés (parallèle si plusieurs appels read-only)
            let all_readonly_batch = chat_res.tool_calls.len() > 1
                && chat_res.tool_calls.iter().all(|c| matches!(c.name.as_str(), "read_file" | "list_files" | "grep_search" | "atlas_query"));

            let batch_results: Vec<(String, Option<String>)> = if all_readonly_batch {
                let mut results: Vec<Option<(String, Option<String>)>> = vec![None; chat_res.tool_calls.len()];
                let mut misses: Vec<(usize, &str, &Value)> = Vec::new();
                for (idx, call) in chat_res.tool_calls.iter().enumerate() {
                    if call.name == "read_file" {
                        let args_key = normalize_cache_args_key(&self.workspace_root, &call.arguments);
                        if let Some(cached) = tool_cache.get(&call.name, &args_key) {
                            println!("  ♻️ [TOOL CACHE] HIT {} {}", call.name, args_key);
                            results[idx] = Some((cached.to_string(), None));
                            continue;
                        }
                    }
                    misses.push((idx, call.name.as_str(), &call.arguments));
                }
                if !misses.is_empty() {
                    let computed: Vec<(usize, (String, Option<String>))> = std::thread::scope(|s| {
                        let ws_root = self.workspace_root.as_path();
                        let policy_ref = &policy;
                        let handles: Vec<_> = misses.into_iter().map(|(idx, name, args)| {
                            s.spawn(move || {
                                let out = Self::exec_readonly_tool(ws_root, name, args, policy_ref);
                                (idx, (out, None))
                            })
                        }).collect();
                        handles.into_iter().map(|h| h.join().unwrap_or_else(|_| (0, ("{\"status\":\"error\",\"error\":\"thread panic\"}".to_string(), None)))).collect()
                    });
                    for (idx, res) in computed {
                        results[idx] = Some(res);
                    }
                }
                results.into_iter().map(|r| r.unwrap_or_else(|| (String::new(), None))).collect()
            } else {
                Vec::new()
            };

            for (call_idx, call) in chat_res.tool_calls.into_iter().enumerate() {
                let fn_name = &call.name;
                let active_dialect: Option<Value> = self.conn
                    .query_row::<Option<String>, _, _>(
                        "SELECT dialect_profile FROM model_providers WHERE name = ?1 OR id = ?1 OR model = ?1 LIMIT 1",
                        params![active_backend_name],
                        |r| r.get(0),
                    )
                    .ok()
                    .flatten()
                    .and_then(|s| serde_json::from_str::<Value>(&s).ok());
                let normalized_args = normalize_tool_args_for_dialect(fn_name, &call.arguments, active_dialect.as_ref());
                let fn_args = &normalized_args;

                self.record_trace(&run_id, step_order, "tool_call", Some(fn_name), &fn_args.to_string());
                on_trace(&run_id, step_order, "tool_call", Some(fn_name), &fn_args.to_string(), &active_backend_name);
                step_order += 1;

                println!("  ⚡ [GOUVERNANCE IDE] {} {:?}", fn_name, fn_args);
                push_live_log("TOOL", &format!("⚙ Appel {}({})", fn_name, context_trimmer::truncate_tool_output(&fn_args.to_string(), 180)));
                let args_key = normalize_cache_args_key(&self.workspace_root, fn_args);
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                std::hash::Hash::hash(&args_key, &mut hasher);
                let args_hash = std::hash::Hasher::finish(&hasher);
                loop_detector.observe(fn_name, args_hash);
                let sig = format!("{}:{}", fn_name, args_key);
                if last_tool_sig.as_deref() == Some(&sig) {
                    repeat_count += 1;
                } else {
                    last_tool_sig = Some(sig);
                    repeat_count = 1;
                }

                let is_cacheable_read = matches!(fn_name.as_str(), "read_file");

                let (raw_output, interrupt_action) = if all_readonly_batch {
                    batch_results[call_idx].clone()
                } else if is_cacheable_read {
                    if let Some(cached) = tool_cache.get(fn_name, &args_key) {
                        println!("  ♻️ [TOOL CACHE] HIT {} {}", fn_name, args_key);
                        (cached.to_string(), None)
                    } else {
                        self.dispatch_tool(fn_name, fn_args, &policy, &mut failure_counts)
                    }
                } else {
                    self.dispatch_tool(fn_name, fn_args, &policy, &mut failure_counts)
                };

                let sanitized_output = log_sanitizer::sanitize_text(&raw_output);
                let mut tool_output = if raw_output.contains("\"awaiting_approval\"") {
                    sanitized_output
                } else {
                    context_trimmer::truncate_tool_output(&sanitized_output, 16_000)
                };
                push_live_log("OUTPUT", &format!("← {} : {}", fn_name, context_trimmer::truncate_tool_output(&tool_output, 220)));
                if repeat_count >= 3 {
                    tool_output.push_str("\n\n[ANTI-LOOP] Attention : tu viens de répéter exactement le même appel 3 fois de suite. Change d'approche, passe à l'étape suivante ou conclus.");
                    repeat_count = 0;
                } else if let loop_detector::Verdict::LoopDetected { rule, confidence } = loop_detector.evaluate() {
                    tool_output.push_str(&format!("\n\n[ANTI-LOOP:{}] Motif répétitif ou cyclique détecté (score {}). Change d'approche ou passe à l'étape suivante.", rule, confidence));
                    loop_detector.reset_progress();
                }

                let is_tool_error = raw_output.contains("\"status\":\"error\"") || raw_output.contains("\"status\": \"error\"");
                if is_cacheable_read && interrupt_action.is_none() && !is_tool_error {
                    let path_hint = match fn_name.as_str() {
                        "read_file" => fn_args["path"].as_str(),
                        "list_files" | "grep_search" => fn_args["root_path"].as_str().or(Some(".")),
                        _ => None,
                    };
                    tool_cache.insert(fn_name, &args_key, tool_output.clone(), path_hint);
                } else if fn_name == "terminal_exec" {
                    last_terminal_summary = context_trimmer::truncate_tool_output(&tool_output, 1_200);
                } else if matches!(fn_name.as_str(), "add_invariant" | "submit_invariants") {
                    loop_detector.reset_progress();
                    tool_cache.invalidate_path(&policy.invariants_file);
                    tool_cache.invalidate_path("invariants.json");
                } else if matches!(fn_name.as_str(), "write_code" | "edit_file" | "write_file" | "shadow_copy" | "shadow_validate_and_merge" | "shadow_check") {
                    if !is_tool_error {
                        loop_detector.reset_progress();
                        consecutive_malformed_write_code = 0;
                    } else if fn_name == "write_code"
                        && raw_output.contains("caractères interdits ou fragments JSON collés")
                    {
                        consecutive_malformed_write_code += 1;
                        if consecutive_malformed_write_code >= 3 {
                            final_answer = "⚠️ Arrêt : 3 appels `write_code` malformés consécutifs (fragments JSON/quotes collés dans `target_file`). Relance dans un `New` chat avec `Effort: Low`/`Off`, ou change temporairement de Worker.".to_string();
                            self.record_trace(&run_id, step_order, "answer", None, &final_answer);
                            on_trace(&run_id, step_order, "answer", None, &final_answer, &active_backend_name);
                            break 'react_loop;
                        }
                    } else {
                        consecutive_malformed_write_code = 0;
                    }
                    if matches!(fn_name.as_str(), "write_file" | "edit_file") && !is_tool_error {
                        if let Some(p) = fn_args["path"].as_str() {
                            if !wrote_files_mode1.iter().any(|x| x == p) {
                                wrote_files_mode1.push(p.to_string());
                            }
                        }
                    }
                    if matches!(fn_name.as_str(), "write_code" | "shadow_validate_and_merge" | "shadow_check") {
                        last_probe_summary = context_trimmer::truncate_tool_output(&tool_output, 1_200);
                    }
                    if matches!(fn_name.as_str(), "write_code" | "shadow_copy") && raw_output.contains("\"status\":\"STAGED\"") {
                        staged_in_run = true;
                    }
                    if matches!(fn_name.as_str(), "write_code" | "shadow_validate_and_merge")
                        && (raw_output.contains("\"failed_probe_id\"") || raw_output.contains("\"error\""))
                    {
                        has_failed_gate = true;
                    }
                    if matches!(fn_name.as_str(), "write_code" | "shadow_validate_and_merge") && raw_output.contains("\"merged_to_workspace\":true") {
                        merged_successfully = true;
                        staged_in_run = false;
                        has_failed_gate = false;
                    }
                    if let Some(path) = fn_args["path"].as_str().or_else(|| fn_args["target_file"].as_str()) {
                        let clean = path.replace('\\', "/");
                        let rel = clean
                            .strip_prefix(".ide/shadow_worktree/")
                            .or_else(|| clean.strip_prefix("./"))
                            .unwrap_or(&clean);
                        tool_cache.invalidate_path(path);
                        tool_cache.invalidate_path(rel);
                        let active_sh = self.effective_shadow_path(&policy);
                        let shadow_prefixed = format!("{}/{}", active_sh.trim_end_matches('/'), rel.trim_start_matches('/'));
                        tool_cache.invalidate_path(&shadow_prefixed);
                    }
                    if let Some(files_arr) = fn_args["files"].as_array() {
                        for item in files_arr {
                            if let Some(p) = item["target_file"].as_str().or_else(|| item["path"].as_str()) {
                                let clean = p.replace('\\', "/");
                                let rel = clean
                                    .strip_prefix(".ide/shadow_worktree/")
                                    .or_else(|| clean.strip_prefix("./"))
                                    .unwrap_or(&clean);
                                tool_cache.invalidate_path(p);
                                tool_cache.invalidate_path(rel);
                                let active_sh = self.effective_shadow_path(&policy);
                                let shadow_prefixed = format!("{}/{}", active_sh.trim_end_matches('/'), rel.trim_start_matches('/'));
                                tool_cache.invalidate_path(&shadow_prefixed);
                            }
                        }
                    }
                }

                if matches!(interrupt_action.as_deref(), Some("user_question") | Some("finish_task")) {
                    if interrupt_action.as_deref() == Some("finish_task")
                        && policy.mode == GovernanceMode::Constrained
                        && staged_in_run
                        && !merged_successfully
                    {
                        let blocked_msg = serde_json::json!({
                            "status": "error",
                            "error": "Impossible d'appeler finish_task : des modifications sont encore dans .ide/shadow_worktree et non fusionnées. Appelle d'abord shadow_validate_and_merge."
                        }).to_string();
                        self.record_trace(&run_id, step_order, "tool_output", Some(fn_name), &blocked_msg);
                        on_trace(&run_id, step_order, "tool_output", Some(fn_name), &blocked_msg, &active_backend_name);
                        step_order += 1;
                        messages.push(ChatMessage {
                            role: "user".to_string(),
                            content: format_tool_observation(fn_name, fn_args, &blocked_msg),
                            images: None,
                        });
                        continue;
                    }
                    final_answer = raw_output;
                    self.record_trace(&run_id, step_order, "answer", None, &final_answer);
                    on_trace(&run_id, step_order, "answer", None, &final_answer, &active_backend_name);
                    break 'react_loop;
                }

                self.record_trace(&run_id, step_order, "tool_output", Some(fn_name), &tool_output);
                on_trace(&run_id, step_order, "tool_output", Some(fn_name), &tool_output, &active_backend_name);
                step_order += 1;

                messages.push(ChatMessage {
                    role: "user".to_string(),
                    content: format_tool_observation(fn_name, fn_args, &tool_output),
                    images: None,
                });

                // Contrainte 5 : Interruption propre de la boucle ReAct si une action humaine est requise
                if let Some(action) = interrupt_action {
                    let duration_ms = start.elapsed().as_millis();
        let cache_stats = tool_cache.stats();
        let budget_stats = llm_budget.stats();
        println!(
            "  📊 [TELEMETRY] ToolCache(hits={}, misses={}, len={}) | RetryBudget(failures={}, open={})",
            cache_stats.hits, cache_stats.misses, cache_stats.len, budget_stats.failures, budget_stats.is_open
        );
                    println!("  ⏸️ [GOUVERNANCE IDE] Interruption (awaiting_approval:{}, {}ms)", action, duration_ms);
                    let saved_interrupt = context_trimmer::truncate_tool_output(&tool_output, 4_000);
                    self.conn.execute(
                        "UPDATE runs SET status = 'awaiting_approval', completed_at = CURRENT_TIMESTAMP, duration_ms = ?1, total_tokens = ?2, prompt_tokens = ?6, completion_tokens = ?7, final_answer = ?4, model = CASE WHEN ?5 != '' THEN ?5 ELSE model END WHERE id = ?3",
                        params![duration_ms as i64, total_tokens as i64, run_id, saved_interrupt, active_backend_name, prompt_tokens_acc as i64, completion_tokens_acc as i64],
                    ).ok();

                    return Ok(ReActResult {
                        run_id,
                        status: format!("awaiting_approval:{}", action),
                        answer: tool_output,
                        steps_count: step_order,
                        total_tokens,
                        local_tokens,
                        cloud_tokens,
                        duration_ms,
                        backend_used: active_backend_name,
                    });
                }
            }
        }

        let duration_ms = start.elapsed().as_millis();
        let cache_stats = tool_cache.stats();
        let budget_stats = llm_budget.stats();
        println!(
            "  📊 [TELEMETRY] ToolCache(hits={}, misses={}, len={}) | RetryBudget(failures={}, open={})",
            cache_stats.hits, cache_stats.misses, cache_stats.len, budget_stats.failures, budget_stats.is_open
        );

        if final_answer.is_empty() {
            final_answer = if empty_tool_nudges >= 5 {
                "⚠️ L'agent s'est arrêté après 5 relances consécutives sans appel d'outil ni réponse finale (réflexion tronquée ou modèle bloqué). Tu peux réduire l'effort de réflexion (`off`/`low`) et demander « Continue ».".to_string()
            } else {
                format!(
                    "⚠️ Reached max step limit ({}) without a final answer. You can ask me to continue.",
                    self.max_steps
                )
            };
            self.record_trace(&run_id, step_order, "answer", None, &final_answer);
            on_trace(&run_id, step_order, "answer", None, &final_answer, &active_backend_name);
            println!("  ⚠️ [IDE GOVERNANCE] Max steps limit ({}) reached ({}ms)", self.max_steps, duration_ms);
        } else {
            println!("  ✅ [IDE GOVERNANCE] Run completed ({} steps, {}ms)", step_order, duration_ms);
            push_live_log("DONE", &format!("✅ Run {} terminé ({} étapes, {}ms)", run_id, step_order, duration_ms));
        }

        self.run_ide_hooks("on_run_complete");

        let final_status = if stalled_out { "failed" } else { "success" };
        let saved_answer = context_trimmer::truncate_tool_output(&final_answer, 4_000);
        self.conn.execute(
            "UPDATE runs SET status = ?6, completed_at = CURRENT_TIMESTAMP, duration_ms = ?1, total_tokens = ?2, prompt_tokens = ?7, completion_tokens = ?8, final_answer = ?4, model = CASE WHEN ?5 != '' THEN ?5 ELSE model END WHERE id = ?3",
            params![duration_ms as i64, total_tokens as i64, run_id, saved_answer, active_backend_name, final_status, prompt_tokens_acc as i64, completion_tokens_acc as i64],
        ).ok();

        Ok(ReActResult {
            run_id,
            status: final_status.to_string(),
            answer: final_answer,
            steps_count: step_order,
            total_tokens,
            local_tokens,
            cloud_tokens,
            duration_ms,
            backend_used: active_backend_name,
        })
    }

    pub fn run(&self, prompt: &str) -> Result<ReActResult, String> {
        self.run_with_callback(prompt, |_, _, _, _, _, _| {})
    }

    fn create_checkpoint(&self, run_id: &str) {
        if !self.workspace_root.join(".git").exists() {
            return;
        }
        if let Ok(out) = crate::hidden_command("git")
            .args(["stash", "create", "earnest-checkpoint"])
            .current_dir(&self.workspace_root)
            .output()
        {
            let hash = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let target = if hash.is_empty() { "HEAD" } else { hash.as_str() };
            let _ = crate::hidden_command("git")
                .args(["tag", "-f", "earnest-checkpoint-latest", target])
                .current_dir(&self.workspace_root)
                .output();
            let ref_name = format!("refs/earnest/checkpoints/{}", run_id);
            let _ = crate::hidden_command("git")
                .args(["update-ref", &ref_name, target])
                .current_dir(&self.workspace_root)
                .output();
            println!("  🔖 [CHECKPOINT] Sauvegardé ({} -> {})", run_id, target);
            push_live_log("INFO", &format!("🔖 Checkpoint {} ({})", run_id, target));
        }
    }

    fn run_ide_hooks(&self, event: &str) {
        let hooks_path = self.workspace_root.join(".ide/hooks.json");
        let Ok(content) = std::fs::read_to_string(&hooks_path) else { return };
        let Ok(val) = serde_json::from_str::<Value>(&content) else { return };
        let Some(cmds) = val[event].as_array() else { return };
        for cmd_val in cmds {
            let Some(cmd) = cmd_val.as_str() else { continue };
            push_live_log("HOOK", &format!("🪝 [{}] {}", event, cmd));
            println!("  🪝 [HOOK {}] {}", event, cmd);
            let status = if cfg!(target_os = "windows") {
                crate::hidden_command("powershell")
                    .args(["-NoProfile", "-Command", cmd])
                    .current_dir(&self.workspace_root)
                    .status()
            } else {
                crate::hidden_command("sh").args(["-c", cmd]).current_dir(&self.workspace_root).status()
            };
            if let Ok(s) = status {
                if !s.success() {
                    push_live_log("WARN", &format!("⚠️ [HOOK {}] '{}' exited with {}", event, cmd, s));
                    println!("  ⚠️ [HOOK {}] '{}' exited with {}", event, cmd, s);
                }
            }
        }
    }

    fn is_safe_hook_or_shell(cmd: &str) -> Result<(), String> {
        let lower = cmd.to_ascii_lowercase();
        if lower.contains("rm -rf /")
            || lower.contains("format c:")
            || lower.contains("del /s /q c:\\")
            || lower.contains("shutdown ")
        {
            return Err("Commande dangereuse refusée par sécurité.".to_string());
        }
        Ok(())
    }

    fn load_json_map(path: &Path) -> serde_json::Map<String, Value> {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default()
    }

    fn save_json_map(path: &Path, map: &serde_json::Map<String, Value>) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let body = serde_json::to_string_pretty(&Value::Object(map.clone()))
            .map_err(|e| e.to_string())?;
        std::fs::write(path, body).map_err(|e| e.to_string())
    }

    fn tool_register_hook(&self, args: &Value) -> String {
        let event = args["event"].as_str().unwrap_or("").trim();
        let command = args["command"].as_str().unwrap_or("").trim();
        if !matches!(event, "pre_run" | "post_write_code" | "on_run_complete") {
            return serde_json::json!({
                "status": "error",
                "error": "event invalide (attendu: pre_run, post_write_code, on_run_complete)"
            }).to_string();
        }
        if command.is_empty() {
            return serde_json::json!({"status": "error", "error": "champ 'command' requis"}).to_string();
        }
        if let Err(e) = Self::is_safe_hook_or_shell(command) {
            return serde_json::json!({"status": "error", "error": e}).to_string();
        }
        let path = self.workspace_root.join(".ide/hooks.json");
        let mut map = Self::load_json_map(&path);
        let mut arr = map
            .get(event)
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        if !arr.iter().any(|v| v.as_str() == Some(command)) {
            arr.push(Value::String(command.to_string()));
        }
        map.insert(event.to_string(), Value::Array(arr));
        match Self::save_json_map(&path, &map) {
            Ok(_) => serde_json::json!({
                "status": "ok",
                "event": event,
                "command": command,
                "hooks_file": ".ide/hooks.json"
            }).to_string(),
            Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
        }
    }

    pub fn with_subagent_bus<T>(
        f: impl FnOnce(&earnest_subagent_bus::SubagentBus) -> Result<T, String>,
    ) -> Result<T, String> {
        static BUS: OnceLock<Mutex<Option<earnest_subagent_bus::SubagentBus>>> = OnceLock::new();
        let lock = BUS.get_or_init(|| Mutex::new(None));
        let mut guard = lock
            .lock()
            .map_err(|_| "Verrou interne SubagentBus corrompu".to_string())?;
        if guard.is_none() {
            let dir = crate::db::connection::get_data_dir().join("subagent_bus");
            let bus = earnest_subagent_bus::SubagentBus::open(&dir)
                .map_err(|e| format!("Ouverture SubagentBus: {e}"))?;
            let _ = bus.prune_older_than_days(90);
            *guard = Some(bus);
        }
        let bus = guard
            .as_ref()
            .ok_or_else(|| "SubagentBus indisponible".to_string())?;
        f(bus)
    }

    fn tool_spawn_subagent(&self, args: &Value) -> String {
        let role = args["role"].as_str().unwrap_or("Subagent").trim();
        let kind_str = args["kind"].as_str().unwrap_or("research").trim();
        let prompt = args["prompt"].as_str().unwrap_or("").trim();
        let max_steps = args["max_steps"].as_u64().unwrap_or(8).clamp(1, 16) as usize;

        if prompt.is_empty() {
            return serde_json::json!({"status": "error", "error": "Champ 'prompt' requis."})
                .to_string();
        }

        let kind = match earnest_subagent_bus::SubagentKind::parse(kind_str) {
            Ok(k) => k,
            Err(e) => {
                return serde_json::json!({"status": "error", "error": e.to_string()}).to_string()
            }
        };
        if !kind.is_read_only() {
            return serde_json::json!({
                "status": "error",
                "error": "Seuls les sous-agents lecture seule (research, kb_auditor, test_inspector, reviewer) sont autorisés."
            })
            .to_string();
        }

        let model_name = self
            .router
            .backends
            .first()
            .map(|b| b.model.clone())
            .unwrap_or_else(|| "default".to_string());
        let parent_run_id = format!("proj:{}", self.project_id);
        let ws_str = self.workspace_root.to_string_lossy().to_string();

        let subagent_id = match Self::with_subagent_bus(|bus| {
            let rec = bus
                .register_subagent(&parent_run_id, role, kind, &model_name, &ws_str)
                .map_err(|e| e.to_string())?;
            bus.update_status(&rec.id, earnest_subagent_bus::SubagentStatus::Running)
                .map_err(|e| e.to_string())?;
            bus.post_message(&parent_run_id, "coordinator", &rec.id, "task", prompt)
                .map_err(|e| e.to_string())?;
            Ok(rec.id)
        }) {
            Ok(id) => id,
            Err(e) => return serde_json::json!({"status": "error", "error": e}).to_string(),
        };

        push_live_log(
            "INFO",
            &format!("🤖 [Sous-agent {} ({})] {}...", subagent_id, kind.as_str(), role),
        );

        let allowed: Vec<String> = earnest_subagent_bus::allowed_tools_for(kind)
            .into_iter()
            .map(str::to_string)
            .collect();
        let child = ReActEngine::new(self.conn, self.router, &self.project_id)
            .with_workspace(&self.workspace_root)
            .with_allowed_tools(allowed, max_steps);

        let child_prompt = format!(
            "[SOUS-AGENT LECTURE SEULE: {} ({})]\n\
             Tu as uniquement des outils de lecture/recherche. Réponds par une synthèse factuelle et concise (fichiers, symboles, preuves).\n\n\
             Mission :\n{}",
            role,
            kind.as_str(),
            prompt
        );

        let t0 = std::time::Instant::now();
        let res = child.run_with_callback_and_images(&child_prompt, &[], |_, _, _, _, _, _| {});
        let duration_ms = t0.elapsed().as_millis() as u64;

        match res {
            Ok(r) => {
                let tokens = r.total_tokens as u64;
                let summary = r.answer.clone();
                let _ = Self::with_subagent_bus(|bus| {
                    bus.record_outcome(&subagent_id, &summary, Vec::new(), tokens, duration_ms)
                        .map_err(|e| e.to_string())?;
                    bus.update_status(
                        &subagent_id,
                        earnest_subagent_bus::SubagentStatus::Completed,
                    )
                    .map_err(|e| e.to_string())?;
                    bus.post_message(&parent_run_id, &subagent_id, "coordinator", "report", &summary)
                        .map_err(|e| e.to_string())?;
                    Ok(())
                });
                serde_json::json!({
                    "status": "completed",
                    "subagent_id": subagent_id,
                    "kind": kind.as_str(),
                    "role": role,
                    "summary": summary,
                    "tokens": tokens,
                    "duration_ms": duration_ms
                })
                .to_string()
            }
            Err(err) => {
                let _ = Self::with_subagent_bus(|bus| {
                    let _ = bus.record_outcome(&subagent_id, &err, Vec::new(), 0, duration_ms);
                    let _ = bus.update_status(
                        &subagent_id,
                        earnest_subagent_bus::SubagentStatus::Failed,
                    );
                    let _ = bus.post_message(&parent_run_id, &subagent_id, "coordinator", "error", &err);
                    Ok(())
                });
                serde_json::json!({
                    "status": "failed",
                    "subagent_id": subagent_id,
                    "kind": kind.as_str(),
                    "role": role,
                    "error": err,
                    "duration_ms": duration_ms
                })
                .to_string()
            }
        }
    }
    /// Brique 3 — Batch parallèle borné de sous-agents lecture seule.
    /// `tasks` = tableau de `{ role, kind, prompt, max_steps }`.
    fn tool_spawn_subagents_batch(&self, args: &Value) -> String {
        let tasks = match args["tasks"].as_array() {
            Some(t) if !t.is_empty() => t,
            _ => {
                return serde_json::json!({
                    "status": "error",
                    "error": "Champ 'tasks' (tableau non vide) requis."
                })
                .to_string()
            }
        };

        let specs: Vec<crate::engine::subagents::BatchTaskSpec> = tasks
            .iter()
            .enumerate()
            .map(|(i, t)| crate::engine::subagents::BatchTaskSpec {
                id: format!("batch_{i}_{}", &uuid::Uuid::new_v4().to_string()[..8]),
                role: t["role"].as_str().unwrap_or("Subagent").trim().to_string(),
                kind: t["kind"].as_str().unwrap_or("research").trim().to_string(),
                prompt: t["prompt"].as_str().unwrap_or("").trim().to_string(),
                max_steps: t["max_steps"].as_u64().unwrap_or(8).clamp(1, 16) as usize,
                owned_paths: Vec::new(),
            })
            .collect();

        // Refus de tout kind mutative (worker) dans ce batch lecture seule.
        for spec in &specs {
            match earnest_subagent_bus::SubagentKind::parse(&spec.kind) {
                Ok(k) if k.is_read_only() => {}
                Ok(_) => {
                    return serde_json::json!({
                        "status": "error",
                        "error": format!(
                            "spawn_subagents_batch n'accepte que des kinds lecture seule; '{}' est mutative (utilisez delegate_worker_batch).",
                            spec.kind
                        )
                    })
                    .to_string();
                }
                Err(e) => {
                    return serde_json::json!({"status": "error", "error": e.to_string()}).to_string();
                }
            }
        }

        let is_local = self
            .router
            .backends
            .first()
            .map(|b| is_local_backend(&b.provider_type, &b.base_url))
            .unwrap_or(false);
        let limit = crate::engine::subagents::concurrency_limit(is_local);
        let parent_run_id = crate::engine::subagents::parent_run_id_for_project(&self.project_id);
        let ws_str = self.workspace_root.to_string_lossy().to_string();

        push_live_log(
            "INFO",
            &format!(
                "🧵 [Batch {} tâches, concurrence bornée={limit}] lancement…",
                specs.len()
            ),
        );

        let project_id_str = self.project_id.clone();
        let (results, _peak) = crate::engine::subagents::run_batch_bounded(&specs, limit, move |spec| {
            if crate::engine::react::cancel_run_flag() {
                return Err("Batch annulé (CANCEL_RUN)".to_string());
            }
            Self::run_readonly_subagent_standalone(&project_id_str, &parent_run_id, spec, &ws_str)
        });

        let mut out = Vec::new();
        let mut ok_count = 0usize;
        for (spec, res) in specs.iter().zip(results.iter()) {
            match res {
                Ok(summary) => {
                    ok_count += 1;
                    out.push(serde_json::json!({
                        "subagent_id": spec.id,
                        "role": spec.role,
                        "kind": spec.kind,
                        "status": "completed",
                        "summary": summary
                    }));
                }
                Err(err) => {
                    out.push(serde_json::json!({
                        "subagent_id": spec.id,
                        "role": spec.role,
                        "kind": spec.kind,
                        "status": "failed",
                        "error": err
                    }));
                }
            }
        }

        serde_json::json!({
            "status": if ok_count > 0 { "completed" } else { "failed" },
            "batch_size": specs.len(),
            "succeeded": ok_count,
            "concurrency_limit": limit,
            "is_local_backend": is_local,
            "results": out
        })
        .to_string()
    }

    /// Exécute UN sous-agent lecture seule pour le batch (thread worker).
    fn run_readonly_subagent_standalone(
        project_id: &str,
        parent_run_id: &str,
        spec: &crate::engine::subagents::BatchTaskSpec,
        ws_str: &str,
    ) -> Result<String, String> {
        // Chaque thread ouvre sa propre connexion SQLite (`Connection` n'est pas `Sync`).
        let conn = crate::db::connection::get_connection(None)
            .map_err(|e| format!("connexion thread worker: {e}"))?;
        let router = crate::llm::router::LLMRouter::from_db(&conn);
        let model_name = router
            .backends
            .first()
            .map(|b| b.model.clone())
            .unwrap_or_else(|| "default".to_string());

        let subagent_id = Self::with_subagent_bus(|bus| {
            let kind = earnest_subagent_bus::SubagentKind::parse(&spec.kind)
                .map_err(|e| e.to_string())?;
            let rec = bus
                .register_subagent(parent_run_id, &spec.role, kind, &model_name, ws_str)
                .map_err(|e| e.to_string())?;
            bus.update_status(&rec.id, earnest_subagent_bus::SubagentStatus::Running)
                .map_err(|e| e.to_string())?;
            bus.post_message(parent_run_id, "coordinator", &rec.id, "task", &spec.prompt)
                .map_err(|e| e.to_string())?;
            Ok(rec.id)
        })?;

        let allowed: Vec<String> = earnest_subagent_bus::allowed_tools_for(
            earnest_subagent_bus::SubagentKind::parse(&spec.kind).unwrap_or(earnest_subagent_bus::SubagentKind::Research),
        )
        .into_iter()
        .map(str::to_string)
        .collect();

        let child = ReActEngine::new(&conn, &router, &format!("{}/sub_{}", project_id, &subagent_id))
            .with_workspace(std::path::Path::new(ws_str))
            .with_allowed_tools(allowed, spec.max_steps);

        let child_prompt = format!(
            "[SOUS-AGENT LECTURE SEULE: {} ({})]\n\
             Réponds par une synthèse factuelle et concise (fichiers, symboles, preuves).\n\n\
             Mission :\n{}",
            spec.role, spec.kind, spec.prompt
        );

        let t0 = std::time::Instant::now();
        let res = child.run_with_callback_and_images(&child_prompt, &[], |_, _, _, _, _, _| {});
        let duration_ms = t0.elapsed().as_millis() as u64;

        match res {
            Ok(r) => {
                let tokens = r.total_tokens as u64;
                let summary = r.answer.clone();
                let _ = Self::with_subagent_bus(|bus| {
                    let _ = bus.record_outcome(&subagent_id, &summary, Vec::new(), tokens, duration_ms);
                    let _ = bus.update_status(&subagent_id, earnest_subagent_bus::SubagentStatus::Completed);
                    let _ = bus.post_message(parent_run_id, &subagent_id, "coordinator", "report", &summary);
                    Ok(())
                });
                if let Some(tx) = crate::tools::hitl::current_live_sender() {
                    crate::tools::hitl::emit_subagent_update(
                        &tx,
                        &crate::engine::subagents::subagent_update_payload(
                            &subagent_id,
                            &spec.role,
                            &spec.kind,
                            "completed",
                            duration_ms,
                            tokens,
                            &summary,
                        ),
                    );
                }
                Ok(summary)
            }
            Err(err) => {
                let _ = Self::with_subagent_bus(|bus| {
                    let _ = bus.record_outcome(&subagent_id, &err, Vec::new(), 0, duration_ms);
                    let _ = bus.update_status(&subagent_id, earnest_subagent_bus::SubagentStatus::Failed);
                    let _ = bus.post_message(parent_run_id, &subagent_id, "coordinator", "error", &err);
                    Ok(())
                });
                Err(err)
            }
        }
    }

    /// Brique 4 — Batch de workers d'écriture isolés (worktree shadow dédié).
    /// Chaque worker est limité à ses `owned_paths` ; conflit détecté en amont.
    fn tool_delegate_worker_batch(&self, args: &Value, policy: &PolicyConfig) -> String {
        if policy.mode != GovernanceMode::Normal {
            return serde_json::json!({
                "status": "error",
                "error": "'delegate_worker_batch' est réservé au Mode 1 (Normal)."
            })
            .to_string();
        }

        let tasks = match args["tasks"].as_array() {
            Some(t) if !t.is_empty() => t,
            _ => {
                return serde_json::json!({
                    "status": "error",
                    "error": "Champ 'tasks' (tableau non vide) requis."
                })
                .to_string()
            }
        };

        let specs: Vec<crate::engine::subagents::BatchTaskSpec> = tasks
            .iter()
            .enumerate()
            .map(|(i, t)| crate::engine::subagents::BatchTaskSpec {
                id: format!("worker_{i}_{}", &uuid::Uuid::new_v4().to_string()[..8]),
                role: t["role"].as_str().unwrap_or("Worker").trim().to_string(),
                kind: "worker".to_string(),
                prompt: t["prompt"].as_str().unwrap_or("").trim().to_string(),
                max_steps: t["max_steps"].as_u64().unwrap_or(6).clamp(1, 16) as usize,
                owned_paths: t["owned_paths"]
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.as_str().map(crate::engine::subagents::normalize_owned))
                            .filter(|p| !p.is_empty())
                            .collect()
                    })
                    .unwrap_or_default(),
            })
            .collect();

        if let Some(msg) = crate::engine::subagents::detect_conflicts(&specs) {
            return serde_json::json!({"status": "error", "error": msg}).to_string();
        }

        let is_local = self
            .router
            .backends
            .first()
            .map(|b| is_local_backend(&b.provider_type, &b.base_url))
            .unwrap_or(false);
        // Les workers d'écriture restent bornés (2 local / 4 cloud).
        let limit = crate::engine::subagents::concurrency_limit(is_local);
        let parent_run_id = crate::engine::subagents::parent_run_id_for_project(&self.project_id);
        let _ws_str = self.workspace_root.to_string_lossy().to_string();

        push_live_log(
            "INFO",
            &format!("🛠️ [Worker batch {} tâches, owned_paths disjoint] lancement…", specs.len()),
        );

        let project_id_str = self.project_id.clone();
        let ws_root = self.workspace_root.clone();
        let results = crate::engine::subagents::run_batch_bounded(&specs, limit, move |spec| {
            if crate::engine::react::cancel_run_flag() {
                return Err("Worker batch annulé (CANCEL_RUN)".to_string());
            }
            // Chaque worker s'isole dans son worktree shadow dédié.
            let shadow_rel = crate::engine::subagents::worker_shadow_rel(&spec.id);
            let shadow_path = ws_root.join(&shadow_rel);
            if let Err(e) = std::fs::create_dir_all(&shadow_path) {
                return Err(format!("worktree shadow {}: {e}", shadow_rel));
            }
            let ws_shadow = shadow_path.to_string_lossy().to_string();
            match Self::run_readonly_subagent_standalone(&project_id_str, &parent_run_id, spec, &ws_shadow) {
                Ok(summary) => {
                    // Nettoyage best-effort du worktree temporaire.
                    let _ = std::fs::remove_dir_all(&shadow_path);
                    Ok(summary)
                }
                Err(err) => {
                    let _ = std::fs::remove_dir_all(&shadow_path);
                    Err(err)
                }
            }
        });

        let mut out = Vec::new();
        let mut ok_count = 0usize;
        for (spec, res) in specs.iter().zip(results.0.iter()) {
            match res {
                Ok(summary) => {
                    ok_count += 1;
                    out.push(serde_json::json!({
                        "subagent_id": spec.id,
                        "role": spec.role,
                        "status": "completed",
                        "owned_paths": spec.owned_paths,
                        "summary": summary
                    }));
                }
                Err(err) => {
                    out.push(serde_json::json!({
                        "subagent_id": spec.id,
                        "role": spec.role,
                        "status": "failed",
                        "owned_paths": spec.owned_paths,
                        "error": err
                    }));
                }
            }
        }

        serde_json::json!({
            "status": if ok_count > 0 { "completed" } else { "failed" },
            "batch_size": specs.len(),
            "succeeded": ok_count,
            "concurrency_limit": limit,
            "results": out
        })
        .to_string()
    }
    fn tool_list_hooks(&self) -> String {
        let path = self.workspace_root.join(".ide/hooks.json");
        let map = Self::load_json_map(&path);
        serde_json::json!({
            "status": "ok",
            "hooks": Value::Object(map)
        }).to_string()
    }

    fn tool_remove_hook(&self, args: &Value) -> String {
        let event = args["event"].as_str().unwrap_or("").trim();
        let command = args["command"].as_str().unwrap_or("").trim();
        let path = self.workspace_root.join(".ide/hooks.json");
        let mut map = Self::load_json_map(&path);
        let mut removed = false;
        if let Some(arr) = map.get_mut(event).and_then(|v| v.as_array_mut()) {
            let before = arr.len();
            arr.retain(|v| v.as_str() != Some(command));
            removed = arr.len() != before;
        }
        match Self::save_json_map(&path, &map) {
            Ok(_) => serde_json::json!({"status": "ok", "removed": removed}).to_string(),
            Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
        }
    }

    fn normalize_slash_name(raw: &str) -> Result<String, String> {
        let name = raw.trim().trim_start_matches('/').to_ascii_lowercase();
        if name.is_empty()
            || !name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err("Nom invalide : utilisez uniquement lettres, chiffres, '-' ou '_'.".to_string());
        }
        if matches!(name.as_str(), "recall" | "commands" | "help") {
            return Err(format!("'/{}' est une commande intégrée réservée.", name));
        }
        Ok(name)
    }

    fn tool_register_slash_command(&self, args: &Value) -> String {
        let name = match Self::normalize_slash_name(args["name"].as_str().unwrap_or("")) {
            Ok(n) => n,
            Err(e) => return serde_json::json!({"status": "error", "error": e}).to_string(),
        };
        let kind = args["kind"].as_str().unwrap_or("prompt").trim().to_ascii_lowercase();
        if !matches!(kind.as_str(), "prompt" | "shell") {
            return serde_json::json!({
                "status": "error",
                "error": "kind invalide (attendu: 'prompt' ou 'shell')"
            }).to_string();
        }
        let template = args["template"].as_str().unwrap_or("").trim();
        if template.is_empty() {
            return serde_json::json!({"status": "error", "error": "champ 'template' requis"}).to_string();
        }
        if kind == "shell" {
            if let Err(e) = Self::is_safe_hook_or_shell(template) {
                return serde_json::json!({"status": "error", "error": e}).to_string();
            }
        }
        let description = args["description"]
            .as_str()
            .unwrap_or("Commande personnalisée")
            .trim()
            .to_string();
        let path = self.workspace_root.join(".ide/commands.json");
        let mut map = Self::load_json_map(&path);
        map.insert(
            name.clone(),
            serde_json::json!({
                "description": description,
                "kind": kind,
                "template": template,
            }),
        );
        match Self::save_json_map(&path, &map) {
            Ok(_) => serde_json::json!({
                "status": "ok",
                "command": format!("/{}", name),
                "kind": kind,
                "commands_file": ".ide/commands.json"
            }).to_string(),
            Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
        }
    }

    fn tool_list_slash_commands(&self) -> String {
        let path = self.workspace_root.join(".ide/commands.json");
        let map = Self::load_json_map(&path);
        serde_json::json!({
            "status": "ok",
            "builtin": ["/recall", "/commands", "/help"],
            "custom": Value::Object(map)
        }).to_string()
    }

    fn tool_earnest_doctor(&self, args: &Value) -> String {
        let exe = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("earnest-doctor.exe")))
            .filter(|p| p.is_file())
            .unwrap_or_else(|| {
                let dev = PathBuf::from(r"D:\Projet\earnest-doctor\target\release\earnest-doctor.exe");
                if dev.is_file() { dev } else { PathBuf::from("earnest-doctor") }
            });
        let mut cmd = crate::hidden_command(exe.to_string_lossy().as_ref());
        cmd.arg("--path").arg(&self.workspace_root).arg("--format").arg("json");
        if let Some(only) = args["only"].as_str().map(|s| s.trim()).filter(|s| !s.is_empty()) {
            cmd.arg("--only").arg(only);
        }
        if let Some(skip) = args["skip"].as_str().map(|s| s.trim()).filter(|s| !s.is_empty()) {
            cmd.arg("--skip").arg(skip);
        }
        match cmd.output() {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout).to_string();
                let stderr = String::from_utf8_lossy(&out.stderr).to_string();
                serde_json::json!({
                    "status": if out.status.success() { "ok" } else { "fail" },
                    "exit_code": out.status.code(),
                    "report": serde_json::from_str::<Value>(&stdout).unwrap_or_else(|_| Value::String(stdout)),
                    "stderr": stderr
                }).to_string()
            }
            Err(e) => serde_json::json!({"status": "error", "error": format!("Impossible de lancer earnest-doctor: {}", e)}).to_string(),
        }
    }

    fn load_configured_mcp_servers(&self) -> Result<Vec<(String, String, Vec<String>)>, String> {
        let raw: String = self
            .conn
            .query_row(
                "SELECT value FROM app_settings WHERE key = 'mcp_servers_config'",
                [],
                |row| row.get(0),
            )
            .unwrap_or_else(|_| "[]".to_string());
        let arr: Vec<Value> = serde_json::from_str(&raw)
            .map_err(|e| format!("mcp_servers_config invalide: {}", e))?;
        let mut out = Vec::new();
        for item in arr {
            let name = item["name"].as_str().unwrap_or("").trim().to_string();
            let command = item["command"].as_str().unwrap_or("").trim().to_string();
            let args: Vec<String> = item["args"]
                .as_array()
                .map(|a| a.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect())
                .unwrap_or_default();
            if !name.is_empty() && !command.is_empty() {
                out.push((name, command, args));
            }
        }
        Ok(out)
    }

    fn tool_mcp_list_tools(&self, args: &Value) -> String {
        let servers = match self.load_configured_mcp_servers() {
            Ok(s) => s,
            Err(e) => return serde_json::json!({"status": "error", "error": e}).to_string(),
        };
        let filter = args["server_name"].as_str().map(|s| s.trim()).filter(|s| !s.is_empty());
        let mut results = Vec::new();
        for (name, command, srv_args) in servers {
            if let Some(f) = filter {
                if name != f {
                    continue;
                }
            }
            let client = crate::mcp::McpClient::new(&command, &srv_args);
            match client.list_tools() {
                Ok(tools) => results.push(serde_json::json!({
                    "server": name,
                    "status": "ok",
                    "tools": tools.get("tools").cloned().unwrap_or(tools)
                })),
                Err(e) => results.push(serde_json::json!({
                    "server": name,
                    "status": "error",
                    "error": e
                })),
            }
        }
        serde_json::json!({"status": "ok", "servers": results}).to_string()
    }

    fn tool_mcp_call_tool(&self, args: &Value) -> String {
        let server_name = args["server_name"].as_str().unwrap_or("").trim();
        let tool_name = args["tool_name"].as_str().unwrap_or("").trim();
        if server_name.is_empty() || tool_name.is_empty() {
            return serde_json::json!({"status": "error", "error": "server_name et tool_name requis"}).to_string();
        }
        let servers = match self.load_configured_mcp_servers() {
            Ok(s) => s,
            Err(e) => return serde_json::json!({"status": "error", "error": e}).to_string(),
        };
        let Some((_, command, srv_args)) = servers.into_iter().find(|(n, _, _)| n == server_name) else {
            return serde_json::json!({"status": "error", "error": format!("Serveur MCP '{}' introuvable", server_name)}).to_string();
        };
        let tool_args = args.get("arguments").cloned().unwrap_or_else(|| serde_json::json!({}));
        let client = crate::mcp::McpClient::new(&command, &srv_args);
        match client.call_tool(tool_name, &tool_args) {
            Ok(res) => serde_json::json!({"status": "ok", "server": server_name, "tool": tool_name, "result": res}).to_string(),
            Err(e) => serde_json::json!({"status": "error", "server": server_name, "tool": tool_name, "error": e}).to_string(),
        }
    }

    fn tool_remove_slash_command(&self, args: &Value) -> String {
        let raw = args["name"].as_str().unwrap_or("").trim().trim_start_matches('/').to_ascii_lowercase();
        let path = self.workspace_root.join(".ide/commands.json");
        let mut map = Self::load_json_map(&path);
        let removed = map.remove(&raw).is_some();
        match Self::save_json_map(&path, &map) {
            Ok(_) => serde_json::json!({"status": "ok", "removed": removed}).to_string(),
            Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
        }
    }

    fn format_slash_commands_help(&self) -> String {
        let path = self.workspace_root.join(".ide/commands.json");
        let map = Self::load_json_map(&path);
        let mut out = String::from(
            "### Commandes Slash Earnest IDE\n- `/recall` — Restaure le dernier checkpoint Git (`earnest-checkpoint-latest`)\n- `/commands` (`/help`) — Affiche cette liste\n",
        );
        if map.is_empty() {
            out.push_str("\n*Aucune commande personnalisée dans `.ide/commands.json`. Demandez à l'agent d'en créer avec `register_slash_command` !*");
        } else {
            out.push_str("\n#### Commandes personnalisées (`.ide/commands.json`)\n");
            for (name, spec) in &map {
                let kind = spec["kind"].as_str().unwrap_or("prompt");
                let desc = spec["description"].as_str().unwrap_or("");
                out.push_str(&format!("- `/{}` (`{}`) — {}\n", name, kind, desc));
            }
        }
        out
    }

    fn try_dispatch_custom_slash(&self, cmd_name: &str, cmd_args: &str) -> Option<Result<SlashDispatch, String>> {
        let key = cmd_name.to_ascii_lowercase();
        let path = self.workspace_root.join(".ide/commands.json");
        let map = Self::load_json_map(&path);
        let spec = map.get(&key)?;
        let kind = spec["kind"].as_str().unwrap_or("prompt");
        let template = spec["template"].as_str().unwrap_or("");
        let rendered = if template.contains("{{args}}") {
            template.replace("{{args}}", cmd_args)
        } else if cmd_args.is_empty() {
            template.to_string()
        } else {
            format!("{} {}", template, cmd_args)
        };
        if kind == "shell" {
            if let Err(e) = Self::is_safe_hook_or_shell(&rendered) {
                return Some(Err(e));
            }
            push_live_log("SLASH", &format!("⚡ /{} → {}", key, rendered));
            let out = if cfg!(target_os = "windows") {
                crate::hidden_command("powershell")
                    .args(["-NoProfile", "-Command", &rendered])
                    .current_dir(&self.workspace_root)
                    .output()
            } else {
                crate::hidden_command("sh")
                    .args(["-c", &rendered])
                    .current_dir(&self.workspace_root)
                    .output()
            };
            return Some(match out {
                Ok(o) => {
                    let stdout = String::from_utf8_lossy(&o.stdout);
                    let stderr = String::from_utf8_lossy(&o.stderr);
                    let code = o.status.code().unwrap_or(-1);
                    Ok(SlashDispatch::DirectAnswer(format!(
                        "⚡ `/{}` (exit {})\n```text\n{}{}\n```",
                        key,
                        code,
                        stdout,
                        if stderr.trim().is_empty() { String::new() } else { format!("\n[stderr]\n{}", stderr) }
                    )))
                }
                Err(e) => Err(e.to_string()),
            });
        }
        Some(Ok(SlashDispatch::ExpandedPrompt(rendered)))
    }

    fn resolve_architect_config(&self) -> Option<(String, String, bool)> {
        for wal_path in [
            std::path::Path::new(".ide").join("ide_state.wal"),
            self.workspace_root.join(".ide").join("ide_state.wal"),
        ] {
            if let Ok(engine) = kv_wal_engine::Engine::open(&wal_path) {
                if let Some(bytes) = engine.get(b"earnest_gov_llm_pair") {
                    if let Ok(val) = serde_json::from_slice::<Value>(&bytes) {
                        let arch = val["arch_model"].as_str().map(str::trim).unwrap_or("");
                        let real = val["real_model"].as_str().map(str::trim).unwrap_or("");
                        let ext = val["extended_autonomy"].as_bool().unwrap_or(false);
                        if !arch.is_empty() && !real.is_empty() && arch != real {
                            return Some((arch.to_string(), real.to_string(), ext));
                        }
                    }
                }
            }
        }
        if let Ok(raw) = self.conn.query_row::<String, _, _>(
            "SELECT value FROM app_settings WHERE key = 'earnest_gov_llm_pair'",
            [],
            |r| r.get(0),
        ) {
            if let Ok(val) = serde_json::from_str::<Value>(&raw) {
                let arch = val["arch_model"].as_str().map(str::trim).unwrap_or("");
                let real = val["real_model"].as_str().map(str::trim).unwrap_or("");
                let ext = val["extended_autonomy"].as_bool().unwrap_or(false);
                if !arch.is_empty() && !real.is_empty() && arch != real {
                    return Some((arch.to_string(), real.to_string(), ext));
                }
            }
        }
        None
    }

    fn is_real_worker_local(&self) -> bool {
        let Some((_, real_id)) = self.resolve_architect_pair() else {
            return false;
        };
        let backends = if !self.router.backends.is_empty() {
            self.router.backends.clone()
        } else {
            LLMRouter::from_db(self.conn).backends
        };
        backends
            .iter()
            .find(|b| b.id == real_id || b.model == real_id || b.name == real_id)
            .map(|b| is_local_backend(&b.provider_type, &b.base_url))
            .unwrap_or_else(|| {
                let low = real_id.to_lowercase();
                low.contains("ollama") || low.contains("qwen") || low.contains("lmstudio")
            })
    }

    fn resolve_architect_pair(&self) -> Option<(String, String)> {
        self.resolve_architect_config().map(|(a, r, _)| (a, r))
    }

    fn is_mode1_bicephale_enabled(&self) -> bool {
        read_dual_head_pair_json(self.conn, &self.workspace_root)
            .map(|val| {
                let arch = val["arch_model"].as_str().map(str::trim).unwrap_or("");
                let real = val["real_model"].as_str().map(str::trim).unwrap_or("");
                val["mode1_bicephale"].as_bool().unwrap_or(false) && !arch.is_empty() && !real.is_empty() && arch != real
            })
            .unwrap_or(false)
    }

    fn supervise_mode1_end_of_run(
        &self,
        deleg: &Mode1DelegationState,
        worker_msg: &str,
        empty_tool_nudges: usize,
        wrote_files: &[String],
        last_terminal_summary: &str,
    ) -> Result<(SupervisorVerdict, String, usize, bool), String> {
        let Some((target_model, _)) = self.resolve_architect_pair() else {
            return Err("Mode bicéphale inactif".to_string());
        };
        let backends = if !self.router.backends.is_empty() {
            self.router.backends.clone()
        } else {
            LLMRouter::from_db(self.conn).backends
        };
        let base_backend = backends
            .iter()
            .find(|b| b.id == target_model || b.model == target_model || b.name == target_model)
            .or_else(|| backends.first())
            .ok_or_else(|| "Backend Architecte introuvable".to_string())?;

        let reason_stop = if empty_tool_nudges >= 5 {
            "BLOQUÉ (5 relances consécutives sans appel d'outil ni conclusion)"
        } else {
            "FIN ANNONCÉE PAR LE WORKER"
        };
        let chunk_hint = if empty_tool_nudges >= 5 {
            " IMPORTANT : le Worker a bloqué (probablement sur un gros fichier) ; ordonne-lui de découper avec `write_file(..., append: true)` (~35 lignes par appel) ou `edit_file` ciblé."
        } else {
            ""
        };

        let prompt = format!(
            "Tu es le Superviseur Architecte en MODE 1 AUTONOME BICÉPHALE. Le Worker vient de s'arrêter.\n\
            Statut d'arrêt : {reason_stop}\n\
            Brief validé :\n{brief}\n\
            Vérification attendue : {verif}\n\
            Fichiers modifiés dans ce run : {files}\n\
            Dernier terminal_exec :\n{term}\n\
            Dernier message du Worker :\n{worker}\n\n\
            RÈGLES STRICTES :\n\
            1. Si des fichiers attendus n'ont pas été écrits, ou si la vérification attendue (`{verif}`) n'a pas été exécutée avec succès, ou si le Worker s'est bloqué : réponds `\"CONTINUE\"` avec une `instruction` chirurgicale.{chunk_hint}\n\
            2. Réponds `\"DELIVERED\"` UNIQUEMENT si le brief est réalisé et vérifié.\n\
            3. Réponds `\"NEEDS_USER\"` uniquement si une décision humaine est indispensable.\n\
            Réponds EXCLUSIVEMENT en JSON valide : {{\"verdict\": \"DELIVERED\"|\"CONTINUE\"|\"NEEDS_USER\", \"instruction\": \"...\", \"message\": \"...\"}}",
            reason_stop = reason_stop,
            brief = deleg.brief.chars().take(1800).collect::<String>(),
            verif = if deleg.verification_cmd.is_empty() { "(non spécifiée)" } else { &deleg.verification_cmd },
            files = if wrote_files.is_empty() { "(aucun)".to_string() } else { wrote_files.join(", ") },
            term = if last_terminal_summary.is_empty() { "(aucune commande exécutée)".to_string() } else { last_terminal_summary.to_string() },
            worker = if worker_msg.trim().is_empty() { "(message vide / réflexion tronquée)".to_string() } else { worker_msg.chars().take(1500).collect::<String>() },
            chunk_hint = chunk_hint,
        );

        let msgs = vec![
            crate::llm::client::ChatMessage {
                role: "system".to_string(),
                content: "Tu es un superviseur technique strict. Réponds uniquement par un objet JSON valide.".to_string(),
                images: None,
            },
            crate::llm::client::ChatMessage {
                role: "user".to_string(),
                content: prompt,
                images: None,
            },
        ];

        let arch_client = crate::llm::client::LLMClient::new(
            &base_backend.provider_type,
            &base_backend.base_url,
            &base_backend.model,
            base_backend.api_key.clone(),
        );
        let resp = arch_client
            .chat_completion(&msgs, None)
            .map_err(|e| format!("Échec supervision Mode 1: {}", e))?;
        let verdict = parse_supervisor_verdict(&resp.content)?;
        let arch_local = is_local_backend(&base_backend.provider_type, &base_backend.base_url);
        Ok((verdict, base_backend.model.clone(), resp.total_tokens, arch_local))
    }

    fn supervise_dual_head_end_of_run(
        &self,
        policy: &PolicyConfig,
        worker_msg: &str,
        empty_tool_nudges: usize,
        merged_successfully: bool,
        staged_in_run: bool,
        last_probe_summary: &str,
    ) -> Result<(SupervisorVerdict, String, usize, bool), String> {
        let Some((target_model, _)) = self.resolve_architect_pair() else {
            return Err("Mode bicéphale inactif".to_string());
        };
        let backends = if !self.router.backends.is_empty() {
            self.router.backends.clone()
        } else {
            LLMRouter::from_db(self.conn).backends
        };
        let base_backend = backends
            .iter()
            .find(|b| b.id == target_model || b.model == target_model || b.name == target_model)
            .or_else(|| backends.first())
            .ok_or_else(|| "Backend Architecte introuvable".to_string())?;

        let shadow_rel = self.effective_shadow_path(policy);
        let shadow_root = self.workspace_root.join(&shadow_rel);
        let mut shadow_files: Vec<String> = Vec::new();
        fn collect_files(dir: &Path, base: &Path, out: &mut Vec<String>) {
            if out.len() >= 40 {
                return;
            }
            if let Ok(rd) = std::fs::read_dir(dir) {
                for entry in rd.flatten() {
                    let p = entry.path();
                    if p.file_name().and_then(|n| n.to_str()) == Some(".git") {
                        continue;
                    }
                    if p.is_dir() {
                        collect_files(&p, base, out);
                    } else if let Ok(rel) = p.strip_prefix(base) {
                        let sz = entry.metadata().map(|m| m.len()).unwrap_or(0);
                        out.push(format!("{} ({} B)", rel.to_string_lossy().replace('\\', "/"), sz));
                    }
                }
            }
        }
        if shadow_root.is_dir() {
            collect_files(&shadow_root, &shadow_root, &mut shadow_files);
        }

        let roadmap = std::fs::read_to_string(self.workspace_root.join(".ide/ARCHITECTURE_ROADMAP.md"))
            .unwrap_or_default();
        let initial_req = self.initial_prompt.borrow().clone();
        let reason_stop = if empty_tool_nudges >= 3 {
            format!("BLOQUÉ ({} relances consécutives sans appel d'outil ni conclusion)", empty_tool_nudges)
        } else {
            "FIN ANNONCÉE PAR LE WORKER (aucun appel d'outil sur le dernier tour)".to_string()
        };

        let chunk_hint = if empty_tool_nudges >= 3 {
            " IMPORTANT : le Worker vient de bloquer après plusieurs relances sans appel d'outil (souvent à cause d'une sur-réflexion ou d'un gros fichier envoyé d'un bloc) ; ordonne-lui de procéder par petits morceaux (`write_code` avec `stage_only: true` puis `append: true` ou `edits`, ~35 lignes / 1 test par appel)."
        } else {
            ""
        };

        let prompt = format!(
            "Tu es le Superviseur Architecte (Mode 3) en mode BICÉPHALE. Le Worker Mode 2 vient de s'arrêter.\n\
            Statut d'arrêt : {reason_stop}\n\
            merged_successfully : {merged_successfully}\n\
            staged_in_run : {staged_in_run}\n\
            Fichiers dans shadow_worktree :\n{files}\n\n\
            Dernier retour de sonde / write_code :\n{probe}\n\n\
            Demande utilisateur initiale :\n{req}\n\n\
            Extrait feuille de route :\n{roadmap}\n\n\
            Dernier message du Worker :\n{worker}\n\n\
            RÈGLES STRICTES :\n\
            1. Si `merged_successfully` est false, ou s'il manque des fichiers/tests de la feuille de route, ou si le Worker s'est bloqué : réponds `\"CONTINUE\"` avec une `instruction` concrète et chirurgicale (ex: quel fichier écrire/corriger avec `write_code`, utiliser `target`/`replacement` sans tout réécrire, lancer `shadow_check` puis `shadow_validate_and_merge`).{chunk_hint}\n\
            2. Réponds `\"DELIVERED\"` UNIQUEMENT si tout est compilé, testé, validé et fusionné (`merged_successfully: true`).\n\
            3. Réponds `\"NEEDS_USER\"` uniquement s'il faut une décision humaine.\n\
            Réponds EXCLUSIVEMENT en JSON valide : {{\"verdict\": \"DELIVERED\"|\"CONTINUE\"|\"NEEDS_USER\", \"instruction\": \"...\", \"message\": \"...\"}}",
            reason_stop = reason_stop,
            merged_successfully = merged_successfully,
            staged_in_run = staged_in_run,
            files = if shadow_files.is_empty() { "(aucun)".to_string() } else { shadow_files.join("\n") },
            probe = if last_probe_summary.is_empty() { "(aucun)".to_string() } else { last_probe_summary.to_string() },
            req = initial_req.chars().take(1200).collect::<String>(),
            roadmap = roadmap.chars().take(2200).collect::<String>(),
            worker = if worker_msg.trim().is_empty() { "(message vide / réflexion tronquée)".to_string() } else { worker_msg.chars().take(1500).collect::<String>() },
            chunk_hint = chunk_hint,
        );

        let msgs = vec![
            crate::llm::client::ChatMessage {
                role: "system".to_string(),
                content: "Tu es un superviseur d'architecture logiciel strict. Réponds uniquement par un objet JSON valide.".to_string(),
                images: None,
            },
            crate::llm::client::ChatMessage {
                role: "user".to_string(),
                content: prompt,
                images: None,
            },
        ];

        let arch_client = crate::llm::client::LLMClient::new(
            &base_backend.provider_type,
            &base_backend.base_url,
            &base_backend.model,
            base_backend.api_key.clone(),
        );
        let resp = arch_client
            .chat_completion(&msgs, None)
            .map_err(|e| format!("Échec supervision Architecte: {}", e))?;
        let verdict = parse_supervisor_verdict(&resp.content)?;
        let arch_local = is_local_backend(&base_backend.provider_type, &base_backend.base_url);
        Ok((verdict, base_backend.model.clone(), resp.total_tokens, arch_local))
    }

    fn try_architect_autonomous_mutation(
        &self,
        contract_id: &str,
        reason: &str,
        diff: &str,
        updated_probes_val: Option<&Value>,
        policy: &PolicyConfig,
    ) -> Result<(String, Option<String>), String> {
        let Some((arch_model, _real_model, extended_autonomy)) = self.resolve_architect_config() else {
            return Err(String::new());
        };
        if !extended_autonomy {
            return Err(String::new());
        }
        let count = self.auto_mutations_count.get();
        if count >= 2 {
            return Err("Quota d'auto-validation Architecte atteint (2/2 sur ce run) : validation humaine requise.".to_string());
        }

        // Garde-fou anti-affaiblissement sur updated_probes si fourni
        let parsed_new_probes: Option<Vec<crate::governance::ProbeSpec>> = if let Some(pv) = updated_probes_val {
            let arr = pv.as_array().ok_or_else(|| "updated_probes doit être un tableau".to_string())?;
            let mut list = Vec::with_capacity(arr.len());
            for item in arr {
                let p: crate::governance::ProbeSpec = serde_json::from_value(item.clone())
                    .map_err(|e| format!("ProbeSpec invalide dans updated_probes: {}", e))?;
                list.push(p);
            }
            Some(list)
        } else {
            None
        };

        let inv_path = self.workspace_root.join(&policy.invariants_file);
        let inv_raw = std::fs::read_to_string(&inv_path).unwrap_or_default();
        let inv_file_opt: Option<crate::governance::InvariantsFile> = serde_json::from_str(&inv_raw).ok();
        let target_contract_opt = inv_file_opt
            .as_ref()
            .and_then(|f| f.contracts.iter().find(|c| c.id == contract_id));

        if let (Some(tc), Some(new_probes)) = (target_contract_opt, parsed_new_probes.as_ref()) {
            validate_probe_mutation_not_weakening(&tc.probes, new_probes)?;
        }

        let backends = if !self.router.backends.is_empty() {
            self.router.backends.clone()
        } else {
            LLMRouter::from_db(self.conn).backends
        };
        let Some(base_backend) = backends
            .iter()
            .find(|b| b.id == arch_model || b.model == arch_model || b.name == arch_model)
            .or_else(|| backends.first())
        else {
            return Err("Backend Architecte introuvable pour l'arbitrage.".to_string());
        };

        let roadmap = std::fs::read_to_string(self.workspace_root.join(".ide/ARCHITECTURE_ROADMAP.md"))
            .unwrap_or_default();
        let initial_req = self.initial_prompt.borrow().clone();
        let contract_json = target_contract_opt
            .and_then(|c| serde_json::to_string_pretty(c).ok())
            .unwrap_or_else(|| "(contrat introuvable)".to_string());

        let arch_prompt = format!(
            "Tu es l'Architecte Mode 3 en mode AUTONOMIE ÉTENDUE. L'Exécutant demande à modifier un invariant scellé.\n\
            RÈGLE STRICTE :\n\
            - Réponds \"technical_adjustment\" + \"approve\" UNIQUEMENT si l'intention fonctionnelle et métier de l'utilisateur reste 100% intacte et que seul un détail technique (chemin, signature, commande de sonde, contrainte technique) doit être adapté.\n\
            - Réponds \"scope_drift\" + \"escalate_human\" si tu détectes une dérive fonctionnelle, une suppression de fonctionnalité/garantie demandée, ou le moindre doute.\n\n\
            Demande utilisateur initiale :\n{}\n\n\
            Feuille de route :\n{}\n\n\
            Contrat actuel ({}):\n{}\n\n\
            Justification de l'Exécutant :\n{}\n\n\
            Diff proposé :\n{}\n\n\
            Réponds EXCLUSIVEMENT en JSON valide : {{\"classification\": \"technical_adjustment\"|\"scope_drift\", \"decision\": \"approve\"|\"escalate_human\", \"rationale\": \"...\"}}",
            initial_req.chars().take(1500).collect::<String>(),
            roadmap.chars().take(1500).collect::<String>(),
            contract_id,
            contract_json.chars().take(1500).collect::<String>(),
            reason,
            diff.chars().take(1500).collect::<String>()
        );

        let msgs = vec![
            crate::llm::client::ChatMessage {
                role: "system".to_string(),
                content: "Tu es un architecte logiciel strict. Tu réponds uniquement par un objet JSON valide.".to_string(),
                images: None,
            },
            crate::llm::client::ChatMessage {
                role: "user".to_string(),
                content: arch_prompt,
                images: None,
            },
        ];

        let arch_client = crate::llm::client::LLMClient::new(
            &base_backend.provider_type,
            &base_backend.base_url,
            &base_backend.model,
            base_backend.api_key.clone(),
        );
        let resp = arch_client
            .chat_completion(&msgs, None)
            .map_err(|e| format!("Échec consultation Architecte: {}", e))?;

        let (classification, decision, rationale) = parse_architect_mutation_verdict(&resp.content)?;
        if classification != "technical_adjustment" || decision != "approve" {
            return Err(format!("{} : {}", classification, rationale));
        }

        let prev_hash = crate::governance::invariants::verify_invariants_lock(
            &self.workspace_root,
            &policy.invariants_file,
            &policy.lock_file,
        )
        .unwrap_or_else(|_| "UNKNOWN".to_string());

        let new_hash = crate::governance::invariants::mutate_invariants(
            &self.workspace_root,
            &policy.invariants_file,
            &policy.lock_file,
            |inv_file| {
                if let Some(new_probes) = &parsed_new_probes {
                    if let Some(tc) = inv_file.contracts.iter_mut().find(|c| c.id == contract_id) {
                        tc.probes = new_probes.clone();
                    }
                }
                Ok(())
            },
        )
        .map_err(|e| format!("Échec re-scellement invariant: {}", e))?;

        let approver = format!("architect:{}", base_backend.model);
        let logger = crate::governance::AuditLogger::new(&self.workspace_root, &policy.audit_log);
        let entry = crate::governance::AuditEntry {
            event_id: format!("mut_{}", &uuid::Uuid::new_v4().to_string().replace('-', "")[..8]),
            timestamp: chrono::Utc::now().to_rfc3339(),
            initiator: "executor+architect".to_string(),
            target_invariant_id: contract_id.to_string(),
            reason: format!("{} [Architecte: {}]", reason, rationale),
            previous_hash: prev_hash,
            new_hash: new_hash.clone(),
            diff: diff.to_string(),
            approved_by: approver.clone(),
        };
        let _ = logger.append(&entry);
        self.auto_mutations_count.set(count + 1);
        push_live_log(
            "GOV",
            &format!("🏛️ Mutation '{}' approuvée par {} ({})", contract_id, approver, rationale),
        );

        Ok((
            serde_json::json!({
                "status": "approved_by_architect",
                "classification": classification,
                "approved_by": approver,
                "target_contract_id": contract_id,
                "new_hash": new_hash,
                "rationale": rationale,
                "message": "Ajustement technique validé et re-scellé par l'Architecte. Poursuis l'exécution."
            })
            .to_string(),
            None,
        ))
    }

    fn tool_ask_architect(&self, args: &Value) -> String {
        let problem = args["problem"].as_str().unwrap_or("").trim();
        if problem.is_empty() {
            return serde_json::json!({"status": "error", "error": "champ 'problem' requis"}).to_string();
        }
        let Some((target_model, _)) = self.resolve_architect_pair() else {
            return serde_json::json!({
                "status": "error",
                "error": "Escalade désactivée : sélectionnez deux modèles différents (Architecture vs Réalisation) dans LLM Choose."
            }).to_string();
        };
        let error_output = args["error_output"].as_str().unwrap_or("");
        let tried = args["tried"].as_str().unwrap_or("");
        let mode1_deleg = get_mode1_delegation_state(self.conn);
        let is_mode1_phase2 = self.is_mode1_bicephale_enabled() && mode1_deleg.active;
        let context_block = if is_mode1_phase2 {
            format!("Brief Architecte :\n{}", mode1_deleg.brief.chars().take(2_500).collect::<String>())
        } else {
            let roadmap = std::fs::read_to_string(self.workspace_root.join(".ide/ARCHITECTURE_ROADMAP.md"))
                .unwrap_or_default();
            format!("Feuille de route :\n{}", roadmap.chars().take(2_500).collect::<String>())
        };
        let (role_intro, edit_tool_hint) = if is_mode1_phase2 {
            (
                "Tu es l'Architecte Mode 1 d'Earnest IDE. Le Worker local est bloqué et te demande conseil.",
                "`write_file` / `edit_file`",
            )
        } else {
            (
                "Tu es l'Architecte Mode 3 d'Earnest IDE. Le modèle d'exécution Mode 2 est bloqué et te demande conseil.",
                "`write_code`",
            )
        };

        let backends = if !self.router.backends.is_empty() {
            self.router.backends.clone()
        } else {
            LLMRouter::from_db(self.conn).backends
        };
        let Some(base_backend) = backends
            .iter()
            .find(|b| b.id == target_model || b.model == target_model || b.name == target_model)
            .or_else(|| backends.first())
        else {
            return serde_json::json!({"status": "error", "error": "Aucun backend LLM configuré pour l'Architecte."}).to_string();
        };

        let resolved_model = base_backend.model.clone();
        push_live_log("ARCH", &format!("🏛️ [ESCALADE ARCHITECTE → {}] {}", resolved_model, problem));

        let prompt = format!(
            "{}\n\n\
            {}\n\n\
            Blocage signalé :\n{}\n\n\
            Sortie d'erreur :\n{}\n\n\
            Déjà tenté :\n{}\n\n\
            Réponds de façon chirurgicale : (1) cause racine exacte, (2) correction concrète fichier par fichier (signatures/code exacts à appliquer avec {}).",
            role_intro,
            context_block,
            problem,
            error_output.chars().take(2_000).collect::<String>(),
            tried,
            edit_tool_hint
        );

        let msgs = vec![
            crate::llm::client::ChatMessage {
                role: "system".to_string(),
                content: "Tu es un architecte logiciel senior. Sois bref, factuel et directement actionnable.".to_string(),
                images: None,
            },
            crate::llm::client::ChatMessage {
                role: "user".to_string(),
                content: prompt,
                images: None,
            },
        ];

        let client = crate::llm::client::LLMClient::new(
            &base_backend.provider_type,
            &base_backend.base_url,
            &resolved_model,
            base_backend.api_key.clone(),
        );
        match client.chat_completion(&msgs, None) {
            Ok(res) => serde_json::json!({
                "status": "ok",
                "architect_model": resolved_model,
                "guidance": res.content,
            })
            .to_string(),
            Err(e) => serde_json::json!({
                "status": "error",
                "architect_model": resolved_model,
                "error": format!("Échec consultation Architecte : {}", e),
            })
            .to_string(),
        }
    }

    fn review_mutation_for_human(&self, contract_id: &str, reason: &str, diff: &str) -> Option<Value> {
        let (target_model, _) = self.resolve_architect_pair()?;
        let backends = if !self.router.backends.is_empty() {
            self.router.backends.clone()
        } else {
            LLMRouter::from_db(self.conn).backends
        };
        let base_backend = backends
            .iter()
            .find(|b| b.id == target_model || b.model == target_model || b.name == target_model)
            .or_else(|| backends.first())?;
        let inv_raw = std::fs::read_to_string(self.workspace_root.join(".ide/invariants.json")).unwrap_or_default();
        let prompt = format!(
            "Le Worker demande une mutation sur le contrat `{}`.\n\nJustification du Worker :\n{}\n\nDiff proposé :\n{}\n\nExtrait invariants.json :\n{}\n\nRéponds UNIQUEMENT en JSON valide sans texte autour :\n{{\"recommendation\":\"approve\"|\"reject\",\"summary\":\"2 phrases max pour l'utilisateur : est-ce légitime ou un contournement d'un bug de code ?\",\"suggested_reject_reason\":\"motif court et direct si reject, sinon vide\"}}",
            contract_id,
            reason.chars().take(1_200).collect::<String>(),
            diff.chars().take(1_500).collect::<String>(),
            inv_raw.chars().take(2_500).collect::<String>()
        );
        let msgs = vec![
            crate::llm::client::ChatMessage {
                role: "system".to_string(),
                content: "Tu es l'Architecte superviseur. Protège la rigueur des contrats contre les affaiblissements inutiles, tout en validant les corrections de sondes légitimes.".to_string(),
                images: None,
            },
            crate::llm::client::ChatMessage { role: "user".to_string(), content: prompt, images: None },
        ];
        let client = crate::llm::client::LLMClient::new(
            &base_backend.provider_type,
            &base_backend.base_url,
            &base_backend.model,
            base_backend.api_key.clone(),
        );
        let res = client.chat_completion(&msgs, None).ok()?;
        let trimmed = res.content.trim();
        let cleaned = trimmed
            .strip_prefix("```json")
            .or_else(|| trimmed.strip_prefix("```"))
            .map(|s| s.trim().trim_end_matches("```").trim())
            .unwrap_or(trimmed);
        let mut parsed: Value = serde_json::from_str(cleaned).ok()?;
        if let Some(obj) = parsed.as_object_mut() {
            obj.insert("model".to_string(), Value::String(base_backend.model.clone()));
        }
        Some(parsed)
    }
}

enum SlashDispatch {
    DirectAnswer(String),
    ExpandedPrompt(String),
}

pub struct SubAgentRunner<'a> {
    pub conn: &'a Connection,
    pub router: &'a LLMRouter,
    pub project_id: String,
    pub role: String,
    pub readonly: bool,
    pub max_steps: usize,
}

impl<'a> SubAgentRunner<'a> {
    fn dispatch_sub_tool(&self, name: &str, args: &Value) -> String {
        if self.readonly && (name == "edit_file" || name == "write_file" || name == "terminal_exec" || name == "write_code") {
            return serde_json::json!({
                "status": "error",
                "error": format!("Outil '{}' interdit : ce sous-agent opère en mode lecture seule (read-only sandbox)", name)
            }).to_string();
        }

        let ws_root = if Path::new(&self.project_id).is_dir() {
            PathBuf::from(&self.project_id)
        } else {
            PathBuf::from(".")
        };
        let resolve_ws = |raw: &str| -> String {
            if Path::new(raw).is_absolute() {
                raw.to_string()
            } else {
                ws_root.join(raw).to_string_lossy().to_string()
            }
        };
        match name {
            "read_file" => {
                let path = resolve_ws(args["path"].as_str().unwrap_or(""));
                let start_line = args["start_line"].as_u64().map(|v| v as usize);
                let end_line = args["end_line"].as_u64().map(|v| v as usize);
                match read_file(&path, start_line, end_line) {
                    Ok(res) => res.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "grep_search" => {
                let query = args["query"].as_str().unwrap_or("");
                let root = resolve_ws(args["root_path"].as_str().unwrap_or("."));
                let max = args["max_results"].as_u64().map(|v| v as usize);
                match grep_search(&root, query, max) {
                    Ok(res) => res.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "list_files" => {
                let root = resolve_ws(args["root_path"].as_str().unwrap_or("."));
                let depth = args["max_depth"].as_u64().map(|v| v as usize);
                match list_files(&root, depth) {
                    Ok(res) => res.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "atlas_query" => {
                ReActEngine::exec_readonly_tool(&ws_root, "atlas_query", args, &PolicyConfig::default())
            }
            "web_search" => {
                let query = args["query"].as_str().unwrap_or("");
                let max = args["max_results"].as_u64().unwrap_or(5) as usize;
                match search_web(query, max) {
                    Ok(res) => res.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            "terminal_exec" => {
                let cmd = args["command"].as_str().unwrap_or("");
                let timeout = args["timeout_sec"].as_u64().unwrap_or(60);
                match execute_terminal(cmd, timeout) {
                    Ok(res) => res.to_string(),
                    Err(e) => serde_json::json!({"status": "error", "error": e}).to_string(),
                }
            }
            _ => serde_json::json!({"status": "error", "error": format!("Outil non supporté pour sous-agent : {}", name)}).to_string(),
        }
    }

    pub fn run(&self, mission: &str) -> Result<String, String> {
        let sub_run_id = format!("sub_{}", &uuid::Uuid::new_v4().to_string().replace('-', "")[..10]);

        self.conn.execute(
            "INSERT INTO runs (id, project_id, prompt, provider, model, status, created_at) VALUES (?1, ?2, ?3, 'subagent', ?4, 'running', CURRENT_TIMESTAMP)",
            params![sub_run_id, self.project_id, mission, self.role],
        ).ok();

        let sys_prompt = format!(
            "Tu es un SOUS-AGENT spécialisé avec le rôle : '{}'. \
            Tu es invoqué par l'agent coordinateur principal de Earnest IDE pour accomplir une mission ciblée. \
            Mode sandbox : {}. \
            Fouille, explore et synthétise tes résultats avec une extrême rigueur. \
            Ta réponse finale DOIT être un rapport de synthèse ultra-clair, direct et concis (sans bavardage) répondant exactement à la mission.",
            self.role,
            if self.readonly { "LECTURE SEULE (seuls les outils de lecture/recherche sont autorisés)" } else { "STANDARD" }
        );

        let mut messages = vec![
            ChatMessage { role: "system".to_string(), content: sys_prompt, images: None },
            ChatMessage { role: "user".to_string(), content: mission.to_string(), images: None },
        ];

        let all_tools = get_ide_tools_schemas();
        let sub_tools: Vec<Value> = all_tools.into_iter()
            .filter(|t| {
                let n = t["function"]["name"].as_str().unwrap_or("");
                n != "invoke_subagent" && n != "ask_user_question" && (!self.readonly || (n != "edit_file" && n != "write_file" && n != "terminal_exec"))
            })
            .collect();

        let mut final_report = String::new();

        for _ in 0..self.max_steps {
            let (chat_res, _) = self.router.chat_completion_with_fallback(&messages, Some(&sub_tools))?;

            if chat_res.tool_calls.is_empty() {
                final_report = chat_res.content;
                break;
            }

            if !chat_res.content.is_empty() {
                messages.push(ChatMessage {
                    role: "assistant".to_string(),
                    content: chat_res.content,
                    images: None,
                });
            }

            for call in chat_res.tool_calls {
                let fn_name = &call.name;
                let fn_args = &call.arguments;

                let output = self.dispatch_sub_tool(fn_name, fn_args);
                messages.push(ChatMessage {
                    role: "user".to_string(),
                    content: format_tool_observation(fn_name, fn_args, &output),
                    images: None,
                });
            }
        }

        self.conn.execute(
            "UPDATE runs SET status = 'success', completed_at = CURRENT_TIMESTAMP WHERE id = ?1",
            params![sub_run_id],
        ).ok();

        if final_report.is_empty() {
            final_report = "Mission accomplie sans synthèse textuelle explicite.".to_string();
        }

        Ok(final_report)
    }
}

fn format_tool_observation(fn_name: &str, fn_args: &Value, tool_output: &str) -> String {
    let args_preview = context_trimmer::truncate_tool_output(&fn_args.to_string(), 1_200);
    format!(
        "Résultat de l'outil '{}' (arguments soumis: {}) : {}",
        fn_name, args_preview, tool_output
    )
}

fn normalize_cache_args_key(workspace_root: &Path, args: &Value) -> String {
    let mut cloned = args.clone();
    if let Some(obj) = cloned.as_object_mut() {
        let ws = workspace_root.to_string_lossy().replace('\\', "/");
        let ws_trimmed = ws.trim_end_matches('/');
        for key in ["path", "root_path"] {
            if let Some(val) = obj.get(key).and_then(|v| v.as_str()).map(|s| s.replace('\\', "/")) {
                let rel = val.strip_prefix(ws_trimmed).map(|r| r.trim_start_matches('/')).unwrap_or(&val);
                let clean = rel.strip_prefix("./").unwrap_or(rel);
                let clean = clean.strip_prefix(".ide/shadow_worktree/").unwrap_or(clean);
                let norm = if clean.is_empty() { "." } else { clean };
                obj.insert(key.to_string(), serde_json::json!(norm));
            }
        }
    }
    cloned.to_string()
}

/// Compacte l'historique via la brique partagée `react_resilience` (Rolling Working Memory + budget de tokens).
fn compact_messages_if_needed(messages: &mut Vec<ChatMessage>, max_chars: usize) {
    let mut tmp: Vec<react_resilience::CompactionMessage> = messages
        .iter()
        .map(|m| react_resilience::CompactionMessage {
            role: m.role.clone(),
            content: m.content.clone(),
            has_images: m.images.is_some(),
        })
        .collect();
    react_resilience::compact_with_rolling_memory(&mut tmp, max_chars);
    react_resilience::compact_by_tokens(&mut tmp, max_chars);
    if tmp.len() == messages.len()
        && tmp.iter().zip(messages.iter()).all(|(a, b)| a.role == b.role && a.content == b.content)
    {
        return;
    }
    *messages = tmp
        .into_iter()
        .map(|m| ChatMessage {
            role: m.role,
            content: m.content,
            images: None,
        })
        .collect();
}

fn kb_mcp_client() -> crate::mcp::McpClient {
    let kb_exe = crate::tools::resolve_kb_exe_path();
    let kb_db = crate::tools::resolve_kb_db_path();
    crate::mcp::McpClient::new(
        &kb_exe.to_string_lossy(),
        &[
            "serve".to_string(),
            "--db".to_string(),
            kb_db.to_string_lossy().to_string(),
        ],
    )
}

/// Applique un patch au format `*** Begin Patch` / `*** Update File:` / `@@`
/// sur `existing` en utilisant `atomic_patch::apply_patch` bloc par bloc.
fn apply_begin_patch_hunks(existing: &str, raw_patch: &str, file_rel: &str) -> Result<String, String> {
    let mut is_add_file = false;
    let mut hunks: Vec<(Vec<String>, Vec<String>)> = Vec::new();
    let mut cur_search: Vec<String> = Vec::new();
    let mut cur_replace: Vec<String> = Vec::new();
    let mut in_body = false;

    for line in raw_patch.lines() {
        let t = line.trim();
        if t == "*** Begin Patch" || t == "*** End Patch" || t.starts_with("*** Update File:") {
            continue;
        }
        if t.starts_with("*** Add File:") {
            is_add_file = true;
            continue;
        }
        if t.starts_with("@@") {
            if in_body && (!cur_search.is_empty() || !cur_replace.is_empty()) {
                hunks.push((std::mem::take(&mut cur_search), std::mem::take(&mut cur_replace)));
            }
            in_body = true;
            continue;
        }
        in_body = true;
        if let Some(rest) = line.strip_prefix('-') {
            cur_search.push(rest.to_string());
        } else if let Some(rest) = line.strip_prefix('+') {
            cur_replace.push(rest.to_string());
        } else if let Some(rest) = line.strip_prefix(' ') {
            cur_search.push(rest.to_string());
            cur_replace.push(rest.to_string());
        } else {
            cur_search.push(line.to_string());
            cur_replace.push(line.to_string());
        }
    }
    if !cur_search.is_empty() || !cur_replace.is_empty() {
        hunks.push((cur_search, cur_replace));
    }

    if hunks.is_empty() {
        return Err(format!("Patch `*** Begin Patch` vide pour '{}'.", file_rel));
    }

    if is_add_file && existing.is_empty() {
        let joined: Vec<String> = hunks.into_iter().flat_map(|(_, r)| r).collect();
        return Ok(joined.join("\n"));
    }

    let mut current = existing.to_string();
    for (idx, (search_lines, replace_lines)) in hunks.iter().enumerate() {
        let search = search_lines.join("\n");
        let replace = replace_lines.join("\n");
        if search.is_empty() {
            return Err(format!(
                "Bloc #{} sans contexte/lignes `-` dans `*** Begin Patch` sur '{}'.",
                idx + 1,
                file_rel
            ));
        }
        current = atomic_patch::apply_patch(&current, &search, &replace).map_err(|m| {
            format!(
                "Échec application hunk #{} (`*** Begin Patch`) sur '{}': {}",
                idx + 1,
                file_rel,
                m.context.unwrap_or_else(|| "bloc introuvable ou ambigu".to_string())
            )
        })?;
    }
    Ok(current)
}

/// Détecte les modules `mod foo;` / `pub mod foo;` déclarés dans `src/lib.rs` ou `src/main.rs`
/// qui n'ont pas encore de fichier `src/foo.rs` ni `src/foo/mod.rs`.
fn missing_declared_rust_modules(shadow_root: &Path, workspace_root: &Path) -> Vec<String> {
    if !shadow_root.join("Cargo.toml").is_file() && !workspace_root.join("Cargo.toml").is_file() {
        return Vec::new();
    }
    let mut missing = Vec::new();
    for root_file in ["src/lib.rs", "src/main.rs"] {
        let shadow_f = shadow_root.join(root_file);
        let ws_f = workspace_root.join(root_file);
        let content = std::fs::read_to_string(&shadow_f)
            .or_else(|_| std::fs::read_to_string(&ws_f))
            .unwrap_or_default();
        for raw in content.lines() {
            let line = raw.trim();
            if line.starts_with("//") || line.contains('{') {
                continue;
            }
            let rest = line.strip_prefix("pub ").map(str::trim_start).unwrap_or(line);
            if let Some(after) = rest.strip_prefix("mod ") {
                if let Some(name) = after.trim().strip_suffix(';') {
                    let mod_name = name.trim();
                    if !mod_name.is_empty()
                        && mod_name != "tests"
                        && mod_name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                    {
                        let exists = shadow_root.join(format!("src/{}.rs", mod_name)).is_file()
                            || shadow_root.join(format!("src/{}/mod.rs", mod_name)).is_file()
                            || workspace_root.join(format!("src/{}.rs", mod_name)).is_file()
                            || workspace_root.join(format!("src/{}/mod.rs", mod_name)).is_file();
                        if !exists && !missing.iter().any(|m| m == mod_name) {
                            missing.push(mod_name.to_string());
                        }
                    }
                }
            }
        }
    }
    missing
}

/// Découpe `.ide/ARCHITECTURE_ROADMAP.md` en micro-fiches `.ide/steps/step_XX.md`
/// par sections `## ` lorsque le worker est un modèle local.
fn shard_roadmap_to_steps(workspace_root: &Path, summary: &str) -> usize {
    let steps_dir = workspace_root.join(".ide/steps");
    let _ = std::fs::remove_dir_all(&steps_dir);
    let mut sections: Vec<(String, String)> = Vec::new();
    let mut cur_title = String::new();
    let mut cur_body = String::new();
    for line in summary.lines() {
        if let Some(title) = line.strip_prefix("## ") {
            if !cur_title.is_empty() && !cur_body.trim().is_empty() {
                sections.push((cur_title, cur_body));
            }
            cur_title = title.trim().to_string();
            cur_body = format!("{}\n", line);
        } else if !cur_title.is_empty() {
            cur_body.push_str(line);
            cur_body.push('\n');
        }
    }
    if !cur_title.is_empty() && !cur_body.trim().is_empty() {
        sections.push((cur_title, cur_body));
    }
    if sections.len() < 2 {
        return 0;
    }
    if std::fs::create_dir_all(&steps_dir).is_err() {
        return 0;
    }
    for (idx, (_, body)) in sections.iter().enumerate() {
        let p = steps_dir.join(format!("step_{:02}.md", idx + 1));
        let _ = std::fs::write(p, body);
    }
    sections.len()
}

/// Réduit automatiquement l'effort de réflexion après des tours bloqués sans appel d'outil
/// afin d'éviter qu'un modèle local ne grille des tokens en sur-réflexion.
/// Réduit automatiquement l'effort de réflexion après des tours bloqués sans appel d'outil
/// afin d'éviter qu'un modèle local ne grille des tokens en sur-réflexion.
fn effective_think_effort_after_stalls(base: &str, nudges: usize) -> String {
    if nudges == 0 {
        return base.trim().to_ascii_lowercase();
    }
    let b = base.trim().to_ascii_lowercase();
    let start = if b == "low" || b == "off" {
        b.clone()
    } else {
        "high".to_string()
    };
    let steps = ["high", "medium", "low", "off"];
    let mut idx = steps.iter().position(|&s| s == start).unwrap_or(0);
    for _ in 0..nudges {
        idx = (idx + 1).min(steps.len() - 1);
    }
    steps[idx].to_string()
}

pub fn is_local_backend(provider_type: &str, base_url: &str) -> bool {
    let pt = provider_type.trim().to_ascii_lowercase();
    let url = base_url.trim().to_ascii_lowercase();
    pt == "ollama"
        || pt == "lmstudio"
        || url.contains("127.0.0.1")
        || url.contains("localhost")
        || url.contains("192.168.")
        || url.contains("10.")
        || url.contains("172.16.")
}

/// Vrai si l'utilisateur a cliqué sur Stop (drapeau global `CANCEL_RUN`).
pub fn cancel_run_flag() -> bool {
    CANCEL_RUN.load(Ordering::SeqCst)
}

/// Empêche `write_code` (`patch` sans `target`/`replacement` ni `append`) d'écraser
/// accidentellement un fichier substantiel par un extrait partiel ou tronqué.
fn check_write_code_clobber(existing: &str, raw_patch: &str, file_rel: &str) -> Result<(), String> {
    let existing_lines = existing.lines().count();
    let patch_lines = raw_patch.lines().count();
    let too_short_small = existing.len() > 800
        && existing_lines > 25
        && raw_patch.len() < existing.len() / 3
        && patch_lines < existing_lines / 3;
    let too_short_large = existing_lines > 40
        && raw_patch.len() < existing.len() / 2
        && patch_lines < existing_lines / 2;
    if too_short_small || too_short_large {
        return Err(format!(
            "Refus d'écraser '{}' ({} octets, {} lignes) par un `patch` trop court ({} octets, {} lignes) qui ressemble à un extrait partiel. Utilise `target` + `replacement`, `edits`, ou `start_line`/`end_line` pour une édition ciblée, ou `append: true`.",
            file_rel,
            existing.len(),
            existing_lines,
            raw_patch.len(),
            patch_lines
        ));
    }
    Ok(())
}

fn rust_delimiter_balance(src: &str) -> (isize, isize, isize) {
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let (mut braces, mut parens, mut brackets) = (0isize, 0isize, 0isize);
    let mut in_line_comment = false;
    let mut block_comment_depth: usize = 0;
    let mut in_string = false;

    while i < len {
        let b = bytes[i];
        if in_line_comment {
            if b == b'\n' {
                in_line_comment = false;
            }
            i += 1;
            continue;
        }
        if block_comment_depth > 0 {
            if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
                block_comment_depth += 1;
                i += 2;
                continue;
            }
            if b == b'*' && i + 1 < len && bytes[i + 1] == b'/' {
                block_comment_depth -= 1;
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
        if in_string {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < len {
            if bytes[i + 1] == b'/' {
                in_line_comment = true;
                i += 2;
                continue;
            }
            if bytes[i + 1] == b'*' {
                block_comment_depth = 1;
                i += 2;
                continue;
            }
        }
        if b == b'"' {
            in_string = true;
            i += 1;
            continue;
        }
        if b == b'\'' {
            if i + 2 < len && bytes[i + 1] == b'\\' {
                if let Some(end_rel) = bytes[i + 2..].iter().position(|&c| c == b'\'') {
                    if end_rel <= 4 {
                        i += 3 + end_rel;
                        continue;
                    }
                }
            } else if i + 2 < len && bytes[i + 2] == b'\'' {
                i += 3;
                continue;
            }
        }
        match b {
            b'{' => braces += 1,
            b'}' => braces -= 1,
            b'(' => parens += 1,
            b')' => parens -= 1,
            b'[' => brackets += 1,
            b']' => brackets -= 1,
            _ => {}
        }
        i += 1;
    }
    (braces, parens, brackets)
}

fn check_rust_delimiters_if_previously_balanced(
    file_rel: &str,
    before: &str,
    after: &str,
) -> Result<(), String> {
    if !file_rel.ends_with(".rs") {
        return Ok(());
    }
    let b = rust_delimiter_balance(before);
    if b != (0, 0, 0) {
        return Ok(());
    }
    let a = rust_delimiter_balance(after);
    if a != (0, 0, 0) {
        return Err(format!(
            "Édition refusée sur '{}' avant écriture : délimiteurs Rust déséquilibrés après patch ({{}}: {}, (): {}, []: {}). Vérifie tes lignes ou utilise `target`/`replacement` (ou réécriture complète sans `start_line`/`end_line`).",
            file_rel, a.0, a.1, a.2
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effective_think_effort_steps_down_on_stalls() {
        assert_eq!(effective_think_effort_after_stalls("high", 0), "high");
        assert_eq!(effective_think_effort_after_stalls("high", 1), "medium");
        assert_eq!(effective_think_effort_after_stalls("xhigh", 1), "medium");
        assert_eq!(effective_think_effort_after_stalls("high", 2), "low");
        assert_eq!(effective_think_effort_after_stalls("high", 3), "off");
        assert_eq!(effective_think_effort_after_stalls("off", 2), "off");
    }

    #[test]
    fn check_write_code_clobber_rejects_short_fragment_overwrite() {
        let existing = (0..60).map(|i| format!("pub fn f_{i}() {{ let x = {i}; }}\n")).collect::<String>();
        let short_patch = "#[derive(Debug)]\npub struct Engine {";
        let err = check_write_code_clobber(&existing, short_patch, "src/engine.rs").unwrap_err();
        assert!(err.contains("Refus d'écraser"));
        assert!(check_write_code_clobber(&existing, &existing, "src/engine.rs").is_ok());
    }

    #[test]
    fn rust_delimiter_guard_rejects_unbalanced_edit() {
        let before = "pub fn ok() {\n    let x = \"{\";\n    let y = 1;\n}\n";
        let bad_after = "pub fn ok() {\n    let x = \"{\";\n    let y = 1;\n}\n}\n";
        let err = check_rust_delimiters_if_previously_balanced("src/lib.rs", before, bad_after).unwrap_err();
        assert!(err.contains("déséquilibrés"));
        assert!(check_rust_delimiters_if_previously_balanced("src/lib.rs", before, before).is_ok());
    }

    #[test]
    fn apply_begin_patch_hunks_updates_multiple_blocks() {
        let src = "use std::sync::{Arc, Mutex};\n\nfn run() {\n    let x = 1;\n    let y = x + 1;\n}\n";
        let patch = "*** Begin Patch\n*** Update File: src/engine.rs\n@@\n-use std::sync::{Arc, Mutex};\n+use std::sync::Arc;\n@@\n     let x = 1;\n-    let y = x + 1;\n+    let y = x + 2;\n*** End Patch\n";
        let updated = apply_begin_patch_hunks(src, patch, "src/engine.rs").expect("patch applies");
        assert!(updated.contains("use std::sync::Arc;"));
        assert!(!updated.contains("Mutex"));
        assert!(updated.contains("let y = x + 2;"));
    }

    #[test]
    fn format_tool_observation_includes_submitted_args_without_assistant_imitation() {
        let args = serde_json::json!({
            "target_contract_id": "C3",
            "target_file": "src/engine.js",
            "target": "old_block",
            "replacement": "new_block"
        });
        let out = format_tool_observation("write_code", &args, "{\"status\":\"SUCCESS\"}");
        assert!(out.contains("Résultat de l'outil 'write_code'"));
        assert!(out.contains("src/engine.js"));
        assert!(out.contains("new_block"));
        assert!(!out.contains("[Appel outil:"));
    }

    #[test]
    fn exec_readonly_tool_prefers_shadow_worktree_in_constrained_mode() {
        let tmp = std::env::temp_dir().join(format!("earnest_ide_shadow_batch_{}", uuid::Uuid::new_v4()));
        let shadow_dir = tmp.join(".ide/shadow_worktree");
        std::fs::create_dir_all(&shadow_dir).unwrap();
        std::fs::write(tmp.join("package.json"), "{\"version\":\"1.0.0\"}").unwrap();
        std::fs::write(shadow_dir.join("package.json"), "{\"version\":\"2.0.0-shadow\"}").unwrap();

        let mut policy = PolicyConfig::default();
        policy.mode = GovernanceMode::Constrained;

        let abs_args = serde_json::json!({ "path": tmp.join("package.json").to_string_lossy() });
        let out = ReActEngine::exec_readonly_tool(&tmp, "read_file", &abs_args, &policy);
        assert!(out.contains("2.0.0-shadow"), "Expected shadow content, got: {}", out);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn ask_user_question_formats_clean_interrupt() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        let router = LLMRouter::from_db(&conn);
        let engine = ReActEngine::new(&conn, &router, "test_proj");
        let policy = PolicyConfig::default();
        let mut failures = HashMap::new();

        let args = serde_json::json!({
            "question": "Le rocher immobile au-dessus du joueur doit-il tomber dès que le joueur quitte la case ?",
            "options": ["Oui, dès le tick suivant", "Non, il reste bloqué"]
        });
        let (msg, interrupt) = engine.dispatch_tool("ask_user_question", &args, &policy, &mut failures);
        assert_eq!(interrupt.as_deref(), Some("user_question"));
        assert!(msg.contains("Clarification souhaitée"));
        assert!(msg.contains("1. Oui, dès le tick suivant"));
    }

    #[test]
    fn hooks_and_custom_slash_commands_roundtrip_and_execute() {
        let tmp = std::env::temp_dir().join(format!("earnest_ide_hooks_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let conn = rusqlite::Connection::open_in_memory().unwrap();
        let router = LLMRouter::from_db(&conn);
        let engine = ReActEngine::new(&conn, &router, "test_proj").with_workspace(&tmp);
        let policy = PolicyConfig::default();
        let mut failures = HashMap::new();

        // 1. Register & list & remove hook
        let (h_res, _) = engine.dispatch_tool(
            "register_hook",
            &serde_json::json!({ "event": "post_write_code", "command": "echo hooked" }),
            &policy,
            &mut failures,
        );
        assert!(h_res.contains("\"status\":\"ok\""));
        let (hl_res, _) = engine.dispatch_tool("list_hooks", &serde_json::json!({}), &policy, &mut failures);
        assert!(hl_res.contains("echo hooked"));
        let (hr_res, _) = engine.dispatch_tool(
            "remove_hook",
            &serde_json::json!({ "event": "post_write_code", "command": "echo hooked" }),
            &policy,
            &mut failures,
        );
        assert!(hr_res.contains("\"removed\":true"));

        // 2. Register & execute /mafonction (shell) + /commands
        let (sc_res, _) = engine.dispatch_tool(
            "register_slash_command",
            &serde_json::json!({
                "name": "/mafonction",
                "description": "Echo test",
                "kind": "shell",
                "template": "echo salut_{{args}}"
            }),
            &policy,
            &mut failures,
        );
        assert!(sc_res.contains("/mafonction"));

        let help = engine.run_with_callback("/commands", |_, _, _, _, _, _| {}).unwrap();
        assert!(help.answer.contains("/mafonction"));

        let exec = engine.run_with_callback("/mafonction monde", |_, _, _, _, _, _| {}).unwrap();
        assert_eq!(exec.status, "success");
        assert!(exec.answer.contains("salut_monde"));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}

fn json_to_expr_val_ide(v: &Value) -> expr_eval::Value {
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
        Value::Array(arr) => expr_eval::Value::List(arr.iter().map(json_to_expr_val_ide).collect()),
        Value::Object(map) => {
            let mut m = std::collections::BTreeMap::new();
            for (k, val) in map {
                m.insert(k.clone(), json_to_expr_val_ide(val));
            }
            expr_eval::Value::Map(m)
        }
    }
}

fn expr_val_to_json_ide(v: expr_eval::Value) -> Value {
    match v {
        expr_eval::Value::Null => Value::Null,
        expr_eval::Value::Bool(b) => Value::Bool(b),
        expr_eval::Value::Int(i) => serde_json::json!(i),
        expr_eval::Value::Float(f) => serde_json::json!(f),
        expr_eval::Value::Str(s) => Value::String(s),
        expr_eval::Value::List(arr) => Value::Array(arr.into_iter().map(expr_val_to_json_ide).collect()),
        expr_eval::Value::Map(map) => {
            let mut obj = serde_json::Map::new();
            for (k, val) in map {
                obj.insert(k, expr_val_to_json_ide(val));
            }
            Value::Object(obj)
        }
    }
}

fn dispatch_eval_expr_ide(args: &Value) -> String {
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
            ctx.set_variable(k.clone(), json_to_expr_val_ide(v));
        }
    }
    match compiled.eval(&ctx) {
        Ok(res) => serde_json::json!({
            "status": "ok",
            "expression": expr_str,
            "result": expr_val_to_json_ide(res)
        })
        .to_string(),
        Err(e) => serde_json::json!({"status": "error", "error": e.to_string()}).to_string(),
    }
}

fn dispatch_update_plan_ide(args: &Value) -> String {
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
    crate::tools::hitl::emit_live_sse("plan_update", &payload);
    serde_json::json!({
        "status": "ok",
        "steps_count": steps.len(),
        "done": done_count,
        "in_progress": in_progress_count
    })
    .to_string()
}

fn is_test_or_lint_probe(p: &crate::governance::ProbeSpec) -> bool {
    let cmd = p.command.as_deref().unwrap_or("").to_ascii_lowercase();
    cmd.contains("cargo test")
        || cmd.contains("cargo clippy")
        || cmd.contains("pytest")
        || cmd.contains("npm test")
        || cmd.contains("tsc")
        || cmd.contains("unittest")
}

fn validate_probe_mutation_not_weakening(
    existing_probes: &[crate::governance::ProbeSpec],
    updated_probes: &[crate::governance::ProbeSpec],
) -> Result<(), String> {
    if !existing_probes.is_empty() && updated_probes.is_empty() {
        return Err("Auto-mutation refusée : impossible de vider toutes les sondes d'un contrat.".to_string());
    }
    let had_test = existing_probes.iter().any(is_test_or_lint_probe);
    let has_test = updated_probes.iter().any(is_test_or_lint_probe);
    if had_test && !has_test {
        return Err("Auto-mutation refusée : suppression d'une sonde de test/lint sans remplacement.".to_string());
    }
    Ok(())
}
/// Normalise les alias d'arguments émis par différents modèles (ex: `file_path` -> `path`/`target_file`,
/// `old_string`/`old_str` -> `target`, `new_string`/`new_str` -> `replacement`, `cmd` -> `command`)
/// ainsi que les alias personnalisés appris dans `dialect_profile["aliases"]`.
pub fn normalize_tool_args_for_dialect(name: &str, args: &Value, dialect: Option<&Value>) -> Value {
    let mut out = args.clone();
    let Some(obj) = out.as_object_mut() else {
        return out;
    };

    if let Some(aliases) = dialect.and_then(|d| d.get("aliases")).and_then(|a| a.as_object()) {
        let mut custom_remaps: Vec<(String, String)> = Vec::new();
        for (src, dst_val) in aliases {
            if let Some(dst) = dst_val.as_str() {
                if obj.contains_key(src) && !obj.contains_key(dst) {
                    custom_remaps.push((src.clone(), dst.to_string()));
                }
            }
        }
        for (src, dst) in custom_remaps {
            if let Some(v) = obj.remove(&src) {
                obj.insert(dst, v);
            }
        }
    }

    let mut remap = |from: &str, to: &str| {
        if obj.contains_key(from) && !obj.contains_key(to) {
            if let Some(v) = obj.remove(from) {
                obj.insert(to.to_string(), v);
            }
        }
    };

    match name {
        "read_file" | "write_file" | "edit_file" => {
            remap("file_path", "path");
            remap("filepath", "path");
            remap("old_string", "target");
            remap("old_str", "target");
            remap("new_string", "replacement");
            remap("new_str", "replacement");
        }
        "write_code" => {
            remap("file_path", "target_file");
            remap("path", "target_file");
            remap("old_string", "target");
            remap("old_str", "target");
            remap("new_string", "replacement");
            remap("new_str", "replacement");
            remap("content", "patch");
        }
        "terminal_exec" => {
            remap("cmd", "command");
        }
        _ => {}
    }

    out
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Mode1DelegationState {
    pub active: bool,
    pub brief: String,
    pub target_files: String,
    pub verification_cmd: String,
}

pub fn get_mode1_delegation_state(conn: &rusqlite::Connection) -> Mode1DelegationState {
    conn.query_row::<String, _, _>(
        "SELECT value FROM app_settings WHERE key = 'mode1_delegation_state'",
        [],
        |r| r.get(0),
    )
    .ok()
    .and_then(|s| serde_json::from_str::<Mode1DelegationState>(&s).ok())
    .unwrap_or_default()
}

pub fn set_mode1_delegation_state(conn: &rusqlite::Connection, state: &Mode1DelegationState) {
    if let Ok(json_str) = serde_json::to_string(state) {
        let _ = conn.execute(
            "INSERT INTO app_settings (key, value, is_secret, updated_at) VALUES ('mode1_delegation_state', ?, 0, CURRENT_TIMESTAMP) ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=CURRENT_TIMESTAMP",
            rusqlite::params![json_str],
        );
    }
}

pub fn detect_runtime_environment() -> &'static str {
    static CACHED: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    CACHED.get_or_init(|| {
        let os = std::env::consts::OS;
        let arch = std::env::consts::ARCH;
        #[cfg(target_os = "windows")]
        {
            let ps_ver = crate::hidden_command("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command", "$PSVersionTable.PSVersion.ToString()"])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_else(|| "inconnue".to_string());
            let major = ps_ver.split('.').next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(5);
            if major < 7 {
                format!(
                    "OS: {} ({}) • Shell terminal_exec: Windows PowerShell {} (pas de `&&`/`||` ni `cd /d`; utilise `;` et `$LASTEXITCODE` ainsi que des cmdlets PowerShell).",
                    os, arch, ps_ver
                )
            } else {
                format!("OS: {} ({}) • Shell terminal_exec: PowerShell {}", os, arch, ps_ver)
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let sh_ver = crate::hidden_command("sh")
                .args(["-c", "echo ${SHELL:-/bin/sh}"])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_else(|| "sh".to_string());
            format!("OS: {} ({}) • Shell terminal_exec: {}", os, arch, sh_ver)
        }
    })
}

pub fn read_dual_head_pair_json(conn: &rusqlite::Connection, workspace_root: &Path) -> Option<Value> {
    for wal_path in [
        std::path::Path::new(".ide").join("ide_state.wal"),
        workspace_root.join(".ide").join("ide_state.wal"),
    ] {
        if let Ok(engine) = kv_wal_engine::Engine::open(&wal_path) {
            if let Some(bytes) = engine.get(b"earnest_gov_llm_pair") {
                if let Ok(val) = serde_json::from_slice::<Value>(&bytes) {
                    return Some(val);
                }
            }
        }
    }
    conn.query_row::<String, _, _>(
        "SELECT value FROM app_settings WHERE key = 'earnest_gov_llm_pair'",
        [],
        |r| r.get(0),
    )
    .ok()
    .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum SupervisorVerdict {
    Delivered { message: Option<String> },
    Continue { instruction: String },
    NeedsUser { question: String },
}

fn parse_supervisor_verdict(raw: &str) -> Result<SupervisorVerdict, String> {
    let trimmed = raw.trim();
    let json_slice = if let (Some(s), Some(e)) = (trimmed.find('{'), trimmed.rfind('}')) {
        &trimmed[s..=e]
    } else {
        trimmed
    };
    let val: Value = serde_json::from_str(json_slice)
        .map_err(|e| format!("Réponse Superviseur non-JSON ({}): {}", e, trimmed.chars().take(120).collect::<String>()))?;
    let verdict = val["verdict"].as_str().unwrap_or("CONTINUE").trim().to_uppercase();
    let instruction = val["instruction"].as_str().unwrap_or("").trim().to_string();
    let message = val["message"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    match verdict.as_str() {
        "DELIVERED" => Ok(SupervisorVerdict::Delivered { message }),
        "NEEDS_USER" => Ok(SupervisorVerdict::NeedsUser {
            question: message.or_else(|| if instruction.is_empty() { None } else { Some(instruction) })
                .unwrap_or_else(|| "L'Architecte demande une validation humaine pour poursuivre.".to_string()),
        }),
        _ => Ok(SupervisorVerdict::Continue {
            instruction: if instruction.is_empty() {
                "Poursuis la feuille de route : complète les fichiers manquants dans shadow_worktree puis exécute shadow_validate_and_merge.".to_string()
            } else {
                instruction
            },
        }),
    }
}

fn parse_architect_mutation_verdict(raw: &str) -> Result<(String, String, String), String> {
    let trimmed = raw.trim();
    let json_slice = if let (Some(s), Some(e)) = (trimmed.find('{'), trimmed.rfind('}')) {
        &trimmed[s..=e]
    } else {
        trimmed
    };
    let val: Value = serde_json::from_str(json_slice)
        .map_err(|e| format!("Réponse Architecte non-JSON ({}): {}", e, trimmed.chars().take(120).collect::<String>()))?;
    let classification = val["classification"]
        .as_str()
        .unwrap_or("scope_drift")
        .trim()
        .to_string();
    let decision = val["decision"]
        .as_str()
        .unwrap_or("escalate_human")
        .trim()
        .to_string();
    let rationale = val["rationale"]
        .as_str()
        .unwrap_or("Aucune justification fournie")
        .trim()
        .to_string();
    Ok((classification, decision, rationale))
}

#[cfg(test)]
mod extended_autonomy_tests {
    use super::*;

    fn mk_probe(id: &str, cmd: &str) -> crate::governance::ProbeSpec {
        crate::governance::ProbeSpec {
            probe_id: id.to_string(),
            runner: "shell".to_string(),
            command: Some(cmd.to_string()),
            query: None,
            expect: Value::Null,
        }
    }

    #[test]
    fn weakening_probe_mutation_is_rejected() {
        let existing = vec![mk_probe("p1", "cargo test --lib")];
        assert!(validate_probe_mutation_not_weakening(&existing, &[]).is_err());
        let weakened = vec![mk_probe("p1", "echo ok")];
        assert!(validate_probe_mutation_not_weakening(&existing, &weakened).is_err());
        let adapted = vec![mk_probe("p1", "cargo test --manifest-path core/Cargo.toml")];
        assert!(validate_probe_mutation_not_weakening(&existing, &adapted).is_ok());
    }

    #[test]
    fn parse_architect_verdict_handles_fenced_json() {
        let raw = "```json\n{\"classification\":\"technical_adjustment\",\"decision\":\"approve\",\"rationale\":\"Chemin Cargo.toml ajusté\"}\n```";
        let (cls, dec, rat) = parse_architect_mutation_verdict(raw).unwrap();
        assert_eq!(cls, "technical_adjustment");
        assert_eq!(dec, "approve");
        assert!(rat.contains("Cargo.toml"));
    }

    #[test]
    fn parse_supervisor_verdict_handles_all_variants() {
        let cont = "```json\n{\"verdict\":\"CONTINUE\",\"instruction\":\"Écris tests/integration_tests.rs puis lance shadow_validate_and_merge.\"}\n```";
        assert_eq!(
            parse_supervisor_verdict(cont).unwrap(),
            SupervisorVerdict::Continue {
                instruction: "Écris tests/integration_tests.rs puis lance shadow_validate_and_merge.".to_string()
            }
        );
        let deliv = "{\"verdict\":\"DELIVERED\",\"message\":\"Tout est validé et fusionné.\"}";
        assert_eq!(
            parse_supervisor_verdict(deliv).unwrap(),
            SupervisorVerdict::Delivered {
                message: Some("Tout est validé et fusionné.".to_string())
            }
        );
        let ask = "{\"verdict\":\"NEEDS_USER\",\"message\":\"Choisir la stratégie de timeout.\"}";
        assert_eq!(
            parse_supervisor_verdict(ask).unwrap(),
            SupervisorVerdict::NeedsUser {
                question: "Choisir la stratégie de timeout.".to_string()
            }
        );
    }

    #[test]
    fn normalize_tool_args_for_dialect_maps_common_aliases() {
        let raw = serde_json::json!({
            "file_path": "src/lib.rs",
            "old_string": "a",
            "new_string": "b"
        });
        let norm_wc = normalize_tool_args_for_dialect("write_code", &raw, None);
        assert_eq!(norm_wc["target_file"], "src/lib.rs");
        assert_eq!(norm_wc["target"], "a");
        assert_eq!(norm_wc["replacement"], "b");

        let custom_dialect = serde_json::json!({ "aliases": { "src_file": "path" } });
        let custom_raw = serde_json::json!({ "src_file": "Cargo.toml" });
        let norm_rf = normalize_tool_args_for_dialect("read_file", &custom_raw, Some(&custom_dialect));
        assert_eq!(norm_rf["path"], "Cargo.toml");
    }

    #[test]
    fn spawn_subagent_schema_and_readonly_tool_filter() {
        let conn = crate::db::connection::init_db(None).unwrap();
        let router = crate::llm::router::LLMRouter::from_db(&conn);
        let engine = ReActEngine::new(&conn, &router, ".");
        let policy = PolicyConfig::default();

        let constrained_tools = engine.get_tools_for_policy(&policy);
        assert!(
            constrained_tools
                .iter()
                .any(|t| t["function"]["name"].as_str() == Some("spawn_subagent")),
            "spawn_subagent doit être exposé en Mode 2"
        );

        let allowed: Vec<String> = earnest_subagent_bus::allowed_tools_for(
            earnest_subagent_bus::SubagentKind::Research,
        )
        .into_iter()
        .map(str::to_string)
        .collect();
        let child = ReActEngine::new(&conn, &router, ".").with_allowed_tools(allowed, 6);
        let child_tools = child.get_tools_for_policy(&policy);
        let names: Vec<&str> = child_tools
            .iter()
            .filter_map(|t| t["function"]["name"].as_str())
            .collect();

        assert!(names.contains(&"read_file"));
        assert!(!names.contains(&"write_code"));
        assert!(!names.contains(&"write_file"));
        assert!(!names.contains(&"edit_file"));
        assert!(!names.contains(&"terminal_exec"));
        assert!(!names.contains(&"spawn_subagent"));

        let mut fc = HashMap::new();
        let (blocked_resp, _) = child.dispatch_tool(
            "write_code",
            &serde_json::json!({"target_file": "x.rs", "patch": "y"}),
            &policy,
            &mut fc,
        );
        assert!(blocked_resp.contains("non autorisé"));
    }

    #[test]
    fn atlas_query_schema_and_explicit_errors() {
        let conn = crate::db::connection::init_db(None).unwrap();
        let router = crate::llm::router::LLMRouter::from_db(&conn);
        let engine = ReActEngine::new(&conn, &router, ".");

        for mode in [GovernanceMode::Normal, GovernanceMode::Architecture, GovernanceMode::Constrained] {
            let policy = PolicyConfig { mode: mode.clone(), ..PolicyConfig::default() };
            let tools = engine.get_tools_for_policy(&policy);
            assert!(
                tools.iter().any(|t| t["function"]["name"].as_str() == Some("atlas_query")),
                "atlas_query doit être exposé dans le mode {:?}",
                mode
            );
        }

        let policy = PolicyConfig::default();
        let missing_path: Value = serde_json::from_str(&ReActEngine::exec_readonly_tool(
            Path::new("."),
            "atlas_query",
            &serde_json::json!({"path": ""}),
            &policy,
        ))
        .unwrap();
        assert_eq!(missing_path["status"], "error");

        let missing_file: Value = serde_json::from_str(&ReActEngine::exec_readonly_tool(
            Path::new("."),
            "atlas_query",
            &serde_json::json!({"path": "fichier_inexistant_xyz.rs"}),
            &policy,
        ))
        .unwrap();
        assert_eq!(missing_file["status"], "error");

        let tmp_path = std::env::temp_dir().join("earnest_atlas_query_test.rs");
        std::fs::write(&tmp_path, "pub fn dummy() {}\n").unwrap();
        let unknown_action: Value = serde_json::from_str(&ReActEngine::exec_readonly_tool(
            tmp_path.parent().unwrap(),
            "atlas_query",
            &serde_json::json!({"path": tmp_path.to_string_lossy(), "action": "bogus"}),
            &policy,
        ))
        .unwrap();
        let _ = std::fs::remove_file(&tmp_path);
        assert_eq!(unknown_action["status"], "error");
    }

    #[test]
    fn detects_fake_tool_json_in_text() {
        assert!(looks_like_fake_tool_json(
            r#"{"type": "tool_use_group", "name": "read_file", "input": {"path": "src/main.rs"}}"#
        ));
        assert!(looks_like_fake_tool_json(
            r#"{"message":"Too many tokens per day, please come back tomorrow"}"#
        ));
        assert!(!looks_like_fake_tool_json("Tout est compilé et testé."));
    }

    #[test]
    fn finish_task_schema_and_dispatch() {
        let conn = crate::db::connection::init_db(None).unwrap();
        let router = crate::llm::router::LLMRouter::from_db(&conn);
        let engine = ReActEngine::new(&conn, &router, ".");

        for mode in [GovernanceMode::Normal, GovernanceMode::Constrained] {
            let policy = PolicyConfig { mode: mode.clone(), ..PolicyConfig::default() };
            let tools = engine.get_tools_for_policy(&policy);
            assert!(
                tools.iter().any(|t| t["function"]["name"].as_str() == Some("finish_task")),
                "finish_task doit être exposé dans le mode {:?}",
                mode
            );
        }

        let policy = PolicyConfig::default();
        let mut fc = HashMap::new();
        let (err_resp, err_int) = engine.dispatch_tool(
            "finish_task",
            &serde_json::json!({"summary": "   "}),
            &policy,
            &mut fc,
        );
        assert!(err_int.is_none());
        assert!(err_resp.contains("requis"));

        let (ok_resp, ok_int) = engine.dispatch_tool(
            "finish_task",
            &serde_json::json!({"summary": "Tout est vert."}),
            &policy,
            &mut fc,
        );
        assert_eq!(ok_resp, "Tout est vert.");
        assert_eq!(ok_int.as_deref(), Some("finish_task"));
    }
}
