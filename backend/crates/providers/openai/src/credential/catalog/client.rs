//! 从 Key 可见的账号目录中选取模型来源，组装客户端条目

use super::*;
use crate::credential::CodexSelectionModel;
use gateway_core::operation::Feature;
use gateway_core::routing::{
    FrozenAccountScope, ModelPresentation, ProviderModelContent, ProviderModelDescriptor,
};
use gateway_protocol::anthropic::ANTHROPIC_PROTOCOL;

impl CodexCredentialCatalogService {
    /// 原生条目取自后台发现的账号目录；用当前账号版本和冻结的 Key 政策双重过滤
    pub async fn client_model_catalog(
        &self,
        scope: &FrozenAccountScope,
        protocol: &str,
        has_upstream_adapters: bool,
    ) -> Result<Vec<ProviderModelDescriptor>, CodexCredentialCatalogError> {
        if let Some(snapshot) = self.cached()? {
            // 正文相同的账号只需核对每个模型在当前政策下的首选来源
            let mut candidates = BTreeSet::new();
            for (content, members) in snapshot.sources.iter() {
                if let Some(id) = members.iter().find(|id| scope.allows(id)) {
                    candidates.insert(id.clone());
                } else {
                    continue;
                }
                // 相同目录下的账号可能有不同适配器或认证类型
                if content.generation_protocol == protocol
                    && !content.daybreak.is_empty()
                    && (has_upstream_adapters
                        || content
                            .daybreak
                            .values()
                            .flatten()
                            .any(|id| CodexSelectionModel::Requested(id).requires_api_key()))
                {
                    candidates.extend(members.iter().filter(|id| scope.allows(id)).cloned());
                    continue;
                }
                for id in &content.ids {
                    if let Some(account) = members
                        .iter()
                        .find(|account| scope.allows_model(account, id))
                    {
                        candidates.insert(account.clone());
                    }
                }
            }
            let ids = candidates.into_iter().collect::<Vec<_>>();
            let accounts = self.repository.list_for_accounts(&ids).await?;
            let now = SystemTime::now();
            if !ids.is_empty()
                && accounts.len() == ids.len()
                && accounts.iter().all(|a| eligible_catalog_account(a, now))
                && let Some(latest) = self.snapshot_after_cookies(&accounts).await?
                && Arc::ptr_eq(&snapshot.sources, &latest.sources)
            {
                let entries = accounts
                    .iter()
                    .map(|a| {
                        let key = CodexCatalogScope::for_account(a);
                        latest
                            .entries
                            .get(&key)
                            .map(|entry| (a.id(), entry.as_ref()))
                    })
                    .collect::<Option<Vec<_>>>();
                if let Some(entries) = entries {
                    return client_descriptors(scope, protocol, entries);
                }
            }
        }

        // 进程快照可能落后于凭据提交；数据库在一次读取中复核版本和套餐
        let provider =
            ProviderKind::new("openai").map_err(|_| CodexCredentialCatalogError::Cache)?;
        let ids = scope
            .allowed_account_ids()
            .filter(|id| {
                scope
                    .directory()
                    .account(id)
                    .is_some_and(|account| account.provider_kind() == &provider)
            })
            .cloned()
            .collect::<Vec<_>>();
        let entries = self.load_scoped_entries(&provider, &ids).await?;
        client_descriptors(
            scope,
            protocol,
            entries
                .iter()
                .map(|(key, entry)| (&key.account_id, entry.as_ref())),
        )
    }

    pub(crate) async fn account_supports_reasoning_summary(
        &self,
        account: &ProviderAccount,
        model: &UpstreamModelId,
    ) -> bool {
        let key = CodexCatalogScope::for_account(account);
        let supports = |entry: &Arc<AccountEntry>| {
            entry
                .content
                .model(model)
                .is_some_and(|model| model.capabilities().supports_reasoning_summary())
        };
        if let Ok(Some(snapshot)) = self
            .snapshot_after_cookies(std::slice::from_ref(account))
            .await
            && let Some(entry) = snapshot.entries.get(&key)
        {
            return supports(entry);
        }
        // OAuth 维护已推进凭据版本时，可读取数据库中已同步更新的目录
        let Ok(provider) = ProviderKind::new("openai") else {
            return false;
        };
        self.load_scoped_entries(&provider, std::slice::from_ref(account.id()))
            .await
            .is_ok_and(|entries| entries.get(&key).is_some_and(supports))
    }
}

