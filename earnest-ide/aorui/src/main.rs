//! Earnest IDE sur AORUI (GPU natif wgpu + taffy, zéro WebView2).
//! Reproduction fidèle du cockpit Earnest IDE :
//! Topbar + Activity Bar + Explorateur (TreeView sans bordures) + CodeEditor + Console Tabs + Pair Programmer + StatusBar.

use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde_json::Value;
use ui_core::UiEvent;
use ui_layout::{length, AlignItems, FlexDirection, JustifyContent, NodeId, Rect, Size, Style};
use ui_runner::{run, AppConfig, UiApplication, Viewport};
use ui_widgets::{ButtonVariant, IconKind, ListItemBadge, Theme, WidgetId, WidgetTree};

const CORE_HOST: &str = "127.0.0.1";
const CORE_PORT: u16 = 3001;

fn srgb_chan(c: u8) -> f32 {
    let v = (c as f32) / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn srgb(r: u8, g: u8, b: u8, a: f32) -> [f32; 4] {
    [srgb_chan(r), srgb_chan(g), srgb_chan(b), a]
}

#[derive(Clone, Debug)]
struct ProjectSummary {
    name: String,
    root_path: String,
    stack: String,
    git_branch: String,
}

#[derive(Clone, Debug)]
struct FileEntry {
    name: String,
    path: String,
    is_dir: bool,
}

#[derive(Clone, Debug)]
struct ModelSummary {
    name: String,
    model: String,
    enabled: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LeftMode {
    Explorer,
    Projects,
}

struct EarnestAoruiApp {
    status_line: String,
    projects: Vec<ProjectSummary>,
    selected_project_idx: usize,
    left_mode: LeftMode,
    show_left_pane: bool,
    show_right_pane: bool,
    show_console: bool,
    console_tab: usize,
    current_dir: String,
    files: Vec<FileEntry>,
    selected_file_path: String,
    opened_file_path: String,
    opened_file_content: String,
    opened_file_lang: String,
    models: Vec<ModelSummary>,
    prompt_text: String,
    prompt_cursor: usize,
    selected_model_idx: usize,
    ai_messages: Arc<Mutex<Vec<String>>>,
    logs: Arc<Mutex<Vec<String>>>,
    left_scroll: [f32; 2],
}

impl EarnestAoruiApp {
    fn new() -> Self {
        let mut app = Self {
            status_line: "Connexion au noyau earnest-ide-core...".to_string(),
            projects: Vec::new(),
            selected_project_idx: 0,
            left_mode: LeftMode::Explorer,
            show_left_pane: true,
            show_right_pane: true,
            show_console: true,
            console_tab: 0,
            current_dir: String::new(),
            files: Vec::new(),
            selected_file_path: String::new(),
            opened_file_path: String::new(),
            opened_file_content: String::new(),
            opened_file_lang: "text".to_string(),
            models: Vec::new(),
            prompt_text: String::new(),
            prompt_cursor: 0,
            selected_model_idx: 0,
            ai_messages: Arc::new(Mutex::new(vec![
                "Welcome to Earnest IDE Pro.".to_string(),
                "Code Editor, Git Control, et Copilote IA prets.".to_string(),
            ])),
            logs: Arc::new(Mutex::new(vec![
                "[AORUI] Moteur GPU initialise sur 127.0.0.1:3001".to_string(),
            ])),
            left_scroll: [0.0, 0.0],
        };
        app.refresh_from_core();
        app
    }

    fn push_log(&self, line: String) {
        if let Ok(mut g) = self.logs.lock() {
            g.push(line);
            if g.len() > 80 {
                let drain = g.len() - 80;
                g.drain(0..drain);
            }
        }
    }

    fn http_client() -> Option<reqwest::blocking::Client> {
        reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_millis(400))
            .timeout(Duration::from_secs(3))
            .build()
            .ok()
    }

    fn refresh_from_core(&mut self) {
        let base = format!("http://{}:{}", CORE_HOST, CORE_PORT);
        let Some(client) = Self::http_client() else {
            self.status_line = "Client HTTP indisponible".to_string();
            return;
        };

        match client.get(format!("{base}/api/ide/projects")).send() {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(arr) = resp.json::<Vec<Value>>() {
                    self.projects = arr
                        .into_iter()
                        .map(|v| ProjectSummary {
                            name: v["name"].as_str().unwrap_or("Projet").to_string(),
                            root_path: v["root_path"].as_str().unwrap_or(".").to_string(),
                            stack: v["meta"]["stack"].as_str().unwrap_or("Other").to_string(),
                            git_branch: v["meta"]["git_branch"].as_str().unwrap_or("").to_string(),
                        })
                        .collect();
                }
            }
            Ok(r) => {
                self.status_line = format!("Noyau HTTP {}", r.status());
                return;
            }
            Err(e) => {
                self.status_line = format!("Noyau hors ligne: {e}");
                return;
            }
        }

        if let Ok(resp) = client.get(format!("{base}/api/ide/models")).send() {
            if let Ok(val) = resp.json::<Value>() {
                let arr = val
                    .as_array()
                    .or_else(|| val["models"].as_array())
                    .or_else(|| val["providers"].as_array())
                    .cloned()
                    .unwrap_or_default();
                self.models = arr
                    .into_iter()
                    .map(|m| ModelSummary {
                        name: m["name"].as_str().unwrap_or("Provider").to_string(),
                        model: m["model"].as_str().unwrap_or("").to_string(),
                        enabled: m["is_enabled"].as_bool().unwrap_or(true),
                    })
                    .collect();
            }
        }

        if self.selected_project_idx >= self.projects.len() {
            self.selected_project_idx = 0;
        }
        if let Some(p) = self.projects.get(self.selected_project_idx) {
            self.current_dir = p.root_path.clone();
        }
        self.load_tree_dir();
        self.status_line = format!(
            "Connecte ({}:{}) | {} projet(s) | {} modele(s)",
            CORE_HOST,
            CORE_PORT,
            self.projects.len(),
            self.models.len()
        );
    }

    fn load_tree_dir(&mut self) {
        let dir = if self.current_dir.is_empty() {
            let Some(p) = self.projects.get(self.selected_project_idx) else {
                self.files.clear();
                return;
            };
            p.root_path.clone()
        } else {
            self.current_dir.clone()
        };
        let Some(client) = Self::http_client() else { return };
        let url = format!("http://{}:{}/api/ide/tree", CORE_HOST, CORE_PORT);
        if let Ok(resp) = client.get(url).query(&[("root", &dir)]).send() {
            if let Ok(val) = resp.json::<Value>() {
                let mut entries: Vec<FileEntry> = val["entries"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|e| FileEntry {
                        name: e["name"].as_str().unwrap_or("").to_string(),
                        path: e["path"].as_str().unwrap_or("").to_string(),
                        is_dir: e["is_dir"].as_bool().unwrap_or(false),
                    })
                    .collect();
                entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(a.name.cmp(&b.name)));
                self.files = entries;
                self.left_scroll = [0.0, 0.0];
            }
        }
    }

    fn open_file(&mut self, path: &str) {
        let Some(client) = Self::http_client() else { return };
        let url = format!("http://{}:{}/api/ide/file", CORE_HOST, CORE_PORT);
        if let Ok(resp) = client.get(url).query(&[("path", path)]).send() {
            if let Ok(val) = resp.json::<Value>() {
                if let Some(content) = val["content"].as_str() {
                    self.selected_file_path = path.to_string();
                    self.opened_file_path = path.to_string();
                    self.opened_file_content = content.chars().take(24_000).collect();
                    self.opened_file_lang = detect_language(path).to_string();
                    let line_count = self.opened_file_content.lines().count();
                    self.push_log(format!("[IDE] Ouvert: {path} ({line_count} lignes)"));
                    self.status_line = format!("{path}  ({line_count} lignes)");
                }
            }
        }
    }

    fn save_current_file(&mut self) {
        if self.opened_file_path.is_empty() {
            self.status_line = "Aucun fichier ouvert a sauvegarder".to_string();
            return;
        }
        let Some(client) = Self::http_client() else { return };
        let url = format!("http://{}:{}/api/ide/save_file", CORE_HOST, CORE_PORT);
        let body = serde_json::json!({
            "path": self.opened_file_path,
            "content": self.opened_file_content,
        });
        match client.post(url).json(&body).send() {
            Ok(r) if r.status().is_success() => {
                self.push_log(format!("[Save] Sauvegarde: {}", self.opened_file_path));
                self.status_line = format!("Sauvegarde: {}", self.opened_file_path);
            }
            Ok(r) => {
                self.push_log(format!("[Save] Erreur HTTP {}", r.status()));
            }
            Err(e) => {
                self.push_log(format!("[Save] Erreur: {e}"));
            }
        }
    }

    fn fetch_console_tab(&mut self, tab: usize) {
        self.console_tab = tab;
        let Some(client) = Self::http_client() else { return };
        let base = format!("http://{}:{}", CORE_HOST, CORE_PORT);
        if tab == 2 {
            let root = self
                .projects
                .get(self.selected_project_idx)
                .map(|p| p.root_path.as_str())
                .unwrap_or(".");
            if let Ok(r) = client
                .get(format!("{base}/api/ide/diagnostics"))
                .query(&[("root", root)])
                .send()
            {
                if let Ok(v) = r.json::<Value>() {
                    self.push_log(format!("[Linter] {}", truncate_end(&v.to_string(), 110)));
                }
            }
        } else if tab == 3 {
            if let Ok(r) = client.get(format!("{base}/api/ide/logs")).send() {
                if let Ok(v) = r.json::<Value>() {
                    if let Some(arr) = v["logs"].as_array().or_else(|| v.as_array()) {
                        for item in arr.iter().rev().take(4).rev() {
                            if let Some(s) = item.as_str() {
                                self.push_log(s.to_string());
                            }
                        }
                    }
                }
            }
        }
    }

    fn cycle_model(&mut self) {
        let enabled: Vec<usize> = self
            .models
            .iter()
            .enumerate()
            .filter(|(_, m)| m.enabled)
            .map(|(i, _)| i)
            .collect();
        if enabled.is_empty() {
            return;
        }
        let pos = enabled
            .iter()
            .position(|&i| i == self.selected_model_idx)
            .unwrap_or(0);
        self.selected_model_idx = enabled[(pos + 1) % enabled.len()];
        if let Some(m) = self.models.get(self.selected_model_idx) {
            self.push_log(format!("[AI] Modele actif: {} ({})", m.name, m.model));
        }
    }

    fn run_ai_prompt(&mut self) {
        let prompt = self.prompt_text.trim().to_string();
        if prompt.is_empty() {
            return;
        }
        self.prompt_text.clear();
        self.prompt_cursor = 0;
        let root = self
            .projects
            .get(self.selected_project_idx)
            .map(|p| p.root_path.clone())
            .unwrap_or_else(|| ".".to_string());
        let model_id = self
            .models
            .get(self.selected_model_idx)
            .or_else(|| self.models.iter().find(|m| m.enabled))
            .map(|m| m.model.clone())
            .unwrap_or_default();

        if let Ok(mut msgs) = self.ai_messages.lock() {
            msgs.push(format!("Vous: {prompt}"));
            msgs.push("Copilote: execution en cours...".to_string());
        }
        self.push_log(format!("[AI] Prompt envoye ({model_id})"));

        let msgs_arc = Arc::clone(&self.ai_messages);
        let logs_arc = Arc::clone(&self.logs);
        thread::spawn(move || {
            let Ok(client) = reqwest::blocking::Client::builder()
                .timeout(Duration::from_secs(30))
                .build()
            else {
                return;
            };
            let url = format!("http://{}:{}/api/ide/run/stream", CORE_HOST, CORE_PORT);
            let body = serde_json::json!({
                "instruction": prompt,
                "root_path": root,
                "model": model_id,
            });
            let reply = match client.post(url).json(&body).send() {
                Ok(r) => {
                    let status = r.status();
                    let txt = r.text().unwrap_or_default();
                    let preview: String = txt.lines().take(3).collect::<Vec<_>>().join(" ");
                    format!("Copilote ({status}): {}", truncate_end(&preview, 180))
                }
                Err(e) => format!("Copilote erreur: {e}"),
            };
            if let Ok(mut msgs) = msgs_arc.lock() {
                if msgs.last().map(|s| s.ends_with("...")).unwrap_or(false) {
                    msgs.pop();
                }
                msgs.push(reply.clone());
            }
            if let Ok(mut lg) = logs_arc.lock() {
                lg.push(format!("[AI] {reply}"));
            }
        });
    }

    fn select_project(&mut self, idx: usize) {
        if idx < self.projects.len() {
            self.selected_project_idx = idx;
            self.current_dir = self.projects[idx].root_path.clone();
            self.opened_file_path.clear();
            self.opened_file_content.clear();
            self.selected_file_path.clear();
            self.left_mode = LeftMode::Explorer;
            self.load_tree_dir();
            self.push_log(format!("[Projet] Actif: {}", self.projects[idx].name));
        }
    }
}

