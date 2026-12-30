//! Fail-closed `agy-cue-bridge` JSON-RPC 2.0 supervisor (`<= 150ms` deadline)
//! and deterministic `observerd hook pre-tool` destructive git/fs/secret blocker.
//!
//! Wire contract: `kernel/specs/bridge-protocol.md`
//! Contract invariants: `kernel/projections/host/plant_contract.cue` (`eval_timeout_ms <= 150`, `fail_closed: true`)

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use observerd_redact::DEFAULT_GEMARA_POLICY_ID;
use observerd_redact::now_rfc3339;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use thiserror::Error;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::Mutex;
use tracing::warn;

/// Hard maximum RPC deadline enforced by `kernel/projections/host/plant_contract.cue`.
pub const MAX_EVAL_TIMEOUT_MS: u64 = 150;
/// Minimum allowed RPC deadline (`kernel/projections/host/plant_contract.cue`).
pub const MIN_EVAL_TIMEOUT_MS: u64 = 10;

/// Errors returned by non-verdict bridge RPCs or invalid configuration.
#[derive(Debug, Error)]
pub enum GuardError {
    #[error(
        "eval_timeout_ms {0} violates contract bounds ({MIN_EVAL_TIMEOUT_MS}..={MAX_EVAL_TIMEOUT_MS})"
    )]
    InvalidTimeoutMs(u64),
    #[error("failed to spawn agy-cue-bridge `{binary}`: {source}")]
    Spawn {
        binary: String,
        #[source]
        source: std::io::Error,
    },
    #[error("bridge RPC timed out after {0}ms")]
    Timeout(u64),
    #[error("bridge EOF or unexpected child exit: {0}")]
    ChildTerminated(String),
    #[error("malformed JSON-RPC response: {0}")]
    MalformedResponse(String),
    #[error("JSON-RPC error {code}: {message}")]
    RpcError { code: i64, message: String },
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

/// Configuration for supervising `agy-cue-bridge` over NDJSON `stdio`.
#[derive(Debug, Clone)]
pub struct BridgeConfig {
    pub binary: PathBuf,
    pub args: Vec<String>,
    pub timeout_ms: u64,
    pub working_dir: Option<PathBuf>,
}

impl BridgeConfig {
    /// Construct a bridge config using the canonical `150ms` deadline.
    pub fn new(binary: impl Into<PathBuf>, args: Vec<String>) -> Self {
        Self {
            binary: binary.into(),
            args,
            timeout_ms: MAX_EVAL_TIMEOUT_MS,
            working_dir: None,
        }
    }

    /// Configure a custom timeout strictly within `10..=150ms`.
    pub fn with_timeout_ms(mut self, timeout_ms: u64) -> Result<Self, GuardError> {
        if !(MIN_EVAL_TIMEOUT_MS..=MAX_EVAL_TIMEOUT_MS).contains(&timeout_ms) {
            return Err(GuardError::InvalidTimeoutMs(timeout_ms));
        }
        self.timeout_ms = timeout_ms;
        Ok(self)
    }

    /// Set working directory for the bridge child process.
    #[must_use]
    pub fn with_working_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.working_dir = Some(dir.into());
        self
    }

    /// Standard invocation for the Go `agy-cue-bridge` binary in `stdio` mode.
    #[must_use]
    pub fn for_go_bridge(binary: impl Into<PathBuf>, contracts_dir: impl AsRef<Path>) -> Self {
        Self::new(
            binary,
            vec![
                "--transport".to_string(),
                "stdio".to_string(),
                "--contracts-dir".to_string(),
                contracts_dir.as_ref().to_string_lossy().to_string(),
            ],
        )
    }
}

/// `cue.v1.Health` response payload.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HealthResult {
    pub cue_channel: String,
    pub edge_rev: String,
    pub contract_digest: String,
    pub gemara_policy_id: String,
}

/// Verdict enum matching `host.#CueBridgeVerdict.verdict`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Allow,
    Deny,
}

