//! Token channels kept separate, because each costs a different share of the limit
//! (a cache read is far cheaper than an output token).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Token counts of one API message, or a sum of many.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Channels {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write_5m: u64,
    pub cache_write_1h: u64,
}

impl Channels {
    /// Keep the larger value of each channel. Claude Code writes a message's usage once per
    /// content block and counters only grow, so the per-channel max is the final usage.
    pub fn max_merge(&mut self, o: &Channels) {
        self.input = self.input.max(o.input);
        self.output = self.output.max(o.output);
        self.cache_read = self.cache_read.max(o.cache_read);
        self.cache_write_5m = self.cache_write_5m.max(o.cache_write_5m);
        self.cache_write_1h = self.cache_write_1h.max(o.cache_write_1h);
    }

    /// Saturating, so a corrupt line with absurd counts cannot overflow.
    pub fn add(&mut self, o: &Channels) {
        self.input = self.input.saturating_add(o.input);
        self.output = self.output.saturating_add(o.output);
        self.cache_read = self.cache_read.saturating_add(o.cache_read);
        self.cache_write_5m = self.cache_write_5m.saturating_add(o.cache_write_5m);
        self.cache_write_1h = self.cache_write_1h.saturating_add(o.cache_write_1h);
    }

    /// What grew from `o` to `self`, per channel (never negative).
    pub fn saturating_sub(&self, o: &Channels) -> Channels {
        Channels {
            input: self.input.saturating_sub(o.input),
            output: self.output.saturating_sub(o.output),
            cache_read: self.cache_read.saturating_sub(o.cache_read),
            cache_write_5m: self.cache_write_5m.saturating_sub(o.cache_write_5m),
            cache_write_1h: self.cache_write_1h.saturating_sub(o.cache_write_1h),
        }
    }

    pub fn total(&self) -> u64 {
        [self.input, self.output, self.cache_read, self.cache_write_5m, self.cache_write_1h]
            .iter()
            .fold(0u64, |a, b| a.saturating_add(*b))
    }

    pub fn is_zero(&self) -> bool {
        self.total() == 0
    }
}

/// Totals of one model: summed channels and how many distinct messages they came from.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelTotals {
    #[serde(flatten)]
    pub channels: Channels,
    pub messages: u64,
}

/// Model id → totals. BTreeMap keeps output order stable.
pub type ByModel = BTreeMap<String, ModelTotals>;

/// Sum of every model's channels.
pub fn grand_total(by_model: &ByModel) -> ModelTotals {
    let mut t = ModelTotals::default();
    for m in by_model.values() {
        t.channels.add(&m.channels);
        t.messages = t.messages.saturating_add(m.messages);
    }
    t
}
