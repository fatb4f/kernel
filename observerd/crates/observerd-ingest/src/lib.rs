//! Loopback OTLP HTTP/JSON `:4318` receiver, strict `0600` Unix Domain Socket
//! NDJSON server (`$XDG_RUNTIME_DIR/observerd.sock`), and WezTerm
//! `wezterm-attention.json` attention reader.

use std::collections::BTreeMap;
use std::fs;
use std::future::Future;
use std::io::{BufRead, BufReader as StdBufReader, Write};
use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream as StdUnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use observerd_redact::{TELEMETRY_SOURCE_ATTR, TelemetryEvent, compute_idempotency_key};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream, UnixListener, UnixStream};
use tokio::sync::mpsc;
use tracing::warn;

/// Default OTLP HTTP/JSON loopback listen address (`kernel/daemon_consolidation_contract.cue`).
pub const DEFAULT_OTLP_ADDR: &str = "127.0.0.1:4318";
/// Maximum OTLP HTTP body size (4 MiB) to stay inside `MemoryHigh=64M` / `MemoryMax=128M`.
pub const MAX_OTLP_BODY_BYTES: usize = 4 * 1024 * 1024;
/// Maximum UDS NDJSON frame size (1 MiB).
pub const MAX_UDS_LINE_BYTES: usize = 1024 * 1024;

/// Errors produced by `observerd-ingest`.
#[derive(Debug, Error)]
pub enum IngestError {
    #[error("non-loopback bind address `{0}` forbidden by security contract")]
    NonLoopbackBindForbidden(SocketAddr),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON parse error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("UDS protocol error: {0}")]
    Protocol(String),
}

/// Resolve default UDS control socket path (`$XDG_RUNTIME_DIR/observerd.sock`).
#[must_use]
pub fn default_socket_path() -> PathBuf {
    if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR")
        && !runtime_dir.trim().is_empty()
    {
        return PathBuf::from(runtime_dir).join("observerd.sock");
    }
    PathBuf::from("/tmp/observerd.sock")
}

/// Resolve default WezTerm OSC 7501 attention file (`$XDG_RUNTIME_DIR/wezterm-attention.json`).
#[must_use]
pub fn default_wezterm_attention_path() -> PathBuf {
    if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR")
        && !runtime_dir.trim().is_empty()
    {
        return PathBuf::from(runtime_dir).join("wezterm-attention.json");
    }
    PathBuf::from("/tmp/wezterm-attention.json")
}

/// Individual WezTerm pane attention entry.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WezTermPaneState {
    pub pane_id: String,
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
}

/// Summary of panes reported by `$XDG_RUNTIME_DIR/wezterm-attention.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct WezTermAttentionSummary {
    pub total_panes: usize,
    pub blocked_panes: usize,
    pub error_panes: usize,
    pub panes: Vec<WezTermPaneState>,
}

/// Read `$XDG_RUNTIME_DIR/wezterm-attention.json` gracefully.
/// Missing files return an empty summary rather than failing hot paths.
pub fn read_wezterm_attention(path: &Path) -> Result<WezTermAttentionSummary, IngestError> {
    if !path.exists() {
        return Ok(WezTermAttentionSummary::default());
    }
    let raw = fs::read_to_string(path)?;
    if raw.trim().is_empty() {
        return Ok(WezTermAttentionSummary::default());
    }
    let val: Value = serde_json::from_str(&raw)?;
    Ok(parse_wezterm_attention_value(&val))
}

fn parse_wezterm_attention_value(val: &Value) -> WezTermAttentionSummary {
    let mut panes = Vec::new();
    match val {
        Value::Array(arr) => {
            for (idx, item) in arr.iter().enumerate() {
                if let Some(p) = extract_pane(idx.to_string(), item) {
                    panes.push(p);
                }
            }
        }
        Value::Object(map) => {
            if let Some(Value::Array(arr)) = map.get("panes") {
                for (idx, item) in arr.iter().enumerate() {
                    if let Some(p) = extract_pane(idx.to_string(), item) {
                        panes.push(p);
                    }
                }
            } else {
                for (k, v) in map {
                    if let Some(p) = extract_pane(k.clone(), v) {
                        panes.push(p);
                    }
                }
            }
        }
        _ => {}
    }

    let blocked_panes = panes
        .iter()
        .filter(|p| p.state.eq_ignore_ascii_case("blocked"))
        .count();
    let error_panes = panes
        .iter()
        .filter(|p| p.state.eq_ignore_ascii_case("error"))
        .count();

    WezTermAttentionSummary {
        total_panes: panes.len(),
        blocked_panes,
        error_panes,
        panes,
    }
}

