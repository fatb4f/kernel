//! Minimal strictly read-only MCP stdio JSON-RPC 2.0 handler (`observerd mcp-stdio`).
//!
//! Exposes three read-only tools:
//! - `get_rolling_digest`
//! - `get_shadow_gate_status`
//! - `get_quota_and_attention`

use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::time::Duration;

use observerd_ingest::{UdsRequest, read_wezterm_attention, uds_request_sync};
use observerd_store::Store;
use observerd_sync::{DigestConfig, generate_rolling_digest};
use serde_json::{Value, json};

/// Configuration for the read-only MCP stdio server.
#[derive(Debug, Clone)]
pub struct McpConfig {
    pub db_path: PathBuf,
    pub socket_path: PathBuf,
    pub wezterm_attention_path: PathBuf,
}

/// Process a single JSON-RPC 2.0 MCP request object and return an optional response
/// (`None` for JSON-RPC notifications without an `id`).
pub fn handle_mcp_message(cfg: &McpConfig, line: &str) -> Option<Value> {
    let parsed: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(err) => {
            return Some(json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": {
                    "code": -32700,
                    "message": format!("parse error: {err}")
                }
            }));
        }
    };

    let id = parsed.get("id").cloned();
    let method = parsed.get("method").and_then(Value::as_str).unwrap_or("");

    // Notifications without `id` do not receive responses per JSON-RPC 2.0.
    let id = id?;

    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {
                "tools": {}
            },
            "serverInfo": {
                "name": "observerd",
                "version": env!("CARGO_PKG_VERSION")
            }
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({
            "tools": [
                {
                    "name": "get_rolling_digest",
                    "description": "Return a bounded, strictly redacted rolling Markdown digest from the local observerd SQLite ledger (read-only).",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "max_events": { "type": "integer", "minimum": 1, "maximum": 500 }
                        }
                    },
                    "annotations": { "readOnlyHint": true, "destructiveHint": false }
                },
                {
                    "name": "get_shadow_gate_status",
                    "description": "Inspect #ShadowPromotionGate soak counters and eligibility across tracked Weaver rules (read-only).",
                    "inputSchema": {
                        "type": "object",
                        "properties": {}
                    },
                    "annotations": { "readOnlyHint": true, "destructiveHint": false }
                },
                {
                    "name": "get_quota_and_attention",
                    "description": "Read current WezTerm OSC 7501 attention state and observerd daemon statusline/health snapshot (read-only).",
                    "inputSchema": {
                        "type": "object",
                        "properties": {}
                    },
                    "annotations": { "readOnlyHint": true, "destructiveHint": false }
                }
            ]
        })),
        "tools/call" => {
            let params = parsed.get("params").cloned().unwrap_or_else(|| json!({}));
            let tool_name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            execute_readonly_tool(cfg, tool_name, &args)
        }
        other => Err((-32601, format!("unsupported MCP method `{other}`"))),
    };

    match result {
        Ok(res) => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": res
        })),
        Err((code, message)) => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": code, "message": message }
        })),
    }
}

fn execute_readonly_tool(
    cfg: &McpConfig,
    name: &str,
    args: &Value,
) -> Result<Value, (i64, String)> {
    match name {
        "get_rolling_digest" => {
            let max_events = args
                .get("max_events")
                .and_then(Value::as_u64)
                .and_then(|v| usize::try_from(v).ok())
                .unwrap_or(200)
                .clamp(1, 500);
            let store = Store::open(&cfg.db_path).map_err(|e| (-32000, e.to_string()))?;
            let digest = generate_rolling_digest(
                &store,
                &DigestConfig {
                    max_events,
                    ..DigestConfig::default()
                },
            )
            .map_err(|e| (-32000, e.to_string()))?;
            Ok(json!({
                "content": [{ "type": "text", "text": digest.markdown }],
                "isError": false
            }))
        }
        "get_shadow_gate_status" => {
            let store = Store::open(&cfg.db_path).map_err(|e| (-32000, e.to_string()))?;
            let soaks = store
                .list_shadow_soak()
                .map_err(|e| (-32000, e.to_string()))?;
            let leaks = store
                .count_synthetic_leaks()
                .map_err(|e| (-32000, e.to_string()))?;
            let payload = json!({
                "synthetic_leaked_to_prod": leaks,
                "rules": soaks,
            });
            Ok(json!({
                "content": [{
                    "type": "text",
                    "text": serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string())
                }],
                "isError": false
            }))
        }
        "get_quota_and_attention" => {
            let attention = read_wezterm_attention(&cfg.wezterm_attention_path).unwrap_or_default();
            let daemon_status = uds_request_sync(
                &cfg.socket_path,
                &UdsRequest::Statusline,
                Duration::from_millis(100),
            )
            .unwrap_or_else(|_| json!({"ok": false, "status": "offline"}));
            let payload = json!({
                "daemon": daemon_status,
                "wezterm_attention": attention,
            });
            Ok(json!({
                "content": [{
                    "type": "text",
                    "text": serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string())
                }],
                "isError": false
            }))
        }
        other => Err((
            -32601,
            format!("unknown or write-disallowed MCP tool `{other}` (read-only server)"),
        )),
    }
}

/// Run the read-only MCP stdio NDJSON loop until EOF.
pub fn run_mcp_stdio(cfg: &McpConfig) -> io::Result<()> {
    let stdin = io::stdin();
    let mut stdout = io::stdout().lock();

    for line_res in stdin.lock().lines() {
        let line = line_res?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(resp) = handle_mcp_message(cfg, trimmed) {
            let out = serde_json::to_string(&resp)?;
            writeln!(stdout, "{out}")?;
            stdout.flush()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn mcp_stdio_exposes_three_readonly_tools_and_rejects_unknown() {
        let dir = tempdir().unwrap();
        let cfg = McpConfig {
            db_path: dir.path().join("mcp.sqlite3"),
            socket_path: dir.path().join("missing.sock"),
            wezterm_attention_path: dir.path().join("wezterm-attention.json"),
        };

        let init = handle_mcp_message(
            &cfg,
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        )
        .expect("init response");
        assert_eq!(init["result"]["serverInfo"]["name"], "observerd");

        let list = handle_mcp_message(
            &cfg,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#,
        )
        .expect("list response");
        let tools = list["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 3);

        for tool_name in [
            "get_rolling_digest",
            "get_shadow_gate_status",
            "get_quota_and_attention",
        ] {
            let call = format!(
                r#"{{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{{"name":"{tool_name}","arguments":{{}}}}}}"#
            );
            let resp = handle_mcp_message(&cfg, &call).expect("tool response");
            assert_eq!(resp["result"]["isError"], json!(false));
        }

        let denied = handle_mcp_message(
            &cfg,
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"mutate_something","arguments":{}}}"#,
        )
        .expect("error response");
        assert!(denied.get("error").is_some());
    }
}
