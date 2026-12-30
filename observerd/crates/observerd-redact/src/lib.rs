//! Streaming attribute redaction, synthetic-hypothesis quarantine gate,
//! and anti-recursion telemetry filter for `observerd`.
//!
//! Enforces invariants from `kernel/kernel_contract.cue`,
//! `kernel/projections/host/plant_contract.cue`, and `semconv/model/gemara_kernel.yaml`:
//! - `capture_raw_prompts: false`
//! - `#DefaultRedactedKeys` scrubbed prior to persistence or export
//! - `agy.synthetic.hypothesis == true` hard-dropped at the quarantine boundary
//! - `telemetry.source == "weaver.live_check"` identified for anti-recursion short-circuiting

use std::collections::{BTreeMap, BTreeSet};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use thiserror::Error;

/// Canonical `#DefaultRedactedKeys` from `kernel/kernel_contract.cue`.
pub const DEFAULT_REDACTED_KEYS: &[&str] = &[
    "gen_ai.prompt",
    "gen_ai.completion",
    "auth.token",
    "authorization",
    "password",
    "api_key",
    "pii.raw",
];

/// Attribute marking synthetic adversarial hypothesis telemetry.
pub const QUARANTINE_DROP_ATTR: &str = "agy.synthetic.hypothesis";
/// Attribute identifying `#SyntheticHypothesis.id`.
pub const HYPOTHESIS_ID_ATTR: &str = "agy.hypothesis.id";
/// Attribute marking telemetry emitter origin for anti-recursion checks.
pub const TELEMETRY_SOURCE_ATTR: &str = "telemetry.source";
/// Source value that all Weaver rules MUST ignore to prevent feedback loops.
pub const ANTI_RECURSION_SOURCE: &str = "weaver.live_check";
/// Replacement string written over redacted attribute values.
pub const REDACTED_PLACEHOLDER: &str = "[REDACTED]";

/// Canonical Gemara SemConv attribute keys (`semconv/model/gemara_kernel.yaml`).
pub const GEMARA_POLICY_ID_ATTR: &str = "gemara.policy.id";
pub const GEMARA_CONTROL_ID_ATTR: &str = "gemara.control.id";
pub const GEMARA_ASSESSMENT_REQ_ATTR: &str = "gemara.assessment_requirement.id";
pub const GEMARA_EVALUATION_RESULT_ATTR: &str = "gemara.evaluation.result";
pub const GEMARA_ENFORCEMENT_ACTION_ATTR: &str = "gemara.enforcement.action";

/// Default Gemara policy ID for the kernel baseline.
pub const DEFAULT_GEMARA_POLICY_ID: &str = "kernel-osps-baseline-policy";

/// Return the current UTC timestamp formatted per RFC 3339 (`YYYY-MM-DDTHH:MM:SS.nnnnnnnnnZ`)
/// using only `std::time::SystemTime` (zero external time crate dependencies).
#[must_use]
pub fn now_rfc3339() -> String {
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let secs = i64::try_from(dur.as_secs()).unwrap_or(0);
    unix_timestamp_to_rfc3339(secs, dur.subsec_nanos())
}

/// Return current Unix epoch milliseconds using `std::time::SystemTime`.
#[must_use]
pub fn now_unix_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

/// Format a UTC Unix timestamp `(secs, subsec_nanos)` into RFC 3339 (`Z` offset).
#[must_use]
pub fn unix_timestamp_to_rfc3339(secs: i64, subsec_nanos: u32) -> String {
    let days = secs.div_euclid(86_400);
    let secs_of_day = secs.rem_euclid(86_400);
    let hour = secs_of_day / 3_600;
    let minute = (secs_of_day % 3_600) / 60;
    let second = secs_of_day % 60;

    // Howard Hinnant's civil_from_days algorithm (exact Gregorian calendar conversion).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(month <= 2);

    if subsec_nanos == 0 {
        format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
    } else {
        format!(
            "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{subsec_nanos:09}Z"
        )
    }
}

/// Errors produced by `observerd-redact`.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum RedactError {
    /// Fail-closed rejection when caller attempts to enable raw prompt capture.
    #[error("capture_raw_prompts=true is forbidden by kernel contract")]
    RawPromptCaptureForbidden,
}

/// Canonical telemetry event processed through the `observerd` pipeline.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TelemetryEvent {
    pub idempotency_key: String,
    pub trace_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span_id: Option<String>,
    pub name: String,
    pub source: String,
    pub timestamp: String,
    #[serde(default)]
    pub attributes: BTreeMap<String, Value>,
}

