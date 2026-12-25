//! 余额请求诊断
#[path = "../../../src/credential/quota/billing_http.rs"]
mod billing_http;
use billing_http::{classify_http_error, platform_json};
use reqwest::{Client, StatusCode};
use serde_json::Value;

#[tokio::test]
async fn platform_billing_reads_retry_after_before_consuming_body() {
    use wiremock::{Mock, MockServer, ResponseTemplate, matchers::method};
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(429)
                .insert_header("Retry-After", "7200")
                .set_body_string("PRIVATE"),
        )
        .expect(1)
        .mount(&server)
        .await;
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let request = Client::builder()
        .no_proxy()
        .build()
        .unwrap()
        .get(server.uri());
    let error = platform_json::<Value>(request, "credit_grants")
        .await
        .unwrap_err();
    assert_eq!(error.retry_after, Some(7200));
    assert_eq!(error.stage, "credit_grants");
    assert_eq!(error.status, Some(429));
    assert_eq!(error.code, "platform_rate_limited");
    assert!(!format!("{error:?}").contains("PRIVATE"));
}

#[test]
fn platform_billing_classifies_without_retaining_credentials() {
    for (status, body, expected) in [
        (
            401,
            r#"{"error":{"message":"Your refresh token has already been used to generate a new access token. PRIVATE"}} "#,
            "refresh_token_reused",
        ),
        (
            401,
            r#"{"error":{"message":"Your session has ended. Please log in again."}}"#,
            "session_expired",
        ),
        (403, "PRIVATE", "platform_forbidden"),
        (429, "PRIVATE", "platform_rate_limited"),
        (502, "PRIVATE", "platform_http_error"),
    ] {
        let error = classify_http_error(
            "oauth_token",
            StatusCode::from_u16(status).unwrap(),
            body,
            Some(120),
        );
        assert_eq!(error.code, expected);
        assert_eq!(error.unauthorized(), matches!(status, 401 | 403));
        assert_eq!(error.retry_after, Some(120));
        assert!(!format!("{error:?}").contains("PRIVATE"));
    }
}
