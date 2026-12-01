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
    cdp: CdpClient,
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

fn spawn_browser(visible: bool, profile: &Path) -> Result<BrowserSession, String> {
    let bin = find_browser_binary()
        .ok_or_else(|| "Aucun navigateur Chrome/Edge détecté (définis EARNEST_BROWSER_BIN).".to_string())?;
    let port = free_local_port()?;
    let _ = std::fs::create_dir_all(profile);

    let mut cmd = Command::new(&bin);
    cmd.arg(format!("--remote-debugging-port={port}"))
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg("--no-first-run")
        .arg("--no-default-browser-check")
        .arg("--disable-gpu")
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
    while Instant::now() < deadline {
        if let Ok(body) = http_get_local(port, "/json/list") {
            if let Ok(Value::Array(targets)) = serde_json::from_str::<Value>(&body) {
                if let Some(t) = targets.iter().find(|t| t["type"] == "page") {
                    if let Some(u) = t["webSocketDebuggerUrl"].as_str() {
                        ws_url = Some(u.to_string());
                        break;
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(150));
    }

    let Some(ws) = ws_url else {
        let _ = child.kill();
        return Err("Timeout en attendant le port DevTools CDP".to_string());
    };

    let mut cdp = CdpClient::connect(&ws)?;
    let _ = cdp.call("Page.enable", serde_json::json!({}));
    let _ = cdp.call("Runtime.enable", serde_json::json!({}));

    Ok(BrowserSession {
        child,
        port,
        visible,
        cdp,
    })
}

fn ensure_session(guard: &mut Option<BrowserSession>, visible: bool) -> Result<&mut BrowserSession, String> {
    let needs_recreate = match guard {
        Some(s) => s.visible != visible || s.child.try_wait().ok().flatten().is_some(),
        None => true,
    };
    if needs_recreate {
        if let Some(mut old) = guard.take() {
            let _ = old.child.kill();
            let _ = old.child.wait();
        }
        *guard = Some(spawn_browser(visible, &profile_dir())?);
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
    if let Some(mut sess) = guard.take() {
        let _ = sess.child.kill();
        let _ = sess.child.wait();
    }
    Ok(())
}

/// Fallback headless ponctuel pour `web_fetch` sur les pages SPA rendues en JavaScript.
pub fn fetch_rendered_text(url: &str, max_chars: usize) -> Result<Value, String> {
    validate_http_url(url)?;
    let tmp_prof = std::env::temp_dir().join(format!("earnest_cdp_fetch_{}", std::process::id()));
    let mut sess = spawn_browser(false, &tmp_prof)?;
    let res = (|| -> Result<Value, String> {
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
    })();
    let _ = sess.child.kill();
    let _ = sess.child.wait();
    let _ = std::fs::remove_dir_all(&tmp_prof);
    res
}
