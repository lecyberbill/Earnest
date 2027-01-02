use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;

static OLLAMA_THINK_CAPS: OnceLock<Mutex<HashMap<String, Value>>> = OnceLock::new();
static OLLAMA_SAFE_NUM_CTX: OnceLock<Mutex<HashMap<(String, String), u64>>> = OnceLock::new();
pub static CANCEL_LLM: AtomicBool = AtomicBool::new(false);

fn cached_ollama_num_ctx(base_url: &str, model: &str) -> Option<u64> {
    OLLAMA_SAFE_NUM_CTX
        .get()
        .and_then(|m| m.lock().ok())
        .and_then(|map| map.get(&(base_url.to_string(), model.to_string())).copied())
}

fn store_ollama_num_ctx(base_url: &str, model: &str, num_ctx: u64) {
    let lock = OLLAMA_SAFE_NUM_CTX.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(mut map) = lock.lock() {
        map.insert((base_url.to_string(), model.to_string()), num_ctx);
    }
}

fn is_ollama_oom_error(status: u16, body: &str) -> bool {
    if status != 500 && status != 503 {
        return false;
    }
    let low = body.to_ascii_lowercase();
    [
        "out of memory",
        "failed to allocate",
        "cudamalloc",
        "hipmalloc",
        "unable to allocate",
        "insufficient memory",
        "vram",
        "memory fitting",
        "llama-server process has terminated",
        "llama-server startup failed",
    ]
    .iter()
    .any(|needle| low.contains(needle))
}