/// `cue.v1.VetTransition` request parameters.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct VetTransitionParams {
    pub fsm: String,
    pub current_state: String,
    pub proposed_action: String,
    pub telemetry_snapshot: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gemara_control_id: Option<String>,
}

/// Gemara Layer 6 enforcement log carried inside `VetTransitionResult`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EnforcementLog {
    pub policy_id: String,
    pub control_id: String,
    pub action: String,
    pub result: String,
    pub timestamp: String,
    #[serde(default)]
    pub gemara: Value,
}

/// `cue.v1.VetTransition` response payload.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct VetTransitionResult {
    pub verdict: Verdict,
    pub contract_digest: String,
    #[serde(default)]
    pub violations: Vec<String>,
    pub enforcement_log: EnforcementLog,
}

impl VetTransitionResult {
    /// Construct a canonical fail-closed deny verdict with `gemara.enforcement.action = "deny"`.
    #[must_use]
    pub fn fail_closed_deny(control_id: Option<&str>, reason: impl Into<String>) -> Self {
        let reason = reason.into();
        let control = control_id.unwrap_or("OSPS-AC-03").to_string();
        let timestamp = now_rfc3339();
        Self {
            verdict: Verdict::Deny,
            contract_digest: "fail-closed".to_string(),
            violations: vec![reason.clone()],
            enforcement_log: EnforcementLog {
                policy_id: DEFAULT_GEMARA_POLICY_ID.to_string(),
                control_id: control.clone(),
                action: "deny".to_string(),
                result: "failed".to_string(),
                timestamp: timestamp.clone(),
                gemara: json!({
                    "gemara.policy.id": DEFAULT_GEMARA_POLICY_ID,
                    "gemara.control.id": control,
                    "gemara.enforcement.action": "deny",
                    "gemara.evaluation.result": "failed",
                    "reason": reason,
                    "timestamp": timestamp,
                }),
            },
        }
    }

    /// Return the normalized `gemara.enforcement.action` string (`"allow"` or `"deny"`).
    #[must_use]
    pub fn gemara_enforcement_action(&self) -> &str {
        if self.verdict == Verdict::Deny {
            "deny"
        } else {
            self.enforcement_log.action.as_str()
        }
    }
}

/// `cue.v1.EvalPromotion` request parameters.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EvalPromotionParams {
    pub rule_id: String,
    pub min_soak_samples: u64,
    pub soak_samples: u64,
    pub fp_count: u64,
    pub hypotheses_run: u64,
    pub hypotheses_matched: u64,
    pub leaked_synthetic: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gemara_control_id: Option<String>,
}

/// Gemara Layer 5 evaluation log carried inside `EvalPromotionResult`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EvaluationLog {
    pub policy_id: String,
    pub control_id: String,
    pub assessment_requirement_id: String,
    pub result: String,
    pub timestamp: String,
    #[serde(default)]
    pub gemara: Value,
}

/// `cue.v1.EvalPromotion` response payload.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EvalPromotionResult {
    pub eligible: bool,
    pub contract_digest: String,
    #[serde(default)]
    pub violations: Vec<String>,
    pub evaluation_log: EvaluationLog,
}

impl EvalPromotionResult {
    /// Construct a fail-closed promotion denial on bridge failure/timeout.
    #[must_use]
    pub fn fail_closed_ineligible(control_id: Option<&str>, reason: impl Into<String>) -> Self {
        let reason = reason.into();
        let control = control_id.unwrap_or("OSPS-QA-06").to_string();
        let req_id = format!("{control}.01");
        let timestamp = now_rfc3339();
        Self {
            eligible: false,
            contract_digest: "fail-closed".to_string(),
            violations: vec![reason.clone()],
            evaluation_log: EvaluationLog {
                policy_id: DEFAULT_GEMARA_POLICY_ID.to_string(),
                control_id: control.clone(),
                assessment_requirement_id: req_id.clone(),
                result: "failed".to_string(),
                timestamp: timestamp.clone(),
                gemara: json!({
                    "gemara.policy.id": DEFAULT_GEMARA_POLICY_ID,
                    "gemara.control.id": control,
                    "gemara.assessment_requirement.id": req_id,
                    "gemara.evaluation.result": "failed",
                    "gemara.enforcement.action": "deny",
                    "reason": reason,
                    "timestamp": timestamp,
                }),
            },
        }
    }
}

