use std::collections::VecDeque;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use clap::Parser;
use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind,
    KeyModifiers, MouseEventKind,
};
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use crossterm::execute;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};
use ratatui::Terminal;
use rusqlite::{params, Connection};

use earnest_ide_core::db::connection::{get_connection, get_data_dir};
use earnest_ide_core::engine::react::ReActEngine;
use earnest_ide_core::governance::invariants::{seal_invariants, InvariantsFile};
use earnest_ide_core::governance::{GovernanceMode, PolicyManager};
use earnest_ide_core::llm::client::LLMClient;
use earnest_ide_core::llm::router::LLMRouter;

#[derive(Parser, Debug)]
#[command(name = "earnest")]
#[command(author = "Earnest Platform")]
#[command(version = "1.0.0")]
#[command(about = "Earnest CLI — Assistant de code agentique en ligne de commande (style Claude Code)")]
struct Cli {
    /// Prompt unique à exécuter (mode non-interactif). Si omis, démarre le TUI interactif.
    #[arg(value_name = "PROMPT")]
    positional_prompt: Vec<String>,

    /// Prompt unique à exécuter (équivalent à l'argument positionnel)
    #[arg(short = 'p', long = "prompt")]
    prompt: Option<String>,

    /// Répertoire de travail du projet (défaut: répertoire courant)
    #[arg(short = 'w', long, default_value = ".")]
    workspace: String,

    /// ID, nom ou identifiant du modèle Worker à utiliser en priorité
    #[arg(short = 'm', long)]
    model: Option<String>,

    /// Modèle Architecte pour activer le mode bi-céphale
    #[arg(long)]
    arch: Option<String>,

    /// Mode de gouvernance (1 = Normal, 2 = Shadow/Contraint, 3 = Architecture). Si omis, conserve le mode actuel du dossier.
    #[arg(long)]
    mode: Option<u8>,

    /// Niveau de réflexion (off, low, medium, high)
    #[arg(long, default_value = "medium")]
    effort: String,

    /// Nombre maximum d'étapes ReAct par requête
    #[arg(long, default_value_t = 40)]
    max_steps: usize,
}

#[derive(Clone)]
struct ProviderRow {
    id: String,
    name: String,
    provider_type: String,
    base_url: String,
    model: String,
    api_key: Option<String>,
    is_enabled: bool,
}

const SLASH_COMMANDS: &[(&str, &str)] = &[
    ("/models", "Gérer, tester, ajouter et choisir Worker / Architecte"),
    ("/mode", "Choisir Mode 1 (Normal), Mode 2 (Shadow) ou Mode 3 (Architecture)"),
    ("/effort", "Régler le niveau de réflexion (off, low, medium, high)"),
    ("/init", "Créer un fichier EARNEST.md dans le projet"),
    ("/status", "Afficher l'état de la session dans le flux"),
    ("/clear", "Effacer le flux d'activité"),
    ("/help", "Afficher l'aide des commandes"),
    ("/exit", "Quitter Earnest CLI"),
];

enum RunEvent {
    Trace {
        step_type: String,
        tool_name: Option<String>,
        payload: String,
    },
    Finished {
        answer: String,
        tokens: usize,
        duration_ms: u128,
        steps: usize,
    },
    Failed(String),
}

enum ModalState {
    None,
    Models { idx: usize, status: Option<String> },
    AddModel {
        step: usize,
        name: String,
        p_type_idx: usize,
        url: String,
        model: String,
        api_key: String,
    },
    Mode { idx: usize },
    Effort { idx: usize },
    ArchitectureReview { summary: String, hash: String },
}

fn normalize_base_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    trimmed
        .strip_suffix("/v1")
        .unwrap_or(trimmed)
        .trim_end_matches('/')
        .to_string()
}

fn parse_mode(m: u8) -> GovernanceMode {
    match m {
        2 => GovernanceMode::Constrained,
        3 => GovernanceMode::Architecture,
        _ => GovernanceMode::Normal,
    }
}

fn mode_label(mode: &GovernanceMode) -> &'static str {
    match mode {
        GovernanceMode::Normal => "Mode 1: Normal",
        GovernanceMode::Constrained => "Mode 2: Shadow",
        GovernanceMode::Architecture => "Mode 3: Archi",
    }
}

fn detect_git_branch(ws: &Path) -> Option<String> {
    let out = std::process::Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(ws)
        .output()
        .ok()?;
    if out.status.success() {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !s.is_empty() {
            return Some(s);
        }
    }
    None
}

fn load_all_providers(conn: &Connection) -> Vec<ProviderRow> {
    let mut out = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT id, name, provider_type, base_url, model, api_key, is_enabled FROM model_providers ORDER BY priority ASC, created_at ASC",
    ) {
        if let Ok(rows) = stmt.query_map([], |row| {
            let p_id: String = row.get(0)?;
            let raw_key: Option<String> = row.get(5)?;
            let api_key = if raw_key.as_deref() == Some("__vault__") {
                let vaults_dir = chromatix_vault::resolve_vaults_dir();
                chromatix_vault::TenantVault::from_env(&vaults_dir)
                    .ok()
                    .and_then(|v| v.get("default", &format!("model_key:{}", p_id)).ok().flatten())
            } else {
                raw_key
            };
            Ok(ProviderRow {
                id: p_id,
                name: row.get(1)?,
                provider_type: row.get(2)?,
                base_url: row.get(3)?,
                model: row.get(4)?,
                api_key,
                is_enabled: row.get::<_, i64>(6)? != 0,
            })
        }) {
            for r in rows.flatten() {
                out.push(r);
            }
        }
    }
    out
}

fn get_setting(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0))
        .ok()
        .filter(|s: &String| !s.trim().is_empty())
}

fn set_setting(conn: &Connection, key: &str, val: &str) {
    let _ = conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, val],
    );
}

fn sync_dual_head_pair(
    conn: &Connection,
    worker_model: Option<&str>,
    arch_model: Option<&str>,
    enabled: Option<bool>,
) {
    let prev: serde_json::Value = conn
        .query_row::<String, _, _>(
            "SELECT value FROM app_settings WHERE key = 'earnest_gov_llm_pair'",
            [],
            |r| r.get(0),
        )
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| serde_json::json!({}));

    let real_m = worker_model
        .map(str::to_string)
        .unwrap_or_else(|| prev["real_model"].as_str().unwrap_or("").to_string());
    let arch_m = arch_model
        .map(str::to_string)
        .unwrap_or_else(|| prev["arch_model"].as_str().unwrap_or("").to_string());
    let bi_on = enabled.unwrap_or_else(|| {
        if arch_model.is_some() {
            !arch_m.is_empty() && !real_m.is_empty() && arch_m != real_m
        } else {
            prev["mode1_bicephale"].as_bool().unwrap_or(false)
        }
    });

    let payload = serde_json::json!({
        "arch_model": arch_m,
        "real_model": real_m,
        "mode1_bicephale": bi_on,
    });
    let _ = conn.execute(
        "INSERT INTO app_settings (key, value) VALUES ('earnest_gov_llm_pair', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![payload.to_string()],
    );
}

fn prioritize_model(router: &mut LLMRouter, selector: &str) -> bool {
    let needle = selector.trim().to_lowercase();
    if needle.is_empty() {
        return false;
    }
    if let Some(pos) = router.backends.iter().position(|b| {
        b.id.to_lowercase() == needle
            || b.name.to_lowercase().contains(&needle)
            || b.model.to_lowercase().contains(&needle)
    }) {
        let chosen = router.backends.remove(pos);
        router.backends.insert(0, chosen);
        true
    } else {
        false
    }
}

