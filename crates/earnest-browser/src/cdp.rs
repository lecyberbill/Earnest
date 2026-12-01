//! Client CDP synchrone (WebSocket sur `127.0.0.1` + requêtes HTTP `/json/list` sans dépendance externe).

use serde_json::Value;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};
use tungstenite::{connect, Message, WebSocket};
use tungstenite::stream::MaybeTlsStream;

pub(crate) struct CdpClient {
    ws: WebSocket<MaybeTlsStream<TcpStream>>,
    next_id: u64,
}

impl CdpClient {
    pub(crate) fn connect(ws_url: &str) -> Result<Self, String> {
        let (ws, _) = connect(ws_url).map_err(|e| format!("Connexion WebSocket CDP impossible ({ws_url}): {e}"))?;
        if let MaybeTlsStream::Plain(stream) = ws.get_ref() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(20)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
        }
        Ok(Self { ws, next_id: 1 })
    }

    pub(crate) fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let payload = serde_json::json!({
            "id": id,
            "method": method,
            "params": params,
        });
        self.ws
            .send(Message::Text(payload.to_string()))
            .map_err(|e| format!("Envoi CDP '{method}' impossible: {e}"))?;

        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if Instant::now() > deadline {
                return Err(format!("Timeout CDP sur '{method}'"));
            }
            match self.ws.read() {
                Ok(Message::Text(txt)) => {
                    let Ok(val) = serde_json::from_str::<Value>(&txt) else { continue };
                    if val["id"].as_u64() == Some(id) {
                        if let Some(err) = val.get("error") {
                            return Err(format!("Erreur CDP '{method}': {err}"));
                        }
                        return Ok(val["result"].clone());
                    }
                }
                Ok(Message::Ping(p)) => {
                    let _ = self.ws.send(Message::Pong(p));
                }
                Ok(Message::Close(_)) => return Err("Connexion CDP fermée".to_string()),
                Ok(_) => {}
                Err(e) => return Err(format!("Lecture CDP '{method}' impossible: {e}")),
            }
        }
    }

    pub(crate) fn eval_json(&mut self, expr: &str) -> Result<Value, String> {
        let res = self.call(
            "Runtime.evaluate",
            serde_json::json!({
                "expression": expr,
                "returnByValue": true,
                "awaitPromise": true,
            }),
        )?;
        if let Some(exc) = res.get("exceptionDetails") {
            return Err(format!("Exception JS: {exc}"));
        }
        Ok(res["result"]["value"].clone())
    }
}

/// Effectue un GET HTTP minimal sur `127.0.0.1:<port><path>` pour découvrir les cibles CDP.
pub(crate) fn http_get_local(port: u16, path: &str) -> Result<String, String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .map_err(|e| format!("Port CDP {port} injoignable: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("Écriture HTTP CDP: {e}"))?;

    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 2048];
    let mut header_end: Option<usize> = None;
    let mut content_len: Option<usize> = None;

    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if header_end.is_none() {
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        header_end = Some(pos + 4);
                        let hdr = String::from_utf8_lossy(&buf[..pos]);
                        for line in hdr.lines() {
                            if let Some((k, v)) = line.split_once(':') {
                                if k.trim().eq_ignore_ascii_case("content-length") {
                                    content_len = v.trim().parse::<usize>().ok();
                                }
                            }
                        }
                    }
                }
                if let (Some(h_end), Some(c_len)) = (header_end, content_len) {
                    if buf.len() >= h_end + c_len {
                        let body = &buf[h_end..h_end + c_len];
                        return Ok(String::from_utf8_lossy(body).into_owned());
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut => break,
            Err(e) => return Err(format!("Lecture HTTP CDP: {e}")),
        }
    }

    let raw = String::from_utf8_lossy(&buf);
    let body = raw.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or(&raw);
    Ok(body.to_string())
}

/// Décodeur base64 minimal (sans dépendance) pour `Page.captureScreenshot`.
pub(crate) fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let clean: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    for chunk in clean.chunks(4) {
        if chunk.len() < 4 {
            return Err("Base64 tronqué".to_string());
        }
        let a = val(chunk[0]).ok_or("Base64 invalide")?;
        let b = val(chunk[1]).ok_or("Base64 invalide")?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            let c = val(chunk[2]).ok_or("Base64 invalide")?;
            out.push((b << 4) | (c >> 2));
            if chunk[3] != b'=' {
                let d = val(chunk[3]).ok_or("Base64 invalide")?;
                out.push((c << 6) | d);
            }
        }
    }
    Ok(out)
}
