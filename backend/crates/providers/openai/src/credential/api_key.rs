//! API Key 账号的凭据合同；地址、协议与传输策略随凭据 revision 一起更新

use std::fmt;

use gateway_admin::model::credential_file::CREDENTIAL_SCHEMA_VERSION;
use secrecy::SecretString;
use serde::{Deserialize, Serialize};

pub(super) use crate::CODEX_AUTHENTICATION_KIND_API_KEY;

use super::ResponsesTransport;

/// API Key 账号采用的上游推理协议
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApiKeyProtocol {
    #[default]
    Responses,
    Messages,
}

/// 可在管理端展示的上游设置，不包含密钥
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApiKeyConfiguration {
    pub base_url: String,
    #[serde(default)]
    pub protocol: ApiKeyProtocol,
    #[serde(default)]
    pub transport: ResponsesTransport,
    #[serde(default)]
    pub has_platform_refresh_token: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform_organization_id: Option<String>,
}

impl ApiKeyConfiguration {
    pub(crate) fn validate(&self) -> bool {
        self.base_url.len() <= 2048
            && !self.base_url.chars().any(char::is_control)
            && crate::transport::parse_upstream_base_url(&self.base_url).is_some()
            && (self.protocol == ApiKeyProtocol::Responses
                || self.transport == ResponsesTransport::Http)
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApiKeyCredentialData {
    pub schema_version: u32,
    pub installation_id: String,
    pub api_key: String,
    pub base_url: String,
    #[serde(default)]
    pub protocol: ApiKeyProtocol,
    #[serde(default)]
    pub transport: ResponsesTransport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform_refresh_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform_access_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform_session_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform_organization_id: Option<String>,
}

impl ApiKeyCredentialData {
    pub fn configuration(&self) -> ApiKeyConfiguration {
        ApiKeyConfiguration {
            base_url: self.base_url.clone(),
            protocol: self.protocol,
            transport: self.transport,
            has_platform_refresh_token: self
                .platform_refresh_token
                .as_deref()
                .is_some_and(|token| !token.is_empty()),
            platform_organization_id: self.platform_organization_id.clone(),
        }
    }

    pub(crate) fn validate(&self) -> bool {
        self.schema_version == CREDENTIAL_SCHEMA_VERSION
            && self.configuration().validate()
            && !self.api_key.is_empty()
            && self.api_key.len() <= 16 * 1024
            && self.api_key.bytes().all(|byte| byte.is_ascii_graphic())
            && self
                .platform_refresh_token
                .as_deref()
                .is_none_or(is_valid_token_string)
            && self
                .platform_organization_id
                .as_deref()
                .is_none_or(|org| !org.is_empty() && org.len() <= 256 && org.bytes().all(|b| b.is_ascii_graphic()))
    }
}

fn is_valid_token_string(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 16 * 1024
        && value.bytes().all(|byte| byte.is_ascii_graphic())
}

/// 从用户输入中提取 Platform Refresh Token（支持直接粘贴 token 或 `oai-auth:onboard` JSON）
pub(crate) fn extract_platform_refresh_token(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with('{')
        && let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed)
        && let Some(token) = value
            .get("refreshToken")
            .or_else(|| value.get("refresh_token"))
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|token| !token.is_empty())
    {
        return Some(token.to_owned());
    }
    Some(trimmed.to_owned())
}

impl fmt::Debug for ApiKeyCredentialData {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ApiKeyCredentialData")
            .field("schema_version", &self.schema_version)
            .field("configuration", &self.configuration())
            .field("api_key", &"<redacted>")
            .finish()
    }
}

pub struct ApiKeyAuthentication {
    pub configuration: ApiKeyConfiguration,
    pub secret: SecretString,
}

impl fmt::Debug for ApiKeyAuthentication {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ApiKeyAuthentication")
            .field("configuration", &self.configuration)
            .field("secret", &"<redacted>")
            .finish()
    }
}
