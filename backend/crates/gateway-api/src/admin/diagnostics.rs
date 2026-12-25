//! 管理请求在 HTTP 出口记录一次受控详情，响应只保留安全投影

use std::sync::Arc;

use axum::{
    extract::{MatchedPath, Request, State},
    middleware::Next,
    response::Response,
};
use gateway_core::diagnostics::{OperationalDiagnostics, OperationalFailure};
use tower_http::request_id::RequestId;

pub(crate) async fn record_failure(
    State(diagnostics): State<Arc<dyn OperationalDiagnostics>>,
    request: Request,
    next: Next,
) -> Response {
    let method = request.method().clone();
    let endpoint = request.extensions().get::<MatchedPath>().cloned();
    let started = std::time::Instant::now();
    let correlation_id = request
        .extensions()
        .get::<RequestId>()
        .and_then(|id| id.header_value().to_str().ok())
        .map(str::to_owned);
    let mut response = next.run(request).await;
    if let Some(error) = response
        .extensions_mut()
        .remove::<gateway_admin::model::AdminError>()
    {
        let details = error.error_details();
        if details.is_none()
            && (error.kind() != gateway_admin::model::AdminErrorKind::Invalid
                || !endpoint
                    .as_ref()
                    .is_some_and(|path| path.as_str().starts_with("/api/admin/")))
        {
            return response;
        }
        let mut failure = OperationalFailure::new(
            "admin",
            "http_request",
            error.diagnostic_kind(),
            serde_json::json!({
                "correlationId": correlation_id,
                "method": method.as_str(),
                "endpoint": endpoint.as_ref().map(MatchedPath::as_str),
                "status": response.status().as_u16(),
                "latencyMs": started.elapsed().as_millis(),
                "message": error.message(),
                "quota": error.quota_diagnostic(),
            })
            .to_string(),
        );
        failure.correlation_id = correlation_id;
        failure.account_id = error.diagnostic_account().cloned();
        failure.upstream_status = error
            .quota_diagnostic()
            .filter(|quota| !quota.deferred)
            .and_then(|quota| quota.status);
        failure.details = details;
        if diagnostics.record_failure(failure).await.is_err() {
            tracing::warn!("admin diagnostic could not be recorded");
        }
    }
    response
}
