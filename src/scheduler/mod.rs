//! Run `tokmeter sample` every N minutes with the OS's own scheduler:
//! launchd (macOS), a systemd user timer (Linux), Task Scheduler (Windows).
//!
//! `job_files` builds the files/arguments (pure, tested on every OS);
//! `os_activate` writes them and talks to the scheduler (one `cfg` block per OS).

pub mod interval_config;
pub mod job_files;
pub mod os_activate;

pub use interval_config::{Config, DEFAULT_SECS, MAX_SECS, MIN_SECS, check_interval};

/// Identifier of the job on every OS (launchd label; systemd/schtasks use `tokmeter`).
pub const LABEL: &str = "io.github.anhttok.tokmeter";