fn detect_language(path: &str) -> &'static str {
    match Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("") {
        "rs" => "rust",
        "ts" | "tsx" => "typescript",
        "js" | "jsx" | "mjs" => "javascript",
        "py" => "python",
        "json" => "json",
        "toml" => "toml",
        "md" => "markdown",
        "html" => "html",
        "css" => "css",
        "sql" => "sql",
        "yaml" | "yml" => "yaml",
        _ => "text",
    }
}

fn leaf(w: f32, h: f32) -> Style {
    Style {
        size: Size {
            width: length(w),
            height: length(h),
        },
        ..Default::default()
    }
}

fn pad(h: f32, v: f32) -> Rect<ui_layout::LengthPercentage> {
    Rect {
        left: length(h),
        right: length(h),
        top: length(v),
        bottom: length(v),
    }
}

fn row(gap: f32) -> Style {
    Style {
        flex_direction: FlexDirection::Row,
        align_items: Some(AlignItems::Center),
        gap: Size {
            width: length(gap),
            height: length(0.0),
        },
        ..Default::default()
    }
}

fn truncate_end(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

impl UiApplication for EarnestAoruiApp {
    fn build(&mut self, tree: &mut WidgetTree, viewport: Viewport) -> NodeId {
        // Couleurs exactes Earnest IDE converties en linéaire pour wgpu
        let surface_lowest = srgb(6, 14, 32, 1.0); // #060e20
        let surface_dim = srgb(11, 19, 38, 1.0); // #0b1326
        let surface_low = srgb(19, 27, 46, 1.0); // #131b2e
        let border_subtle = srgb(70, 69, 84, 0.42);
        let accent_indigo = srgb(128, 131, 255, 1.0);
        let accent_emerald = srgb(78, 222, 163, 1.0);

        let w = viewport.width.max(800.0);
        let h = viewport.height.max(520.0);
        let topbar_h = 42.0;
        let statusbar_h = 26.0;
        let body_h = (h - topbar_h - statusbar_h - 2.0).max(260.0);
        let activity_w = 46.0;
        let sidebar_w = if self.show_left_pane {
            (w * 0.19).clamp(210.0, 265.0)
        } else {
            0.0
        };
        let right_w = if self.show_right_pane {
            (w * 0.26).clamp(280.0, 360.0)
        } else {
            0.0
        };
        let mut div_w = 1.0;
        if self.show_left_pane {
            div_w += 1.0;
        }
        if self.show_right_pane {
            div_w += 1.0;
        }
        let center_w = (w - activity_w - sidebar_w - right_w - div_w).max(280.0);

        let active_proj = self.projects.get(self.selected_project_idx).cloned();
        let active_name = active_proj
            .as_ref()
            .map(|p| p.name.as_str())
            .unwrap_or("earnest");
        let active_branch = active_proj
            .as_ref()
            .filter(|p| !p.git_branch.is_empty())
            .map(|p| p.git_branch.as_str())
            .unwrap_or("master");

        // ====================================================================
        // 1. TOPBAR (42px) — fidèle à Earnest IDE
        // ====================================================================
        let brand_ico = tree
            .icon(IconKind::Cpu, 15.0, Some(accent_indigo), leaf(18.0, 18.0))
            .unwrap();
        let brand_lbl = tree.label("EARNEST IDE", leaf(96.0, 18.0)).unwrap();
        let m_file = tree.label_muted("File", leaf(28.0, 18.0)).unwrap();
        let m_edit = tree.label_muted("Edit", leaf(28.0, 18.0)).unwrap();
        let m_view = tree.label_muted("View", leaf(32.0, 18.0)).unwrap();
        let m_gov = tree.label_muted("Governance", leaf(72.0, 18.0)).unwrap();
        let v_sep = tree.divider(true, leaf(1.0, 18.0)).unwrap();
        let proj_btn = tree
            .button_variant(
                WidgetId::new("top:projects"),
                &format!("Projet : {}", truncate_end(active_name, 18)),
                ButtonVariant::Ghost,
                true,
                leaf(168.0, 26.0),
            )
            .unwrap();
        let mode_badge = tree
            .badge(
                "Mode 2: Constrained",
                ListItemBadge::Custom {
                    text: "Mode 2: Constrained".to_string(),
                    color: accent_emerald,
                },
                leaf(138.0, 22.0),
            )
            .unwrap();
        let top_left = tree
            .container(
                &[
                    brand_ico, brand_lbl, m_file, m_edit, m_view, m_gov, v_sep, proj_btn,
                    mode_badge,
                ],
                row(8.0),
            )
            .unwrap();

        let btn_left = tree
            .button_variant(
                WidgetId::new("toggle:left"),
                "Left Pane",
                if self.show_left_pane {
                    ButtonVariant::Default
                } else {
                    ButtonVariant::Ghost
                },
                true,
                leaf(78.0, 26.0),
            )
            .unwrap();
        let btn_ai = tree
            .button_variant(
                WidgetId::new("toggle:right"),
                "AI Assistant",
                if self.show_right_pane {
                    ButtonVariant::Default
                } else {
                    ButtonVariant::Ghost
                },
                true,
                leaf(88.0, 26.0),
            )
            .unwrap();
        let btn_console = tree
            .button_variant(
                WidgetId::new("toggle:console"),
                "Console",
                if self.show_console {
                    ButtonVariant::Default
                } else {
                    ButtonVariant::Ghost
                },
                true,
                leaf(68.0, 26.0),
            )
            .unwrap();
        let btn_save = tree
            .button_variant(
                WidgetId::new("file:save"),
                "Save",
                ButtonVariant::Default,
                !self.opened_file_path.is_empty(),
                leaf(58.0, 26.0),
            )
            .unwrap();
        let btn_refresh = tree
            .icon_button(WidgetId::new("refresh"), IconKind::Refresh, true, leaf(26.0, 26.0))
            .unwrap();
        let top_right = tree
            .container(&[btn_left, btn_ai, btn_console, btn_save, btn_refresh], row(6.0))
            .unwrap();

        let topbar_inner = tree
            .container(
                &[top_left, top_right],
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: Some(AlignItems::Center),
                    justify_content: Some(JustifyContent::SpaceBetween),
                    size: Size {
                        width: length(w - 20.0),
                        height: length(28.0),
                    },
                    ..Default::default()
                },
            )
            .unwrap();

        let topbar = tree
            .panel(
                &[topbar_inner],
                Some(surface_dim),
                Some(border_subtle),
                Style {
                    padding: pad(10.0, 7.0),
                    size: Size {
                        width: length(w),
                        height: length(topbar_h),
                    },
                    ..Default::default()
                },
            )
            .unwrap();

        // ====================================================================
        // 2. ACTIVITY BAR (46px, gauche)
        // ====================================================================
        let act_explorer = tree
            .icon_button(WidgetId::new("act:explorer"), IconKind::FolderOpen, true, leaf(32.0, 32.0))
            .unwrap();
        let act_projects = tree
            .icon_button(WidgetId::new("act:projects"), IconKind::Cpu, true, leaf(32.0, 32.0))
            .unwrap();
        let act_search = tree
            .icon_button(WidgetId::new("act:search"), IconKind::Search, true, leaf(32.0, 32.0))
            .unwrap();
        let act_git = tree
            .icon_button(WidgetId::new("act:git"), IconKind::Network, true, leaf(32.0, 32.0))
            .unwrap();
        let act_top = tree
            .container(
                &[act_explorer, act_projects, act_search, act_git],
                Style {
                    flex_direction: FlexDirection::Column,
                    align_items: Some(AlignItems::Center),
                    gap: Size {
                        width: length(0.0),
                        height: length(10.0),
                    },
                    ..Default::default()
                },
            )
            .unwrap();
        let act_settings = tree
            .icon_button(WidgetId::new("act:settings"), IconKind::Settings, true, leaf(32.0, 32.0))
            .unwrap();
        let activity_bar = tree
            .panel(
                &[act_top, act_settings],
                Some(surface_lowest),
                None,
                Style {
                    flex_direction: FlexDirection::Column,
                    align_items: Some(AlignItems::Center),
                    justify_content: Some(JustifyContent::SpaceBetween),
                    padding: pad(0.0, 10.0),
                    size: Size {
                        width: length(activity_w),
                        height: length(body_h),
                    },
                    ..Default::default()
                },
            )
            .unwrap();

        let mut body_nodes = vec![activity_bar, tree.divider(true, leaf(1.0, body_h)).unwrap()];

        // ====================================================================
        // 3. LEFT SIDEBAR (EXPLORATEUR ou PROJETS en TreeView plat sans boîtes)
        // ====================================================================
        if self.show_left_pane {
            let inner_side = sidebar_w - 14.0;
            let hdr_title = tree
                .label_muted(
                    if self.left_mode == LeftMode::Explorer {
                        "EXPLORATEUR"
                    } else {
                        "PROJETS"
                    },
                    leaf(inner_side - 60.0, 18.0),
                )
                .unwrap();
            let btn_up = tree
                .icon_button(WidgetId::new("dir:up"), IconKind::ChevronRight, true, leaf(22.0, 22.0))
                .unwrap();
            let btn_ref = tree
                .icon_button(WidgetId::new("refresh"), IconKind::Refresh, true, leaf(22.0, 22.0))
                .unwrap();
            let side_hdr_right = tree.container(&[btn_up, btn_ref], row(4.0)).unwrap();
            let side_hdr = tree
                .container(
                    &[hdr_title, side_hdr_right],
                    Style {
                        flex_direction: FlexDirection::Row,
                        align_items: Some(AlignItems::Center),
                        justify_content: Some(JustifyContent::SpaceBetween),
                        size: Size {
                            width: length(inner_side),
                            height: length(24.0),
                        },
                        ..Default::default()
                    },
                )
                .unwrap();

            let scroll_h = (body_h - 46.0).max(120.0);
            let tree_widget = match self.left_mode {
                LeftMode::Explorer => {
                    let nodes: Vec<(String, String, usize, bool, bool, bool)> = self
                        .files
                        .iter()
                        .map(|f| {
                            (
                                f.path.clone(),
                                truncate_end(&f.name, 24),
                                0,
                                f.is_dir,
                                false,
                                f.path == self.selected_file_path,
                            )
                        })
                        .collect();
                    let list_h = (nodes.len() as f32 * 24.0).max(scroll_h);
                    tree.tree_view(
                        WidgetId::new("explorer:tree"),
                        &nodes,
                        leaf(inner_side - 4.0, 24.0),
                        Style {
                            size: Size {
                                width: length(inner_side - 2.0),
                                height: length(list_h),
                            },
                            ..Default::default()
                        },
                    )
                    .unwrap()
                }
                LeftMode::Projects => {
                    let nodes: Vec<(String, String, usize, bool, bool, bool)> = self
                        .projects
                        .iter()
                        .enumerate()
                        .map(|(i, p)| {
                            (
                                format!("proj:{i}"),
                                format!("{} ({})", truncate_end(&p.name, 18), p.stack),
                                0,
                                true,
                                i == self.selected_project_idx,
                                i == self.selected_project_idx,
                            )
                        })
                        .collect();
                    let list_h = (nodes.len() as f32 * 26.0).max(scroll_h);
                    tree.tree_view(
                        WidgetId::new("projects:tree"),
                        &nodes,
                        leaf(inner_side - 4.0, 26.0),
                        Style {
                            size: Size {
                                width: length(inner_side - 2.0),
                                height: length(list_h),
                            },
                            ..Default::default()
                        },
                    )
                    .unwrap()
                }
            };

            let side_scroll = tree
                .scrollview(
                    WidgetId::new("left:scroll"),
                    self.left_scroll,
                    &[tree_widget],
                    Style {
                        flex_direction: FlexDirection::Column,
                        size: Size {
                            width: length(inner_side),
                            height: length(scroll_h),
                        },
                        ..Default::default()
                    },
                )
                .unwrap();

            let sidebar = tree
                .panel(
                    &[side_hdr, side_scroll],
                    Some(surface_dim),
                    None,
                    Style {
                        flex_direction: FlexDirection::Column,
                        padding: pad(7.0, 8.0),
                        gap: Size {
                            width: length(0.0),
                            height: length(6.0),
                        },
                        size: Size {
                            width: length(sidebar_w),
                            height: length(body_h),
                        },
                        ..Default::default()
                    },
                )
                .unwrap();
            body_nodes.push(sidebar);
            body_nodes.push(tree.divider(true, leaf(1.0, body_h)).unwrap());
        }

        // ====================================================================
        // 4. CENTER WORKSPACE : CodeEditor en haut + Console Tabs en bas
        // ====================================================================
        let inner_center = (center_w - 16.0).max(220.0);
        let console_h = if self.show_console {
            (body_h * 0.30).clamp(150.0, 230.0)
        } else {
            0.0
        };
        let editor_area_h = if self.show_console {
            body_h - console_h - 1.0
        } else {
            body_h
        };

        let ed_title_txt = if self.opened_file_path.is_empty() {
            format!("{} — Pret", active_name)
        } else {
            Path::new(&self.opened_file_path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&self.opened_file_path)
                .to_string()
        };
        let ed_file_lbl = tree
            .label_muted(truncate_end(&ed_title_txt, 36), leaf((inner_center - 250.0).max(100.0), 18.0))
            .unwrap();
        let b_exp = tree
            .badge(
                "Experience Base",
                ListItemBadge::Custom {
                    text: "Experience Base".to_string(),
                    color: accent_indigo,
                },
                leaf(108.0, 20.0),
            )
            .unwrap();
        let b_edit_ia = tree.label_muted("Edit IA (Ctrl+K)", leaf(98.0, 18.0)).unwrap();
        let b_diff = tree.label_muted("Diff", leaf(30.0, 18.0)).unwrap();
        let ed_tools = tree.container(&[b_exp, b_edit_ia, b_diff], row(10.0)).unwrap();
        let ed_topbar = tree
            .container(
                &[ed_file_lbl, ed_tools],
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: Some(AlignItems::Center),
                    justify_content: Some(JustifyContent::SpaceBetween),
                    size: Size {
                        width: length(inner_center),
                        height: length(28.0),
                    },
                    ..Default::default()
                },
            )
            .unwrap();

        let editor_widget = tree
            .code_editor(
                WidgetId::new("center:editor"),
                &self.opened_file_content,
                &self.opened_file_lang,
                true,
                true,
                0,
                None,
                leaf(inner_center, (editor_area_h - 38.0).max(120.0)),
            )
            .unwrap();

        let editor_panel = tree
            .panel(
                &[ed_topbar, editor_widget],
                Some(surface_lowest),
                None,
                Style {
                    flex_direction: FlexDirection::Column,
                    padding: pad(8.0, 4.0),
                    gap: Size {
                        width: length(0.0),
                        height: length(4.0),
                    },
                    size: Size {
                        width: length(center_w),
                        height: length(editor_area_h),
                    },
                    ..Default::default()
                },
            )
            .unwrap();

        let center_col = if self.show_console {
            let tab_w = ((inner_center - 72.0) / 4.0).clamp(86.0, 148.0);
            let tabs = tree
                .tabbar(
                    WidgetId::new("console:tabs"),
                    &["Terminal 1", "Terminal 2", "Problems & Linter", "Logs IDE"],
                    self.console_tab,
                    leaf(tab_w, 24.0),
                    row(4.0),
                )
                .unwrap();
            let clear_btn = tree
                .button_variant(WidgetId::new("console:clear"), "Clear", ButtonVariant::Ghost, true, leaf(52.0, 22.0))
                .unwrap();
            let con_hdr = tree
                .container(
                    &[tabs, clear_btn],
                    Style {
                        flex_direction: FlexDirection::Row,
                        align_items: Some(AlignItems::Center),
                        justify_content: Some(JustifyContent::SpaceBetween),
                        size: Size {
                            width: length(inner_center),
                            height: length(26.0),
                        },
                        ..Default::default()
                    },
                )
                .unwrap();

            let mut con_lines: Vec<NodeId> = vec![con_hdr, tree.divider(false, leaf(inner_center, 1.0)).unwrap()];
            if let Ok(lg) = self.logs.lock() {
                for line in lg.iter().rev().take(5).rev() {
                    con_lines.push(
                        tree.label_muted(truncate_end(line, 100), leaf(inner_center, 19.0))
                            .unwrap(),
                    );
                }
            }
            let con_panel = tree
                .panel(
                    &con_lines,
                    Some(surface_dim),
                    Some(border_subtle),
                    Style {
                        flex_direction: FlexDirection::Column,
                        padding: pad(8.0, 6.0),
                        gap: Size {
                            width: length(0.0),
                            height: length(4.0),
                        },
                        size: Size {
                            width: length(center_w),
                            height: length(console_h),
                        },
                        ..Default::default()
                    },
                )
                .unwrap();
            let h_div = tree.divider(false, leaf(center_w, 1.0)).unwrap();
            tree.container(
                &[editor_panel, h_div, con_panel],
                Style {
                    flex_direction: FlexDirection::Column,
                    size: Size {
                        width: length(center_w),
                        height: length(body_h),
                    },
                    ..Default::default()
                },
            )
            .unwrap()
        } else {
            editor_panel
        };
        body_nodes.push(center_col);

        // ====================================================================
        // 5. RIGHT PANEL : PAIR PROGRAMMER (fidèle à Earnest IDE)
        // ====================================================================
        if self.show_right_pane {
            body_nodes.push(tree.divider(true, leaf(1.0, body_h)).unwrap());
            let inner_r = right_w - 18.0;
            let r_title = tree.label("<>  PAIR PROGRAMMER", leaf(inner_r - 104.0, 18.0)).unwrap();
            let r_res = tree.label_muted("Resume", leaf(48.0, 18.0)).unwrap();
            let r_new = tree.label_muted("New", leaf(34.0, 18.0)).unwrap();
            let r_actions = tree.container(&[r_res, r_new], row(8.0)).unwrap();
            let r_hdr = tree
                .container(
                    &[r_title, r_actions],
                    Style {
                        flex_direction: FlexDirection::Row,
                        align_items: Some(AlignItems::Center),
                        justify_content: Some(JustifyContent::SpaceBetween),
                        size: Size {
                            width: length(inner_r),
                            height: length(24.0),
                        },
                        ..Default::default()
                    },
                )
                .unwrap();

            let mode_pill = tree
                .badge(
                    "Mode 2",
                    ListItemBadge::Custom {
                        text: "Mode 2".to_string(),
                        color: accent_emerald,
                    },
                    leaf(72.0, 22.0),
                )
                .unwrap();
            let c_pills = tree
                .label_muted("C1  C2  C3  C4  C5", leaf(inner_r - 170.0, 18.0))
                .unwrap();
            let diff_sh = tree
                .badge(
                    "Diff Shadow",
                    ListItemBadge::Custom {
                        text: "Diff Shadow".to_string(),
                        color: accent_indigo,
                    },
                    leaf(86.0, 22.0),
                )
                .unwrap();
            let gov_bar = tree.container(&[mode_pill, c_pills, diff_sh], row(6.0)).unwrap();

            let mut msg_nodes = Vec::new();
            if let Ok(msgs) = self.ai_messages.lock() {
                for m in msgs.iter().rev().take(6).rev() {
                    msg_nodes.push(
                        tree.label_muted(truncate_end(m, 42), leaf(inner_r - 22.0, 19.0))
                            .unwrap(),
                    );
                }
            }
            let chat_h = (msg_nodes.len() as f32 * 23.0 + 18.0).clamp(68.0, 180.0);
            let welcome_card = tree
                .card(
                    &msg_nodes,
                    Some(surface_low),
                    Some(border_subtle),
                    Some(6.0),
                    Style {
                        flex_direction: FlexDirection::Column,
                        padding: pad(10.0, 9.0),
                        gap: Size {
                            width: length(0.0),
                            height: length(4.0),
                        },
                        size: Size {
                            width: length(inner_r),
                            height: length(chat_h),
                        },
                        ..Default::default()
                    },
                )
                .unwrap();

            let active_model_txt = self
                .models
                .get(self.selected_model_idx)
                .or_else(|| self.models.iter().find(|m| m.enabled))
                .map(|m| truncate_end(&m.name, 16))
                .unwrap_or_else(|| "Model".to_string());
            let model_btn = tree
                .button_variant(
                    WidgetId::new("ai:model"),
                    &active_model_txt,
                    ButtonVariant::Default,
                    true,
                    leaf(inner_r - 92.0, 26.0),
                )
                .unwrap();
            let run_btn = tree
                .button_variant(
                    WidgetId::new("ai:run"),
                    "Run",
                    ButtonVariant::Default,
                    true,
                    leaf(64.0, 26.0),
                )
                .unwrap();
            let prompt_bar = tree.container(&[model_btn, run_btn], row(8.0)).unwrap();
            let prompt_input = tree
                .text_input_with_cursor(
                    WidgetId::new("ai:prompt"),
                    &self.prompt_text,
                    "Development instruction...",
                    false,
                    self.prompt_cursor,
                    None,
                    leaf(inner_r - 16.0, 36.0),
                )
                .unwrap();
            let r_bottom = tree
                .card(
                    &[prompt_bar, prompt_input],
                    Some(surface_low),
                    Some(srgb(128, 131, 255, 0.35)),
                    Some(6.0),
                    Style {
                        flex_direction: FlexDirection::Column,
                        padding: pad(8.0, 8.0),
                        gap: Size {
                            width: length(0.0),
                            height: length(8.0),
                        },
                        size: Size {
                            width: length(inner_r),
                            height: length(86.0),
                        },
                        ..Default::default()
                    },
                )
                .unwrap();

            let r_div = tree.divider(false, leaf(inner_r, 1.0)).unwrap();
            let r_top = tree
                .container(
                    &[r_hdr, r_div, gov_bar, welcome_card],
                    Style {
                        flex_direction: FlexDirection::Column,
                        gap: Size {
                            width: length(0.0),
                            height: length(10.0),
                        },
                        ..Default::default()
                    },
                )
                .unwrap();

            let right_panel = tree
                .panel(
                    &[r_top, r_bottom],
                    Some(surface_dim),
                    None,
                    Style {
                        flex_direction: FlexDirection::Column,
                        justify_content: Some(JustifyContent::SpaceBetween),
                        padding: pad(9.0, 10.0),
                        size: Size {
                            width: length(right_w),
                            height: length(body_h),
                        },
                        ..Default::default()
                    },
                )
                .unwrap();
            body_nodes.push(right_panel);
        }

        let body = tree.container(&body_nodes, row(0.0)).unwrap();

        // ====================================================================
        // 6. STATUS BAR (26px)
        // ====================================================================
        let active_model_id = self
            .models
            .get(self.selected_model_idx)
            .or_else(|| self.models.iter().find(|m| m.enabled))
            .map(|m| m.model.as_str())
            .unwrap_or("offline");
        let st_left = tree
            .label_muted(
                format!(
                    "Ligne 1, Col 1   UTF-8   {}   Git: {}   0 Problemes",
                    self.opened_file_lang.to_uppercase(),
                    active_branch
                ),
                leaf((w - 340.0).max(220.0), 16.0),
            )
            .unwrap();
        let st_right = tree
            .label_muted(
                format!("Model: {}   Earnest IDE • AORUI GPU", truncate_end(active_model_id, 22)),
                leaf(310.0, 16.0),
            )
            .unwrap();
        let status_inner = tree
            .container(
                &[st_left, st_right],
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: Some(AlignItems::Center),
                    justify_content: Some(JustifyContent::SpaceBetween),
                    size: Size {
                        width: length(w - 20.0),
                        height: length(18.0),
                    },
                    ..Default::default()
                },
            )
            .unwrap();
        let statusbar = tree
            .panel(
                &[status_inner],
                Some(surface_lowest),
                None,
                Style {
                    padding: pad(10.0, 4.0),
                    size: Size {
                        width: length(w),
                        height: length(statusbar_h),
                    },
                    ..Default::default()
                },
            )
            .unwrap();

        let sep_top = tree.divider(false, leaf(w, 1.0)).unwrap();
        let sep_bot = tree.divider(false, leaf(w, 1.0)).unwrap();
        tree.container(
            &[
                topbar,
                sep_top,
                body,
                sep_bot,
                statusbar,
            ],
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: length(w),
                    height: length(h),
                },
                ..Default::default()
            },
        )
        .unwrap()
    }

    fn on_ui_event(&mut self, event: &UiEvent, _viewport: Viewport) {
        match event {
            UiEvent::ButtonClicked { widget_id } => match widget_id.as_str() {
                "refresh" => self.refresh_from_core(),
                "toggle:left" => self.show_left_pane = !self.show_left_pane,
                "toggle:right" => self.show_right_pane = !self.show_right_pane,
                "toggle:console" => self.show_console = !self.show_console,
                "file:save" => self.save_current_file(),
                "ai:model" => self.cycle_model(),
                "ai:run" => self.run_ai_prompt(),
                "console:clear" => {
                    if let Ok(mut lg) = self.logs.lock() {
                        lg.clear();
                    }
                }
                "top:projects" | "act:projects" => {
                    self.show_left_pane = true;
                    self.left_mode = match self.left_mode {
                        LeftMode::Explorer => LeftMode::Projects,
                        LeftMode::Projects => LeftMode::Explorer,
                    };
                }
                "act:explorer" => {
                    self.show_left_pane = true;
                    self.left_mode = LeftMode::Explorer;
                }
                "dir:up" => {
                    if let Some(parent) = Path::new(&self.current_dir).parent() {
                        self.current_dir = parent.to_string_lossy().to_string();
                        self.load_tree_dir();
                    }
                }
                _ => {}
            },
            UiEvent::TabSelected {
                widget_id,
                tab_index,
            } if widget_id == "console:tabs" => {
                self.fetch_console_tab(*tab_index);
            }
            UiEvent::TreeNodeSelected { tree_id, node_id }
            | UiEvent::TreeNodeToggled {
                tree_id, node_id, ..
            } => {
                if tree_id == "projects:tree" {
                    if let Some(idx_s) = node_id.strip_prefix("proj:") {
                        if let Ok(idx) = idx_s.parse::<usize>() {
                            self.select_project(idx);
                        }
                    }
                } else if tree_id == "explorer:tree" {
                    if let Some(entry) = self.files.iter().find(|f| f.path == *node_id).cloned() {
                        if entry.is_dir {
                            self.current_dir = entry.path;
                            self.load_tree_dir();
                        } else {
                            self.open_file(&entry.path);
                        }
                    }
                }
            }
            UiEvent::TextChanged { widget_id, value } if widget_id == "ai:prompt" => {
                self.prompt_text = value.clone();
                self.prompt_cursor = self.prompt_text.chars().count();
            }
            UiEvent::TextSubmitted { widget_id, .. } if widget_id == "ai:prompt" => {
                self.run_ai_prompt();
            }
            UiEvent::TextChanged { widget_id, value } if widget_id == "center:editor" => {
                self.opened_file_content = value.clone();
            }
            UiEvent::ScrollChanged { widget_id, offset } if widget_id == "left:scroll" => {
                self.left_scroll = *offset;
            }
            _ => {}
        }
    }
}