/// `cue.v1.ExportConfig` request parameters.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExportConfigParams {
    pub target: String,
    pub format: String,
}

/// `cue.v1.ExportConfig` response payload.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExportConfigResult {
    pub content: String,
    pub sha256: String,
}

#[derive(Debug, Serialize)]
struct JsonRpcRequest<'a, T: Serialize> {
    jsonrpc: &'static str,
    id: u64,
    method: &'a str,
    params: &'a T,
}

#[derive(Debug, Deserialize)]
struct JsonRpcErrorObj {
    code: i64,
    message: String,
}

#[derive(Debug, Deserialize)]
struct JsonRpcResponse {
    jsonrpc: Option<String>,
    id: Option<Value>,
    result: Option<Value>,
    error: Option<JsonRpcErrorObj>,
}

struct ChildSession {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

/// Async supervisor for the stateless `agy-cue-bridge` child process.
#[derive(Clone)]
pub struct CueBridgeClient {
    config: BridgeConfig,
    next_id: Arc<AtomicU64>,
    session: Arc<Mutex<Option<ChildSession>>>,
}

impl CueBridgeClient {
    /// Create a new supervised `agy-cue-bridge` client.
    /// Fails closed if `config.timeout_ms > 150`.
    pub fn new(config: BridgeConfig) -> Result<Self, GuardError> {
        if !(MIN_EVAL_TIMEOUT_MS..=MAX_EVAL_TIMEOUT_MS).contains(&config.timeout_ms) {
            return Err(GuardError::InvalidTimeoutMs(config.timeout_ms));
        }
        Ok(Self {
            config,
            next_id: Arc::new(AtomicU64::new(1)),
            session: Arc::new(Mutex::new(None)),
        })
    }

    /// Return the configured timeout ceiling in milliseconds (`<= 150`).
    #[must_use]
    pub fn timeout_ms(&self) -> u64 {
        self.config.timeout_ms
    }

    /// Call `cue.v1.Health` under the hard `<= 150ms` deadline.
    pub async fn health(&self) -> Result<HealthResult, GuardError> {
        let params = json!({});
        let raw = self.call_raw("cue.v1.Health", &params).await?;
        serde_json::from_value(raw)
            .map_err(|e| GuardError::MalformedResponse(format!("health decode: {e}")))
    }

    /// Call `cue.v1.VetTransition` under the hard `<= 150ms` deadline.
    ///
    /// **Fail-closed guarantee:** ANY timeout `> 150ms`, spawn error, EOF,
    /// malformed JSON, JSON-RPC error, non-zero exit, or `allow` with non-empty
    /// violations is coerced to `Verdict::Deny` with `gemara.enforcement.action = "deny"`.
    pub async fn vet_transition(&self, params: &VetTransitionParams) -> VetTransitionResult {
        match self.call_raw("cue.v1.VetTransition", params).await {
            Ok(raw) => match serde_json::from_value::<VetTransitionResult>(raw) {
                Ok(mut res) => {
                    // Enforce `host.#CueBridgeVerdict`: allow MUST have empty violations.
                    if res.verdict == Verdict::Allow && !res.violations.is_empty() {
                        warn!(
                            violations = ?res.violations,
                            "bridge returned allow with non-empty violations; coercing fail-closed deny"
                        );
                        return VetTransitionResult::fail_closed_deny(
                            params.gemara_control_id.as_deref(),
                            "bridge invariant violation: allow verdict carried non-empty violations",
                        );
                    }
                    if res.verdict == Verdict::Deny {
                        res.enforcement_log.action = "deny".to_string();
                        res.enforcement_log.result = "failed".to_string();
                    }
                    res
                }
                Err(err) => {
                    warn!(error = %err, "malformed VetTransition payload; coercing fail-closed deny");
                    VetTransitionResult::fail_closed_deny(
                        params.gemara_control_id.as_deref(),
                        format!("fail-closed: malformed VetTransition response: {err}"),
                    )
                }
            },
            Err(err) => {
                warn!(error = %err, "agy-cue-bridge VetTransition failed; coercing fail-closed deny");
                VetTransitionResult::fail_closed_deny(
                    params.gemara_control_id.as_deref(),
                    format!("fail-closed: {err}"),
                )
            }
        }
    }

