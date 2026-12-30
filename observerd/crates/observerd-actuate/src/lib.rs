//! Sub-5ms `observerd statusline` formatter, observe-only/dry-run Slice 1
//! actuator boundary, and read-only A2UI 1.0 HTTP status server (`127.0.0.1:4319/a2ui`).

use std::net::SocketAddr;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tracing::warn;

/// Default A2UI 1.0 loopback listen address (`kernel/daemon_consolidation_contract.cue`).
pub const DEFAULT_A2UI_ADDR: &str = "127.0.0.1:4319";

/// Canonical actuator command allowlist from `kernel/projections/host/plant_contract.cue`.
pub const ALLOWED_ACTUATOR_COMMANDS: &[&str] =
    &["app2unit", "wezterm cli", "nvim --remote", "agy-server-rpc"];

/// Errors produced by `observerd-actuate`.
#[derive(Debug, Error)]
pub enum ActuateError {
    #[error("non-loopback bind address `{0}` forbidden by security contract")]
    NonLoopbackBindForbidden(SocketAddr),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

/// Snapshot formatted by `observerd statusline` and exposed on `GET /a2ui`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StatusSnapshot {
    pub healthy: bool,
    pub bridge_healthy: bool,
    pub turns: u32,
    pub max_turns: u32,
    pub quarantine_drops: u64,
    pub soak_samples: u64,
    pub blocked_panes: usize,
    pub error_panes: usize,
    pub persisted_events: u64,
}

impl Default for StatusSnapshot {
    fn default() -> Self {
        Self {
            healthy: true,
            bridge_healthy: true,
            turns: 0,
            max_turns: 25,
            quarantine_drops: 0,
            soak_samples: 0,
            blocked_panes: 0,
            error_panes: 0,
            persisted_events: 0,
        }
    }
}

/// Format a compact, deterministic single-line status string in microseconds.
///
/// Matches `kernel/specs/bridge-protocol.md` Section 3:
/// `observerd: ok | turns=0/25 | drops=0 | soak=0`
#[must_use]
pub fn format_statusline(snapshot: &StatusSnapshot) -> String {
    let state = if !snapshot.healthy {
        "offline"
    } else if !snapshot.bridge_healthy {
        "degraded"
    } else if snapshot.turns > snapshot.max_turns || snapshot.error_panes > 0 {
        "alert"
    } else {
        "ok"
    };

    let mut line = format!(
        "observerd: {state} | turns={}/{} | drops={} | soak={}",
        snapshot.turns, snapshot.max_turns, snapshot.quarantine_drops, snapshot.soak_samples
    );
    if snapshot.blocked_panes > 0 || snapshot.error_panes > 0 {
        line.push_str(&format!(
            " | blocked={} err={}",
            snapshot.blocked_panes, snapshot.error_panes
        ));
    }
    line
}

/// Actuator mode (Slice 1 strictly permits `ObserveOnly` or `DryRun`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ActuatorMode {
    ObserveOnly,
    DryRun,
}

/// Proposed actuation request checked at the fail-closed boundary.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ActuationRequest {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    pub human_confirmed: bool,
    pub cue_verdict_allow: bool,
}

/// Structured outcome of passing an `ActuationRequest` through `ActuatorDispatcher`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ActuationOutcome {
    pub allowed: bool,
    pub executed: bool,
    pub dry_run: bool,
    pub mode: ActuatorMode,
    pub command: String,
    pub reason: String,
}

/// Fail-closed observe-only / dry-run actuator boundary for Slice 1.
#[derive(Debug, Clone)]
pub struct ActuatorDispatcher {
    mode: ActuatorMode,
}

impl Default for ActuatorDispatcher {
    fn default() -> Self {
        Self {
            mode: ActuatorMode::ObserveOnly,
        }
    }
}

impl ActuatorDispatcher {
    #[must_use]
    pub fn new(mode: ActuatorMode) -> Self {
        Self { mode }
    }

