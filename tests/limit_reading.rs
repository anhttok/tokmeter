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

use tokmeter::limits::account_profile::parse_profile;
use tokmeter::limits::statusline_tap::{Tapped, fresh, parse_statusline};
use tokmeter::limits::usage_api::Limits;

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
    let tapped = Tapped::merge(None, 1000, parse_statusline(STATUSLINE).unwrap());
    assert!(fresh(Some(tapped.clone()), 1000 + 600, 600).is_some(), "10 minutes old is still fresh");
    assert!(fresh(Some(tapped.clone()), 1000 + 601, 600).is_none(), "older falls back to the API");
    assert!(fresh(Some(tapped), 900, 600).is_none(), "a tap from the future (clock change) is ignored");
    assert!(fresh(None, 1000, 600).is_none());
}

const ONLY_WEEKLY: &str = r#"{"rate_limits":{"seven_day":{"used_percentage":30.0,"resets_at":1797100000}}}"#;

#[test]
fn a_refresh_with_only_one_window_keeps_the_other_windows_last_reading() {
    let first = Tapped::merge(None, 1000, parse_statusline(STATUSLINE).unwrap());
    let later = Tapped::merge(Some(first), 1200, parse_statusline(ONLY_WEEKLY).unwrap());
    let now = fresh(Some(later), 1300, 600).unwrap();
    assert_eq!(now.five_hour.unwrap().pct, 23.5, "the 5-hour reading from the first refresh survives");
    assert_eq!(now.seven_day.unwrap().pct, 30.0, "the weekly reading is the newer one");
}

#[test]
fn a_kept_window_goes_stale_by_its_own_age_not_the_newest_refresh() {
    let first = Tapped::merge(None, 1000, parse_statusline(STATUSLINE).unwrap());
    let later = Tapped::merge(Some(first), 1500, parse_statusline(ONLY_WEEKLY).unwrap());
    let now: Limits = fresh(Some(later), 1000 + 601, 600).unwrap();
    assert!(now.five_hour.is_none(), "5-hour was last read 601 s ago");
    assert_eq!(now.seven_day.unwrap().pct, 30.0);
}

/// A statusline JSON with one 5-hour reading; `reset` is the unix second it resets at.
fn five_hour_reading(pct: f64, reset: i64) -> Limits {
    parse_statusline(&format!(r#"{{"rate_limits":{{"five_hour":{{"used_percentage":{pct},"resets_at":{reset}}}}}}}"#)).unwrap()
}

/// What the 5-hour window reads after these refreshes, `(read at, pct, reset)` in order.
fn five_hour_after(refreshes: &[(i64, f64, i64)], now: i64) -> Option<f64> {
    let mut tapped = None;
    for &(at, pct, reset) in refreshes {
        tapped = Some(Tapped::merge(tapped, at, five_hour_reading(pct, reset)));
    }
    fresh(tapped, now, 600)?.five_hour.map(|w| w.pct)
}

const RESET: i64 = 1_796_648_000;

#[test]
fn an_idle_session_repeating_an_older_lower_percentage_does_not_win() {
    let seen = five_hour_after(&[(1000, 12.0, RESET), (1010, 9.0, RESET)], 1020);
    assert_eq!(seen, Some(12.0), "usage only rises within a window; 9% is a stale session");
}

#[test]
fn a_stale_lower_reading_does_not_keep_the_highest_one_looking_fresh() {
    let seen = five_hour_after(&[(1000, 12.0, RESET), (1500, 9.0, RESET)], 1000 + 601);
    assert_eq!(seen, None, "12% was last really seen 601 s ago, so the API is asked instead");
}

#[test]
fn a_reading_for_the_previous_window_is_ignored_and_a_new_window_replaces_the_old() {
    let five_h = 5 * 3600;
    assert_eq!(five_hour_after(&[(1000, 3.0, RESET), (1010, 40.0, RESET - five_h)], 1020), Some(3.0));
    assert_eq!(five_hour_after(&[(1000, 40.0, RESET), (1010, 1.0, RESET + five_h)], 1020), Some(1.0));
}

#[test]
fn a_window_that_has_already_reset_is_not_used() {
    assert_eq!(five_hour_after(&[(RESET - 60, 50.0, RESET)], RESET + 1), None);
}

#[test]
fn an_idle_session_repeating_the_same_percentage_lets_the_reading_age_out() {
    // Usage on another machine would not show here, so an unchanged value must not stay fresh.
    let seen = five_hour_after(&[(1000, 12.0, RESET), (1300, 12.0, RESET), (1590, 12.0, RESET)], 1000 + 601);
    assert_eq!(seen, None, "12% was first seen 601 s ago and never rose: ask the API instead");
}

#[test]
fn a_login_without_an_account_id_is_identified_from_claude_codes_global_config() {
    let config = r#"{"numStartups": 3, "oauthAccount": {"accountUuid": "acc-made-up", "organizationUuid": "org-made-up", "emailAddress": "x@example.com"}}"#;
    assert_eq!(parse_profile(config), Some((Some("acc-made-up".into()), Some("org-made-up".into()))));
    assert_eq!(parse_profile(r#"{"numStartups": 3}"#), None, "logged out: nothing to fill in");
}
