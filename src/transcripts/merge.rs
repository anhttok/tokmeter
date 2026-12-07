//! Count each API message once.
//!
//! Records with the same key are merged with a per-channel max (t3code's rule): Claude Code
//! repeats a message's usage on every content block, and a partial copy can carry smaller
//! counters than the final one. The first copy fixes the model. Records without a key are
//! counted as they come.

use crate::tokens::{ByModel, Channels};
use crate::transcripts::parse::UsageRecord;
use rustc_hash::{FxHashMap, FxHashSet};

#[derive(Default)]
pub struct Merger {
    keyed: FxHashMap<String, (String, Channels)>,
    unkeyed: Vec<(String, Channels)>,
}

impl Merger {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a record unless `already_counted` holds its key (counted by an earlier run).
    pub fn add(&mut self, rec: UsageRecord, already_counted: &FxHashSet<String>) {
        match rec.key {
            Some(k) if already_counted.contains(&k) => {}
            Some(k) => {
                self.keyed
                    .entry(k)
                    .and_modify(|(_, ch)| ch.max_merge(&rec.channels))
                    .or_insert((rec.model, rec.channels));
            }
            None => self.unkeyed.push((rec.model, rec.channels)),
        }
    }

    /// Keys merged so far (to remember across runs).
    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.keyed.keys()
    }

    /// Per-model totals; zero-usage messages are left out.
    pub fn finish(self) -> ByModel {
        let mut out = ByModel::new();
        for (model, ch) in self.keyed.into_values().chain(self.unkeyed) {
            if ch.is_zero() {
                continue;
            }
            let t = out.entry(model).or_default();
            t.channels.add(&ch);
            t.messages += 1;
        }
        out
    }
}
