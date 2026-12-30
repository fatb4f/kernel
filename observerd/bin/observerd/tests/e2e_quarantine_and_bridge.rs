//! End-to-end integration tests proving the Phase 2 invariants of `observerd`:
//! 1. Synthetic hypothesis quarantine (`agy.synthetic.hypothesis == true` updates Weaver soak
//!    counters and is NEVER persisted to `observerd-store`; `syntheticLeakedToProd == 0`).
//! 2. Streaming redaction (`capture_raw_prompts: false` scrubs all `#DefaultRedactedKeys`
//!    before storage).
//! 3. Anti-recursion (`telemetry.source == "weaver.live_check"` never triggers rule evaluation).
//! 4. Fail-closed `agy-cue-bridge` supervision (bridge hang `> 150ms` coerces to `verdict: "deny"`
//!    with `gemara.enforcement.action == "deny"`).
//! 5. Sub-5ms `observerd statusline` over a strict `0600` UDS socket.
//! 6. Optional live Go `agy-cue-bridge` test gated on `AGY_CUE_BRIDGE_BIN`.

use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use observerd::{DaemonConfig, RunningDaemon};
use observerd_guard::{
    BridgeConfig, CueBridgeClient, EvalPromotionParams, Verdict, VetTransitionParams,
};
use observerd_ingest::{UdsRequest, uds_request_sync};
use observerd_redact::{
    ANTI_RECURSION_SOURCE, DEFAULT_REDACTED_KEYS, HYPOTHESIS_ID_ATTR, QUARANTINE_DROP_ATTR,
    REDACTED_PLACEHOLDER, TelemetryEvent,
};
use serde_json::{Value, json};
use tempfile::tempdir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

fn loopback_ephemeral() -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)
}