    /// Call `cue.v1.EvalPromotion` under the hard `<= 150ms` deadline.
    /// Fails closed to `eligible: false` on any timeout, EOF, or decode error.
    pub async fn eval_promotion(&self, params: &EvalPromotionParams) -> EvalPromotionResult {
        match self.call_raw("cue.v1.EvalPromotion", params).await {
            Ok(raw) => match serde_json::from_value::<EvalPromotionResult>(raw) {
                Ok(res) => {
                    if res.eligible && !res.violations.is_empty() {
                        return EvalPromotionResult::fail_closed_ineligible(
                            params.gemara_control_id.as_deref(),
                            "bridge invariant violation: eligible=true with non-empty violations",
                        );
                    }
                    res
                }
                Err(err) => EvalPromotionResult::fail_closed_ineligible(
                    params.gemara_control_id.as_deref(),
                    format!("fail-closed: malformed EvalPromotion response: {err}"),
                ),
            },
            Err(err) => EvalPromotionResult::fail_closed_ineligible(
                params.gemara_control_id.as_deref(),
                format!("fail-closed: {err}"),
            ),
        }
    }

    /// Call `cue.v1.ExportConfig` under the hard `<= 150ms` deadline.
    pub async fn export_config(
        &self,
        params: &ExportConfigParams,
    ) -> Result<ExportConfigResult, GuardError> {
        let raw = self.call_raw("cue.v1.ExportConfig", params).await?;
        serde_json::from_value(raw)
            .map_err(|e| GuardError::MalformedResponse(format!("export_config decode: {e}")))
    }

    /// Shut down any running child process cleanly.
    pub async fn shutdown(&self) {
        let mut guard = self.session.lock().await;
        if let Some(mut sess) = guard.take() {
            let _ = sess.child.kill().await;
            let _ = sess.child.wait().await;
        }
    }

