//! 按 Key 跟踪一次结算故障，缩批重试时只认已提交的请求

use chrono::{DateTime, Utc};
use gateway_core::{
    diagnostics::OperationalFailure, engine::budget::ClientBudgetCharge, error::ErrorDetails,
    metering::Decimal,
};
use std::{collections::BTreeSet, time::Instant};

pub(super) fn reason(error: &sqlx::Error) -> &'static str {
    match error {
        sqlx::Error::PoolTimedOut => "budget_pool_timeout",
        sqlx::Error::Database(db) if db.code().as_deref() == Some("55P03") => "budget_lock_timeout",
        _ => "budget_write_failed",
    }
}

pub(super) struct Incident {
    id: uuid::Uuid,
    first: DateTime<Utc>,
    started: Instant,
    sequence: u64,
    failures: u64,
    retries: u64,
    pending: BTreeSet<String>,
    summary: serde_json::Value,
    details: Option<ErrorDetails>,
}

impl Default for Incident {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::now_v7(),
            first: Utc::now(),
            started: Instant::now(),
            sequence: 0,
            failures: 0,
            retries: 0,
            pending: BTreeSet::new(),
            summary: serde_json::Value::Null,
            details: None,
        }
    }
}

impl Incident {
    pub(super) fn failed(
        &mut self,
        charges: &[ClientBudgetCharge],
        reason: &str,
        stage: &str,
        details: Option<ErrorDetails>,
    ) -> OperationalFailure {
        self.retry(charges);
        self.failures += 1;
        self.pending
            .extend(charges.iter().map(|c| c.request_id.as_str().to_owned()));
        let amount = charges
            .iter()
            .try_fold(Decimal::ZERO, |total, c| total.checked_add(c.amount_usd));
        self.summary = serde_json::json!({
            "message":"Client budget settlement failed",
            "correlationId":charges[0].request_id.as_str(),
            "clientKeyId":charges[0].key_id.as_str(),
            "batchSize":charges.len(),"amountUsd":amount.map(|v|v.canonical()),
            "stage":stage,"reason":reason,"lastFailedAt":Utc::now()
        });
        self.details = details;
        self.event()
    }

    fn retry(&mut self, charges: &[ClientBudgetCharge]) {
        if charges
            .iter()
            .any(|c| self.pending.contains(c.request_id.as_str()))
        {
            self.retries += 1;
        }
    }

    pub(super) fn committed(
        &mut self,
        charges: &[ClientBudgetCharge],
    ) -> Option<OperationalFailure> {
        self.retry(charges);
        for charge in charges {
            self.pending.remove(charge.request_id.as_str());
        }
        self.pending.is_empty().then(|| self.event())
    }

    fn event(&mut self) -> OperationalFailure {
        self.sequence += 1;
        let mut summary = self.summary.clone();
        summary["firstFailedAt"] = self.first.to_rfc3339().into();
        summary["sequence"] = self.sequence.into();
        summary["failureCount"] = self.failures.into();
        summary["retryCount"] = self.retries.into();
        if self.pending.is_empty() {
            summary["recoveredAt"] = Utc::now().to_rfc3339().into();
            summary["durationMs"] = serde_json::json!(self.started.elapsed().as_millis());
        }
        let mut event = OperationalFailure::new(
            "store",
            "settle_client_budget",
            "budget_unavailable",
            summary.to_string(),
        );
        event.incident_id = Some(self.id);
        event.occurred_at = self.first.into();
        event.correlation_id = summary["correlationId"].as_str().map(str::to_owned);
        event.details = self.details.clone();
        event
    }
}