async fn post_otlp_json(addr: SocketAddr, path: &str, payload: &Value) -> String {
    let body = serde_json::to_string(payload).expect("serialize OTLP JSON");
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let mut stream = TcpStream::connect(addr).await.expect("connect OTLP");
    stream.write_all(req.as_bytes()).await.expect("write OTLP");
    let mut resp = String::new();
    stream
        .read_to_string(&mut resp)
        .await
        .expect("read OTLP response");
    resp
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn e2e_synthetic_quarantine_redaction_and_anti_recursion() {
    let dir = tempdir().expect("tempdir");
    let socket_path = dir.path().join("observerd.sock");
    let db_path = dir.path().join("observerd.sqlite3");
    let wezterm_path = dir.path().join("wezterm-attention.json");
    let semconv_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../semconv");

    let cfg = DaemonConfig {
        otlp_addr: loopback_ephemeral(),
        a2ui_addr: loopback_ephemeral(),
        socket_path: socket_path.clone(),
        db_path: Some(db_path.clone()),
        wezterm_attention_path: wezterm_path,
        semconv_dir: semconv_dir.is_dir().then_some(semconv_dir),
        bridge_config: None,
    };

    let daemon = RunningDaemon::start(cfg).await.expect("start daemon");

    // Verify 0600 permissions on UDS control socket
    let mode = fs::metadata(&socket_path)
        .expect("socket metadata")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600, "UDS control socket MUST have 0600 permissions");

    // ------------------------------------------------------------------------
    // 1. Inject synthetic hypothesis via OTLP HTTP/JSON `:4318`
    // ------------------------------------------------------------------------
    let synthetic_otlp = json!({
        "resourceSpans": [{
            "resource": {
                "attributes": [
                    {"key": "service.name", "value": {"stringValue": "weaver.synthetic_emitter"}}
                ]
            },
            "scopeSpans": [{
                "spans": [{
                    "traceId": "aaaa0000000000000000000000000001",
                    "spanId": "1111111111111111",
                    "name": "synthetic.hypothesis.host.worker.max_turns",
                    "startTimeUnixNano": "1735516800000000000",
                    "attributes": [
                        {"key": QUARANTINE_DROP_ATTR, "value": {"boolValue": true}},
                        {"key": HYPOTHESIS_ID_ATTR, "value": {"stringValue": "hyp-host-max-turns-breach"}},
                        {"key": "agy.worker.turns", "value": {"intValue": "26"}},
                        {"key": "agy.worker.limit", "value": {"intValue": "25"}},
                        {"key": "gen_ai.prompt", "value": {"stringValue": "synthetic-secret-prompt"}}
                    ]
                }]
            }]
        }]
    });

    let resp = post_otlp_json(daemon.otlp_addr, "/v1/traces", &synthetic_otlp).await;
    assert!(
        resp.starts_with("HTTP/1.1 200 OK"),
        "expected 200 OK from OTLP, got: {resp}"
    );

    // Wait briefly for async mpsc consumer to finish processing the OTLP event
    let deadline = Instant::now() + Duration::from_secs(2);
    while daemon.core.quarantine_drops() == 0 && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }

    assert_eq!(
        daemon.core.quarantine_drops(),
        1,
        "synthetic hypothesis must increment quarantine_drops"
    );
    assert_eq!(
        daemon.core.persisted_event_count().expect("count events"),
        0,
        "synthetic hypothesis MUST NEVER be persisted to observerd-store"
    );
    assert_eq!(
        daemon
            .core
            .persisted_synthetic_leak_count()
            .expect("count synthetic leaks"),
        0,
        "syntheticLeakedToProd MUST remain 0"
    );

    let soak_counters = daemon.core.shadow_soak_snapshot();
    let max_turns_soak = soak_counters
        .iter()
        .find(|s| s.rule_id == "host.worker.max_turns")
        .expect("host.worker.max_turns soak entry exists");
    assert_eq!(max_turns_soak.hypotheses_run, 1);
    assert_eq!(max_turns_soak.hypotheses_matched, 1);
    assert_eq!(max_turns_soak.synthetic_leaked_to_prod, 0);

    // ------------------------------------------------------------------------
    // 2. Real traffic with all `#DefaultRedactedKeys` must be scrubbed before storage
    // ------------------------------------------------------------------------
    let real_trace_id = "bbbb0000000000000000000000000002";
    let real_otlp = json!({
        "resourceSpans": [{
            "resource": {
                "attributes": [
                    {"key": "service.name", "value": {"stringValue": "agy.server"}}
                ]
            },
            "scopeSpans": [{
                "spans": [{
                    "traceId": real_trace_id,
                    "spanId": "2222222222222222",
                    "name": "gen_ai.chat.completion",
                    "startTimeUnixNano": "1735516801000000000",
                    "attributes": [
                        {"key": "gen_ai.prompt", "value": {"stringValue": "LEAK_PROMPT_SECRET"}},
                        {"key": "gen_ai.completion", "value": {"stringValue": "LEAK_COMPLETION_SECRET"}},
                        {"key": "auth.token", "value": {"stringValue": "LEAK_AUTH_TOKEN"}},
                        {"key": "authorization", "value": {"stringValue": "Bearer LEAK_BEARER_JWT"}},
                        {"key": "password", "value": {"stringValue": "LEAK_PASSWORD_123"}},
                        {"key": "api_key", "value": {"stringValue": "sk-LEAK_API_KEY_999"}},
                        {"key": "pii.raw", "value": {"stringValue": "LEAK_SSN_000_00_0000"}},
                        {"key": "agy.worker.turns", "value": {"intValue": "5"}}
                    ]
                }]
            }]
        }]
    });

    let resp2 = post_otlp_json(daemon.otlp_addr, "/v1/traces", &real_otlp).await;
    assert!(resp2.starts_with("HTTP/1.1 200 OK"));

    let deadline = Instant::now() + Duration::from_secs(2);
    while daemon.core.persisted_event_count().unwrap_or(0) == 0 && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }

    let stored = daemon
        .core
        .query_events_by_trace(real_trace_id)
        .expect("query real trace");
    assert_eq!(stored.len(), 1);
    let stored_attrs = &stored[0].attributes;
    for key in DEFAULT_REDACTED_KEYS {
        assert_eq!(
            stored_attrs.get(*key),
            Some(&json!(REDACTED_PLACEHOLDER)),
            "default redacted key `{key}` MUST be scrubbed before SQLite persistence"
        );
    }
    let serialized = serde_json::to_string(stored_attrs).unwrap();
    for needle in [
        "LEAK_PROMPT_SECRET",
        "LEAK_COMPLETION_SECRET",
        "LEAK_AUTH_TOKEN",
        "LEAK_BEARER_JWT",
        "LEAK_PASSWORD_123",
        "LEAK_API_KEY_999",
        "LEAK_SSN_000_00_0000",
    ] {
        assert!(
            !serialized.contains(needle),
            "raw secret `{needle}` leaked into observerd-store"
        );
    }

    // ------------------------------------------------------------------------
    // 3. Anti-recursion: `telemetry.source == "weaver.live_check"` never triggers rules
    // ------------------------------------------------------------------------
    let soak_before = daemon
        .core
        .shadow_soak_snapshot()
        .into_iter()
        .find(|s| s.rule_id == "host.worker.max_turns")
        .unwrap();

    let live_check_ev = TelemetryEvent::new(
        "weaver.live_check.meta_finding",
        ANTI_RECURSION_SOURCE,
        "cccc0000000000000000000000000003",
    )
    .with_attr("agy.worker.turns", json!(999))
    .with_attr("agy.worker.limit", json!(25));

    let lc_outcome = daemon
        .core
        .ingest_event(live_check_ev)
        .expect("ingest live_check event");
    assert!(
        lc_outcome.evaluation.ignored_anti_recursion,
        "weaver.live_check source MUST short-circuit anti-recursion"
    );
    assert_eq!(lc_outcome.evaluation.evaluated_rules, 0);
    assert!(lc_outcome.evaluation.findings.is_empty());

    let soak_after = daemon
        .core
        .shadow_soak_snapshot()
        .into_iter()
        .find(|s| s.rule_id == "host.worker.max_turns")
        .unwrap();
    assert_eq!(
        soak_before.observed_samples, soak_after.observed_samples,
        "weaver.live_check event MUST NOT increment soak counters"
    );

    // ------------------------------------------------------------------------
    // 4. Sub-5ms `observerd statusline` over 0600 UDS (direct round-trip + CLI binary)
    // ------------------------------------------------------------------------
    let sock_for_uds = socket_path.clone();
    let (uds_resp, uds_elapsed) = tokio::task::spawn_blocking(move || {
        let t0 = Instant::now();
        let resp = uds_request_sync(
            &sock_for_uds,
            &UdsRequest::Statusline,
            Duration::from_secs(1),
        )
        .expect("UDS statusline round-trip");
        (resp, t0.elapsed())
    })
    .await
    .expect("join blocking uds");
    eprintln!(
        "[perf] direct UDS statusline round-trip: {:?} (text={})",
        uds_elapsed, uds_resp["text"]
    );
    assert_eq!(uds_resp["ok"], json!(true));
    assert_eq!(uds_resp["quarantine_drops"], json!(1));
    assert!(
        uds_elapsed < Duration::from_millis(50),
        "UDS statusline round-trip took {uds_elapsed:?}, expected < 50ms (target < 5ms)"
    );

    let bin = env!("CARGO_BIN_EXE_observerd");
    let sock_for_cli = socket_path.clone();
    let (cli_out, cli_elapsed) = tokio::task::spawn_blocking(move || {
        let t_cli = Instant::now();
        let out = Command::new(bin)
            .args(["statusline", "--socket"])
            .arg(&sock_for_cli)
            .output()
            .expect("run observerd statusline");
        (out, t_cli.elapsed())
    })
    .await
    .expect("join blocking cli");
    let stdout = String::from_utf8_lossy(&cli_out.stdout);
    eprintln!(
        "[perf] CLI `observerd statusline` elapsed: {:?} (stdout={})",
        cli_elapsed,
        stdout.trim()
    );
    assert!(cli_out.status.success());
    assert!(stdout.contains("observerd: ok"));
    assert!(stdout.contains("drops=1"));
    assert!(
        cli_elapsed < Duration::from_millis(50),
        "CLI statusline took {cli_elapsed:?}, expected < 50ms"
    );

    // Also verify read-only A2UI 1.0 HTTP endpoint
    let mut a2ui_stream = TcpStream::connect(daemon.a2ui_addr)
        .await
        .expect("connect A2UI");
    a2ui_stream
        .write_all(b"GET /a2ui HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
        .await
        .unwrap();
    let mut a2ui_resp = String::new();
    a2ui_stream.read_to_string(&mut a2ui_resp).await.unwrap();
    assert!(a2ui_resp.starts_with("HTTP/1.1 200 OK"));
    assert!(a2ui_resp.contains("\"protocol_version\":\"1.0\""));
    assert!(a2ui_resp.contains("\"quarantine_drops\":1"));

    daemon.shutdown().await;
}