impl TelemetryEvent {
    /// Construct a new telemetry event with an RFC3339 UTC timestamp and deterministic
    /// SHA-256 idempotency key derived from the event coordinates.
    pub fn new(
        name: impl Into<String>,
        source: impl Into<String>,
        trace_id: impl Into<String>,
    ) -> Self {
        let name = name.into();
        let source = source.into();
        let trace_id = trace_id.into();
        let timestamp = now_rfc3339();
        let mut attributes = BTreeMap::new();
        attributes.insert(
            TELEMETRY_SOURCE_ATTR.to_string(),
            Value::String(source.clone()),
        );
        let idempotency_key = compute_idempotency_key(&trace_id, None, &name, &source, &timestamp);
        Self {
            idempotency_key,
            trace_id,
            span_id: None,
            name,
            source,
            timestamp,
            attributes,
        }
    }

    /// Insert an attribute and return `self` for fluent construction.
    #[must_use]
    pub fn with_attr(mut self, key: impl Into<String>, value: Value) -> Self {
        let key = key.into();
        if key == TELEMETRY_SOURCE_ATTR
            && let Some(src) = value.as_str()
        {
            self.source = src.to_string();
        }
        self.attributes.insert(key, value);
        self
    }

    /// Set a custom idempotency key.
    #[must_use]
    pub fn with_idempotency_key(mut self, key: impl Into<String>) -> Self {
        self.idempotency_key = key.into();
        self
    }

    /// Set an explicit span ID.
    #[must_use]
    pub fn with_span_id(mut self, span_id: impl Into<String>) -> Self {
        self.span_id = Some(span_id.into());
        self
    }

    /// Returns `true` when `agy.synthetic.hypothesis` is truthy (`true` or `"true"`).
    #[must_use]
    pub fn is_synthetic_hypothesis(&self) -> bool {
        is_synthetic_hypothesis_attrs(&self.attributes)
    }

    /// Returns the hypothesis ID if `agy.hypothesis.id` is present as a string.
    #[must_use]
    pub fn hypothesis_id(&self) -> Option<&str> {
        self.attributes
            .get(HYPOTHESIS_ID_ATTR)
            .and_then(Value::as_str)
    }

    /// Returns `true` when this event originated from `weaver.live_check` and must
    /// be ignored by all Weaver evaluation rules to guarantee anti-recursion.
    #[must_use]
    pub fn is_weaver_live_check(&self) -> bool {
        is_weaver_live_check_event(self)
    }
}

/// Compute a deterministic SHA-256 idempotency key for an event.
#[must_use]
pub fn compute_idempotency_key(
    trace_id: &str,
    span_id: Option<&str>,
    name: &str,
    source: &str,
    timestamp: &str,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(trace_id.as_bytes());
    hasher.update(b"|");
    if let Some(span) = span_id {
        hasher.update(span.as_bytes());
    }
    hasher.update(b"|");
    hasher.update(name.as_bytes());
    hasher.update(b"|");
    hasher.update(source.as_bytes());
    hasher.update(b"|");
    hasher.update(timestamp.as_bytes());
    hex::encode(hasher.finalize())
}

/// Check whether an attribute map carries `agy.synthetic.hypothesis == true`
/// (defense-in-depth checks both boolean `true` and string `"true"`).
#[must_use]
pub fn is_synthetic_hypothesis_attrs(attrs: &BTreeMap<String, Value>) -> bool {
    match attrs.get(QUARANTINE_DROP_ATTR) {
        Some(Value::Bool(true)) => true,
        Some(Value::String(s)) => s.eq_ignore_ascii_case("true"),
        _ => false,
    }
}

/// Check whether a telemetry event originates from `weaver.live_check`.
#[must_use]
pub fn is_weaver_live_check_event(event: &TelemetryEvent) -> bool {
    if event.source == ANTI_RECURSION_SOURCE {
        return true;
    }
    event
        .attributes
        .get(TELEMETRY_SOURCE_ATTR)
        .and_then(Value::as_str)
        .is_some_and(|src| src == ANTI_RECURSION_SOURCE)
}

/// Configuration for `Redactor`. Enforces `capture_raw_prompts == false`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RedactionConfig {
    pub capture_raw_prompts: bool,
    pub redacted_keys: BTreeSet<String>,
}