fn active_worker_label(conn: &Connection, router: &LLMRouter) -> String {
    if let Some(b) = router.backends.first() {
        return format!("{} ({})", b.name, b.model);
    }
    get_setting(conn, "active_worker_model").unwrap_or_else(|| "aucun modèle".to_string())
}

fn active_architect_label(conn: &Connection, providers: &[ProviderRow]) -> Option<String> {
    let id = get_setting(conn, "active_architect_model")?;
    if let Some(p) = providers
        .iter()
        .find(|p| p.id == id || p.name == id || p.model == id)
    {
        Some(format!("{} ({})", p.name, p.model))
    } else {
        Some(id)
    }
}

fn recent_runs_preview(conn: &Connection, ws: &Path) -> Vec<String> {
    let ws_str = ws.to_string_lossy().to_string();
    let mut out = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT status, prompt FROM runs WHERE project_id = ?1 ORDER BY rowid DESC LIMIT 3",
    ) {
        if let Ok(rows) = stmt.query_map([&ws_str], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        }) {
            for (st, p) in rows.flatten() {
                let icon = if st == "success" { "✔" } else { "✘" };
                out.push(format!("{} {}", icon, truncate_one_line(&p, 38)));
            }
        }
    }
    out
}

fn load_project_md(ws: &Path) -> Option<(String, String)> {
    for name in ["EARNEST.md", "CLAUDE.md", "AGENTS.md"] {
        let p = ws.join(name);
        if p.is_file() {
            if let Ok(content) = std::fs::read_to_string(&p) {
                let trimmed = content.trim();
                if !trimmed.is_empty() {
                    let capped: String = trimmed.chars().take(6000).collect();
                    return Some((name.to_string(), capped));
                }
            }
        }
    }
    None
}

fn truncate_one_line(s: &str, max_chars: usize) -> String {
    let clean: String = s.replace('\r', "").replace('\n', " ⏎ ").trim().to_string();
    let count = clean.chars().count();
    if count <= max_chars {
        clean
    } else {
        format!("{}…", clean.chars().take(max_chars).collect::<String>())
    }
}

fn load_history() -> Vec<String> {
    let path = get_data_dir().join("cli_history.txt");
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

fn append_history(entry: &str) {
    let clean = entry.replace('\n', " ").trim().to_string();
    if clean.is_empty() {
        return;
    }
    let path = get_data_dir().join("cli_history.txt");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{}", clean);
    }
}

fn ensure_workspace_trusted(ws: &Path) -> bool {
    let trust_file = get_data_dir().join("trusted_workspaces.txt");
    let ws_norm = ws.to_string_lossy().to_string();
    let already_trusted = std::fs::read_to_string(&trust_file)
        .unwrap_or_default()
        .lines()
        .any(|l| l.trim().eq_ignore_ascii_case(&ws_norm));
    if already_trusted {
        return true;
    }

    println!();
    println!("\x1b[1;33m🔒 Vérification de confiance du dossier\x1b[0m");
    println!("  \x1b[2mDossier :\x1b[0m \x1b[1m{}\x1b[0m", ws_norm);
    println!("  \x1b[2mEarnest pourra lire, modifier des fichiers et exécuter des commandes ici.\x1b[0m\n");
    println!("  [1] Oui, faire confiance à ce dossier (mémoriser)");
    println!("  [2] Oui, pour cette session uniquement");
    println!("  [3] Non, quitter");
    print!("\n  Choix [1] : ");
    let _ = io::stdout().flush();

    let mut line = String::new();
    if io::stdin().lock().read_line(&mut line).is_err() {
        return false;
    }
    match line.trim() {
        "" | "1" => {
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&trust_file)
            {
                let _ = writeln!(f, "{}", ws_norm);
            }
            true
        }
        "2" => true,
        _ => false,
    }
}

fn render_markdown_lines(md: &str) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let mut in_code = false;
    for raw in md.lines() {
        let trimmed = raw.trim_start();
        if trimmed.starts_with("```") {
            in_code = !in_code;
            let lang = trimmed.trim_start_matches('`').trim();
            if in_code {
                lines.push(Line::from(Span::styled(
                    format!("  ┌─ {} ─────────────────────────", if lang.is_empty() { "code" } else { lang }),
                    Style::default().fg(Color::DarkGray),
                )));
            } else {
                lines.push(Line::from(Span::styled(
                    "  └───────────────────────────────",
                    Style::default().fg(Color::DarkGray),
                )));
            }
            continue;
        }
        if in_code {
            lines.push(Line::from(vec![
                Span::styled("  │ ", Style::default().fg(Color::DarkGray)),
                Span::styled(raw.to_string(), Style::default().fg(Color::Yellow)),
            ]));
            continue;
        }
        if let Some(h) = trimmed.strip_prefix("### ") {
            lines.push(Line::from(Span::styled(
                format!("  {}", h),
                Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD),
            )));
        } else if let Some(h) = trimmed.strip_prefix("## ") {
            lines.push(Line::from(Span::styled(
                format!("  {}", h),
                Style::default().fg(Color::LightCyan).add_modifier(Modifier::BOLD),
            )));
        } else if let Some(h) = trimmed.strip_prefix("# ") {
            lines.push(Line::from(Span::styled(
                format!("  {}", h.to_uppercase()),
                Style::default().fg(Color::LightBlue).add_modifier(Modifier::BOLD),
            )));
        } else if let Some(rest) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
            let mut spans = vec![Span::styled("  • ", Style::default().fg(Color::Cyan))];
            spans.extend(parse_inline_md(rest));
            lines.push(Line::from(spans));
        } else {
            let mut spans = vec![Span::raw("  ")];
            spans.extend(parse_inline_md(raw));
            lines.push(Line::from(spans));
        }
    }
    lines
}

fn parse_inline_md(s: &str) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '`' {
            if !cur.is_empty() {
                spans.push(Span::raw(std::mem::take(&mut cur)));
            }
            i += 1;
            let mut code = String::new();
            while i < chars.len() && chars[i] != '`' {
                code.push(chars[i]);
                i += 1;
            }
            if i < chars.len() {
                i += 1;
            }
            spans.push(Span::styled(code, Style::default().fg(Color::Yellow)));
        } else if i + 1 < chars.len() && chars[i] == '*' && chars[i + 1] == '*' {
            if !cur.is_empty() {
                spans.push(Span::raw(std::mem::take(&mut cur)));
            }
            i += 2;
            let mut bold = String::new();
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '*') {
                bold.push(chars[i]);
                i += 1;
            }
            if i + 1 < chars.len() {
                i += 2;
            }
            spans.push(Span::styled(
                bold,
                Style::default().fg(Color::White).add_modifier(Modifier::BOLD),
            ));
        } else {
            cur.push(chars[i]);
            i += 1;
        }
    }
    if !cur.is_empty() {
        spans.push(Span::raw(cur));
    }
    spans
}

fn push_diff_preview(feed: &mut Vec<Line<'static>>, tool_name: &str, payload: &str) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(payload) else {
        return;
    };
    let path = v["path"].as_str().unwrap_or("");
    if path.is_empty() {
        return;
    }
    feed.push(Line::from(vec![
        Span::styled("  ┌─ Diff ", Style::default().fg(Color::DarkGray)),
        Span::styled(
            format!("{} ({})", path, tool_name),
            Style::default().fg(Color::LightCyan).add_modifier(Modifier::BOLD),
        ),
    ]));
    if tool_name == "edit_file" {
        if let Some(target) = v["target"].as_str() {
            for l in target.lines().take(6) {
                feed.push(Line::from(Span::styled(
                    format!("  │ - {}", l),
                    Style::default().fg(Color::Red),
                )));
            }
        }
        if let Some(repl) = v["replacement"].as_str() {
            for l in repl.lines().take(8) {
                feed.push(Line::from(Span::styled(
                    format!("  │ + {}", l),
                    Style::default().fg(Color::Green),
                )));
            }
        }
    } else if let Some(content) = v["content"].as_str() {
        for l in content.lines().take(8) {
            feed.push(Line::from(Span::styled(
                format!("  │ + {}", l),
                Style::default().fg(Color::Green),
            )));
        }
        let total = content.lines().count();
        if total > 8 {
            feed.push(Line::from(Span::styled(
                format!("  │   … ({} lignes au total)", total),
                Style::default().fg(Color::DarkGray),
            )));
        }
    }
    feed.push(Line::from(Span::styled(
        "  └────────────────────────────────",
        Style::default().fg(Color::DarkGray),
    )));
}