fn next_smaller_num_ctx(cur: u64) -> Option<u64> {
    if cur > 131072 {
        Some(131072)
    } else if cur > 65536 {
        Some(65536)
    } else if cur > 32768 {
        Some(32768)
    } else if cur > 16384 {
        Some(16384)
    } else if cur > 8192 {
        Some(8192)
    } else {
        None
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub images: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatResponse {
    pub content: String,
    pub tool_calls: Vec<ToolCallItem>,
    pub prompt_tokens: usize,
    pub completion_tokens: usize,
    pub total_tokens: usize,
    pub reasoning_content: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCallItem {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

pub struct LLMClient {
    client: Client,
    pub provider_type: String,
    pub base_url: String,
    pub model: String,
    pub api_key: Option<String>,
}

impl LLMClient {
    pub fn new(provider_type: &str, base_url: &str, model: &str, api_key: Option<String>) -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(300))
            .build()
            .unwrap_or_else(|_| Client::new());

        Self {
            client,
            provider_type: provider_type.to_string(),
            base_url: base_url.trim_end_matches('/').to_string(),
            model: model.to_string(),
            api_key,
        }
    }

    pub fn ping(&self) -> Result<u128, String> {
        let start = std::time::Instant::now();
        let ping_url = if self.provider_type == "ollama" {
            format!("{}/api/tags", self.base_url)
        } else {
            openai_v1_url(&self.base_url, "/models")
        };

        let mut req = self.client.get(&ping_url);
        if let Some(key) = &self.api_key {
            req = req.header("Authorization", format!("Bearer {}", key));
        }

        match req.send() {
            Ok(res) if res.status().is_success() => Ok(start.elapsed().as_millis()),
            Ok(res) => Err(format!("Statut HTTP non valide : {}", res.status())),
            Err(e) => Err(e.to_string()),
        }
    }

    fn resolve_ollama_think(&self, effort: &str) -> Value {
        let eff = effort.trim().to_lowercase();
        if matches!(eff.as_str(), "off" | "none" | "false" | "") {
            return serde_json::json!(false);
        }
        let cache = OLLAMA_THINK_CAPS.get_or_init(|| Mutex::new(HashMap::new()));
        let key = format!("{}|{}", self.base_url.trim_end_matches('/'), self.model);
        let cached_vals: Option<Vec<String>> = cache
            .lock()
            .ok()
            .and_then(|guard| guard.get(&key).and_then(|v| v.as_array()).map(|arr| {
                arr.iter().filter_map(|x| x.as_str().map(|s| s.to_lowercase())).collect()
            }));
        let vals = match cached_vals {
            Some(v) => v,
            None => {
                let show_url = format!("{}/api/show", self.base_url.trim_end_matches('/'));
                let mut found = Vec::new();
                if let Ok(resp) = self.client.post(&show_url).json(&serde_json::json!({ "model": self.model })).send() {
                    if let Ok(data) = resp.json::<Value>() {
                        if let Some(values) = data["thinking"]["values"].as_array() {
                            for v in values {
                                if let Some(s) = v.as_str() {
                                    found.push(s.to_lowercase());
                                }
                            }
                        }
                    }
                }
                if let Ok(mut guard) = cache.lock() {
                    guard.insert(key, serde_json::json!(found));
                }
                found
            }
        };
        if vals.is_empty() {
            return serde_json::json!(true);
        }
        let tier = if eff == "on" || eff == "true" { "low" } else { eff.as_str() };
        if vals.iter().any(|v| v == tier) {
            serde_json::json!(tier)
        } else if matches!(tier, "xhigh" | "max") && vals.iter().any(|v| v == "high") {
            serde_json::json!("high")
        } else if vals.iter().any(|v| v == "medium") && matches!(tier, "low" | "medium" | "high") {
            serde_json::json!("medium")
        } else {
            serde_json::json!(true)
        }
    }

    pub fn chat_completion(
        &self,
        messages: &[ChatMessage],
        tools: Option<&[Value]>,
    ) -> Result<ChatResponse, String> {
        self.chat_completion_stream(messages, tools, "off", &mut |_, _| {})
    }

    pub fn chat_completion_stream(
        &self,
        messages: &[ChatMessage],
        tools: Option<&[Value]>,
        think_effort: &str,
        on_token: &mut dyn FnMut(&str, &str),
    ) -> Result<ChatResponse, String> {
        if self.provider_type == "ollama" {
            self.chat_ollama(messages, tools, think_effort, on_token)
        } else {
            self.chat_openai(messages, tools, think_effort, on_token)
        }
    }

    fn chat_ollama(
        &self,
        messages: &[ChatMessage],
        tools: Option<&[Value]>,
        think_effort: &str,
        on_token: &mut dyn FnMut(&str, &str),
    ) -> Result<ChatResponse, String> {
        let url = format!("{}/api/chat", self.base_url);
        let think_val = self.resolve_ollama_think(think_effort);
        let env_num_ctx: Option<u64> = std::env::var("EARNEST_OLLAMA_NUM_CTX")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|&v| v >= 2048);
        let mut num_ctx = env_num_ctx
            .unwrap_or_else(|| cached_ollama_num_ctx(&self.base_url, &self.model).unwrap_or(131072));
        let num_predict: i64 = std::env::var("EARNEST_OLLAMA_NUM_PREDICT")
            .ok()
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(-1);

        let resp = loop {
            let mut body = serde_json::json!({
                "model": self.model,
                "messages": messages,
                "stream": true,
                "think": think_val,
                "options": {
                    "num_predict": num_predict,
                    "num_ctx": num_ctx
                }
            });

            if think_val != serde_json::json!(false) {
                body["preserve_thinking"] = serde_json::json!(true);
            }
            if let Some(t) = tools {
                if !t.is_empty() {
                    body["tools"] = serde_json::json!(t);
                }
            }

            let resp = self.client.post(&url)
                .json(&body)
                .send()
                .map_err(|e| format!("Erreur réseau Ollama: {}", e))?;

            if resp.status().is_success() {
                break resp;
            }
            let status = resp.status();
            let err_body = resp.text().unwrap_or_default();
            if env_num_ctx.is_none() && is_ollama_oom_error(status.as_u16(), &err_body) {
                if let Some(smaller) = next_smaller_num_ctx(num_ctx) {
                    store_ollama_num_ctx(&self.base_url, &self.model, smaller);
                    num_ctx = smaller;
                    continue;
                }
            }
            return Err(format!("Erreur Ollama statut {}", status));
        };

        let reader = BufReader::new(resp);
        let mut cleaner = stream_cleaner::StreamCleaner::new();
        let mut content = String::new();
        let mut thinking_buf = String::new();
        let mut tool_calls = Vec::new();
        let mut prompt_tokens = 0usize;
        let mut completion_tokens = 0usize;
        let mut done_reason = String::new();

        for line in reader.lines() {
            if CANCEL_LLM.load(Ordering::SeqCst) {
                return Err("⏹️ Stream annulé par l'utilisateur.".to_string());
            }
            let line = line.map_err(|e| format!("Erreur lecture stream Ollama: {}", e))?;
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let data: Value = match serde_json::from_str(trimmed) {
                Ok(v) => v,
                Err(_) => continue,
            };
            let msg = &data["message"];
            if let Some(think_chunk) = msg["thinking"].as_str() {
                if !think_chunk.is_empty() {
                    on_token("thinking", think_chunk);
                    thinking_buf.push_str(think_chunk);
                }
            }
            if let Some(chunk) = msg["content"].as_str() {
                let out = cleaner.push(chunk);
                if !out.thought.is_empty() {
                    on_token("thinking", &out.thought);
                    thinking_buf.push_str(&out.thought);
                }
                if !out.visible.is_empty() {
                    on_token("content", &out.visible);
                    content.push_str(&out.visible);
                }
            }
            if let Some(arr) = msg["tool_calls"].as_array() {
                for call in arr {
                    let func = &call["function"];
                    let name = func["name"].as_str().unwrap_or("").to_string();
                    let raw = &func["arguments"];
                    let args = if let Some(s) = raw.as_str() {
                        parse_tool_args_with_repair(&name, s, "")
                    } else {
                        raw.clone()
                    };
                    let call_id = format!("call_{}", &uuid::Uuid::new_v4().to_string().replace('-', "")[..8]);
                    tool_calls.push(ToolCallItem { id: call_id, name, arguments: args });
                }
            }
            if data["done"].as_bool().unwrap_or(false) {
                prompt_tokens = data["prompt_eval_count"].as_u64().unwrap_or(0) as usize;
                completion_tokens = data["eval_count"].as_u64().unwrap_or(0) as usize;
                done_reason = data["done_reason"].as_str().unwrap_or("").to_string();
            }
        }

        if tool_calls.is_empty() && !done_reason.is_empty() && done_reason != "stop" {
            println!("  ⚠️ [OLLAMA] Réponse sans tool_call (done_reason={})", done_reason);
        }

        Ok(ChatResponse {
            content,
            tool_calls,
            prompt_tokens,
            completion_tokens,
            total_tokens: prompt_tokens + completion_tokens,
            reasoning_content: if thinking_buf.is_empty() { None } else { Some(thinking_buf) },
        })
    }

    fn chat_openai(
        &self,
        messages: &[ChatMessage],
        tools: Option<&[Value]>,
        think_effort: &str,
        on_token: &mut dyn FnMut(&str, &str),
    ) -> Result<ChatResponse, String> {
        let url = openai_v1_url(&self.base_url, "/chat/completions");
        let url_low = self.base_url.to_lowercase();
        let model_low = self.model.to_lowercase();
        let is_deepseek = url_low.contains("deepseek") || model_low.contains("deepseek");

        let mut openai_messages: Vec<Value> = Vec::with_capacity(messages.len());
        for m in messages {
            if let Some(imgs) = &m.images {
                if !imgs.is_empty() {
                    let mut parts = vec![serde_json::json!({ "type": "text", "text": m.content })];
                    for b64 in imgs {
                        if is_deepseek {
                            let key = self.api_key.as_deref().unwrap_or("");
                            let file_id = upload_deepseek_file(&self.client, &self.base_url, key, b64)?;
                            parts.push(serde_json::json!({
                                "type": "file",
                                "file": { "file_id": file_id }
                            }));
                        } else {
                            parts.push(serde_json::json!({
                                "type": "image_url",
                                "image_url": { "url": format!("data:image/png;base64,{}", b64) }
                            }));
                        }
                    }
                    openai_messages.push(serde_json::json!({ "role": m.role, "content": parts }));
                    continue;
                }
            }
            openai_messages.push(serde_json::json!({ "role": m.role, "content": m.content }));
        }
        let mut body = serde_json::json!({
            "model": self.model,
            "messages": openai_messages,
            "temperature": 0.2,
            "stream": true,
            "stream_options": { "include_usage": true }
        });

        apply_openai_reasoning_effort(&mut body, &url_low, think_effort);

        if let Some(t) = tools {
            if !t.is_empty() {
                body["tools"] = serde_json::json!(t);
            }
        }

        let mut req = self.client.post(&url).json(&body);
        if let Some(key) = &self.api_key {
            req = req.header("Authorization", format!("Bearer {}", key));
        }

        let resp = req.send().map_err(|e| format!("Erreur réseau OpenAI: {}", e))?;
        if !resp.status().is_success() {
            return Err(format!("Erreur OpenAI statut {}", resp.status()));
        }

        let reader = BufReader::new(resp);
        let mut cleaner = stream_cleaner::StreamCleaner::new();
        let mut content = String::new();
        let mut reasoning = String::new();
        let mut finish_reason = String::new();
        let mut prompt_tokens = 0usize;
        let mut completion_tokens = 0usize;
        // index -> (id, name, arguments_buffer)
        let mut tc_acc: std::collections::BTreeMap<usize, (String, String, String)> = std::collections::BTreeMap::new();

        for line in reader.lines() {
            if CANCEL_LLM.load(Ordering::SeqCst) {
                return Err("⏹️ Stream annulé par l'utilisateur.".to_string());
            }
            let line = line.map_err(|e| format!("Erreur lecture stream OpenAI: {}", e))?;
            let trimmed = line.trim();
            if trimmed.is_empty() || !trimmed.starts_with("data:") {
                continue;
            }
            let payload_str = trimmed.trim_start_matches("data:").trim();
            if payload_str == "[DONE]" {
                break;
            }
            let data: Value = match serde_json::from_str(payload_str) {
                Ok(v) => v,
                Err(_) => continue,
            };
            if let Some(usage) = data.get("usage").filter(|u| !u.is_null()) {
                prompt_tokens = usage["prompt_tokens"].as_u64().unwrap_or(prompt_tokens as u64) as usize;
                completion_tokens = usage["completion_tokens"].as_u64().unwrap_or(completion_tokens as u64) as usize;
            }
            let choice0 = &data["choices"][0];
            if let Some(fr) = choice0["finish_reason"].as_str() {
                if !fr.is_empty() {
                    finish_reason = fr.to_string();
                }
            }
            let delta = &choice0["delta"];
            if let Some(rc) = delta["reasoning_content"].as_str() {
                if !rc.is_empty() {
                    on_token("thinking", rc);
                    reasoning.push_str(rc);
                }
            }
            if let Some(c) = delta["content"].as_str() {
                let out = cleaner.push(c);
                if !out.thought.is_empty() {
                    on_token("thinking", &out.thought);
                    reasoning.push_str(&out.thought);
                }
                if !out.visible.is_empty() {
                    on_token("content", &out.visible);
                    content.push_str(&out.visible);
                }
            }
            if let Some(arr) = delta["tool_calls"].as_array() {
                for tc in arr {
                    let idx = tc["index"].as_u64().unwrap_or(0) as usize;
                    let entry = tc_acc.entry(idx).or_insert_with(|| (String::new(), String::new(), String::new()));
                    if let Some(id) = tc["id"].as_str() {
                        if !id.is_empty() { entry.0 = id.to_string(); }
                    }
                    if let Some(name) = tc["function"]["name"].as_str() {
                        entry.1.push_str(name);
                    }
                    if let Some(args_part) = tc["function"]["arguments"].as_str() {
                        entry.2.push_str(args_part);
                    }
                }
            }
        }

        if finish_reason == "length" {
            println!("  ⚠️ [OPENAI] Réponse tronquée (finish_reason=length)");
        }

        let mut tool_calls = Vec::new();
        for (_idx, (call_id, name, raw_args)) in tc_acc {
            let parsed_args = parse_tool_args_with_repair(&name, &raw_args, &finish_reason);
            let final_id = if call_id.is_empty() { "call_gen".to_string() } else { call_id };
            tool_calls.push(ToolCallItem { id: final_id, name, arguments: parsed_args });
        }

        Ok(ChatResponse {
            content,
            tool_calls,
            prompt_tokens,
            completion_tokens,
            total_tokens: prompt_tokens + completion_tokens,
            reasoning_content: if reasoning.is_empty() { None } else { Some(reasoning) },
        })
    }
}

/// Parse les arguments JSON d'un appel d'outil avec réparation chirurgicale via `json-repair`
/// si `serde_json` échoue (sauf pour un `write_code` tronqué par `finish_reason=length`, afin
/// de ne jamais écrire un fichier tronqué).
pub fn parse_tool_args_with_repair(name: &str, raw_args: &str, finish_reason: &str) -> Value {
    let trimmed = raw_args.trim();
    if trimmed.is_empty() {
        return serde_json::json!({});
    }
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        return v;
    }
    if !(finish_reason == "length" && name == "write_code") {
        let repaired = json_repair::repair(trimmed);
        if let Ok(v) = serde_json::from_str::<Value>(&repaired) {
            if v.is_object() {
                println!(
                    "  🩹 [JSON-REPAIR] Arguments réparés pour '{}' ({} -> {} chars)",
                    name,
                    raw_args.len(),
                    repaired.len()
                );
                return v;
            }
        }
    }
    println!(
        "  ⚠️ [OPENAI] Tool '{}' arguments tronqués (finish_reason={}, {} chars)",
        name,
        finish_reason,
        raw_args.len()
    );
    serde_json::json!({
        "__truncated_error": format!(
            "Arguments JSON tronqués ({} chars, finish_reason={}). Utilise stage_only: true et écris UN seul fichier à la fois.",
            raw_args.len(),
            finish_reason
        )
    })
}

