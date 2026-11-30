//! 在 attempt 中间件提交后应用所选平台的生成规则

use super::provider::ProviderMiddlewareTerminal;
use crate::{
    error::ProviderError, operation::Operation, settings::prompt_rewrite::ProviderPromptRules,
};
use gateway_protocol::prompt_rewrite::SizeLimitExceeded;
use std::sync::Arc;

pub(super) fn oversize_error(_: SizeLimitExceeded) -> ProviderError {
    ProviderError::invalid_request("Rewritten prompt exceeds the request body size limit.")
        .with_request_details("prompt_rewrite_too_large", None)
}

pub(super) fn wrap(
    terminal: ProviderMiddlewareTerminal,
    rules: &Arc<ProviderPromptRules>,
    limit: usize,
) -> ProviderMiddlewareTerminal {
    let rules = Arc::clone(rules);
    Box::new(move |mut operation, headers| {
        Box::pin(async move {
            if let Operation::Generate(request) = &mut operation {
                let payload = request.protocol_payload();
                let edit = gateway_protocol::prompt_rewrite::plan(
                    payload.protocol(),
                    payload.body(),
                    |text| rules.replace_prefix(text, limit),
                )
                .map_err(oversize_error)?;
                if let Some(edit) = edit {
                    request
                        .apply_prompt_edit(edit, limit)
                        .map_err(oversize_error)?;
                }
            }
            terminal(operation, headers).await
        })
    })
}
