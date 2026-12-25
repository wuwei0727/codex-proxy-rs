//! 可由 TTL 或后续反馈收敛的 Redis 写副作用队列
//!
//! Continuation affinity 决定下一轮 Provider 与账号，必须在响应 ID 可复用前
//! 获得 Redis 确认，因此不属于本模块的可丢失副作用

use std::sync::Arc;
use std::{
    num::NonZeroUsize,
    time::{Duration, Instant},
};

use futures::future::{BoxFuture, ready};
use gateway_core::engine::ModelRequestId;
use gateway_core::engine::admission::{
    ClientAdmissionDecision, ClientAdmissionError, ClientAdmissionPort, ClientAdmissionRecovery,
    ClientAdmissionRequest, ClientAdmissionRestoreResult,
};
use gateway_core::lifecycle::CancellationToken;
use gateway_core::policy::ClientApiKeyId;
use gateway_core::task::{DaemonTask, WorkerDaemonContext, WorkerTaskError};
use tokio::sync::{Mutex, mpsc};

const DEFAULT_QUEUE_CAPACITY: usize = 4_096;
const SHUTDOWN_DRAIN_TIMEOUT: Duration = Duration::from_secs(2);

/// 准入读取保持强一致；终态释放只做有界入队，Redis 失败由 worker 吸收
#[derive(Clone)]
pub struct BufferedClientAdmissionPort {
    inner: Arc<dyn ClientAdmissionPort>,
    sender: mpsc::Sender<AdmissionRelease>,
}

impl BufferedClientAdmissionPort {
    #[must_use]
    pub fn new(
        inner: Arc<dyn ClientAdmissionPort>,
        diagnostics: Arc<dyn gateway_core::diagnostics::OperationalDiagnostics>,
    ) -> (Self, ClientAdmissionReleaseWriter) {
        Self::with_capacity(
            inner,
            NonZeroUsize::new(DEFAULT_QUEUE_CAPACITY).expect("queue capacity is non-zero"),
            diagnostics,
        )
    }

    #[must_use]
    pub fn with_capacity(
        inner: Arc<dyn ClientAdmissionPort>,
        capacity: NonZeroUsize,
        diagnostics: Arc<dyn gateway_core::diagnostics::OperationalDiagnostics>,
    ) -> (Self, ClientAdmissionReleaseWriter) {
        let (sender, receiver) = mpsc::channel(capacity.get());
        (
            Self {
                inner: Arc::clone(&inner),
                sender,
            },
            ClientAdmissionReleaseWriter {
                inner,
                diagnostics,
                monitor: None,
                receiver: Mutex::new(receiver),
            },
        )
    }

    fn enqueue(&self, release: AdmissionRelease) -> bool {
        match self.sender.try_send(release) {
            Ok(()) => true,
            Err(error) => {
                let reason = match error {
                    mpsc::error::TrySendError::Full(_) => "full",
                    mpsc::error::TrySendError::Closed(_) => "closed",
                };
                tracing::warn!(
                    operation = "release_client_admission",
                    reason,
                    "Redis 协调队列不可用，已丢弃本次准入释放；租约将由 TTL 收敛"
                );
                false
            }
        }
    }
}

impl ClientAdmissionPort for BufferedClientAdmissionPort {
    fn maintain(
        &self,
        key: &ClientApiKeyId,
        request: &ModelRequestId,
        deadline: gateway_core::lifecycle::Deadline,
        cancellation: CancellationToken,
    ) -> Box<dyn gateway_core::lifecycle::LeaseGuard> {
        self.inner.maintain(key, request, deadline, cancellation)
    }

    fn abandon(&self, key: &ClientApiKeyId, request: &ModelRequestId) {
        self.enqueue(AdmissionRelease {
            client_api_key_id: key.clone(),
            model_request_id: request.clone(),
        });
    }