fn ensure_core_started() {
    let addr: SocketAddr = format!("{CORE_HOST}:{CORE_PORT}").parse().unwrap();
    if TcpStream::connect_timeout(&addr, Duration::from_millis(150)).is_ok() {
        return;
    }
    thread::spawn(|| {
        earnest_ide_core::server::start_http_server(CORE_HOST, CORE_PORT);
    });
    for _ in 0..20 {
        if TcpStream::connect_timeout(&addr, Duration::from_millis(100)).is_ok() {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
}

fn earnest_theme() -> Theme {
    let mut theme = Theme::aether_os();
    theme.glass_bg = srgb(11, 19, 38, 0.99); // #0b1326
    theme.accent = srgb(128, 131, 255, 1.0); // #8083ff
    theme.accent_secondary = srgb(76, 215, 246, 1.0); // #4cd7f6
    theme.success = srgb(78, 222, 163, 1.0); // #4edea3
    theme.text_color = srgb(218, 226, 253, 1.0); // #dae2fd
    theme.text_muted = srgb(152, 156, 178, 1.0); // #989cb2
    theme.corner_radius = 6.0;
    theme.glow_intensity = 0.06;
    theme.glow_intensity_hover = 0.22;
    theme.typography.title_size = 16.0;
    theme.typography.body_size = 13.5;
    theme.typography.small_size = 12.5;
    theme.typography.caption_size = 11.0;
    theme
}

fn main() {
    ensure_core_started();
    let app = EarnestAoruiApp::new();
    let config = AppConfig {
        title: "Earnest IDE — AORUI (GPU)".to_string(),
        size: (1360.0, 840.0),
        min_size: Some((880.0, 540.0)),
        decorations: true,
        theme: earnest_theme(),
        app_id: "earnest-ide-aorui".to_string(),
        persist_window: true,
        ..AppConfig::default()
    };
    if let Err(err) = run(app, config) {
        eprintln!("Erreur AORUI: {err}");
    }
}
