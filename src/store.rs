//! Where tokmeter keeps its files, and how it writes them safely.
//!
//! `<data dir>/tokmeter/` (macOS `~/Library/Application Support`, Linux `~/.local/share`,
//! Windows `%APPDATA%`), or `TOKMETER_DATA_DIR`:
//! - `samples.jsonl` one line per sample (append only)
//! - `state.json`    read offsets, counted messages, backoff, last sample time
//! - `sample.lock`   held while a sample runs, so two runs never count the same bytes
//! - `tap.json`      limit % last read from Claude Code's statusline input (`tokmeter tap`)
//! - `config.json`   the interval chosen at `install`
//! - `sample.log`    errors of scheduled runs (started over past 1 MB)

use crate::transcripts::reader::ReadState;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// A lock older than this belongs to a crashed run and is taken over.
const STALE_LOCK: Duration = Duration::from_secs(600);

pub fn data_dir() -> PathBuf {
    if let Ok(d) = std::env::var("TOKMETER_DATA_DIR")
        && !d.trim().is_empty()
    {
        return PathBuf::from(d);
    }
    dirs::data_dir().unwrap_or_else(std::env::temp_dir).join("tokmeter")
}

/// Everything `sample` remembers between runs.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct State {
    #[serde(default)]
    pub read: ReadState,
    /// RFC 3339 time of the last written sample.
    pub last_sample: Option<String>,
    /// Unix seconds before which the usage endpoint is not called (after a 429).
    pub backoff_until: Option<i64>,
}

pub struct Store {
    pub dir: PathBuf,
}

/// Removes the lock file when dropped.
pub struct LockGuard(PathBuf);

impl Drop for LockGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

impl Store {
    pub fn open(dir: PathBuf) -> std::io::Result<Store> {
        fs::create_dir_all(&dir)?;
        Ok(Store { dir })
    }

    pub fn samples_path(&self) -> PathBuf {
        self.dir.join("samples.jsonl")
    }

    fn state_path(&self) -> PathBuf {
        self.dir.join("state.json")
    }

    /// Take the sample lock, or `None` when another live run holds it.
    pub fn lock(&self) -> std::io::Result<Option<LockGuard>> {
        let p = self.dir.join("sample.lock");
        for _ in 0..2 {
            match OpenOptions::new().write(true).create_new(true).open(&p) {
                Ok(mut f) => {
                    let _ = writeln!(f, "{}", std::process::id());
                    return Ok(Some(LockGuard(p)));
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    let age = fs::metadata(&p).and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok());
                    if age.is_some_and(|a| a > STALE_LOCK) {
                        let _ = fs::remove_file(&p);
                        continue;
                    }
                    return Ok(None);
                }
                Err(e) => return Err(e),
            }
        }
        Ok(None)
    }

    /// Saved state, or a fresh one when missing or unreadable (then the next run re-baselines).
    pub fn load_state(&self) -> State {
        fs::read_to_string(self.state_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    /// Write state atomically: temp file, then rename over the old one.
    pub fn save_state(&self, state: &State) -> std::io::Result<()> {
        write_atomic(&self.state_path(), &serde_json::to_vec(state)?)
    }

    pub fn tap_path(&self) -> PathBuf {
        self.dir.join("tap.json")
    }

    /// Save the statusline limits atomically (many statusline refreshes may race).
    pub fn save_tap<T: Serialize>(&self, tapped: &T) -> std::io::Result<()> {
        let tmp = self.dir.join(format!("tap.{}.tmp", std::process::id()));
        fs::write(&tmp, serde_json::to_vec(tapped)?)?;
        fs::rename(tmp, self.tap_path())
    }

    pub fn load_tap<T: for<'de> Deserialize<'de>>(&self) -> Option<T> {
        serde_json::from_str(&fs::read_to_string(self.tap_path()).ok()?).ok()
    }

    /// The scheduler appends errors to `sample.log`; start it over once it passes 1 MB.
    pub fn trim_log(&self) {
        let p = self.dir.join("sample.log");
        if fs::metadata(&p).is_ok_and(|m| m.len() > 1 << 20) {
            let _ = OpenOptions::new().write(true).open(&p).and_then(|f| f.set_len(0));
        }
    }

    pub fn append_sample<T: Serialize>(&self, sample: &T) -> std::io::Result<()> {
        let mut line = serde_json::to_vec(sample)?;
        line.push(b'\n');
        OpenOptions::new().create(true).append(true).open(self.samples_path())?.write_all(&line)
    }

    /// Every readable sample line; broken lines are skipped.
    pub fn read_samples<T: for<'de> Deserialize<'de>>(&self) -> Vec<T> {
        let Ok(text) = fs::read_to_string(self.samples_path()) else { return Vec::new() };
        text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    {
        let mut f = File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    fs::rename(tmp, path)
}
