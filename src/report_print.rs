//! Print reports as plain tables.

use crate::report::{GroupReport, WindowRow};
use crate::tokens::ByModel;
use jiff::Timestamp;
use jiff::tz::TimeZone;

/// "2026-12-07 17:10" in the local time zone, or the input when it is not a timestamp.
pub fn local_time(rfc3339: &str) -> String {
    match rfc3339.parse::<Timestamp>() {
        Ok(t) => t.to_zoned(TimeZone::system()).strftime("%Y-%m-%d %H:%M").to_string(),
        Err(_) => rfc3339.to_owned(),
    }
}

/// Compact count: 1234 → "1.2k", 3_400_000 → "3.4M".
pub fn compact(n: f64) -> String {
    let a = n.abs();
    if a >= 1e9 {
        format!("{:.1}B", n / 1e9)
    } else if a >= 1e6 {
        format!("{:.1}M", n / 1e6)
    } else if a >= 1e3 {
        format!("{:.1}k", n / 1e3)
    } else {
        format!("{n:.0}")
    }
}

/// Tokens per 1% for one window: (work tokens = input + output + cache writes, cache reads).
fn per_pct(row: &WindowRow) -> (String, String) {
    if row.pct <= 0.0 {
        return ("-".into(), "-".into());
    }
    let c = row.totals().channels;
    let work = (c.input + c.output + c.cache_write_5m + c.cache_write_1h) as f64;
    (compact(work / row.pct), compact(c.cache_read as f64 / row.pct))
}

fn print_row(name: &str, row: &WindowRow) {
    let c = row.totals().channels;
    let (work, cr) = per_pct(row);
    println!(
        "{:<17} {:>6.1} {:>5} {:>8} {:>8} {:>9} {:>8} {:>8} | {:>10} {:>12}",
        name,
        row.pct,
        row.pairs,
        compact(c.input as f64),
        compact(c.output as f64),
        compact(c.cache_read as f64),
        compact(c.cache_write_5m as f64),
        compact(c.cache_write_1h as f64),
        work,
        cr
    );
}

fn print_models(tokens: &ByModel) {
    for (model, t) in tokens {
        let c = &t.channels;
        println!(
            "  {:<26} {:>6} msgs  in {:>7}  out {:>7}  cache_read {:>8}  write {:>7}",
            model,
            t.messages,
            compact(c.input as f64),
            compact(c.output as f64),
            compact(c.cache_read as f64),
            compact((c.cache_write_5m + c.cache_write_1h) as f64)
        );
    }
}

pub fn print(groups: &[GroupReport], window_name: &str) {
    if groups.iter().all(|g| g.windows.is_empty()) {
        println!("Not enough samples yet: need at least two in a row with a {window_name} percentage and local token use.");
        println!("Let `tokmeter install` run for an hour or more, then try again.");
    }
    for g in groups {
        let short: String = g.account.chars().take(8).collect();
        println!("\naccount {short} · plan {} · tier {} · {window_name} window", g.plan, g.tier);
        println!(
            "{:<17} {:>6} {:>5} {:>8} {:>8} {:>9} {:>8} {:>8} | {:>10} {:>12}",
            "resets", "used%", "pairs", "input", "output", "cache_rd", "wr_5m", "wr_1h", "work/1%", "cache_rd/1%"
        );
        for w in &g.windows {
            print_row(&local_time(&w.resets_at), w);
        }
        let all = g.overall();
        if g.windows.len() > 1 {
            print_row("ALL", &all);
        }
        println!("work = input + output + cache writes. By model:");
        print_models(&all.tokens);
        if g.used_elsewhere > 0 {
            println!("set aside: {} interval(s) where the % rose with no tokens here (other machine or claude.ai)", g.used_elsewhere);
        }
        if g.skipped > 0 {
            println!("skipped: {} interval(s) with a missing sample, a reset, or an account/plan switch", g.skipped);
        }
    }
}
