//! Reading transcripts: incrementally (only bytes appended since the last run) for `sample`,
//! or a full scan over a time window for `tokens --since`.

use crate::tokens::ByModel;
use crate::transcripts::merge::Merger;
use crate::transcripts::parse::parse_line;
use jiff::Timestamp;
use rustc_hash::FxHashSet;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::time::SystemTime;

/// How long a counted message key is remembered, so a message whose lines straddle two runs
/// is not counted twice.
const SEEN_KEEP_SECS: i64 = 3600;

/// Persisted between runs.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct ReadState {
    /// File path → byte offset already read (always at a line boundary).
    pub offsets: BTreeMap<String, u64>,
    /// Message key → unix seconds when it was counted.
    pub seen: BTreeMap<String, i64>,
}

/// Bytes appended to `path` since `offset`, cut after the last complete line.
/// Returns the lines and the new offset. A file shorter than `offset` was rewritten: read from 0.
fn read_appended(path: &PathBuf, offset: u64) -> std::io::Result<(String, u64)> {
    let mut f = File::open(path)?;
    let size = f.metadata()?.len();
    let start = if size < offset { 0 } else { offset };
    if size == start {
        return Ok((String::new(), start));
    }
    f.seek(SeekFrom::Start(start))?;
    let mut buf = Vec::with_capacity((size - start) as usize);
    f.take(size - start).read_to_end(&mut buf)?;
    let Some(last_nl) = memchr::memrchr(b'\n', &buf) else {
        return Ok((String::new(), start));
    };
    buf.truncate(last_nl + 1);
    let next = start + buf.len() as u64;
    Ok((String::from_utf8_lossy(&buf).into_owned(), next))
}

/// Tokens appended to `files` since the offsets in `state`; updates `state`.
/// On the first run (`state.offsets` empty) offsets jump to end of file and nothing is counted.
pub fn read_incremental(files: &[PathBuf], state: &mut ReadState, now_unix: i64) -> ByModel {
    let first_run = state.offsets.is_empty();
    let seen: FxHashSet<String> = state.seen.keys().cloned().collect();
    let mut merger = Merger::new();
    for path in files {
        let key = path.to_string_lossy().into_owned();
        if first_run {
            if let Ok(m) = path.metadata() {
                state.offsets.insert(key, m.len());
            }
            continue;
        }
        let offset = state.offsets.get(&key).copied().unwrap_or(0);
        let Ok((text, next)) = read_appended(path, offset) else { continue };
        state.offsets.insert(key, next);
        for line in text.lines() {
            for rec in parse_line(line) {
                merger.add(rec, &seen);
            }
        }
    }
    for k in merger.keys() {
        state.seen.insert(k.clone(), now_unix);
    }
    state.seen.retain(|_, t| now_unix - *t <= SEEN_KEEP_SECS);
    state.offsets.retain(|p, _| std::path::Path::new(p).exists());
    merger.finish()
}

/// Full scan: tokens of messages stamped at or after `since`. Files untouched since then are skipped.
pub fn read_since(files: &[PathBuf], since: Timestamp) -> ByModel {
    let since_sys = SystemTime::from(since);
    let mut merger = Merger::new();
    let none = FxHashSet::default();
    for path in files {
        let fresh = path.metadata().and_then(|m| m.modified()).map(|t| t >= since_sys).unwrap_or(true);
        if !fresh {
            continue;
        }
        let Ok((text, _)) = read_appended(path, 0) else { continue };
        for line in text.lines() {
            for rec in parse_line(line) {
                let in_window = rec.timestamp.parse::<Timestamp>().map(|t| t >= since).unwrap_or(false);
                if in_window {
                    merger.add(rec, &none);
                }
            }
        }
    }
    merger.finish()
}
