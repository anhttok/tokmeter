//! Fallback for which account a login belongs to.
//!
//! Older or keychain-stored logins often lack `accountUuid`. Claude Code also keeps the signed-in
//! account in its global config `.claude.json` (`oauthAccount.accountUuid` / `organizationUuid`).
//! Only those two ids are read; email and names are never touched.

use super::stored_login::Identity;
use serde_json::Value;
use std::path::PathBuf;

/// `<CLAUDE_CONFIG_DIR>/.claude.json` for each configured dir, then `~/.claude.json`.
fn profile_files() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::env::var("CLAUDE_CONFIG_DIR")
        .ok()
        .map(|s| s.split(',').map(str::trim).filter(|d| !d.is_empty()).map(|d| PathBuf::from(d).join(".claude.json")).collect())
        .unwrap_or_default();
    if let Some(h) = dirs::home_dir() {
        v.push(h.join(".claude.json"));
    }
    v
}

/// `(account, org)` ids from a `.claude.json` body.
pub fn parse_profile(json: &str) -> Option<(Option<String>, Option<String>)> {
    let v: Value = serde_json::from_str(json).ok()?;
    let a = v.get("oauthAccount")?;
    let id = |k: &str| a.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned);
    let ids = (id("accountUuid"), id("organizationUuid"));
    (ids.0.is_some() || ids.1.is_some()).then_some(ids)
}

/// Fill a missing account / org id from Claude Code's global config.
pub fn fill_missing_ids(identity: &mut Identity) {
    if identity.account.is_some() && identity.org.is_some() {
        return;
    }
    let found = profile_files().iter().find_map(|p| std::fs::read_to_string(p).ok().and_then(|s| parse_profile(&s)));
    if let Some((account, org)) = found {
        identity.account = identity.account.take().or(account);
        identity.org = identity.org.take().or(org);
    }
}
