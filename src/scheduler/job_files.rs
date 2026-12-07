//! Contents of the scheduler job for each OS. Pure functions: no files, no processes.

use super::LABEL;
use std::path::Path;

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// macOS LaunchAgent plist: runs `<exe> sample` at load and every `secs` seconds.
pub fn launchd_plist(exe: &Path, secs: u64, log: &Path) -> String {
    let exe = xml_escape(&exe.to_string_lossy());
    let log = xml_escape(&log.to_string_lossy());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{LABEL}</string>
  <key>ProgramArguments</key>
  <array><string>{exe}</string><string>sample</string></array>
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

/// systemd quoting for one ExecStart word: double quotes, `\` `"` escaped, `%` doubled.
fn systemd_quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"").replace('%', "%%"))
}

/// `~/.config/systemd/user/tokmeter.service`: one sample run.
pub fn systemd_service(exe: &Path) -> String {
    format!(
        "[Unit]\nDescription=tokmeter: record Claude limit percent and token usage\n\n[Service]\nType=oneshot\nExecStart={} sample\nNice=10\n",
        systemd_quote(&exe.to_string_lossy())
    )
}

/// `~/.config/systemd/user/tokmeter.timer`: start once after boot, then every `secs`.
pub fn systemd_timer(secs: u64) -> String {
    format!(
        "[Unit]\nDescription=Run tokmeter sample every {} min\n\n[Timer]\nOnBootSec=60s\nOnUnitActiveSec={secs}s\nAccuracySec=30s\nPersistent=true\n\n[Install]\nWantedBy=timers.target\n",
        secs / 60
    )
}

/// Windows minutes for `/SC MINUTE /MO`, rounded up.
pub fn windows_minutes(secs: u64) -> u64 {
    secs.div_ceil(60)
}

/// The command Task Scheduler runs. `conhost --headless` keeps a console window from
/// flashing up every few minutes; `/TR` is limited to 261 characters.
pub fn windows_task_command(exe: &Path, conhost: Option<&Path>) -> String {
    let exe = exe.to_string_lossy();
    match conhost {
        Some(c) => format!("\"{}\" --headless \"{exe}\" sample", c.to_string_lossy()),
        None => format!("\"{exe}\" sample"),
    }
}

/// Arguments to `schtasks` that create (or replace) the task.
pub fn schtasks_create_args(command: &str, secs: u64) -> Vec<String> {
    ["/Create", "/F", "/SC", "MINUTE", "/MO", &windows_minutes(secs).to_string(), "/TN", "tokmeter", "/TR", command]
        .iter()
        .map(|s| s.to_string())
        .collect()
}
