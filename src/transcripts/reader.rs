//! Reading transcripts: incrementally (only bytes appended since the last run) for `sample`,
//! or a full scan over a time window for `tokens --since`.

use crate::tokens::{ByModel, Channels};
use crate::transcripts::file_read::{file_id, read_from};
use crate::transcripts::merge::{Merger, add_message};
use crate::transcripts::parse::parse_line;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::SystemTime;

/// Lines stamped this long before the previous run still count (clock skew, slow writes).
/// Anything older is history: it must never land in a sample, whatever made it look new
/// (new config root, remounted disk, rewritten file, renamed path).
const HISTORY_SLACK_SECS: i64 = 600;
/// Counted message keys are kept this long. They are checked BEFORE old ones are dropped, so
/// a message whose lines straddle two runs is caught even after a long sleep between them.
const SEEN_KEEP_SECS: i64 = 3600;

/// Where reading stopped in one file.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FileMark {
    pub offset: u64,
    /// Inode (unix) of the file when read; a different one means the file was replaced.
    pub file_id: Option<u64>,
}

/// A message counted by an earlier run: when, and the channels counted so far.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeenMessage {
    pub at: i64,
    pub model: String,
    pub channels: Channels,
}

/// Persisted between runs.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ReadState {
    /// Unix seconds of the previous run; `None` = never initialised.
    pub last_run_unix: Option<i64>,
    pub files: BTreeMap<String, FileMark>,
    pub seen: BTreeMap<String, SeenMessage>,
}

/// Tokens written to `files` since the previous run; updates `state`.
/// The first run only records where each file ends and counts nothing.
pub fn read_incremental(files: &[PathBuf], state: &mut ReadState, now_unix: i64) -> ByModel {
    let Some(last_run) = state.last_run_unix else {
        for path in files {
            if let Ok(m) = path.metadata() {
                let mark = FileMark { offset: m.len(), file_id: file_id(&m) };
                state.files.insert(path.to_string_lossy().into_owned(), mark);
            }
        }
        state.last_run_unix = Some(now_unix);
        return ByModel::new();
    };
    let history_before = Timestamp::from_second(last_run - HISTORY_SLACK_SECS).unwrap_or(Timestamp::UNIX_EPOCH);

    let mut merger = Merger::new();
    for path in files {
        let key = path.to_string_lossy().into_owned();
        let Ok(meta) = path.metadata() else { continue };
        let id = file_id(&meta);
        let prev = state.files.get(&key).cloned().unwrap_or_default();
        let start = if prev.file_id.is_some() && prev.file_id != id { 0 } else { prev.offset };
        let Ok((text, next)) = read_from(path, start, false) else { continue };
        state.files.insert(key, FileMark { offset: next, file_id: id });
        for line in text.lines() {
            for rec in parse_line(line) {
                if rec.timestamp.parse::<Timestamp>().is_ok_and(|t| t >= history_before) {
                    merger.add(rec);
                }
            }
        }
    }

    let mut out = ByModel::new();
    for m in merger.unkeyed {
        add_message(&mut out, &m.model, &m.channels, true);
    }
    for (key, m) in merger.keyed {
        match state.seen.get_mut(&key) {
            // Seen before: count only what grew since (a partial copy read last run).
            Some(s) => {
                let delta = m.channels.saturating_sub(&s.channels);
                add_message(&mut out, &s.model, &delta, false);
                s.channels.max_merge(&m.channels);
                s.at = now_unix;
            }
            None => {
                add_message(&mut out, &m.model, &m.channels, true);
                state.seen.insert(key, SeenMessage { at: now_unix, model: m.model, channels: m.channels });
            }
        }
    }

    state.seen.retain(|_, s| now_unix - s.at <= SEEN_KEEP_SECS);
    state.files.retain(|p, _| std::path::Path::new(p).exists());
    state.last_run_unix = Some(now_unix);
    out
}

/// Full scan: tokens of messages stamped at or after `since`. Files untouched since then are skipped.
pub fn read_since(files: &[PathBuf], since: Timestamp) -> ByModel {
    let since_sys = SystemTime::from(since);
    let mut merger = Merger::new();
    for path in files {
        let fresh = path.metadata().and_then(|m| m.modified()).map(|t| t >= since_sys).unwrap_or(true);
        if !fresh {
            continue;
        }
        let Ok((text, _)) = read_from(path, 0, true) else { continue };
        for line in text.lines() {
            for rec in parse_line(line) {
                if rec.timestamp.parse::<Timestamp>().is_ok_and(|t| t >= since) {
                    merger.add(rec);
                }
            }
        }
    }
    merger.finish()
}