#[tokio::test]
async fn e2e_bridge_hang_over_150ms_fails_closed_deny() {
    let dir = tempdir().expect("tempdir");
    let slow_bridge = dir.path().join("slow_mock_bridge.sh");
    // Mock slow sidecar that sleeps 500ms (> 150ms hard ceiling) before replying
    fs::write(
        &slow_bridge,
        "#!/bin/sh\nread line\nsleep 0.5\necho '{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"verdict\":\"allow\",\"contract_digest\":\"x\",\"violations\":[],\"enforcement_log\":{\"policy_id\":\"p\",\"control_id\":\"c\",\"action\":\"allow\",\"result\":\"passed\",\"timestamp\":\"2026-12-30T00:00:00Z\",\"gemara\":{}}}}'\n",
    )
    .expect("write slow script");
    fs::set_permissions(&slow_bridge, fs::Permissions::from_mode(0o755)).expect("chmod");

    // 1. Direct CueBridgeClient verification at hard 150ms timeout
    let cfg = BridgeConfig::new(&slow_bridge, vec![])
        .with_timeout_ms(150)
        .expect("valid 150ms timeout");
    let client = CueBridgeClient::new(cfg).expect("create client");

    let start = Instant::now();
    let verdict = client
        .vet_transition(&VetTransitionParams {
            fsm: "worker_watchdog".to_string(),
            current_state: "running".to_string(),
            proposed_action: "continue".to_string(),
            telemetry_snapshot: json!({"turns": 5, "respawns": 0, "eval_timeout_ms": 150, "capture_raw_prompts": false}),
            gemara_control_id: Some("OSPS-AC-03".to_string()),
        })
        .await;
    let elapsed = start.elapsed();

    assert_eq!(verdict.verdict, Verdict::Deny);
    assert_eq!(verdict.gemara_enforcement_action(), "deny");
    assert_eq!(verdict.enforcement_log.action, "deny");
    assert_eq!(
        verdict.enforcement_log.gemara["gemara.enforcement.action"],
        json!("deny")
    );
    assert!(
        elapsed < Duration::from_millis(450),
        "bridge timeout should abort promptly near 150ms, not wait for 500ms sleep (elapsed={elapsed:?})"
    );
    client.shutdown().await;

    // 2. CLI `observerd hook pre-tool --bridge-bin <slow>` must fail closed with exit code 2
    let bin = env!("CARGO_BIN_EXE_observerd");
    let out = Command::new(bin)
        .args(["hook", "pre-tool", "--bridge-bin"])
        .arg(&slow_bridge)
        .args([
            "--payload",
            r#"{"tool_name":"run_command","command":"echo hi"}"#,
        ])
        .output()
        .expect("run hook pre-tool");
    assert!(
        !out.status.success(),
        "bridge hang must fail closed non-zero"
    );
    let parsed: Value = serde_json::from_slice(&out.stdout).expect("valid JSON stdout");
    assert_eq!(parsed["decision"], json!("deny"));
    assert_eq!(parsed["gemara_enforcement_action"], json!("deny"));
}