fn build_welcome_lines(
    conn: &Connection,
    ws: &Path,
    router: &LLMRouter,
) -> Vec<Line<'static>> {
    let providers = load_all_providers(conn);
    let worker = active_worker_label(conn, router);
    let arch = active_architect_label(conn, &providers)
        .unwrap_or_else(|| "désactivé (mono-tête)".to_string());
    let branch = detect_git_branch(ws).unwrap_or_else(|| "-".to_string());
    let md_info = load_project_md(ws)
        .map(|(n, _)| format!("✔ {} chargé", n))
        .unwrap_or_else(|| "Aucun EARNEST.md (/init)".to_string());
    let recent = recent_runs_preview(conn, ws);
    let r0 = recent.first().cloned().unwrap_or_else(|| "Aucune activité récente".to_string());

    vec![
        Line::from(Span::styled(
            "  ╭───────────────────────────────────────────────────────────────────────────────────╮",
            Style::default().fg(Color::Blue),
        )),
        Line::from(vec![
            Span::styled("  │ ", Style::default().fg(Color::Blue)),
            Span::styled("EARNEST", Style::default().fg(Color::LightCyan).add_modifier(Modifier::BOLD)),
            Span::styled(" v1.0                          ", Style::default().fg(Color::DarkGray)),
            Span::styled("│ ", Style::default().fg(Color::Blue)),
            Span::styled("Tips & Contexte", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
            Span::raw("                         "),
            Span::styled("│", Style::default().fg(Color::Blue)),
        ]),
        Line::from(vec![
            Span::styled("  │       ", Style::default().fg(Color::Blue)),
            Span::styled("▄█▄", Style::default().fg(Color::Cyan)),
            Span::raw("                              "),
            Span::styled("│ ", Style::default().fg(Color::Blue)),
            Span::styled(format!("{:<40}", md_info), Style::default().fg(Color::Gray)),
            Span::styled("│", Style::default().fg(Color::Blue)),
        ]),
        Line::from(vec![
            Span::styled("  │     ", Style::default().fg(Color::Blue)),
            Span::styled("▄█████▄", Style::default().fg(Color::LightBlue)),
            Span::raw("                            "),
            Span::styled("│ ", Style::default().fg(Color::Blue)),
            Span::styled("Shift+Tab: Mode • /models: Modèles      ", Style::default().fg(Color::DarkGray)),
            Span::styled("│", Style::default().fg(Color::Blue)),
        ]),
        Line::from(vec![
            Span::styled("  │    ", Style::default().fg(Color::Blue)),
            Span::styled("█ ", Style::default().fg(Color::LightBlue)),
            Span::styled("●   ●", Style::default().fg(Color::LightCyan)),
            Span::styled(" █", Style::default().fg(Color::LightBlue)),
            Span::raw("   "),
            Span::styled("Local-First Agentic", Style::default().fg(Color::Cyan)),
            Span::raw("     "),
            Span::styled("│ ", Style::default().fg(Color::Blue)),
            Span::styled("Activité récente :", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
            Span::raw("                      "),
            Span::styled("│", Style::default().fg(Color::Blue)),
        ]),
        Line::from(vec![
            Span::styled("  │    ", Style::default().fg(Color::Blue)),
            Span::styled("█  ▀▀▀  █", Style::default().fg(Color::LightBlue)),
            Span::raw("   "),
            Span::styled("Code & Governance", Style::default().fg(Color::DarkGray)),
            Span::raw("       "),
            Span::styled("│ ", Style::default().fg(Color::Blue)),
            Span::styled(format!("{:<40}", truncate_one_line(&r0, 40)), Style::default().fg(Color::Gray)),
            Span::styled("│", Style::default().fg(Color::Blue)),
        ]),
        Line::from(vec![
            Span::styled("  │     ", Style::default().fg(Color::Blue)),
            Span::styled("▀█████▀", Style::default().fg(Color::Blue)),
            Span::raw("                            "),
            Span::styled("│ ", Style::default().fg(Color::Blue)),
            Span::styled(format!("Git: {:<35}", truncate_one_line(&branch, 35)), Style::default().fg(Color::Magenta)),
            Span::styled("│", Style::default().fg(Color::Blue)),
        ]),
        Line::from(Span::styled(
            "  ╰───────────────────────────────────────────────────────────────────────────────────╯",
            Style::default().fg(Color::Blue),
        )),
        Line::from(vec![
            Span::styled("  Worker: ", Style::default().fg(Color::DarkGray)),
            Span::styled(worker, Style::default().fg(Color::Yellow)),
            Span::styled("  •  Architecte: ", Style::default().fg(Color::DarkGray)),
            Span::styled(arch, Style::default().fg(Color::Cyan)),
        ]),
        Line::from(vec![
            Span::styled("  Dossier: ", Style::default().fg(Color::DarkGray)),
            Span::raw(ws.display().to_string()),
        ]),
        Line::from(""),
    ]
}

fn spawn_agent_run(
    ws: PathBuf,
    prompt: String,
    model_priority: Option<String>,
    effort: String,
    max_steps: usize,
    tx: mpsc::Sender<RunEvent>,
) {
    std::thread::spawn(move || {
        let conn = match get_connection(None) {
            Ok(c) => c,
            Err(e) => {
                let _ = tx.send(RunEvent::Failed(format!("Erreur SQLite : {}", e)));
                return;
            }
        };
        let mut router = LLMRouter::from_db(&conn);
        if let Some(ref m) = model_priority {
            prioritize_model(&mut router, m);
        } else if let Some(saved) = get_setting(&conn, "active_worker_model") {
            prioritize_model(&mut router, &saved);
        }

        let effective_prompt = if let Some((md_name, md_body)) = load_project_md(&ws) {
            format!(
                "[Instructions projet ({})]\n{}\n\n[Demande utilisateur]\n{}",
                md_name, md_body, prompt
            )
        } else {
            prompt
        };

        ReActEngine::set_think_effort(&effort);
        let ws_str = ws.to_string_lossy().to_string();
        let mut engine = ReActEngine::new(&conn, &router, &ws_str).with_workspace(&ws);
        engine.max_steps = max_steps;

        let tx_cb = tx.clone();
        match engine.run_with_callback(
            &effective_prompt,
            |_run_id, _step, step_type, tool_name, payload, _backend| {
                let _ = tx_cb.send(RunEvent::Trace {
                    step_type: step_type.to_string(),
                    tool_name: tool_name.map(str::to_string),
                    payload: payload.to_string(),
                });
            },
        ) {
            Ok(res) => {
                let _ = tx.send(RunEvent::Finished {
                    answer: res.answer,
                    tokens: res.total_tokens,
                    duration_ms: res.duration_ms,
                    steps: res.steps_count,
                });
            }
            Err(e) => {
                let _ = tx.send(RunEvent::Failed(e));
            }
        }
    });
}

fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let vert = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(vert[1])[1]
}

