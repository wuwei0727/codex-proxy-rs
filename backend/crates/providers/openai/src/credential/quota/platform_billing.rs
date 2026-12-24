//! OpenAI Platform API 账号余额拉取：使用 Platform OAuth refresh_token 换取控制台 session key 后查询 credit_grants

use std::time::{Duration, SystemTime};

use chrono::{DateTime, Datelike, NaiveDate, Utc};
use futures::future::join_all;
use gateway_core::account::{
    CredentialCasOutcome, CredentialCasUpdate, OpaqueProviderData, ProviderAccount,
    ProviderAccountStore, ProviderAccountUpdate, QuotaObservation, QuotaState, QuotaWriteOutcome,
};
use reqwest::{Client, StatusCode, redirect::Policy};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::CodexCredentialQuotaError;
use super::snapshot::CodexAccountQuotaSnapshot;
use crate::credential::{ApiKeyCredentialData, CodexCredentialCodec, CodexCredentialData};
use crate::transport::tls::{build_reqwest_client_with_custom_ca, ensure_rustls_provider};

const PLATFORM_OAUTH_CLIENT_ID: &str = "app_2SKx67EdpoN0G6j64rFvigXD";
const PLATFORM_TOKEN_ENDPOINT: &str = "https://auth.openai.com/oauth/token";
const PLATFORM_ONBOARDING_LOGIN_URL: &str = "https://api.openai.com/v1/dashboard/onboarding/login";
const PLATFORM_CREDIT_GRANTS_URL: &str =
    "https://api.openai.com/v1/dashboard/billing/credit_grants";
