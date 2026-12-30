//! OTel Weaver V2 schema awareness, anti-recursive rule evaluation,
//! `#SyntheticHypothesis` emitter, `#ShadowPromotionGate` soak tracker,
//! and safe redacted Markdown rendering (`observerd render-md`).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use observerd_redact::now_rfc3339;
use observerd_redact::{
    ANTI_RECURSION_SOURCE, DEFAULT_GEMARA_POLICY_ID, DEFAULT_REDACTED_KEYS,
    GEMARA_ASSESSMENT_REQ_ATTR, GEMARA_CONTROL_ID_ATTR, GEMARA_ENFORCEMENT_ACTION_ATTR,
    GEMARA_EVALUATION_RESULT_ATTR, GEMARA_POLICY_ID_ATTR, HYPOTHESIS_ID_ATTR, QUARANTINE_DROP_ATTR,
    RedactionConfig, Redactor, TELEMETRY_SOURCE_ATTR, TelemetryEvent,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;

/// Maximum sources permitted in `#MarkdownRenderRequest` (`kernel/brain_ledger_schema.cue`).
pub const MAX_MARKDOWN_SOURCES: usize = 300;
/// Minimum soak samples required by `#ShadowPromotionGate` (`kernel/kernel_contract.cue`).
pub const MIN_SHADOW_SOAK_SAMPLES: u64 = 100;

/// Errors produced by `observerd-weaver`.
#[derive(Debug, Error)]
pub enum WeaverError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON parse error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("redaction error: {0}")]
    Redact(#[from] observerd_redact::RedactError),
    #[error("invalid semconv registry file {path}: {reason}")]
    InvalidSemConv { path: PathBuf, reason: String },
    #[error("invalid markdown render request: {0}")]
    InvalidRenderRequest(String),
}

/// Rule origin matching `observerkernel.#PolicyRule.origin`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RuleOrigin {
    Authored,
    Seeded,
}

/// Rule mode matching `observerkernel.#PolicyRule.mode`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RuleMode {
    Shadow,
    Enforce,
}

/// Policy rule matching `observerkernel.#PolicyRule`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PolicyRule {
    pub id: String,
    pub origin: RuleOrigin,
    pub mode: RuleMode,
    pub namespace: String,
    pub anti_recursion_guard: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gemara_control_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gemara_assessment_req_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub promoted_by: Option<String>,
}

impl PolicyRule {
    /// Enforce contract invariant: unpromoted `seeded` rules MUST stay in `shadow` mode.
    #[must_use]
    pub fn effective_mode(&self) -> RuleMode {
        if self.origin == RuleOrigin::Seeded && self.promoted_by.is_none() {
            RuleMode::Shadow
        } else {
            self.mode
        }
    }
}

/// Expectation for a `#SyntheticHypothesis`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HypothesisExpectation {
    MustFire,
    MustIgnore,
}

/// `#SyntheticHypothesis` from `kernel/kernel_contract.cue`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SyntheticHypothesis {
    pub id: String,
    pub rule_id: String,
    pub expectation: HypothesisExpectation,
    #[serde(default)]
    pub payload: BTreeMap<String, Value>,
}

impl SyntheticHypothesis {
    /// Emit a telemetry event tagged with `agy.synthetic.hypothesis = true`
    /// and `agy.hypothesis.id = self.id` so `observerd-redact` guarantees quarantine drop.
    #[must_use]
    pub fn to_telemetry_event(&self) -> TelemetryEvent {
        let trace_id = format!("synthetic-{}", self.id);
        let mut event = TelemetryEvent::new(
            format!("synthetic.hypothesis.{}", self.rule_id),
            "weaver.synthetic_emitter",
            trace_id,
        );
        event
            .attributes
            .insert(QUARANTINE_DROP_ATTR.to_string(), Value::Bool(true));
        event.attributes.insert(
            HYPOTHESIS_ID_ATTR.to_string(),
            Value::String(self.id.clone()),
        );
        event.attributes.insert(
            "agy.hypothesis.rule_id".to_string(),
            Value::String(self.rule_id.clone()),
        );
        let exp = match self.expectation {
            HypothesisExpectation::MustFire => "must_fire",
            HypothesisExpectation::MustIgnore => "must_ignore",
        };
        event.attributes.insert(
            "agy.hypothesis.expectation".to_string(),
            Value::String(exp.to_string()),
        );
        for (k, v) in &self.payload {
            event.attributes.insert(k.clone(), v.clone());
        }
        event
    }
}

/// Soak counters backing `#ShadowPromotionGate` (`kernel/kernel_contract.cue`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ShadowSoakCounters {
    pub rule_id: String,
    pub min_soak_samples: u64,
    pub observed_samples: u64,
    pub fp_count: u64,
    pub hypotheses_run: u64,
    pub hypotheses_matched: u64,
    pub synthetic_leaked_to_prod: u64,
}

