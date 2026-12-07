//! tokmeter CLI.

use clap::{Parser, Subcommand};
use jiff::{SignedDuration, Timestamp};
use tokmeter::duration::parse_secs;
use tokmeter::limits::{stored_login, usage_api};
use tokmeter::tokens::{ByModel, grand_total};
use tokmeter::transcripts::{discover, reader};

#[derive(Parser)]
#[command(version, about = "How many tokens is 1% of your Claude Code limit?")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Tokens spent by this machine's Claude Code sessions in a recent window.
    Tokens {
        /// Window to count, e.g. 30m, 5h, 2d.
        #[arg(long, default_value = "5h", value_parser = parse_secs)]
        since: u64,
        /// Print JSON instead of a table.
        #[arg(long)]
        json: bool,
    },
    /// The account's limit percentages right now (5-hour and weekly), plus its plan.
    Limits {
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
}

fn main() {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Tokens { since, json } => cmd_tokens(since, json),
        Cmd::Limits { json } => cmd_limits(json),
    }
}

fn cmd_limits(json: bool) {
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
    let short = |s: &Option<String>| s.as_deref().map(|v| v.chars().take(8).collect::<String>()).unwrap_or_else(|| "unknown".into());
    println!("plan {} · tier {} · account {}", id.plan.as_deref().unwrap_or("unknown"), id.tier.as_deref().unwrap_or("unknown"), short(&id.account));
    for (name, w) in [("5-hour", &limits.five_hour), ("weekly", &limits.seven_day)] {
        match w {
            Some(w) => println!("{name:<7} {:>5.1}%   resets {}", w.pct, w.resets_at.as_deref().unwrap_or("?")),
            None => println!("{name:<7}   n/a"),
        }
    }
}

fn fail(msg: &str) -> ! {
    eprintln!("tokmeter: {msg}");
    std::process::exit(1);
}

fn cmd_tokens(since_secs: u64, json: bool) {
    let roots = discover::config_roots();
    if roots.is_empty() {
        eprintln!("no Claude Code transcripts found (looked for <CLAUDE_CONFIG_DIR or ~/.claude>/projects)");
        std::process::exit(1);
    }
    let since = Timestamp::now() - SignedDuration::from_secs(since_secs as i64);
    let by_model = reader::read_since(&discover::list_transcripts(&roots), since);
    if json {
        println!("{}", serde_json::to_string_pretty(&by_model).expect("serialize totals"));
    } else {
        print_table(&by_model);
    }
}

fn print_table(by_model: &ByModel) {
    println!(
        "{:<28} {:>9} {:>12} {:>10} {:>14} {:>12} {:>12}",
        "model", "messages", "input", "output", "cache_read", "write_5m", "write_1h"
    );
    let row = |name: &str, t: &tokmeter::tokens::ModelTotals| {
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
