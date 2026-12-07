//! One transcript line → zero or more usage records.
//!
//! Kept: `type == "assistant"` lines with a `message.usage` object and a real model
//! (not `<synthetic>`), skipping API error lines. Advisor iterations
//! (`usage.iterations[]` with `type == "advisor_message"`) become their own records under
//! their own model, as t3code does.

use crate::tokens::Channels;
use memchr::memmem;
use serde::Deserialize;

const SYNTHETIC_MODEL: &str = "<synthetic>";

/// Usage of one API message (or one advisor iteration of it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageRecord {
    /// Dedupe key; `None` when the line has no id at all (then it is counted as is).
    pub key: Option<String>,
    pub model: String,
    /// RFC 3339 timestamp of the line, as written by Claude Code.
    pub timestamp: String,
    pub channels: Channels,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Line {
    #[serde(rename = "type")]
    kind: Option<String>,
    timestamp: Option<String>,
    request_id: Option<String>,
    session_id: Option<String>,
    is_api_error_message: Option<bool>,
    message: Option<Message>,
}

#[derive(Deserialize)]
struct Message {
    id: Option<String>,
    model: Option<String>,
    usage: Option<RawUsage>,
}

/// Field names shared by the message usage and by each advisor iteration.
#[derive(Deserialize, Default)]
struct RawUsage {
    #[serde(rename = "type")]
    kind: Option<String>,
    model: Option<String>,
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cache_read_input_tokens: Option<u64>,
    cache_creation_input_tokens: Option<u64>,
    cache_creation: Option<CacheCreation>,
    iterations: Option<Vec<RawUsage>>,
}

#[derive(Deserialize)]
struct CacheCreation {
    ephemeral_5m_input_tokens: Option<u64>,
    ephemeral_1h_input_tokens: Option<u64>,
}

impl RawUsage {
    /// Cache writes split by TTL when reported; otherwise all of them count as 5-minute writes.
    fn channels(&self) -> Channels {
        let write_total = self.cache_creation_input_tokens.unwrap_or(0);
        let (w5m, w1h) = match &self.cache_creation {
            Some(c) => {
                let w1h = c.ephemeral_1h_input_tokens.unwrap_or(0);
                let w5m = c.ephemeral_5m_input_tokens.unwrap_or(write_total.saturating_sub(w1h));
                (w5m, w1h)
            }
            None => (write_total, 0),
        };
        Channels {
            input: self.input_tokens.unwrap_or(0),
            output: self.output_tokens.unwrap_or(0),
            cache_read: self.cache_read_input_tokens.unwrap_or(0),
            cache_write_5m: w5m,
            cache_write_1h: w1h,
        }
    }
}

/// Cheap check before JSON parsing: only assistant lines carrying usage can matter.
pub fn may_hold_usage(line: &[u8]) -> bool {
    memmem::find(line, b"\"usage\"").is_some() && memmem::find(line, b"\"assistant\"").is_some()
}

/// Dedupe key. `message.id` first: one API response has one id, so every repeated line of it
/// (content blocks, sidechain replays) collapses to one message. Without it, `requestId`;
/// without both, session + timestamp (ccusage's fallback for requestless lines).
fn dedupe_key(message_id: Option<&str>, line: &Line) -> Option<String> {
    let nonempty = |s: &Option<String>| s.as_deref().filter(|v| !v.is_empty()).map(str::to_owned);
    if let Some(id) = message_id.filter(|v| !v.is_empty()) {
        return Some(format!("m:{id}"));
    }
    if let Some(req) = nonempty(&line.request_id) {
        return Some(format!("r:{req}"));
    }
    match (nonempty(&line.session_id), nonempty(&line.timestamp)) {
        (Some(s), Some(t)) => Some(format!("s:{s}:{t}")),
        _ => None,
    }
}

/// Parse one line. Malformed or irrelevant lines give an empty vector.
pub fn parse_line(line: &str) -> Vec<UsageRecord> {
    if !may_hold_usage(line.as_bytes()) {
        return Vec::new();
    }
    let Ok(parsed) = serde_json::from_str::<Line>(line) else {
        return Vec::new();
    };
    if parsed.kind.as_deref() != Some("assistant") || parsed.is_api_error_message == Some(true) {
        return Vec::new();
    }
    let Some(message) = &parsed.message else { return Vec::new() };
    let Some(usage) = &message.usage else { return Vec::new() };
    let Some(timestamp) = parsed.timestamp.clone() else { return Vec::new() };
    let model = message.model.clone().unwrap_or_default();
    if model.is_empty() || model == SYNTHETIC_MODEL {
        return Vec::new();
    }

    let key = dedupe_key(message.id.as_deref(), &parsed);
    let mut out = vec![UsageRecord { key: key.clone(), model, timestamp: timestamp.clone(), channels: usage.channels() }];
    for (i, it) in usage.iterations.iter().flatten().enumerate() {
        if it.kind.as_deref() != Some("advisor_message") {
            continue;
        }
        let Some(m) = it.model.clone().filter(|m| !m.is_empty() && m != SYNTHETIC_MODEL) else { continue };
        out.push(UsageRecord {
            key: key.as_ref().map(|k| format!("{k}:advisor:{i}")),
            model: m,
            timestamp: timestamp.clone(),
            channels: it.channels(),
        });
    }
    out
}