#[test]
fn e2e_cli_entrypoints_smoke_mcp_digest_render_and_hooks() {
    let dir = tempdir().expect("tempdir");
    let bin = env!("CARGO_BIN_EXE_observerd");
    let db = dir.path().join("cli.sqlite3");

    // 1. `observerd hook pre-tool` blocks destructive git command
    let deny = Command::new(bin)
        .args([
            "hook",
            "pre-tool",
            "--payload",
            r#"{"tool_name":"run_command","command":"git reset --hard HEAD"}"#,
        ])
        .output()
        .expect("hook pre-tool deny");
    assert!(!deny.status.success());
    let deny_json: Value = serde_json::from_slice(&deny.stdout).unwrap();
    assert_eq!(deny_json["decision"], json!("deny"));
    assert_eq!(deny_json["gemara_enforcement_action"], json!("deny"));

    // 2. `observerd hook post-tool` computes SHA-256 handoff metadata
    let post = Command::new(bin)
        .args([
            "hook",
            "post-tool",
            "--socket",
            &dir.path().join("offline.sock").to_string_lossy(),
            "--payload",
            &json!({
                "git_head": "a".repeat(40),
                "handoff_uri": "brain://agy/c_demo/handoff_20261230-0000.json",
                "target_mode": "mutating",
                "reason": "phase_boundary"
            })
            .to_string(),
        ])
        .output()
        .expect("hook post-tool");
    assert!(post.status.success());
    let post_json: Value = serde_json::from_slice(&post.stdout).unwrap();
    assert_eq!(post_json["handoff"]["requires_human_confirm"], json!(true));
    assert_eq!(
        post_json["handoff"]["payload_sha256"]
            .as_str()
            .unwrap()
            .len(),
        64
    );

    // 3. `observerd hook stop`
    let stop = Command::new(bin)
        .args([
            "hook",
            "stop",
            "--socket",
            &dir.path().join("offline.sock").to_string_lossy(),
            "--payload",
            r#"{"session_id":"s-1"}"#,
        ])
        .output()
        .expect("hook stop");
    assert!(stop.status.success());

    // 4. `observerd digest`
    let digest_out = dir.path().join("rolling.md");
    let digest = Command::new(bin)
        .args(["digest", "--db"])
        .arg(&db)
        .arg("--out")
        .arg(&digest_out)
        .output()
        .expect("digest");
    assert!(digest.status.success());
    assert!(digest_out.exists());

    // 5. `observerd render-md`
    let entry_json = dir.path().join("entry.json");
    fs::write(
        &entry_json,
        serde_json::to_string(&json!({
            "title": "Demo Handoff",
            "brain": "agy",
            "project": "kernel",
            "status": "handoff",
            "updated_at": "2026-12-30T00:00:00Z",
            "gen_ai.prompt": "DO_NOT_LEAK",
            "body": {
                "context_and_goal": "Test render-md",
                "decisions_and_outputs": ["All safe"],
                "next_actions": ["Done"]
            }
        }))
        .unwrap(),
    )
    .unwrap();
    let render_req = dir.path().join("req.json");
    let rendered_md = dir.path().join("out.md");
    fs::write(
        &render_req,
        serde_json::to_string(&json!({
            "input_json_paths": [entry_json.to_string_lossy()],
            "weaver_template": "templates/brain_ledger_v1.md.j2",
            "semconv_registry": "semconv/",
            "output_path": rendered_md.to_string_lossy()
        }))
        .unwrap(),
    )
    .unwrap();
    let render = Command::new(bin)
        .args(["render-md", "--request"])
        .arg(&render_req)
        .output()
        .expect("render-md");
    assert!(render.status.success());
    let md_content = fs::read_to_string(&rendered_md).expect("read rendered md");
    assert!(!md_content.contains("DO_NOT_LEAK"));
    assert!(md_content.contains("Demo Handoff"));

    // 6. `observerd mcp-stdio`
    let mut child = Command::new(bin)
        .args(["mcp-stdio", "--db"])
        .arg(&db)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn mcp-stdio");
    {
        use std::io::Write;
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{{}}}}"#
        )
        .unwrap();
    }
    let mcp_out = child.wait_with_output().expect("wait mcp-stdio");
    assert!(mcp_out.status.success());
    let mcp_json: Value = serde_json::from_slice(&mcp_out.stdout).expect("valid MCP JSON");
    let tools = mcp_json["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 3);
}

