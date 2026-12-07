//! Where Claude Code keeps its transcripts.
//!
//! Roots: every directory in `CLAUDE_CONFIG_DIR` (comma separated, as ccusage reads it), else
//! `~/.claude` and `~/.config/claude` (XDG path of some Claude Code versions). Transcripts:
//! `<root>/projects/**/*.jsonl`, which includes `subagents/` files.

use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// Config roots that contain a `projects/` directory.
pub fn config_roots() -> Vec<PathBuf> {
    let candidates: Vec<PathBuf> = match std::env::var("CLAUDE_CONFIG_DIR") {
        Ok(v) if !v.trim().is_empty() => v
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .collect(),
        _ => dirs::home_dir().map(|h| vec![h.join(".claude"), h.join(".config").join("claude")]).unwrap_or_default(),
    };
    // Canonical paths, deduped: the same directory reached twice (symlink) is read once.
    let mut roots: Vec<PathBuf> = candidates
        .into_iter()
        .filter(|d| d.join("projects").is_dir())
        .map(|d| d.canonicalize().unwrap_or(d))
        .collect();
    roots.sort();
    roots.dedup();
    roots
}

/// Every `*.jsonl` under `<root>/projects`, for each root. Unreadable entries are skipped.
pub fn list_transcripts(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for root in roots {
        for entry in WalkDir::new(root.join("projects")).into_iter().filter_map(Result::ok) {
            if entry.file_type().is_file() && is_jsonl(entry.path()) {
                out.push(entry.into_path());
            }
        }
    }
    out.sort();
    out
}

fn is_jsonl(p: &Path) -> bool {
    p.extension().is_some_and(|e| e == "jsonl")
}