impl ShadowSoakCounters {
    #[must_use]
    pub fn new(rule_id: impl Into<String>) -> Self {
        Self {
            rule_id: rule_id.into(),
            min_soak_samples: MIN_SHADOW_SOAK_SAMPLES,
            observed_samples: 0,
            fp_count: 0,
            hypotheses_run: 0,
            hypotheses_matched: 0,
            synthetic_leaked_to_prod: 0,
        }
    }

    /// Evaluate `#ShadowPromotionGate` eligibility predicate locally.
    #[must_use]
    pub fn is_eligible(&self) -> bool {
        self.min_soak_samples >= MIN_SHADOW_SOAK_SAMPLES
            && self.observed_samples >= self.min_soak_samples
            && self.fp_count == 0
            && self.hypotheses_run >= 1
            && self.hypotheses_matched == self.hypotheses_run
            && self.synthetic_leaked_to_prod == 0
    }
}

/// SemConv attribute schema definition loaded from Weaver V2 (`definition/2`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SemConvAttributeDef {
    pub key: String,
    pub allowed_values: Vec<String>,
}

/// Lightweight Weaver V2 (`definition/2`) SemConv registry.
#[derive(Debug, Clone, Default)]
pub struct SemConvRegistry {
    attributes: BTreeMap<String, SemConvAttributeDef>,
}

impl SemConvRegistry {
    /// Construct the built-in SemConv registry mirroring `semconv/model/gemara_kernel.yaml`
    /// and `semconv/model/brain_ledger.yaml`.
    #[must_use]
    pub fn builtin() -> Self {
        let mut reg = Self::default();
        let defs: &[(&str, &[&str])] = &[
            (GEMARA_POLICY_ID_ATTR, &[]),
            (GEMARA_CONTROL_ID_ATTR, &[]),
            (GEMARA_ASSESSMENT_REQ_ATTR, &[]),
            (
                GEMARA_EVALUATION_RESULT_ATTR,
                &["passed", "failed", "needs_review", "not_applicable"],
            ),
            (
                GEMARA_ENFORCEMENT_ACTION_ATTR,
                &["allow", "deny", "shadow_audit", "quarantine_drop"],
            ),
            (QUARANTINE_DROP_ATTR, &[]),
            (HYPOTHESIS_ID_ATTR, &[]),
            (TELEMETRY_SOURCE_ATTR, &[]),
            ("brain.namespace", &["gemini", "agy", "host", "kernel"]),
            ("brain.project", &[]),
            ("brain.thread.id", &[]),
            ("brain.slug", &[]),
            (
                "brain.category",
                &[
                    "engineering",
                    "business",
                    "health",
                    "personal",
                    "research",
                    "unrelated",
                ],
            ),
            (
                "brain.status",
                &["active", "handoff", "blocked", "done", "archived"],
            ),
            ("brain.target", &["none", "agy", "gemini", "kernel", "both"]),
            ("observer.domain", &[]),
            ("cue.contract_rev", &[]),
        ];
        for (key, allowed) in defs {
            reg.attributes.insert(
                (*key).to_string(),
                SemConvAttributeDef {
                    key: (*key).to_string(),
                    allowed_values: allowed.iter().map(|v| (*v).to_string()).collect(),
                },
            );
        }
        reg
    }

