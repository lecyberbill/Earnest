use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{mpsc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone, serde::Serialize)]
pub struct LspCatalogEntry {
    pub language: &'static str,
    pub display_name: &'static str,
    pub binary: &'static str,
    pub args: &'static [&'static str],
    pub install_cmd: &'static str,
}

pub const LSP_CATALOG: &[LspCatalogEntry] = &[
    LspCatalogEntry {
        language: "rust",
        display_name: "Rust (rust-analyzer)",
        binary: "rust-analyzer",
        args: &[],
        install_cmd: "rustup component add rust-analyzer",
    },
    LspCatalogEntry {
        language: "python",
        display_name: "Python (pylsp)",
        binary: "pylsp",
        args: &[],
        install_cmd: "python -m pip install python-lsp-server",
    },
    LspCatalogEntry {
        language: "typescript",
        display_name: "TypeScript / JS",
        binary: "typescript-language-server",
        args: &["--stdio"],
        install_cmd: "npm install -g typescript-language-server typescript",
    },
    LspCatalogEntry {
        language: "javascript",
        display_name: "JavaScript (tsserver)",
        binary: "typescript-language-server",
        args: &["--stdio"],
        install_cmd: "npm install -g typescript-language-server typescript",
    },
    LspCatalogEntry {
        language: "go",
        display_name: "Go (gopls)",
        binary: "gopls",
        args: &["serve"],
        install_cmd: "go install golang.org/x/tools/gopls@latest",
    },
    LspCatalogEntry {
        language: "c",
        display_name: "C (clangd)",
        binary: "clangd",
        args: &[],
        install_cmd: "winget install LLVM.LLVM",
    },
    LspCatalogEntry {
        language: "cpp",
        display_name: "C++ (clangd)",
        binary: "clangd",
        args: &[],
        install_cmd: "winget install LLVM.LLVM",
    },
    LspCatalogEntry {
        language: "toml",
        display_name: "TOML (taplo)",
        binary: "taplo",
        args: &["lsp", "stdio"],
        install_cmd: "cargo install taplo-cli --locked",
    },
    LspCatalogEntry {
        language: "yaml",
        display_name: "YAML (yaml-language-server)",
        binary: "yaml-language-server",
        args: &["--stdio"],
        install_cmd: "npm install -g yaml-language-server",
    },
    LspCatalogEntry {
        language: "json",
        display_name: "JSON (vscode-json-language-server)",
        binary: "vscode-json-language-server",
        args: &["--stdio"],
        install_cmd: "npm install -g vscode-langservers-extracted",
    },
    LspCatalogEntry {
        language: "html",
        display_name: "HTML (vscode-html-language-server)",
        binary: "vscode-html-language-server",
        args: &["--stdio"],
        install_cmd: "npm install -g vscode-langservers-extracted",
    },
    LspCatalogEntry {
        language: "css",
        display_name: "CSS (vscode-css-language-server)",
        binary: "vscode-css-language-server",
        args: &["--stdio"],
        install_cmd: "npm install -g vscode-langservers-extracted",
    },
];

pub fn catalog_for(lang: &str) -> Option<&'static LspCatalogEntry> {
    let norm = lang.to_lowercase();
    LSP_CATALOG.iter().find(|e| e.language == norm)
}

fn extra_user_bin_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    #[cfg(windows)]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            let appdata_p = PathBuf::from(&appdata);
            dirs.push(appdata_p.join("npm"));
            if let Ok(entries) = std::fs::read_dir(appdata_p.join("Python")) {
                for entry in entries.flatten() {
                    let scripts = entry.path().join("Scripts");
                    if scripts.is_dir() {
                        dirs.push(scripts);
                    }
                }
            }
        }
        if let Ok(local_appdata) = std::env::var("LOCALAPPDATA") {
            let local_p = PathBuf::from(&local_appdata);
            if let Ok(entries) = std::fs::read_dir(local_p.join("Programs").join("Python")) {
                for entry in entries.flatten() {
                    let scripts = entry.path().join("Scripts");
                    if scripts.is_dir() {
                        dirs.push(scripts);
                    }
                }
            }
        }
    }
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        let home_p = PathBuf::from(home);
        dirs.push(home_p.join(".cargo").join("bin"));
        dirs.push(home_p.join("go").join("bin"));
        dirs.push(home_p.join(".local").join("bin"));
    }
    dirs
}

