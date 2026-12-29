//! 请求就绪检查与综合健康诊断

use chrono::{DateTime, Utc};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};
use uuid::Uuid;

use axum::{Router, extract::State, http::StatusCode, routing::get};
use futures::future::join_all;
use gateway_core::diagnostics::{OperationalDiagnostics, OperationalFailure};
use gateway_core::error::{ErrorDetails, ErrorSource};
use gateway_core::health::{
    HealthProbe, HealthState, WorkerHealthKey, WorkerHealthSnapshot, WorkerHealthSource,
};
use gateway_core::lifecycle::ConnectionLifecycle;

use crate::ApiState;

const HEALTH_CHECK_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone)]
pub(crate) struct HealthStatus {
    probes: Arc<[Arc<dyn HealthProbe>]>,
    workers: Arc<dyn WorkerHealthSource>,
    diagnostics: Arc<dyn OperationalDiagnostics>,
    failures: Arc<Mutex<Incidents>>,
}

#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
#[error("{component} is {state}: {reason}")]
struct HealthFailure {
    component: String,
    state: &'static str,
    reason: String,
    code: &'static str,
    worker_code: Option<&'static str>,
    details: Option<ErrorDetails>,
}

#[derive(Clone)]
struct Incident {
    id: Uuid,
    failure: HealthFailure,
    first: SystemTime,
    last: SystemTime,
    reported: Option<SystemTime>,
    count: u64,
    recovered: Option<SystemTime>,
}

impl Incident {
    fn event(&self) -> OperationalFailure {
        let failure = &self.failure;
        let duration = self
            .recovered
            .unwrap_or(self.last)
            .duration_since(self.first)
            .unwrap_or_default();
        let mut event = OperationalFailure::new(
            "health",
            "check",
            failure.code,
            serde_json::json!({
                "correlationId": failure.component,
                "state": failure.state,
                "workerCode": failure.worker_code,
                "message": failure.reason,
                "firstFailedAt": DateTime::<Utc>::from(self.first),
                "lastFailedAt": DateTime::<Utc>::from(self.last),
                "recoveredAt": self.recovered.map(DateTime::<Utc>::from),
                "durationMs": duration.as_millis(),
                "consecutiveFailures": self.count,
                "sequence": self.count.saturating_add(u64::from(self.recovered.is_some())),
            })
            .to_string(),
        );
        event.occurred_at = self.first;
        event.incident_id = Some(self.id);
        event.correlation_id = Some(failure.component.clone());
        event.details = failure.details.clone().or_else(|| {
            ErrorDetails::capture(Some(&ErrorSource::new(failure.clone())), None, false)
        });
        event
    }
}

#[derive(Default)]
struct Incidents {
    active: BTreeMap<String, Incident>,
    pending_recoveries: BTreeMap<String, Incident>,
}

impl Incidents {
    fn observe(&mut self, failures: Vec<HealthFailure>) -> Vec<Incident> {
        let now = SystemTime::now();
        let mut previous = std::mem::take(&mut self.active);
        let mut updates = Vec::new();
        for failure in failures {
            let component = failure.component.clone();
            let mut incident = previous.remove(&component).unwrap_or_else(|| Incident {
                id: Uuid::now_v7(),
                failure: failure.clone(),
                first: now,
                last: now,
                reported: None,
                count: 0,
                recovered: None,
            });
            let changed = incident.failure != failure;
            incident.failure = failure;
            incident.count = incident.count.saturating_add(1);
            incident.last = now;
            // 同一故障在探测风暴中最多每 30 秒刷新一次，原因变化和恢复立即落库
            if changed
                || incident.reported.is_none_or(|last| {
                    now.duration_since(last)
                        .map_or(true, |age| age >= Duration::from_secs(30))
                })
            {
                if changed || incident.reported.is_none() {
                    tracing::warn!(%component, state = incident.failure.state, code = incident.failure.code, "health check failed");
                }
                incident.reported = Some(now);
                updates.push(incident.clone());
            }
            self.active.insert(component, incident);
        }
        updates.extend(std::mem::take(&mut self.pending_recoveries).into_values());
        for (component, mut incident) in previous {
            tracing::info!(%component, "health component recovered");
            incident.recovered = Some(now);
            updates.push(incident);
        }
        updates
    }

    fn retry(&mut self, incident: Incident) {
        let component = incident.failure.component.clone();
        if incident.recovered.is_some() {
            self.pending_recoveries.insert(component, incident);
        } else if let Some(active) = self.active.get_mut(&component)
            && active.id == incident.id
            && active.reported == incident.reported
        {
            active.reported = None;
        }
    }
}