impl Default for RedactionConfig {
    fn default() -> Self {
        Self::strict()
    }
}

impl RedactionConfig {
    /// Strict contract-compliant configuration (`capture_raw_prompts: false` + all
    /// `#DefaultRedactedKeys`).
    #[must_use]
    pub fn strict() -> Self {
        let redacted_keys = DEFAULT_REDACTED_KEYS
            .iter()
            .map(|k| k.to_ascii_lowercase())
            .collect();
        Self {
            capture_raw_prompts: false,
            redacted_keys,
        }
    }

    /// Add additional redacted attribute keys on top of `#DefaultRedactedKeys`.
    #[must_use]
    pub fn with_extra_keys<I, S>(mut self, keys: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        for key in keys {
            self.redacted_keys.insert(key.into().to_ascii_lowercase());
        }
        self
    }

    /// Validate contract invariants (fails closed if `capture_raw_prompts == true`).
    pub fn validate(&self) -> Result<(), RedactError> {
        if self.capture_raw_prompts {
            return Err(RedactError::RawPromptCaptureForbidden);
        }
        Ok(())
    }
}

/// Event cleared by `observerd-redact` for downstream persistence.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AdmittedEvent {
    pub event: TelemetryEvent,
    pub redacted_fields: usize,
    pub is_live_check_source: bool,
}

/// Audit record returned when a synthetic hypothesis event is hard-dropped at the
/// quarantine boundary. Never contains an `AdmittedEvent`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct QuarantineDrop {
    pub trace_id: String,
    pub name: String,
    pub hypothesis_id: Option<String>,
    pub redacted_fields: usize,
    pub gemara_policy_id: String,
    pub gemara_enforcement_action: String,
}

/// Outcome of passing a telemetry event through `observerd-redact`.
#[derive(Debug, Clone, PartialEq)]
pub enum ScrubOutcome {
    Admit(AdmittedEvent),
    QuarantineDrop(QuarantineDrop),
}

/// Streaming attribute scrubber and quarantine boundary gate.
#[derive(Debug, Clone)]
pub struct Redactor {
    redacted_keys: BTreeSet<String>,
}

impl Default for Redactor {
    fn default() -> Self {
        Self::strict()
    }
}

impl Redactor {
    /// Construct a `Redactor` after validating `RedactionConfig`.
    /// Always guarantees all `#DefaultRedactedKeys` are included.
    pub fn new(config: RedactionConfig) -> Result<Self, RedactError> {
        config.validate()?;
        let mut redacted_keys = config.redacted_keys;
        for key in DEFAULT_REDACTED_KEYS {
            redacted_keys.insert((*key).to_ascii_lowercase());
        }
        Ok(Self { redacted_keys })
    }

    /// Construct a `Redactor` with strict default settings.
    #[must_use]
    pub fn strict() -> Self {
        let redacted_keys = DEFAULT_REDACTED_KEYS
            .iter()
            .map(|k| (*k).to_ascii_lowercase())
            .collect();
        Self { redacted_keys }
    }

    /// Return the configured set of lowercase redacted keys.
    #[must_use]
    pub fn redacted_keys(&self) -> &BTreeSet<String> {
        &self.redacted_keys
    }

    /// Determine whether an attribute key matches any configured redacted key
    /// (case-insensitive exact match, dotted prefix/suffix match, or header match).
    #[must_use]
    pub fn is_redacted_key(&self, key: &str) -> bool {
        let lower = key.to_ascii_lowercase();
        if self.redacted_keys.contains(&lower) {
            return true;
        }
        self.redacted_keys.iter().any(|rk| {
            lower.ends_with(&format!(".{rk}"))
                || lower.starts_with(&format!("{rk}."))
                || lower.ends_with(&format!("_{rk}"))
        })
    }

    /// Scrub all redacted attributes on `event` in-place and return the count of
    /// redacted fields. Always enforces `capture_raw_prompts: false`.
    pub fn scrub_attributes(&self, event: &mut TelemetryEvent) -> usize {
        let mut count = 0usize;
        for (key, val) in &mut event.attributes {
            if self.is_redacted_key(key) {
                *val = Value::String(REDACTED_PLACEHOLDER.to_string());
                count += 1;
            } else {
                count += self.scrub_json_value(val);
            }
        }
        count
    }