const PLATFORM_BILLING_USAGE_URL: &str = "https://api.openai.com/v1/dashboard/billing/usage";
const PLATFORM_MONTHLY_LOOKBACK: usize = 6;
const PLATFORM_CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const PLATFORM_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const PLATFORM_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
pub(crate) const PLATFORM_BILLING_FIELD: &str = "platform_billing";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlatformMonthlyUsage {
    pub month: String,
    pub total_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlatformCreditGrant {
    pub grant_amount: f64,
    pub used_amount: f64,
    pub available_amount: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period_used_usd: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlatformBillingSnapshot {
    pub total_granted: f64,
    pub total_used: f64,
    pub total_available: f64,
    pub total_paid_available: f64,
    #[serde(default)]
    pub active_granted: f64,
    #[serde(default)]
    pub active_used: f64,
    #[serde(default)]
    pub active_available: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub earliest_expires_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub monthly_usage: Vec<PlatformMonthlyUsage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grants: Vec<PlatformCreditGrant>,
}

#[derive(Deserialize)]
struct OAuthRefreshResponse {
    access_token: Option<String>,
    refresh_token: Option<String>,
}

#[derive(Deserialize)]
struct OnboardingLoginResponse {
    user: Option<OnboardingUser>,
}

#[derive(Deserialize)]
struct OnboardingUser {
    session: Option<OnboardingSession>,
    orgs: Option<OnboardingOrgs>,
}

#[derive(Deserialize)]
struct OnboardingSession {
    sensitive_id: Option<String>,
}

#[derive(Deserialize)]
struct OnboardingOrgs {
    data: Option<Vec<OnboardingOrg>>,
}

#[derive(Deserialize)]
struct OnboardingOrg {
    id: String,
    #[serde(default)]
    is_default: bool,
}

#[derive(Deserialize)]
struct CreditGrantsResponse {
    #[serde(default)]
    total_granted: f64,
    #[serde(default)]
    total_used: f64,
    #[serde(default)]
    total_available: f64,
    #[serde(default)]
    total_paid_available: f64,
    grants: Option<CreditGrantList>,
}

#[derive(Deserialize)]
struct CreditGrantList {
    #[serde(default)]
    data: Vec<CreditGrantItem>,
}

#[derive(Deserialize)]
struct CreditGrantItem {
    #[serde(default)]
    grant_amount: f64,
    #[serde(default)]
    used_amount: f64,
    effective_at: Option<f64>,
    expires_at: Option<f64>,
}

#[derive(Debug)]
struct PlatformCallError {
    code: &'static str,
    stage: &'static str,
    status: Option<u16>,
    retry_after: Option<u64>,
}

impl PlatformCallError {
    fn new(stage: &'static str, code: &'static str, status: Option<u16>) -> Self {
        Self {
            stage,
            code,
            status,
            retry_after: None,
        }
    }

    fn unauthorized(&self) -> bool {
        matches!(self.status, Some(401 | 403))
    }
}

pub(super) async fn refresh_api_key_platform_billing(
    store: &dyn ProviderAccountStore,
    account: &ProviderAccount,
) -> Result<CodexAccountQuotaSnapshot, CodexCredentialQuotaError> {
    let loaded = store.load_current_credential(account.id()).await?;
    let CodexCredentialData::ApiKey(mut data) =
        CodexCredentialCodec::decode_complete(&loaded.credential)
            .map_err(|_| CodexCredentialQuotaError::InvalidCredentialData)?
    else {
        return Err(CodexCredentialQuotaError::InvalidCredentialData);
    };

    let has_any_platform_credential = data
        .platform_refresh_token
        .as_deref()
        .is_some_and(|value| !value.is_empty())
        || data
            .platform_access_token
            .as_deref()
            .is_some_and(|value| !value.is_empty())
        || data
            .platform_session_key
            .as_deref()
            .is_some_and(|value| !value.is_empty());
    if !has_any_platform_credential {
        return Err(CodexCredentialQuotaError::NotFound);
    }

    let refresh_token = data
        .platform_refresh_token
        .as_deref()
        .filter(|value| !value.is_empty())
        .map(str::to_owned);

    let client = build_platform_client(account)?;
    let original_snapshot = (
        data.platform_refresh_token.clone(),
        data.platform_access_token.clone(),
        data.platform_session_key.clone(),
        data.platform_organization_id.clone(),
    );

    let fetch_result = fetch_with_refresh(&client, &mut data, refresh_token.as_deref()).await;

    let updated_snapshot = (
        data.platform_refresh_token.clone(),
        data.platform_access_token.clone(),
        data.platform_session_key.clone(),
        data.platform_organization_id.clone(),
    );
    let session_key_for_usage = updated_snapshot.2.clone();
    let org_id_for_usage = updated_snapshot.3.clone();

    let mut current_account = loaded.account;
    if updated_snapshot != original_snapshot {
        current_account = persist_api_key_platform_tokens(store, &current_account, data).await?;
    }

    // 刷新令牌可能已轮换，暂停和退避必须绑定落库后的版本
    let grants_response = fetch_result.map_err(|error| CodexCredentialQuotaError::Platform {
        revision: current_account.revision(),
        retry_after: error.retry_after,
        diagnostic: gateway_admin::ports::provider::QuotaDiagnostic {
            code: error.code,
            stage: error.stage,
            status: error.status,
            attempts: 1,
            next_retry_at: None,
            deferred: false,
        },
    })?;

    let monthly_usage = if let Some(session_key) = session_key_for_usage.as_deref() {
        fetch_recent_monthly_usage(&client, session_key, org_id_for_usage.as_deref()).await
    } else {
        Vec::new()
    };

    let observed_at = SystemTime::now();
    let now_secs = observed_at
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64());
    let mut active_granted = 0.0_f64;
    let mut active_used = 0.0_f64;
    let mut earliest_expires_at: Option<i64> = None;
    let mut grant_items = Vec::new();
    if let Some(grants) = &grants_response.grants {
        for item in &grants.data {
            let not_expired = item.expires_at.is_none_or(|exp| exp > now_secs);
            let has_remaining = item.grant_amount > item.used_amount + 1e-9;
            if not_expired && has_remaining {
                active_granted += item.grant_amount;
                active_used += item.used_amount;
                if let Some(exp) = item.expires_at {
                    let exp_secs = exp.round() as i64;
                    earliest_expires_at = Some(match earliest_expires_at {
                        Some(prev) => prev.min(exp_secs),
                        None => exp_secs,
                    });
                }
            }
            grant_items.push(PlatformCreditGrant {
                grant_amount: item.grant_amount,
                used_amount: item.used_amount,
                available_amount: (item.grant_amount - item.used_amount).max(0.0),
                effective_at: item.effective_at.map(|eff| eff.round() as i64),
                expires_at: item.expires_at.map(|exp| exp.round() as i64),
                period_used_usd: None,
            });
        }
    }
    grant_items.sort_by(|left, right| {
        right
            .effective_at
            .cmp(&left.effective_at)
            .then_with(|| right.expires_at.cmp(&left.expires_at))
    });
    if let Some(session_key) = session_key_for_usage.as_deref() {
        populate_grant_period_usage(
            &client,
            session_key,
            org_id_for_usage.as_deref(),
            &mut grant_items,
        )
        .await;
    }
    let active_available = (active_granted - active_used).max(0.0);
    let billing = PlatformBillingSnapshot {
        total_granted: grants_response.total_granted,
        total_used: grants_response.total_used,
        total_available: grants_response.total_available,
        total_paid_available: grants_response.total_paid_available,
        active_granted,
        active_used,
        active_available,
        earliest_expires_at,
        monthly_usage,
        grants: grant_items,
    };
    let mut quota_map = Map::new();
    quota_map.insert(
        PLATFORM_BILLING_FIELD.to_owned(),
        serde_json::to_value(&billing)
            .map_err(|_| CodexCredentialQuotaError::InvalidCredentialData)?,
    );

    let snapshot = super::snapshot::parse_account_quota_snapshot(
        current_account.id().clone(),
        current_account.revision(),
        observed_at,
        &Value::Object(quota_map.clone()),
    )?;

    let outcome = store
        .compare_and_swap_quota(QuotaObservation {
            merge_base: None,
            quota_pause: None,
            expected_connection: None,
            plan_type: current_account.plan_type().map(str::to_owned),
            account_id: current_account.id().clone(),
            expected_revision: current_account.revision(),
            quota: OpaqueProviderData::new(quota_map),
            observed_at,
            state: QuotaState::unknown(),
        })
        .await?;
    if outcome == QuotaWriteOutcome::Conflict {
        return Err(CodexCredentialQuotaError::RevisionConflict);
    }

    Ok(snapshot)
}

async fn fetch_with_refresh(
    client: &Client,
    data: &mut ApiKeyCredentialData,
    refresh_token: Option<&str>,
) -> Result<CreditGrantsResponse, PlatformCallError> {
    let mut last_rejection = None;
    if let Some(session_key) = data.platform_session_key.as_deref() {
        match fetch_credit_grants(
            client,
            session_key,
            data.platform_organization_id.as_deref(),
        )
        .await
        {
            Ok(grants) => return Ok(grants),
            Err(error) if error.unauthorized() => {
                last_rejection = Some(error);
                data.platform_session_key = None;
            }
            Err(other) => return Err(other),
        }
    }

    if let Some(access_token) = data.platform_access_token.as_deref() {
        match exchange_onboarding_login(client, access_token).await {
            Ok((session_key, org_id)) => {
                data.platform_session_key = Some(session_key);
                if data.platform_organization_id.is_none() {
                    data.platform_organization_id = org_id;
                }
                if let Some(session_key) = data.platform_session_key.as_deref() {
                    return fetch_credit_grants(
                        client,
                        session_key,
                        data.platform_organization_id.as_deref(),
                    )
                    .await;
                }
            }
            Err(error) if error.unauthorized() => {
                last_rejection = Some(error);
                data.platform_access_token = None;
            }
            Err(other) => return Err(other),
        }
    }

    let Some(refresh_token) = refresh_token else {
        return Err(last_rejection
            .unwrap_or_else(|| PlatformCallError::new("oauth_token", "session_expired", None)));
    };

    let (new_access_token, new_refresh_token) =
        refresh_platform_access_token(client, refresh_token).await?;
    if let Some(rotated) = new_refresh_token.filter(|value| !value.is_empty()) {
        data.platform_refresh_token = Some(rotated);
    }
    data.platform_access_token = Some(new_access_token.clone());

    let (session_key, org_id) = exchange_onboarding_login(client, &new_access_token).await?;
    data.platform_session_key = Some(session_key.clone());
    if data.platform_organization_id.is_none() {
        data.platform_organization_id = org_id;
    }

    fetch_credit_grants(
        client,
        &session_key,
        data.platform_organization_id.as_deref(),
    )
    .await
}

fn build_platform_client(account: &ProviderAccount) -> Result<Client, CodexCredentialQuotaError> {
    ensure_rustls_provider();
    let builder = gateway_egress::http_client(account.outbound_proxy())
        .map_err(|error| CodexCredentialQuotaError::Upstream {
            detail: error.to_string(),
            status: None,
            code: None,
        })?
        .redirect(Policy::none())
        .connect_timeout(PLATFORM_CONNECT_TIMEOUT)
        .timeout(PLATFORM_REQUEST_TIMEOUT);
    build_reqwest_client_with_custom_ca(builder).map_err(|error| {
        CodexCredentialQuotaError::Upstream {
            detail: error.to_string(),
            status: None,
            code: None,
        }
    })
}

async fn refresh_platform_access_token(
    client: &Client,
    refresh_token: &str,
) -> Result<(String, Option<String>), PlatformCallError> {
    let request = client
        .post(PLATFORM_TOKEN_ENDPOINT)
        .header(reqwest::header::USER_AGENT, PLATFORM_USER_AGENT)
        .json(&serde_json::json!({
            "client_id": PLATFORM_OAUTH_CLIENT_ID,
            "grant_type": "refresh_token",
            "refresh_token": refresh_token,
        }));
    let parsed: OAuthRefreshResponse = platform_json(request, "oauth_token").await?;
    let access_token = parsed
        .access_token
        .filter(|value| !value.is_empty())
        .ok_or_else(|| PlatformCallError::new("oauth_token", "platform_response_invalid", None))?;
    Ok((access_token, parsed.refresh_token))
}

async fn exchange_onboarding_login(
    client: &Client,
    access_token: &str,
) -> Result<(String, Option<String>), PlatformCallError> {
    let request = client
        .post(PLATFORM_ONBOARDING_LOGIN_URL)
        .header(reqwest::header::USER_AGENT, PLATFORM_USER_AGENT)
        .bearer_auth(access_token)
        .json(&serde_json::json!({}));
    let parsed: OnboardingLoginResponse = platform_json(request, "onboarding_login").await?;
    let user = parsed.user.ok_or_else(|| {
        PlatformCallError::new("onboarding_login", "platform_response_invalid", None)
    })?;
    let session_key = user
        .session
        .and_then(|s| s.sensitive_id)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            PlatformCallError::new("onboarding_login", "platform_response_invalid", None)
        })?;
    let org_id = user.orgs.and_then(|orgs| orgs.data).and_then(|list| {
        list.iter()
            .find(|org| org.is_default)
            .or_else(|| list.first())
            .map(|org| org.id.clone())
    });
    Ok((session_key, org_id))
}

