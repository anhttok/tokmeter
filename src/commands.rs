//! Bodies of the CLI commands.

use crate::WindowArg;
use jiff::{SignedDuration, Timestamp};
use tokmeter::limits::{statusline_tap, stored_login, usage_api};
use tokmeter::report::{self, Window};
use tokmeter::report_print::{self, compact, local_time};
use tokmeter::sample::{self, Sample};
use tokmeter::store::{Store, data_dir};
use tokmeter::tokens::{ByModel, ModelTotals, grand_total};
use tokmeter::transcripts::{discover, reader};

pub fn fail(msg: &str) -> ! {
    eprintln!("tokmeter: {msg}");
    std::process::exit(1);
}

fn open_store() -> Store {
    Store::open(data_dir()).unwrap_or_else(|e| fail(&format!("cannot open data dir {}: {e}", data_dir().display())))
}

pub fn sample(print: bool) {
    let store = open_store();
    let Some(_lock) = store.lock().unwrap_or_else(|e| fail(&format!("cannot lock: {e}"))) else {
        eprintln!("tokmeter: another sample is running; skipping this one");
        return;
    };
    store.trim_log();
    let mut state = store.load_state();
    let s = sample::take(&mut state, store.load_tap());
    if let Err(e) = store.append_sample(&s).and_then(|_| store.save_state(&state)) {
        fail(&format!("cannot write samples: {e}"));
    }
    if print {
        println!("{}", serde_json::to_string(&s).expect("serialize sample"));
    }
    if let Some(err) = &s.error {
        eprintln!("tokmeter: sample saved without percentages: {err}");
    }
}

fn pct_line(name: &str, w: &Option<usage_api::Window>) {
    match w {
        Some(w) => println!("{name:<7} {:>5.1}%   resets {}", w.pct, w.resets_at.as_deref().map(local_time).unwrap_or_default()),
        None => println!("{name:<7}   n/a"),
    }
}

pub fn now() {
    let store = open_store();
    let state = store.load_state();
    let s = sample::peek(&state, store.load_tap());
    println!("plan {} · tier {}", s.plan.as_deref().unwrap_or("unknown"), s.tier.as_deref().unwrap_or("unknown"));
    pct_line("5-hour", &s.five_hour);
    pct_line("weekly", &s.seven_day);
    if let Some(src) = &s.source {
        println!("(from {src})");
    }
    if let Some(e) = &s.error {
        println!("({e})");
    }
    match &s.since {
        None => println!("no sample recorded yet: run `tokmeter sample` or `tokmeter install`"),
        Some(since) => {
            let t = grand_total(&s.tokens);
            println!("since last sample ({}): {} msgs, {} tokens", local_time(since), t.messages, compact(t.channels.total() as f64));
        }
    }
}

pub fn report(window: WindowArg, since: Option<u64>, account: Option<String>, tier: Option<String>, json: bool) {
    let store = open_store();
    let mut samples: Vec<Sample> = store.read_samples();
    if let Some(secs) = since {
        let from = (Timestamp::now() - SignedDuration::from_secs(secs as i64)).to_string();
        samples.retain(|s| s.ts >= from);
    }
    let (w, name) = match window {
        WindowArg::FiveHour => (Window::FiveHour, "5-hour"),
        WindowArg::SevenDay => (Window::SevenDay, "weekly"),
    };
    let mut groups = report::build(&samples, w);
    groups.retain(|g| account.as_deref().is_none_or(|a| g.account.starts_with(a)) && tier.as_deref().is_none_or(|t| g.tier == t));
    if json {
        println!("{}", serde_json::to_string_pretty(&groups).expect("serialize report"));
    } else {
        report_print::print(&groups, name);
    }
}

/// Statusline hook: read Claude Code's statusline JSON from stdin and save its limit windows.
/// Silent and always exits 0, so it can never break the statusline.
pub fn tap() {
    use std::io::Read;
    let mut input = String::new();
    // Statusline JSON is a few KB; cap it so a stray huge stdin cannot hang the statusline.
    if std::io::stdin().take(1 << 20).read_to_string(&mut input).is_err() {
        return;
    }
    let Some(limits) = statusline_tap::parse_statusline(&input) else { return };
    if let Ok(store) = Store::open(data_dir()) {
        let tapped = statusline_tap::Tapped::merge(store.load_tap(), Timestamp::now().as_second(), limits);
        let _ = store.save_tap(&tapped);
    }
}

pub fn tokens(since_secs: u64, json: bool) {
    let roots = discover::config_roots();
    if roots.is_empty() {
        fail("no Claude Code transcripts found (looked for <CLAUDE_CONFIG_DIR or ~/.claude>/projects)");
    }
    let since = Timestamp::now() - SignedDuration::from_secs(since_secs as i64);
    let by_model = reader::read_since(&discover::list_transcripts(&roots), since);
    if json {
        println!("{}", serde_json::to_string_pretty(&by_model).expect("serialize totals"));
    } else {
        print_tokens(&by_model);
    }
}

fn print_tokens(by_model: &ByModel) {
    println!(
        "{:<28} {:>9} {:>12} {:>10} {:>14} {:>12} {:>12}",
        "model", "messages", "input", "output", "cache_read", "write_5m", "write_1h"
    );
    let row = |name: &str, t: &ModelTotals| {
        let c = &t.channels;
        println!(
            "{:<28} {:>9} {:>12} {:>10} {:>14} {:>12} {:>12}",
            name, t.messages, c.input, c.output, c.cache_read, c.cache_write_5m, c.cache_write_1h
        );
    };
    for (model, t) in by_model {
        row(model, t);
    }
    row("TOTAL", &grand_total(by_model));
}

pub fn limits(json: bool) {
    let login = stored_login::load().unwrap_or_else(|e| fail(&e.to_string()));
    let limits = usage_api::fetch(&login.access_token).unwrap_or_else(|e| fail(&e.to_string()));
    let id = &login.identity;
    if json {
        let v = serde_json::json!({
            "plan": id.plan, "tier": id.tier, "account": id.account, "org": id.org,
            "five_hour": limits.five_hour, "seven_day": limits.seven_day,
        });
        println!("{}", serde_json::to_string_pretty(&v).expect("serialize limits"));
        return;
    }
    let short: String = id.account.as_deref().unwrap_or("unknown").chars().take(8).collect();
    println!("plan {} · tier {} · account {short}", id.plan.as_deref().unwrap_or("unknown"), id.tier.as_deref().unwrap_or("unknown"));
    pct_line("5-hour", &limits.five_hour);
    pct_line("weekly", &limits.seven_day);
}
