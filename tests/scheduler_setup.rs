//! Setting up the background job, told as stories. Only the job contents are checked here;
//! registering with the real scheduler is checked by hand on each OS.

use std::path::Path;
use tokmeter::scheduler::job_files::{WinLogon, launchd_plist, systemd_service, systemd_timer, windows_minutes, windows_register_script};
use tokmeter::scheduler::{Config, DEFAULT_SECS, check_interval};

fn mins(m: u64) -> u64 {
    m * 60
}

fn sample_args() -> Vec<String> {
    vec!["sample".into()]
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
    assert!(check_interval(mins(5) + 30).is_err(), "whole minutes only, so every OS runs on the same schedule");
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
    let plist = launchd_plist(Path::new("/Users/me/.cargo/bin/tokmeter"), &sample_args(), mins(10), Path::new("/tmp/tm/sample.log"));
    assert!(plist.contains("<string>io.github.anhttok.tokmeter</string>"));
    assert!(plist.contains("<array><string>/Users/me/.cargo/bin/tokmeter</string><string>sample</string></array>"));
    assert!(plist.contains("<key>StartInterval</key><integer>600</integer>"));
    assert!(plist.contains("<key>RunAtLoad</key><true/>"));
}

#[test]
fn on_macos_odd_characters_in_the_path_cannot_break_the_plist() {
    let plist = launchd_plist(Path::new("/Users/a&b/<x>/tokmeter"), &sample_args(), mins(5), Path::new("/tmp/log"));
    assert!(plist.contains("/Users/a&amp;b/&lt;x&gt;/tokmeter"));
}

#[test]
fn on_linux_the_timer_fires_every_interval() {
    let timer = systemd_timer(mins(5));
    assert!(timer.contains("OnUnitActiveSec=300s"));
    assert!(timer.contains("WantedBy=timers.target"));
}

#[test]
fn on_linux_the_service_quotes_paths_with_spaces_and_percent_signs() {
    let service = systemd_service(Path::new("/home/me/my tools/100%/$HOME/tokmeter"), &sample_args());
    assert!(service.contains(r#"ExecStart="/home/me/my tools/100%%/$$HOME/tokmeter" "sample""#));
}

#[test]
fn on_windows_the_task_runs_every_interval_even_when_nobody_is_logged_on() {
    assert_eq!(windows_minutes(mins(5)), 5);
    let ps = windows_register_script(Path::new(r"C:\Users\me\tokmeter.exe"), &sample_args(), mins(15), WinLogon::S4U, None);
    assert!(ps.contains(r"-Execute 'C:\Users\me\tokmeter.exe' -Argument 'sample'"));
    assert!(ps.contains("-RepetitionInterval (New-TimeSpan -Minutes 15)"));
    assert!(ps.contains("-LogonType S4U"));
    assert!(ps.contains("-AllowStartIfOnBatteries -DontStopIfGoingOnBatteries"), "laptops on battery keep sampling");
}

#[test]
fn on_windows_the_logged_on_fallback_runs_without_flashing_a_console() {
    let conhost = Path::new(r"C:\Windows\System32\conhost.exe");
    let ps = windows_register_script(
        Path::new(r"C:\Program Files\tm\tokmeter.exe"),
        &sample_args(),
        mins(5),
        WinLogon::Interactive,
        Some(conhost),
    );
    assert!(ps.contains(r#"-Execute 'C:\Windows\System32\conhost.exe' -Argument '--headless "C:\Program Files\tm\tokmeter.exe" sample'"#));
    assert!(ps.contains("-LogonType Interactive"));
}

#[test]
fn on_windows_quotes_in_a_path_cannot_break_the_powershell() {
    let ps = windows_register_script(Path::new(r"C:\it's\tokmeter.exe"), &sample_args(), mins(5), WinLogon::S4U, None);
    assert!(ps.contains(r"-Execute 'C:\it''s\tokmeter.exe'"));
}

#[test]
fn the_job_carries_the_custom_folders_because_schedulers_drop_shell_variables() {
    let args: Vec<String> = ["sample", "--claude-config-dir", "/home/me/claude-work,/home/me/claude-home"].map(String::from).to_vec();
    let plist = launchd_plist(Path::new("/bin/tokmeter"), &args, mins(5), Path::new("/tmp/log"));
    assert!(plist.contains("<string>--claude-config-dir</string><string>/home/me/claude-work,/home/me/claude-home</string>"));
    let service = systemd_service(Path::new("/bin/tokmeter"), &args);
    assert!(service.contains(r#""sample" "--claude-config-dir" "/home/me/claude-work,/home/me/claude-home""#));
    let ps = windows_register_script(Path::new(r"C:\t.exe"), &args, mins(5), WinLogon::S4U, None);
    assert!(ps.contains("-Argument 'sample --claude-config-dir /home/me/claude-work,/home/me/claude-home'"));
}
