//! Bounded rolling Markdown digest generator (`observerd digest`) and
//! rate-limited, dry-run safe `rclone` invocation seam (Slice 1 default: `dry_run = true`).

use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use observerd_redact::Redactor;
use observerd_redact::now_rfc3339;
use observerd_store::{Store, StoreError};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Default maximum events included in a rolling Markdown digest.
pub const DEFAULT_DIGEST_MAX_EVENTS: usize = 200;
/// Default byte ceiling on rendered rolling Markdown digests (64 KiB).
pub const DEFAULT_DIGEST_MAX_BYTES: usize = 64 * 1024;

/// Errors produced by `observerd-sync`.
#[derive(Debug, Error)]
pub enum SyncError {
    #[error("store error: {0}")]
    Store(#[from] StoreError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid sync configuration: {0}")]
    InvalidConfig(String),
    #[error("rclone execution failed with status {0}")]
    RcloneFailed(String),
}

/// Configuration for generating a bounded rolling Markdown digest.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DigestConfig {
    pub max_events: usize,
    pub max_lessons: usize,
    pub max_bytes: usize,
}

impl Default for DigestConfig {
    fn default() -> Self {
        Self {
            max_events: DEFAULT_DIGEST_MAX_EVENTS,
            max_lessons: 50,
            max_bytes: DEFAULT_DIGEST_MAX_BYTES,
        }
    }
}

/// Rendered rolling digest output.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RollingDigest {
    pub generated_at: String,
    pub events_summarized: usize,
    pub soak_rules_summarized: usize,
    pub lessons_summarized: usize,
    pub truncated: bool,
    pub markdown: String,
}

/// Compile a bounded, strictly redacted rolling Markdown digest from `observerd-store`.
pub fn generate_rolling_digest(
    store: &Store,
    config: &DigestConfig,
) -> Result<RollingDigest, SyncError> {
    let redactor = Redactor::strict();
    let events = store.recent_events(config.max_events)?;
    let soaks = store.list_shadow_soak()?;
    let lessons = store.recent_lessons(config.max_lessons)?;
    let synthetic_leaks = store.count_synthetic_leaks()?;
    let generated_at = now_rfc3339();

    let mut md = String::new();
    md.push_str("# Observerd Rolling Telemetry Digest\n\n");
    md.push_str(&format!(
        "- Generated At: `{generated_at}`\n- Events Included: {}\n- Shadow Soak Rules: {}\n- Lessons Included: {}\n- Synthetic Leaks Audited: `{synthetic_leaks}`\n\n",
        events.len(),
        soaks.len(),
        lessons.len(),
    ));

    md.push_str("## Shadow Promotion Gate Status\n\n");
    if soaks.is_empty() {
        md.push_str("_No shadow soak records persisted yet._\n\n");
    } else {
        md.push_str(
            "| Rule ID | Observed / Min | FP | Hypotheses (Matched/Run) | Synthetic Leaked |\n",
        );
        md.push_str("| --- | ---: | ---: | ---: | ---: |\n");
        for s in &soaks {
            md.push_str(&format!(
                "| `{}` | {} / {} | {} | {} / {} | {} |\n",
                redactor.scrub_text(&s.rule_id),
                s.observed_samples,
                s.min_soak_samples,
                s.fp_count,
                s.hypotheses_matched,
                s.hypotheses_run,
                s.synthetic_leaked_to_prod
            ));
        }
        md.push('\n');
    }

    md.push_str("## Recent Telemetry Events\n\n");
    if events.is_empty() {
        md.push_str("_No telemetry events persisted._\n\n");
    } else {
        for ev in &events {
            let safe_name = redactor.scrub_text(&ev.name);
            let safe_source = redactor.scrub_text(&ev.source);
            md.push_str(&format!(
                "- `{}` `{}` (`source={}`, `trace_id={}`)\n",
                ev.timestamp, safe_name, safe_source, ev.trace_id
            ));
        }
        md.push('\n');
    }

    if !lessons.is_empty() {
        md.push_str("## Learned Lessons\n\n");
        for l in &lessons {
            md.push_str(&format!(
                "- `{}` [{}]: {} (`trace_id={}`)\n",
                l.created_at,
                redactor.scrub_text(&l.rule_id),
                redactor.scrub_text(&l.summary),
                l.trace_id
            ));
        }
        md.push('\n');
    }

    let mut safe_md = redactor.scrub_text(&md);
    let mut truncated = false;
    if safe_md.len() > config.max_bytes {
        let mut cut = config.max_bytes.saturating_sub(48);
        while cut > 0 && !safe_md.is_char_boundary(cut) {
            cut -= 1;
        }
        safe_md.truncate(cut);
        safe_md.push_str("\n\n_[digest truncated to bounded max_bytes]_\n");
        truncated = true;
    }

    Ok(RollingDigest {
        generated_at,
        events_summarized: events.len(),
        soak_rules_summarized: soaks.len(),
        lessons_summarized: lessons.len(),
        truncated,
        markdown: safe_md,
    })
}

/// Generate a rolling digest and write it atomically to `out_path`.
pub fn write_rolling_digest(
    store: &Store,
    config: &DigestConfig,
    out_path: &Path,
) -> Result<RollingDigest, SyncError> {
    let digest = generate_rolling_digest(store, config)?;
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let tmp = out_path.with_extension("md.tmp");
    fs::write(&tmp, &digest.markdown)?;
    fs::rename(&tmp, out_path)?;
    Ok(digest)
}

