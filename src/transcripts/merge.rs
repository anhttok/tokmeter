//! Count each API message once.
//!
//! Records with the same key are merged with a per-channel max (t3code's rule): Claude Code
//! repeats a message's usage on every content block, and a partial copy can carry smaller
//! counters than the final one. The first copy fixes the model. Records without a key are
//! counted as they come.

use crate::tokens::{ByModel, Channels};
use crate::transcripts::parse::UsageRecord;
use rustc_hash::FxHashMap;

/// Merged usage of one message.
#[derive(Debug, Clone)]
pub struct Merged {
    pub model: String,
    pub channels: Channels,
}

#[derive(Default)]
pub struct Merger {
    pub keyed: FxHashMap<String, Merged>,
    pub unkeyed: Vec<Merged>,
}

impl Merger {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, rec: UsageRecord) {
        let merged = Merged { model: rec.model, channels: rec.channels };
        match rec.key {
            Some(k) => {
                self.keyed.entry(k).and_modify(|m| m.channels.max_merge(&merged.channels)).or_insert(merged);
            }
            None => self.unkeyed.push(merged),
        }
    }

    /// Per-model totals; zero-usage messages are left out.
    pub fn finish(self) -> ByModel {
        let mut out = ByModel::new();
        for m in self.keyed.into_values().chain(self.unkeyed) {
            add_message(&mut out, &m.model, &m.channels, true);
        }
        out
    }
}

/// Add one message's channels to `out`. `new_message` false = a later delta of a message
/// already counted (its tokens add, the message count does not).
pub fn add_message(out: &mut ByModel, model: &str, ch: &Channels, new_message: bool) {
    if ch.is_zero() {
        return;
    }
    let t = out.entry(model.to_owned()).or_default();
    t.channels.add(ch);
    if new_message {
        t.messages = t.messages.saturating_add(1);
    }
}
