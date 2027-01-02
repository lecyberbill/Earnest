use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use super::client::{ChatMessage, ChatResponse, LLMClient};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackendConfig {
    pub id: String,
    pub name: String,
    pub provider_type: String,
    pub base_url: String,
    pub model: String,
    pub api_key: Option<String>,
    pub is_enabled: bool,
    pub role: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ProbeResult {
    pub id: String,
    pub name: String,
    pub provider_type: String,
    pub model: String,
    pub is_online: bool,
    pub latency_ms: Option<u128>,
    pub error: Option<String>,
    pub available_models: Vec<String>,
}

pub struct LLMRouter {
    pub backends: Vec<BackendConfig>,
}

impl LLMRouter {
    pub fn from_db(conn: &Connection) -> Self {
        let mut backends = Vec::new();
        if let Ok(mut stmt) = conn.prepare("SELECT id, name, provider_type, base_url, model, api_key, is_enabled, COALESCE(role, 'worker') FROM model_providers ORDER BY priority ASC, created_at ASC") {
            if let Ok(rows) = stmt.query_map([], |row| {
                Ok(BackendConfig {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    provider_type: row.get(2)?,
                    base_url: row.get(3)?,
                    model: row.get(4)?,
                    api_key: row.get(5)?,
                    is_enabled: row.get::<_, i64>(6)? != 0,
                    role: row.get::<_, Option<String>>(7)?.unwrap_or_else(|| "worker".to_string()),
                })
            }) {
                for r in rows.flatten() {
                    if r.is_enabled {
                        backends.push(r);
                    }
                }
            }
        }

        if backends.is_empty() {
            let ollama_url = std::env::var("OLLAMA_HOST")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "http://127.0.0.1:11434".to_string());
            // Fallbacks
            backends.push(BackendConfig {
                id: "ollama".to_string(),
                name: "Ollama Local".to_string(),
                provider_type: "ollama".to_string(),
                base_url: ollama_url,
                model: "qwen3.8:27b".to_string(),
                api_key: None,
                is_enabled: true,
                role: "worker".to_string(),
            });
            backends.push(BackendConfig {
                id: "lmstudio".to_string(),
                name: "LM Studio".to_string(),
                provider_type: "openai".to_string(),
                base_url: "http://127.0.0.1:1234".to_string(),
                model: "local-model".to_string(),
                api_key: None,
                is_enabled: true,
                role: "worker".to_string(),
            });
        }

        Self { backends }
    }

    pub fn probe_all(&self) -> Vec<ProbeResult> {
        let http = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(3))
            .build()
            .unwrap_or_else(|_| reqwest::blocking::Client::new());

        self.backends.iter().map(|b| {
            let client = LLMClient::new(&b.provider_type, &b.base_url, &b.model, b.api_key.clone());
            match client.ping() {
                Ok(ms) => {
                    let available_models = fetch_models_list(&http, b);
                    ProbeResult {
                        id: b.id.clone(),
                        name: b.name.clone(),
                        provider_type: b.provider_type.clone(),
                        model: b.model.clone(),
                        is_online: true,
                        latency_ms: Some(ms),
                        error: None,
                        available_models,
                    }
                }
                Err(err) => ProbeResult {
                    id: b.id.clone(),
                    name: b.name.clone(),
                    provider_type: b.provider_type.clone(),
                    model: b.model.clone(),
                    is_online: false,
                    latency_ms: None,
                    error: Some(err),
                    available_models: Vec::new(),
                },
            }
        }).collect()
    }

    /// Estime la limite de caractères sûre avant compaction pour un backend donné.
    pub fn estimate_context_chars(&self, backend_id: &str) -> usize {
        let Some(b) = self.backends.iter().find(|x| x.id == backend_id) else {
            return 60_000;
        };
        if b.base_url.contains("deepseek") {
            return 160_000;
        }
        if b.provider_type == "ollama" {
            let http = reqwest::blocking::Client::builder()
                .timeout(std::time::Duration::from_secs(2))
                .build()
                .unwrap_or_else(|_| reqwest::blocking::Client::new());
            let url = format!("{}/api/show", b.base_url.trim_end_matches('/'));
            if let Ok(resp) = http.post(&url).json(&serde_json::json!({"model": b.model})).send() {
                if let Ok(val) = resp.json::<serde_json::Value>() {
                    if let Some(params) = val["parameters"].as_str() {
                        for line in params.lines() {
                            if line.trim_start().starts_with("num_ctx") {
                                if let Some(n) = line.split_whitespace().last().and_then(|s| s.parse::<usize>().ok()) {
                                    return (n * 3).clamp(16_000, 180_000);
                                }
                            }
                        }
                    }
                }
            }
        }
        // LM Studio / OpenAI local : seuil conservateur par défaut (évite de saturer 8k-16k)
        if b.base_url.contains("127.0.0.1") || b.base_url.contains("localhost") {
            return 24_000;
        }
        60_000
    }

    pub fn provider_id_for_role(&self, role: &str) -> Option<&str> {
        let needle = role.trim().to_lowercase();
        self.backends
            .iter()
            .find(|b| b.is_enabled && b.role.trim().eq_ignore_ascii_case(&needle))
            .map(|b| b.id.as_str())
    }

    pub fn chat_completion_with_fallback(
        &self,
        messages: &[ChatMessage],
        tools: Option<&[serde_json::Value]>,
        think_effort: &str,
    ) -> Result<(ChatResponse, String), String> {
        self.chat_completion_with_fallback_for(messages, tools, think_effort, None)
    }

    pub fn chat_completion_with_fallback_for(
        &self,
        messages: &[ChatMessage],
        tools: Option<&[serde_json::Value]>,
        think_effort: &str,
        preferred_provider_id: Option<&str>,
    ) -> Result<(ChatResponse, String), String> {
        let mut last_err = String::from("Aucun moteur configuré");
        let mut ordered: Vec<&BackendConfig> = Vec::with_capacity(self.backends.len());
        if let Some(pref) = preferred_provider_id.map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(b) = self.backends.iter().find(|b| b.id == pref || b.name == pref || b.model == pref) {
                ordered.push(b);
            }
        }
        for b in &self.backends {
            if !ordered.iter().any(|o| o.id == b.id) {
                ordered.push(b);
            }
        }

        for b in ordered {
            if crate::llm::client::is_cancelled() {
                return Err("Run annulé par l'utilisateur.".to_string());
            }
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            if let Err(wait_ms) = breaker_allow(&b.id, now_ms) {
                last_err = format!(
                    "Moteur {} temporairement isolé par circuit_guard ({} ms restants)",
                    b.name, wait_ms
                );
                continue;
            }
            let client = LLMClient::new(&b.provider_type, &b.base_url, &b.model, b.api_key.clone());
            match client.chat_completion(messages, tools, think_effort) {
                Ok(resp) => {
                    breaker_record_success(&b.id, now_ms);
                    return Ok((resp, b.id.clone()));
                }
                Err(e) => {
                    if crate::llm::client::is_cancelled() || e.to_lowercase().contains("annulé") {
                        return Err(e);
                    }
                    breaker_record_failure(&b.id, now_ms);
                    last_err = format!("Moteur {} échoué: {}", b.name, e);
                }
            }
        }

        Err(format!("Tous les moteurs LLM ont échoué. Dernière erreur: {}", last_err))
    }
}