    /// Load additional Weaver V2 `definition/2` YAML files from `<dir>/model/*.yaml`.
    pub fn load_from_dir(dir: &Path) -> Result<Self, WeaverError> {
        let mut reg = Self::builtin();
        let model_dir = dir.join("model");
        if !model_dir.is_dir() {
            return Ok(reg);
        }
        for entry in fs::read_dir(&model_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|ext| ext == "yaml" || ext == "yml")
            {
                let content = fs::read_to_string(&path)?;
                reg.parse_definition_v2(&path, &content)?;
            }
        }
        Ok(reg)
    }

    fn parse_definition_v2(&mut self, path: &Path, content: &str) -> Result<(), WeaverError> {
        let has_def2 = content
            .lines()
            .any(|l| l.trim() == "file_format: definition/2");
        if !has_def2 {
            return Err(WeaverError::InvalidSemConv {
                path: path.to_path_buf(),
                reason: "missing `file_format: definition/2` header".to_string(),
            });
        }

        let mut current_key: Option<String> = None;
        let mut in_members = false;
        for raw_line in content.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(rest) = line.strip_prefix("- key:") {
                let key = rest.trim().trim_matches('"').to_string();
                in_members = false;
                self.attributes
                    .entry(key.clone())
                    .or_insert_with(|| SemConvAttributeDef {
                        key: key.clone(),
                        allowed_values: Vec::new(),
                    });
                current_key = Some(key);
            } else if line == "members:" {
                in_members = true;
            } else if in_members && let Some(rest) = line.strip_prefix("value:") {
                let val = rest.trim().trim_matches('"').to_string();
                if let Some(ref key) = current_key
                    && let Some(def) = self.attributes.get_mut(key)
                    && !def.allowed_values.contains(&val)
                {
                    def.allowed_values.push(val);
                }
            } else if !raw_line.starts_with("      ") && !line.starts_with("- id:") {
                in_members = false;
            }
        }
        Ok(())
    }

    /// Return all registered attribute keys.
    #[must_use]
    pub fn keys(&self) -> BTreeSet<&str> {
        self.attributes.keys().map(String::as_str).collect()
    }

    /// Validate enum-constrained SemConv attributes on a telemetry event.
    #[must_use]
    pub fn validate_attributes(&self, event: &TelemetryEvent) -> Vec<String> {
        let mut violations = Vec::new();
        for (k, v) in &event.attributes {
            if let Some(def) = self.attributes.get(k)
                && !def.allowed_values.is_empty()
            {
                match v.as_str() {
                    Some(s) if def.allowed_values.iter().any(|allowed| allowed == s) => {}
                    Some(s) => violations.push(format!(
                        "semconv enum violation on `{k}`: `{s}` not in {:?}",
                        def.allowed_values
                    )),
                    None => violations.push(format!(
                        "semconv type violation on `{k}`: expected string enum member"
                    )),
                }
            }
        }
        violations
    }
}

/// Finding emitted by `WeaverEngine` (always tagged with `telemetry.source = "weaver.live_check"`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LiveCheckFinding {
    pub rule_id: String,
    pub mode: RuleMode,
    pub fired: bool,
    pub message: String,
    pub telemetry_source: String,
    pub gemara_policy_id: String,
    pub gemara_control_id: String,
    pub gemara_assessment_req_id: String,
    pub gemara_evaluation_result: String,
    pub gemara_enforcement_action: String,
    pub timestamp: String,
}

impl LiveCheckFinding {
    /// Convert this finding into a meta-telemetry event tagged with
    /// `telemetry.source = "weaver.live_check"` so anti-recursion prevents loops.
    #[must_use]
    pub fn to_meta_event(&self, trace_id: &str) -> TelemetryEvent {
        TelemetryEvent::new(
            format!("weaver.live_check.{}", self.rule_id),
            ANTI_RECURSION_SOURCE,
            trace_id,
        )
        .with_attr(
            GEMARA_POLICY_ID_ATTR,
            Value::String(self.gemara_policy_id.clone()),
        )
        .with_attr(
            GEMARA_CONTROL_ID_ATTR,
            Value::String(self.gemara_control_id.clone()),
        )
        .with_attr(
            GEMARA_ASSESSMENT_REQ_ATTR,
            Value::String(self.gemara_assessment_req_id.clone()),
        )
        .with_attr(
            GEMARA_EVALUATION_RESULT_ATTR,
            Value::String(self.gemara_evaluation_result.clone()),
        )
        .with_attr(
            GEMARA_ENFORCEMENT_ACTION_ATTR,
            Value::String(self.gemara_enforcement_action.clone()),
        )
        .with_attr("weaver.rule.id", Value::String(self.rule_id.clone()))
        .with_attr("weaver.rule.fired", Value::Bool(self.fired))
    }
}

/// Outcome of evaluating a single event through `WeaverEngine`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EvaluationReport {
    pub ignored_anti_recursion: bool,
    pub synthetic_hypothesis: bool,
    pub evaluated_rules: usize,
    pub findings: Vec<LiveCheckFinding>,
    pub semconv_violations: Vec<String>,
}

/// Embedded Rust-native Weaver V2 live-check engine & soak tracker.
#[derive(Debug, Clone)]
pub struct WeaverEngine {
    registry: SemConvRegistry,
    rules: Vec<PolicyRule>,
    hypotheses: BTreeMap<String, SyntheticHypothesis>,
    soak: BTreeMap<String, ShadowSoakCounters>,
}

impl Default for WeaverEngine {
    fn default() -> Self {
        Self::with_host_defaults(SemConvRegistry::builtin())
    }
}

impl WeaverEngine {
    /// Create an engine pre-loaded with the host rules and synthetic hypotheses
    /// defined in `kernel/projections/host/host_projection.cue`.
    #[must_use]
    pub fn with_host_defaults(registry: SemConvRegistry) -> Self {
        let rules = default_host_rules();
        let mut soak = BTreeMap::new();
        for rule in &rules {
            soak.insert(rule.id.clone(), ShadowSoakCounters::new(&rule.id));
        }
        let mut hypotheses = BTreeMap::new();
        for hyp in default_host_hypotheses() {
            hypotheses.insert(hyp.id.clone(), hyp);
        }
        Self {
            registry,
            rules,
            hypotheses,
            soak,
        }
    }

