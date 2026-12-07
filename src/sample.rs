//! One sample: the limit percentages now, and the tokens this machine spent since the last one.

use crate::limits::stored_login::{self, Identity};
use crate::limits::usage_api::{self, UsageError, Window};
use crate::store::State;
use crate::tokens::ByModel;
use crate::transcripts::{discover, reader};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

/// One line of `samples.jsonl`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    /// When this sample was taken (RFC 3339, UTC).
    pub ts: String,
    /// When the previous sample was taken; `tokens` covers `since..ts`. `None` on the first sample.
    pub since: Option<String>,
    pub host: String,
    pub account: Option<String>,
    pub org: Option<String>,
    pub plan: Option<String>,
    pub tier: Option<String>,
    pub five_hour: Option<Window>,
    pub seven_day: Option<Window>,
    #[serde(default)]
    pub tokens: ByModel,
    /// Why the percentages are missing, when they are.
    pub error: Option<String>,
}

/// Machine name from the `hostname` command (Windows: `COMPUTERNAME`). `$HOSTNAME` is not
/// trusted: servers often set it to a bind address such as `0.0.0.0`.
fn hostname() -> String {
    std::process::Command::new("hostname")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| "unknown".into())
}

/// Percentages + identity, honouring a backoff left by an earlier 429.
fn read_limits(state: &mut State, now_unix: i64) -> (Identity, Option<usage_api::Limits>, Option<String>) {
    let login = match stored_login::load() {
        Ok(l) => l,
        Err(e) => return (Identity::default(), None, Some(e.to_string())),
    };
    if let Some(until) = state.backoff_until.filter(|u| *u > now_unix) {
        return (login.identity, None, Some(format!("backing off after a 429 for {}s more", until - now_unix)));
    }
    state.backoff_until = None;
    match usage_api::fetch(&login.access_token) {
        Ok(l) => (login.identity, Some(l), None),
        Err(e) => {
            if let UsageError::RateLimited { retry_after_secs } = e {
                state.backoff_until = Some(now_unix + retry_after_secs as i64);
            }
            (login.identity, None, Some(e.to_string()))
        }
    }
}

/// Take a sample and advance `state` (the caller appends it and saves the state under the lock).
pub fn take(state: &mut State) -> Sample {
    let now = Timestamp::now();
    let now_unix = now.as_second();
    let files = discover::list_transcripts(&discover::config_roots());
    let tokens = reader::read_incremental(&files, &mut state.read, now_unix);
    let (id, limits, error) = read_limits(state, now_unix);
    let sample = Sample {
        ts: now.to_string(),
        since: state.last_sample.clone(),
        host: hostname(),
        account: id.account,
        org: id.org,
        plan: id.plan,
        tier: id.tier,
        five_hour: limits.as_ref().and_then(|l| l.five_hour.clone()),
        seven_day: limits.as_ref().and_then(|l| l.seven_day.clone()),
        tokens,
        error,
    };
    state.last_sample = Some(sample.ts.clone());
    sample
}

/// What a sample would say right now, without remembering anything (`tokmeter now`).
pub fn peek(state: &State) -> Sample {
    take(&mut state.clone())
}