async fn fetch_credit_grants(
    client: &Client,
    session_key: &str,
    org_id: Option<&str>,
) -> Result<CreditGrantsResponse, PlatformCallError> {
    let mut request = client
        .get(PLATFORM_CREDIT_GRANTS_URL)
        .header(reqwest::header::USER_AGENT, PLATFORM_USER_AGENT)
        .bearer_auth(session_key);
    if let Some(org_id) = org_id.filter(|value| !value.is_empty()) {
        request = request.header("OpenAI-Organization", org_id);
    }
    platform_json(request, "credit_grants").await
}

#[derive(Deserialize)]
struct BillingUsageResponse {
    #[serde(default)]
    total_usage: f64,
}

async fn fetch_billing_usage_usd(
    client: &Client,
    session_key: &str,
    org_id: Option<&str>,
    start_date: &str,
    end_date: &str,
) -> Option<f64> {
    let mut request = client
        .get(PLATFORM_BILLING_USAGE_URL)
        .query(&[("start_date", start_date), ("end_date", end_date)])
        .header(reqwest::header::USER_AGENT, PLATFORM_USER_AGENT)
        .bearer_auth(session_key);
    if let Some(org_id) = org_id.filter(|value| !value.is_empty()) {
        request = request.header("OpenAI-Organization", org_id);
    }
    let response = request.send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let parsed = response.json::<BillingUsageResponse>().await.ok()?;
    Some(parsed.total_usage / 100.0)
}

