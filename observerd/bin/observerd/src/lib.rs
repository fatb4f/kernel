//! Core runtime wiring for the unified `observerd` daemon and multi-mode CLI.

pub mod mcp;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use observerd_actuate::{A2uiServer, StatusSnapshot, format_statusline};
use observerd_context::{
    ColdBreakCause, ContextTracker, HandoffRequest, TurnWatchdogStatus, build_handoff_metadata,
};
use observerd_guard::{
    BridgeConfig, CueBridgeClient, PreToolGuard, PreToolRequest, Verdict, VetTransitionParams,
};
use observerd_ingest::{
    OtlpHttpServer, UdsRequest, UdsServer, default_socket_path, default_wezterm_attention_path,
    read_wezterm_attention,
};
use observerd_redact::{Redactor, ScrubOutcome, TelemetryEvent};
use observerd_redact::{now_rfc3339, now_unix_millis};
use observerd_store::{ShadowSoakRecord, Store};
use observerd_sync::{DigestConfig, generate_rolling_digest, write_rolling_digest};
use observerd_weaver::{
    EvaluationReport, MarkdownRenderRequest, SemConvRegistry, WeaverEngine, render_markdown_to_file,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tracing::{info, warn};

/// Errors produced by the `observerd` runtime.
#[derive(Debug, Error)]
pub enum DaemonError {
    #[error("store error: {0}")]
    Store(#[from] observerd_store::StoreError),
    #[error("ingest error: {0}")]
    Ingest(#[from] observerd_ingest::IngestError),
    #[error("actuate error: {0}")]
    Actuate(#[from] observerd_actuate::ActuateError),
    #[error("weaver error: {0}")]
    Weaver(#[from] observerd_weaver::WeaverError),
    #[error("guard error: {0}")]
    Guard(#[from] observerd_guard::GuardError),
    #[error("sync error: {0}")]
    Sync(#[from] observerd_sync::SyncError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

/// Configuration for running `observerd daemon`.
#[derive(Debug, Clone)]
pub struct DaemonConfig {
    pub otlp_addr: SocketAddr,
    pub a2ui_addr: SocketAddr,
    pub socket_path: PathBuf,
    pub db_path: Option<PathBuf>,
    pub wezterm_attention_path: PathBuf,
    pub semconv_dir: Option<PathBuf>,
    pub bridge_config: Option<BridgeConfig>,
}

impl DaemonConfig {
    #[must_use]
    pub fn default_paths() -> Self {
        Self {
            otlp_addr: "127.0.0.1:4318".parse().expect("valid loopback addr"),
            a2ui_addr: "127.0.0.1:4319".parse().expect("valid loopback addr"),
            socket_path: default_socket_path(),
            db_path: Some(default_db_path()),
            wezterm_attention_path: default_wezterm_attention_path(),
            semconv_dir: None,
            bridge_config: None,
        }
    }
}

/// Resolve default SQLite ledger path (`$XDG_STATE_HOME/observerd/observerd.sqlite3`).
#[must_use]
pub fn default_db_path() -> PathBuf {
    if let Ok(state_home) = std::env::var("XDG_STATE_HOME")
        && !state_home.trim().is_empty()
    {
        return PathBuf::from(state_home)
            .join("observerd")
            .join("observerd.sqlite3");
    }
    if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR")
        && !runtime_dir.trim().is_empty()
    {
        return PathBuf::from(runtime_dir).join("observerd.sqlite3");
    }
    PathBuf::from("/tmp/observerd.sqlite3")
}

/// Result of pushing a single telemetry event through the
/// `scrub -> weaver -> quarantine -> store` pipeline.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipelineOutcome {
    pub trace_id: String,
    pub redacted_fields: usize,
    pub quarantine_dropped: bool,
    pub persisted: bool,
    pub evaluation: EvaluationReport,
}

struct InnerState {
    store: Store,
    weaver: WeaverEngine,
    context: ContextTracker,
}

/// Thread-safe core pipeline shared across OTLP, UDS, and A2UI tasks.
#[derive(Clone)]
pub struct ObserverdCore {
    inner: Arc<Mutex<InnerState>>,
    redactor: Redactor,
    pre_tool_guard: PreToolGuard,
    bridge: Option<CueBridgeClient>,
    wezterm_attention_path: PathBuf,
    quarantine_drops: Arc<AtomicU64>,
    bridge_healthy: Arc<AtomicBool>,
}

impl ObserverdCore {
    /// Construct an `ObserverdCore` from `DaemonConfig`.
    pub fn new(config: &DaemonConfig) -> Result<Self, DaemonError> {
        let store = match &config.db_path {
            Some(path) => Store::open(path)?,
            None => Store::open_in_memory()?,
        };
        let registry = match &config.semconv_dir {
            Some(dir) => SemConvRegistry::load_from_dir(dir)?,
            None => SemConvRegistry::builtin(),
        };
        let weaver = WeaverEngine::with_host_defaults(registry);
        let bridge = match &config.bridge_config {
            Some(bcfg) => Some(CueBridgeClient::new(bcfg.clone())?),
            None => None,
        };

        Ok(Self {
            inner: Arc::new(Mutex::new(InnerState {
                store,
                weaver,
                context: ContextTracker::default(),
            })),
            redactor: Redactor::strict(),
            pre_tool_guard: PreToolGuard::default(),
            bridge,
            wezterm_attention_path: config.wezterm_attention_path.clone(),
            quarantine_drops: Arc::new(AtomicU64::new(0)),
            bridge_healthy: Arc::new(AtomicBool::new(true)),
        })
    }

    /// Execute the canonical telemetry pipeline:
    /// 1. Streaming attribute scrub (`capture_raw_prompts: false`, `#DefaultRedactedKeys`).
    /// 2. Weaver V2 rule evaluation (strict anti-recursion on `telemetry.source == "weaver.live_check"`)
    ///    and `#ShadowPromotionGate` soak counter update.
    /// 3. Quarantine drop gate on `agy.synthetic.hypothesis == true` (`observerd-redact`).
    /// 4. Persistence to `observerd-store` ONLY when admitted (never synthetic!).
    pub fn ingest_event(&self, mut event: TelemetryEvent) -> Result<PipelineOutcome, DaemonError> {
        let trace_id = event.trace_id.clone();

        // Step 1: Scrub all `#DefaultRedactedKeys` before Weaver or storage.
        let redacted_fields = self.redactor.scrub_attributes(&mut event);

        // Step 2: Weaver live-check evaluation & soak counter updates.
        let evaluation = {
            let mut state = self.inner.lock().expect("observerd state mutex poisoned");
            let report = state.weaver.evaluate(&event);

            // Sync updated soak counters into SQLite `shadow_soak` metadata table
            // (never stores raw synthetic event payloads).
            let now = now_rfc3339();
            let soak_records: Vec<ShadowSoakRecord> = state
                .weaver
                .all_soak_counters()
                .values()
                .map(|c| ShadowSoakRecord {
                    rule_id: c.rule_id.clone(),
                    min_soak_samples: c.min_soak_samples,
                    observed_samples: c.observed_samples,
                    fp_count: c.fp_count,
                    hypotheses_run: c.hypotheses_run,
                    hypotheses_matched: c.hypotheses_matched,
                    synthetic_leaked_to_prod: c.synthetic_leaked_to_prod,
                    updated_at: now.clone(),
                })
                .collect();
            for rec in &soak_records {
                state.store.upsert_shadow_soak(rec)?;
            }
            report
        };

        // Step 3: Quarantine drop boundary (`observerd-redact`).
        match self.redactor.process(event) {
            ScrubOutcome::QuarantineDrop(_drop) => {
                self.quarantine_drops.fetch_add(1, Ordering::Relaxed);
                Ok(PipelineOutcome {
                    trace_id,
                    redacted_fields,
                    quarantine_dropped: true,
                    persisted: false,
                    evaluation,
                })
            }
            ScrubOutcome::Admit(admitted) => {
                // Step 4: Persist admitted, redacted, non-synthetic event to `observerd-store`.
                let state = self.inner.lock().expect("observerd state mutex poisoned");
                state.store.insert_event(&admitted.event)?;
                Ok(PipelineOutcome {
                    trace_id,
                    redacted_fields,
                    quarantine_dropped: false,
                    persisted: true,
                    evaluation,
                })
            }
        }
    }

    /// Build a fast `StatusSnapshot` for `observerd statusline` and `GET /a2ui`.
    #[must_use]
    pub fn status_snapshot(&self) -> StatusSnapshot {
        let attention = read_wezterm_attention(&self.wezterm_attention_path).unwrap_or_default();
        let (turns, max_turns, soak_samples, persisted_events) = {
            let state = self.inner.lock().expect("observerd state mutex poisoned");
            (
                state.context.watchdog.max_active_turns(),
                state.context.watchdog.max_turns(),
                state.weaver.total_observed_samples(),
                state.store.count_events().unwrap_or(0),
            )
        };
        StatusSnapshot {
            healthy: true,
            bridge_healthy: self.bridge_healthy.load(Ordering::Relaxed),
            turns,
            max_turns,
            quarantine_drops: self.quarantine_drops.load(Ordering::Relaxed),
            soak_samples,
            blocked_panes: attention.blocked_panes,
            error_panes: attention.error_panes,
            persisted_events,
        }
    }

    /// Return current count of quarantine-dropped synthetic events.
    #[must_use]
    pub fn quarantine_drops(&self) -> u64 {
        self.quarantine_drops.load(Ordering::Relaxed)
    }

    /// Inspect all `#ShadowPromotionGate` soak counters from Weaver.
    #[must_use]
    pub fn shadow_soak_snapshot(&self) -> Vec<observerd_weaver::ShadowSoakCounters> {
        let state = self.inner.lock().expect("observerd state mutex poisoned");
        state.weaver.all_soak_counters().values().cloned().collect()
    }

    /// Query persisted event count directly from SQLite `events`.
    pub fn persisted_event_count(&self) -> Result<u64, DaemonError> {
        let state = self.inner.lock().expect("observerd state mutex poisoned");
        Ok(state.store.count_events()?)
    }

    /// Audit persisted SQLite `events` for any leaked synthetic events (must be `0`).
    pub fn persisted_synthetic_leak_count(&self) -> Result<u64, DaemonError> {
        let state = self.inner.lock().expect("observerd state mutex poisoned");
        Ok(state.store.count_synthetic_leaks()?)
    }

    /// Fetch events correlated by `trace_id` from SQLite.
    pub fn query_events_by_trace(
        &self,
        trace_id: &str,
    ) -> Result<Vec<observerd_store::StoredEvent>, DaemonError> {
        let state = self.inner.lock().expect("observerd state mutex poisoned");
        Ok(state.store.query_by_trace_id(trace_id)?)
    }

    /// Handle a single NDJSON UDS request matching `docs/references/bridge-protocol.md`.
    pub async fn handle_uds_request(&self, req: UdsRequest) -> Value {
        match req {
            UdsRequest::Statusline => {
                let snap = self.status_snapshot();
                json!({
                    "ok": true,
                    "text": format_statusline(&snap),
                    "quarantine_drops": snap.quarantine_drops,
                    "blocked_panes": snap.blocked_panes,
                    "turns": snap.turns,
                })
            }
            UdsRequest::Health => {
                let bridge_ok = if let Some(ref bridge) = self.bridge {
                    let ok = bridge.health().await.is_ok();
                    self.bridge_healthy.store(ok, Ordering::Relaxed);
                    ok
                } else {
                    true
                };
                json!({
                    "ok": true,
                    "status": "running",
                    "bridge_healthy": bridge_ok,
                    "quarantine_drops": self.quarantine_drops.load(Ordering::Relaxed),
                })
            }
            UdsRequest::Hook { event, payload } => self.handle_hook(&event, payload).await,
            UdsRequest::Digest { out_path } => {
                let res = {
                    let state = self.inner.lock().expect("observerd state mutex poisoned");
                    let cfg = DigestConfig::default();
                    match out_path {
                        Some(ref p) if !p.trim().is_empty() => {
                            write_rolling_digest(&state.store, &cfg, Path::new(p))
                        }
                        _ => generate_rolling_digest(&state.store, &cfg),
                    }
                };
                match res {
                    Ok(digest) => json!({
                        "ok": true,
                        "markdown": digest.markdown,
                        "events_summarized": digest.events_summarized,
                        "truncated": digest.truncated,
                    }),
                    Err(err) => json!({"ok": false, "error": err.to_string()}),
                }
            }
            UdsRequest::RenderMd { request } => {
                match serde_json::from_value::<MarkdownRenderRequest>(request) {
                    Ok(parsed) => match render_markdown_to_file(&parsed) {
                        Ok(rendered) => json!({
                            "ok": true,
                            "markdown": rendered.markdown,
                            "template": rendered.template,
                            "sources_rendered": rendered.sources_rendered,
                            "redacted_fields": rendered.redacted_fields,
                        }),
                        Err(err) => json!({"ok": false, "error": err.to_string()}),
                    },
                    Err(err) => json!({
                        "ok": false,
                        "error": format!("invalid #MarkdownRenderRequest: {err}")
                    }),
                }
            }
            UdsRequest::Ingest { event } => match self.ingest_event(event) {
                Ok(outcome) => json!({
                    "ok": true,
                    "outcome": outcome,
                }),
                Err(err) => json!({"ok": false, "error": err.to_string()}),
            },
        }
    }

    async fn handle_hook(&self, event: &str, payload: Value) -> Value {
        match event {
            "pre-tool" => {
                let req: PreToolRequest =
                    serde_json::from_value(payload.clone()).unwrap_or_default();
                let local = self.pre_tool_guard.evaluate(&req);
                if local.verdict == Verdict::Deny {
                    return json!({
                        "ok": true,
                        "decision": "deny",
                        "reason": local.reason,
                        "violations": local.violations,
                        "gemara_enforcement_action": "deny",
                        "pre_write_sha256": local.pre_write_sha256,
                    });
                }

                if let Some(ref bridge) = self.bridge {
                    let verdict = bridge
                        .vet_transition(&VetTransitionParams {
                            fsm: "pre_tool_guard".to_string(),
                            current_state: "running".to_string(),
                            proposed_action: if req.tool_name.is_empty() {
                                "tool_call".to_string()
                            } else {
                                req.tool_name.clone()
                            },
                            telemetry_snapshot: payload,
                            gemara_control_id: Some("OSPS-AC-03".to_string()),
                        })
                        .await;
                    if verdict.verdict == Verdict::Deny {
                        self.bridge_healthy.store(false, Ordering::Relaxed);
                        return json!({
                            "ok": true,
                            "decision": "deny",
                            "reason": verdict.violations.join("; "),
                            "violations": verdict.violations,
                            "gemara_enforcement_action": verdict.gemara_enforcement_action(),
                            "pre_write_sha256": local.pre_write_sha256,
                        });
                    }
                    self.bridge_healthy.store(true, Ordering::Relaxed);
                }

                json!({
                    "ok": true,
                    "decision": "allow",
                    "reason": local.reason,
                    "violations": [],
                    "gemara_enforcement_action": "allow",
                    "pre_write_sha256": local.pre_write_sha256,
                })
            }
            "post-tool" => {
                let session_id = payload
                    .get("session_id")
                    .and_then(Value::as_str)
                    .unwrap_or("default")
                    .to_string();
                let context_tokens = payload
                    .get("context_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let ttft_ms = payload.get("ttft_ms").and_then(Value::as_u64).unwrap_or(0);
                let cache_read = payload
                    .get("cache_read_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let cache_create = payload
                    .get("cache_creation_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let cold_break = payload
                    .get("cold_break_cause")
                    .and_then(|v| serde_json::from_value::<ColdBreakCause>(v.clone()).ok());

                let (turn_status, ttft_sample) = {
                    let mut state = self.inner.lock().expect("observerd state mutex poisoned");
                    let ts = state.context.watchdog.record_turn(&session_id);
                    if cache_read > 0 || cache_create > 0 || cold_break.is_some() {
                        state
                            .context
                            .kv_cache
                            .record_sample(cache_read, cache_create, cold_break);
                    }
                    let sample = state.context.ttft.observe(context_tokens, ttft_ms);
                    (ts, sample)
                };

                let handoff = if let (Some(git_head), Some(handoff_uri)) = (
                    payload.get("git_head").and_then(Value::as_str),
                    payload.get("handoff_uri").and_then(Value::as_str),
                ) {
                    let hreq = HandoffRequest {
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
                        payload: payload.clone(),
                    };
                    build_handoff_metadata(&hreq).ok()
                } else {
                    None
                };

                let turns = match turn_status {
                    TurnWatchdogStatus::Ok { turns, .. }
                    | TurnWatchdogStatus::Warning { turns, .. }
                    | TurnWatchdogStatus::Breached { turns, .. } => turns,
                };
                let ev = TelemetryEvent::new(
                    "agy.hook.post_tool",
                    "agy.cli",
                    format!("post-{session_id}-{turns}"),
                )
                .with_attr("agy.session.id", json!(session_id))
                .with_attr("agy.worker.turns", json!(turns))
                .with_attr("agy.context.tokens", json!(context_tokens))
                .with_attr("agy.context.ttft_ms", json!(ttft_ms));
                let _ = self.ingest_event(ev);

                let (decision, reason) = match turn_status {
                    TurnWatchdogStatus::Breached { turns, max_turns } => (
                        "stop",
                        format!("turn watchdog breached ({turns}/{max_turns})"),
                    ),
                    TurnWatchdogStatus::Warning { turns, max_turns } => (
                        "continue",
                        format!("turn watchdog warning ({turns}/{max_turns})"),
                    ),
                    TurnWatchdogStatus::Ok { turns, max_turns } => {
                        ("continue", format!("turn {turns}/{max_turns} ok"))
                    }
                };

                json!({
                    "ok": true,
                    "decision": decision,
                    "reason": reason,
                    "turn_status": turn_status,
                    "ttft": ttft_sample,
                    "handoff": handoff,
                })
            }
            "stop" => {
                let session_id = payload
                    .get("session_id")
                    .and_then(Value::as_str)
                    .unwrap_or("default")
                    .to_string();
                {
                    let mut state = self.inner.lock().expect("observerd state mutex poisoned");
                    state.context.watchdog.reset_session(&session_id);
                }
                let ev = TelemetryEvent::new(
                    "agy.hook.stop",
                    "agy.cli",
                    format!("stop-{session_id}-{}", now_unix_millis()),
                )
                .with_attr("agy.session.id", json!(session_id));
                let _ = self.ingest_event(ev);
                json!({
                    "ok": true,
                    "decision": "stop",
                    "reason": format!("session `{session_id}` finalized"),
                })
            }
            other => json!({
                "ok": false,
                "decision": "deny",
                "reason": format!("unsupported hook event `{other}`"),
            }),
        }
    }
}

/// Running handle for an embedded or standalone `observerd daemon` instance.
pub struct RunningDaemon {
    pub core: ObserverdCore,
    pub otlp_addr: SocketAddr,
    pub a2ui_addr: SocketAddr,
    pub socket_path: PathBuf,
    tasks: Vec<JoinHandle<()>>,
}

impl RunningDaemon {
    /// Bind and spawn OTLP `:4318`, A2UI `:4319`, `0600` UDS server, and pipeline worker.
    pub async fn start(config: DaemonConfig) -> Result<Self, DaemonError> {
        let core = ObserverdCore::new(&config)?;
        let otlp_server = OtlpHttpServer::bind(config.otlp_addr).await?;
        let otlp_addr = otlp_server.local_addr();
        let a2ui_server = A2uiServer::bind(config.a2ui_addr).await?;
        let a2ui_addr = a2ui_server.local_addr();
        let uds_server = UdsServer::bind(&config.socket_path)?;
        let socket_path = uds_server.socket_path().to_path_buf();

        let (tx, mut rx) = mpsc::channel::<TelemetryEvent>(1024);

        let core_ingest = core.clone();
        let ingest_task = tokio::spawn(async move {
            while let Some(ev) = rx.recv().await {
                if let Err(err) = core_ingest.ingest_event(ev) {
                    warn!(error = %err, "failed to process telemetry event");
                }
            }
        });

        let otlp_task = tokio::spawn(async move {
            if let Err(err) = otlp_server.serve(tx).await {
                warn!(error = %err, "OTLP HTTP server exited");
            }
        });

        let core_a2ui = core.clone();
        let a2ui_task = tokio::spawn(async move {
            if let Err(err) = a2ui_server.serve(move || core_a2ui.status_snapshot()).await {
                warn!(error = %err, "A2UI HTTP server exited");
            }
        });

        let core_uds = core.clone();
        let uds_task = tokio::spawn(async move {
            if let Err(err) = uds_server
                .serve(move |req| {
                    let c = core_uds.clone();
                    async move { c.handle_uds_request(req).await }
                })
                .await
            {
                warn!(error = %err, "UDS server exited");
            }
        });

        info!(
            %otlp_addr,
            %a2ui_addr,
            socket = %socket_path.display(),
            "observerd daemon started"
        );

        Ok(Self {
            core,
            otlp_addr,
            a2ui_addr,
            socket_path,
            tasks: vec![ingest_task, otlp_task, a2ui_task, uds_task],
        })
    }

    /// Abort background listeners, shut down bridge child, and clean up the UDS socket file.
    pub async fn shutdown(self) {
        for handle in self.tasks {
            handle.abort();
        }
        if let Some(ref bridge) = self.core.bridge {
            bridge.shutdown().await;
        }
        if self.socket_path.exists() {
            let _ = std::fs::remove_file(&self.socket_path);
        }
    }
}