fn extract_pane(fallback_id: String, val: &Value) -> Option<WezTermPaneState> {
    match val {
        Value::String(state) => Some(WezTermPaneState {
            pane_id: fallback_id,
            state: state.clone(),
            title: None,
            cwd: None,
        }),
        Value::Object(obj) => {
            let pane_id = obj
                .get("pane_id")
                .or_else(|| obj.get("id"))
                .map(|v| match v {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                })
                .unwrap_or(fallback_id);
            let state = obj
                .get("state")
                .or_else(|| obj.get("status"))
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_string();
            let title = obj
                .get("title")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let cwd = obj
                .get("cwd")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            Some(WezTermPaneState {
                pane_id,
                state,
                title,
                cwd,
            })
        }
        _ => None,
    }
}

// ============================================================================
// 1. Loopback OTLP HTTP/JSON Receiver (:4318)
// ============================================================================

/// Loopback OTLP HTTP/JSON server emitting parsed `TelemetryEvent`s over an mpsc channel.
pub struct OtlpHttpServer {
    listener: TcpListener,
    local_addr: SocketAddr,
}

impl OtlpHttpServer {
    /// Bind an OTLP HTTP/JSON listener strictly on loopback (`127.0.0.1` or `::1`).
    pub async fn bind(addr: SocketAddr) -> Result<Self, IngestError> {
        if !addr.ip().is_loopback() {
            return Err(IngestError::NonLoopbackBindForbidden(addr));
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

    /// Run the accept loop, pushing parsed `TelemetryEvent`s to `tx`.
    pub async fn serve(self, tx: mpsc::Sender<TelemetryEvent>) -> Result<(), IngestError> {
        loop {
            let (stream, _peer) = self.listener.accept().await?;
            let tx_clone = tx.clone();
            tokio::spawn(async move {
                if let Err(err) = handle_otlp_connection(stream, tx_clone).await {
                    warn!(error = %err, "OTLP HTTP connection error");
                }
            });
        }
    }
}

async fn handle_otlp_connection(
    mut stream: TcpStream,
    tx: mpsc::Sender<TelemetryEvent>,
) -> Result<(), IngestError> {
    let (method, path, body) = match read_http_request(&mut stream, MAX_OTLP_BODY_BYTES).await {
        Ok(Some(req)) => req,
        Ok(None) => return Ok(()),
        Err(status_msg) => {
            write_http_response(
                &mut stream,
                400,
                "Bad Request",
                &json!({"error": status_msg}).to_string(),
            )
            .await?;
            return Ok(());
        }
    };

    if method == "GET" && path == "/healthz" {
        write_http_response(&mut stream, 200, "OK", &json!({"ok": true}).to_string()).await?;
        return Ok(());
    }

    if method != "POST" {
        write_http_response(
            &mut stream,
            405,
            "Method Not Allowed",
            &json!({"error": "only POST /v1/{traces,logs,metrics} or GET /healthz allowed"})
                .to_string(),
        )
        .await?;
        return Ok(());
    }

    if !matches!(
        path.as_str(),
        "/v1/traces" | "/v1/logs" | "/v1/metrics" | "/v1/events"
    ) {
        write_http_response(
            &mut stream,
            404,
            "Not Found",
            &json!({"error": "unsupported OTLP endpoint"}).to_string(),
        )
        .await?;
        return Ok(());
    }

    let events = match parse_otlp_json_payload(&body) {
        Ok(evs) => evs,
        Err(err) => {
            write_http_response(
                &mut stream,
                400,
                "Bad Request",
                &json!({"error": format!("invalid OTLP JSON: {err}")}).to_string(),
            )
            .await?;
            return Ok(());
        }
    };

    let accepted = events.len();
    for ev in events {
        if tx.send(ev).await.is_err() {
            break;
        }
    }

    write_http_response(
        &mut stream,
        200,
        "OK",
        &json!({"partialSuccess": {}, "accepted": accepted}).to_string(),
    )
    .await?;
    Ok(())
}

/// Parse OTLP HTTP/JSON (`resourceSpans`, `resourceLogs`, `resourceMetrics`) or a direct
/// `TelemetryEvent` JSON object into canonical `TelemetryEvent`s.
pub fn parse_otlp_json_payload(body: &[u8]) -> Result<Vec<TelemetryEvent>, IngestError> {
    let root: Value = serde_json::from_slice(body)?;
    let mut out = Vec::new();

    if let Some(resource_spans) = root.get("resourceSpans").and_then(Value::as_array) {
        for rs in resource_spans {
            let res_attrs = extract_otlp_attributes(
                rs.get("resource")
                    .and_then(|r| r.get("attributes"))
                    .and_then(Value::as_array),
            );
            let default_source = res_attrs
                .get(TELEMETRY_SOURCE_ATTR)
                .or_else(|| res_attrs.get("service.name"))
                .and_then(Value::as_str)
                .unwrap_or("otlp.traces")
                .to_string();

            if let Some(scope_spans) = rs.get("scopeSpans").and_then(Value::as_array) {
                for ss in scope_spans {
                    if let Some(spans) = ss.get("spans").and_then(Value::as_array) {
                        for span in spans {
                            out.push(span_to_telemetry_event(span, &res_attrs, &default_source));
                        }
                    }
                }
            }
        }
    }

    if let Some(resource_logs) = root.get("resourceLogs").and_then(Value::as_array) {
        for rl in resource_logs {
            let res_attrs = extract_otlp_attributes(
                rl.get("resource")
                    .and_then(|r| r.get("attributes"))
                    .and_then(Value::as_array),
            );
            let default_source = res_attrs
                .get(TELEMETRY_SOURCE_ATTR)
                .or_else(|| res_attrs.get("service.name"))
                .and_then(Value::as_str)
                .unwrap_or("otlp.logs")
                .to_string();

            if let Some(scope_logs) = rl.get("scopeLogs").and_then(Value::as_array) {
                for sl in scope_logs {
                    if let Some(records) = sl.get("logRecords").and_then(Value::as_array) {
                        for rec in records {
                            out.push(log_to_telemetry_event(rec, &res_attrs, &default_source));
                        }
                    }
                }
            }
        }
    }

    if let Some(resource_metrics) = root.get("resourceMetrics").and_then(Value::as_array) {
        for rm in resource_metrics {
            let res_attrs = extract_otlp_attributes(
                rm.get("resource")
                    .and_then(|r| r.get("attributes"))
                    .and_then(Value::as_array),
            );
            let default_source = res_attrs
                .get(TELEMETRY_SOURCE_ATTR)
                .or_else(|| res_attrs.get("service.name"))
                .and_then(Value::as_str)
                .unwrap_or("otlp.metrics")
                .to_string();

            if let Some(scope_metrics) = rm.get("scopeMetrics").and_then(Value::as_array) {
                for sm in scope_metrics {
                    if let Some(metrics) = sm.get("metrics").and_then(Value::as_array) {
                        for metric in metrics {
                            let name = metric
                                .get("name")
                                .and_then(Value::as_str)
                                .unwrap_or("otlp.metric")
                                .to_string();
                            let ts = Utc::now().to_rfc3339();
                            let trace_id =
                                compute_idempotency_key(&name, None, &name, &default_source, &ts);
                            let mut attrs = res_attrs.clone();
                            attrs.insert("otlp.metric".to_string(), metric.clone());
                            let idempotency_key = compute_idempotency_key(
                                &trace_id,
                                None,
                                &name,
                                &default_source,
                                &ts,
                            );
                            out.push(TelemetryEvent {
                                idempotency_key,
                                trace_id,
                                span_id: None,
                                name,
                                source: default_source.clone(),
                                timestamp: ts,
                                attributes: attrs,
                            });
                        }
                    }
                }
            }
        }
    }

    if out.is_empty()
        && let Ok(direct) = serde_json::from_value::<TelemetryEvent>(root.clone())
    {
        out.push(direct);
    }

    Ok(out)
}

fn span_to_telemetry_event(
    span: &Value,
    resource_attrs: &BTreeMap<String, Value>,
    default_source: &str,
) -> TelemetryEvent {
    let mut attrs = resource_attrs.clone();
    let span_attrs = extract_otlp_attributes(span.get("attributes").and_then(Value::as_array));
    attrs.extend(span_attrs);

    let source = attrs
        .get(TELEMETRY_SOURCE_ATTR)
        .and_then(Value::as_str)
        .unwrap_or(default_source)
        .to_string();
    attrs
        .entry(TELEMETRY_SOURCE_ATTR.to_string())
        .or_insert_with(|| Value::String(source.clone()));

    let name = span
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("otlp.span")
        .to_string();
    let timestamp = unix_nano_to_rfc3339(span.get("startTimeUnixNano"));
    let span_id = span
        .get("spanId")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let trace_id = span
        .get("traceId")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| {
            compute_idempotency_key("otlp", span_id.as_deref(), &name, &source, &timestamp)
        });
    let idempotency_key =
        compute_idempotency_key(&trace_id, span_id.as_deref(), &name, &source, &timestamp);

    TelemetryEvent {
        idempotency_key,
        trace_id,
        span_id,
        name,
        source,
        timestamp,
        attributes: attrs,
    }
}

fn log_to_telemetry_event(
    rec: &Value,
    resource_attrs: &BTreeMap<String, Value>,
    default_source: &str,
) -> TelemetryEvent {
    let mut attrs = resource_attrs.clone();
    let log_attrs = extract_otlp_attributes(rec.get("attributes").and_then(Value::as_array));
    attrs.extend(log_attrs);
    if let Some(body) = rec.get("body").and_then(decode_otlp_any_value) {
        attrs.insert("log.body".to_string(), body);
    }

    let source = attrs
        .get(TELEMETRY_SOURCE_ATTR)
        .and_then(Value::as_str)
        .unwrap_or(default_source)
        .to_string();
    let name = rec
        .get("severityText")
        .and_then(Value::as_str)
        .map(|s| format!("otlp.log.{s}"))
        .unwrap_or_else(|| "otlp.log".to_string());
    let timestamp = unix_nano_to_rfc3339(rec.get("timeUnixNano"));
    let span_id = rec
        .get("spanId")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let trace_id = rec
        .get("traceId")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| {
            compute_idempotency_key("otlp-log", span_id.as_deref(), &name, &source, &timestamp)
        });
    let idempotency_key =
        compute_idempotency_key(&trace_id, span_id.as_deref(), &name, &source, &timestamp);

