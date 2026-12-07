//! Write the job and register it with this OS's scheduler. One `cfg` block per OS.

use super::job_files;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Run a command; Err carries its stderr when it fails.
#[allow(dead_code)]
fn run(cmd: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(cmd).args(args).output().map_err(|e| format!("cannot run {cmd}: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(format!("{cmd} {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim()))
    }
}

#[allow(dead_code)]
fn home() -> Result<PathBuf, String> {
    dirs::home_dir().ok_or_else(|| "cannot find the home directory".to_string())
}

// ---------------------------------------------------------------- macOS: launchd

#[cfg(target_os = "macos")]
fn plist_path() -> Result<PathBuf, String> {
    Ok(home()?.join("Library/LaunchAgents").join(format!("{}.plist", super::LABEL)))
}

#[cfg(target_os = "macos")]
fn gui_domain() -> Result<String, String> {
    Ok(format!("gui/{}", run("id", &["-u"])?.trim()))
}

#[cfg(target_os = "macos")]
pub fn install(exe: &Path, secs: u64, data_dir: &Path) -> Result<String, String> {
    let plist = plist_path()?;
    std::fs::create_dir_all(plist.parent().unwrap()).map_err(|e| e.to_string())?;
    let body = job_files::launchd_plist(exe, secs, &data_dir.join("sample.log"));
    std::fs::write(&plist, body).map_err(|e| format!("cannot write {}: {e}", plist.display()))?;
    let domain = gui_domain()?;
    // Re-install: drop the old job first (fails harmlessly when none is loaded).
    let _ = run("launchctl", &["bootout", &format!("{domain}/{}", super::LABEL)]);
    run("launchctl", &["bootstrap", &domain, &plist.to_string_lossy()])?;
    Ok(format!("launchd agent {}", plist.display()))
}

#[cfg(target_os = "macos")]
pub fn uninstall() -> Result<String, String> {
    let plist = plist_path()?;
    let _ = run("launchctl", &["bootout", &format!("{}/{}", gui_domain()?, super::LABEL)]);
    match std::fs::remove_file(&plist) {
        Ok(()) => Ok(format!("removed {}", plist.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok("was not installed".into()),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(target_os = "macos")]
pub fn installed() -> bool {
    let loaded = gui_domain().and_then(|d| run("launchctl", &["print", &format!("{d}/{}", super::LABEL)])).is_ok();
    loaded && plist_path().is_ok_and(|p| p.exists())
}

// ---------------------------------------------------------------- Linux: systemd --user

#[cfg(target_os = "linux")]
fn unit_dir() -> Result<PathBuf, String> {
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    Ok(base.unwrap_or(home()?.join(".config")).join("systemd/user"))
}

#[cfg(target_os = "linux")]
pub fn install(exe: &Path, secs: u64, _data_dir: &Path) -> Result<String, String> {
    let dir = unit_dir()?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("tokmeter.service"), job_files::systemd_service(exe)).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("tokmeter.timer"), job_files::systemd_timer(secs)).map_err(|e| e.to_string())?;
    run("systemctl", &["--user", "daemon-reload"])?;
    run("systemctl", &["--user", "enable", "--now", "tokmeter.timer"])?;
    // A changed interval only applies after the timer restarts.
    run("systemctl", &["--user", "restart", "tokmeter.timer"])?;
    Ok(format!(
        "systemd user timer {} (to keep sampling while logged out: loginctl enable-linger $USER)",
        dir.join("tokmeter.timer").display()
    ))
}

#[cfg(target_os = "linux")]
pub fn uninstall() -> Result<String, String> {
    let dir = unit_dir()?;
    let _ = run("systemctl", &["--user", "disable", "--now", "tokmeter.timer"]);
    let had = dir.join("tokmeter.timer").exists();
    let _ = std::fs::remove_file(dir.join("tokmeter.timer"));
    let _ = std::fs::remove_file(dir.join("tokmeter.service"));
    let _ = run("systemctl", &["--user", "daemon-reload"]);
    Ok(if had { "removed the systemd user timer".into() } else { "was not installed".into() })
}

#[cfg(target_os = "linux")]
pub fn installed() -> bool {
    run("systemctl", &["--user", "is-enabled", "tokmeter.timer"]).is_ok()
}

// ---------------------------------------------------------------- Windows: Task Scheduler

#[cfg(windows)]
pub fn install(exe: &Path, secs: u64, _data_dir: &Path) -> Result<String, String> {
    let conhost = std::env::var_os("SystemRoot").map(|r| PathBuf::from(r).join("System32").join("conhost.exe")).filter(|p| p.exists());
    let command = job_files::windows_task_command(exe, conhost.as_deref());
    if command.len() > 261 {
        return Err(format!("path too long for Task Scheduler (/TR max 261 chars): {command}"));
    }
    let args = job_files::schtasks_create_args(&command, secs);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    run("schtasks", &args)?;
    Ok(format!("scheduled task \"tokmeter\" every {} min", job_files::windows_minutes(secs)))
}

#[cfg(windows)]
pub fn uninstall() -> Result<String, String> {
    if !installed() {
        return Ok("was not installed".into());
    }
    run("schtasks", &["/Delete", "/TN", "tokmeter", "/F"]).map(|_| "removed scheduled task \"tokmeter\"".into())
}

#[cfg(windows)]
pub fn installed() -> bool {
    run("schtasks", &["/Query", "/TN", "tokmeter"]).is_ok()
}

// ---------------------------------------------------------------- anything else

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn install(_exe: &Path, _secs: u64, _data_dir: &Path) -> Result<String, String> {
    let _ = home();
    Err("no scheduler support on this OS: run `tokmeter sample` from cron".into())
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn uninstall() -> Result<String, String> {
    Ok("was not installed".into())
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn installed() -> bool {
    false
}