async fn populate_grant_period_usage(
    client: &Client,
    session_key: &str,
    org_id: Option<&str>,
    grants: &mut [PlatformCreditGrant],
) {
    let today = Utc::now().date_naive();
    let tomorrow = today.succ_opt().unwrap_or(today);
    let mut queries = Vec::with_capacity(grants.len());
    for (idx, grant) in grants.iter().enumerate() {
        let Some(start) = grant
            .effective_at
            .and_then(|ts| DateTime::<Utc>::from_timestamp(ts, 0))
            .map(|dt| dt.date_naive())
        else {
            continue;
        };
        let mut end = grant
            .expires_at
            .and_then(|ts| DateTime::<Utc>::from_timestamp(ts, 0))
            .map(|dt| dt.date_naive())
            .or_else(|| {
                idx.checked_sub(1)
                    .and_then(|prev| grants.get(prev))
                    .and_then(|newer| newer.effective_at)
                    .and_then(|ts| DateTime::<Utc>::from_timestamp(ts, 0))
                    .map(|dt| dt.date_naive())
            })
            .unwrap_or(tomorrow);
        if end > tomorrow {
            end = tomorrow;
        }
        if end <= start {
            end = start.succ_opt().unwrap_or(start);
        }
        if (end - start).num_days() > 99 {
            end = start + chrono::Duration::days(99);
        }
        let start_str = start.format("%Y-%m-%d").to_string();
        let end_str = end.format("%Y-%m-%d").to_string();
        queries.push((idx, start_str, end_str));
    }
    let tasks = queries.into_iter().map(|(idx, start, end)| async move {
        let usd = fetch_billing_usage_usd(client, session_key, org_id, &start, &end).await?;
        Some((idx, usd))
    });
    for result in join_all(tasks).await.into_iter().flatten() {
        if let Some(grant) = grants.get_mut(result.0) {
            grant.period_used_usd = Some(result.1);
        }
    }
}

