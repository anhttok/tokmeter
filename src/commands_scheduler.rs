//! `install`, `uninstall` and `status`: the background job that runs `sample`.

use crate::commands::fail;
use jiff::Timestamp;
use tokmeter::sample::Sample;
use tokmeter::scheduler::{self, Config, os_activate};
use tokmeter::store::{Store, data_dir};

const TAP_LINE: &str = r#"{ printf '%s' "$input" | tokmeter tap >/dev/null 2>&1 & }"#;

pub fn install(interval_secs: u64) {
    let secs = scheduler::check_interval(interval_secs).unwrap_or_else(|e| fail(&e));
    // Not canonicalized: a package manager's stable link (e.g. ~/.cargo/bin) survives upgrades,
    // its versioned target does not; Windows canonical paths also gain a `\\?\` prefix.
    let exe = std::env::current_exe().unwrap_or_else(|e| fail(&format!("cannot find own path: {e}")));
    warn_if_temporary(&exe);
    let dir = data_dir();
    let store = Store::open(dir.clone()).unwrap_or_else(|e| fail(&format!("cannot open data dir {}: {e}", dir.display())));
    let what = os_activate::install(&exe, &job_args(), secs, &store.dir).unwrap_or_else(|e| fail(&e));
    if let Err(e) = (Config { interval_secs: secs }).save(&store.dir) {
        fail(&format!("installed, but cannot save config.json: {e}"));
    }
    println!("installed: {what}");
    println!("runs `{} sample` every {} min; data in {}", exe.display(), secs / 60, store.dir.display());
    println!();
    println!("Recommended: let your Claude Code statusline feed the limit % (no API calls).");
    println!("Add this line to your statusline script, after it reads stdin into $input:");
    println!("  {TAP_LINE}");
}

/// `sample` plus the environment the job needs: schedulers start jobs without your shell's variables.
fn job_args() -> Vec<String> {
    let mut args = vec!["sample".to_string()];
    let set = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
    if let Some(d) = set("TOKMETER_DATA_DIR") {
        args.extend(["--data-dir".into(), d]);
    }
    if let Some(c) = set("CLAUDE_CONFIG_DIR") {
        args.extend(["--claude-config-dir".into(), c]);
    }
    args
}

fn warn_if_temporary(exe: &std::path::Path) {
    let p = exe.to_string_lossy();
    let temporary = p.contains("/target/") || p.contains("\\target\\") || exe.starts_with(std::env::temp_dir());
    if temporary {
        eprintln!("warning: scheduling a build/temporary copy ({p}); install tokmeter properly so the job survives a rebuild");
    }
}

pub fn uninstall() {
    let msg = os_activate::uninstall().unwrap_or_else(|e| fail(&e));
    println!("{msg} (samples kept in {})", data_dir().display());
}

fn age(ts: &str) -> String {
    let Ok(t) = ts.parse::<Timestamp>() else { return "?".into() };
    let mins = (Timestamp::now().as_second() - t.as_second()) / 60;
    match mins {
        m if m < 60 => format!("{m} min ago"),
        m if m < 48 * 60 => format!("{} h ago", m / 60),
        m => format!("{} days ago", m / 1440),
    }
}

pub fn status() {
    let dir = data_dir();
    let installed = os_activate::installed();
    let cfg = Config::load(&dir);
    println!("scheduler   {}", if installed { "installed" } else { "not installed (run `tokmeter install`)" });
    if let Some(c) = cfg {
        println!("interval    {} min", c.interval_secs / 60);
    }
    println!("data dir    {}", dir.display());
    let Ok(store) = Store::open(dir) else { return };
    let samples: Vec<Sample> = store.read_samples();
    println!("samples     {}", samples.len());
    if let Some(last) = samples.last() {
        let src = last.source.as_deref().unwrap_or("none");
        println!("last sample {} ({}), limit % from {src}", last.ts, age(&last.ts));
        if let Some(e) = &last.error {
            println!("last error  {e}");
        }
    }
    let tap: Option<tokmeter::limits::statusline_tap::Tapped> = store.load_tap();
    match tap {
        Some(t) => {
            let at = t.five_hour.iter().chain(t.seven_day.iter()).map(|w| w.at).max().unwrap_or(0);
            let ts = Timestamp::from_second(at).map(|t| t.to_string()).unwrap_or_default();
            println!("statusline  last tap {}", age(&ts));
        }
        None => println!("statusline  no tap yet (optional: add `{TAP_LINE}` to your statusline script)"),
    }
}
