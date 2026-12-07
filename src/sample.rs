//! One sample: the limit percentages now, and the tokens this machine spent since the last one.

use crate::limits::account_profile;
use crate::limits::statusline_tap::{self, Tapped};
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
    /// Where the percentages came from: `statusline` (tap) or `api`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Why the percentages are missing, when they are.
    pub error: Option<String>,
}

/// Statusline limits younger than this are used instead of calling the API.
const TAP_MAX_AGE_SECS: i64 = 600;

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

/// Percentages, where they came from, and why they are missing.
struct Read {
    limits: Option<usage_api::Limits>,
    source: Option<String>,
    error: Option<String>,
}

/// Fresh statusline limits first (no request). When the tap lacks a window (statusline input
/// often carries only one), ask the API, honouring a 429 backoff; if that fails too, keep what
/// the tap has.
fn read_limits(state: &mut State, tapped: Option<Tapped>, now_unix: i64) -> (Identity, Read) {
    let login = stored_login::load();
    let mut identity = login.as_ref().map(|l| l.identity.clone()).unwrap_or_default();
    // Without a readable login (logged out, locked keychain over SSH) the tokens still get an account.
    account_profile::fill_missing_ids(&mut identity);
    let tap = statusline_tap::fresh(tapped, now_unix, TAP_MAX_AGE_SECS);
    if let Some(l) = tap.as_ref().filter(|l| l.five_hour.is_some() && l.seven_day.is_some()) {
        return (identity, Read { limits: Some(l.clone()), source: Some("statusline".into()), error: None });
    }
    let (id, api, error) = match login {
        Ok(l) => call_api(state, l, now_unix),
        Err(e) => (identity, None, Some(e.to_string())),
    };
    match (api, tap) {
        (Some(l), _) => (id, Read { limits: Some(l), source: Some("api".into()), error: None }),
        (None, Some(l)) => (id, Read { limits: Some(l), source: Some("statusline".into()), error }),
        (None, None) => (id, Read { limits: None, source: None, error }),
    }
}

fn call_api(state: &mut State, login: stored_login::StoredLogin, now_unix: i64) -> (Identity, Option<usage_api::Limits>, Option<String>) {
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
pub fn take(state: &mut State, tapped: Option<Tapped>) -> Sample {
    let now = Timestamp::now();
    let now_unix = now.as_second();
    let files = discover::list_transcripts(&discover::config_roots());
    let tokens = reader::read_incremental(&files, &mut state.read, now_unix);
    let (id, Read { limits, source, error }) = read_limits(state, tapped, now_unix);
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
        source,
        error,
    };
    state.last_sample = Some(sample.ts.clone());
    sample
}

/// What a sample would say right now, without remembering anything (`tokmeter now`).
pub fn peek(state: &State, tapped: Option<Tapped>) -> Sample {
    take(&mut state.clone(), tapped)
}
