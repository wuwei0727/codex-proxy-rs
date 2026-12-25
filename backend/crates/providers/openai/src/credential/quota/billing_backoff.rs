//! 按凭据版本维护余额刷新退避窗口
use chrono::{DateTime, Utc};
use gateway_admin::ports::provider::QuotaDiagnostic;
use gateway_core::account::CredentialRevision;
#[derive(Default)]
pub(super) struct RetryState {
    limited_revision: Option<CredentialRevision>,
    pub(super) last: Option<(CredentialRevision, QuotaDiagnostic)>,
    pub(super) reported_at: Option<DateTime<Utc>>,
}

impl RetryState {
    // 额度接口按小时限流。恢复成功后仍保留该凭据的慢速轮询，避免每次成功后再撞一次 429。
    pub(super) fn background_interval(&self, revision: CredentialRevision) -> std::time::Duration {
        let minutes = if self.limited_revision == Some(revision) {
            65
        } else {
            30
        };
        std::time::Duration::from_secs(minutes * 60)
    }

    pub(super) fn succeeded(&mut self) {
        self.last = None;
        self.reported_at = None;
    }

    pub(super) fn deferred(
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

    pub(super) fn failed(
        &mut self,
        revision: CredentialRevision,
        mut failure: QuotaDiagnostic,
        retry_after: Option<u64>,
        now: DateTime<Utc>,
    ) -> QuotaDiagnostic {
        if failure.status == Some(429) && failure.stage == "credit_grants" {
            self.limited_revision = Some(revision);
        }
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

    pub(super) fn should_report(&self, now: DateTime<Utc>) -> bool {
        self.reported_at
            .is_none_or(|at| now - at >= chrono::Duration::hours(1))
    }
}
