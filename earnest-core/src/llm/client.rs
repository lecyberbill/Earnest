use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;

static OLLAMA_SAFE_NUM_CTX: OnceLock<Mutex<HashMap<(String, String), u64>>> = OnceLock::new();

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

pub static CANCEL_RUN: AtomicBool = AtomicBool::new(false);

pub fn request_cancel() {
    CANCEL_RUN.store(true, Ordering::SeqCst);
}

pub fn reset_cancel() {
    CANCEL_RUN.store(false, Ordering::SeqCst);
}

pub fn is_cancelled() -> bool {
    CANCEL_RUN.load(Ordering::SeqCst)
}

/// Normalise une URL de base de backend LLM : espaces retirés et barres finales supprimées.
pub fn normalize_base_url(raw: &str) -> String {
    raw.trim().trim_end_matches('/').to_string()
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

#[derive(Clone)]
struct OllamaThinkCaps {
    values: Vec<String>,
    default_effort: Option<String>,
}

static OLLAMA_THINK_CAPS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, OllamaThinkCaps>>> =
    std::sync::OnceLock::new();

pub fn inspect_ollama_think_caps(base_url: &str, model: &str) -> (Vec<String>, Option<String>) {
    let key = format!("{}|{}", base_url.trim_end_matches('/'), model);
    let cache = OLLAMA_THINK_CAPS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    if let Some(c) = cache.lock().ok().and_then(|g| g.get(&key).cloned()) {
        return (c.values, c.default_effort);
    }

    let mut values = Vec::new();
    let mut default_effort = None;
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(3))
        .build();
    if let Ok(c) = client {
        let show_url = format!("{}/api/show", base_url.trim_end_matches('/'));
        if let Ok(resp) = c.post(&show_url).json(&serde_json::json!({ "model": model })).send() {
            if let Ok(data) = resp.json::<Value>() {
                if let Some(arr) = data["thinking"]["values"].as_array() {
                    for item in arr {
                        if let Some(s) = item.as_str() {
                            values.push(s.to_lowercase());
                        }
                    }
                }
                default_effort = data["thinking"]["default"].as_str().map(|s| s.to_lowercase());
            }
        }
    }
    if let Ok(mut g) = cache.lock() {
        g.insert(key, OllamaThinkCaps {
            values: values.clone(),
            default_effort: default_effort.clone(),
        });
    }
    (values, default_effort)
}