    fn spawn_child(&self) -> Result<ChildSession, GuardError> {
        let mut cmd = Command::new(&self.config.binary);
        cmd.args(&self.config.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        if let Some(ref dir) = self.config.working_dir {
            cmd.current_dir(dir);
        }
        let mut child = cmd.spawn().map_err(|source| GuardError::Spawn {
            binary: self.config.binary.display().to_string(),
            source,
        })?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| GuardError::ChildTerminated("missing child stdin pipe".to_string()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| GuardError::ChildTerminated("missing child stdout pipe".to_string()))?;

        Ok(ChildSession {
            child,
            stdin,
            stdout: BufReader::new(stdout),
        })
    }

    async fn call_raw<T: Serialize>(&self, method: &str, params: &T) -> Result<Value, GuardError> {
        let req_id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let req = JsonRpcRequest {
            jsonrpc: "2.0",
            id: req_id,
            method,
            params,
        };
        let mut line = serde_json::to_string(&req)
            .map_err(|e| GuardError::MalformedResponse(format!("request encode: {e}")))?;
        line.push('\n');

        let mut guard = self.session.lock().await;

        // If previous child exited, drop it and spawn fresh.
        if let Some(sess) = guard.as_mut()
            && let Ok(Some(status)) = sess.child.try_wait()
        {
            warn!(
                ?status,
                "agy-cue-bridge child had already exited; respawning"
            );
            *guard = None;
        }
        if guard.is_none() {
            *guard = Some(self.spawn_child()?);
        }

        let deadline = Duration::from_millis(self.config.timeout_ms);
        let io_result = {
            let sess = guard
                .as_mut()
                .expect("child session initialized immediately above");
            tokio::time::timeout(deadline, async {
                sess.stdin.write_all(line.as_bytes()).await?;
                sess.stdin.flush().await?;
                let mut resp_line = String::new();
                let n = sess.stdout.read_line(&mut resp_line).await?;
                Ok::<(usize, String), std::io::Error>((n, resp_line))
            })
            .await
        };

        let (bytes_read, resp_line) = match io_result {
            Ok(Ok(pair)) => pair,
            Ok(Err(io_err)) => {
                self.kill_and_clear(&mut guard).await;
                return Err(GuardError::ChildTerminated(format!(
                    "pipe I/O error: {io_err}"
                )));
            }
            Err(_elapsed) => {
                self.kill_and_clear(&mut guard).await;
                return Err(GuardError::Timeout(self.config.timeout_ms));
            }
        };

        if bytes_read == 0 {
            let exit_desc = self.kill_and_clear(&mut guard).await;
            return Err(GuardError::ChildTerminated(format!(
                "EOF from bridge stdout ({exit_desc})"
            )));
        }

        let parsed: JsonRpcResponse = match serde_json::from_str(resp_line.trim()) {
            Ok(p) => p,
            Err(err) => {
                self.kill_and_clear(&mut guard).await;
                return Err(GuardError::MalformedResponse(format!(
                    "invalid NDJSON JSON-RPC frame: {err}"
                )));
            }
        };

        if parsed.jsonrpc.as_deref() != Some("2.0") {
            return Err(GuardError::MalformedResponse(
                "missing or invalid jsonrpc=\"2.0\" field".to_string(),
            ));
        }

        let matched_id = parsed.id.as_ref().and_then(Value::as_u64) == Some(req_id);
        if !matched_id {
            self.kill_and_clear(&mut guard).await;
            return Err(GuardError::MalformedResponse(format!(
                "mismatched JSON-RPC response id (expected {req_id}, got {:?})",
                parsed.id
            )));
        }

        if let Some(rpc_err) = parsed.error {
            return Err(GuardError::RpcError {
                code: rpc_err.code,
                message: rpc_err.message,
            });
        }

        parsed
            .result
            .ok_or_else(|| GuardError::MalformedResponse("missing result field".to_string()))
    }

    async fn kill_and_clear(&self, guard: &mut Option<ChildSession>) -> String {
        if let Some(mut sess) = guard.take() {
            if let Ok(Some(status)) = sess.child.try_wait() {
                return format!("exited with {status}");
            }
            let _ = sess.child.kill().await;
            match sess.child.wait().await {
                Ok(status) => format!("killed ({status})"),
                Err(e) => format!("kill wait err ({e})"),
            }
        } else {
            "no active child".to_string()
        }
    }
}

/// Incoming PreToolUse hook payload evaluated by `PreToolGuard`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PreToolRequest {
    #[serde(default)]
    pub tool_name: String,
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub arguments: Value,
    #[serde(default)]
    pub approved_by: Option<String>,
}

/// Deterministic decision returned by `observerd hook pre-tool`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PreToolDecision {
    pub verdict: Verdict,
    pub reason: String,
    pub violations: Vec<String>,
    pub gemara_policy_id: String,
    pub gemara_control_id: String,
    pub gemara_enforcement_action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_write_sha256: Option<String>,
}

/// Deterministic PreToolUse destructive git/fs/secret guard.
#[derive(Debug, Clone)]
pub struct PreToolGuard {
    pub gdrive_readonly_only: bool,
}

impl Default for PreToolGuard {
    fn default() -> Self {
        Self {
            gdrive_readonly_only: true,
        }
    }
}