    /// Recursively scrub nested JSON objects/arrays and inline credential tokens.
    pub fn scrub_json_value(&self, value: &mut Value) -> usize {
        match value {
            Value::Object(map) => {
                let mut count = 0usize;
                for (k, v) in map.iter_mut() {
                    if self.is_redacted_key(k) {
                        *v = Value::String(REDACTED_PLACEHOLDER.to_string());
                        count += 1;
                    } else {
                        count += self.scrub_json_value(v);
                    }
                }
                count
            }
            Value::Array(items) => {
                let mut count = 0usize;
                for item in items {
                    count += self.scrub_json_value(item);
                }
                count
            }
            Value::String(s) => {
                let scrubbed = scrub_inline_secrets(s);
                if scrubbed != *s {
                    *s = scrubbed;
                    1
                } else {
                    0
                }
            }
            _ => 0,
        }
    }

    /// Scrub free-form text (such as rendered Markdown fields) against inline tokens
    /// and `key=value` / `key: value` occurrences of `#DefaultRedactedKeys`.
    #[must_use]
    pub fn scrub_text(&self, input: &str) -> String {
        let mut output = String::with_capacity(input.len());
        for (idx, line) in input.split('\n').enumerate() {
            if idx > 0 {
                output.push('\n');
            }
            let lower = line.to_ascii_lowercase();
            let mut matched_key = false;
            for key in &self.redacted_keys {
                if let Some(pos) = lower.find(key.as_str()) {
                    let rest = &line[pos + key.len()..];
                    let trimmed = rest.trim_start();
                    if trimmed.starts_with(':') || trimmed.starts_with('=') {
                        let sep = &trimmed[..1];
                        output.push_str(&line[..pos + key.len()]);
                        output.push_str(sep);
                        output.push(' ');
                        output.push_str(REDACTED_PLACEHOLDER);
                        matched_key = true;
                        break;
                    }
                }
            }
            if !matched_key {
                output.push_str(&scrub_inline_secrets(line));
            }
        }
        output
    }

    /// Scrub all sensitive fields AND enforce the quarantine drop boundary.
    ///
    /// Any event with `agy.synthetic.hypothesis == true` returns
    /// `ScrubOutcome::QuarantineDrop` so it is NEVER persisted to `observerd-store`.
    #[must_use]
    pub fn process(&self, mut event: TelemetryEvent) -> ScrubOutcome {
        let redacted_fields = self.scrub_attributes(&mut event);
        if event.is_synthetic_hypothesis() {
            return ScrubOutcome::QuarantineDrop(QuarantineDrop {
                trace_id: event.trace_id.clone(),
                name: event.name.clone(),
                hypothesis_id: event.hypothesis_id().map(ToOwned::to_owned),
                redacted_fields,
                gemara_policy_id: DEFAULT_GEMARA_POLICY_ID.to_string(),
                gemara_enforcement_action: "quarantine_drop".to_string(),
            });
        }

        let is_live_check_source = event.is_weaver_live_check();
        ScrubOutcome::Admit(AdmittedEvent {
            event,
            redacted_fields,
            is_live_check_source,
        })
    }
}