pub fn find_binary_in_path(bin: &str) -> Option<PathBuf> {
    let candidates: Vec<String> = if cfg!(windows) {
        vec![
            format!("{}.exe", bin),
            format!("{}.cmd", bin),
            bin.to_string(),
        ]
    } else {
        vec![bin.to_string()]
    };

    let mut search_dirs: Vec<PathBuf> = std::env::var("PATH")
        .ok()
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    search_dirs.extend(extra_user_bin_dirs());

    for dir in search_dirs {
        for cand in &candidates {
            let p = dir.join(cand);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

static PYTHON_PYLSP_CACHE: OnceLock<Mutex<Option<Option<(PathBuf, Vec<String>)>>>> = OnceLock::new();

pub fn resolve_lsp_command(entry: &LspCatalogEntry) -> Option<(PathBuf, Vec<String>)> {
    if let Some(bin) = find_binary_in_path(entry.binary) {
        let args = entry.args.iter().map(|s| (*s).to_string()).collect();
        return Some((bin, args));
    }
    if entry.language == "python" {
        let cache = PYTHON_PYLSP_CACHE.get_or_init(|| Mutex::new(None));
        if let Ok(guard) = cache.lock() {
            if let Some(cached) = guard.as_ref() {
                return cached.clone();
            }
        }
        let mut detected: Option<(PathBuf, Vec<String>)> = None;
        for py_bin in ["python", "python3", "py"] {
            if let Some(py_path) = find_binary_in_path(py_bin) {
                if let Ok(out) = crate::hidden_command(&py_path)
                    .args(["-c", "import pylsp"])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                {
                    if out.success() {
                        detected = Some((py_path, vec!["-m".to_string(), "pylsp".to_string()]));
                        break;
                    }
                }
            }
        }
        if let Ok(mut guard) = cache.lock() {
            *guard = Some(detected.clone());
        }
        return detected;
    }
    None
}

pub fn path_to_uri(path: &str) -> String {
    let abs = std::fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path));
    let mut s = abs.to_string_lossy().replace('\\', "/");
    if s.starts_with("//?/") {
        s = s.trim_start_matches("//?/").to_string();
    }
    if !s.starts_with('/') {
        format!("file:///{}", s)
    } else {
        format!("file://{}", s)
    }
}

struct LspProcess {
    stdin: Mutex<ChildStdin>,
    pending: Mutex<HashMap<i64, mpsc::Sender<Value>>>,
    diagnostics: Mutex<HashMap<String, Vec<Value>>>,
    opened_docs: Mutex<HashMap<String, i64>>,
    next_id: AtomicI64,
    started_at: std::time::Instant,
    _child: Mutex<Child>,
}

impl LspProcess {
    fn start_arc(binary: &Path, args: &[String], root_path: &str) -> Result<std::sync::Arc<Self>, String> {
        let mut cmd = crate::hidden_command(binary);
        cmd.args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if Path::new(root_path).is_dir() {
            cmd.current_dir(root_path);
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Impossible de démarrer {}: {}", binary.display(), e))?;
        let stdin = child.stdin.take().ok_or("stdin LSP indisponible")?;
        let stdout = child.stdout.take().ok_or("stdout LSP indisponible")?;

        let proc_arc = std::sync::Arc::new(Self {
            stdin: Mutex::new(stdin),
            pending: Mutex::new(HashMap::new()),
            diagnostics: Mutex::new(HashMap::new()),
            opened_docs: Mutex::new(HashMap::new()),
            next_id: AtomicI64::new(1),
            started_at: std::time::Instant::now(),
            _child: Mutex::new(child),
        });

        let reader_proc = std::sync::Arc::downgrade(&proc_arc);
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut content_len: Option<usize> = None;
                let mut header_line = String::new();
                loop {
                    header_line.clear();
                    match reader.read_line(&mut header_line) {
                        Ok(0) | Err(_) => return,
                        Ok(_) => {
                            let trimmed = header_line.trim();
                            if trimmed.is_empty() {
                                break;
                            }
                            if let Some(rest) = trimmed.strip_prefix("Content-Length:") {
                                content_len = rest.trim().parse::<usize>().ok();
                            }
                        }
                    }
                }
                let Some(len) = content_len else {
                    continue;
                };
                let mut buf = vec![0u8; len];
                if reader.read_exact(&mut buf).is_err() {
                    return;
                }
                let Ok(msg) = serde_json::from_slice::<Value>(&buf) else {
                    continue;
                };
                let Some(p) = reader_proc.upgrade() else {
                    return;
                };
                if let Some(id) = msg.get("id").and_then(|v| v.as_i64()) {
                    if let Ok(mut map) = p.pending.lock() {
                        if let Some(tx) = map.remove(&id) {
                            let _ = tx.send(msg);
                        }
                    }
                } else if msg.get("method").and_then(|v| v.as_str()) == Some("textDocument/publishDiagnostics") {
                    if let Some(uri) = msg["params"]["uri"].as_str() {
                        if let Some(diags) = msg["params"]["diagnostics"].as_array() {
                            if let Ok(mut dmap) = p.diagnostics.lock() {
                                dmap.insert(uri.to_string(), diags.clone());
                            }
                        }
                    }
                }
            }
        });

        let root_uri = path_to_uri(root_path);
        let init_params = json!({
            "processId": std::process::id(),
            "rootUri": root_uri,
            "capabilities": {
                "textDocument": {
                    "completion": { "completionItem": { "snippetSupport": false } },
                    "hover": { "contentFormat": ["markdown", "plaintext"] },
                    "documentSymbol": { "hierarchicalDocumentSymbolSupport": true },
                    "publishDiagnostics": {}
                }
            }
        });
        let _ = proc_arc.request_raw("initialize", init_params, Duration::from_secs(6))?;
        let _ = proc_arc.notify_raw("initialized", json!({}));
        Ok(proc_arc)
    }

    fn write_frame(&self, body: &Value) -> Result<(), String> {
        let payload = serde_json::to_string(body).map_err(|e| e.to_string())?;
        let frame = format!("Content-Length: {}\r\n\r\n{}", payload.len(), payload);
        let mut stdin = self.stdin.lock().map_err(|_| "stdin poisoned".to_string())?;
        stdin
            .write_all(frame.as_bytes())
            .and_then(|_| stdin.flush())
            .map_err(|e| format!("Erreur écriture LSP: {}", e))
    }

    fn notify_raw(&self, method: &str, params: Value) -> Result<(), String> {
        self.write_frame(&json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params
        }))
    }

    fn request_raw(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = mpsc::channel();
        {
            let mut map = self.pending.lock().map_err(|_| "pending poisoned".to_string())?;
            map.insert(id, tx);
        }
        if let Err(e) = self.write_frame(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        })) {
            if let Ok(mut map) = self.pending.lock() {
                map.remove(&id);
            }
            return Err(e);
        }
        match rx.recv_timeout(timeout) {
            Ok(msg) => Ok(msg),
            Err(_) => {
                if let Ok(mut map) = self.pending.lock() {
                    map.remove(&id);
                }
                Err(format!("Timeout LSP sur {}", method))
            }
        }
    }

    fn sync_document(&self, uri: &str, lang: &str, text: &str) {
        let version = {
            let mut docs = match self.opened_docs.lock() {
                Ok(d) => d,
                Err(_) => return,
            };
            if let Some(v) = docs.get_mut(uri) {
                *v += 1;
                Some(*v)
            } else {
                docs.insert(uri.to_string(), 1);
                None
            }
        };
        if let Some(ver) = version {
            let _ = self.notify_raw(
                "textDocument/didChange",
                json!({
                    "textDocument": { "uri": uri, "version": ver },
                    "contentChanges": [{ "text": text }]
                }),
            );
        } else {
            let _ = self.notify_raw(
                "textDocument/didOpen",
                json!({
                    "textDocument": {
                        "uri": uri,
                        "languageId": lang,
                        "version": 1,
                        "text": text
                    }
                }),
            );
        }
    }
}

