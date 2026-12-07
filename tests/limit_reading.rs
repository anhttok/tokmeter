//! Reading the limit percentage and the stored login, told as stories. No network: responses
//! are shaped like the real ones (identifiers and tokens are made up).

use tokmeter::limits::stored_login::{Identity, LoginError, check_scope, parse_stored};
use tokmeter::limits::usage_api::{UsageError, Window, interpret, parse_body, retry_after_secs};

/// Shape of a real `api/oauth/usage` answer (2026-12), values made up.
const REAL_SHAPE: &str = r#"{
  "five_hour": {"utilization": 5.0, "utilization_precise": 4.6, "resets_at": "2026-12-07T10:10:00.075213+00:00", "limit_dollars": null},
  "seven_day": {"utilization": 23.0, "utilization_precise": 22.3, "resets_at": "2026-12-12T19:00:00.075238+00:00"},
  "seven_day_opus": null,
  "limits": [
    {"kind": "session", "percent": 5, "percent_precise": 4.6, "resets_at": "2026-12-07T10:10:00.075213+00:00"},
    {"kind": "weekly_all", "percent": 23, "percent_precise": 22.3, "resets_at": "2026-12-12T19:00:00.075238+00:00"}
  ],
  "extra_usage": {"is_enabled": false}
}"#;

#[test]
fn the_precise_percentage_is_preferred_over_the_rounded_one() {
    let l = parse_body(REAL_SHAPE).unwrap();
    assert_eq!(l.five_hour, Some(Window { pct: 4.6, resets_at: Some("2026-12-07T10:10:00.075213+00:00".into()) }));
    assert_eq!(l.seven_day.unwrap().pct, 22.3);
}

#[test]
fn an_older_answer_without_the_precise_field_uses_the_rounded_one() {
    let l = parse_body(r#"{"five_hour":{"utilization":41,"resets_at":"x"},"seven_day":{"utilization":22}}"#).unwrap();
    assert_eq!((l.five_hour.unwrap().pct, l.seven_day.unwrap().pct), (41.0, 22.0));
}

#[test]
fn an_answer_with_only_the_limits_list_still_gives_both_windows() {
    let l = parse_body(r#"{"limits":[{"kind":"session","percent":12},{"kind":"weekly_all","percent_precise":7.5}]}"#).unwrap();
    assert_eq!((l.five_hour.unwrap().pct, l.seven_day.unwrap().pct), (12.0, 7.5));
}

#[test]
fn an_answer_without_any_window_is_reported_as_unexpected() {
    assert!(matches!(parse_body(r#"{"something_else":1}"#), Err(UsageError::BadBody(_))));
    assert!(matches!(parse_body("<html>"), Err(UsageError::BadBody(_))));
}

#[test]
fn http_errors_become_clear_reasons() {
    assert_eq!(interpret(401, None, ""), Err(UsageError::Expired));
    assert_eq!(interpret(403, None, ""), Err(UsageError::Forbidden));
    assert_eq!(interpret(500, None, ""), Err(UsageError::Http(500)));
}

#[test]
fn being_rate_limited_backs_off_for_as_long_as_the_server_asks() {
    assert_eq!(interpret(429, Some("120"), ""), Err(UsageError::RateLimited { retry_after_secs: 120 }));
    assert_eq!(retry_after_secs(Some("Wed, 21 Oct 2026 07:28:00 GMT")), 600, "a date falls back to 10 min");
    assert_eq!(retry_after_secs(None), 600);
    assert_eq!(retry_after_secs(Some("0")), 60, "the server says 0 on back-to-back calls; still wait a minute");
}

/// Shape Claude Code stores in the Keychain / `.credentials.json`, values made up.
const STORED: &str = r#"{"claudeAiOauth":{"accessToken":"tok-test","refreshToken":"ref-test","expiresAt":1796648074839,
  "scopes":["user:inference","user:profile"],"subscriptionType":"team","rateLimitTier":"default_claude_max_5x",
  "accountUuid":"acc-1","organizationUuid":"org-1"}}"#;

#[test]
fn the_stored_login_gives_the_token_and_which_account_and_plan_it_belongs_to() {
    let l = parse_stored(STORED).unwrap();
    assert_eq!(l.access_token, "tok-test");
    assert_eq!(l.expires_at_ms, Some(1796648074839));
    assert_eq!(
        l.identity,
        Identity {
            account: Some("acc-1".into()),
            org: Some("org-1".into()),
            plan: Some("team".into()),
            tier: Some("default_claude_max_5x".into()),
        }
    );
}

#[test]
fn a_token_without_the_usage_scope_is_refused_before_any_request() {
    let setup_token = STORED.replace(r#","user:profile""#, "");
    let l = parse_stored(&setup_token).unwrap();
    assert_eq!(check_scope(l), Err(LoginError::MissingUsageScope));
}

#[test]
fn a_store_without_a_token_is_no_login() {
    assert!(parse_stored(r#"{"claudeAiOauth":{"accessToken":""}}"#).is_none());
    assert!(parse_stored(r#"{"other":{}}"#).is_none());
    assert!(parse_stored("not json").is_none());
}

// ---- statusline tap -----------------------------------------------------------------------

use tokmeter::limits::statusline_tap::{Tapped, fresh, parse_statusline};

/// Shape of the JSON Claude Code pipes to the statusline command (trimmed).
const STATUSLINE: &str = r#"{"session_id":"s","model":{"id":"claude-opus-5-5"},"context_window":{"used_percentage":40},
  "rate_limits":{"five_hour":{"used_percentage":23.5,"resets_at":1796648000},"seven_day":{"used_percentage":22.4,"resets_at":1797100000}}}"#;

#[test]
fn the_statusline_json_gives_both_windows_with_decimals() {
    let l = parse_statusline(STATUSLINE).unwrap();
    let five = l.five_hour.unwrap();
    assert_eq!(five.pct, 23.5);
    assert_eq!(five.resets_at.as_deref(), Some("2026-12-07T12:53:20Z"));
    assert_eq!(l.seven_day.unwrap().pct, 22.4);
}

#[test]
fn a_statusline_json_without_rate_limits_saves_nothing() {
    assert!(parse_statusline(r#"{"session_id":"s","model":{"id":"x"}}"#).is_none(), "API-key logins have no rate_limits");
    assert!(parse_statusline("garbage").is_none());
}

#[test]
fn tapped_limits_are_used_only_while_fresh() {
    let tapped = Tapped { at: 1000, limits: parse_statusline(STATUSLINE).unwrap() };
    assert!(fresh(Some(tapped.clone()), 1000 + 600, 600).is_some(), "10 minutes old is still fresh");
    assert!(fresh(Some(tapped.clone()), 1000 + 601, 600).is_none(), "older falls back to the API");
    assert!(fresh(Some(tapped), 900, 600).is_none(), "a tap from the future (clock change) is ignored");
    assert!(fresh(None, 1000, 600).is_none());
}
