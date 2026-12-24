//! 原因链与上游正文的受控诊断投影，不参与普通错误格式化

use super::{ErrorSource, RawUpstreamError};

/// 仅保存选号时的计数和策略，不包含账号标识、模型或凭据
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountCapacityDiagnostic {
    pub reason: CapacityReason,
    pub candidate_count: usize,
    pub wait_candidate_count: usize,
    pub lease_busy_count: usize,
    pub frozen_count: usize,
    pub used_slots: Option<u64>,
    pub total_slots: Option<u64>,
    pub queue_limit: u32,
    pub queue_timeout_ms: u64,
    pub retry_after_ms: Option<u64>,
    pub pinned: bool,
    pub queue_rejected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapacityReason {
    AccountConcurrencyFull,
    AccountLeaseBusy,
    AccountRateLimitCooldown,
    AccountQueueDisabled,
    AccountCapacityUnavailable,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ErrorDetails(String);

impl ErrorDetails {
    #[must_use]
    pub fn capture(
        source: Option<&ErrorSource>,
        upstream: Option<&RawUpstreamError>,
        redacted: bool,
    ) -> Option<Self> {
        Self::capture_with_observations(source, upstream, redacted, None, None, None)
    }

    pub(super) fn capture_with_observations(
        source: Option<&ErrorSource>,
        upstream: Option<&RawUpstreamError>,
        redacted: bool,
        retry: Option<(&'static str, bool)>,
        capacity: Option<&AccountCapacityDiagnostic>,
        continuation: Option<serde_json::Value>,
    ) -> Option<Self> {
        if source.is_none()
            && upstream.is_none()
            && retry.is_none()
            && capacity.is_none()
            && continuation.is_none()
        {
            return None;
        }
        let mut details = serde_json::json!({
            "causes": source.map(ErrorSource::snapshot),
            "upstream": upstream.map(RawUpstreamError::as_str),
            "redacted": redacted,
        });
        if let Some((reason, safe)) = retry {
            details["retry"] = serde_json::json!({"reason":reason,"safe":safe});
        }
        if let Some(capacity) = capacity {
            details["accountCapacity"] = serde_json::json!(capacity);
        }
        if let Some(continuation) = continuation {
            details["continuation"] = continuation;
        }
        Some(Self(details.to_string()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_string(self) -> String {
        self.0
    }
}

impl std::fmt::Debug for ErrorDetails {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("ErrorDetails(<restricted>)")
    }
}
