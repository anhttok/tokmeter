//! Contents of the scheduler job for each OS. Pure functions: no files, no processes.

use super::LABEL;
use std::path::Path;

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// macOS LaunchAgent plist: runs `<exe> <args>` at load and every `secs` seconds.
pub fn launchd_plist(exe: &Path, args: &[String], secs: u64, log: &Path) -> String {
    let words: String = std::iter::once(exe.to_string_lossy().into_owned())
        .chain(args.iter().cloned())
        .map(|w| format!("<string>{}</string>", xml_escape(&w)))
        .collect();
    let log = xml_escape(&log.to_string_lossy());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{LABEL}</string>
  <key>ProgramArguments</key>
  <array>{words}</array>
  <key>StartInterval</key><integer>{secs}</integer>
  <key>RunAtLoad</key><true/>
  <key>ProcessType</key><string>Background</string>
  <key>LowPriorityIO</key><true/>
  <key>StandardOutPath</key><string>{log}</string>
  <key>StandardErrorPath</key><string>{log}</string>
</dict>
</plist>
"#
    )
}

/// systemd quoting for one ExecStart word: double quotes, `\` `"` escaped, `%` and `$` doubled
/// (systemd expands both, even inside quotes).
fn systemd_quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"").replace('%', "%%").replace('$', "$$"))
}

/// `~/.config/systemd/user/tokmeter.service`: one `<exe> <args>` run.
pub fn systemd_service(exe: &Path, args: &[String]) -> String {
    let words: Vec<String> =
        std::iter::once(exe.to_string_lossy().into_owned()).chain(args.iter().cloned()).map(|w| systemd_quote(&w)).collect();
    format!(
        "[Unit]\nDescription=tokmeter: record Claude limit percent and token usage\n\n[Service]\nType=oneshot\nExecStart={}\nNice=10\n",
        words.join(" ")
    )
}

/// `~/.config/systemd/user/tokmeter.timer`: start once after boot, then every `secs`.
pub fn systemd_timer(secs: u64) -> String {
    format!(
        "[Unit]\nDescription=Run tokmeter sample every {} min\n\n[Timer]\nOnBootSec=60s\nOnUnitActiveSec={secs}s\nAccuracySec=30s\n\n[Install]\nWantedBy=timers.target\n",
        secs / 60
    )
}

/// Windows minutes for the repetition interval, rounded up.
pub fn windows_minutes(secs: u64) -> u64 {
    secs.div_ceil(60)
}

/// A PowerShell single-quoted literal.
fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// Windows command-line quoting for one argument of the task's action.
fn win_arg(w: &str) -> String {
    if !w.is_empty() && !w.contains([' ', '"', '\t']) { w.to_string() } else { format!("\"{}\"", w.replace('"', "\\\"")) }
}

/// How the Windows task logs on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WinLogon {
    /// Runs whether or not the user is logged on, without a stored password and without a window.
    /// Needs the "log on as a batch job" right (administrators have it).
    S4U,
    /// Runs only while the user is logged on; `conhost --headless` keeps a console from flashing up.
    Interactive,
}

/// PowerShell that registers (or replaces) the `tokmeter` task: every `secs`, allowed on battery,
/// started late if a run was missed, stopped after 10 minutes.
pub fn windows_register_script(exe: &Path, args: &[String], secs: u64, logon: WinLogon, conhost: Option<&Path>) -> String {
    let exe = exe.to_string_lossy();
    let rest: Vec<String> = args.iter().map(|a| win_arg(a)).collect();
    let (execute, argument) = match (logon, conhost) {
        (WinLogon::Interactive, Some(c)) => (c.to_string_lossy().into_owned(), format!("--headless {} {}", win_arg(&exe), rest.join(" "))),
        _ => (exe.into_owned(), rest.join(" ")),
    };
    let logon_type = match logon {
        WinLogon::S4U => "S4U",
        WinLogon::Interactive => "Interactive",
    };
    format!(
        "$ErrorActionPreference = 'Stop'
$action = New-ScheduledTaskAction -Execute {} -Argument {}
$trigger = New-ScheduledTaskTrigger -Once -At (Get-Date).AddMinutes(1) -RepetitionInterval (New-TimeSpan -Minutes {})
$principal = New-ScheduledTaskPrincipal -UserId $env:USERNAME -LogonType {logon_type} -RunLevel Limited
$settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -StartWhenAvailable -ExecutionTimeLimit (New-TimeSpan -Minutes 10)
Register-ScheduledTask -TaskName tokmeter -Action $action -Trigger $trigger -Principal $principal -Settings $settings -Force | Out-Null
",
        ps_quote(&execute),
        ps_quote(&argument),
        windows_minutes(secs)
    )
}