    /// Validate a proposed actuation request against the allowlist, CUE verdict,
    /// human confirmation requirement, and Slice 1 observe-only/dry-run boundary.
    ///
    /// Never spawns real subprocesses in Slice 1 (`executed` is always `false`).
    #[must_use]
    pub fn evaluate(&self, req: &ActuationRequest) -> ActuationOutcome {
        let cmd_trimmed = req.command.trim();
        let is_allowlisted = ALLOWED_ACTUATOR_COMMANDS.contains(&cmd_trimmed);
        if !is_allowlisted {
            return ActuationOutcome {
                allowed: false,
                executed: false,
                dry_run: true,
                mode: self.mode,
                command: req.command.clone(),
                reason: format!("command `{cmd_trimmed}` is not in plant_contract allowlist"),
            };
        }
        if !req.cue_verdict_allow {
            return ActuationOutcome {
                allowed: false,
                executed: false,
                dry_run: true,
                mode: self.mode,
                command: req.command.clone(),
                reason: "fail-closed: missing allow verdict from agy-cue-bridge".to_string(),
            };
        }
        if !req.human_confirmed {
            return ActuationOutcome {
                allowed: false,
                executed: false,
                dry_run: true,
                mode: self.mode,
                command: req.command.clone(),
                reason: "fail-closed: control_gated actuation requires human confirmation"
                    .to_string(),
            };
        }

        let reason = match self.mode {
            ActuatorMode::ObserveOnly => {
                "observe_only boundary active (Slice 1): action logged without execution"
                    .to_string()
            }
            ActuatorMode::DryRun => {
                "dry_run boundary active (Slice 1): action validated without execution".to_string()
            }
        };

        ActuationOutcome {
            allowed: true,
            executed: false,
            dry_run: true,
            mode: self.mode,
            command: req.command.clone(),
            reason,
        }
    }
}

/// Build the stateless A2UI 1.0 read-only JSON payload for `GET /a2ui`.
#[must_use]
pub fn build_a2ui_payload(snapshot: &StatusSnapshot) -> Value {
    json!({
        "protocol_version": "1.0",
        "hot_path_llm": false,
        "stateless_presenter": true,
        "mode": "observe_readonly",
        "statusline": format_statusline(snapshot),
        "metrics": {
            "healthy": snapshot.healthy,
            "bridge_healthy": snapshot.bridge_healthy,
            "turns": snapshot.turns,
            "max_turns": snapshot.max_turns,
            "quarantine_drops": snapshot.quarantine_drops,
            "soak_samples": snapshot.soak_samples,
            "blocked_panes": snapshot.blocked_panes,
            "error_panes": snapshot.error_panes,
            "persisted_events": snapshot.persisted_events
        },
        "rpcs": [
            {
                "name": "get_status",
                "kind": "observe_readonly",
                "target": "http://127.0.0.1:4319/a2ui",
                "confirm": false
            },
            {
                "name": "get_health",
                "kind": "observe_readonly",
                "target": "http://127.0.0.1:4319/healthz",
                "confirm": false
            }
        ]
    })
}

/// Loopback read-only A2UI 1.0 HTTP server (`127.0.0.1:4319/a2ui`).
pub struct A2uiServer {
    listener: TcpListener,
    local_addr: SocketAddr,
}

impl A2uiServer {
    /// Bind the A2UI HTTP server strictly on loopback (`127.0.0.1` or `::1`).
    pub async fn bind(addr: SocketAddr) -> Result<Self, ActuateError> {
        if !addr.ip().is_loopback() {
            return Err(ActuateError::NonLoopbackBindForbidden(addr));
        }
        let listener = TcpListener::bind(addr).await?;
        let local_addr = listener.local_addr()?;
        Ok(Self {
            listener,
            local_addr,
        })
    }

    #[must_use]
    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// Serve read-only `GET /a2ui` and `GET /healthz` endpoints.
    pub async fn serve<F>(self, snapshot_fn: F) -> Result<(), ActuateError>
    where
        F: Fn() -> StatusSnapshot + Send + Sync + 'static,
    {
        let snapshot_fn = Arc::new(snapshot_fn);
        loop {
            let (stream, _peer) = self.listener.accept().await?;
            let f = Arc::clone(&snapshot_fn);
            tokio::spawn(async move {
                if let Err(err) = handle_a2ui_connection(stream, f).await {
                    warn!(error = %err, "A2UI HTTP connection error");
                }
            });
        }
    }
}

