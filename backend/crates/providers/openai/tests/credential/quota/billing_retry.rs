//! 额度重试和聚合
#[path = "../../../src/credential/quota/billing_backoff.rs"]
mod billing_backoff;
use billing_backoff::RetryState;
use chrono::Utc;
use gateway_admin::ports::provider::QuotaDiagnostic;
use gateway_core::account::CredentialRevision;

fn limited() -> QuotaDiagnostic {
    QuotaDiagnostic {
        code: "platform_rate_limited",
        stage: "credit_grants",
        status: Some(429),
        attempts: 1,
        next_retry_at: None,
        deferred: false,
    }
}

#[test]
fn platform_billing_slow_polling_survives_success_only_for_the_limited_credential() {
    let mut state = RetryState::default();
    let revision = CredentialRevision::new(1).unwrap();
    let now = Utc::now();
    state.failed(
        revision,
        QuotaDiagnostic {
            stage: "oauth_token",
            ..limited()
        },
        None,
        now,
    );
    assert_eq!(state.background_interval(revision).as_secs(), 1800);
    state.failed(revision, limited(), Some(3570), now);
    assert!(state.deferred(revision, now, false).is_some());
    state.succeeded();
    assert!(state.deferred(revision, now, false).is_none());
    assert!(state.last.is_none());
    assert_eq!(state.background_interval(revision).as_secs(), 3900);
    assert_eq!(
        state
            .background_interval(CredentialRevision::new(2).unwrap())
            .as_secs(),
        1800
    );
}

#[test]
fn platform_billing_retries_are_shared_bounded_and_aggregated() {
    let mut state = RetryState::default();
    let revision = CredentialRevision::new(1).unwrap();
    let mut now = Utc::now();
    for delay in [60, 120, 240, 480, 960, 1800, 1800] {
        let failed = state.failed(revision, limited(), None, now);
        let until = now + chrono::Duration::seconds(delay);
        assert_eq!(failed.next_retry_at, Some(until));
        assert!(state.deferred(revision, now, true).unwrap().deferred);
        assert!(state.deferred(revision, now, false).is_some());
        assert!(state.deferred(revision, until, true).is_none());
        now = until;
    }
    let failed = state.failed(revision, limited(), Some(3601), now);
    assert_eq!(failed.attempts, 8);
    assert_eq!(
        failed.next_retry_at,
        Some(now + chrono::Duration::seconds(3601))
    );
    state.reported_at = Some(now);
    assert!(!state.should_report(now));
    assert!(state.should_report(now + chrono::Duration::hours(1)));
    let auth = QuotaDiagnostic {
        code: "refresh_token_reused",
        status: Some(401),
        ..limited()
    };
    let paused = state.failed(revision, auth, None, now);
    assert_eq!(paused.attempts, 1);
    assert!(state.should_report(now));
    assert!(
        state
            .deferred(revision, now + chrono::Duration::days(2), true)
            .is_some()
    );
    assert!(state.deferred(revision, now, false).is_none());
    assert!(
        state
            .deferred(CredentialRevision::new(2).unwrap(), now, true)
            .is_none()
    );
}