impl PreToolGuard {
    /// Evaluate a tool invocation deterministically (zero LLM hot path, fail-closed).
    #[must_use]
    pub fn evaluate(&self, req: &PreToolRequest) -> PreToolDecision {
        let mut violations = Vec::new();
        let mut combined_cmd = String::new();
        if let Some(ref c) = req.command {
            combined_cmd.push_str(c);
        }
        if let Some(cmd_arg) = req
            .arguments
            .get("command")
            .or_else(|| req.arguments.get("CommandLine"))
            .and_then(Value::as_str)
        {
            if !combined_cmd.is_empty() {
                combined_cmd.push(' ');
            }
            combined_cmd.push_str(cmd_arg);
        }

        let cmd_lower = combined_cmd.to_ascii_lowercase();

        // 1. Destructive Git patterns
        let destructive_git = [
            "git reset --hard",
            "git push --force",
            "git push -f",
            "git clean -fd",
            "git clean -xfd",
            "git clean -fdx",
            "git checkout -- .",
            "git restore --staged --worktree .",
            "git branch -d --force",
            "git commit --no-verify",
            "git push --no-verify",
        ];
        for pat in destructive_git {
            if cmd_lower.contains(pat) {
                violations.push(format!("destructive git operation blocked: `{pat}`"));
            }
        }
        if cmd_lower.contains("git branch") && combined_cmd.contains(" -D ") {
            violations.push("destructive git branch force-delete (`-D`) blocked".to_string());
        }

        // 2. Destructive filesystem patterns
        let destructive_fs = [
            "rm -rf /",
            "rm -rf ~",
            "rm -rf .",
            "rm -fr /",
            "rm -fr ~",
            "rm -fr .",
            "mkfs.",
            "wipefs ",
            "dd if=",
            "chmod -r 777",
            ":(){",
            ">/dev/sd",
            ">/dev/nvme",
        ];
        for pat in destructive_fs {
            if cmd_lower.contains(pat) {
                violations.push(format!("destructive filesystem command blocked: `{pat}`"));
            }
        }

        // 3. Google Drive readonly-only invariant
        if self.gdrive_readonly_only && cmd_lower.contains("gdrive mutate") {
            violations.push("gdrive mutate blocked under gdriveMode=readonly-only".to_string());
        }

        // 4. Secret / credential path & raw prompt exfiltration guard
        let sensitive_paths = [
            "/.ssh/id_rsa",
            "/.ssh/id_ed25519",
            "/.aws/credentials",
            "/.gnupg/",
            ".env.local",
        ];
        let target_path = req
            .path
            .as_deref()
            .or_else(|| {
                req.arguments
                    .get("path")
                    .or_else(|| req.arguments.get("Path"))
                    .and_then(Value::as_str)
            })
            .unwrap_or("");
        let path_lower = target_path.to_ascii_lowercase();
        for sp in sensitive_paths {
            if path_lower.contains(sp) || cmd_lower.contains(sp) {
                violations.push(format!("sensitive credential target blocked: `{sp}`"));
            }
        }
        if path_lower.ends_with("/.env") || path_lower == ".env" {
            violations.push("direct access to `.env` secret file blocked".to_string());
        }

        let outbound_net = cmd_lower.contains("curl ")
            || cmd_lower.contains("wget ")
            || cmd_lower.contains("nc ")
            || cmd_lower.contains("netcat ");
        if outbound_net {
            for marker in [
                "gen_ai.prompt",
                "auth.token",
                "authorization:",
                "api_key",
                "sk-",
                "ghp_",
                ".env",
                "id_rsa",
            ] {
                if cmd_lower.contains(marker) {
                    violations.push(format!(
                        "potential secret/prompt exfiltration blocked (`{marker}` in network command)"
                    ));
                }
            }
        }

        let pre_write_sha256 = if !target_path.is_empty() {
            compute_file_sha256(Path::new(target_path)).ok()
        } else {
            None
        };

        if violations.is_empty() {
            PreToolDecision {
                verdict: Verdict::Allow,
                reason: "pre-tool deterministic guard passed".to_string(),
                violations,
                gemara_policy_id: DEFAULT_GEMARA_POLICY_ID.to_string(),
                gemara_control_id: "OSPS-AC-03".to_string(),
                gemara_enforcement_action: "allow".to_string(),
                pre_write_sha256,
            }
        } else {
            PreToolDecision {
                verdict: Verdict::Deny,
                reason: violations.join("; "),
                violations,
                gemara_policy_id: DEFAULT_GEMARA_POLICY_ID.to_string(),
                gemara_control_id: "OSPS-AC-03".to_string(),
                gemara_enforcement_action: "deny".to_string(),
                pre_write_sha256,
            }
        }
    }
}