/// Configuration for the rate-limited `rclone` invocation seam.
/// Defaults to `dry_run = true` (Slice 1 safety & `gdriveMode: readonly-only`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RcloneConfig {
    pub binary: String,
    pub dry_run: bool,
    pub min_interval_secs: u64,
    pub transfers: u32,
}

impl Default for RcloneConfig {
    fn default() -> Self {
        Self {
            binary: "rclone".to_string(),
            dry_run: true,
            min_interval_secs: 60,
            transfers: 2,
        }
    }
}

/// Outcome of a rate-limited `rclone` sync attempt.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RcloneSyncOutcome {
    pub dry_run: bool,
    pub executed: bool,
    pub rate_limited: bool,
    pub argv: Vec<String>,
    pub message: String,
}

/// Rate-limited, dry-run safe `rclone` one-way copy seam.
#[derive(Debug)]
pub struct RcloneSyncSeam {
    config: RcloneConfig,
    last_attempt: Option<Instant>,
}

impl RcloneSyncSeam {
    #[must_use]
    pub fn new(config: RcloneConfig) -> Self {
        Self {
            config,
            last_attempt: None,
        }
    }

    /// Perform or plan a one-way `rclone copyto` from `local_file` to `remote_dest`.
    ///
    /// - Enforces minimum interval rate limiting (`min_interval_secs`).
    /// - Rejects shell metacharacters or `.git` source paths.
    /// - When `dry_run == true` (default in Slice 1), never executes `rclone`.
    pub fn sync_file(
        &mut self,
        local_file: &Path,
        remote_dest: &str,
    ) -> Result<RcloneSyncOutcome, SyncError> {
        let local_str = local_file.to_string_lossy().to_string();
        if local_str.contains(".git") {
            return Err(SyncError::InvalidConfig(
                "refusing to sync `.git` workspace paths".to_string(),
            ));
        }
        if remote_dest.trim().is_empty()
            || !remote_dest.contains(':')
            || remote_dest.contains([';', '|', '&', '$', '`'])
        {
            return Err(SyncError::InvalidConfig(format!(
                "invalid rclone remote destination `{remote_dest}`"
            )));
        }

        let mut argv = vec![
            self.config.binary.clone(),
            "copyto".to_string(),
            "--transfers".to_string(),
            self.config.transfers.to_string(),
        ];
        if self.config.dry_run {
            argv.push("--dry-run".to_string());
        }
        argv.push(local_str);
        argv.push(remote_dest.to_string());

        let min_interval = Duration::from_secs(self.config.min_interval_secs);
        if let Some(last) = self.last_attempt
            && last.elapsed() < min_interval
        {
            return Ok(RcloneSyncOutcome {
                dry_run: self.config.dry_run,
                executed: false,
                rate_limited: true,
                argv,
                message: format!(
                    "rate-limited: minimum interval {}s not elapsed",
                    self.config.min_interval_secs
                ),
            });
        }
        self.last_attempt = Some(Instant::now());

        if self.config.dry_run {
            return Ok(RcloneSyncOutcome {
                dry_run: true,
                executed: false,
                rate_limited: false,
                argv,
                message: "dry-run safe default active: planned rclone command without executing"
                    .to_string(),
            });
        }

        let status = Command::new(&self.config.binary)
            .args(&argv[1..])
            .status()?;
        if !status.success() {
            return Err(SyncError::RcloneFailed(status.to_string()));
        }

        Ok(RcloneSyncOutcome {
            dry_run: false,
            executed: true,
            rate_limited: false,
            argv,
            message: "rclone copyto completed".to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use observerd_redact::TelemetryEvent;
    use observerd_store::ShadowSoakRecord;
    use serde_json::json;
    use tempfile::tempdir;

    #[test]
    fn generates_bounded_redacted_rolling_digest() {
        let store = Store::open_in_memory().expect("store");
        let ev = TelemetryEvent::new("agy.session.turn", "agy.server", "trace-sync-1")
            .with_attr("turn", json!(3));
        store.insert_event(&ev).unwrap();
        store
            .upsert_shadow_soak(&ShadowSoakRecord {
                rule_id: "host.context.compaction_drift".to_string(),
                min_soak_samples: 100,
                observed_samples: 42,
                fp_count: 0,
                hypotheses_run: 1,
                hypotheses_matched: 1,
                synthetic_leaked_to_prod: 0,
                updated_at: now_rfc3339(),
            })
            .unwrap();

        let dir = tempdir().unwrap();
        let out = dir.path().join("digest.md");
        let digest = write_rolling_digest(&store, &DigestConfig::default(), &out).unwrap();
        assert_eq!(digest.events_summarized, 1);
        assert_eq!(digest.soak_rules_summarized, 1);
        assert!(digest.markdown.contains("host.context.compaction_drift"));
        assert!(digest.markdown.contains("Synthetic Leaks Audited: `0`"));
        assert!(out.exists());
    }

    #[test]
    fn rclone_seam_defaults_to_dry_run_and_rate_limits() {
        let mut seam = RcloneSyncSeam::new(RcloneConfig::default());
        let first = seam
            .sync_file(
                Path::new("/tmp/digest.md"),
                "gdrive:brains/host/digests/telemetry_digest_latest.md",
            )
            .expect("first dry-run");
        assert!(first.dry_run);
        assert!(!first.executed);
        assert!(!first.rate_limited);

        let second = seam
            .sync_file(
                Path::new("/tmp/digest.md"),
                "gdrive:brains/host/digests/telemetry_digest_latest.md",
            )
            .expect("second rate-limited");
        assert!(second.rate_limited);
        assert!(!second.executed);
    }
}
