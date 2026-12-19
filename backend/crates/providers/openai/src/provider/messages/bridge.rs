//! 为显式 Key 映射装配 Messages 与 Codex OAuth 的协议转换

use super::*;
use gateway_core::engine::provider::NativeResponseTranslator;
use gateway_protocol::anthropic::{ResponsesToMessagesStream, messages_to_responses_request};

impl CodexProvider {
    pub(in crate::provider) async fn execute_mapped_messages(
        self: Arc<Self>,
        operation: Operation,
        mut headers: Vec<MiddlewareHeader>,
        model: UpstreamModelId,
        context: AttemptContext,
        mut selected: SelectedGenerate,
    ) -> Result<ProviderStream, ProviderError> {
        let Operation::Generate(generate) = &operation else {
            return Err(invalid_request());
        };
        if generate.source_protocol() != ANTHROPIC_PROTOCOL {
            return Err(invalid_request());
        }
        let payload = generate.protocol_payload();
        let affinity = crate::credential::derive_messages_session_affinity(
            payload,
            &headers,
            context.client_api_key_ref(),
        );
        if !context.is_diagnostic_required_account() {
            self.selector
                .validate_selected_affinity(
                    &mut selected.lease,
                    affinity.as_ref(),
                    None,
                    context.account_selection_policy(),
                )
                .await
                .map_err(map_selection_error)?;
        }

        let original = payload.body();
        let translator = Translator(ResponsesToMessagesStream::new(original));
        let mut translated = messages_to_responses_request(original).map_err(|error| {
            let failure = match &error {
                gateway_protocol::anthropic::MessageError::InvalidRequest(message) => {
                    ProviderError::invalid_request(message)
                }
                _ => invalid_request(),
            };
            failure.with_source(error)
        })?;
        crate::compat::normalize_translated_codex_service_tier(&mut translated);
        if original
            .get("thinking")
            .and_then(|thinking| thinking.get("display"))
            .is_some_and(|display| display == "summarized")
            && let Some(reasoning) = translated
                .get_mut("reasoning")
                .and_then(Value::as_object_mut)
            && reasoning
                .get("effort")
                .and_then(Value::as_str)
                .is_some_and(|effort| effort != "none")
            && self
                .catalog
                .account_supports_reasoning_summary(selected.lease.account(), &model)
                .await
        {
            reasoning.insert("summary".into(), json!("auto"));
        }
        if let Some(affinity) = affinity {
            // 复用按 Key 隔离的会话锚点，出站时再按账号映射缓存键
            translated.insert(
                "prompt_cache_key".into(),
                Value::String(affinity.persistence_hash().to_owned()),
            );
        }

        let mut source_context = payload.context().clone();
        let keep = |name: &str| {
            let name = name.to_ascii_lowercase();
            !name.starts_with("anthropic-")
                && !name.starts_with("x-anthropic-")
                && !name.starts_with("x-claude-code-")
                && !matches!(name.as_str(), "x-api-key" | "x-app")
        };
        if let Some(entries) = source_context
            .get_mut(crate::transport::request::PASSTHROUGH_HEADERS_CONTEXT_KEY)
            .and_then(Value::as_array_mut)
        {
            entries.retain(|entry| entry.get(0).and_then(Value::as_str).is_some_and(keep));
        }
        headers.retain(|header| keep(header.name()));
        let body = serde_json::to_vec(&translated).map_err(|_| invalid_request())?;
        let operation = operation
            .replace_protocol_wire(None, source_context)
            .and_then(|operation| operation.translate_protocol_wire(OPENAI_PROTOCOL, body.into()))
            .map_err(|_| invalid_request())?;
        if let Operation::Generate(generate) = &operation {
            selected.frozen_requirements = generate.wire_capability_requirements();
        }
        let stream = self
            .execute_selected_generate(
                operation,
                headers,
                model,
                context,
                selected,
                crate::transport::protocol::responses::HistoryProtocol::MappedMessages,
            )
            .await?;
        Ok(stream.with_native_response_translator(translator))
    }
}

struct Translator(ResponsesToMessagesStream);

impl NativeResponseTranslator for Translator {
    fn source_protocol(&self) -> &str {
        OPENAI_PROTOCOL
    }

    fn target_protocol(&self) -> &str {
        ANTHROPIC_PROTOCOL
    }

    fn translate(
        &mut self,
        event: &ProtocolWireEvent,
    ) -> Result<Vec<ProtocolWireEvent>, ProviderError> {
        if let Some(raw) = event.raw_json_body() {
            let response =
                serde_json::from_slice(raw).map_err(|error| protocol_error().with_source(error))?;
            let message = self
                .0
                .complete_json(&response)
                .map_err(|error| protocol_error().with_source(error))?;
            let raw = serde_json::to_vec(&message)
                .map_err(|error| protocol_error().with_source(error))?;
            return ProtocolWireEvent::raw_json(ANTHROPIC_PROTOCOL, raw.into())
                .map(|wire| vec![wire])
                .map_err(|error| protocol_error().with_source(error));
        }
        if !event.has_json_data() {
            return Ok(Vec::new());
        }
        let mut event_with_type;
        let data = if event.data()["type"].is_null()
            && let Some(kind) = event.event_type()
            && event.data().is_object()
        {
            event_with_type = event.data().clone();
            event_with_type["type"] = Value::String(kind.into());
            &event_with_type
        } else {
            event.data()
        };
        self.0
            .push(data)
            .map_err(|error| protocol_error().with_source(error))?
            .into_iter()
            .map(|data| {
                let name = data["type"].as_str().map(str::to_owned);
                ProtocolWireEvent::json(ANTHROPIC_PROTOCOL, name, data)
                    .map_err(|error| protocol_error().with_source(error))
            })
            .collect()
    }
    fn finish(&mut self) -> Result<Vec<ProtocolWireEvent>, ProviderError> {
        self.0
            .finish()
            .map_err(|error| protocol_error().with_source(error))?;
        Ok(Vec::new())
    }
}
