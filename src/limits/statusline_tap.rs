//! Limit percentages taken from Claude Code's statusline input ("tap").
//!
//! Claude Code pipes a JSON object to the statusline command on every refresh; for Pro/Max/Team
//! logins it holds `rate_limits.five_hour` / `seven_day` with `used_percentage` (0–100, decimal)
//! and `resets_at` (unix seconds). `tokmeter tap` reads that JSON from stdin and saves the
//! windows to `tap.json`; `sample` uses them while fresh, so it needs no extra API call (the
//! usage endpoint answers 429 often when other tools poll it too).
//!
//! Seen on real input (2026-12): a refresh may carry only one window, or none at all, so each
//! window is kept with its own read time and a refresh never erases the other window.
//! Idle sessions keep refreshing with the percentages of their LAST turn, so a refresh can be
//! stale: within one reset window usage only rises, so the highest reading wins, and a reading
//! for an older window is ignored. Assumes one Claude account per machine.

use crate::limits::usage_api::{Limits, Window};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One window and when it was read (unix seconds).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TappedWindow {
    pub at: i64,
    #[serde(flatten)]
    pub window: Window,
}

/// What `tap` saves: the latest reading of each window.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Tapped {
    pub five_hour: Option<TappedWindow>,
    pub seven_day: Option<TappedWindow>,
}

impl Tapped {
    /// `prev` updated with the windows read at `now`. Per window: a missing reading keeps the
    /// old one; a newer reset (new window) replaces it; an older reset (stale idle session) is
    /// ignored; in the same window only a higher percentage counts as a new reading. Idle sessions
    /// repeat their last value every refresh, so an unchanged value must age out: then `sample`
    /// asks the API, which also sees usage from other machines and claude.ai.
    pub fn merge(prev: Option<Tapped>, now: i64, new: Limits) -> Tapped {
        let prev = prev.unwrap_or_default();
        Tapped { five_hour: pick(prev.five_hour, new.five_hour, now), seven_day: pick(prev.seven_day, new.seven_day, now) }
    }
}

/// Resets within this many seconds are the same window (the reported time jitters).
const SAME_WINDOW_SECS: i64 = 120;

fn reset_secs(w: &Window) -> Option<i64> {
    w.resets_at.as_deref()?.parse::<Timestamp>().ok().map(|t| t.as_second())
}

fn pick(old: Option<TappedWindow>, new: Option<Window>, now: i64) -> Option<TappedWindow> {
    let Some(new) = new else { return old };
    let fresh = Some(TappedWindow { at: now, window: new.clone() });
    let Some(old) = old else { return fresh };
    match (reset_secs(&old.window), reset_secs(&new)) {
        (Some(o), Some(n)) if n > o + SAME_WINDOW_SECS => fresh,
        (Some(o), Some(n)) if n < o - SAME_WINDOW_SECS => Some(old),
        _ if new.pct > old.window.pct => Some(TappedWindow { at: now, window: Window { pct: new.pct, resets_at: old.window.resets_at } }),
        _ => Some(old),
    }
}

fn window(v: &Value, name: &str) -> Option<Window> {
    let w = v.get("rate_limits")?.get(name)?;
    let pct = w.get("used_percentage")?.as_f64().filter(|p| p.is_finite())?;
    let resets_at = w.get("resets_at").and_then(Value::as_i64).and_then(|s| Timestamp::from_second(s).ok()).map(|t| t.to_string());
    Some(Window { pct, resets_at })
}

/// Limits in a statusline JSON, or `None` when it carries no rate-limit window.
pub fn parse_statusline(json: &str) -> Option<Limits> {
    let v: Value = serde_json::from_str(json).ok()?;
    let limits = Limits { five_hour: window(&v, "five_hour"), seven_day: window(&v, "seven_day") };
    (limits.five_hour.is_some() || limits.seven_day.is_some()).then_some(limits)
}

/// The tapped windows read at most `max_age_secs` ago and not yet reset; `None` when none is left.
pub fn fresh(tapped: Option<Tapped>, now_unix: i64, max_age_secs: i64) -> Option<Limits> {
    let t = tapped?;
    let live = |w: &TappedWindow| (0..=max_age_secs).contains(&(now_unix - w.at)) && reset_secs(&w.window).is_none_or(|r| r > now_unix);
    let keep = |w: Option<TappedWindow>| w.filter(live).map(|w| w.window);
    let limits = Limits { five_hour: keep(t.five_hour), seven_day: keep(t.seven_day) };
    (limits.five_hour.is_some() || limits.seven_day.is_some()).then_some(limits)
}