fn backend_breakers() -> &'static std::sync::Mutex<std::collections::HashMap<String, circuit_guard::CircuitBreaker>> {
    static BREAKERS: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, circuit_guard::CircuitBreaker>>,
    > = std::sync::OnceLock::new();
    BREAKERS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn breaker_allow(backend_id: &str, now_ms: u64) -> Result<(), u64> {
    let Ok(mut map) = backend_breakers().lock() else {
        return Ok(());
    };
    let breaker = map
        .entry(backend_id.to_string())
        .or_insert_with(|| circuit_guard::CircuitBreaker::new(3, 30_000, 1));
    match breaker.allow_request(now_ms) {
        Ok(_) => Ok(()),
        Err(circuit_guard::CircuitError::Open { retry_after_ms }) => Err(retry_after_ms),
        Err(circuit_guard::CircuitError::HalfOpenSaturated) => Err(1_000),
    }
}

fn breaker_record_success(backend_id: &str, now_ms: u64) {
    if let Ok(mut map) = backend_breakers().lock() {
        if let Some(b) = map.get_mut(backend_id) {
            b.record_success(now_ms);
        }
    }
}

fn breaker_record_failure(backend_id: &str, now_ms: u64) {
    if let Ok(mut map) = backend_breakers().lock() {
        let b = map
            .entry(backend_id.to_string())
            .or_insert_with(|| circuit_guard::CircuitBreaker::new(3, 30_000, 1));
        b.record_failure(now_ms);
    }
}

fn fetch_models_list(http: &reqwest::blocking::Client, b: &BackendConfig) -> Vec<String> {
    let base = b.base_url.trim_end_matches('/');
    if b.provider_type == "ollama" {
        if let Ok(resp) = http.get(format!("{}/api/tags", base)).send() {
            if let Ok(val) = resp.json::<serde_json::Value>() {
                if let Some(arr) = val["models"].as_array() {
                    return arr.iter().filter_map(|m| m["name"].as_str().map(|s| s.to_string())).collect();
                }
            }
        }
    } else {
        let mut req = http.get(super::client::openai_v1_url(base, "/models"));
        if let Some(ref key) = b.api_key {
            req = req.header("Authorization", format!("Bearer {}", key));
        }
        if let Ok(resp) = req.send() {
            if let Ok(val) = resp.json::<serde_json::Value>() {
                if let Some(arr) = val["data"].as_array() {
                    return arr.iter().filter_map(|m| m["id"].as_str().map(|s| s.to_string())).collect();
                }
            }
        }
    }
    Vec::new()
}

