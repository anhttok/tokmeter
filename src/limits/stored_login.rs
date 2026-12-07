//! The login Claude Code already stores: OAuth access token plus who/which plan it belongs to.
//! Read-only: tokmeter never refreshes or writes it, because refresh tokens are single-use and
//! refreshing here could sign Claude Code out.
//!
//! Order: `TOKMETER_OAUTH_TOKEN` env (tests / manual) → macOS Keychain item
//! `Claude Code-credentials` → `<config dir>/.credentials.json`.

use serde::Deserialize;
use std::path::PathBuf;
use std::process::Command;

const KEYCHAIN_SERVICE: &str = "Claude Code-credentials";
const USAGE_SCOPE: &str = "user:profile";
const STORED_FILE: &str = ".credentials.json";

/// Which account and plan a sample belongs to. `None` when the source does not say.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Identity {
    pub account: Option<String>,
    pub org: Option<String>,
    /// `subscriptionType`, e.g. `pro`, `max`, `team`.
    pub plan: Option<String>,
    /// `rateLimitTier`, e.g. `default_claude_max_5x`. Decides how big 1% is.
    pub tier: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredLogin {
    pub access_token: String,
    /// Expiry in unix milliseconds, when known.
    pub expires_at_ms: Option<i64>,
    /// `None` when the source does not list scopes (env override).
    pub scopes: Option<Vec<String>>,
    pub identity: Identity,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoginError {
    NotFound,
    MissingUsageScope,
}

impl std::fmt::Display for LoginError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound => write!(f, "no Claude Code login found (run `claude` and log in)"),
            Self::MissingUsageScope => write!(
                f,
                "the stored token cannot read usage (no {USAGE_SCOPE} scope; a `claude setup-token` token?). Run `claude auth login`"
            ),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stored {
    claude_ai_oauth: Option<Oauth>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Oauth {
    access_token: Option<String>,
    expires_at: Option<i64>,
    scopes: Option<Vec<String>>,
    subscription_type: Option<String>,
    rate_limit_tier: Option<String>,
    account_uuid: Option<String>,
    organization_uuid: Option<String>,
}

/// Parse the JSON Claude Code stores (same shape in the Keychain and in the file).
pub fn parse_stored(json: &str) -> Option<StoredLogin> {
    let o = serde_json::from_str::<Stored>(json).ok()?.claude_ai_oauth?;
    let access_token = o.access_token.filter(|t| !t.is_empty())?;
    Some(StoredLogin {
        access_token,
        expires_at_ms: o.expires_at,
        scopes: o.scopes,
        identity: Identity { account: o.account_uuid, org: o.organization_uuid, plan: o.subscription_type, tier: o.rate_limit_tier },
    })
}

fn from_keychain() -> Option<StoredLogin> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let out = Command::new("/usr/bin/security").args(["find-generic-password", "-s", KEYCHAIN_SERVICE, "-w"]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    parse_stored(String::from_utf8_lossy(&out.stdout).trim())
}

fn stored_files() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::env::var("CLAUDE_CONFIG_DIR")
        .ok()
        .map(|s| s.split(',').map(str::trim).filter(|d| !d.is_empty()).map(|d| PathBuf::from(d).join(STORED_FILE)).collect())
        .unwrap_or_default();
    if let Some(h) = dirs::home_dir() {
        v.push(h.join(".claude").join(STORED_FILE));
    }
    v
}

/// Find the login and check its token may read usage.
pub fn load() -> Result<StoredLogin, LoginError> {
    if let Ok(t) = std::env::var("TOKMETER_OAUTH_TOKEN")
        && !t.trim().is_empty()
    {
        return Ok(StoredLogin { access_token: t.trim().to_owned(), expires_at_ms: None, scopes: None, identity: Identity::default() });
    }
    let found =
        from_keychain().or_else(|| stored_files().iter().find_map(|p| std::fs::read_to_string(p).ok().and_then(|s| parse_stored(&s))));
    let mut login = found.ok_or(LoginError::NotFound)?;
    super::account_profile::fill_missing_ids(&mut login.identity);
    check_scope(login)
}

/// A token listing scopes must include the usage scope; one without a list is tried as is.
pub fn check_scope(l: StoredLogin) -> Result<StoredLogin, LoginError> {
    match &l.scopes {
        Some(s) if !s.iter().any(|x| x == USAGE_SCOPE) => Err(LoginError::MissingUsageScope),
        _ => Ok(l),
    }
}
