//! 余额请求的响应解析与错误脱敏
use reqwest::StatusCode;
use serde_json::Value;
#[derive(Debug)]
pub(super) struct PlatformCallError {
    pub(super) code: &'static str,
    pub(super) stage: &'static str,
    pub(super) status: Option<u16>,
    pub(super) retry_after: Option<u64>,
}

impl PlatformCallError {
    pub(super) fn new(stage: &'static str, code: &'static str, status: Option<u16>) -> Self {
        Self {
            stage,
            code,
            status,
            retry_after: None,
        }
    }

    pub(super) fn unauthorized(&self) -> bool {
        matches!(self.status, Some(401 | 403))
    }
}

pub(super) fn classify_http_error(
    stage: &'static str,
    status: StatusCode,
    body: &str,
    retry_after: Option<u64>,
) -> PlatformCallError {
    let value = serde_json::from_str::<Value>(body).unwrap_or_default();
    let error = value.get("error").unwrap_or(&value);
    let message = error["message"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let upstream_code = error["code"].as_str().unwrap_or_default();
    let code = match status.as_u16() {
        429 => "platform_rate_limited",
        400 | 401
            if upstream_code == "refresh_token_reused"
                || message.contains("refresh token has already been used") =>
        {
            "refresh_token_reused"
        }
        400 | 401
            if upstream_code == "session_expired" || message.contains("session has ended") =>
        {
            "session_expired"
        }
        401 => "platform_unauthorized",
        403 => "platform_forbidden",
        _ => "platform_http_error",
    };
    PlatformCallError {
        stage,
        status: Some(status.as_u16()),
        code,
        retry_after,
    }
}

// 错误正文只用于提取白名单分类，不写入常规日志或运维事件
pub(super) async fn platform_json<T: serde::de::DeserializeOwned>(
    request: reqwest::RequestBuilder,
    stage: &'static str,
) -> Result<T, PlatformCallError> {
    let transport = |_| PlatformCallError::new(stage, "platform_transport_failed", None);
    let response = request.send().await.map_err(transport)?;
    let status = response.status();
    let retry_after = response
        .headers()
        .get("retry-after")
        .and_then(|h| h.to_str().ok())
        .and_then(gateway_protocol::http::parse_retry_after_seconds);
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        return Err(classify_http_error(stage, status, &body, retry_after));
    }
    let bytes = response.bytes().await.map_err(transport)?;
    serde_json::from_slice(&bytes).map_err(|_| {
        PlatformCallError::new(stage, "platform_response_invalid", Some(status.as_u16()))
    })
}