    fn admit(
        &self,
        request: ClientAdmissionRequest,
    ) -> BoxFuture<'_, Result<ClientAdmissionDecision, ClientAdmissionError>> {
        self.inner.admit(request)
    }

    fn release<'a>(
        &'a self,
        client_api_key_id: &'a ClientApiKeyId,
        model_request_id: &'a ModelRequestId,
    ) -> BoxFuture<'a, Result<bool, ClientAdmissionError>> {
        let enqueued = self.enqueue(AdmissionRelease {
            client_api_key_id: client_api_key_id.clone(),
            model_request_id: model_request_id.clone(),
        });
        Box::pin(ready(Ok(enqueued)))
    }

    fn restore(
        &self,
        recovery: ClientAdmissionRecovery,
    ) -> BoxFuture<'_, Result<ClientAdmissionRestoreResult, ClientAdmissionError>> {
        self.inner.restore(recovery)
    }
}

struct AdmissionRelease {
    client_api_key_id: ClientApiKeyId,
    model_request_id: ModelRequestId,
}

pub struct ClientAdmissionReleaseWriter {
    pub(crate) monitor: Option<redis::aio::ConnectionManager>,
    diagnostics: Arc<dyn gateway_core::diagnostics::OperationalDiagnostics>,
    inner: Arc<dyn ClientAdmissionPort>,
    receiver: Mutex<mpsc::Receiver<AdmissionRelease>>,
}

impl DaemonTask for ClientAdmissionReleaseWriter {
    fn run(&self, context: WorkerDaemonContext) -> BoxFuture<'_, Result<(), WorkerTaskError>> {
        Box::pin(async move {
            let cancellation = context.cancellation();
            let monitor = monitor_redis(self.monitor.clone(), self.diagnostics.as_ref());
            tokio::pin!(monitor);
            let mut receiver = self.receiver.lock().await;
            loop {
                let release = tokio::select! {
                    () = cancellation.cancelled() => {
                        drain_admission_releases(&mut receiver, self.inner.as_ref(), self.diagnostics.as_ref()).await;
                        return Ok(());
                    },
                    () = &mut monitor => unreachable!("monitor runs until cancelled"),
                    release = receiver.recv() => release,
                };
                let Some(release) = release else {
                    return Err(WorkerTaskError::safe(
                        "client admission release queue closed",
                    ));
                };
                if release_admission(self.inner.as_ref(), self.diagnostics.as_ref(), release).await
                {
                    context.succeeded();
                }
            }
        })
    }
}

// 与释放队列并行轮询，不把可选 INFO 权限或刷盘警告纳入就绪判定
async fn monitor_redis(
    connection: Option<redis::aio::ConnectionManager>,
    diagnostics: &dyn gateway_core::diagnostics::OperationalDiagnostics,
) {
    let Some(mut connection) = connection else {
        return std::future::pending().await;
    };
    let mut previous = None;
    let mut slow = false;
    loop {
        let start = Instant::now();
        let ping = tokio::time::timeout(
            Duration::from_secs(1),
            redis::cmd("PING").query_async::<String>(&mut connection),
        )
        .await;
        let elapsed = start.elapsed();
        let failed = !matches!(ping, Ok(Ok(ref pong)) if pong == "PONG");
        let delayed = failed || elapsed >= Duration::from_millis(200);
        tracing::debug!(latency_ms = elapsed.as_millis(), failed, "Redis PING");
        if delayed && !slow {
            let reason = if failed {
                "redis_ping_failed"
            } else {
                "redis_latency_high"
            };
            record_redis_warning(
                diagnostics,
                reason,
                format!("Redis PING {reason}, {} ms", elapsed.as_millis()),
            )
            .await;
        }
        if slow && !delayed {
            tracing::info!("Redis PING 延迟已恢复");
        }
        slow = delayed;
        if !failed
            && let Ok(Ok(info)) = tokio::time::timeout(
                Duration::from_secs(1),
                redis::cmd("INFO")
                    .arg("persistence")
                    .query_async::<String>(&mut connection),
            )
            .await
            && let Some(current) = info
                .lines()
                .find_map(|line| line.strip_prefix("aof_delayed_fsync:")?.parse::<u64>().ok())
            && let Some(last) = previous.replace(current)
            && current > last
        {
            record_redis_warning(
                diagnostics,
                "redis_aof_delayed_fsync",
                format!(
                    "Redis AOF delayed fsync +{}, total {current}",
                    current - last
                ),
            )
            .await;
        }
        tokio::time::sleep(Duration::from_secs(30)).await;
    }
}

