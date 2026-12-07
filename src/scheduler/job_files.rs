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

/// Windows minutes for `/SC MINUTE /MO`, rounded up.
pub fn windows_minutes(secs: u64) -> u64 {
    secs.div_ceil(60)
}

/// The command Task Scheduler runs. `conhost --headless` keeps a console window from
/// flashing up every few minutes; `/TR` is limited to 261 characters.
pub fn windows_task_command(exe: &Path, args: &[String], conhost: Option<&Path>) -> String {
    let words: Vec<String> = std::iter::once(exe.to_string_lossy().into_owned())
        .chain(args.iter().cloned())
        .map(|w| if w.starts_with("--") && !w.contains(' ') { w } else { format!("\"{w}\"") })
        .collect();
    match conhost {
        Some(c) => format!("\"{}\" --headless {}", c.to_string_lossy(), words.join(" ")),
        None => words.join(" "),
    }
}

/// Arguments to `schtasks` that create (or replace) the task.
pub fn schtasks_create_args(command: &str, secs: u64) -> Vec<String> {
    ["/Create", "/F", "/SC", "MINUTE", "/MO", &windows_minutes(secs).to_string(), "/TN", "tokmeter", "/TR", command]
        .iter()
        .map(|s| s.to_string())
        .collect()
}
