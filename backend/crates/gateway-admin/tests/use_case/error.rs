//! 管理端错误分类和诊断信息
#[path = "../../src/use_case/error.rs"]
mod mapping;
use crate::ports::provider::{ProviderAdminError, ProviderAdminErrorKind};
use gateway_admin::{
    model::AdminErrorKind,
    ports::store::{AdminStoreError, AdminStoreErrorKind},
};
use mapping::{map_provider_error, map_store_error};

#[test]
fn platform_billing_keeps_public_error_and_structured_diagnostic() {
    let quota = crate::ports::provider::QuotaDiagnostic {
        code: "platform_rate_limited",
        stage: "credit_grants",
        status: Some(429),
        attempts: 3,
        next_retry_at: None,
        deferred: false,
    };
    let error = map_provider_error(
        ProviderAdminError::new(ProviderAdminErrorKind::BadGateway)
            .with_public_message("额度查询过于频繁，请稍后重试")
            .with_quota_diagnostic(quota),
        "provider quota",
    );
    assert_eq!(error.kind(), AdminErrorKind::BadGateway);
    assert_eq!(error.message(), "额度查询过于频繁，请稍后重试");
    assert_eq!(error.diagnostic_kind(), "platform_rate_limited");
    assert_eq!(error.quota_diagnostic().unwrap().status, Some(429));
}

#[test]
fn invalid_diagnostics_keep_public_kind_and_cause() {
    for (operation, expected) in [
        ("dashboard", "dashboard_query_failed"),
        ("dashboard trend", "dashboard_query_failed"),
        ("accounts", "store_data_invalid"),
    ] {
        let error = map_store_error(
            AdminStoreError::new(AdminStoreErrorKind::Invalid, "test", "missing column"),
            operation,
        );
        assert_eq!(error.kind(), AdminErrorKind::Invalid);
        assert_eq!(error.diagnostic_kind(), expected);
        assert!(error.error_details().unwrap().as_str().contains(operation));
    }
    for (operation, expected) in [
        ("provider quota", "provider_quota_invalid"),
        ("provider credential refresh", "credential_data_invalid"),
        ("provider account", "provider_data_invalid"),
    ] {
        let error = map_provider_error(
            ProviderAdminError::new(ProviderAdminErrorKind::Invalid),
            operation,
        );
        assert_eq!(error.kind(), AdminErrorKind::Invalid);
        assert_eq!(error.diagnostic_kind(), expected);
    }
}