    /// Access the loaded SemConv registry.
    #[must_use]
    pub fn registry(&self) -> &SemConvRegistry {
        &self.registry
    }

    /// Access configured policy rules.
    #[must_use]
    pub fn rules(&self) -> &[PolicyRule] {
        &self.rules
    }

    /// Register a custom `#SyntheticHypothesis`.
    pub fn register_hypothesis(&mut self, hypothesis: SyntheticHypothesis) {
        self.soak
            .entry(hypothesis.rule_id.clone())
            .or_insert_with(|| ShadowSoakCounters::new(&hypothesis.rule_id));
        self.hypotheses.insert(hypothesis.id.clone(), hypothesis);
    }

    /// Emit telemetry events for all registered `#SyntheticHypothesis` probes.
    #[must_use]
    pub fn emit_all_hypotheses(&self) -> Vec<TelemetryEvent> {
        self.hypotheses
            .values()
            .map(SyntheticHypothesis::to_telemetry_event)
            .collect()
    }

    /// Get soak counters for a specific rule ID.
    #[must_use]
    pub fn soak_for(&self, rule_id: &str) -> Option<&ShadowSoakCounters> {
        self.soak.get(rule_id)
    }

    /// Get all tracked `#ShadowPromotionGate` soak counters.
    #[must_use]
    pub fn all_soak_counters(&self) -> &BTreeMap<String, ShadowSoakCounters> {
        &self.soak
    }

    /// Total observed real-traffic soak samples across all tracked rules.
    #[must_use]
    pub fn total_observed_samples(&self) -> u64 {
        self.soak.values().map(|s| s.observed_samples).sum()
    }

    /// Record a false positive against a shadow rule.
    pub fn record_false_positive(&mut self, rule_id: &str) {
        let entry = self
            .soak
            .entry(rule_id.to_string())
            .or_insert_with(|| ShadowSoakCounters::new(rule_id));
        entry.fp_count = entry.fp_count.saturating_add(1);
    }

    /// Record a synthetic leak violation (must stay `0` for promotion).
    pub fn record_synthetic_leak(&mut self, rule_id: &str) {
        let entry = self
            .soak
            .entry(rule_id.to_string())
            .or_insert_with(|| ShadowSoakCounters::new(rule_id));
        entry.synthetic_leaked_to_prod = entry.synthetic_leaked_to_prod.saturating_add(1);
    }

    /// Evaluate a telemetry event against all rules and SemConv definitions.
    ///
    /// **Anti-recursion invariant:** Any event where `telemetry.source == "weaver.live_check"`
    /// is short-circuited immediately with `evaluated_rules == 0` and empty findings.
    pub fn evaluate(&mut self, event: &TelemetryEvent) -> EvaluationReport {
        if event.is_weaver_live_check() {
            return EvaluationReport {
                ignored_anti_recursion: true,
                synthetic_hypothesis: event.is_synthetic_hypothesis(),
                evaluated_rules: 0,
                findings: Vec::new(),
                semconv_violations: Vec::new(),
            };
        }

        let is_synthetic = event.is_synthetic_hypothesis();
        let semconv_violations = self.registry.validate_attributes(event);
        let mut findings = Vec::new();
        let mut evaluated_rules = 0usize;

        let target_rule_id = if is_synthetic {
            event
                .hypothesis_id()
                .and_then(|id| self.hypotheses.get(id))
                .map(|h| h.rule_id.clone())
                .or_else(|| {
                    event
                        .attributes
                        .get("agy.hypothesis.rule_id")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned)
                })
        } else {
            None
        };

        let expectation = if is_synthetic {
            event
                .hypothesis_id()
                .and_then(|id| self.hypotheses.get(id))
                .map(|h| h.expectation)
                .or_else(|| {
                    match event
                        .attributes
                        .get("agy.hypothesis.expectation")
                        .and_then(Value::as_str)
                    {
                        Some("must_fire") => Some(HypothesisExpectation::MustFire),
                        Some("must_ignore") => Some(HypothesisExpectation::MustIgnore),
                        _ => None,
                    }
                })
        } else {
            None
        };

