//! Platform 余额同步和手动刷新共用账号锁、退避和凭据版本
use super::*;
use chrono::{DateTime, Utc};
use gateway_admin::ports::provider::QuotaDiagnostic;
use gateway_core::diagnostics::OperationalFailure;
use tokio::sync::Mutex;

#[derive(Default)]
pub(super) struct BillingRetries {
    accounts: std::sync::Mutex<BTreeMap<ProviderAccountId, Arc<Mutex<RetryState>>>>,
}

impl BillingRetries {
    pub(super) fn retain_accounts(&self, accounts: &[ProviderAccount]) {
        let active: BTreeSet<_> = accounts.iter().map(ProviderAccount::id).collect();
        self.accounts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .retain(|id, state| Arc::strong_count(state) > 1 || active.contains(id));
    }

    fn entry(&self, id: &ProviderAccountId) -> Arc<Mutex<RetryState>> {
        self.accounts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .entry(id.clone())
            .or_default()
            .clone()
    }
}

#[derive(Default)]
struct RetryState {
    last: Option<(CredentialRevision, QuotaDiagnostic)>,
    reported_at: Option<DateTime<Utc>>,
}

impl RetryState {
    fn deferred(
        &self,
        revision: CredentialRevision,
        now: DateTime<Utc>,
        background: bool,
    ) -> Option<QuotaDiagnostic> {
        let (version, mut last) = self.last?;
        if version != revision || !last.next_retry_at.map_or(background, |at| at > now) {
            return None;
        }
        last.deferred = true;
        Some(last)
    }

    fn failed(
        &mut self,
        revision: CredentialRevision,
        mut failure: QuotaDiagnostic,
        retry_after: Option<u64>,
        now: DateTime<Utc>,
    ) -> QuotaDiagnostic {
        if let Some((version, last)) = self.last
            && version == revision
            && last.code == failure.code
            && last.stage == failure.stage
            && last.status == failure.status
        {
            failure.attempts = last.attempts.saturating_add(1);
        } else {
            self.reported_at = None;
        }
        if !matches!(failure.status, Some(401 | 403))
            && !matches!(failure.code, "refresh_token_reused" | "session_expired")
        {
            let delay = (60u64 << (failure.attempts - 1).min(5)).min(1800);
            let seconds = retry_after.filter(|s| *s > 0).unwrap_or(delay);
            failure.next_retry_at = Some(
                i64::try_from(seconds)
                    .ok()
                    .and_then(chrono::Duration::try_seconds)
                    .and_then(|d| now.checked_add_signed(d))
                    .unwrap_or(DateTime::<Utc>::MAX_UTC),
            );
        }
        self.last = Some((revision, failure));
        failure
    }

    fn should_report(&self, now: DateTime<Utc>) -> bool {
        self.reported_at
            .is_none_or(|at| now - at >= chrono::Duration::hours(1))
    }
}

impl CodexCredentialQuotaService {
    pub(super) async fn refresh_billing(
        &self,
        account: &ProviderAccount,
        background: bool,
    ) -> Result<CodexAccountQuotaSnapshot, CodexCredentialQuotaError> {
        use CodexCredentialQuotaError as Error;
        let entry = self.billing_retries.entry(account.id());
        let mut state = entry.lock().await;
        // 排队期间另一个请求可能已轮换凭据，旧快照不得绕过新版本的退避
        let revision = state
            .last
            .map(|(version, _)| version)
            .filter(|version| version.get() > account.revision().get())
            .unwrap_or(account.revision());
        if let Some(diagnostic) = state.deferred(revision, Utc::now(), background) {
            return Err(Error::Platform {
                diagnostic,
                revision,
                retry_after: None,
            });
        }
        let mut result =
            super::platform_billing::refresh_api_key_platform_billing(self.store.as_ref(), account)
                .await;
        let now = Utc::now();
        let diagnostic = match &mut result {
            Ok(_) | Err(Error::NotFound) => {
                *state = RetryState::default();
                return result;
            }
            Err(Error::Platform {
                diagnostic,
                revision,
                retry_after,
            }) => {
                *diagnostic = state.failed(*revision, *diagnostic, *retry_after, now);
                *diagnostic
            }
            Err(error) => {
                let code = match error {
                    Error::RevisionConflict => "platform_revision_conflict",
                    Error::InvalidCredentialData => "credential_data_invalid",
                    Error::Store { .. } | Error::Repository(_) => "platform_store_failed",
                    _ => "platform_sync_failed",
                };
                state.failed(
                    revision,
                    QuotaDiagnostic {
                        code,
                        stage: "platform_billing",
                        status: None,
                        attempts: 1,
                        next_retry_at: None,
                        deferred: false,
                    },
                    None,
                    now,
                )
            }
        };
        if background
            && state.should_report(now)
            && let Some(sink) = &self.diagnostics
        {
            let mut event = OperationalFailure::new(
                "provider",
                "platform_billing_sync",
                diagnostic.code,
                serde_json::json!({"quota":diagnostic}).to_string(),
            );
            event.account_id = Some(account.id().clone());
            event.provider_kind = Some(account.provider().clone());
            event.account_snapshot = Some(
                gateway_core::account::AccountHistorySnapshot::from_account(account),
            );
            event.upstream_status = diagnostic.status;
            if sink.record_failure(event).await.is_ok() {
                state.reported_at = Some(now);
            } else {
                tracing::warn!(account_id = %account.id(), "Platform billing diagnostic could not be recorded");
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
