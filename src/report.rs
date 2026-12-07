//! Turn samples into "1% of the limit ≈ N tokens".
//!
//! Consecutive samples are paired. A pair counts only when it is clean:
//! - the later sample's tokens cover exactly the gap since the earlier one (`since == prev.ts`),
//! - same account and same rate-limit tier (a ratio must never mix plans),
//! - both have the window's percentage, and the window did not reset in between,
//! - the percentage did not go down.
//!
//! A pair whose percentage rose while this machine spent no tokens was used elsewhere (another
//! machine, claude.ai) and is set aside, so it cannot distort the ratio.

use crate::sample::Sample;
use crate::tokens::{ByModel, ModelTotals, grand_total};
use jiff::{Timestamp, Unit};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Window {
    FiveHour,
    SevenDay,
}

/// One limit window (one reset time) of one account + tier.
#[derive(Debug, Clone, Default, Serialize)]
pub struct WindowRow {
    /// Reset time rounded to the minute (the server's value jitters by microseconds).
    pub resets_at: String,
    /// Percentage points used inside the clean pairs.
    pub pct: f64,
    pub tokens: ByModel,
    pub pairs: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct GroupReport {
    pub account: String,
    pub tier: String,
    pub plan: String,
    pub windows: Vec<WindowRow>,
    /// Pairs set aside: percentage rose with no local tokens (used elsewhere).
    pub used_elsewhere: usize,
    /// Pairs set aside: a sample missing in between, a reset, an account or tier switch.
    pub skipped: usize,
}

impl WindowRow {
    pub fn totals(&self) -> ModelTotals {
        grand_total(&self.tokens)
    }
}

impl GroupReport {
    /// All windows together.
    pub fn overall(&self) -> WindowRow {
        let mut all = WindowRow { resets_at: "all".into(), ..Default::default() };
        for w in &self.windows {
            all.pct += w.pct;
            all.pairs += w.pairs;
            for (m, t) in &w.tokens {
                let e = all.tokens.entry(m.clone()).or_default();
                e.channels.add(&t.channels);
                e.messages += t.messages;
            }
        }
        all
    }
}

fn round_minute(s: &str) -> Option<String> {
    s.parse::<Timestamp>().ok()?.round(Unit::Minute).ok().map(|t| t.to_string())
}

/// Resets this close are the same window: the reported time jitters, and the statusline and the
/// API may disagree by a few seconds.
const SAME_WINDOW_SECS: i64 = 120;

fn secs(rfc3339: &str) -> Option<i64> {
    rfc3339.parse::<Timestamp>().ok().map(|t| t.as_second())
}

fn pick(s: &Sample, w: Window) -> Option<(f64, String)> {
    let win = match w {
        Window::FiveHour => s.five_hour.as_ref()?,
        Window::SevenDay => s.seven_day.as_ref()?,
    };
    Some((win.pct, round_minute(win.resets_at.as_deref()?)?))
}

fn same_window(a: &str, b: &str) -> bool {
    matches!((secs(a), secs(b)), (Some(x), Some(y)) if (x - y).abs() <= SAME_WINDOW_SECS)
}

fn label(v: &Option<String>) -> String {
    v.clone().unwrap_or_else(|| "unknown".into())
}

/// Build one report per (account, tier), in order of first appearance.
pub fn build(samples: &[Sample], w: Window) -> Vec<GroupReport> {
    let mut sorted: Vec<&Sample> = samples.iter().collect();
    sorted.sort_by(|a, b| a.ts.cmp(&b.ts));
    let mut groups: Vec<GroupReport> = Vec::new();
    let mut rows: Vec<BTreeMap<String, WindowRow>> = Vec::new();

    for pair in sorted.windows(2) {
        let (prev, cur) = (pair[0], pair[1]);
        let key = (label(&cur.account), label(&cur.tier));
        let gi = match groups.iter().position(|g| (g.account.clone(), g.tier.clone()) == key) {
            Some(i) => i,
            None => {
                groups.push(GroupReport { account: key.0.clone(), tier: key.1.clone(), plan: label(&cur.plan), ..Default::default() });
                rows.push(BTreeMap::new());
                groups.len() - 1
            }
        };
        let g = &mut groups[gi];
        let same_owner = prev.account == cur.account && prev.tier == cur.tier;
        let contiguous = cur.since.as_deref() == Some(prev.ts.as_str());
        let (Some((p0, r0)), Some((p1, r1))) = (pick(prev, w), pick(cur, w)) else {
            g.skipped += 1;
            continue;
        };
        if !same_owner || !contiguous || !same_window(&r0, &r1) || p1 < p0 {
            g.skipped += 1;
            continue;
        }
        let local = grand_total(&cur.tokens);
        if local.channels.is_zero() {
            if p1 > p0 {
                g.used_elsewhere += 1;
            }
            continue;
        }
        // File the pair under the row of this window, even if its reset time jittered a little.
        let key = rows[gi].keys().find(|k| same_window(k, &r1)).cloned().unwrap_or(r1);
        let row = rows[gi].entry(key.clone()).or_insert_with(|| WindowRow { resets_at: key, ..Default::default() });
        row.pct += p1 - p0;
        row.pairs += 1;
        for (m, t) in &cur.tokens {
            let e = row.tokens.entry(m.clone()).or_default();
            e.channels.add(&t.channels);
            e.messages += t.messages;
        }
    }
    for (g, r) in groups.iter_mut().zip(rows) {
        g.windows = r.into_values().collect();
    }
    groups
}
