//! Unified single-binary multi-mode CLI for `observerd`.
//!
//! Entrypoints (`kernel/daemon_consolidation_contract.cue`):
//! - `observerd daemon`
//! - `observerd hook pre-tool`
//! - `observerd hook post-tool`
//! - `observerd hook stop`
//! - `observerd statusline`
//! - `observerd mcp-stdio`
//! - `observerd digest`
//! - `observerd render-md`

use std::fs;
use std::io::{self, Read};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use clap::{Parser, Subcommand};
use observerd::mcp::{McpConfig, run_mcp_stdio};
use observerd::{DaemonConfig, RunningDaemon, default_db_path};
use observerd_actuate::{StatusSnapshot, format_statusline};
use observerd_context::{HandoffRequest, build_handoff_metadata};
use observerd_guard::{
    BridgeConfig, CueBridgeClient, PreToolGuard, PreToolRequest, Verdict, VetTransitionParams,
};
use observerd_ingest::{
    UdsRequest, default_socket_path, default_wezterm_attention_path, read_wezterm_attention,
    uds_request_sync,
};
use observerd_store::Store;
use observerd_sync::{DigestConfig, generate_rolling_digest, write_rolling_digest};
use observerd_weaver::{MarkdownRenderRequest, render_markdown_to_file};
use serde_json::{Value, json};
use tracing_subscriber::EnvFilter;

#[derive(Debug, Parser)]
#[command(
    name = "observerd",
    version,
    about = "External Observer Adaptive Feedback Controller unified Rust daemon & multi-mode CLI"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Run the long-lived observerd daemon (OTLP :4318, A2UI :4319, 0600 UDS).
    Daemon {
        #[arg(long, default_value = "127.0.0.1:4318")]
        otlp_addr: SocketAddr,
        #[arg(long, default_value = "127.0.0.1:4319")]
        a2ui_addr: SocketAddr,
        #[arg(long)]
        socket: Option<PathBuf>,
        #[arg(long)]
        db: Option<PathBuf>,
        #[arg(long)]
        wezterm_attention: Option<PathBuf>,
        #[arg(long)]
        semconv_dir: Option<PathBuf>,
        #[arg(long)]
        bridge_bin: Option<PathBuf>,
        #[arg(long)]
        contracts_dir: Option<PathBuf>,
    },
    /// Lifecycle hook entrypoints (pre-tool, post-tool, stop).
    Hook {
        #[command(subcommand)]
        event: HookEvent,
    },
    /// Sub-5ms CLI statusline formatter over 0600 UDS.
    Statusline {
        #[arg(long)]
        socket: Option<PathBuf>,
        #[arg(long)]
        wezterm_attention: Option<PathBuf>,
    },
    /// Minimal read-only MCP stdio JSON-RPC server.
    McpStdio {
        #[arg(long)]
        db: Option<PathBuf>,
        #[arg(long)]
        socket: Option<PathBuf>,
        #[arg(long)]
        wezterm_attention: Option<PathBuf>,
    },
    /// Generate a bounded redacted rolling Markdown digest.
    Digest {
        #[arg(long)]
        db: Option<PathBuf>,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long, default_value_t = 200)]
        max_events: usize,
        #[arg(long)]
        socket: Option<PathBuf>,
    },
    /// Render safe redacted Markdown from a #MarkdownRenderRequest JSON payload.
    RenderMd {
        /// Path to #MarkdownRenderRequest JSON file (reads stdin if omitted).
        #[arg(long)]
        request: Option<PathBuf>,
        /// Optional override output `.md` file path.
        #[arg(long)]
        out: Option<PathBuf>,
    },
}

#[derive(Debug, Subcommand)]
enum HookEvent {
    /// Fail-closed PreToolUse destructive git/fs/secret guard.
    PreTool {
        #[arg(long)]
        socket: Option<PathBuf>,
        #[arg(long)]
        payload: Option<String>,
        #[arg(long)]
        bridge_bin: Option<PathBuf>,
        #[arg(long)]
        contracts_dir: Option<PathBuf>,
    },
    /// PostToolUse turn watchdog, KV-cache attribution, and SHA-256 handoff metadata.
    PostTool {
        #[arg(long)]
        socket: Option<PathBuf>,
        #[arg(long)]
        payload: Option<String>,
    },
    /// Session stop hook.
    Stop {
        #[arg(long)]
        socket: Option<PathBuf>,
        #[arg(long)]
        payload: Option<String>,
    },
}

