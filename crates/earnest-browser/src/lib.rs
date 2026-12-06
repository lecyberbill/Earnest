#![forbid(unsafe_code)]
//! `earnest-browser` — Pilotage navigateur natif (Chrome / Edge via CDP) avec snapshot numéroté pour petits modèles.

mod cdp;
mod snapshot;

use cdp::{decode_base64, http_get_local, CdpClient};
use serde_json::Value;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

struct BrowserSession {
    child: Child,
    port: u16,
    visible: bool,
    temp_profile: Option<PathBuf>,
    cdp: CdpClient,
}

impl Drop for BrowserSession {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(dir) = &self.temp_profile {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

static GLOBAL_SESSION: OnceLock<Mutex<Option<BrowserSession>>> = OnceLock::new();

fn session_mutex() -> &'static Mutex<Option<BrowserSession>> {
    GLOBAL_SESSION.get_or_init(|| Mutex::new(None))
}

/// Valide qu'une URL est strictement HTTP ou HTTPS.
pub fn validate_http_url(url: &str) -> Result<(), String> {
    let u = url.trim();
    if u.starts_with("http://") || u.starts_with("https://") {
        Ok(())
    } else {
        Err("Seules les URLs http:// ou https:// sont autorisées.".to_string())
    }
}

/// Localise Edge ou Chrome sur la machine hôte (ou via `EARNEST_BROWSER_BIN`).
pub fn find_browser_binary() -> Option<PathBuf> {
    if let Ok(custom) = std::env::var("EARNEST_BROWSER_BIN") {
        let p = PathBuf::from(custom.trim());
        if p.is_file() {
            return Some(p);
        }
    }
    #[cfg(target_os = "windows")]
    {
        let mut candidates = vec![
            PathBuf::from(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"),
            PathBuf::from(r"C:\Program Files\Microsoft\Edge\Application\msedge.exe"),
            PathBuf::from(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
            PathBuf::from(r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe"),
        ];
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            candidates.push(PathBuf::from(local).join(r"Google\Chrome\Application\chrome.exe"));
        }
        for c in candidates {
            if c.is_file() {
                return Some(c);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        for name in ["google-chrome", "chromium", "chromium-browser", "microsoft-edge"] {
            if let Ok(out) = Command::new("which").arg(name).output() {
                if out.status.success() {
                    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if !s.is_empty() {
                        return Some(PathBuf::from(s));
                    }
                }
            }
        }
    }
    None
}

fn free_local_port() -> Result<u16, String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("Port libre introuvable: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    Ok(port)
}

fn profile_dir() -> PathBuf {
    if let Ok(home) = std::env::var("APPDATA").or_else(|_| std::env::var("HOME")) {
        PathBuf::from(home).join("Earnest").join("browser_profile")
    } else {
        std::env::temp_dir().join("earnest_browser_profile")
    }
}

fn spawn_browser(visible: bool, profile_opt: Option<&Path>) -> Result<BrowserSession, String> {
    let bin = find_browser_binary()
        .ok_or_else(|| "Aucun navigateur Chrome/Edge détecté (définis EARNEST_BROWSER_BIN).".to_string())?;
    let port = free_local_port()?;
    let (profile, temp_profile) = match profile_opt {
        Some(p) => (p.to_path_buf(), None),
        None => {
            let tmp = std::env::temp_dir().join(format!("earnest_cdp_{}_{}", std::process::id(), port));
            (tmp.clone(), Some(tmp))
        }
    };
    let _ = std::fs::create_dir_all(&profile);

    let mut cmd = Command::new(&bin);
    cmd.arg(format!("--remote-debugging-port={port}"))
        .arg("--remote-allow-origins=*")
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg("--no-first-run")
        .arg("--no-default-browser-check")
        .arg("about:blank")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if !visible {
        cmd.arg("--headless=new");
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }

    let mut child = cmd.spawn().map_err(|e| format!("Échec lancement {}: {e}", bin.display()))?;

    let deadline = Instant::now() + Duration::from_secs(12);
    let mut ws_url = None;
    let mut last_err = String::new();
    while Instant::now() < deadline {
        if let Ok(Some(st)) = child.try_wait() {
            return Err(format!("Navigateur {} fermé prématurément ({st})", bin.display()));
        }
        match http_get_local(port, "/json/list") {
            Ok(body) => match serde_json::from_str::<Value>(&body) {
                Ok(Value::Array(targets)) => {
                    let page_target = targets
                        .iter()
                        .find(|t| {
                            t["type"] == "page"
                                && t["url"]
                                    .as_str()
                                    .is_some_and(|u| !u.starts_with("edge://") && !u.starts_with("chrome://"))
                        })
                        .or_else(|| targets.iter().find(|t| t["type"] == "page"));
                    if let Some(t) = page_target {
                        if let Some(u) = t["webSocketDebuggerUrl"].as_str() {
                            ws_url = Some(u.to_string());
                            break;
                        }
                    } else {
                        last_err = format!("no page target in {} targets", targets.len());
                    }
                }
                Ok(_) => last_err = format!("non-array JSON: {}", &body[..body.len().min(120)]),
                Err(e) => last_err = format!("JSON parse err: {e}; body={}", &body[..body.len().min(120)]),
            },
            Err(e) => last_err = e,
        }
        std::thread::sleep(Duration::from_millis(150));
    }

    let Some(ws) = ws_url else {
        let _ = child.kill();
        return Err(format!("Timeout en attendant le port DevTools CDP ({bin:?} port={port}: {last_err})"));
    };

    let mut cdp = CdpClient::connect(&ws)?;
    let _ = cdp.call("Page.enable", serde_json::json!({}));
    let _ = cdp.call("Runtime.enable", serde_json::json!({}));

    Ok(BrowserSession {
        child,
        port,
        visible,
        temp_profile,
        cdp,
    })
}

fn ensure_session(guard: &mut Option<BrowserSession>, visible: bool) -> Result<&mut BrowserSession, String> {
    let needs_recreate = match guard {
        Some(s) => s.visible != visible || s.child.try_wait().ok().flatten().is_some(),
        None => true,
    };
    if needs_recreate {
        let _ = guard.take();
        let prof = if visible { Some(profile_dir()) } else { None };
        *guard = Some(spawn_browser(visible, prof.as_deref())?);
    }
    guard.as_mut().ok_or_else(|| "Session navigateur indisponible".to_string())
}

fn wait_for_ready(cdp: &mut CdpClient, timeout_ms: u64) {
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    while Instant::now() < deadline {
        if let Ok(v) = cdp.eval_json("document.readyState") {
            if v.as_str() == Some("complete") {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    std::thread::sleep(Duration::from_millis(350));
}

/// Ouvre `url` dans la session navigateur et renvoie un snapshot numéroté pour LLM.
pub fn browser_open(url: &str, visible: bool) -> Result<Value, String> {
    validate_http_url(url)?;
    let mut guard = session_mutex().lock().map_err(|_| "Verrou navigateur corrompu".to_string())?;
    let sess = ensure_session(&mut guard, visible)?;
    let _ = sess.cdp.call("Page.navigate", serde_json::json!({ "url": url }));
    wait_for_ready(&mut sess.cdp, 8_000);
    let snap = sess.cdp.eval_json(snapshot::SNAPSHOT_JS)?;
    Ok(serde_json::json!({
        "status": "ok",
        "port": sess.port,
        "visible": sess.visible,
        "snapshot": snap,
    }))
}

/// Clique sur un élément (`ref_id` numérique ou sélecteur CSS) puis renvoie le nouveau snapshot.
pub fn browser_click(target: &str) -> Result<Value, String> {
    let t = target.trim();
    if t.is_empty() {
        return Err("Paramètre 'target' (numéro ref_id ou sélecteur CSS) requis.".to_string());
    }
    let mut guard = session_mutex().lock().map_err(|_| "Verrou navigateur corrompu".to_string())?;
    let sess = guard
        .as_mut()
        .ok_or_else(|| "Aucune session ouverte : appelle d'abord `browser_open`.".to_string())?;
    let res = sess.cdp.eval_json(&snapshot::click_js(t))?;
    if res["ok"].as_bool() != Some(true) {
        return Err(res["error"].as_str().unwrap_or("Échec clic").to_string());
    }
    wait_for_ready(&mut sess.cdp, 4_000);
    let snap = sess.cdp.eval_json(snapshot::SNAPSHOT_JS)?;
    Ok(serde_json::json!({ "status": "ok", "action": res, "snapshot": snap }))
}

/// Saisit du texte dans un champ (`ref_id` ou sélecteur CSS) et soumet optionnellement.
pub fn browser_type(target: &str, text: &str, submit: bool) -> Result<Value, String> {
    let t = target.trim();
    if t.is_empty() {
        return Err("Paramètre 'target' requis.".to_string());
    }
    let mut guard = session_mutex().lock().map_err(|_| "Verrou navigateur corrompu".to_string())?;
    let sess = guard
        .as_mut()
        .ok_or_else(|| "Aucune session ouverte : appelle d'abord `browser_open`.".to_string())?;
    let res = sess.cdp.eval_json(&snapshot::type_js(t, text, submit))?;
    if res["ok"].as_bool() != Some(true) {
        return Err(res["error"].as_str().unwrap_or("Échec saisie").to_string());
    }
    if submit {
        wait_for_ready(&mut sess.cdp, 5_000);
    }
    let snap = sess.cdp.eval_json(snapshot::SNAPSHOT_JS)?;
    Ok(serde_json::json!({ "status": "ok", "action": res, "snapshot": snap }))
}

/// Capture une image PNG de la page courante et l'écrit dans `out_path`.
pub fn browser_screenshot(out_path: &Path) -> Result<u64, String> {
    let mut guard = session_mutex().lock().map_err(|_| "Verrou navigateur corrompu".to_string())?;
    let sess = guard
        .as_mut()
        .ok_or_else(|| "Aucune session ouverte : appelle d'abord `browser_open`.".to_string())?;
    let res = sess.cdp.call("Page.captureScreenshot", serde_json::json!({ "format": "png" }))?;
    let b64 = res["data"]
        .as_str()
        .ok_or_else(|| "Capture vide reçue du navigateur".to_string())?;
    let bytes = decode_base64(b64)?;
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    std::fs::write(out_path, &bytes)
        .map_err(|e| format!("Écriture capture impossible ({}): {e}", out_path.display()))?;
    Ok(bytes.len() as u64)
}

/// Ferme proprement la session navigateur active.
pub fn browser_close() -> Result<(), String> {
    let mut guard = session_mutex().lock().map_err(|_| "Verrou navigateur corrompu".to_string())?;
    let _ = guard.take();
    Ok(())
}

/// Fait défiler la page courante (`down`, `up`, `top`, `bottom`) et renvoie le snapshot mis à jour.
pub fn browser_scroll(direction: &str, pixels: i64) -> Result<Value, String> {
    let mut guard = session_mutex().lock().map_err(|_| "Verrou navigateur corrompu".to_string())?;
    let sess = guard
        .as_mut()
        .ok_or_else(|| "Aucune session ouverte : appelle d'abord `browser_open`.".to_string())?;
    let px = pixels.clamp(50, 5000);
    let js = match direction.trim().to_lowercase().as_str() {
        "up" => format!("(() => {{ window.scrollBy(0, -{px}); return {{ scrollY: window.scrollY, scrollHeight: document.body.scrollHeight }}; }})()"),
        "top" => "(() => { window.scrollTo(0, 0); return { scrollY: window.scrollY, scrollHeight: document.body.scrollHeight }; })()".to_string(),
        "bottom" => "(() => { window.scrollTo(0, document.body.scrollHeight); return { scrollY: window.scrollY, scrollHeight: document.body.scrollHeight }; })()".to_string(),
        _ => format!("(() => {{ window.scrollBy(0, {px}); return {{ scrollY: window.scrollY, scrollHeight: document.body.scrollHeight }}; }})()"),
    };
    let scroll_pos = sess.cdp.eval_json(&js)?;
    std::thread::sleep(Duration::from_millis(250));
    let snap = sess.cdp.eval_json(snapshot::SNAPSHOT_JS)?;
    Ok(serde_json::json!({ "status": "ok", "scroll": scroll_pos, "snapshot": snap }))
}

/// Attend l'apparition d'un sélecteur CSS (ou une durée en ms) puis renvoie le snapshot.
pub fn browser_wait(selector: Option<&str>, timeout_ms: u64) -> Result<Value, String> {
    let mut guard = session_mutex().lock().map_err(|_| "Verrou navigateur corrompu".to_string())?;
    let sess = guard
        .as_mut()
        .ok_or_else(|| "Aucune session ouverte : appelle d'abord `browser_open`.".to_string())?;
    let ms = timeout_ms.clamp(100, 15_000);
    let sel = selector.map(str::trim).filter(|s| !s.is_empty());
    let mut found = sel.is_none();
    if let Some(s) = sel {
        let escaped = serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string());
        let check_js = format!("document.querySelector({escaped}) !== null");
        let deadline = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < deadline {
            if let Ok(v) = sess.cdp.eval_json(&check_js) {
                if v.as_bool() == Some(true) {
                    found = true;
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        if !found {
            return Err(format!("browser_wait: sélecteur '{}' introuvable après {} ms", s, ms));
        }
    } else {
        std::thread::sleep(Duration::from_millis(ms));
    }
    let snap = sess.cdp.eval_json(snapshot::SNAPSHOT_JS)?;
    Ok(serde_json::json!({ "status": "ok", "found": found, "snapshot": snap }))
}

/// Exécute une expression JavaScript dans l'onglet actif et retourne son résultat JSON.
pub fn browser_eval(script: &str) -> Result<Value, String> {
    let s = script.trim();
    if s.is_empty() {
        return Err("Paramètre 'script' requis.".to_string());
    }
    let mut guard = session_mutex().lock().map_err(|_| "Verrou navigateur corrompu".to_string())?;
    let sess = guard
        .as_mut()
        .ok_or_else(|| "Aucune session ouverte : appelle d'abord `browser_open`.".to_string())?;
    let result = sess.cdp.eval_json(s)?;
    Ok(serde_json::json!({ "status": "ok", "result": result }))
}

/// Fallback headless ponctuel pour `web_fetch` sur les pages SPA rendues en JavaScript.
pub fn fetch_rendered_text(url: &str, max_chars: usize) -> Result<Value, String> {
    validate_http_url(url)?;
    let mut sess = spawn_browser(false, None)?;
    let _ = sess.cdp.call("Page.navigate", serde_json::json!({ "url": url }));
    wait_for_ready(&mut sess.cdp, 8_000);
    let snap = sess.cdp.eval_json(snapshot::SNAPSHOT_JS)?;
    let raw_text = snap["text"].as_str().unwrap_or("");
    let truncated = raw_text.chars().count() > max_chars;
    let content: String = raw_text.chars().take(max_chars).collect();
    Ok(serde_json::json!({
        "title": snap["title"].as_str().unwrap_or(""),
        "url": snap["url"].as_str().unwrap_or(url),
        "truncated": truncated,
        "content": content,
    }))
}