fn decode_base64_simple(input: &str) -> Result<Vec<u8>, String> {
    let raw = input
        .trim()
        .split_once(";base64,")
        .map(|(_, b64)| b64)
        .unwrap_or(input.trim());
    let mut out = Vec::with_capacity(raw.len() * 3 / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in raw.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            break;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return Err(format!("Caractère base64 invalide: {}", b as char)),
        };
        buf = (buf << 6) | (val as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Ok(out)
}

fn build_deepseek_multipart_body(boundary: &str, bytes: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(bytes.len() + 384);
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"purpose\"\r\n\r\nuser_data\r\n\
             --{boundary}\r\nContent-Disposition: form-data; name=\"expires_after[anchor]\"\r\n\r\ncreated_at\r\n\
             --{boundary}\r\nContent-Disposition: form-data; name=\"expires_after[seconds]\"\r\n\r\n86400\r\n\
             --{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"screenshot.png\"\r\n\
             Content-Type: image/png\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

fn upload_deepseek_file(
    client: &Client,
    base_url: &str,
    api_key: &str,
    b64: &str,
) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    static FILE_CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();

    let clean_base = base_url.trim_end_matches('/').trim_end_matches("/v1");
    let mut hasher = Sha256::new();
    hasher.update(clean_base.as_bytes());
    hasher.update(b":");
    hasher.update(b64.as_bytes());
    let cache_key = format!("{:x}", hasher.finalize());

    let cache = FILE_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(id) = guard.get(&cache_key) {
            return Ok(id.clone());
        }
    }

    let bytes = decode_base64_simple(b64)?;
    let boundary = format!("----EarnestBoundary{}", uuid::Uuid::new_v4().simple());
    let body = build_deepseek_multipart_body(&boundary, &bytes);
    let url = format!("{}/files", clean_base);

    let mut req = client
        .post(&url)
        .header(
            "Content-Type",
            format!("multipart/form-data; boundary={}", boundary),
        )
        .body(body);
    if !api_key.is_empty() {
        req = req.header("Authorization", format!("Bearer {}", api_key));
    }

    let resp = req
        .send()
        .map_err(|e| format!("Erreur réseau DeepSeek /files: {}", e))?;
    let status = resp.status();
    let text = resp.text().unwrap_or_default();
    if !status.is_success() {
        return Err(format!("Erreur DeepSeek /files statut {}: {}", status, text));
    }
    let json: Value = serde_json::from_str(&text)
        .map_err(|e| format!("Réponse DeepSeek /files JSON invalide: {}", e))?;
    let file_id = json["id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("DeepSeek /files sans id: {}", text))?
        .to_string();

    if let Ok(mut guard) = cache.lock() {
        guard.insert(cache_key, file_id.clone());
    }
    Ok(file_id)
}

#[cfg(test)]
mod tests {
    use super::{build_deepseek_multipart_body, decode_base64_simple, parse_tool_args_with_repair};

    #[test]
    fn repairs_trailing_comma_and_fences_in_tool_args() {
        let raw = "```json\n{\"path\": \"src/lib.rs\", \"start_line\": 1,}\n```";
        let v = parse_tool_args_with_repair("read_file", raw, "stop");
        assert_eq!(v["path"], "src/lib.rs");
        assert_eq!(v["start_line"], 1);
    }

    #[test]
    fn repairs_truncated_readonly_tool_args() {
        let raw = r#"{"query": "repair_structural", "root_path": "src"#;
        let v = parse_tool_args_with_repair("grep_search", raw, "length");
        assert_eq!(v["query"], "repair_structural");
        assert_eq!(v["root_path"], "src");
    }

    #[test]
    fn rejects_length_truncated_write_code_to_avoid_partial_files() {
        let raw = r#"{"target_file": "src/lib.rs", "patch": "fn main() {"#;
        let v = parse_tool_args_with_repair("write_code", raw, "length");
        assert!(v.get("__truncated_error").is_some());
    }

    #[test]
    fn decodes_base64_with_optional_data_url_prefix() {
        assert_eq!(decode_base64_simple("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(
            decode_base64_simple("data:image/png;base64,aGVsbG8=").unwrap(),
            b"hello"
        );
        assert!(decode_base64_simple("invalid!").is_err());
    }

    #[test]
    fn builds_deepseek_multipart_with_purpose_before_file() {
        let body = build_deepseek_multipart_body("B123", b"\x89PNG");
        let s = String::from_utf8_lossy(&body);
        let p_pos = s.find("name=\"purpose\"").unwrap();
        let f_pos = s.find("name=\"file\"").unwrap();
        assert!(p_pos < f_pos);
        assert!(s.contains("user_data"));
        assert!(s.contains("name=\"expires_after[anchor]\""));
        assert!(s.contains("created_at"));
        assert!(s.contains("name=\"expires_after[seconds]\""));
        assert!(s.contains("86400"));
        assert!(s.ends_with("--B123--\r\n"));
    }

    #[test]
    fn openai_v1_url_avoids_double_v1() {
        assert_eq!(
            super::openai_v1_url("http://192.168.1.165:8000/v1", "/chat/completions"),
            "http://192.168.1.165:8000/v1/chat/completions"
        );
        assert_eq!(
            super::openai_v1_url("http://192.168.1.165:8000/v1/", "/models"),
            "http://192.168.1.165:8000/v1/models"
        );
        assert_eq!(
            super::openai_v1_url("https://api.deepseek.com", "/chat/completions"),
            "https://api.deepseek.com/v1/chat/completions"
        );
    }

    #[test]
    fn openai_reasoning_effort_serializes_when_enabled_and_omits_when_off() {
        for lvl in ["low", "medium", "high", "xhigh", "max"] {
            let mut body = serde_json::json!({ "model": "glimmer_1_5" });
            super::apply_openai_reasoning_effort(&mut body, "http://192.168.1.165:8000/v1", lvl);
            assert_eq!(body["reasoning_effort"], serde_json::json!(lvl));
        }
        let mut off_body = serde_json::json!({ "model": "glimmer_1_5" });
        super::apply_openai_reasoning_effort(&mut off_body, "http://192.168.1.165:8000/v1", "off");
        assert!(off_body.get("reasoning_effort").is_none());
    }
}

fn openai_v1_url(base_url: &str, suffix: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.ends_with("/v1") {
        format!("{trimmed}{suffix}")
    } else {
        format!("{trimmed}/v1{suffix}")
    }
}

fn apply_openai_reasoning_effort(body: &mut serde_json::Value, url_low: &str, think_effort: &str) {
    let normalized_effort = match think_effort {
        "low" | "medium" | "high" | "xhigh" | "max" => Some(think_effort),
        "on" | "true" => Some("low"),
        _ => None,
    };
    let model_low = body["model"].as_str().unwrap_or("").to_lowercase();
    if url_low.contains("deepseek") || model_low.contains("deepseek") {
        let effort_low = think_effort.to_lowercase();
        if matches!(effort_low.as_str(), "off" | "none" | "false" | "low" | "") {
            body["thinking"] = serde_json::json!({ "type": "disabled" });
        } else {
            body["thinking"] = serde_json::json!({ "type": "enabled" });
            body.as_object_mut().map(|o| o.remove("temperature"));
        }
        let ds_max_tokens: u64 = std::env::var("EARNEST_DEEPSEEK_MAX_TOKENS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|&v| v >= 1024)
            .unwrap_or(65536);
        body["max_tokens"] = serde_json::json!(ds_max_tokens);
    } else if let Some(eff) = normalized_effort {
        if url_low.contains("openrouter.ai") {
            body["reasoning"] = serde_json::json!({ "effort": eff });
        } else {
            body["reasoning_effort"] = serde_json::json!(eff);
        }
    }
}

