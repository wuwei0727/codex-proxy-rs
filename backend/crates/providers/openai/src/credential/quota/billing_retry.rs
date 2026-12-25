//! Platform 余额同步和手动刷新共用账号锁、退避和凭据版本
use super::billing_backoff::RetryState;
use super::*;
use chrono::Utc;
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

    pub(super) fn background_interval(
        &self,
        account: &ProviderAccount,
    ) -> Option<std::time::Duration> {
        let entry = self.entry(account.id());
        let state = entry.try_lock().ok()?;
        Some(state.background_interval(account.revision()))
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
            Ok(_) => {
                state.succeeded();
                return result;
            }
            Err(Error::NotFound) => {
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
