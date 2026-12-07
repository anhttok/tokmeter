//! Setting up the background job, told as stories. Only the job contents are checked here;
//! registering with the real scheduler is checked by hand on each OS.

use std::path::Path;
use tokmeter::scheduler::job_files::{
    launchd_plist, schtasks_create_args, systemd_service, systemd_timer, windows_minutes, windows_task_command,
};
use tokmeter::scheduler::{Config, DEFAULT_SECS, check_interval};

fn mins(m: u64) -> u64 {
    m * 60
}

#[test]
fn the_interval_defaults_to_five_minutes_and_must_stay_between_5_and_60() {
    assert_eq!(DEFAULT_SECS, mins(5));
    assert!(check_interval(mins(5)).is_ok());
    assert!(check_interval(mins(10)).is_ok());
    assert!(check_interval(mins(60)).is_ok());
    assert!(check_interval(mins(4)).is_err(), "faster than 5 min risks being rate limited");
    assert!(check_interval(mins(61)).is_err());
    assert!(check_interval(0).is_err());
}

#[test]
fn the_chosen_interval_is_remembered() {
    let dir = std::env::temp_dir().join(format!("tokmeter-cfg-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    Config { interval_secs: mins(15) }.save(&dir).unwrap();
    assert_eq!(Config::load(&dir), Some(Config { interval_secs: mins(15) }));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn on_macos_the_agent_runs_sample_at_login_and_every_interval() {
    let plist = launchd_plist(Path::new("/Users/me/.cargo/bin/tokmeter"), mins(10), Path::new("/tmp/tm/sample.log"));
    assert!(plist.contains("<string>io.github.anhttok.tokmeter</string>"));
    assert!(plist.contains("<array><string>/Users/me/.cargo/bin/tokmeter</string><string>sample</string></array>"));
    assert!(plist.contains("<key>StartInterval</key><integer>600</integer>"));
    assert!(plist.contains("<key>RunAtLoad</key><true/>"));
}

#[test]
fn on_macos_odd_characters_in_the_path_cannot_break_the_plist() {
    let plist = launchd_plist(Path::new("/Users/a&b/<x>/tokmeter"), mins(5), Path::new("/tmp/log"));
    assert!(plist.contains("/Users/a&amp;b/&lt;x&gt;/tokmeter"));
}

#[test]
fn on_linux_the_timer_fires_every_interval_and_catches_up_after_sleep() {
    let timer = systemd_timer(mins(5));
    assert!(timer.contains("OnUnitActiveSec=300s"));
    assert!(timer.contains("Persistent=true"));
    assert!(timer.contains("WantedBy=timers.target"));
}

#[test]
fn on_linux_the_service_quotes_paths_with_spaces_and_percent_signs() {
    let service = systemd_service(Path::new("/home/me/my tools/100%/tokmeter"));
    assert!(service.contains(r#"ExecStart="/home/me/my tools/100%%/tokmeter" sample"#));
}

#[test]
fn on_windows_the_task_runs_every_interval_in_whole_minutes_without_a_window() {
    assert_eq!(windows_minutes(mins(5)), 5);
    assert_eq!(windows_minutes(mins(5) + 1), 6, "rounded up, never faster than asked");
    let cmd = windows_task_command(Path::new(r"C:\Users\me\tokmeter.exe"), Some(Path::new(r"C:\Windows\System32\conhost.exe")));
    assert_eq!(cmd, r#""C:\Windows\System32\conhost.exe" --headless "C:\Users\me\tokmeter.exe" sample"#);
    let args = schtasks_create_args(&cmd, mins(15));
    assert_eq!(args[..8], ["/Create", "/F", "/SC", "MINUTE", "/MO", "15", "/TN", "tokmeter"]);
    assert_eq!(args[9], cmd);
}