fn run_tui(
    conn: &Connection,
    ws: &Path,
    mut router: LLMRouter,
    policy_mgr: &PolicyManager,
    mut current_mode: GovernanceMode,
    mut effort: String,
    max_steps: usize,
) -> io::Result<()> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut feed: Vec<Line<'static>> = build_welcome_lines(conn, ws, &router);
    let mut input = String::new();
    let mut cursor_pos: usize = 0;
    let mut history = load_history();
    let mut hist_idx: Option<usize> = None;
    let mut scroll_offset: u16 = 0;
    let mut auto_scroll = true;
    let mut total_session_tokens: usize = 0;

    let mut is_running = false;
    let mut needs_clear = false;
    let mut active_phase = String::new();
    let mut spinner_tick: usize = 0;
    let mut rx_run: Option<mpsc::Receiver<RunEvent>> = None;
    let mut queued_prompts: VecDeque<String> = VecDeque::new();
    let mut modal = ModalState::None;
    let mut last_tick = Instant::now();

    let spinner_frames = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

    let res: io::Result<()> = loop {
        // Drain des événements du run en arrière-plan
        if let Some(ref rx) = rx_run {
            let mut finished_now = false;
            while let Ok(ev) = rx.try_recv() {
                match ev {
                    RunEvent::Trace {
                        step_type,
                        tool_name,
                        payload,
                    } => {
                        match step_type.as_str() {
                            "thought" => {
                                let preview = truncate_one_line(&payload, 140);
                                if !preview.is_empty() {
                                    active_phase = "Réflexion…".to_string();
                                    feed.push(Line::from(Span::styled(
                                        format!("  💭 {}", preview),
                                        Style::default().fg(Color::DarkGray),
                                    )));
                                }
                            }
                            "tool_call" => {
                                let t = tool_name.as_deref().unwrap_or("tool");
                                active_phase = format!("Exécution : {}…", t);
                                let preview = truncate_one_line(&payload, 100);
                                feed.push(Line::from(vec![
                                    Span::styled(
                                        format!("  ⚙ {} ", t),
                                        Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD),
                                    ),
                                    Span::styled(preview, Style::default().fg(Color::DarkGray)),
                                ]));
                                if matches!(t, "edit_file" | "write_file" | "write_code") {
                                    push_diff_preview(&mut feed, t, &payload);
                                }
                            }
                            "tool_output" => {
                                let is_err = payload.contains("\"status\":\"error\"")
                                    || payload.contains("\"status\": \"error\"");
                                let preview = truncate_one_line(&payload, 120);
                                let color = if is_err { Color::Red } else { Color::Green };
                                feed.push(Line::from(vec![
                                    Span::styled("  ↳ ", Style::default().fg(color)),
                                    Span::styled(preview, Style::default().fg(Color::Gray)),
                                ]));
                            }
                            _ => {}
                        }
                        auto_scroll = true;
                    }
                    RunEvent::Finished {
                        answer,
                        tokens,
                        duration_ms,
                        steps,
                    } => {
                        total_session_tokens += tokens;
                        if let Ok(v) = serde_json::from_str::<serde_json::Value>(answer.trim()) {
                            if v["action"].as_str() == Some("architecture_review") {
                                let sum = v["summary"].as_str().unwrap_or(&answer).to_string();
                                let hash = v["invariants_hash"].as_str().unwrap_or("").to_string();
                                feed.push(Line::from(Span::styled(
                                    format!("  🏛️ Revue d'architecture prête ({} ms • {} tokens • {} étapes)", duration_ms, tokens, steps),
                                    Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD),
                                )));
                                modal = ModalState::ArchitectureReview { summary: sum, hash };
                                auto_scroll = true;
                                finished_now = true;
                                continue;
                            }
                        }
                        feed.push(Line::from(""));
                        feed.push(Line::from(Span::styled(
                            "  ━━━ Réponse ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━",
                            Style::default().fg(Color::Green).add_modifier(Modifier::BOLD),
                        )));
                        feed.extend(render_markdown_lines(&answer));
                        feed.push(Line::from(Span::styled(
                            format!("  [{} ms • {} tokens • {} étapes]", duration_ms, tokens, steps),
                            Style::default().fg(Color::DarkGray),
                        )));
                        feed.push(Line::from(""));
                        auto_scroll = true;
                        finished_now = true;
                    }
                    RunEvent::Failed(err) => {
                        feed.push(Line::from(Span::styled(
                            format!("  ✘ Erreur : {}", err),
                            Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
                        )));
                        feed.push(Line::from(""));
                        auto_scroll = true;
                        finished_now = true;
                    }
                }
            }
            if finished_now {
                is_running = false;
                needs_clear = true;
                active_phase.clear();
                rx_run = None;
                if let Some(next_p) = queued_prompts.pop_front() {
                    feed.push(Line::from(vec![
                        Span::styled("  ❯ ", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
                        Span::styled(next_p.clone(), Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
                    ]));
                    let (tx, rx) = mpsc::channel();
                    let prio = router.backends.first().map(|b| b.id.clone());
                    spawn_agent_run(ws.to_path_buf(), next_p, prio, effort.clone(), max_steps, tx);
                    rx_run = Some(rx);
                    is_running = true;
                    active_phase = "Démarrage…".to_string();
                }
            }
        }

        if last_tick.elapsed() >= Duration::from_millis(80) {
            spinner_tick = (spinner_tick + 1) % spinner_frames.len();
            last_tick = Instant::now();
        }
        if needs_clear {
            let _ = terminal.clear();
            needs_clear = false;
        }

        terminal.draw(|f| {
            let size = f.area();
            let autocomplete_matches: Vec<(&str, &str)> = if matches!(modal, ModalState::None)
                && input.starts_with('/')
                && !input.contains(' ')
            {
                SLASH_COMMANDS
                    .iter()
                    .copied()
                    .filter(|(c, _)| c.starts_with(&input))
                    .take(6)
                    .collect()
            } else {
                Vec::new()
            };

            let ac_height = if autocomplete_matches.is_empty() {
                0
            } else {
                autocomplete_matches.len() as u16 + 2
            };

            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Min(6),
                    Constraint::Length(ac_height),
                    Constraint::Length(3),
                    Constraint::Length(1),
                ])
                .split(size);

            // 1. Zone principale (flux logs + diffs + markdown)
            let feed_height = chunks[0].height;
            let view_w = chunks[0].width.max(1) as usize;
            let total_lines: u16 = feed
                .iter()
                .map(|l| {
                    let lw = l.width().max(1);
                    ((lw + view_w - 1) / view_w) as u16
                })
                .sum();
            let max_scroll = total_lines.saturating_sub(feed_height);
            if auto_scroll {
                scroll_offset = max_scroll;
            } else if scroll_offset > max_scroll {
                scroll_offset = max_scroll;
            }
            let feed_widget = Paragraph::new(feed.clone())
                .wrap(Wrap { trim: false })
                .scroll((scroll_offset, 0));
            f.render_widget(feed_widget, chunks[0]);

            // 2. Autocomplétion /
            if !autocomplete_matches.is_empty() {
                let ac_lines: Vec<Line> = autocomplete_matches
                    .iter()
                    .map(|(c, d)| {
                        Line::from(vec![
                            Span::styled(format!("  {:<10} ", c), Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
                            Span::styled(*d, Style::default().fg(Color::DarkGray)),
                        ])
                    })
                    .collect();
                let ac_box = Paragraph::new(ac_lines).block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(Color::DarkGray))
                        .title(" Commandes (Tab pour compléter) "),
                );
                f.render_widget(ac_box, chunks[1]);
            }

            // 3. Zone de saisie active en bas (bordures haut/bas style Claude Code)
            let prompt_prefix = if is_running { "❯ (file) " } else { "❯ " };
            let input_line = Line::from(vec![
                Span::styled(prompt_prefix, Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
                Span::raw(input.clone()),
            ]);
            let input_block = Paragraph::new(input_line).block(
                Block::default()
                    .borders(Borders::TOP | Borders::BOTTOM)
                    .border_style(Style::default().fg(Color::DarkGray)),
            );
            f.render_widget(input_block, chunks[2]);
            if matches!(modal, ModalState::None) {
                let x = chunks[2].x + (prompt_prefix.chars().count() + cursor_pos) as u16;
                let y = chunks[2].y + 1;
                if x < chunks[2].x + chunks[2].width {
                    f.set_cursor_position((x, y));
                }
            }

            // 4. Barre d'état tout en bas
            let providers = load_all_providers(conn);
            let worker = active_worker_label(conn, &router);
            let arch_badge = active_architect_label(conn, &providers)
                .map(|a| format!(" + Arch: {}", a))
                .unwrap_or_default();
            let run_indicator = if is_running {
                format!(" {} {} (Esc: stop)", spinner_frames[spinner_tick], active_phase)
            } else {
                format!(" • {} tok", total_session_tokens)
            };
            let status_line = Line::from(vec![
                Span::styled(format!(" {} ", mode_label(&current_mode)), Style::default().fg(Color::Green)),
                Span::styled("(Shift+Tab) ", Style::default().fg(Color::DarkGray)),
                Span::styled(format!("• {}{} ", worker, arch_badge), Style::default().fg(Color::Yellow)),
                Span::styled(format!("• Effort: {}", effort), Style::default().fg(Color::Cyan)),
                Span::styled(run_indicator, Style::default().fg(if is_running { Color::LightCyan } else { Color::DarkGray })),
            ]);
            f.render_widget(Paragraph::new(status_line), chunks[3]);

            // 5. Modales interactives (/models, /mode, /effort)
            match &modal {
                ModalState::None => {}
                ModalState::Models { idx, status } => {
                    let area = centered_rect(78, 65, size);
                    f.render_widget(Clear, area);
                    let active_w = router.backends.first().map(|b| b.id.clone()).unwrap_or_default();
                    let active_a = get_setting(conn, "active_architect_model").unwrap_or_default();
                    let mut lines = vec![
                        Line::from(Span::styled(
                            " Entrée: Worker • a: Architecte • t: Tester • n: Nouveau • e: Activer • x: Suppr. • Esc: Fermer",
                            Style::default().fg(Color::DarkGray),
                        )),
                        Line::from(""),
                    ];
                    for (i, p) in providers.iter().enumerate() {
                        let ptr = if i == *idx { "❯" } else { " " };
                        let on_off = if p.is_enabled { "ON " } else { "OFF" };
                        let mut tags = Vec::new();
                        if p.id == active_w {
                            tags.push("Worker");
                        }
                        if !active_a.is_empty() && (p.id == active_a || p.name == active_a || p.model == active_a) {
                            tags.push("Architecte");
                        }
                        let tag_s = if tags.is_empty() {
                            String::new()
                        } else {
                            format!(" [{}]", tags.join(" + "))
                        };
                        let style = if i == *idx {
                            Style::default().fg(Color::LightCyan).add_modifier(Modifier::BOLD)
                        } else {
                            Style::default().fg(Color::White)
                        };
                        lines.push(Line::from(Span::styled(
                            format!(" {} [{}] {} ({}){} • {}", ptr, on_off, p.name, p.model, tag_s, p.base_url),
                            style,
                        )));
                    }
                    if let Some(st) = status {
                        lines.push(Line::from(""));
                        lines.push(Line::from(Span::styled(format!(" {}", st), Style::default().fg(Color::Yellow))));
                    }
                    let popup = Paragraph::new(lines)
                        .block(Block::default().borders(Borders::ALL).title(" Modèles configurés "))
                        .wrap(Wrap { trim: false });
                    f.render_widget(popup, area);
                }
                ModalState::AddModel { step, name, p_type_idx, url, model, api_key } => {
                    let area = centered_rect(68, 50, size);
                    f.render_widget(Clear, area);
                    let types = ["ollama", "openai"];
                    let masked_key: String = "*".repeat(api_key.chars().count());
                    let fields = [
                        ("Nom d'affichage", name.as_str()),
                        ("Type (←/→)", types[*p_type_idx]),
                        ("Base URL", url.as_str()),
                        ("Modèle ID", model.as_str()),
                        ("Clé API (optionnelle)", masked_key.as_str()),
                    ];
                    let mut lines = vec![
                        Line::from(Span::styled(
                            " Entrée: Suivant / Valider • ←/→: Changer type • Esc: Annuler",
                            Style::default().fg(Color::DarkGray),
                        )),
                        Line::from(""),
                    ];
                    for (i, (lbl, val)) in fields.iter().enumerate() {
                        let ptr = if i == *step { "❯" } else { " " };
                        let st = if i == *step {
                            Style::default().fg(Color::LightCyan).add_modifier(Modifier::BOLD)
                        } else {
                            Style::default().fg(Color::Gray)
                        };
                        lines.push(Line::from(Span::styled(format!(" {} {:<22}: {}", ptr, lbl, val), st)));
                    }
                    let popup = Paragraph::new(lines)
                        .block(Block::default().borders(Borders::ALL).title(" + Ajouter un modèle "))
                        .wrap(Wrap { trim: false });
                    f.render_widget(popup, area);
                }
                ModalState::Mode { idx } => {
                    let area = centered_rect(58, 32, size);
                    f.render_widget(Clear, area);
                    let opts = [
                        "Mode 1 : Normal (outils libres)",
                        "Mode 2 : Shadow Worktree & Invariants",
                        "Mode 3 : Architecture (specs & lecture seule)",
                    ];
                    let mut lines = vec![Line::from("")];
                    for (i, o) in opts.iter().enumerate() {
                        let ptr = if i == *idx { "❯" } else { " " };
                        let st = if i == *idx {
                            Style::default().fg(Color::LightCyan).add_modifier(Modifier::BOLD)
                        } else {
                            Style::default().fg(Color::White)
                        };
                        lines.push(Line::from(Span::styled(format!(" {} {}", ptr, o), st)));
                    }
                    let popup = Paragraph::new(lines)
                        .block(Block::default().borders(Borders::ALL).title(" Mode de gouvernance (↑/↓ Entrée) "));
                    f.render_widget(popup, area);
                }
                ModalState::Effort { idx } => {
                    let area = centered_rect(42, 30, size);
                    f.render_widget(Clear, area);
                    let opts = ["off", "low", "medium", "high"];
                    let mut lines = vec![Line::from("")];
                    for (i, o) in opts.iter().enumerate() {
                        let ptr = if i == *idx { "❯" } else { " " };
                        let st = if i == *idx {
                            Style::default().fg(Color::LightCyan).add_modifier(Modifier::BOLD)
                        } else {
                            Style::default().fg(Color::White)
                        };
                        lines.push(Line::from(Span::styled(format!(" {} {}", ptr, o), st)));
                    }
                    let popup = Paragraph::new(lines)
                        .block(Block::default().borders(Borders::ALL).title(" Effort (↑/↓ Entrée) "));
                    f.render_widget(popup, area);
                }
                ModalState::ArchitectureReview { summary, hash } => {
                    let area = centered_rect(82, 72, size);
                    f.render_widget(Clear, area);
                    let mut lines = vec![
                        Line::from(Span::styled(
                            " Entrée: Sceller & passer en Mode 2 (exécuter) • Esc: Rester en Mode 3",
                            Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD),
                        )),
                        Line::from(Span::styled(
                            format!(" Hash invariants : {}", if hash.is_empty() { "-" } else { hash }),
                            Style::default().fg(Color::DarkGray),
                        )),
                        Line::from(""),
                    ];
                    lines.extend(render_markdown_lines(summary));
                    let popup = Paragraph::new(lines)
                        .block(Block::default().borders(Borders::ALL).title(" 🏛️ Revue d'Architecture (Confirmation requise) "))
                        .wrap(Wrap { trim: false });
                    f.render_widget(popup, area);
                }
            }
        })?;

        if event::poll(Duration::from_millis(60))? {
            match event::read()? {
                Event::Mouse(me) => match me.kind {
                    MouseEventKind::ScrollUp => {
                        auto_scroll = false;
                        scroll_offset = scroll_offset.saturating_sub(3);
                    }
                    MouseEventKind::ScrollDown => {
                        scroll_offset = scroll_offset.saturating_add(3);
                    }
                    _ => {}
                },
                Event::Key(KeyEvent {
                    code,
                    modifiers,
                    kind,
                    ..
                }) if kind != KeyEventKind::Release => {
                    // Gestion des modales en priorité
                    if !matches!(modal, ModalState::None) {
                        match &mut modal {
                            ModalState::Models { idx, status } => {
                                let providers = load_all_providers(conn);
                                match code {
                                    KeyCode::Esc => modal = ModalState::None,
                                    KeyCode::Up if !providers.is_empty() => {
                                        *idx = if *idx == 0 { providers.len() - 1 } else { *idx - 1 };
                                    }
                                    KeyCode::Down if !providers.is_empty() => {
                                        *idx = (*idx + 1) % providers.len();
                                    }
                                    KeyCode::Enter if !providers.is_empty() => {
                                        let p = &providers[*idx];
                                        let _ = conn.execute("UPDATE model_providers SET is_enabled = 1 WHERE id = ?1", [&p.id]);
                                        set_setting(conn, "active_worker_model", &p.id);
                                        sync_dual_head_pair(conn, Some(&p.model), None, None);
                                        router = LLMRouter::from_db(conn);
                                        prioritize_model(&mut router, &p.id);
                                        feed.push(Line::from(Span::styled(
                                            format!("  ✔ Worker actif : {} ({})", p.name, p.model),
                                            Style::default().fg(Color::Green),
                                        )));
                                        modal = ModalState::None;
                                    }
                                    KeyCode::Char('a') | KeyCode::Char('A') if !providers.is_empty() => {
                                        let p = &providers[*idx];
                                        let _ = conn.execute("UPDATE model_providers SET is_enabled = 1 WHERE id = ?1", [&p.id]);
                                        set_setting(conn, "active_architect_model", &p.id);
                                        let wm = router.backends.first().map(|b| b.model.clone());
                                        sync_dual_head_pair(conn, wm.as_deref(), Some(&p.model), Some(true));
                                        router = LLMRouter::from_db(conn);
                                        feed.push(Line::from(Span::styled(
                                            format!("  ✔ Architecte bi-céphale : {} ({})", p.name, p.model),
                                            Style::default().fg(Color::Cyan),
                                        )));
                                        modal = ModalState::None;
                                    }
                                    KeyCode::Char('t') | KeyCode::Char('T') if !providers.is_empty() => {
                                        let p = &providers[*idx];
                                        let client = LLMClient::new(&p.provider_type, &p.base_url, &p.model, p.api_key.clone());
                                        *status = Some(match client.ping() {
                                            Ok(ms) => format!("✔ {} OK ({} ms)", p.name, ms),
                                            Err(e) => format!("✘ {} : {}", p.name, e),
                                        });
                                    }
                                    KeyCode::Char('e') | KeyCode::Char('E') if !providers.is_empty() => {
                                        let p = &providers[*idx];
                                        let next = if p.is_enabled { 0 } else { 1 };
                                        let _ = conn.execute("UPDATE model_providers SET is_enabled = ?1 WHERE id = ?2", params![next, p.id]);
                                        router = LLMRouter::from_db(conn);
                                    }
                                    KeyCode::Char('x') | KeyCode::Char('X') if !providers.is_empty() => {
                                        let p = &providers[*idx];
                                        let _ = conn.execute("DELETE FROM model_providers WHERE id = ?1", [&p.id]);
                                        router = LLMRouter::from_db(conn);
                                        if *idx > 0 && *idx >= providers.len().saturating_sub(1) {
                                            *idx -= 1;
                                        }
                                    }
                                    KeyCode::Char('n') | KeyCode::Char('N') => {
                                        modal = ModalState::AddModel {
                                            step: 0,
                                            name: String::new(),
                                            p_type_idx: 0,
                                            url: "http://127.0.0.1:11434".to_string(),
                                            model: String::new(),
                                            api_key: String::new(),
                                        };
                                    }
                                    _ => {}
                                }
                            }
                            ModalState::AddModel { step, name, p_type_idx, url, model, api_key } => {
                                match code {
                                    KeyCode::Esc => modal = ModalState::Models { idx: 0, status: None },
                                    KeyCode::Left | KeyCode::Right if *step == 1 => {
                                        *p_type_idx = 1 - *p_type_idx;
                                        *url = if *p_type_idx == 0 {
                                            "http://127.0.0.1:11434".to_string()
                                        } else {
                                            "http://127.0.0.1:1234".to_string()
                                        };
                                    }
                                    KeyCode::Enter => {
                                        if *step < 4 {
                                            *step += 1;
                                        } else {
                                            let p_type = if *p_type_idx == 0 { "ollama" } else { "openai" };
                                            let clean_url = normalize_base_url(url);
                                            let p_id = format!("provider_{}", &uuid::Uuid::new_v4().to_string().replace('-', "")[..8]);
                                            let stored_key: Option<String> = if api_key.trim().is_empty() {
                                                None
                                            } else {
                                                let vd = chromatix_vault::resolve_vaults_dir();
                                                if let Ok(v) = chromatix_vault::TenantVault::from_env(&vd) {
                                                    if v.set("default", &format!("model_key:{}", p_id), api_key.trim()).is_ok() {
                                                        Some("__vault__".to_string())
                                                    } else {
                                                        Some(api_key.trim().to_string())
                                                    }
                                                } else {
                                                    Some(api_key.trim().to_string())
                                                }
                                            };
                                            let final_name = if name.trim().is_empty() { "Modèle CLI" } else { name.trim() };
                                            let final_model = if model.trim().is_empty() { "default" } else { model.trim() };
                                            let _ = conn.execute(
                                                "INSERT INTO model_providers (id, name, provider_type, base_url, model, api_key, is_enabled, priority, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, 0, CURRENT_TIMESTAMP)",
                                                params![p_id, final_name, p_type, clean_url, final_model, stored_key],
                                            );
                                            router = LLMRouter::from_db(conn);
                                            modal = ModalState::Models {
                                                idx: 0,
                                                status: Some(format!("✔ Modèle '{}' ajouté", final_name)),
                                            };
                                        }
                                    }
                                    KeyCode::Backspace => {
                                        match *step {
                                            0 => { name.pop(); }
                                            2 => { url.pop(); }
                                            3 => { model.pop(); }
                                            4 => { api_key.pop(); }
                                            _ => {}
                                        }
                                    }
                                    KeyCode::Char(c) if !modifiers.contains(KeyModifiers::CONTROL) => {
                                        match *step {
                                            0 => name.push(c),
                                            2 => url.push(c),
                                            3 => model.push(c),
                                            4 => api_key.push(c),
                                            _ => {}
                                        }
                                    }
                                    _ => {}
                                }
                            }
                            ModalState::Mode { idx } => match code {
                                KeyCode::Esc => modal = ModalState::None,
                                KeyCode::Up => *idx = if *idx == 0 { 2 } else { *idx - 1 },
                                KeyCode::Down => *idx = (*idx + 1) % 3,
                                KeyCode::Enter => {
                                    current_mode = parse_mode((*idx + 1) as u8);
                                    let _ = policy_mgr.set_mode(current_mode.clone());
                                    feed.push(Line::from(Span::styled(
                                        format!("  ✔ Gouvernance : {}", mode_label(&current_mode)),
                                        Style::default().fg(Color::Green),
                                    )));
                                    modal = ModalState::None;
                                }
                                _ => {}
                            },
                            ModalState::Effort { idx } => match code {
                                KeyCode::Esc => modal = ModalState::None,
                                KeyCode::Up => *idx = if *idx == 0 { 3 } else { *idx - 1 },
                                KeyCode::Down => *idx = (*idx + 1) % 4,
                                KeyCode::Enter => {
                                    effort = ["off", "low", "medium", "high"][*idx].to_string();
                                    feed.push(Line::from(Span::styled(
                                        format!("  ✔ Effort : {}", effort),
                                        Style::default().fg(Color::Green),
                                    )));
                                    modal = ModalState::None;
                                }
                                _ => {}
                            },
                            ModalState::ArchitectureReview { .. } => match code {
                                KeyCode::Esc => modal = ModalState::None,
                                KeyCode::Enter => {
                                    let mut sealed_ok = false;
                                    if let Ok(policy) = policy_mgr.load_or_init(None) {
                                        let inv_path = ws.join(&policy.invariants_file);
                                        if let Ok(raw_inv) = std::fs::read_to_string(&inv_path) {
                                            if let Ok(inv_file) = serde_json::from_str::<InvariantsFile>(&raw_inv) {
                                                if let Ok(h) = seal_invariants(ws, &policy.invariants_file, &policy.lock_file, &inv_file) {
                                                    current_mode = GovernanceMode::Constrained;
                                                    let _ = policy_mgr.set_mode(current_mode.clone());
                                                    feed.push(Line::from(Span::styled(
                                                        format!("  🔒 Architecture scellée ({}) → passage en Mode 2 Shadow", &h[..h.len().min(12)]),
                                                        Style::default().fg(Color::Green).add_modifier(Modifier::BOLD),
                                                    )));
                                                    sealed_ok = true;
                                                }
                                            }
                                        }
                                    }
                                    if !sealed_ok {
                                        current_mode = GovernanceMode::Constrained;
                                        let _ = policy_mgr.set_mode(current_mode.clone());
                                        feed.push(Line::from(Span::styled(
                                            "  ✔ Passage en Mode 2 Shadow",
                                            Style::default().fg(Color::Green),
                                        )));
                                    }
                                    modal = ModalState::None;
                                    if !ws.join(".git").exists() {
                                        let _ = std::process::Command::new("git")
                                            .args(["init"])
                                            .current_dir(ws)
                                            .output();
                                    }
                                    let next_p = "L'architecture est validée et scellée. Exécute maintenant la feuille de route `.ide/ARCHITECTURE_ROADMAP.md` étape par étape en Mode 2 jusqu'à la fusion finale.".to_string();
                                    let (tx, rx) = mpsc::channel();
                                    let prio = router.backends.first().map(|b| b.id.clone());
                                    spawn_agent_run(ws.to_path_buf(), next_p, prio, effort.clone(), max_steps, tx);
                                    rx_run = Some(rx);
                                    is_running = true;
                                    active_phase = "Exécution Mode 2…".to_string();
                                }
                                _ => {}
                            },
                            ModalState::None => {}
                        }
                        continue;
                    }

                    // Raccourcis globaux + saisie active
                    match (code, modifiers) {
                        (KeyCode::Char('c'), m) if m.contains(KeyModifiers::CONTROL) => {
                            if is_running {
                                ReActEngine::request_cancel();
                                feed.push(Line::from(Span::styled(
                                    "  ⏹ Annulation demandée…",
                                    Style::default().fg(Color::Yellow),
                                )));
                            } else {
                                break Ok(());
                            }
                        }
                        (KeyCode::Esc, _) => {
                            if is_running {
                                ReActEngine::request_cancel();
                                feed.push(Line::from(Span::styled(
                                    "  ⏹ Annulation demandée…",
                                    Style::default().fg(Color::Yellow),
                                )));
                            }
                        }
                        (KeyCode::BackTab, _) => {
                            current_mode = match current_mode {
                                GovernanceMode::Normal => GovernanceMode::Constrained,
                                GovernanceMode::Constrained => GovernanceMode::Architecture,
                                GovernanceMode::Architecture => GovernanceMode::Normal,
                            };
                            let _ = policy_mgr.set_mode(current_mode.clone());
                        }
                        (KeyCode::PageUp, _) => {
                            auto_scroll = false;
                            scroll_offset = scroll_offset.saturating_sub(8);
                        }
                        (KeyCode::PageDown, _) => {
                            scroll_offset = scroll_offset.saturating_add(8);
                        }
                        (KeyCode::Tab, _) => {
                            if input.starts_with('/') && !input.contains(' ') {
                                if let Some((c, _)) = SLASH_COMMANDS.iter().find(|(c, _)| c.starts_with(&input)) {
                                    input = c.to_string();
                                    cursor_pos = input.chars().count();
                                }
                            }
                        }
                        (KeyCode::Enter, _) => {
                            let trimmed = input.trim().to_string();
                            input.clear();
                            cursor_pos = 0;
                            hist_idx = None;
                            if trimmed.is_empty() {
                                continue;
                            }
                            if trimmed.starts_with('/') {
                                let mut parts = trimmed.splitn(2, char::is_whitespace);
                                let cmd = parts.next().unwrap_or("");
                                let arg = parts.next().unwrap_or("").trim();
                                match cmd {
                                    "/exit" | "/quit" => break Ok(()),
                                    "/clear" => {
                                        feed = build_welcome_lines(conn, ws, &router);
                                        auto_scroll = true;
                                    }
                                    "/help" => {
                                        for (c, d) in SLASH_COMMANDS {
                                            feed.push(Line::from(vec![
                                                Span::styled(format!("  {:<10} ", c), Style::default().fg(Color::Cyan)),
                                                Span::raw(*d),
                                            ]));
                                        }
                                        auto_scroll = true;
                                    }
                                    "/models" | "/model" => {
                                        if arg.is_empty() {
                                            modal = ModalState::Models { idx: 0, status: None };
                                        } else if prioritize_model(&mut router, arg) {
                                            feed.push(Line::from(Span::styled(
                                                format!("  ✔ Worker actif : {}", active_worker_label(conn, &router)),
                                                Style::default().fg(Color::Green),
                                            )));
                                        } else {
                                            feed.push(Line::from(Span::styled(
                                                format!("  ✘ Modèle '{}' introuvable.", arg),
                                                Style::default().fg(Color::Red),
                                            )));
                                        }
                                    }
                                    "/mode" => {
                                        let init = match current_mode {
                                            GovernanceMode::Normal => 0,
                                            GovernanceMode::Constrained => 1,
                                            GovernanceMode::Architecture => 2,
                                        };
                                        modal = ModalState::Mode { idx: init };
                                    }
                                    "/effort" => {
                                        let init = ["off", "low", "medium", "high"]
                                            .iter()
                                            .position(|e| *e == effort)
                                            .unwrap_or(2);
                                        modal = ModalState::Effort { idx: init };
                                    }
                                    "/init" => {
                                        let target = ws.join("EARNEST.md");
                                        if target.exists() {
                                            feed.push(Line::from(Span::styled(
                                                "  ℹ EARNEST.md existe déjà dans ce dossier.",
                                                Style::default().fg(Color::Yellow),
                                            )));
                                        } else {
                                            let tmpl = "# EARNEST.md\n\nInstructions persistantes du projet pour Earnest CLI & IDE.\n\n- Commandes de build / test :\n- Conventions :\n";
                                            let _ = std::fs::write(&target, tmpl);
                                            feed.push(Line::from(Span::styled(
                                                "  ✔ EARNEST.md créé dans le dossier projet.",
                                                Style::default().fg(Color::Green),
                                            )));
                                        }
                                    }
                                    "/status" => {
                                        let providers = load_all_providers(conn);
                                        feed.push(Line::from(format!("  Workspace : {}", ws.display())));
                                        feed.push(Line::from(format!("  Worker    : {}", active_worker_label(conn, &router))));
                                        feed.push(Line::from(format!(
                                            "  Architecte: {}",
                                            active_architect_label(conn, &providers).unwrap_or_else(|| "off".into())
                                        )));
                                        feed.push(Line::from(format!("  Mode      : {} • Effort: {}", mode_label(&current_mode), effort)));
                                        feed.push(Line::from(format!("  Tokens    : {}", total_session_tokens)));
                                        auto_scroll = true;
                                    }
                                    other => {
                                        feed.push(Line::from(Span::styled(
                                            format!("  Commande inconnue '{}'. Tape /help.", other),
                                            Style::default().fg(Color::Yellow),
                                        )));
                                    }
                                }
                                continue;
                            }

                            history.push(trimmed.clone());
                            append_history(&trimmed);
                            if is_running {
                                queued_prompts.push_back(trimmed.clone());
                                feed.push(Line::from(Span::styled(
                                    format!("  ⏳ En file d'attente : {}", trimmed),
                                    Style::default().fg(Color::Yellow),
                                )));
                                auto_scroll = true;
                            } else {
                                feed.push(Line::from(vec![
                                    Span::styled("  ❯ ", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
                                    Span::styled(trimmed.clone(), Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
                                ]));
                                auto_scroll = true;
                                let (tx, rx) = mpsc::channel();
                                let prio = router.backends.first().map(|b| b.id.clone());
                                spawn_agent_run(
                                    ws.to_path_buf(),
                                    trimmed,
                                    prio,
                                    effort.clone(),
                                    max_steps,
                                    tx,
                                );
                                rx_run = Some(rx);
                                is_running = true;
                                active_phase = "Démarrage…".to_string();
                            }
                        }
                        (KeyCode::Backspace, _) => {
                            if cursor_pos > 0 {
                                let b = input.char_indices().nth(cursor_pos - 1).map(|(i, _)| i).unwrap_or(0);
                                let e = input.char_indices().nth(cursor_pos).map(|(i, _)| i).unwrap_or(input.len());
                                input.replace_range(b..e, "");
                                cursor_pos -= 1;
                            }
                        }
                        (KeyCode::Left, _) => {
                            if cursor_pos > 0 {
                                cursor_pos -= 1;
                            }
                        }
                        (KeyCode::Right, _) => {
                            if cursor_pos < input.chars().count() {
                                cursor_pos += 1;
                            }
                        }
                        (KeyCode::Home, _) => cursor_pos = 0,
                        (KeyCode::End, _) => cursor_pos = input.chars().count(),
                        (KeyCode::Up, _) => {
                            if !history.is_empty() {
                                let next = match hist_idx {
                                    None => history.len().saturating_sub(1),
                                    Some(i) => i.saturating_sub(1),
                                };
                                hist_idx = Some(next);
                                input = history[next].clone();
                                cursor_pos = input.chars().count();
                            }
                        }
                        (KeyCode::Down, _) => {
                            if let Some(i) = hist_idx {
                                if i + 1 < history.len() {
                                    hist_idx = Some(i + 1);
                                    input = history[i + 1].clone();
                                } else {
                                    hist_idx = None;
                                    input.clear();
                                }
                                cursor_pos = input.chars().count();
                            }
                        }
                        (KeyCode::Char(c), m) if !m.contains(KeyModifiers::CONTROL) => {
                            let b = input.char_indices().nth(cursor_pos).map(|(i, _)| i).unwrap_or(input.len());
                            input.insert(b, c);
                            cursor_pos += 1;
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    };

    let _ = disable_raw_mode();
    let _ = execute!(terminal.backend_mut(), LeaveAlternateScreen, DisableMouseCapture);
    let _ = terminal.show_cursor();
    res
}

fn main() {
    let cli = Cli::parse();
    let ws = PathBuf::from(&cli.workspace)
        .canonicalize()
        .unwrap_or_else(|_| PathBuf::from(&cli.workspace));

    let conn = match get_connection(None) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("\x1b[31mErreur ouverture base Earnest :\x1b[0m {}", e);
            std::process::exit(1);
        }
    };

    let policy_mgr = PolicyManager::new(&ws);
    let current_mode = if let Some(m) = cli.mode {
        let mode = parse_mode(m);
        let _ = policy_mgr.set_mode(mode.clone());
        mode
    } else {
        policy_mgr
            .load_or_init(None)
            .map(|p| p.mode)
            .unwrap_or(GovernanceMode::Normal)
    };

    let mut router = LLMRouter::from_db(&conn);
    if let Some(ref m) = cli.model {
        if !prioritize_model(&mut router, m) {
            eprintln!("\x1b[33mAvertissement :\x1b[0m modèle '{}' introuvable.", m);
        }
    } else if let Some(saved_w) = get_setting(&conn, "active_worker_model") {
        prioritize_model(&mut router, &saved_w);
    }
    if let Some(ref arch) = cli.arch {
        let worker_m = router.backends.first().map(|b| b.model.clone());
        set_setting(&conn, "active_architect_model", arch);
        sync_dual_head_pair(&conn, worker_m.as_deref(), Some(arch), Some(true));
    }

    let one_shot = cli
        .prompt
        .clone()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            let joined = cli.positional_prompt.join(" ");
            if joined.trim().is_empty() { None } else { Some(joined) }
        });

    if let Some(prompt) = one_shot {
        ReActEngine::set_think_effort(&cli.effort);
        let ws_str = ws.to_string_lossy().to_string();
        let mut engine = ReActEngine::new(&conn, &router, &ws_str).with_workspace(&ws);
        engine.max_steps = cli.max_steps;
        let effective_prompt = if let Some((md_name, md_body)) = load_project_md(&ws) {
            format!("[Instructions projet ({})]\n{}\n\n[Demande]\n{}", md_name, md_body, prompt)
        } else {
            prompt
        };
        match engine.run_with_callback(&effective_prompt, |_id, _s, st, tn, pay, _b| match st {
            "thought" => println!("\x1b[2m  💭 {}\x1b[0m", truncate_one_line(pay, 160)),
            "tool_call" => println!("  \x1b[36m⚙ {}\x1b[0m \x1b[2m{}\x1b[0m", tn.unwrap_or("tool"), truncate_one_line(pay, 110)),
            "tool_output" => println!("  \x1b[32m↳\x1b[0m \x1b[2m{}\x1b[0m", truncate_one_line(pay, 130)),
            _ => {}
        }) {
            Ok(res) => println!("\n{}\n\n[{} ms • {} tokens • {} étapes]", res.answer, res.duration_ms, res.total_tokens, res.steps_count),
            Err(e) => {
                eprintln!("\x1b[31mErreur :\x1b[0m {}", e);
                std::process::exit(1);
            }
        }
        return;
    }

    if !ensure_workspace_trusted(&ws) {
        return;
    }

    if let Err(e) = run_tui(&conn, &ws, router, &policy_mgr, current_mode, cli.effort, cli.max_steps) {
        eprintln!("Erreur TUI : {}", e);
        std::process::exit(1);
    }
}