/// Compute SHA-256 hex digest of an existing file for pre-write snapshots.
pub fn compute_file_sha256(path: &Path) -> Result<String, GuardError> {
    let bytes = fs::read(path)?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    Ok(hex::encode(hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use tempfile::tempdir;

    #[test]
    fn rejects_timeout_above_150ms() {
        let cfg = BridgeConfig::new("true", vec![]);
        assert!(matches!(
            cfg.with_timeout_ms(151),
            Err(GuardError::InvalidTimeoutMs(151))
        ));
    }

    #[test]
    fn pre_tool_guard_blocks_destructive_git_fs_and_secrets() {
        let guard = PreToolGuard::default();

        let bad_git = guard.evaluate(&PreToolRequest {
            tool_name: "run_command".to_string(),
            command: Some("git reset --hard HEAD~3".to_string()),
            ..Default::default()
        });
        assert_eq!(bad_git.verdict, Verdict::Deny);
        assert_eq!(bad_git.gemara_enforcement_action, "deny");

        let bad_fs = guard.evaluate(&PreToolRequest {
            tool_name: "run_command".to_string(),
            command: Some("rm -rf /tmp/something && rm -rf /".to_string()),
            ..Default::default()
        });
        assert_eq!(bad_fs.verdict, Verdict::Deny);

        let bad_secret = guard.evaluate(&PreToolRequest {
            tool_name: "read_file".to_string(),
            path: Some("/var/app/.env".to_string()),
            ..Default::default()
        });
        assert_eq!(bad_secret.verdict, Verdict::Deny);

        let ok = guard.evaluate(&PreToolRequest {
            tool_name: "run_command".to_string(),
            command: Some("git status --short".to_string()),
            ..Default::default()
        });
        assert_eq!(ok.verdict, Verdict::Allow);
        assert_eq!(ok.gemara_enforcement_action, "allow");
    }

    #[tokio::test]
    async fn slow_bridge_fails_closed_after_150ms() {
        let dir = tempdir().expect("tempdir");
        let script = dir.path().join("slow_bridge.sh");
        fs::write(&script, "#!/bin/sh\nsleep 2\n").expect("write script");
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("chmod");

        let cfg = BridgeConfig::new(&script, vec![])
            .with_timeout_ms(120)
            .expect("valid timeout");
        let client = CueBridgeClient::new(cfg).expect("client");

        let res = client
            .vet_transition(&VetTransitionParams {
                fsm: "worker_watchdog".to_string(),
                current_state: "running".to_string(),
                proposed_action: "continue".to_string(),
                telemetry_snapshot: json!({"turns": 1}),
                gemara_control_id: Some("OSPS-AC-03".to_string()),
            })
            .await;

        assert_eq!(res.verdict, Verdict::Deny);
        assert_eq!(res.gemara_enforcement_action(), "deny");
        assert_eq!(res.enforcement_log.action, "deny");
        assert!(res.violations.iter().any(|v| v.contains("timed out")));
    }

    #[tokio::test]
    async fn malformed_bridge_output_fails_closed() {
        let dir = tempdir().expect("tempdir");
        let script = dir.path().join("bad_bridge.sh");
        fs::write(&script, "#!/bin/sh\nread line\necho 'not-valid-json'\n").expect("write script");
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("chmod");

        let client = CueBridgeClient::new(BridgeConfig::new(&script, vec![])).expect("client");
        let res = client
            .vet_transition(&VetTransitionParams {
                fsm: "pre_tool_guard".to_string(),
                current_state: "idle".to_string(),
                proposed_action: "exec".to_string(),
                telemetry_snapshot: json!({}),
                gemara_control_id: None,
            })
            .await;

        assert_eq!(res.verdict, Verdict::Deny);
        assert_eq!(res.gemara_enforcement_action(), "deny");
    }
}