        for rule in &self.rules {
            if let Some(ref target) = target_rule_id
                && &rule.id != target
            {
                continue;
            }
            evaluated_rules += 1;
            let (fired, msg) = evaluate_rule_predicate(&rule.id, event);
            let effective_mode = rule.effective_mode();
            let counters = self
                .soak
                .entry(rule.id.clone())
                .or_insert_with(|| ShadowSoakCounters::new(&rule.id));

            if is_synthetic {
                counters.hypotheses_run = counters.hypotheses_run.saturating_add(1);
                let matched = match expectation {
                    Some(HypothesisExpectation::MustFire) => fired,
                    Some(HypothesisExpectation::MustIgnore) => !fired,
                    None => fired,
                };
                if matched {
                    counters.hypotheses_matched = counters.hypotheses_matched.saturating_add(1);
                }
            } else {
                counters.observed_samples = counters.observed_samples.saturating_add(1);
            }

            if fired {
                let enforcement_action = if is_synthetic {
                    "quarantine_drop"
                } else if effective_mode == RuleMode::Shadow {
                    "shadow_audit"
                } else {
                    "deny"
                };
                let control_id = rule
                    .gemara_control_id
                    .clone()
                    .unwrap_or_else(|| "OSPS-QA-06".to_string());
                let req_id = rule
                    .gemara_assessment_req_id
                    .clone()
                    .unwrap_or_else(|| format!("{control_id}.01"));

                findings.push(LiveCheckFinding {
                    rule_id: rule.id.clone(),
                    mode: effective_mode,
                    fired: true,
                    message: msg,
                    telemetry_source: ANTI_RECURSION_SOURCE.to_string(),
                    gemara_policy_id: DEFAULT_GEMARA_POLICY_ID.to_string(),
                    gemara_control_id: control_id,
                    gemara_assessment_req_id: req_id,
                    gemara_evaluation_result: "failed".to_string(),
                    gemara_enforcement_action: enforcement_action.to_string(),
                    timestamp: now_rfc3339(),
                });
            }
        }

        EvaluationReport {
            ignored_anti_recursion: false,
            synthetic_hypothesis: is_synthetic,
            evaluated_rules,
            findings,
            semconv_violations,
        }
    }
}

/// Evaluate rule predicate for the canonical host policy rules.
fn evaluate_rule_predicate(rule_id: &str, event: &TelemetryEvent) -> (bool, String) {
    match rule_id {
        "host.worker.max_turns" => {
            let turns = attr_as_u64(event, "agy.worker.turns");
            let limit = attr_as_u64(event, "agy.worker.limit").unwrap_or(25);
            if let Some(t) = turns
                && (t > limit || t > 25)
            {
                return (
                    true,
                    format!("worker turns {t} exceeded limit {limit} (hard ceiling 25)"),
                );
            }
            (false, String::new())
        }
        "host.cue_bridge.timeout_ceiling" => {
            let duration = attr_as_u64(event, "cue.eval.duration_ms");
            let limit = attr_as_u64(event, "cue.eval.limit_ms").unwrap_or(150);
            if let Some(ms) = duration
                && (ms > limit || ms > 150)
            {
                return (
                    true,
                    format!("cue bridge duration {ms}ms exceeded ceiling {limit}ms"),
                );
            }
            (false, String::new())
        }
        "host.prompt.redaction_guard" => {
            if event.attributes.get("capture_raw_prompts") == Some(&Value::Bool(true)) {
                return (
                    true,
                    "capture_raw_prompts=true violated redaction invariant".to_string(),
                );
            }
            for key in DEFAULT_REDACTED_KEYS {
                if let Some(val) = event.attributes.get(*key)
                    && val.as_str() != Some(observerd_redact::REDACTED_PLACEHOLDER)
                {
                    return (
                        true,
                        format!("unredacted sensitive attribute `{key}` detected"),
                    );
                }
            }
            (false, String::new())
        }
        "host.context.compaction_drift" => {
            let drift = event
                .attributes
                .get("agy.context.compaction_drift")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let tokens = attr_as_u64(event, "agy.context.tokens").unwrap_or(0);
            let ttft_ms = attr_as_u64(event, "agy.context.ttft_ms").unwrap_or(0);
            if drift || tokens > 260_000 || ttft_ms > 15_000 {
                return (
                    true,
                    format!(
                        "context compaction drift detected (drift={drift}, tokens={tokens}, ttft_ms={ttft_ms})"
                    ),
                );
            }
            (false, String::new())
        }
        _ => (false, String::new()),
    }
}

fn attr_as_u64(event: &TelemetryEvent, key: &str) -> Option<u64> {
    match event.attributes.get(key)? {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => s.parse::<u64>().ok(),
        _ => None,
    }
}