/// Scrub high-confidence inline credential tokens (e.g. `Bearer <tok>`, `sk-...`, `ghp_...`).
#[must_use]
pub fn scrub_inline_secrets(input: &str) -> String {
    let mut out = input.to_string();
    for prefix in [
        "Bearer ",
        "bearer ",
        "ghp_",
        "gho_",
        "github_pat_",
        "sk-",
        "AKIA",
    ] {
        while let Some(start) = out.find(prefix) {
            let token_start = if prefix.eq_ignore_ascii_case("bearer ") {
                start + prefix.len()
            } else {
                start
            };
            let rest = &out[token_start..];
            if rest.starts_with(REDACTED_PLACEHOLDER) {
                break;
            }
            let token_len = rest
                .find(|c: char| {
                    c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';' | ')' | '}')
                })
                .unwrap_or(rest.len());
            if token_len == 0 {
                break;
            }
            let end = token_start + token_len;
            out.replace_range(token_start..end, REDACTED_PLACEHOLDER);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rejects_capture_raw_prompts_true() {
        let mut cfg = RedactionConfig::strict();
        cfg.capture_raw_prompts = true;
        let err = Redactor::new(cfg).expect_err("must fail closed");
        assert_eq!(err, RedactError::RawPromptCaptureForbidden);
    }

    #[test]
    fn scrubs_all_default_redacted_keys_and_nested_values() {
        let redactor = Redactor::strict();
        let event = TelemetryEvent::new("gen_ai.chat", "agy.server", "trace-001")
            .with_attr("gen_ai.prompt", json!("super secret user prompt"))
            .with_attr("gen_ai.completion", json!("model private completion"))
            .with_attr("auth.token", json!("tok-123"))
            .with_attr("Authorization", json!("Bearer secret-token-xyz"))
            .with_attr("password", json!("hunter2"))
            .with_attr("api_key", json!("sk-test123456"))
            .with_attr("pii.raw", json!("123-45-6789"))
            .with_attr(
                "nested.payload",
                json!({"http.header.authorization": "Bearer abc", "safe": "ok"}),
            )
            .with_attr("gen_ai.system", json!("agy"));

        match redactor.process(event) {
            ScrubOutcome::Admit(admitted) => {
                for key in [
                    "gen_ai.prompt",
                    "gen_ai.completion",
                    "auth.token",
                    "Authorization",
                    "password",
                    "api_key",
                    "pii.raw",
                ] {
                    assert_eq!(
                        admitted.event.attributes.get(key),
                        Some(&json!(REDACTED_PLACEHOLDER)),
                        "expected key {key} to be redacted"
                    );
                }
                assert_eq!(
                    admitted.event.attributes.get("nested.payload"),
                    Some(&json!({"http.header.authorization": REDACTED_PLACEHOLDER, "safe": "ok"}))
                );
                assert_eq!(
                    admitted.event.attributes.get("gen_ai.system"),
                    Some(&json!("agy"))
                );
                assert!(admitted.redacted_fields >= 8);
            }
            ScrubOutcome::QuarantineDrop(_) => panic!("non-synthetic event should be admitted"),
        }
    }

    #[test]
    fn quarantine_drops_synthetic_hypothesis() {
        let redactor = Redactor::strict();
        let event = TelemetryEvent::new("agy.worker.turn", "weaver.synthetic_emitter", "trace-syn")
            .with_attr(QUARANTINE_DROP_ATTR, json!(true))
            .with_attr(HYPOTHESIS_ID_ATTR, json!("hyp-host-max-turns-breach"))
            .with_attr("gen_ai.prompt", json!("must still be scrubbed"));

        match redactor.process(event) {
            ScrubOutcome::QuarantineDrop(drop) => {
                assert_eq!(drop.trace_id, "trace-syn");
                assert_eq!(
                    drop.hypothesis_id.as_deref(),
                    Some("hyp-host-max-turns-breach")
                );
                assert_eq!(drop.gemara_enforcement_action, "quarantine_drop");
                assert_eq!(drop.redacted_fields, 1);
            }
            ScrubOutcome::Admit(_) => panic!("synthetic hypothesis MUST be quarantine dropped"),
        }
    }

    #[test]
    fn detects_weaver_live_check_anti_recursion_source() {
        let live_check = TelemetryEvent::new("weaver.finding", ANTI_RECURSION_SOURCE, "trace-lc");
        assert!(live_check.is_weaver_live_check());

        let attr_only = TelemetryEvent::new("span", "agy.server", "trace-lc-2")
            .with_attr(TELEMETRY_SOURCE_ATTR, json!(ANTI_RECURSION_SOURCE));
        assert!(attr_only.is_weaver_live_check());

        let normal = TelemetryEvent::new("span", "agy.server", "trace-normal");
        assert!(!normal.is_weaver_live_check());
    }

    #[test]
    fn scrub_text_removes_inline_secrets_and_kv_pairs() {
        let redactor = Redactor::strict();
        let input =
            "header: ok\nauthorization: Bearer supersecret123\napi_key=mykey\ntoken: ghp_abc123def";
        let scrubbed = redactor.scrub_text(input);
        assert!(!scrubbed.contains("supersecret123"));
        assert!(!scrubbed.contains("mykey"));
        assert!(!scrubbed.contains("ghp_abc123def"));
        assert!(scrubbed.contains("header: ok"));
        assert!(scrubbed.contains(REDACTED_PLACEHOLDER));
    }

    #[test]
    fn formats_utc_rfc3339_timestamps_accurately() {
        assert_eq!(unix_timestamp_to_rfc3339(0, 0), "1970-01-01T00:00:00Z");
        assert_eq!(
            unix_timestamp_to_rfc3339(1_709_164_800, 123_000_000),
            "2024-02-29T00:00:00.123000000Z"
        );
        let now = now_rfc3339();
        assert!(now.ends_with('Z'));
        assert!(now.contains('T'));
    }
}
