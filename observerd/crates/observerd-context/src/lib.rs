//! Turn-count watchdog (`max_turns <= 25`), 5-way KV-cache cold-break
//! attribution, TTFT / context window threshold tracking, and SHA-256
//! revision-pinned handoff metadata for `observerd hook post-tool`.

use std::collections::BTreeMap;

use observerd_redact::now_rfc3339;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use thiserror::Error;

/// Hard contract ceiling on worker turns (`kernel/projections/host/plant_contract.cue`).
pub const MAX_TURNS_CEILING: u32 = 25;
/// Hard contract ceiling on worker respawns (`kernel/projections/host/plant_contract.cue`).
pub const MAX_RESPAWNS_CEILING: u32 = 2;
/// Soft context token compaction preemption threshold (`daemon_consolidation_contract.cue`).
pub const SOFT_CONTEXT_TOKENS: u64 = 260_000;
/// Hard context token cliff threshold (`daemon_consolidation_contract.cue`).
pub const HARD_CONTEXT_TOKENS: u64 = 300_000;
/// Default TTFT cliff threshold in milliseconds.
pub const DEFAULT_TTFT_CLIFF_MS: u64 = 15_000;

/// Errors produced by `observerd-context`.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ContextError {
    #[error("max_turns {0} violates contract invariant (must be in 1..={MAX_TURNS_CEILING})")]
    InvalidMaxTurns(u32),
    #[error("max_hops {0} violates relay contract invariant (must be in 1..=5)")]
    InvalidMaxHops(u32),
    #[error("invalid git_head `{0}`: expected 40 lowercase hex characters")]
    InvalidGitHead(String),
}

/// Turn-count watchdog status.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TurnWatchdogStatus {
    Ok { turns: u32, max_turns: u32 },
    Warning { turns: u32, max_turns: u32 },
    Breached { turns: u32, max_turns: u32 },
}

/// Enforces `max_turns <= 25` per worker session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TurnWatchdog {
    max_turns: u32,
    warning_threshold: u32,
    sessions: BTreeMap<String, u32>,
}

impl Default for TurnWatchdog {
    fn default() -> Self {
        Self {
            max_turns: MAX_TURNS_CEILING,
            warning_threshold: 20,
            sessions: BTreeMap::new(),
        }
    }
}

impl TurnWatchdog {
    /// Construct a watchdog with a validated `max_turns` bound (`1..=25`).
    pub fn new(max_turns: u32) -> Result<Self, ContextError> {
        if max_turns == 0 || max_turns > MAX_TURNS_CEILING {
            return Err(ContextError::InvalidMaxTurns(max_turns));
        }
        let warning_threshold = max_turns.saturating_mul(4) / 5;
        Ok(Self {
            max_turns,
            warning_threshold: warning_threshold.max(1),
            sessions: BTreeMap::new(),
        })
    }

    #[must_use]
    pub fn max_turns(&self) -> u32 {
        self.max_turns
    }

    /// Increment turn count for `session_id` and evaluate the watchdog boundary.
    pub fn record_turn(&mut self, session_id: &str) -> TurnWatchdogStatus {
        let count = self.sessions.entry(session_id.to_string()).or_insert(0);
        *count = count.saturating_add(1);
        let turns = *count;
        if turns > self.max_turns {
            TurnWatchdogStatus::Breached {
                turns,
                max_turns: self.max_turns,
            }
        } else if turns >= self.warning_threshold {
            TurnWatchdogStatus::Warning {
                turns,
                max_turns: self.max_turns,
            }
        } else {
            TurnWatchdogStatus::Ok {
                turns,
                max_turns: self.max_turns,
            }
        }
    }

    /// Return current turn count for a session (`0` if unseen).
    #[must_use]
    pub fn turns_for(&self, session_id: &str) -> u32 {
        self.sessions.get(session_id).copied().unwrap_or(0)
    }

    /// Return maximum active turn count across all tracked sessions.
    #[must_use]
    pub fn max_active_turns(&self) -> u32 {
        self.sessions.values().copied().max().unwrap_or(0)
    }

    /// Reset turn counter for a completed or rotated session.
    pub fn reset_session(&mut self, session_id: &str) {
        self.sessions.remove(session_id);
    }
}