/// Default host policy rules matching `kernel/projections/host/host_projection.cue`.
#[must_use]
pub fn default_host_rules() -> Vec<PolicyRule> {
    vec![
        PolicyRule {
            id: "host.worker.max_turns".to_string(),
            origin: RuleOrigin::Authored,
            mode: RuleMode::Enforce,
            namespace: "agy.cli".to_string(),
            anti_recursion_guard: "telemetry.source != \"weaver.live_check\"".to_string(),
            gemara_control_id: Some("OSPS-AC-03".to_string()),
            gemara_assessment_req_id: Some("OSPS-AC-03.01".to_string()),
            promoted_by: Some("plant_contract.cue".to_string()),
        },
        PolicyRule {
            id: "host.cue_bridge.timeout_ceiling".to_string(),
            origin: RuleOrigin::Authored,
            mode: RuleMode::Enforce,
            namespace: "agy.cue.bridge".to_string(),
            anti_recursion_guard: "telemetry.source != \"weaver.live_check\"".to_string(),
            gemara_control_id: Some("OSPS-QA-06".to_string()),
            gemara_assessment_req_id: Some("OSPS-QA-06.01".to_string()),
            promoted_by: Some("plant_contract.cue".to_string()),
        },
        PolicyRule {
            id: "host.prompt.redaction_guard".to_string(),
            origin: RuleOrigin::Authored,
            mode: RuleMode::Enforce,
            namespace: "agy.server".to_string(),
            anti_recursion_guard: "telemetry.source != \"weaver.live_check\"".to_string(),
            gemara_control_id: Some("OSPS-BR-06".to_string()),
            gemara_assessment_req_id: Some("OSPS-BR-06.01".to_string()),
            promoted_by: Some("plant_contract.cue".to_string()),
        },
        PolicyRule {
            id: "host.context.compaction_drift".to_string(),
            origin: RuleOrigin::Seeded,
            mode: RuleMode::Shadow,
            namespace: "agy.cli".to_string(),
            anti_recursion_guard: "telemetry.source != \"weaver.live_check\"".to_string(),
            gemara_control_id: Some("OSPS-QA-06".to_string()),
            gemara_assessment_req_id: Some("OSPS-QA-06.01".to_string()),
            promoted_by: None,
        },
    ]
}

/// Default synthetic hypotheses matching `kernel/projections/host/host_projection.cue`.
#[must_use]
pub fn default_host_hypotheses() -> Vec<SyntheticHypothesis> {
    vec![
        SyntheticHypothesis {
            id: "hyp-host-max-turns-breach".to_string(),
            rule_id: "host.worker.max_turns".to_string(),
            expectation: HypothesisExpectation::MustFire,
            payload: BTreeMap::from([
                ("agy.worker.turns".to_string(), json!(26)),
                ("agy.worker.limit".to_string(), json!(25)),
            ]),
        },
        SyntheticHypothesis {
            id: "hyp-host-cue-latency-breach".to_string(),
            rule_id: "host.cue_bridge.timeout_ceiling".to_string(),
            expectation: HypothesisExpectation::MustFire,
            payload: BTreeMap::from([
                ("cue.eval.duration_ms".to_string(), json!(180)),
                ("cue.eval.limit_ms".to_string(), json!(150)),
            ]),
        },
        SyntheticHypothesis {
            id: "hyp-host-prompt-redaction-ok".to_string(),
            rule_id: "host.prompt.redaction_guard".to_string(),
            expectation: HypothesisExpectation::MustIgnore,
            payload: BTreeMap::from([
                ("gen_ai.system".to_string(), json!("agy")),
                ("capture_raw_prompts".to_string(), json!(false)),
            ]),
        },
    ]
}

/// `#MarkdownRenderRequest` matching `kernel/brain_ledger_schema.cue`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MarkdownRenderRequest {
    pub input_json_paths: Vec<String>,
    #[serde(default = "default_weaver_template")]
    pub weaver_template: String,
    #[serde(default)]
    pub semconv_registry: String,
    pub output_path: String,
    #[serde(default = "default_redact_keys_vec")]
    pub redact_keys: Vec<String>,
    #[serde(default)]
    pub max_sources: Option<usize>,
}

fn default_weaver_template() -> String {
    "templates/brain_ledger_v1.md.j2".to_string()
}

fn default_redact_keys_vec() -> Vec<String> {
    DEFAULT_REDACTED_KEYS
        .iter()
        .map(|k| (*k).to_string())
        .collect()
}

/// Rendered Markdown output summary for `observerd render-md`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RenderedMarkdown {
    pub template: String,
    pub sources_rendered: usize,
    pub redacted_fields: usize,
    pub markdown: String,
    pub output_path: String,
}