fn init_stderr_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(io::stderr)
        .without_time()
        .try_init();
}

fn read_json_payload(inline: Option<String>) -> Value {
    if let Some(raw) = inline {
        return serde_json::from_str(&raw).unwrap_or_else(|_| json!({}));
    }
    let mut buf = String::new();
    if io::stdin().read_to_string(&mut buf).is_ok() && !buf.trim().is_empty() {
        serde_json::from_str(buf.trim()).unwrap_or_else(|_| json!({}))
    } else {
        json!({})
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();

    // Hot-path synchronous commands avoid booting a Tokio runtime for sub-5ms execution.
    match cli.command {
        Commands::Statusline {
            socket,
            wezterm_attention,
        } => run_statusline(socket, wezterm_attention),
        Commands::McpStdio {
            db,
            socket,
            wezterm_attention,
        } => {
            let cfg = McpConfig {
                db_path: db.unwrap_or_else(default_db_path),
                socket_path: socket.unwrap_or_else(default_socket_path),
                wezterm_attention_path: wezterm_attention
                    .unwrap_or_else(default_wezterm_attention_path),
            };
            if let Err(err) = run_mcp_stdio(&cfg) {
                eprintln!("observerd mcp-stdio error: {err}");
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            }
        }
        Commands::Digest {
            db,
            out,
            max_events,
            socket,
        } => run_digest(db, out, max_events, socket),
        Commands::RenderMd { request, out } => run_render_md(request, out),
        Commands::Hook {
            event: HookEvent::PostTool { socket, payload },
        } => run_hook_post_tool(socket, payload),
        Commands::Hook {
            event: HookEvent::Stop { socket, payload },
        } => run_hook_stop(socket, payload),
        Commands::Hook {
            event:
                HookEvent::PreTool {
                    socket,
                    payload,
                    bridge_bin,
                    contracts_dir,
                },
        } => {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("tokio runtime");
            rt.block_on(run_hook_pre_tool(
                socket,
                payload,
                bridge_bin,
                contracts_dir,
            ))
        }
        Commands::Daemon {
            otlp_addr,
            a2ui_addr,
            socket,
            db,
            wezterm_attention,
            semconv_dir,
            bridge_bin,
            contracts_dir,
        } => {
            init_stderr_tracing();
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("tokio runtime");
            rt.block_on(run_daemon(
                otlp_addr,
                a2ui_addr,
                socket,
                db,
                wezterm_attention,
                semconv_dir,
                bridge_bin,
                contracts_dir,
            ))
        }
    }
}

fn run_statusline(socket: Option<PathBuf>, wezterm_attention: Option<PathBuf>) -> ExitCode {
    let sock = socket.unwrap_or_else(default_socket_path);
    if let Ok(resp) = uds_request_sync(&sock, &UdsRequest::Statusline, Duration::from_millis(50))
        && let Some(text) = resp.get("text").and_then(Value::as_str)
    {
        println!("{text}");
        return ExitCode::SUCCESS;
    }

    let attn_path = wezterm_attention.unwrap_or_else(default_wezterm_attention_path);
    let attn = read_wezterm_attention(&attn_path).unwrap_or_default();
    let snap = StatusSnapshot {
        healthy: false,
        blocked_panes: attn.blocked_panes,
        error_panes: attn.error_panes,
        ..StatusSnapshot::default()
    };
    println!("{}", format_statusline(&snap));
    ExitCode::SUCCESS
}

fn run_digest(
    db: Option<PathBuf>,
    out: Option<PathBuf>,
    max_events: usize,
    socket: Option<PathBuf>,
) -> ExitCode {
    if let Some(sock) = socket
        && let Ok(resp) = uds_request_sync(
            &sock,
            &UdsRequest::Digest {
                out_path: out.as_ref().map(|p| p.to_string_lossy().to_string()),
            },
            Duration::from_secs(2),
        )
        && resp.get("ok") == Some(&Value::Bool(true))
    {
        if let Some(md) = resp.get("markdown").and_then(Value::as_str) {
            print!("{md}");
        }
        return ExitCode::SUCCESS;
    }

    let db_path = db.unwrap_or_else(default_db_path);
    let store = match Store::open(&db_path) {
        Ok(s) => s,
        Err(err) => {
            eprintln!("observerd digest error: {err}");
            return ExitCode::FAILURE;
        }
    };
    let cfg = DigestConfig {
        max_events,
        ..DigestConfig::default()
    };
    let res = match out {
        Some(ref path) => write_rolling_digest(&store, &cfg, path),
        None => generate_rolling_digest(&store, &cfg),
    };
    match res {
        Ok(digest) => {
            print!("{}", digest.markdown);
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("observerd digest error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run_render_md(request_path: Option<PathBuf>, out: Option<PathBuf>) -> ExitCode {
    let raw = match request_path {
        Some(path) => match fs::read_to_string(&path) {
            Ok(s) => s,
            Err(err) => {
                eprintln!("observerd render-md read error: {err}");
                return ExitCode::FAILURE;
            }
        },
        None => {
            let mut buf = String::new();
            if let Err(err) = io::stdin().read_to_string(&mut buf) {
                eprintln!("observerd render-md stdin error: {err}");
                return ExitCode::FAILURE;
            }
            buf
        }
    };

    let mut req: MarkdownRenderRequest = match serde_json::from_str(raw.trim()) {
        Ok(r) => r,
        Err(err) => {
            eprintln!("observerd render-md invalid JSON request: {err}");
            return ExitCode::FAILURE;
        }
    };
    if let Some(override_out) = out {
        req.output_path = override_out.to_string_lossy().to_string();
    }

    match render_markdown_to_file(&req) {
        Ok(rendered) => {
            println!(
                "{}",
                json!({
                    "ok": true,
                    "output_path": rendered.output_path,
                    "template": rendered.template,
                    "sources_rendered": rendered.sources_rendered,
                    "redacted_fields": rendered.redacted_fields,
                })
            );
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("observerd render-md failed: {err}");
            ExitCode::FAILURE
        }
    }
}

async fn run_hook_pre_tool(
    socket: Option<PathBuf>,
    payload_str: Option<String>,
    bridge_bin: Option<PathBuf>,
    contracts_dir: Option<PathBuf>,
) -> ExitCode {
    let payload = read_json_payload(payload_str);

    // If a daemon socket was explicitly provided and responds, delegate to daemon.
    if let Some(sock) = socket
        && let Ok(resp) = uds_request_sync(
            &sock,
            &UdsRequest::Hook {
                event: "pre-tool".to_string(),
                payload: payload.clone(),
            },
            Duration::from_millis(200),
        )
    {
        println!("{resp}");
        return if resp.get("decision").and_then(Value::as_str) == Some("allow") {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(2)
        };
    }

    let req: PreToolRequest = serde_json::from_value(payload.clone()).unwrap_or_default();
    let local = PreToolGuard::default().evaluate(&req);
    if local.verdict == Verdict::Deny {
        println!(
            "{}",
            json!({
                "ok": true,
                "decision": "deny",
                "reason": local.reason,
                "violations": local.violations,
                "gemara_enforcement_action": "deny",
                "pre_write_sha256": local.pre_write_sha256,
            })
        );
        return ExitCode::from(2);
    }

    if let Some(bin) = bridge_bin {
        let cfg = match contracts_dir {
            Some(dir) => BridgeConfig::for_go_bridge(bin, dir),
            None => BridgeConfig::new(bin, vec![]),
        };
        let verdict = match CueBridgeClient::new(cfg) {
            Ok(client) => {
                let res = client
                    .vet_transition(&VetTransitionParams {
                        fsm: "pre_tool_guard".to_string(),
                        current_state: "running".to_string(),
                        proposed_action: if req.tool_name.is_empty() {
                            "tool_call".to_string()
                        } else {
                            req.tool_name
                        },
                        telemetry_snapshot: payload,
                        gemara_control_id: Some("OSPS-AC-03".to_string()),
                    })
                    .await;
                client.shutdown().await;
                res
            }
            Err(err) => observerd_guard::VetTransitionResult::fail_closed_deny(
                Some("OSPS-AC-03"),
                err.to_string(),
            ),
        };

        if verdict.verdict == Verdict::Deny {
            println!(
                "{}",
                json!({
                    "ok": true,
                    "decision": "deny",
                    "reason": verdict.violations.join("; "),
                    "violations": verdict.violations,
                    "gemara_enforcement_action": verdict.gemara_enforcement_action(),
                    "pre_write_sha256": local.pre_write_sha256,
                })
            );
            return ExitCode::from(2);
        }
    }

    println!(
        "{}",
        json!({
            "ok": true,
            "decision": "allow",
            "reason": local.reason,
            "violations": [],
            "gemara_enforcement_action": "allow",
            "pre_write_sha256": local.pre_write_sha256,
        })
    );
    ExitCode::SUCCESS
}

fn run_hook_post_tool(socket: Option<PathBuf>, payload_str: Option<String>) -> ExitCode {
    let payload = read_json_payload(payload_str);
    let sock = socket.unwrap_or_else(default_socket_path);
    if let Ok(resp) = uds_request_sync(
        &sock,
        &UdsRequest::Hook {
            event: "post-tool".to_string(),
            payload: payload.clone(),
        },
        Duration::from_millis(100),
    ) {
        println!("{resp}");
        return ExitCode::SUCCESS;
    }

    // Standalone fallback when daemon is not running: compute SHA-256 handoff metadata if requested.
    let handoff = if let (Some(git_head), Some(handoff_uri)) = (
        payload.get("git_head").and_then(Value::as_str),
        payload.get("handoff_uri").and_then(Value::as_str),
    ) {
        build_handoff_metadata(&HandoffRequest {
            git_head: git_head.to_string(),
            handoff_uri: handoff_uri.to_string(),
            hop_count: payload
                .get("hop_count")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(0),
            max_hops: payload
                .get("max_hops")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(3),
            reason: payload
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("compaction_preempt")
                .to_string(),
            target_mode: payload
                .get("target_mode")
                .and_then(Value::as_str)
                .unwrap_or("plan")
                .to_string(),
            payload,
        })
        .ok()
    } else {
        None
    };

    println!(
        "{}",
        json!({
            "ok": true,
            "decision": "continue",
            "reason": "post-tool processed (standalone)",
            "handoff": handoff,
        })
    );
    ExitCode::SUCCESS
}

fn run_hook_stop(socket: Option<PathBuf>, payload_str: Option<String>) -> ExitCode {
    let payload = read_json_payload(payload_str);
    let sock = socket.unwrap_or_else(default_socket_path);
    if let Ok(resp) = uds_request_sync(
        &sock,
        &UdsRequest::Hook {
            event: "stop".to_string(),
            payload,
        },
        Duration::from_millis(100),
    ) {
        println!("{resp}");
        return ExitCode::SUCCESS;
    }

    println!(
        "{}",
        json!({
            "ok": true,
            "decision": "stop",
            "reason": "session stop recorded (standalone)",
        })
    );
    ExitCode::SUCCESS
}

#[allow(clippy::too_many_arguments)]
async fn run_daemon(
    otlp_addr: SocketAddr,
    a2ui_addr: SocketAddr,
    socket: Option<PathBuf>,
    db: Option<PathBuf>,
    wezterm_attention: Option<PathBuf>,
    semconv_dir: Option<PathBuf>,
    bridge_bin: Option<PathBuf>,
    contracts_dir: Option<PathBuf>,
) -> ExitCode {
    let bridge_config = bridge_bin.map(|bin| match contracts_dir {
        Some(dir) => BridgeConfig::for_go_bridge(bin, dir),
        None => BridgeConfig::new(bin, vec![]),
    });
    let cfg = DaemonConfig {
        otlp_addr,
        a2ui_addr,
        socket_path: socket.unwrap_or_else(default_socket_path),
        db_path: Some(db.unwrap_or_else(default_db_path)),
        wezterm_attention_path: wezterm_attention.unwrap_or_else(default_wezterm_attention_path),
        semconv_dir,
        bridge_config,
    };

    let running = match RunningDaemon::start(cfg).await {
        Ok(d) => d,
        Err(err) => {
            eprintln!("observerd daemon startup error: {err}");
            return ExitCode::FAILURE;
        }
    };

    let _ = tokio::signal::ctrl_c().await;
    running.shutdown().await;
    ExitCode::SUCCESS
}