/// 5-way KV-cache cold-break attribution causes (`daemon_consolidation_contract.cue`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum ColdBreakCause {
    SystemPromptMutation,
    ToolSchemaChange,
    PrefixEvictionTtl,
    CompactionReset,
    ModelOrSessionSwitch,
}

/// Tracks KV-cache hit ratio and 5-way cold-break counters.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct KvCacheTracker {
    pub cache_read_tokens: u64,
    pub cache_creation_tokens: u64,
    pub cold_breaks: BTreeMap<ColdBreakCause, u64>,
}

impl KvCacheTracker {
    /// Record a KV-cache observation; if `cause` is `Some`, attributes a cold break.
    pub fn record_sample(
        &mut self,
        cache_read_tokens: u64,
        cache_creation_tokens: u64,
        cause: Option<ColdBreakCause>,
    ) {
        self.cache_read_tokens = self.cache_read_tokens.saturating_add(cache_read_tokens);
        self.cache_creation_tokens = self
            .cache_creation_tokens
            .saturating_add(cache_creation_tokens);
        if let Some(c) = cause {
            let entry = self.cold_breaks.entry(c).or_insert(0);
            *entry = entry.saturating_add(1);
        }
    }

    /// Total attributed cold breaks across all 5 causes.
    #[must_use]
    pub fn total_cold_breaks(&self) -> u64 {
        self.cold_breaks.values().copied().sum()
    }

    /// KV-cache read hit ratio in `[0.0, 1.0]`.
    #[must_use]
    pub fn hit_ratio(&self) -> f64 {
        let total = self
            .cache_read_tokens
            .saturating_add(self.cache_creation_tokens);
        if total == 0 {
            1.0
        } else {
            self.cache_read_tokens as f64 / total as f64
        }
    }
}

/// TTFT and token-budget health classification.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ContextPressureState {
    Healthy,
    PreemptCompaction,
    TtftCliff,
}

/// Snapshot of TTFT & context-window tracking.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TtftSample {
    pub context_tokens: u64,
    pub ttft_ms: u64,
    pub state: ContextPressureState,
}

/// Tracks TTFT latency and 260k/300k context window thresholds.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TtftMonitor {
    pub soft_context_tokens: u64,
    pub hard_context_tokens: u64,
    pub ttft_cliff_ms: u64,
    pub max_ttft_ms: u64,
    pub max_context_tokens: u64,
    pub cliff_breaches: u64,
}

impl Default for TtftMonitor {
    fn default() -> Self {
        Self {
            soft_context_tokens: SOFT_CONTEXT_TOKENS,
            hard_context_tokens: HARD_CONTEXT_TOKENS,
            ttft_cliff_ms: DEFAULT_TTFT_CLIFF_MS,
            max_ttft_ms: 0,
            max_context_tokens: 0,
            cliff_breaches: 0,
        }
    }
}

impl TtftMonitor {
    /// Observe a turn's context size and TTFT latency.
    pub fn observe(&mut self, context_tokens: u64, ttft_ms: u64) -> TtftSample {
        self.max_context_tokens = self.max_context_tokens.max(context_tokens);
        self.max_ttft_ms = self.max_ttft_ms.max(ttft_ms);

        let state = if context_tokens >= self.hard_context_tokens || ttft_ms >= self.ttft_cliff_ms {
            self.cliff_breaches = self.cliff_breaches.saturating_add(1);
            ContextPressureState::TtftCliff
        } else if context_tokens >= self.soft_context_tokens {
            ContextPressureState::PreemptCompaction
        } else {
            ContextPressureState::Healthy
        };

        TtftSample {
            context_tokens,
            ttft_ms,
            state,
        }
    }
}

/// SHA-256 revision-pinned handoff metadata aligned with `kernel/contracts/relay_contract.cue`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HandoffMetadata {
    pub schema_version: String,
    pub git_head: String,
    pub handoff_uri: String,
    pub payload_sha256: String,
    pub hop_count: u32,
    pub max_hops: u32,
    pub reason: String,
    pub target_mode: String,
    pub requires_human_confirm: bool,
    pub created_at: String,
}

/// Input parameters for constructing revision-pinned handoff metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HandoffRequest {
    pub git_head: String,
    pub handoff_uri: String,
    pub hop_count: u32,
    pub max_hops: u32,
    pub reason: String,
    pub target_mode: String,
    pub payload: Value,
}