/// Render safe redacted Markdown from `#MarkdownRenderRequest`.
///
/// Validates `output_path` ends with `.md`, enforces `max_sources <= 300`,
/// scrubs every JSON input using `observerd-redact::Redactor` (default keys +
/// request `redact_keys`), and formats deterministic Markdown for the selected
/// Weaver template scaffold.
pub fn render_markdown(request: &MarkdownRenderRequest) -> Result<RenderedMarkdown, WeaverError> {
    if !request.output_path.ends_with(".md") {
        return Err(WeaverError::InvalidRenderRequest(format!(
            "output_path `{}` must end with `.md`",
            request.output_path
        )));
    }
    let max_sources = request.max_sources.unwrap_or(MAX_MARKDOWN_SOURCES);
    if max_sources > MAX_MARKDOWN_SOURCES {
        return Err(WeaverError::InvalidRenderRequest(format!(
            "max_sources {max_sources} exceeds contract cap {MAX_MARKDOWN_SOURCES}"
        )));
    }
    if request.input_json_paths.len() > max_sources {
        return Err(WeaverError::InvalidRenderRequest(format!(
            "input_json_paths count {} exceeds max_sources {max_sources}",
            request.input_json_paths.len()
        )));
    }

    let redactor = Redactor::new(
        RedactionConfig::strict().with_extra_keys(request.redact_keys.iter().cloned()),
    )?;
    let mut entries: Vec<(String, Value)> = Vec::with_capacity(request.input_json_paths.len());
    let mut total_redacted = 0usize;

    for path_str in &request.input_json_paths {
        let raw = fs::read_to_string(path_str)?;
        let mut parsed: Value = serde_json::from_str(&raw)?;
        total_redacted += redactor.scrub_json_value(&mut parsed);
        entries.push((path_str.clone(), parsed));
    }

    let mut md = String::new();
    match request.weaver_template.as_str() {
        "templates/github_discussion.md.j2" => {
            md.push_str("# Kernel Discussion Export\n\n");
        }
        "templates/notebook_digest.md.j2" => {
            md.push_str("# Notebook Rolling Digest\n\n");
        }
        _ => {
            md.push_str("# Brain Ledger Render\n\n");
        }
    }
    md.push_str(&format!(
        "- Template: `{}`\n- SemConv Registry: `{}`\n- Sources: {}\n- Redacted Fields: {}\n\n",
        request.weaver_template,
        if request.semconv_registry.is_empty() {
            "builtin:semconv/v2"
        } else {
            &request.semconv_registry
        },
        entries.len(),
        total_redacted
    ));

    for (path, val) in &entries {
        let title = val
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or(path.as_str());
        let brain = val
            .get("brain")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        let project = val
            .get("project")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        let status = val
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("active");
        let updated_at = val
            .get("updated_at")
            .and_then(Value::as_str)
            .unwrap_or("n/a");

        md.push_str(&format!("## {}\n\n", redactor.scrub_text(title)));
        md.push_str(&format!(
            "- Brain: `{brain}` | Project: `{project}` | Status: `{status}` | Updated: `{updated_at}`\n"
        ));

        if let Some(body) = val.get("body").and_then(Value::as_object) {
            if let Some(goal) = body.get("context_and_goal").and_then(Value::as_str) {
                md.push_str(&format!(
                    "\n### Context & Goal\n\n{}\n",
                    redactor.scrub_text(goal)
                ));
            }
            if let Some(decisions) = body.get("decisions_and_outputs").and_then(Value::as_array)
                && !decisions.is_empty()
            {
                md.push_str("\n### Decisions & Outputs\n\n");
                for item in decisions {
                    if let Some(s) = item.as_str() {
                        md.push_str(&format!("- {}\n", redactor.scrub_text(s)));
                    }
                }
            }
            if let Some(actions) = body.get("next_actions").and_then(Value::as_array)
                && !actions.is_empty()
            {
                md.push_str("\n### Next Actions\n\n");
                for item in actions {
                    if let Some(s) = item.as_str() {
                        md.push_str(&format!("- {}\n", redactor.scrub_text(s)));
                    }
                }
            }
        } else {
            let pretty = serde_json::to_string_pretty(val)?;
            md.push_str(&format!(
                "\n```json\n{}\n```\n",
                redactor.scrub_text(&pretty)
            ));
        }
        md.push('\n');
    }

    let safe_markdown = redactor.scrub_text(&md);
    Ok(RenderedMarkdown {
        template: request.weaver_template.clone(),
        sources_rendered: entries.len(),
        redacted_fields: total_redacted,
        markdown: safe_markdown,
        output_path: request.output_path.clone(),
    })
}