pub struct LspManager {
    clients: Mutex<HashMap<(String, String), std::sync::Arc<LspProcess>>>,
}

static LSP_MANAGER: OnceLock<LspManager> = OnceLock::new();

impl LspManager {
    pub fn global() -> &'static Self {
        LSP_MANAGER.get_or_init(|| Self {
            clients: Mutex::new(HashMap::new()),
        })
    }

    fn get_or_start(&self, lang: &str, root: &str) -> Result<std::sync::Arc<LspProcess>, String> {
        let entry = catalog_for(lang).ok_or_else(|| format!("Langage {} sans entrée LSP", lang))?;
        let key = (entry.binary.to_string(), root.to_string());
        {
            let guard = self.clients.lock().map_err(|_| "LSP mutex poisoned".to_string())?;
            if let Some(c) = guard.get(&key) {
                return Ok(c.clone());
            }
        }
        let (bin, resolved_args) = resolve_lsp_command(entry)
            .ok_or_else(|| format!("{} introuvable dans PATH", entry.binary))?;
        let proc_arc = LspProcess::start_arc(&bin, &resolved_args, root)?;
        let mut guard = self.clients.lock().map_err(|_| "LSP mutex poisoned".to_string())?;
        guard.insert(key, proc_arc.clone());
        Ok(proc_arc)
    }

    pub fn complete(&self, lang: &str, root: &str, path: &str, code: &str, line: u64, col: u64) -> Option<Vec<Value>> {
        let client = self.get_or_start(lang, root).ok()?;
        let uri = path_to_uri(path);
        client.sync_document(&uri, lang, code);
        let resp = client
            .request_raw(
                "textDocument/completion",
                json!({
                    "textDocument": { "uri": uri },
                    "position": { "line": line.saturating_sub(1), "character": col.saturating_sub(1) }
                }),
                Duration::from_secs(2),
            )
            .ok()?;
        let result = &resp["result"];
        let arr = result["items"].as_array().or_else(|| result.as_array())?;
        if arr.is_empty() {
            return None;
        }
        let mapped = arr
            .iter()
            .take(50)
            .map(|it| {
                json!({
                    "label": it["label"].as_str().unwrap_or(""),
                    "kind": it["kind"].as_u64().unwrap_or(1),
                    "detail": it["detail"].as_str().unwrap_or("lsp"),
                    "documentation": it["documentation"]["value"].as_str().or_else(|| it["documentation"].as_str()).unwrap_or("")
                })
            })
            .collect();
        Some(mapped)
    }

    pub fn hover(&self, lang: &str, root: &str, path: &str, code: &str, line: u64, col: u64) -> Option<Vec<String>> {
        let client = self.get_or_start(lang, root).ok()?;
        let uri = path_to_uri(path);
        client.sync_document(&uri, lang, code);
        let eff_col = if col <= 1 { infer_identifier_col(code, line) } else { col };
        let resp = client
            .request_raw(
                "textDocument/hover",
                json!({
                    "textDocument": { "uri": uri },
                    "position": { "line": line.saturating_sub(1), "character": eff_col.saturating_sub(1) }
                }),
                Duration::from_secs(2),
            )
            .ok()?;
        let contents = &resp["result"]["contents"];
        let mut out = Vec::new();
        if let Some(s) = contents.as_str() {
            if !s.trim().is_empty() {
                out.push(s.to_string());
            }
        } else if let Some(s) = contents["value"].as_str() {
            if !s.trim().is_empty() {
                out.push(s.to_string());
            }
        } else if let Some(arr) = contents.as_array() {
            for item in arr {
                if let Some(s) = item.as_str().or_else(|| item["value"].as_str()) {
                    if !s.trim().is_empty() {
                        out.push(s.to_string());
                    }
                }
            }
        }
        if out.is_empty() { None } else { Some(out) }
    }

    pub fn definition(&self, lang: &str, root: &str, path: &str, code: &str, line: u64, col: u64) -> Option<Vec<Value>> {
        let client = self.get_or_start(lang, root).ok()?;
        let uri = path_to_uri(path);
        client.sync_document(&uri, lang, code);
        let eff_col = if col <= 1 { infer_identifier_col(code, line) } else { col };
        let resp = client
            .request_raw(
                "textDocument/definition",
                json!({
                    "textDocument": { "uri": uri },
                    "position": { "line": line.saturating_sub(1), "character": eff_col.saturating_sub(1) }
                }),
                Duration::from_secs(2),
            )
            .ok()?;
        let res = &resp["result"];
        let loc = if let Some(arr) = res.as_array() {
            arr.first()?.clone()
        } else if res.is_object() {
            res.clone()
        } else {
            return None;
        };
        let target_uri = loc["uri"].as_str().or_else(|| loc["targetUri"].as_str())?;
        let target_path = target_uri
            .strip_prefix("file:///")
            .or_else(|| target_uri.strip_prefix("file://"))
            .unwrap_or(target_uri)
            .to_string();
        let start = loc["range"]["start"].as_object().or_else(|| loc["targetSelectionRange"]["start"].as_object())?;
        let ln = start.get("line").and_then(|v| v.as_u64()).unwrap_or(0) + 1;
        let ch = start.get("character").and_then(|v| v.as_u64()).unwrap_or(0) + 1;
        Some(vec![json!({
            "file": target_path,
            "line": ln,
            "column": ch
        })])
    }

    pub fn document_symbols(&self, lang: &str, root: &str, path: &str, code: &str) -> Result<Vec<Value>, String> {
        let client = self.get_or_start(lang, root)?;
        let uri = path_to_uri(path);
        client.sync_document(&uri, lang, code);
        let resp = client.request_raw(
            "textDocument/documentSymbol",
            json!({ "textDocument": { "uri": uri } }),
            Duration::from_secs(6),
        )?;
        let raw = resp["result"].as_array().cloned().unwrap_or_default();
        Ok(normalize_lsp_symbols(&raw, path))
    }

    pub fn references(
        &self,
        lang: &str,
        root: &str,
        path: &str,
        code: &str,
        line: u64,
        col: u64,
    ) -> Result<Vec<Value>, String> {
        let client = self.get_or_start(lang, root)?;
        let uri = path_to_uri(path);
        client.sync_document(&uri, lang, code);
        let eff_col = if col <= 1 {
            infer_identifier_col(code, line)
        } else {
            col
        };
        let params = json!({
            "textDocument": { "uri": uri },
            "position": { "line": line.saturating_sub(1), "character": eff_col.saturating_sub(1) },
            "context": { "includeDeclaration": true }
        });
        let mut resp = client.request_raw("textDocument/references", params.clone(), Duration::from_secs(6))?;
        let mut arr = resp["result"].as_array().cloned().unwrap_or_default();
        // Si le serveur LSP vient tout juste de démarrer (< 6s), il indexe encore le workspace en arrière-plan.
        if arr.is_empty() && client.started_at.elapsed() < Duration::from_secs(6) {
            for _ in 0..2 {
                std::thread::sleep(Duration::from_millis(1500));
                if let Ok(retry) = client.request_raw("textDocument/references", params.clone(), Duration::from_secs(6)) {
                    let retry_arr = retry["result"].as_array().cloned().unwrap_or_default();
                    if !retry_arr.is_empty() {
                        resp = retry;
                        arr = retry_arr;
                        break;
                    }
                }
            }
        }
        let _ = &resp;
        let mut out = Vec::new();
        for loc in arr {
            let Some(target_uri) = loc["uri"].as_str().or_else(|| loc["targetUri"].as_str()) else {
                continue;
            };
            let target_path = target_uri
                .strip_prefix("file:///")
                .or_else(|| target_uri.strip_prefix("file://"))
                .unwrap_or(target_uri)
                .replace('\\', "/");
            let start = &loc["range"]["start"];
            let ln = start["line"].as_u64().unwrap_or(0) + 1;
            let ch = start["character"].as_u64().unwrap_or(0) + 1;
            out.push(json!({
                "file": target_path,
                "line": ln,
                "column": ch
            }));
        }
        Ok(out)
    }

    pub fn diagnostics_for(&self, lang: &str, root: &str, path: &str, code: &str) -> Vec<Value> {
        let Ok(client) = self.get_or_start(lang, root) else {
            return Vec::new();
        };
        let uri = path_to_uri(path);
        client.sync_document(&uri, lang, code);
        let Ok(map) = client.diagnostics.lock() else {
            return Vec::new();
        };
        let Some(diags) = map.get(&uri) else {
            return Vec::new();
        };
        diags
            .iter()
            .filter_map(|d| {
                let msg = d["message"].as_str()?;
                let r = &d["range"];
                let start_line = r["start"]["line"].as_u64().unwrap_or(0) + 1;
                let start_col = r["start"]["character"].as_u64().unwrap_or(0) + 1;
                let end_line = r["end"]["line"].as_u64().unwrap_or(start_line - 1) + 1;
                let end_col = r["end"]["character"].as_u64().unwrap_or(start_col) + 1;
                let severity = d["severity"].as_u64().unwrap_or(1);
                Some(json!({
                    "start_line": start_line,
                    "start_col": start_col,
                    "end_line": end_line,
                    "end_col": end_col,
                    "severity": severity,
                    "message": msg
                }))
            })
            .collect()
    }

    pub fn status_list(&self) -> Vec<Value> {
        let guard = self.clients.lock().ok();
        LSP_CATALOG
            .iter()
            .map(|e| {
                let installed = resolve_lsp_command(e).is_some();
                let running = guard
                    .as_ref()
                    .map(|g| g.keys().any(|(b, _)| b == e.binary))
                    .unwrap_or(false);
                json!({
                    "language": e.language,
                    "display_name": e.display_name,
                    "binary": e.binary,
                    "installed": installed,
                    "running": running,
                    "install_cmd": e.install_cmd
                })
            })
            .collect()
    }

    pub fn install_language(&self, lang: &str) -> Result<String, String> {
        let entry = catalog_for(lang)
            .ok_or_else(|| format!("Aucun serveur LSP connu pour '{}'", lang))?;
        let mut cmd = if cfg!(windows) {
            let mut c = crate::hidden_command("powershell");
            c.args(["-NoProfile", "-NonInteractive", "-Command", entry.install_cmd]);
            c
        } else {
            let mut c = crate::hidden_command("sh");
            c.args(["-c", entry.install_cmd]);
            c
        };
        let out = cmd
            .output()
            .map_err(|e| format!("Échec lancement installation {}: {}", entry.binary, e))?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        if let Some(cache) = PYTHON_PYLSP_CACHE.get() {
            if let Ok(mut guard) = cache.lock() {
                *guard = None;
            }
        }
        if out.status.success() {
            Ok(format!("{} installé avec succès.\n{}", entry.binary, stdout.trim()))
        } else {
            Err(format!("Échec installation {} (code {:?}):\n{}\n{}", entry.binary, out.status.code(), stdout.trim(), stderr.trim()))
        }
    }
}