async fn record_redis_warning(
    diagnostics: &dyn gateway_core::diagnostics::OperationalDiagnostics,
    kind: &'static str,
    message: String,
) {
    tracing::warn!(kind, %message);
    let failure =
        gateway_core::diagnostics::OperationalFailure::new("store", "redis_monitor", kind, message);
    if diagnostics.record_failure(failure).await.is_err() {
        tracing::warn!(kind, "Redis 监测事件写入失败");
    }
}

async fn drain_admission_releases(
    receiver: &mut mpsc::Receiver<AdmissionRelease>,
    port: &dyn ClientAdmissionPort,
    diagnostics: &dyn gateway_core::diagnostics::OperationalDiagnostics,
) {
    receiver.close();
    let started_at = Instant::now();
    while let Some(release) = receiver.recv().await {
        let remaining = SHUTDOWN_DRAIN_TIMEOUT.saturating_sub(started_at.elapsed());
        if remaining.is_zero()
            || tokio::time::timeout(remaining, release_admission(port, diagnostics, release))
                .await
                .is_err()
        {
            tracing::warn!("Client admission 关闭排空超时，剩余租约依赖 TTL 收敛");
            break;
        }
    }
}

async fn release_admission(
    port: &dyn ClientAdmissionPort,
    diagnostics: &dyn gateway_core::diagnostics::OperationalDiagnostics,
    release: AdmissionRelease,
) -> bool {
    let started = Instant::now();
    if let Err(source) = port
        .release(&release.client_api_key_id, &release.model_request_id)
        .await
    {
        // ZREM 只删除当前请求的成员。首次超时可能已执行，重试返回不存在同样表示释放完成。
        let (reason, source) = if release_timed_out(&source) {
            match tokio::time::timeout(
                Duration::from_millis(200),
                port.release(&release.client_api_key_id, &release.model_request_id),
            )
            .await
            {
                Ok(Ok(removed)) => {
                    tracing::info!(
                        operation = "release_client_admission",
                        request_id = release.model_request_id.as_str(),
                        removed,
                        elapsed_ms = started.elapsed().as_millis(),
                        "Redis 准入释放超时后重试已确认租约不存在"
                    );
                    return true;
                }
                Ok(Err(retry)) => (
                    "Redis ZREM timed out and retry failed",
                    gateway_core::error::ErrorSource::new(source)
                        .with_cleanup(gateway_core::error::ErrorSource::new(retry)),
                ),
                Err(_) => (
                    "Redis ZREM timed out and retry exceeded 200 ms",
                    source.into(),
                ),
            }
        } else {
            ("Redis ZREM failed without retry", source.into())
        };
        let mut failure = gateway_core::diagnostics::OperationalFailure::new(
            "store",
            "release_client_admission",
            "admission_unavailable",
            format!(
                "{reason} after {} ms; release unconfirmed, lease expires by TTL",
                started.elapsed().as_millis()
            ),
        );
        failure.correlation_id = Some(release.model_request_id.as_str().to_owned());
        failure.details = gateway_core::error::ErrorDetails::capture(Some(&source), None, false);
        if diagnostics.record_failure(failure).await.is_err() {
            tracing::warn!(
                request_id = release.model_request_id.as_str(),
                "admission diagnostic could not be recorded"
            );
        }
        return false;
    }
    true
}

fn release_timed_out(error: &ClientAdmissionError) -> bool {
    let mut cause = std::error::Error::source(error);
    for _ in 0..16 {
        let Some(current) = cause else { break };
        if current
            .downcast_ref::<redis::RedisError>()
            .is_some_and(redis::RedisError::is_timeout)
            || current
                .downcast_ref::<std::io::Error>()
                .is_some_and(|error| error.kind() == std::io::ErrorKind::TimedOut)
        {
            return true;
        }
        cause = current.source();
    }
    false
}
