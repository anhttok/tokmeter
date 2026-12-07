//! Limit percentages taken from Claude Code's statusline input ("tap").
//!
//! Claude Code pipes a JSON object to the statusline command on every refresh; for Pro/Max/Team
//! logins it holds `rate_limits.five_hour` / `seven_day` with `used_percentage` (0–100, decimal)
//! and `resets_at` (unix seconds). `tokmeter tap` reads that JSON from stdin and saves the
//! windows to `tap.json`; `sample` uses them while fresh, so it needs no extra API call (the
//! usage endpoint answers 429 often when other tools poll it too).

use crate::limits::usage_api::{Limits, Window};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What `tap` saves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tapped {
    /// Unix seconds when the statusline JSON was read.
    pub at: i64,
    pub limits: Limits,
}

fn window(v: &Value, name: &str) -> Option<Window> {
    let w = v.get("rate_limits")?.get(name)?;
    let pct = w.get("used_percentage")?.as_f64().filter(|p| p.is_finite())?;
    let resets_at = w
        .get("resets_at")
        .and_then(Value::as_i64)
        .and_then(|s| Timestamp::from_second(s).ok())
        .map(|t| t.to_string());
    Some(Window { pct, resets_at })
}

/// Limits in a statusline JSON, or `None` when it carries no rate-limit window.
pub fn parse_statusline(json: &str) -> Option<Limits> {
    let v: Value = serde_json::from_str(json).ok()?;
    let limits = Limits { five_hour: window(&v, "five_hour"), seven_day: window(&v, "seven_day") };
    (limits.five_hour.is_some() || limits.seven_day.is_some()).then_some(limits)
}

/// The tapped limits when taken at most `max_age_secs` ago.
pub fn fresh(tapped: Option<Tapped>, now_unix: i64, max_age_secs: i64) -> Option<Limits> {
    tapped.filter(|t| (0..=max_age_secs).contains(&(now_unix - t.at))).map(|t| t.limits)
}