pub fn infer_identifier_col(code: &str, line_1based: u64) -> u64 {
    let Some(line_str) = code.lines().nth(line_1based.saturating_sub(1) as usize) else {
        return 1;
    };
    const KEYWORDS: &[&str] = &[
        "pub", "crate", "super", "async", "unsafe", "extern", "fn", "struct", "enum",
        "trait", "impl", "type", "const", "static", "mod", "let", "mut", "ref",
        "def", "class", "function", "export", "default", "interface", "var",
    ];
    let bytes = line_str.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &line_str[start..i];
            if KEYWORDS.contains(&word) {
                continue;
            }
            return (start + 1) as u64;
        }
        i += 1;
    }
    1
}

pub fn detect_lang_for_path(path: &str) -> Option<&'static str> {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())?;
    match ext.as_str() {
        "rs" => Some("rust"),
        "py" => Some("python"),
        "ts" | "tsx" => Some("typescript"),
        "js" | "jsx" | "mjs" | "cjs" => Some("javascript"),
        "go" => Some("go"),
        "c" | "cpp" | "cc" | "h" | "hpp" => Some("cpp"),
        _ => None,
    }
}

fn lsp_kind_label(raw: u64) -> &'static str {
    match raw {
        9 | 12 => "function",
        6 => "method",
        11 | 23 => "struct",
        5 => "class",
        10 | 22 => "enum",
        14 => "constant",
        7 | 8 | 13 => "variable",
        1..=4 => "module",
        _ => "other",
    }
}