async fn fetch_recent_monthly_usage(
    client: &Client,
    session_key: &str,
    org_id: Option<&str>,
) -> Vec<PlatformMonthlyUsage> {
    let today = Utc::now().date_naive();
    let mut months = Vec::with_capacity(PLATFORM_MONTHLY_LOOKBACK);
    let mut year = today.year();
    let mut month = today.month();
    for _ in 0..PLATFORM_MONTHLY_LOOKBACK {
        let Some(start) = NaiveDate::from_ymd_opt(year, month, 1) else {
            break;
        };
        let (next_year, next_month) = if month == 12 {
            (year + 1, 1)
        } else {
            (year, month + 1)
        };
        let Some(end) = NaiveDate::from_ymd_opt(next_year, next_month, 1) else {
            break;
        };
        months.push((
            format!("{year:04}-{month:02}"),
            start.format("%Y-%m-%d").to_string(),
            end.format("%Y-%m-%d").to_string(),
        ));
        if month == 1 {
            year -= 1;
            month = 12;
        } else {
            month -= 1;
        }
    }
    let tasks = months.into_iter().map(|(label, start, end)| async move {
        let total_usd = fetch_billing_usage_usd(client, session_key, org_id, &start, &end).await?;
        Some(PlatformMonthlyUsage {
            month: label,
            total_usd,
        })
    });
    join_all(tasks).await.into_iter().flatten().collect()
}

fn classify_http_error(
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
async fn platform_json<T: serde::de::DeserializeOwned>(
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

async fn persist_api_key_platform_tokens(
    store: &dyn ProviderAccountStore,
    account: &ProviderAccount,
    data: ApiKeyCredentialData,
) -> Result<ProviderAccount, CodexCredentialQuotaError> {
    let credential = CodexCredentialCodec::encode_complete(CodexCredentialData::ApiKey(data))
        .map_err(|_| CodexCredentialQuotaError::InvalidCredentialData)?;
    let profile = ProviderAccountUpdate {
        account_id: account.id().clone(),
        name: account.name().to_owned(),
        email: account.email().map(str::to_owned),
        plan_type: account.plan_type().map(str::to_owned),
    };
    let update = CredentialCasUpdate::new(
        account.id().clone(),
        account.revision(),
        profile,
        credential,
        true,
        None,
        None,
    )
    .map_err(|_| CodexCredentialQuotaError::InvalidCredentialData)?;
    match store.compare_and_swap_credential(update).await? {
        CredentialCasOutcome::Updated(_) => store
            .get_account(account.id())
            .await?
            .ok_or(CodexCredentialQuotaError::NotFound),
        CredentialCasOutcome::Conflict => Err(CodexCredentialQuotaError::RevisionConflict),
    }
}

pub(crate) fn extract_platform_billing(value: &Value) -> Option<PlatformBillingSnapshot> {
    value
        .get(PLATFORM_BILLING_FIELD)
        .and_then(|raw| serde_json::from_value::<PlatformBillingSnapshot>(raw.clone()).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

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
        ensure_rustls_provider();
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
            assert_eq!(error.retry_after, Some(120));
            assert!(!format!("{error:?}").contains("PRIVATE"));
        }
    }
}
