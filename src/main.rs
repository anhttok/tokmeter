//! tokmeter CLI: argument parsing and dispatch. Command bodies live in `commands.rs`.

mod commands;
mod commands_scheduler;

use clap::{Parser, Subcommand, ValueEnum};
use tokmeter::duration::parse_secs;
use tokmeter::scheduler::DEFAULT_SECS;

#[derive(Parser)]
#[command(version, about = "How many tokens is 1% of your Claude Code limit?")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum WindowArg {
    #[value(name = "5h")]
    FiveHour,
    #[value(name = "7d")]
    SevenDay,
}

#[derive(Subcommand)]
enum Cmd {
    /// Record one sample: limit % now + tokens spent here since the last sample (run by the scheduler).
    Sample {
        /// Print the sample as JSON too.
        #[arg(long)]
        print: bool,
        /// Data dir (set by `install` when TOKMETER_DATA_DIR was set: schedulers drop env vars).
        #[arg(long, hide = true)]
        data_dir: Option<String>,
        /// Claude config dirs, comma separated (set by `install` from CLAUDE_CONFIG_DIR).
        #[arg(long, hide = true)]
        claude_config_dir: Option<String>,
    },
    /// Show what a sample would record right now, without saving anything.
    Now,
    /// Statusline hook: save the limit % Claude Code passes to the statusline (reads JSON on stdin).
    /// Add `printf '%s' "$input" | tokmeter tap >/dev/null 2>&1 &` to your statusline script.
    Tap,
    /// "1% of the limit ≈ N tokens", per limit window, from the recorded samples.
    Report {
        /// Which limit to relate tokens to.
        #[arg(long, value_enum, default_value = "5h")]
        window: WindowArg,
        /// Only samples from this recent period, e.g. 2d.
        #[arg(long, value_parser = parse_secs)]
        since: Option<u64>,
        /// Only this account (uuid prefix).
        #[arg(long)]
        account: Option<String>,
        /// Only this rate-limit tier, e.g. default_claude_max_5x.
        #[arg(long)]
        tier: Option<String>,
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
    /// Tokens spent by this machine's Claude Code sessions in a recent window.
    Tokens {
        /// Window to count, e.g. 30m, 5h, 2d.
        #[arg(long, default_value = "5h", value_parser = parse_secs)]
        since: u64,
        /// Print JSON instead of a table.
        #[arg(long)]
        json: bool,
    },
    /// Run `sample` in the background every N minutes (launchd / systemd timer / Task Scheduler).
    Install {
        /// How often to sample: 5m to 60m.
        #[arg(long, value_parser = parse_secs, default_value_t = DEFAULT_SECS)]
        interval: u64,
    },
    /// Stop the background job (recorded samples are kept).
    Uninstall,
    /// Is the job installed, when was the last sample, did it fail?
    Status,
    /// The account's limit percentages right now (5-hour and weekly), plus its plan.
    Limits {
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
}

fn main() {
    match Cli::parse().cmd {
        Cmd::Sample { print, data_dir, claude_config_dir } => {
            // SAFETY: still single-threaded here; nothing else reads or writes the environment yet.
            #[allow(unsafe_code)]
            unsafe {
                if let Some(d) = data_dir {
                    std::env::set_var("TOKMETER_DATA_DIR", d);
                }
                if let Some(c) = claude_config_dir {
                    std::env::set_var("CLAUDE_CONFIG_DIR", c);
                }
            }
            commands::sample(print)
        }
        Cmd::Now => commands::now(),
        Cmd::Tap => commands::tap(),
        Cmd::Report { window, since, account, tier, json } => commands::report(window, since, account, tier, json),
        Cmd::Tokens { since, json } => commands::tokens(since, json),
        Cmd::Limits { json } => commands::limits(json),
        Cmd::Install { interval } => commands_scheduler::install(interval),
        Cmd::Uninstall => commands_scheduler::uninstall(),
        Cmd::Status => commands_scheduler::status(),
    }
}