fn normalize_lsp_symbols(raw: &[Value], file: &str) -> Vec<Value> {
    fn convert_item(v: &Value, file: &str, container: Option<&str>) -> Option<Value> {
        let name = v.get("name")?.as_str()?.to_string();
        let kind_num = v.get("kind").and_then(|k| k.as_u64()).unwrap_or(0);
        let detail = v.get("detail").and_then(|d| d.as_str()).filter(|s| !s.is_empty());
        let range = if v.get("range").is_some() {
            &v["range"]
        } else {
            &v["location"]["range"]
        };
        let start_line = range["start"]["line"].as_u64().unwrap_or(0) + 1;
        let end_line = (range["end"]["line"].as_u64().unwrap_or(0) + 1).max(start_line);
        let sel = if v.get("selectionRange").is_some() { &v["selectionRange"] } else { range };
        let sel_line = sel["start"]["line"].as_u64().unwrap_or(start_line.saturating_sub(1)) + 1;
        let sel_col = sel["start"]["character"].as_u64().unwrap_or(0) + 1;
        let children: Vec<Value> = v
            .get("children")
            .and_then(|c| c.as_array())
            .map(|arr| arr.iter().filter_map(|ch| convert_item(ch, file, Some(&name))).collect())
            .unwrap_or_default();
        Some(json!({
            "name": name,
            "kind": lsp_kind_label(kind_num),
            "detail": detail,
            "container": container.or_else(|| v.get("containerName").and_then(|c| c.as_str())),
            "file": file,
            "start_line": start_line,
            "end_line": end_line,
            "sel_line": sel_line,
            "sel_col": sel_col,
            "children": children
        }))
    }
    raw.iter().filter_map(|v| convert_item(v, file, None)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_resolves_known_languages() {
        assert_eq!(catalog_for("rust").unwrap().binary, "rust-analyzer");
        assert_eq!(catalog_for("go").unwrap().binary, "gopls");
        assert!(catalog_for("unknown_xyz").is_none());
    }

    #[test]
    fn resolve_lsp_command_detects_python_module_or_binary() {
        let py_entry = catalog_for("python").unwrap();
        let resolved = resolve_lsp_command(py_entry);
        // If python + pylsp are installed on host, verify command is valid
        if let Some((bin, args)) = resolved {
            assert!(bin.is_file());
            let name = bin.file_name().unwrap().to_string_lossy().to_lowercase();
            assert!(name.contains("pylsp") || (name.contains("py") && args == vec!["-m", "pylsp"]));
        }
    }

    #[test]
    fn infer_identifier_col_skips_declaration_keywords() {
        let code = "pub struct IndexStore {\n    pub async fn search(&self) {}\n}\n";
        assert_eq!(infer_identifier_col(code, 1), 12); // 'IndexStore'
        assert_eq!(infer_identifier_col(code, 2), 18); // 'search'
    }
}