fn client_descriptors<'a>(
    scope: &FrozenAccountScope,
    protocol: &str,
    entries: impl IntoIterator<Item = (&'a ProviderAccountId, &'a AccountEntry)>,
) -> Result<Vec<ProviderModelDescriptor>, CodexCredentialCatalogError> {
    let mut selected = BTreeMap::new();
    let mut available = false;
    for (account, entry) in entries {
        available = true;
        // 一个账号目录来自同一协议，先筛选来源再合并同名条目
        if entry.content.generation_protocol != protocol {
            continue;
        }
        for (position, model) in entry.content.models.iter().enumerate() {
            let target = model.request_model().as_str();
            if !scope.allows_model(account, target) {
                continue;
            }
            let order = (
                entry.api_key,
                model.document().protocol() != "codex",
                account,
                position,
            );
            let slot = selected
                .entry(model.request_model())
                .or_insert_with(|| (order, model, BTreeMap::new()));
            if order < slot.0 {
                (slot.0, slot.1) = (order, model);
            }
            if entry.api_key || !CodexSelectionModel::Requested(target).requires_api_key() {
                for (tier, ids) in &entry.content.daybreak {
                    if ids.contains(target) {
                        slot.2
                            .entry(Feature::Daybreak(*tier))
                            .or_insert_with(Vec::new)
                            .push(account.clone());
                    }
                }
            }
        }
    }
    if !available {
        return Err(CodexCredentialCatalogError::NoEligibleCredential);
    }
    let mut models: Vec<_> = selected.into_values().collect();
    models.sort_unstable_by_key(|(order, ..)| *order);
    Ok(models
        .into_iter()
        .map(|(_, model, feature_sources)| ProviderModelDescriptor {
            model: model.request_model().clone(),
            feature_sources,
            content: client_model_content(model, protocol),
        })
        .collect())
}

fn client_model_content(model: &CodexCatalogModel, protocol: &str) -> ProviderModelContent {
    if protocol == ANTHROPIC_PROTOCOL {
        return ProviderModelContent::Adapted(ModelPresentation::new(
            Some(model.display_name().to_owned()),
            None,
        ));
    }
    if model.document().protocol() == "codex" {
        return ProviderModelContent::Native(model.document().clone());
    }
    let id = model.request_model().as_str();
    ProviderModelContent::Adapted(
        ModelPresentation::new(Some(id.to_owned()), None)
            .with_agent_tools(true, false)
            .with_hidden(is_specialized_api_model(id)),
    )
}

fn is_specialized_api_model(model: &str) -> bool {
    // 普通目录不提供 Codex 可见性；仅按已知的专用模型 ID 隐藏，保留未知 ID 和直接调用
    // 依据 https://developers.openai.com/api/docs/models 与 Codex 的语音通话模型
    matches!(
        model,
        "dall-e-2"
            | "dall-e-3"
            | "chatgpt-image-latest"
            | "gpt-image-1"
            | "gpt-image-1-mini"
            | "gpt-image-1.5"
            | "gpt-image-1.5-2025-12-16"
            | "gpt-image-2"
            | "gpt-image-2-2026-04-21"
            | "gpt-image-2.5-flare"
            | "gpt-image-2.5-flare-2026-09-08"
            | "gpt-image-2.5-sunburst"
            | "gpt-image-2.5-sunburst-2026-09-08"
            | "gpt-image-2.6-flare"
            | "gpt-image-2.6-sunburst"
            | "gpt-live-1"
            | "gpt-live-1-codex"
            | "gpt-live-transcribe"
            | "gpt-realtime"
            | "gpt-realtime-2025-08-28"
            | "gpt-realtime-1.5"
            | "gpt-realtime-2"
            | "gpt-realtime-2.1"
            | "gpt-realtime-2.1-mini"
            | "gpt-realtime-mini"
            | "gpt-realtime-mini-2025-10-06"
            | "gpt-realtime-mini-2025-12-15"
            | "gpt-realtime-translate"
            | "gpt-realtime-whisper"
            | "gpt-4o-realtime-preview"
            | "gpt-4o-realtime-preview-2024-10-01"
            | "gpt-4o-realtime-preview-2024-12-17"
            | "gpt-4o-realtime-preview-2025-06-03"
            | "gpt-4o-mini-realtime-preview"
            | "gpt-4o-mini-realtime-preview-2024-12-17"
            | "tts-1"
            | "tts-1-hd"
            | "gpt-4o-mini-tts"
            | "gpt-4o-mini-tts-2025-03-20"
            | "gpt-4o-mini-tts-2025-12-15"
    )
}