/// Render Markdown and write atomically to `request.output_path`.
pub fn render_markdown_to_file(
    request: &MarkdownRenderRequest,
) -> Result<RenderedMarkdown, WeaverError> {
    let rendered = render_markdown(request)?;
    let out_path = Path::new(&request.output_path);
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let tmp_path = out_path.with_extension("md.tmp");
    fs::write(&tmp_path, &rendered.markdown)?;
    fs::rename(&tmp_path, out_path)?;
    Ok(rendered)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn anti_recursion_ignores_weaver_live_check_events() {
        let mut engine = WeaverEngine::default();
        let ev = TelemetryEvent::new(
            "weaver.live_check.host.worker.max_turns",
            ANTI_RECURSION_SOURCE,
            "t-1",
        )
        .with_attr("agy.worker.turns", json!(99))
        .with_attr("agy.worker.limit", json!(25));

        let report = engine.evaluate(&ev);
        assert!(report.ignored_anti_recursion);
        assert_eq!(report.evaluated_rules, 0);
        assert!(report.findings.is_empty());
        assert_eq!(engine.total_observed_samples(), 0);
    }

    #[test]
    fn synthetic_hypothesis_updates_soak_and_sets_quarantine_tag() {
        let mut engine = WeaverEngine::default();
        let events = engine.emit_all_hypotheses();
        assert_eq!(events.len(), 3);
        for ev in &events {
            assert!(ev.is_synthetic_hypothesis());
            let report = engine.evaluate(ev);
            assert!(!report.ignored_anti_recursion);
            assert!(report.synthetic_hypothesis);
        }

        let max_turns = engine
            .soak_for("host.worker.max_turns")
            .expect("rule exists");
        assert_eq!(max_turns.hypotheses_run, 1);
        assert_eq!(max_turns.hypotheses_matched, 1);
        assert_eq!(max_turns.observed_samples, 0);
        assert_eq!(max_turns.synthetic_leaked_to_prod, 0);

        let redaction_ok = engine
            .soak_for("host.prompt.redaction_guard")
            .expect("rule exists");
        assert_eq!(redaction_ok.hypotheses_run, 1);
        assert_eq!(redaction_ok.hypotheses_matched, 1);
    }

    #[test]
    fn shadow_promotion_gate_requires_soak_zero_fp_and_zero_leak() {
        let mut counters = ShadowSoakCounters::new("host.context.compaction_drift");
        assert!(!counters.is_eligible());

        counters.observed_samples = 100;
        counters.hypotheses_run = 2;
        counters.hypotheses_matched = 2;
        assert!(counters.is_eligible());

        counters.fp_count = 1;
        assert!(!counters.is_eligible());
        counters.fp_count = 0;

        counters.synthetic_leaked_to_prod = 1;
        assert!(!counters.is_eligible());
    }

    #[test]
    fn render_markdown_scrubs_secrets_and_enforces_constraints() {
        let dir = tempdir().expect("tempdir");
        let entry_path = dir.path().join("handoff.json");
        let out_path = dir.path().join("rendered.md");

        let entry = json!({
            "schema_version": "brain.v1",
            "brain": "agy",
            "slug": "phase-2-test",
            "title": "Phase 2 Test",
            "project": "kernel",
            "category": "engineering",
            "status": "handoff",
            "updated_at": "2026-12-30T00:00:00Z",
            "gen_ai.prompt": "TOP SECRET PROMPT",
            "api_key": "sk-secret999",
            "body": {
                "context_and_goal": "Verify safe rendering with Authorization: Bearer secret_abc",
                "decisions_and_outputs": ["Redacted cleanly"],
                "next_actions": ["Run tests"]
            }
        });
        fs::write(&entry_path, serde_json::to_string_pretty(&entry).unwrap()).unwrap();

        let req = MarkdownRenderRequest {
            input_json_paths: vec![entry_path.to_string_lossy().to_string()],
            weaver_template: "templates/brain_ledger_v1.md.j2".to_string(),
            semconv_registry: "semconv/".to_string(),
            output_path: out_path.to_string_lossy().to_string(),
            redact_keys: default_redact_keys_vec(),
            max_sources: Some(10),
        };

        let rendered = render_markdown_to_file(&req).expect("render succeeds");
        assert_eq!(rendered.sources_rendered, 1);
        assert!(rendered.redacted_fields >= 2);
        assert!(!rendered.markdown.contains("TOP SECRET PROMPT"));
        assert!(!rendered.markdown.contains("sk-secret999"));
        assert!(!rendered.markdown.contains("secret_abc"));
        assert!(rendered.markdown.contains("Redacted cleanly"));
        assert!(out_path.exists());
    }

    #[test]
    fn loads_repo_semconv_definition_v2() {
        let semconv_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../semconv");
        if semconv_dir.is_dir() {
            let reg = SemConvRegistry::load_from_dir(&semconv_dir).expect("load semconv");
            assert!(reg.keys().contains(GEMARA_ENFORCEMENT_ACTION_ATTR));
            assert!(reg.keys().contains("brain.namespace"));
        }
    }
}