async fn handle_a2ui_connection<F>(
    mut stream: TcpStream,
    snapshot_fn: Arc<F>,
) -> Result<(), std::io::Error>
where
    F: Fn() -> StatusSnapshot + Send + Sync + 'static,
{
    let mut buf = [0u8; 4096];
    let n = stream.read(&mut buf).await?;
    if n == 0 {
        return Ok(());
    }
    let req = String::from_utf8_lossy(&buf[..n]);
    let first_line = req.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let raw_path = parts.next().unwrap_or("/");
    let path = raw_path.split('?').next().unwrap_or(raw_path);

    if method != "GET" {
        let body = json!({"error": "A2UI endpoint is strictly read-only (GET only)"}).to_string();
        write_http(&mut stream, 405, "Method Not Allowed", &body).await?;
        return Ok(());
    }

    match path {
        "/a2ui" | "/" => {
            let snap = snapshot_fn();
            let body = build_a2ui_payload(&snap).to_string();
            write_http(&mut stream, 200, "OK", &body).await?;
        }
        "/healthz" => {
            let snap = snapshot_fn();
            let body =
                json!({"ok": snap.healthy, "bridge_healthy": snap.bridge_healthy}).to_string();
            write_http(&mut stream, 200, "OK", &body).await?;
        }
        _ => {
            let body = json!({"error": "not found"}).to_string();
            write_http(&mut stream, 404, "Not Found", &body).await?;
        }
    }
    Ok(())
}

async fn write_http(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    body: &str,
) -> Result<(), std::io::Error> {
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(response.as_bytes()).await?;
    stream.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{IpAddr, Ipv4Addr};

    #[test]
    fn formats_statusline_and_enforces_actuator_boundary() {
        let snap = StatusSnapshot::default();
        assert_eq!(
            format_statusline(&snap),
            "observerd: ok | turns=0/25 | drops=0 | soak=0"
        );

        let dispatcher = ActuatorDispatcher::default();
        let denied_cmd = dispatcher.evaluate(&ActuationRequest {
            command: "rm".to_string(),
            args: vec!["-rf".to_string()],
            human_confirmed: true,
            cue_verdict_allow: true,
        });
        assert!(!denied_cmd.allowed);
        assert!(!denied_cmd.executed);

        let denied_no_cue = dispatcher.evaluate(&ActuationRequest {
            command: "wezterm cli".to_string(),
            args: vec!["list".to_string()],
            human_confirmed: true,
            cue_verdict_allow: false,
        });
        assert!(!denied_no_cue.allowed);

        let allowed_observe = dispatcher.evaluate(&ActuationRequest {
            command: "wezterm cli".to_string(),
            args: vec!["list".to_string()],
            human_confirmed: true,
            cue_verdict_allow: true,
        });
        assert!(allowed_observe.allowed);
        assert!(!allowed_observe.executed);
        assert!(allowed_observe.dry_run);
    }

    #[tokio::test]
    async fn a2ui_server_serves_readonly_status_and_rejects_post() {
        let server = A2uiServer::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))
            .await
            .expect("bind a2ui");
        let addr = server.local_addr();
        let handle = tokio::spawn(async move {
            let _ = server.serve(StatusSnapshot::default).await;
        });

        let mut stream = TcpStream::connect(addr).await.expect("connect");
        stream
            .write_all(b"GET /a2ui HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
            .await
            .unwrap();
        let mut resp = String::new();
        stream.read_to_string(&mut resp).await.unwrap();
        assert!(resp.starts_with("HTTP/1.1 200 OK"));
        assert!(resp.contains("\"protocol_version\":\"1.0\""));
        assert!(resp.contains("\"mode\":\"observe_readonly\""));

        let mut post_stream = TcpStream::connect(addr).await.expect("connect");
        post_stream
            .write_all(b"POST /a2ui HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 2\r\n\r\n{}")
            .await
            .unwrap();
        let mut post_resp = String::new();
        post_stream.read_to_string(&mut post_resp).await.unwrap();
        assert!(post_resp.starts_with("HTTP/1.1 405 Method Not Allowed"));

        handle.abort();
    }
}