fn resolve_ollama_think(base_url: &str, model: &str, effort: &str) -> Value {
    let eff = effort.trim().to_lowercase();
    if matches!(eff.as_str(), "off" | "none" | "false" | "") {
        return serde_json::json!(false);
    }
    let (vals, _) = inspect_ollama_think_caps(base_url, model);
    if vals.is_empty() {
        return serde_json::json!(true);
    }
    let tier = if eff == "on" || eff == "true" { "low" } else { eff.as_str() };
    if vals.iter().any(|v| v == tier) {
        serde_json::json!(tier)
    } else if tier == "xhigh" && vals.iter().any(|v| v == "high") {
        serde_json::json!("high")
    } else {
        serde_json::json!(true)
    }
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

    pub fn chat_completion(
        &self,
        messages: &[ChatMessage],
        tools: Option<&[Value]>,
        think_effort: &str,
    ) -> Result<ChatResponse, String> {
        if is_cancelled() {
            return Err("Run annulé par l'utilisateur.".to_string());
        }
        if self.provider_type == "ollama" {
            self.chat_ollama(messages, tools, think_effort)
        } else {
            self.chat_openai(messages, tools, think_effort)
        }
    }

    fn chat_ollama(
        &self,
        messages: &[ChatMessage],
        tools: Option<&[Value]>,
        think_effort: &str,
    ) -> Result<ChatResponse, String> {
        let url = format!("{}/api/chat", self.base_url);
        let think_val = resolve_ollama_think(&self.base_url, &self.model, think_effort);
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

        let mut content = String::new();
        let mut reasoning = String::new();
        let mut tool_calls = Vec::new();
        let mut prompt_tokens = 0usize;
        let mut completion_tokens = 0usize;

        let reader = BufReader::new(resp);
        let mut cleaner = stream_cleaner::StreamCleaner::new();
        for line_res in reader.lines() {
            if is_cancelled() {
                return Err("Run annulé par l'utilisateur.".to_string());
            }
            let line = match line_res {
                Ok(l) => l,
                Err(e) => return Err(format!("Erreur lecture stream Ollama: {}", e)),
            };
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
                reasoning.push_str(think_chunk);
            }
            if let Some(chunk) = msg["content"].as_str() {
                let out = cleaner.push(chunk);
                if !out.thought.is_empty() {
                    reasoning.push_str(&out.thought);
                }
                if !out.visible.is_empty() {
                    content.push_str(&out.visible);
                }
            }
            if let Some(arr) = msg["tool_calls"].as_array() {
                for call in arr {
                    let func = &call["function"];
                    let name = func["name"].as_str().unwrap_or("").to_string();
                    let raw = &func["arguments"];
                    let args = if let Some(s) = raw.as_str() {
                        parse_tool_args_with_repair(&name, s)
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
            }
        }

        if tool_calls.is_empty() {
            tool_calls = extract_text_tool_calls(&content);
            if tool_calls.is_empty() && !reasoning.is_empty() {
                tool_calls = extract_text_tool_calls(&reasoning);
            }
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

    fn chat_openai(
        &self,
        messages: &[ChatMessage],
        tools: Option<&[Value]>,
        think_effort: &str,
    ) -> Result<ChatResponse, String> {
        let url = openai_v1_url(&self.base_url, "/chat/completions");
        let effort_low = think_effort.to_lowercase();
        let enable_think = !matches!(effort_low.as_str(), "off" | "none" | "false" | "");
        let openai_messages: Vec<Value> = messages
            .iter()
            .map(|m| {
                if let Some(imgs) = &m.images {
                    if !imgs.is_empty() {
                        let mut parts = vec![serde_json::json!({ "type": "text", "text": m.content })];
                        for b64 in imgs {
                            parts.push(serde_json::json!({
                                "type": "image_url",
                                "image_url": { "url": format!("data:image/png;base64,{}", b64) }
                            }));
                        }
                        return serde_json::json!({ "role": m.role, "content": parts });
                    }
                }
                serde_json::json!({ "role": m.role, "content": m.content })
            })
            .collect();
        let mut body = serde_json::json!({
            "model": self.model,
            "messages": openai_messages,
            "temperature": 0.2,
            "stream": true
        });
        if self.base_url.to_lowercase().contains("deepseek") || self.model.to_lowercase().contains("deepseek") {
            let ds_think = enable_think && effort_low != "low";
            body["thinking"] = serde_json::json!({
                "type": if ds_think { "enabled" } else { "disabled" }
            });
            let ds_max_tokens: u64 = std::env::var("EARNEST_DEEPSEEK_MAX_TOKENS")
                .ok()
                .and_then(|v| v.parse::<u64>().ok())
                .filter(|&v| v >= 1024)
                .unwrap_or(65536);
            body["max_tokens"] = serde_json::json!(ds_max_tokens);
            if ds_think {
                body.as_object_mut().map(|o| o.remove("temperature"));
            }
        }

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

        let mut content = String::new();
        let mut reasoning = String::new();
        let mut tc_acc: BTreeMap<usize, (String, String, String)> = BTreeMap::new();
        let mut prompt_tokens = 0usize;
        let mut completion_tokens = 0usize;

        let reader = BufReader::new(resp);
        let mut cleaner = stream_cleaner::StreamCleaner::new();
        for line_res in reader.lines() {
            if is_cancelled() {
                return Err("Run annulé par l'utilisateur.".to_string());
            }
            let line = match line_res {
                Ok(l) => l,
                Err(e) => return Err(format!("Erreur lecture stream OpenAI: {}", e)),
            };
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with(':') {
                continue;
            }
            let payload_str = if let Some(s) = trimmed.strip_prefix("data: ") {
                s.trim()
            } else if let Some(s) = trimmed.strip_prefix("data:") {
                s.trim()
            } else {
                continue;
            };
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
            let delta = &data["choices"][0]["delta"];
            if let Some(rc) = delta["reasoning_content"].as_str() {
                reasoning.push_str(rc);
            }
            if let Some(c) = delta["content"].as_str() {
                let out = cleaner.push(c);
                if !out.thought.is_empty() {
                    reasoning.push_str(&out.thought);
                }
                if !out.visible.is_empty() {
                    content.push_str(&out.visible);
                }
            }
            if let Some(tcs) = delta["tool_calls"].as_array() {
                for tc in tcs {
                    let idx = tc["index"].as_u64().unwrap_or(0) as usize;
                    let entry = tc_acc.entry(idx).or_insert_with(|| (String::new(), String::new(), String::new()));
                    if let Some(id) = tc["id"].as_str() {
                        entry.0 = id.to_string();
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

        let mut tool_calls = Vec::new();
        for (_idx, (call_id, name, raw_args)) in tc_acc {
            let parsed_args = parse_tool_args_with_repair(&name, &raw_args);
            let final_id = if call_id.is_empty() { "call_gen".to_string() } else { call_id };
            tool_calls.push(ToolCallItem { id: final_id, name, arguments: parsed_args });
        }

        if tool_calls.is_empty() {
            tool_calls = extract_text_tool_calls(&content);
            if tool_calls.is_empty() && !reasoning.is_empty() {
                tool_calls = extract_text_tool_calls(&reasoning);
            }
        }

        if tool_calls.is_empty() {
            tool_calls = extract_text_tool_calls(&content);
            if tool_calls.is_empty() && !reasoning.is_empty() {
                tool_calls = extract_text_tool_calls(&reasoning);
            }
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

/// Extrait des appels d'outils émis en texte brut (`[TOOL_REQUEST] ... [END_TOOL_REQUEST]`
/// ou `<tool_call> ... </tool_call>`) par certains petits modèles locaux (ex. Phi).
pub fn extract_text_tool_calls(text: &str) -> Vec<ToolCallItem> {
    let mut out = Vec::new();
    for (start_tag, end_tag) in [
        ("[TOOL_REQUEST]", "[END_TOOL_REQUEST]"),
        ("<tool_call>", "</tool_call>"),
    ] {
        let mut rest = text;
        while let Some(s) = rest.find(start_tag) {
            let after = &rest[s + start_tag.len()..];
            let Some(e) = after.find(end_tag) else { break };
            let raw_json = after[..e].trim();
            let parsed = serde_json::from_str::<Value>(raw_json)
                .or_else(|_| serde_json::from_str::<Value>(&json_repair::repair(raw_json)));
            if let Ok(v) = parsed {
                if let Some(name) = v["name"].as_str().filter(|n| !n.trim().is_empty()) {
                    let args = if let Some(s) = v["arguments"].as_str() {
                        parse_tool_args_with_repair(name, s)
                    } else if v["arguments"].is_object() {
                        v["arguments"].clone()
                    } else {
                        serde_json::json!({})
                    };
                    let id = format!("call_{}", &uuid::Uuid::new_v4().to_string().replace('-', "")[..8]);
                    out.push(ToolCallItem { id, name: name.to_string(), arguments: args });
                }
            }
            rest = &after[e + end_tag.len()..];
        }
    }
    out
}

/// Parse les arguments JSON d'un appel d'outil avec réparation chirurgicale via `json-repair`
/// si `serde_json` échoue, évitant la perte silencieuse des arguments (`{}`).
pub fn parse_tool_args_with_repair(name: &str, raw_args: &str) -> Value {
    let trimmed = raw_args.trim();
    if trimmed.is_empty() {
        return serde_json::json!({});
    }
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        return v;
    }
    let repaired = json_repair::repair(trimmed);
    if let Ok(v) = serde_json::from_str::<Value>(&repaired) {
        if v.is_object() {
            eprintln!(
                "  🩹 [JSON-REPAIR] Arguments réparés pour '{}' ({} -> {} chars)",
                name,
                raw_args.len(),
                repaired.len()
            );
            return v;
        }
    }
    eprintln!(
        "  ⚠️ [LLM] Tool '{}' arguments irréparables ({} chars), repli sur {{}}",
        name,
        raw_args.len()
    );
    serde_json::json!({})
}

#[cfg(test)]
mod tests {
    use super::{normalize_base_url, parse_tool_args_with_repair};

    #[test]
    fn repairs_malformed_tool_args_instead_of_dropping_to_empty() {
        let raw = "```json\n{\"command\": \"cargo test\", \"cwd\": \"src\"";
        let v = parse_tool_args_with_repair("execute_terminal", raw);
        assert_eq!(v["command"], "cargo test");
        assert_eq!(v["cwd"], "src");
    }

    #[test]
    fn preserves_valid_tool_args() {
        let raw = r#"{"key": "status", "value": "ok"}"#;
        let v = parse_tool_args_with_repair("store_memory", raw);
        assert_eq!(v["key"], "status");
        assert_eq!(v["value"], "ok");
    }

    #[test]
    fn extracts_phi_text_tool_requests() {
        let txt = r#"Calling tool: [TOOL_REQUEST] {"name": "web_search", "arguments": {"query": "météo"}} [END_TOOL_REQUEST]"#;
        let calls = super::extract_text_tool_calls(txt);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "web_search");
        assert_eq!(calls[0].arguments["query"], "météo");
    }

    #[test]
    fn normalize_base_url_regression() {
        assert_eq!(
            normalize_base_url("http://localhost:11434/"),
            "http://localhost:11434"
        );
        assert_eq!(
            normalize_base_url("  http://localhost:11434///  "),
            "http://localhost:11434"
        );
        assert_eq!(normalize_base_url(""), "");
        assert_eq!(normalize_base_url("/"), "");
        assert_eq!(
            normalize_base_url("https://api.example.com/v1"),
            "https://api.example.com/v1"
        );
    }

    #[test]
    fn openai_v1_url_avoids_double_v1() {
        assert_eq!(
            super::openai_v1_url("http://192.168.1.165:8000", "/models"),
            "http://192.168.1.165:8000/v1/models"
        );
        assert_eq!(
            super::openai_v1_url("http://192.168.1.165:8000/v1", "/models"),
            "http://192.168.1.165:8000/v1/models"
        );
        assert_eq!(
            super::openai_v1_url("http://192.168.1.165:8000/v1/", "/chat/completions"),
            "http://192.168.1.165:8000/v1/chat/completions"
        );
    }
}

pub(crate) fn openai_v1_url(base_url: &str, suffix: &str) -> String {
    let b = base_url.trim().trim_end_matches('/');
    let s = if suffix.starts_with('/') { suffix } else { "" };
    if b.ends_with("/v1") || b.contains("/v1/") {
        format!("{b}{s}")
    } else {
        format!("{b}/v1{s}")
    }
}