fn worker_failure(worker: WorkerHealthSnapshot) -> HealthFailure {
    let component = match worker.key {
        WorkerHealthKey::Task(id) => format!("worker:{id}"),
        WorkerHealthKey::Disabled(kind) => format!("worker:{kind:?}"),
    };
    let code = match worker.last_error_code {
        Some(
            "worker_lease_acquire_timeout"
            | "worker_lease_renew_timeout"
            | "worker_lease_release_timeout",
        ) => "worker_lease_timeout",
        Some("recent_request_save_failed" | "recent_request_save_timeout")
            if component == "worker:ops_flush:redis_account_load" =>
        {
            "redis_persistence_failed"
        }
        Some("client_key_last_used_flush_failed") => "client_key_flush_failed",
        Some(code) => code,
        None => "worker_unhealthy",
    };
    HealthFailure {
        component,
        code,
        state: "unhealthy",
        reason: format!(
            "state={:?}; last_error={}",
            worker.state,
            worker.last_error.as_deref().unwrap_or("none")
        ),
        worker_code: worker.last_error_code,
        details: worker.last_error_details,
    }
}

impl HealthStatus {
    #[must_use]
    pub(crate) fn new(
        probes: Vec<Arc<dyn HealthProbe>>,
        workers: Arc<dyn WorkerHealthSource>,
        diagnostics: Arc<dyn OperationalDiagnostics>,
    ) -> Self {
        Self {
            probes: probes.into(),
            workers,
            diagnostics,
            failures: Arc::default(),
        }
    }

    async fn ready(&self, lifecycle: &dyn ConnectionLifecycle) -> bool {
        if lifecycle.is_draining() {
            return false;
        }
        let required = self
            .probes
            .iter()
            .filter(|probe| probe.required_for_readiness());
        probe_failures(required).await.is_empty() && !lifecycle.is_draining()
    }

    pub(crate) async fn healthy(&self) -> bool {
        let mut failures: Vec<_> = self
            .workers
            .snapshot()
            .into_iter()
            .filter(|worker| worker.affects_health() && !worker.is_healthy())
            .map(worker_failure)
            .collect();
        failures.extend(probe_failures(self.probes.iter()).await);
        let healthy = failures.is_empty();
        let updates = self
            .failures
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .observe(failures);
        for incident in updates {
            if self
                .diagnostics
                .record_failure(incident.event())
                .await
                .is_err()
            {
                tracing::warn!("health diagnostic could not be recorded");
                self.failures
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .retry(incident);
            }
        }
        healthy
    }
}

async fn probe_failures<'a>(
    probes: impl Iterator<Item = &'a Arc<dyn HealthProbe>>,
) -> Vec<HealthFailure> {
    // 探针并行共用截止时间，保留已完成结果并指出具体超时组件
    let deadline = tokio::time::Instant::now() + HEALTH_CHECK_TIMEOUT;
    let checks = probes.map(|probe| async move {
        let (state, reason) = match tokio::time::timeout_at(deadline, probe.check()).await {
            Ok(HealthState::Healthy) => return None,
            Ok(HealthState::Degraded(reason)) => ("degraded", reason),
            Ok(HealthState::Unhealthy(reason)) => ("unhealthy", reason),
            Err(_) => ("timed_out", "health probe exceeded 2s deadline".to_owned()),
        };
        Some(HealthFailure {
            code: match (probe.name(), state) {
                ("redis", _) => "redis_probe_failed",
                ("postgres", _) => "postgres_probe_failed",
                ("file_logging", _) => "file_logging_degraded",
                (_, "timed_out") => "health_probe_timeout",
                _ => "health_probe_failed",
            },
            worker_code: None,
            details: None,
            component: format!("probe:{}", probe.name()),
            state,
            reason,
        })
    });
    join_all(checks).await.into_iter().flatten().collect()
}

pub(crate) async fn readyz(State(state): State<ApiState>) -> StatusCode {
    status_code(
        state
            .health()
            .ready(state.data_plane().lifecycle().as_ref())
            .await,
    )
}

pub(crate) async fn healthz(State(state): State<ApiState>) -> StatusCode {
    status_code(state.health().healthy().await)
}

/// 存活检查独立于共享存储、插件和业务路由
pub(crate) async fn livez() -> StatusCode {
    StatusCode::NO_CONTENT
}

/// Worker 不注册公开 API、静态资源或插件 HTTP 中间件
pub fn worker_router(
    probes: Vec<Arc<dyn HealthProbe>>,
    workers: Arc<dyn WorkerHealthSource>,
    lifecycle: Arc<dyn ConnectionLifecycle>,
    diagnostics: Arc<dyn OperationalDiagnostics>,
) -> Router {
    let health = HealthStatus::new(probes, workers, diagnostics);
    Router::new()
        .route("/livez", get(livez))
        .route(
            "/readyz",
            get({
                let health = health.clone();
                move || async move {
                    status_code(
                        health.ready(lifecycle.as_ref()).await
                            && health
                                .workers
                                .snapshot()
                                .iter()
                                .filter(|worker| worker.affects_health())
                                .all(WorkerHealthSnapshot::is_healthy),
                    )
                }
            }),
        )
        .route(
            "/healthz",
            get(move || async move { status_code(health.healthy().await) }),
        )
}

fn status_code(healthy: bool) -> StatusCode {
    if healthy {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    }
}