/// Build SHA-256 revision-pinned handoff metadata for `observerd hook post-tool`.
///
/// Mirrors the fail-closed rule in `kernel/contracts/relay_contract.cue`:
/// mutating phases and phase boundaries always set `requires_human_confirm = true`.
pub fn build_handoff_metadata(req: &HandoffRequest) -> Result<HandoffMetadata, ContextError> {
    if req.max_hops == 0 || req.max_hops > 5 {
        return Err(ContextError::InvalidMaxHops(req.max_hops));
    }
    if req.git_head.len() != 40
        || !req
            .git_head
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(ContextError::InvalidGitHead(req.git_head.clone()));
    }

    let canonical_payload = serde_json::to_vec(&req.payload).unwrap_or_default();
    let mut hasher = Sha256::new();
    hasher.update(req.git_head.as_bytes());
    hasher.update(b"|");
    hasher.update(req.handoff_uri.as_bytes());
    hasher.update(b"|");
    hasher.update(&canonical_payload);
    let payload_sha256 = hex::encode(hasher.finalize());

    let requires_human_confirm = req.target_mode == "mutating" || req.reason == "phase_boundary";

    Ok(HandoffMetadata {
        schema_version: "relay.v1".to_string(),
        git_head: req.git_head.clone(),
        handoff_uri: req.handoff_uri.clone(),
        payload_sha256,
        hop_count: req.hop_count,
        max_hops: req.max_hops,
        reason: req.reason.clone(),
        target_mode: req.target_mode.clone(),
        requires_human_confirm,
        created_at: now_rfc3339(),
    })
}

/// Combined state maintained by `observerd-context`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ContextTracker {
    pub watchdog: TurnWatchdog,
    pub kv_cache: KvCacheTracker,
    pub ttft: TtftMonitor,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn turn_watchdog_enforces_25_turn_ceiling() {
        assert_eq!(
            TurnWatchdog::new(26).unwrap_err(),
            ContextError::InvalidMaxTurns(26)
        );
        let mut wd = TurnWatchdog::new(25).expect("valid");
        for i in 1..=25 {
            let status = wd.record_turn("sess-1");
            if i < 20 {
                assert!(matches!(status, TurnWatchdogStatus::Ok { .. }));
            } else {
                assert!(matches!(status, TurnWatchdogStatus::Warning { .. }));
            }
        }
        assert_eq!(
            wd.record_turn("sess-1"),
            TurnWatchdogStatus::Breached {
                turns: 26,
                max_turns: 25
            }
        );
    }

    #[test]
    fn kv_cache_tracks_five_cold_break_causes() {
        let mut kv = KvCacheTracker::default();
        kv.record_sample(800, 200, Some(ColdBreakCause::SystemPromptMutation));
        kv.record_sample(900, 100, Some(ColdBreakCause::ToolSchemaChange));
        kv.record_sample(0, 500, Some(ColdBreakCause::CompactionReset));
        assert_eq!(kv.total_cold_breaks(), 3);
        assert!((kv.hit_ratio() - (1700.0 / 2500.0)).abs() < 1e-9);
    }

    #[test]
    fn ttft_monitor_detects_preempt_and_cliff() {
        let mut mon = TtftMonitor::default();
        assert_eq!(
            mon.observe(100_000, 1_200).state,
            ContextPressureState::Healthy
        );
        assert_eq!(
            mon.observe(265_000, 4_000).state,
            ContextPressureState::PreemptCompaction
        );
        assert_eq!(
            mon.observe(305_000, 5_000).state,
            ContextPressureState::TtftCliff
        );
        assert_eq!(
            mon.observe(50_000, 18_000).state,
            ContextPressureState::TtftCliff
        );
        assert_eq!(mon.cliff_breaches, 2);
    }

    #[test]
    fn handoff_metadata_pins_sha256_and_enforces_human_confirm() {
        let req = HandoffRequest {
            git_head: "a".repeat(40),
            handoff_uri: "brain://agy/c_demo/handoff_20261230-0000.json".to_string(),
            hop_count: 1,
            max_hops: 3,
            reason: "compaction_preempt".to_string(),
            target_mode: "mutating".to_string(),
            payload: json!({"summary": "ok"}),
        };
        let meta = build_handoff_metadata(&req).expect("valid handoff");
        assert_eq!(meta.payload_sha256.len(), 64);
        assert!(meta.requires_human_confirm);
        assert_eq!(meta.schema_version, "relay.v1");
    }
}
