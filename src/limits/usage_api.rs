//! The account's limit percentages from `GET api.anthropic.com/api/oauth/usage`.
//!
//! Undocumented endpoint used by Claude Code itself and by CodexBar, burnrate, clauth and
//! others, so parsing is tolerant: for each window it takes `utilization_precise`, then
//! `utilization`, then the matching `limits[]` entry (`percent_precise`, then `percent`).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

pub const USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";

/// One limit window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Window {
    /// Percent used, 0–100 (one decimal when the server gives it).
    pub pct: f64,
    /// When the window resets, RFC 3339 as sent by the server.
    pub resets_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Limits {
    pub five_hour: Option<Window>,
    pub seven_day: Option<Window>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum UsageError {
    /// 401: token expired; Claude Code refreshes it the next time it runs.
    Expired,
    /// 403: token lacks the usage scope.
    Forbidden,
    /// 429: back off for this many seconds (server's Retry-After, else a default).
    RateLimited { retry_after_secs: u64 },
    Http(u16),
    Network(String),
    BadBody(String),
}

impl std::fmt::Display for UsageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Expired => write!(f, "token expired (Claude Code refreshes it on its next run)"),
            Self::Forbidden => write!(f, "token not allowed to read usage (run `claude auth login`)"),
            Self::RateLimited { retry_after_secs } => write!(f, "rate limited, retry after {retry_after_secs}s"),
            Self::Http(s) => write!(f, "usage endpoint answered HTTP {s}"),
            Self::Network(e) => write!(f, "network error: {e}"),
            Self::BadBody(e) => write!(f, "unexpected usage response: {e}"),
        }
    }
}

const DEFAULT_RETRY_SECS: u64 = 600;
/// The server answers back-to-back calls with 429 and `Retry-After: 0`; wait at least this long.
const MIN_RETRY_SECS: u64 = 60;

fn num(v: &Value) -> Option<f64> {
    v.as_f64().filter(|x| x.is_finite())
}

/// Window from a top-level object (`five_hour`, `seven_day`), falling back to `limits[kind]`.
fn window(body: &Value, top: &str, limits_kind: &str) -> Option<Window> {
    if let Some(o) = body.get(top).filter(|o| o.is_object()) {
        let pct = o.get("utilization_precise").and_then(num).or_else(|| o.get("utilization").and_then(num));
        if let Some(pct) = pct {
            let resets_at = o.get("resets_at").and_then(Value::as_str).map(str::to_owned);
            return Some(Window { pct, resets_at });
        }
    }
    let entry = body.get("limits")?.as_array()?.iter().find(|e| e.get("kind").and_then(Value::as_str) == Some(limits_kind))?;
    let pct = entry.get("percent_precise").and_then(num).or_else(|| entry.get("percent").and_then(num))?;
    let resets_at = entry.get("resets_at").and_then(Value::as_str).map(str::to_owned);
    Some(Window { pct, resets_at })
}

/// Parse a usage response body.
pub fn parse_body(body: &str) -> Result<Limits, UsageError> {
    let v: Value = serde_json::from_str(body).map_err(|e| UsageError::BadBody(e.to_string()))?;
    let limits = Limits { five_hour: window(&v, "five_hour", "session"), seven_day: window(&v, "seven_day", "weekly_all") };
    if limits.five_hour.is_none() && limits.seven_day.is_none() {
        return Err(UsageError::BadBody("no five_hour / seven_day window".into()));
    }
    Ok(limits)
}

/// Retry-After in seconds, at least `MIN_RETRY_SECS` (only the delta-seconds form; an HTTP
/// date falls back to the default).
pub fn retry_after_secs(header: Option<&str>) -> u64 {
    header.and_then(|h| h.trim().parse::<u64>().ok()).unwrap_or(DEFAULT_RETRY_SECS).max(MIN_RETRY_SECS)
}

/// Map an HTTP answer to limits or an error.
pub fn interpret(status: u16, retry_after: Option<&str>, body: &str) -> Result<Limits, UsageError> {
    match status {
        200 => parse_body(body),
        401 => Err(UsageError::Expired),
        403 => Err(UsageError::Forbidden),
        429 => Err(UsageError::RateLimited { retry_after_secs: retry_after_secs(retry_after) }),
        s => Err(UsageError::Http(s)),
    }
}

/// Call the endpoint once.
pub fn fetch(access_token: &str) -> Result<Limits, UsageError> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .http_status_as_error(false)
        .build()
        .into();
    let mut resp = agent
        .get(USAGE_URL)
        .header("Authorization", &format!("Bearer {access_token}"))
        .header("anthropic-beta", "oauth-2025-04-20")
        .header("Accept", "application/json")
        .header("User-Agent", concat!("tokmeter/", env!("CARGO_PKG_VERSION")))
        .call()
        .map_err(|e| UsageError::Network(e.to_string()))?;
    let status = resp.status().as_u16();
    let retry_after = resp.headers().get("retry-after").and_then(|h| h.to_str().ok()).map(str::to_owned);
    let body = resp.body_mut().read_to_string().map_err(|e| UsageError::Network(e.to_string()))?;
    interpret(status, retry_after.as_deref(), &body)
}
