//! 验证管理端来源经用例和 HTTP 出口到达受控记录，公开响应和扩展不泄漏

use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use std::sync::Arc;
use tower::ServiceExt;

#[tokio::test]
async fn store_failure_is_recorded_once_with_the_incoming_request_id() {
    let fixture = super::AdminTestFixture::new().await;
    fixture.auth.insert_session("valid-session");
    let diagnostics = Arc::new(crate::support::RecordingDiagnostics::default());
    let bundle = crate::data_plane::api_bundle_with_diagnostics(
        fixture.services,
        gateway_api::ApiConfig {
            asset_directory: std::env::temp_dir(),
            request_timeout_seconds: None,
            cors_allowed_origins: Vec::new(),
            request_id_header: "x-request-id".to_owned(),
        },
        diagnostics.clone(),
    );
    let router = bundle.router();
    let invalid = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/admin/accounts/detail?ignored=PRIVATE_QUERY")
                .header("cookie", "cpr_session=valid-session")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);
    let body = to_bytes(invalid.into_body(), 4096).await.unwrap();
    let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(body["code"], 40001);
    assert!(!body.to_string().contains("invalid_request"));
    {
        let mut failures = diagnostics.0.lock().unwrap();
        assert_eq!(failures.len(), 1);
        let failure = failures.pop().unwrap();
        assert_eq!(failure.kind, "invalid_request");
        assert!(!failure.message.contains("PRIVATE_QUERY"));
        let summary: serde_json::Value = serde_json::from_str(&failure.message).unwrap();
        assert_eq!(summary["method"], "GET");
        assert_eq!(summary["endpoint"], "/api/admin/accounts/detail");
        assert_eq!(summary["status"], 400);
        assert!(failure.account_id.is_none());
    }
    let response = router
        .oneshot(
            Request::builder()
                .uri("/api/admin/accounts")
                .header("cookie", "cpr_session=valid-session")
                .header("x-request-id", "admin-native-cause-test")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(
        response
            .extensions()
            .get::<gateway_admin::model::AdminError>()
            .is_none()
    );
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("PRIVATE_ADMIN_NATIVE_CAUSE"));
    let failures = diagnostics.0.lock().unwrap();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].kind, "unavailable");
    assert_eq!(
        failures[0].correlation_id.as_deref(),
        Some("admin-native-cause-test")
    );
    assert!(
        failures[0]
            .details
            .as_ref()
            .unwrap()
            .as_str()
            .contains("PRIVATE_ADMIN_NATIVE_CAUSE")
    );
}
