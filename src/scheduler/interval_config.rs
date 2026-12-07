//! The sampling interval: its allowed range and where the chosen value is saved.

use serde::{Deserialize, Serialize};
use std::path::Path;

/// 5 minutes: the default and the floor (faster polling risks 429s from the usage endpoint).
pub const MIN_SECS: u64 = 300;
pub const DEFAULT_SECS: u64 = 300;
/// 60 minutes: slower sampling blurs which turns spent which percent.
pub const MAX_SECS: u64 = 3600;

/// The interval if it is whole minutes inside 5–60 minutes, else a message saying why not.
pub fn check_interval(secs: u64) -> Result<u64, String> {
    if !(MIN_SECS..=MAX_SECS).contains(&secs) {
        Err(format!("interval must be between 5m and 60m (got {secs}s)"))
    } else if !secs.is_multiple_of(60) {
        // Task Scheduler counts whole minutes; keep every OS on the same schedule.
        Err(format!("interval must be whole minutes (got {secs}s)"))
    } else {
        Ok(secs)
    }
}

/// `<data dir>/config.json`, written by `install`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Config {
    pub interval_secs: u64,
}

impl Config {
    pub fn load(dir: &Path) -> Option<Config> {
        serde_json::from_str(&std::fs::read_to_string(dir.join("config.json")).ok()?).ok()
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::write(dir.join("config.json"), serde_json::to_vec_pretty(self)?)
    }
}
