//! 当前 Key 的单页用量 API；只暴露页面需要的只读字段

use axum::{
    Router,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware,
    response::{IntoResponse, Response},
    routing::{any, get},
};

use crate::{
    SessionState,
    admin::{AdminEnvelope, AdminError, AdminQuery, AdminResponse, wire::map_admin_service_error},
    session,
};

mod presenter;
mod query;

pub(crate) fn router<S>() -> Router<S>
where
    S: SessionState + Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/api/key-usage/version", get(version::<S>))
        .route("/api/key-usage/config", get(config::<S>))
        .route("/api/key-usage/overview", get(overview::<S>))
        .route("/api/key-usage/records", get(records::<S>))
        .route("/api/key-usage/summary", get(summary::<S>))
        .route("/api/key-usage/metric", get(metric::<S>))
        .route("/api/key-usage/diagnostics", get(diagnostics::<S>))
        .route("/api/key-usage", any(not_found))
        .route("/api/key-usage/{*path}", any(not_found))
        .method_not_allowed_fallback(method_not_allowed)
        .layer(middleware::map_response(no_store))
}

async fn version<S>(
    State(state): State<S>,
    headers: HeaderMap,
    AdminQuery(_): AdminQuery<query::EmptyQuery>,
) -> Result<impl IntoResponse, AdminError>
where
    S: SessionState + Send + Sync,
{
    let version = state
        .admin_services()
        .key_usage()
        .version(session::value(&headers).as_deref())
        .await
        .map_err(map_admin_service_error)?
        .ok_or_else(AdminError::session_required)?;
    Ok(AdminResponse::new(
        StatusCode::OK,
        AdminEnvelope::ok(presenter::version(version)),
    ))
}

async fn config<S>(
    State(state): State<S>,
    headers: HeaderMap,
    AdminQuery(_): AdminQuery<query::EmptyQuery>,
) -> Result<impl IntoResponse, AdminError>
where
    S: SessionState + Send + Sync,
{
    let secret = state
        .admin_services()
        .key_usage()
        .config(session::value(&headers).as_deref())
        .await
        .map_err(map_admin_service_error)?
        .ok_or_else(AdminError::session_required)?;
    Ok(AdminResponse::new(
        StatusCode::OK,
        AdminEnvelope::ok(presenter::config(secret)),
    ))
}

async fn overview<S>(
    State(state): State<S>,
    headers: HeaderMap,
    AdminQuery(query): AdminQuery<query::OverviewQuery>,
) -> Result<impl IntoResponse, AdminError>
where
    S: SessionState + Send + Sync,
{
    let time = crate::time::TimePresenter::new(state.admin_services().timezone());
    let overview = state
        .admin_services()
        .key_usage()
        .overview(
            session::value(&headers).as_deref(),
            query.into_domain(state.admin_services().timezone())?,
        )
        .await
        .map_err(map_admin_service_error)?
        .ok_or_else(AdminError::session_required)?;
    Ok(AdminResponse::new(
        StatusCode::OK,
        AdminEnvelope::ok(presenter::overview(overview, time)),
    ))
}

async fn records<S>(
    State(state): State<S>,
    headers: HeaderMap,
    AdminQuery(query): AdminQuery<query::RecordsQuery>,
) -> Result<impl IntoResponse, AdminError>
where
    S: SessionState + Send + Sync,
{
    let time = crate::time::TimePresenter::new(state.admin_services().timezone());
    let records = state
        .admin_services()
        .key_usage()
        .records(
            session::value(&headers).as_deref(),
            query.into_domain(state.admin_services().timezone())?,
        )
        .await
        .map_err(map_admin_service_error)?
        .ok_or_else(AdminError::session_required)?;
    Ok(AdminResponse::new(
        StatusCode::OK,
        AdminEnvelope::ok(presenter::records(records, time)),
    ))
}

