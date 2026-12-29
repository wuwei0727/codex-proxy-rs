//! 按 Key 持久化 USD 限额与已取得费用，不依赖尽力写入的请求观测

use std::{num::NonZeroU32, sync::Arc, time::SystemTime};

use futures::future::BoxFuture;

use crate::{
    error::GatewayError,
    metering::{CostEstimate, Decimal, Money},
    policy::ClientApiKeyId,
    routing::ConfigRevision,
};

use super::ModelRequestId;

/// 丢弃的响应不再参与最终观测，已知费用仍归入同一逻辑请求
#[derive(Default)]
pub(super) struct AttemptCosts {
    prior_usd: Decimal,
}

impl AttemptCosts {
    pub(super) fn accumulate(&mut self, cost: &CostEstimate) {
        self.prior_usd = self.total_usd(Some(cost));
    }

    pub(super) fn total_usd(&self, current: Option<&CostEstimate>) -> Decimal {
        // 发送事实不代表费用，缺少 USD 金额时只保留之前已取得的费用
        let amount = current.and_then(cost_usd).unwrap_or(Decimal::ZERO);
        self.prior_usd.checked_add(amount).unwrap_or(Decimal::MAX)
    }
}

pub(super) fn cost_usd(cost: &CostEstimate) -> Option<Decimal> {
    cost.total()
        .filter(|money| money.currency().as_str() == "USD")
        .map(Money::amount)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ClientBudgetLimits {
    pub daily_usd: Decimal,
    pub weekly_usd: Decimal,
}

impl ClientBudgetLimits {
    #[must_use]
    pub fn is_limited(self) -> bool {
        self.daily_usd != Decimal::ZERO || self.weekly_usd != Decimal::ZERO
    }

    /// 准入与对外预算查询共用真实账本口径，展示字符串不参与访问判断
    #[must_use]
    pub fn access(self, daily_used: Decimal, weekly_used: Decimal) -> ClientBudgetAccess {
        ClientBudgetAccess {
            window_inactive: false,
            daily_limit_reached: self.daily_usd != Decimal::ZERO && daily_used >= self.daily_usd,
            weekly_limit_reached: self.weekly_usd != Decimal::ZERO
                && weekly_used >= self.weekly_usd,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientBudgetAccess {
    pub window_inactive: bool,
    pub daily_limit_reached: bool,
    pub weekly_limit_reached: bool,
}

impl ClientBudgetAccess {
    #[must_use]
    pub const fn allowed(self) -> bool {
        !self.window_inactive && !self.daily_limit_reached && !self.weekly_limit_reached
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClientBudgetStatus {
    pub limits: ClientBudgetLimits,
    pub daily_used_usd: Decimal,
    pub weekly_used_usd: Decimal,
    pub daily_window: Option<ClientBudgetWindow>,
    pub weekly_window: Option<ClientBudgetWindow>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientBudgetWindow {
    pub start: SystemTime,
    pub end: SystemTime,
    pub explicit: bool,
}

impl ClientBudgetWindow {
    /// 起点在释放控制后仍然有效，只有显式窗口在到期后停止准入
    #[must_use]
    pub fn inactive_at(self, now: SystemTime) -> bool {
        now < self.start || (self.explicit && now >= self.end)
    }

    #[must_use]
    pub fn visible_at(self, now: SystemTime) -> bool {
        self.explicit || (self.start < self.end && now < self.end)
    }
}

impl ClientBudgetStatus {
    #[must_use]
    pub fn access_at(&self, now: SystemTime) -> ClientBudgetAccess {
        ClientBudgetAccess {
            window_inactive: [self.daily_window, self.weekly_window]
                .into_iter()
                .flatten()
                .any(|w| w.inactive_at(now)),
            ..self
                .limits
                .access(self.daily_used_usd, self.weekly_used_usd)
        }
    }

    #[must_use]
    pub fn daily_resets_at(&self) -> Option<SystemTime> {
        self.daily_window.filter(|w| w.start < w.end).map(|w| w.end)
    }

    #[must_use]
    pub fn weekly_resets_at(&self) -> Option<SystemTime> {
        self.weekly_window
            .filter(|w| w.start < w.end)
            .map(|w| w.end)
    }
}

/// 已完成请求的最小计费观测，不保留请求正文、凭据、IP 或诊断原文
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ChargeObservation {
    pub started_at: SystemTime,
    pub config_revision: u64,
    pub protocol: String,
    pub endpoint: String,
    pub operation: String,
    pub client_transport: String,
    pub requested_model: Option<String>,
    pub request_kind: Option<String>,
    pub compact: bool,
    pub routing_scope: String,
    pub group_refs: Vec<String>,
    pub group_names: Vec<String>,
    pub provider_kind: String,
    pub provider_account_ref: Option<String>,
    pub upstream_model: Option<String>,
    pub upstream_transport: String,
    pub attempt_count: u32,
    pub send_state: String,
    pub outcome: String,
    pub client_status: Option<u16>,
    pub upstream_status: Option<u16>,
    pub service_tier: Option<String>,
    pub error_kind: Option<String>,
    pub image_requested: bool,
    pub image_succeeded: Option<bool>,
    pub latency_ms: Option<u64>,
    pub usage: crate::metering::Usage,
    pub cost_source: String,
    pub cost_amount: Option<String>,
    pub cost_currency: Option<String>,
}

impl ChargeObservation {
    pub(super) fn capture(
        request: &super::NewModelRequest,
        attempt: &super::AttemptRecord,
        end: &super::ModelRequestFinalization,
    ) -> Self {
        let groups = request.routing.groups_snapshot();
        Self {
            started_at: request.started_at,
            config_revision: request.config_revision.get(),
            protocol: request.protocol.clone(),
            endpoint: request.endpoint.clone(),
            operation: request.operation.as_str().to_owned(),
            client_transport: request.client_transport.clone(),
            requested_model: request
                .requested_model
                .as_ref()
                .map(|m| m.as_str().to_owned()),
            request_kind: request.request_kind.clone(),
            compact: request.compact,
            routing_scope: request.routing.kind().as_str().to_owned(),
            group_refs: groups.iter().map(|g| g.id().as_str().to_owned()).collect(),
            group_names: groups.iter().map(|g| g.name().to_owned()).collect(),
            provider_kind: attempt.provider_kind.as_str().to_owned(),
            provider_account_ref: attempt
                .provider_account_ref
                .as_ref()
                .map(|a| a.as_str().to_owned()),
            upstream_model: attempt
                .upstream_model_id
                .as_ref()
                .map(|m| m.as_str().to_owned()),
            upstream_transport: end
                .upstream_transport
                .clone()
                .unwrap_or_else(|| attempt.upstream_transport.clone()),
            attempt_count: end.attempt_count,
            send_state: end.send_state.as_str().to_owned(),
            outcome: end.outcome.as_str().to_owned(),
            client_status: end.client_status_code,
            upstream_status: end.upstream_status_code,
            service_tier: end.service_tier.clone(),
            error_kind: end.observed_error_kind().map(str::to_owned),
            image_requested: request.image_generation_requested,
            image_succeeded: end.image_generation_succeeded,
            latency_ms: end.timings.latency_ms,
            usage: end.usage.clone(),
            // 请求终态费用和跨多次尝试累计的扣费可能不同
            cost_source: end.cost.source().as_str().to_owned(),
            cost_amount: end.cost.total().map(|v| v.amount().canonical()),
            cost_currency: end.cost.total().map(|v| v.currency().as_str().to_owned()),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ClientBudgetCharge {
    pub observation: Option<std::sync::Arc<ChargeObservation>>,
    pub key_id: ClientApiKeyId,
    pub request_id: ModelRequestId,
    /// 已取得的 USD 费用，包含重试；缺少费用的尝试按零累计
    pub amount_usd: Decimal,
    pub completed_at: SystemTime,
}

#[derive(Debug, Clone, thiserror::Error)]
#[error("client budget store is unavailable")]
pub struct ClientBudgetError(#[source] pub Option<crate::error::ErrorSource>);

/// 与一次计费请求共同存活，保存异常中断后仍可核对的尝试事实
pub trait ClientChargeJournal: Send + Sync + std::fmt::Debug {
    fn begin_attempt(&self, index: NonZeroU32) -> BoxFuture<'_, Result<(), ClientBudgetError>>;
    fn record_amount(
        &self,
        index: NonZeroU32,
        amount_usd: Decimal,
    ) -> BoxFuture<'_, Result<(), ClientBudgetError>>;
    fn verify_revision(&self) -> BoxFuture<'_, Result<(), ClientBudgetError>>;
}

pub trait ClientBudgetPort: Send + Sync {
    /// 检查当前限额、已用金额与已接管的费用，不预占未来费用
    /// 账本开窗前须确认冻结版本仍然有效
    /// 仅可附带本次检查在同一快照中读到的持久配置版本，未读取时由执行层独立复核
    fn admit(
        &self,
        key_id: ClientApiKeyId,
        revision: ConfigRevision,
    ) -> BoxFuture<'_, Result<Option<ConfigRevision>, GatewayError>>;

    /// 并发准入后复核预算，多节点还须在发送前登记请求
    fn register(
        &self,
        key_id: ClientApiKeyId,
        _request_id: ModelRequestId,
        revision: ConfigRevision,
    ) -> BoxFuture<'_, Result<Option<Arc<dyn ClientChargeJournal>>, GatewayError>> {
        Box::pin(async move {
            self.admit(key_id, revision).await?;
            Ok(None)
        })
    }

    /// 按网关请求 ID 幂等接管费用，共享账本以事务提交作为确认点
    fn settle(&self, charge: ClientBudgetCharge) -> BoxFuture<'_, Result<(), ClientBudgetError>>;
}