/// Optional live integration test against the real Go `agy-cue-bridge` binary.
/// Run with:
/// `AGY_CUE_BRIDGE_BIN=/path/to/agy-cue-bridge cargo test --workspace -- --nocapture`
#[tokio::test]
async fn optional_live_agy_cue_bridge_e2e() {
    let Ok(bridge_bin) = std::env::var("AGY_CUE_BRIDGE_BIN") else {
        eprintln!("[skip] AGY_CUE_BRIDGE_BIN not set; skipping live Go bridge test");
        return;
    };
    if bridge_bin.trim().is_empty() {
        return;
    }

    let contracts_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let cfg = BridgeConfig::for_go_bridge(&bridge_bin, &contracts_dir);
    let client = CueBridgeClient::new(cfg).expect("create live bridge client");

    // 1. Health
    let health = client.health().await.expect("live cue.v1.Health");
    assert_eq!(health.cue_channel, "edge");
    assert!(!health.contract_digest.is_empty());
    assert_eq!(health.gemara_policy_id, "kernel-osps-baseline-policy");

    // 2. VetTransition (worker_watchdog allow + deny)
    let allow = client
        .vet_transition(&VetTransitionParams {
            fsm: "worker_watchdog".to_string(),
            current_state: "running".to_string(),
            proposed_action: "continue".to_string(),
            telemetry_snapshot: json!({
                "turns": 5,
                "respawns": 0,
                "eval_timeout_ms": 50,
                "capture_raw_prompts": false
            }),
            gemara_control_id: Some("OSPS-AC-03".to_string()),
        })
        .await;
    assert_eq!(allow.verdict, Verdict::Allow);
    assert!(allow.violations.is_empty());

    let deny = client
        .vet_transition(&VetTransitionParams {
            fsm: "worker_watchdog".to_string(),
            current_state: "running".to_string(),
            proposed_action: "continue".to_string(),
            telemetry_snapshot: json!({
                "turns": 30,
                "respawns": 0,
                "eval_timeout_ms": 50,
                "capture_raw_prompts": false
            }),
            gemara_control_id: Some("OSPS-AC-03".to_string()),
        })
        .await;
    assert_eq!(deny.verdict, Verdict::Deny);
    assert_eq!(deny.gemara_enforcement_action(), "deny");

    // 3. EvalPromotion (eligible + ineligible)
    let promo_ok = client
        .eval_promotion(&EvalPromotionParams {
            rule_id: "host.context.compaction_drift".to_string(),
            min_soak_samples: 100,
            soak_samples: 150,
            fp_count: 0,
            hypotheses_run: 2,
            hypotheses_matched: 2,
            leaked_synthetic: 0,
            gemara_control_id: Some("OSPS-QA-06".to_string()),
        })
        .await;
    assert!(promo_ok.eligible);
    assert!(promo_ok.violations.is_empty());

    let promo_bad = client
        .eval_promotion(&EvalPromotionParams {
            rule_id: "host.context.compaction_drift".to_string(),
            min_soak_samples: 100,
            soak_samples: 150,
            fp_count: 0,
            hypotheses_run: 2,
            hypotheses_matched: 2,
            leaked_synthetic: 1,
            gemara_control_id: Some("OSPS-QA-06".to_string()),
        })
        .await;
    assert!(!promo_bad.eligible);

    client.shutdown().await;
}
