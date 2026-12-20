use std::process::Stdio;
use std::io::Write;
use serde_json::Value;

pub struct McpClient {
    command: String,
    args: Vec<String>,
}

impl McpClient {
    pub fn new(command: &str, args: &[String]) -> Self {
        Self {
            command: command.to_string(),
            args: args.to_vec(),
        }
    }

    fn rpc_session(&self, method: &str, params: Value) -> Result<Value, String> {
        let mut child = crate::hidden_command(&self.command)
            .args(&self.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Impossible de démarrer le serveur MCP ({}): {}", self.command, e))?;

        let init_req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "earnest-ide", "version": "0.2.0" }
            }
        });
        let init_notif = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        });
        let req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": method,
            "params": params
        });

        if let Some(mut stdin) = child.stdin.take() {
            writeln!(stdin, "{}", init_req).map_err(|e| e.to_string())?;
            writeln!(stdin, "{}", init_notif).map_err(|e| e.to_string())?;
            writeln!(stdin, "{}", req).map_err(|e| e.to_string())?;
        }

        let output = child.wait_with_output().map_err(|e| e.to_string())?;
        let stdout_str = String::from_utf8_lossy(&output.stdout);

        let line = stdout_str
            .lines()
            .filter(|l| l.contains("\"jsonrpc\""))
            .find(|l| {
                serde_json::from_str::<Value>(l)
                    .ok()
                    .and_then(|v| v.get("id").and_then(|id| id.as_i64()))
                    == Some(2)
            })
            .or_else(|| stdout_str.lines().rfind(|l| l.contains("\"jsonrpc\"")))
            .unwrap_or(stdout_str.trim());

        let val: Value = serde_json::from_str(line)
            .map_err(|e| format!("Erreur décodage JSON-RPC: {} (raw: {})", e, stdout_str))?;

        if let Some(err) = val.get("error") {
            return Err(err.to_string());
        }

        if let Some(result) = val.get("result") {
            return Ok(result.clone());
        }

        Ok(val)
    }

    pub fn list_tools(&self) -> Result<Value, String> {
        self.rpc_session("tools/list", serde_json::json!({}))
    }

    pub fn call_tool(&self, tool_name: &str, arguments: &Value) -> Result<Value, String> {
        self.rpc_session(
            "tools/call",
            serde_json::json!({
                "name": tool_name,
                "arguments": arguments
            }),
        )
    }
}