async fn not_found() -> AdminError {
    AdminError::not_found("密钥用量接口不存在")
}
async fn method_not_allowed() -> AdminError {
    AdminError::method_not_allowed()
}
async fn no_store(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

async fn summary<S>(
    State(state): State<S>,
    headers: HeaderMap,
    AdminQuery(query): AdminQuery<query::OverviewQuery>,
) -> Result<impl IntoResponse, AdminError>
where
    S: SessionState + Send + Sync,
{
    let time = crate::time::TimePresenter::new(state.admin_services().timezone());
    let result = state
        .admin_services()
        .key_usage()
        .summary(
            session::value(&headers).as_deref(),
            query.into_domain(state.admin_services().timezone())?,
        )
        .await
        .map_err(map_admin_service_error)?
        .ok_or_else(AdminError::session_required)?;
    Ok(AdminResponse::new(
        StatusCode::OK,
        AdminEnvelope::ok(crate::admin::observability::usage_summary_view(
            result, time,
        )),
    ))
}
async fn metric<S>(
    State(state): State<S>,
    headers: HeaderMap,
    AdminQuery(query): AdminQuery<query::AnalyticsQuery>,
) -> Result<impl IntoResponse, AdminError>
where
    S: SessionState + Send + Sync,
{
    use gateway_admin::model::observability::UsageInsightMetric;
    let metric = match query.metric.as_deref().unwrap_or("health") {
        "health" => UsageInsightMetric::Health,
        "latency" => UsageInsightMetric::Latency,
        "firstToken" => UsageInsightMetric::FirstToken,
        "throughput" => UsageInsightMetric::Throughput,
        "load" => UsageInsightMetric::Load,
        "cost" => UsageInsightMetric::Cost,
        "savings" => UsageInsightMetric::Savings,
        "cache" => UsageInsightMetric::Cache,
        _ => {
            return Err(AdminError::invalid_request(
                StatusCode::BAD_REQUEST,
                "统计指标不合法",
            ));
        }
    };
    let time = crate::time::TimePresenter::new(state.admin_services().timezone());
    let result = state
        .admin_services()
        .key_usage()
        .metric(
            session::value(&headers).as_deref(),
            query.into_domain(state.admin_services().timezone())?,
            metric,
        )
        .await
        .map_err(map_admin_service_error)?
        .ok_or_else(AdminError::session_required)?;
    Ok(AdminResponse::new(
        StatusCode::OK,
        AdminEnvelope::ok(crate::admin::observability::usage_metric_view(result, time)),
    ))
}
async fn diagnostics<S>(
    State(state): State<S>,
    headers: HeaderMap,
    AdminQuery(query): AdminQuery<query::AnalyticsQuery>,
) -> Result<impl IntoResponse, AdminError>
where
    S: SessionState + Send + Sync,
{
    use crate::admin::observability::DiagnosticDimension as Wire;
    use gateway_admin::model::observability::DiagnosticDimension as Domain;
    // Key 页面不开放账号与其他 Key 聚合，避免暴露管理端身份资料
    let (dimension, wire) = match query.dimension.as_deref().unwrap_or("model") {
        "model" => (Domain::RequestedModel, Wire::Model),
        "transport" => (Domain::Transport, Wire::Transport),
        _ => {
            return Err(AdminError::invalid_request(
                StatusCode::BAD_REQUEST,
                "统计维度不合法",
            ));
        }
    };
    let time = crate::time::TimePresenter::new(state.admin_services().timezone());
    let result = state
        .admin_services()
        .key_usage()
        .diagnostics(
            session::value(&headers).as_deref(),
            query.into_domain(state.admin_services().timezone())?,
            dimension,
        )
        .await
        .map_err(map_admin_service_error)?
        .ok_or_else(AdminError::session_required)?;
    Ok(AdminResponse::new(
        StatusCode::OK,
        AdminEnvelope::ok(crate::admin::observability::diagnostics_view(
            result, wire, time,
        )),
    ))
}
