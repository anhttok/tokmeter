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

    pub fn add(&mut self, o: &Channels) {
        self.input += o.input;
        self.output += o.output;
        self.cache_read += o.cache_read;
        self.cache_write_5m += o.cache_write_5m;
        self.cache_write_1h += o.cache_write_1h;
    }

    pub fn total(&self) -> u64 {
        self.input + self.output + self.cache_read + self.cache_write_5m + self.cache_write_1h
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
        t.messages += m.messages;
    }
    t
}