    TelemetryEvent {
        idempotency_key,
        trace_id,
        span_id,
        name,
        source,
        timestamp,
        attributes: attrs,
    }
}

fn unix_nano_to_rfc3339(val: Option<&Value>) -> String {
    let nanos = match val {
        Some(Value::String(s)) => s.parse::<i64>().ok(),
        Some(Value::Number(n)) => n.as_i64(),
        _ => None,
    };
    if let Some(ns) = nanos {
        let secs = ns / 1_000_000_000;
        let sub_ns = u32::try_from(ns.rem_euclid(1_000_000_000)).unwrap_or(0);
        if let Some(dt) = DateTime::<Utc>::from_timestamp(secs, sub_ns) {
            return dt.to_rfc3339();
        }
    }
    Utc::now().to_rfc3339()
}

fn extract_otlp_attributes(arr: Option<&Vec<Value>>) -> BTreeMap<String, Value> {
    let mut map = BTreeMap::new();
    let Some(items) = arr else {
        return map;
    };
    for kv in items {
        if let Some(key) = kv.get("key").and_then(Value::as_str)
            && let Some(decoded) = kv.get("value").and_then(decode_otlp_any_value)
        {
            map.insert(key.to_string(), decoded);
        }
    }
    map
}

fn decode_otlp_any_value(val: &Value) -> Option<Value> {
    let obj = val.as_object()?;
    if let Some(s) = obj.get("stringValue").and_then(Value::as_str) {
        return Some(Value::String(s.to_string()));
    }
    if let Some(b) = obj.get("boolValue").and_then(Value::as_bool) {
        return Some(Value::Bool(b));
    }
    if let Some(i) = obj.get("intValue") {
        if let Some(n) = i.as_i64() {
            return Some(json!(n));
        }
        if let Some(s) = i.as_str()
            && let Ok(n) = s.parse::<i64>()
        {
            return Some(json!(n));
        }
    }
    if let Some(d) = obj.get("doubleValue").and_then(Value::as_f64) {
        return Some(json!(d));
    }
    if let Some(arr) = obj
        .get("arrayValue")
        .and_then(|a| a.get("values"))
        .and_then(Value::as_array)
    {
        let items: Vec<Value> = arr.iter().filter_map(decode_otlp_any_value).collect();
        return Some(Value::Array(items));
    }
    if let Some(kvs) = obj
        .get("kvlistValue")
        .and_then(|k| k.get("values"))
        .and_then(Value::as_array)
    {
        let nested = extract_otlp_attributes(Some(kvs));
        let mut map = serde_json::Map::new();
        for (k, v) in nested {
            map.insert(k, v);
        }
        return Some(Value::Object(map));
    }
    None
}

