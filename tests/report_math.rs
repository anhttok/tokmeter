//! The "1% ≈ N tokens" math, told as stories over hand-made samples.

use tokmeter::limits::usage_api::Window as Pct;
use tokmeter::report::{Window, build};
use tokmeter::sample::Sample;
use tokmeter::tokens::{ByModel, Channels, ModelTotals};

const RESET: &str = "2026-12-07T10:10:00.075213+00:00";
const OPUS: &str = "claude-opus-5-5";

fn minute(m: u32) -> String {
    format!("2026-12-07T06:{m:02}:00Z")
}

fn tokens(output: u64, cache_read: u64) -> ByModel {
    let mut b = ByModel::new();
    if output + cache_read > 0 {
        b.insert(OPUS.into(), ModelTotals { channels: Channels { output, cache_read, ..Default::default() }, messages: 1 });
    }
    b
}

/// A sample at minute `m` (previous one at `m - 5`), 5-hour window at `pct`.
fn sample(m: u32, pct: f64, output: u64, cache_read: u64) -> Sample {
    Sample {
        ts: minute(m),
        since: if m == 0 { None } else { Some(minute(m - 5)) },
        account: Some("acc-1".into()),
        tier: Some("default_claude_max_5x".into()),
        plan: Some("max".into()),
        five_hour: Some(Pct { pct, resets_at: Some(RESET.into()) }),
        tokens: tokens(output, cache_read),
        ..Default::default()
    }
}

#[test]
fn percentage_points_and_tokens_add_up_over_clean_intervals() {
    let samples = vec![sample(0, 10.0, 0, 0), sample(5, 11.0, 1000, 50_000), sample(10, 13.0, 3000, 150_000)];
    let g = &build(&samples, Window::FiveHour)[0];
    assert_eq!(g.windows.len(), 1);
    let w = &g.windows[0];
    assert!((w.pct - 3.0).abs() < 1e-9);
    assert_eq!(w.totals().channels.output, 4000);
    assert_eq!(w.totals().channels.cache_read, 200_000);
    assert_eq!(w.pairs, 2);
}

#[test]
fn reset_times_that_jitter_by_microseconds_count_as_the_same_window() {
    let mut b = sample(5, 12.0, 100, 0);
    b.five_hour.as_mut().unwrap().resets_at = Some("2026-12-07T10:09:59.594775+00:00".into());
    let g = &build(&[sample(0, 10.0, 0, 0), b], Window::FiveHour)[0];
    assert_eq!(g.windows.len(), 1);
    assert!((g.windows[0].pct - 2.0).abs() < 1e-9);
}

#[test]
fn a_rise_with_no_local_tokens_is_set_aside_as_used_elsewhere() {
    let samples = vec![sample(0, 10.0, 0, 0), sample(5, 14.0, 0, 0), sample(10, 15.0, 500, 0)];
    let g = &build(&samples, Window::FiveHour)[0];
    assert_eq!(g.used_elsewhere, 1);
    assert!((g.windows[0].pct - 1.0).abs() < 1e-9, "only the clean interval counts");
}

#[test]
fn a_missing_sample_breaks_the_chain() {
    let mut late = sample(15, 12.0, 900, 0);
    late.since = Some(minute(7)); // the sample at minute 10 was lost
    let g = &build(&[sample(0, 10.0, 0, 0), sample(5, 11.0, 100, 0), late], Window::FiveHour)[0];
    assert_eq!(g.skipped, 1);
    assert_eq!(g.windows[0].totals().channels.output, 100);
}

#[test]
fn a_window_reset_between_two_samples_is_skipped() {
    let mut after = sample(5, 1.0, 400, 0);
    after.five_hour.as_mut().unwrap().resets_at = Some("2026-12-07T15:10:00Z".into());
    let g = &build(&[sample(0, 97.0, 0, 0), after], Window::FiveHour)[0];
    assert_eq!((g.skipped, g.windows.len()), (1, 0));
}

#[test]
fn different_plans_never_mix_in_one_ratio() {
    let mut pro = sample(10, 20.0, 700, 0);
    pro.tier = Some("default_claude_pro".into());
    let groups = build(&[sample(0, 10.0, 0, 0), sample(5, 11.0, 100, 0), pro], Window::FiveHour);
    let max = groups.iter().find(|g| g.tier == "default_claude_max_5x").unwrap();
    assert_eq!(max.windows[0].totals().channels.output, 100, "the pro interval is not added to max");
    let pro_group = groups.iter().find(|g| g.tier == "default_claude_pro").unwrap();
    assert!(pro_group.windows.is_empty() && pro_group.skipped == 1, "the switch interval itself is dropped");
}

#[test]
fn samples_without_a_percentage_are_skipped() {
    let mut no_pct = sample(5, 0.0, 100, 0);
    no_pct.five_hour = None;
    no_pct.error = Some("rate limited".into());
    let g = &build(&[sample(0, 10.0, 0, 0), no_pct], Window::FiveHour)[0];
    assert_eq!((g.skipped, g.windows.len()), (1, 0));
}

#[test]
fn a_reset_time_that_drifts_across_a_minute_boundary_is_still_the_same_window() {
    let mut drifted = sample(5, 11.0, 1000, 0);
    drifted.five_hour = Some(Pct { pct: 11.0, resets_at: Some("2026-12-07T10:09:01Z".into()) });
    let mut later = sample(10, 12.0, 1000, 0);
    later.five_hour = Some(Pct { pct: 12.0, resets_at: Some("2026-12-07T10:11:00Z".into()) });
    let g = &build(&[sample(0, 10.0, 0, 0), drifted, later], Window::FiveHour)[0];
    assert_eq!(g.skipped, 0, "60 s of drift (e.g. statusline vs API) is one window");
    assert_eq!(g.windows.len(), 1, "and it is reported as one row");
    assert_eq!(g.windows[0].pairs, 2);
}