async fn read_http_request(
    stream: &mut TcpStream,
    max_body_bytes: usize,
) -> Result<Option<(String, String, Vec<u8>)>, String> {
    let mut buf = Vec::with_capacity(2048);
    let mut tmp = [0u8; 4096];
    let header_end = loop {
        let n = stream
            .read(&mut tmp)
            .await
            .map_err(|e| format!("read header: {e}"))?;
        if n == 0 {
            if buf.is_empty() {
                return Ok(None);
            }
            return Err("unexpected EOF before HTTP header end".to_string());
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = find_header_end(&buf) {
            break pos;
        }
        if buf.len() > 64 * 1024 {
            return Err("HTTP headers exceed 64KiB".to_string());
        }
    };

    let header_str = std::str::from_utf8(&buf[..header_end])
        .map_err(|_| "invalid UTF-8 in HTTP headers".to_string())?;
    let mut lines = header_str.split("\r\n");
    let request_line = lines
        .next()
        .ok_or_else(|| "empty request line".to_string())?;
    let mut parts = request_line.split_whitespace();
    let method = parts
        .next()
        .ok_or_else(|| "missing HTTP method".to_string())?
        .to_string();
    let raw_path = parts
        .next()
        .ok_or_else(|| "missing HTTP path".to_string())?;
    let path = raw_path.split('?').next().unwrap_or(raw_path).to_string();

    let mut content_length: usize = 0;
    for line in lines {
        if let Some((k, v)) = line.split_once(':')
            && k.trim().eq_ignore_ascii_case("content-length")
        {
            content_length = v
                .trim()
                .parse::<usize>()
                .map_err(|_| "invalid Content-Length".to_string())?;
        }
    }

    if content_length > max_body_bytes {
        return Err(format!(
            "request body {content_length} exceeds max {max_body_bytes} bytes"
        ));
    }

    let body_start = header_end + 4;
    let mut body = buf[body_start..].to_vec();
    while body.len() < content_length {
        let n = stream
            .read(&mut tmp)
            .await
            .map_err(|e| format!("read body: {e}"))?;
        if n == 0 {
            return Err("unexpected EOF while reading HTTP body".to_string());
        }
        body.extend_from_slice(&tmp[..n]);
    }
    body.truncate(content_length);

    Ok(Some((method, path, body)))
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

async fn write_http_response(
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

// ============================================================================
// 2. Strict `0600` Unix Domain Socket Control Server & Client
// ============================================================================

/// Single-line NDJSON UDS request matching `docs/references/bridge-protocol.md` Section 3.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum UdsRequest {
    Statusline,
    Hook {
        event: String,
        #[serde(default)]
        payload: Value,
    },
    Digest {
        #[serde(default)]
        out_path: Option<String>,
    },
    RenderMd {
        request: Value,
    },
    Health,
    Ingest {
        event: TelemetryEvent,
    },
}

/// Strict `0600` Unix Domain Socket NDJSON server.
pub struct UdsServer {
    listener: UnixListener,
    socket_path: PathBuf,
}

impl UdsServer {
    /// Bind a Unix Domain Socket at `socket_path` and immediately enforce `0600` permissions.
    pub fn bind(socket_path: &Path) -> Result<Self, IngestError> {
        if let Some(parent) = socket_path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        if socket_path.exists() {
            fs::remove_file(socket_path)?;
        }
        let listener = UnixListener::bind(socket_path)?;
        fs::set_permissions(socket_path, fs::Permissions::from_mode(0o600))?;
        Ok(Self {
            listener,
            socket_path: socket_path.to_path_buf(),
        })
    }

    #[must_use]
    pub fn socket_path(&self) -> &Path {
        &self.socket_path
    }

    /// Serve NDJSON requests concurrently, invoking `handler` for each decoded `UdsRequest`.
    pub async fn serve<F, Fut>(self, handler: F) -> Result<(), IngestError>
    where
        F: Fn(UdsRequest) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Value> + Send + 'static,
    {
        let handler = Arc::new(handler);
        loop {
            let (stream, _addr) = self.listener.accept().await?;
            let h = Arc::clone(&handler);
            tokio::spawn(async move {
                if let Err(err) = handle_uds_connection(stream, h).await {
                    warn!(error = %err, "UDS connection error");
                }
            });
        }
    }
}

async fn handle_uds_connection<F, Fut>(
    stream: UnixStream,
    handler: Arc<F>,
) -> Result<(), IngestError>
where
    F: Fn(UdsRequest) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Value> + Send + 'static,
{
    let (read_half, mut write_half) = stream.into_split();
    let mut reader = BufReader::new(read_half);
    let mut line = String::new();

    let bytes = reader.read_line(&mut line).await?;
    if bytes == 0 {
        return Ok(());
    }
    if bytes > MAX_UDS_LINE_BYTES {
        let resp = json!({"ok": false, "error": "request line exceeds max frame size"});
        let mut out = serde_json::to_string(&resp)?;
        out.push('\n');
        write_half.write_all(out.as_bytes()).await?;
        return Ok(());
    }

    let response = match serde_json::from_str::<UdsRequest>(line.trim()) {
        Ok(req) => handler(req).await,
        Err(err) => json!({"ok": false, "error": format!("invalid UDS NDJSON request: {err}")}),
    };

    let mut out = serde_json::to_string(&response)?;
    out.push('\n');
    write_half.write_all(out.as_bytes()).await?;
    write_half.flush().await?;
    Ok(())
}

/// Ultra-fast synchronous NDJSON UDS round-trip for sub-5ms `observerd statusline`
/// (avoids booting an async runtime in the CLI hot path).
pub fn uds_request_sync(
    socket_path: &Path,
    request: &UdsRequest,
    timeout: Duration,
) -> Result<Value, IngestError> {
    let mut stream = StdUnixStream::connect(socket_path)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;

    let mut line = serde_json::to_string(request)?;
    line.push('\n');
    stream.write_all(line.as_bytes())?;
    stream.flush()?;

    let mut reader = StdBufReader::new(stream);
    let mut resp_line = String::new();
    let n = reader.read_line(&mut resp_line)?;
    if n == 0 {
        return Err(IngestError::Protocol(
            "empty EOF from UDS server".to_string(),
        ));
    }
    let val: Value = serde_json::from_str(resp_line.trim())?;
    Ok(val)
}

/// Async NDJSON UDS client round-trip.
pub async fn uds_request_async(
    socket_path: &Path,
    request: &UdsRequest,
    timeout: Duration,
) -> Result<Value, IngestError> {
    let res = tokio::time::timeout(timeout, async {
        let stream = UnixStream::connect(socket_path).await?;
        let (read_half, mut write_half) = stream.into_split();
        let mut line = serde_json::to_string(request)?;
        line.push('\n');
        write_half.write_all(line.as_bytes()).await?;
        write_half.flush().await?;

        let mut reader = BufReader::new(read_half);
        let mut resp_line = String::new();
        let n = reader.read_line(&mut resp_line).await?;
        if n == 0 {
            return Err(IngestError::Protocol(
                "empty EOF from UDS server".to_string(),
            ));
        }
        let val: Value = serde_json::from_str(resp_line.trim())?;
        Ok::<Value, IngestError>(val)
    })
    .await;

    match res {
        Ok(inner) => inner,
        Err(_) => Err(IngestError::Protocol(format!(
            "UDS request timed out after {}ms",
            timeout.as_millis()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{IpAddr, Ipv4Addr};
    use tempfile::tempdir;

    #[tokio::test]
    async fn otlp_rejects_non_loopback_bind() {
        let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 4318);
        assert!(matches!(
            OtlpHttpServer::bind(addr).await,
            Err(IngestError::NonLoopbackBindForbidden(_))
        ));
    }

    #[test]
    fn parses_otlp_resource_spans_json() {
        let payload = json!({
            "resourceSpans": [{
                "resource": {
                    "attributes": [
                        {"key": "service.name", "value": {"stringValue": "agy.server"}}
                    ]
                },
                "scopeSpans": [{
                    "spans": [{
                        "traceId": "0102030405060708090a0b0c0d0e0f10",
                        "spanId": "0102030405060708",
                        "name": "gen_ai.chat",
                        "startTimeUnixNano": "1735516800000000000",
                        "attributes": [
                            {"key": "agy.synthetic.hypothesis", "value": {"boolValue": true}},
                            {"key": "agy.worker.turns", "value": {"intValue": "26"}},
                            {"key": "gen_ai.prompt", "value": {"stringValue": "secret"}}
                        ]
                    }]
                }]
            }]
        });
        let events = parse_otlp_json_payload(&serde_json::to_vec(&payload).unwrap()).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].source, "agy.server");
        assert!(events[0].is_synthetic_hypothesis());
        assert_eq!(
            events[0].attributes.get("agy.worker.turns"),
            Some(&json!(26))
        );
    }

    #[test]
    fn reads_wezterm_attention_json_shapes() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("wezterm-attention.json");
        fs::write(
            &path,
            serde_json::to_string(&json!({
                "panes": [
                    {"pane_id": "1", "state": "blocked", "title": "agy"},
                    {"pane_id": "2", "state": "error", "title": "tests"},
                    {"pane_id": "3", "state": "ok", "title": "nvim"}
                ]
            }))
            .unwrap(),
        )
        .unwrap();

        let summary = read_wezterm_attention(&path).expect("read");
        assert_eq!(summary.total_panes, 3);
        assert_eq!(summary.blocked_panes, 1);
        assert_eq!(summary.error_panes, 1);
    }

    #[tokio::test]
    async fn uds_server_enforces_0600_mode_and_round_trips() {
        let dir = tempdir().expect("tempdir");
        let sock = dir.path().join("observerd.sock");
        let server = UdsServer::bind(&sock).expect("bind uds");
        let mode = fs::metadata(&sock).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);

        let handle = tokio::spawn(async move {
            let _ = server
                .serve(|req| async move {
                    match req {
                        UdsRequest::Statusline => {
                            json!({"ok": true, "text": "observerd: ok | turns=0/25 | drops=0 | soak=0"})
                        }
                        _ => json!({"ok": true}),
                    }
                })
                .await;
        });

        let resp = uds_request_async(&sock, &UdsRequest::Statusline, Duration::from_secs(1))
            .await
            .expect("uds round-trip");
        assert_eq!(resp["ok"], json!(true));
        handle.abort();
    }
}
