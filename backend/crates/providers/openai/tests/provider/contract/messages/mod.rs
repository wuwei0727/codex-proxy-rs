//! Messages 原生 wire、Chat 直接转换和同协议计数合同

mod affinity;
mod continuation;
mod translator;

use super::*;
use gateway_core::event::ProviderResponseTimings;
use gateway_core::operation::TokenCountRequest;
use provider_openai::credential::{ApiKeyProtocol, ResponsesTransport};

const MESSAGES_SSE: &str = concat!(
    ": keepalive\r\n\r\n",
    "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_native\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"gpt-5.4\",\"content\":[],\"usage\":{\"input_tokens\":10,\"cache_read_input_tokens\":2,\"cache_creation_input_tokens\":3,\"output_tokens\":0}}}\n\n",
    "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
    "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"hello\"},\"future\":true}\n\n",
    "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
    "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"input_tokens\":11,\"output_tokens\":2}}\n\n",
    "event: message_stop\ndata: { \"type\":\"message_stop\",\"future\":{\"keep\":true} }\n\n",
);

async fn seed(store: &Arc<MemoryAccountStore>, server: &MockServer, protocol: ApiKeyProtocol) {
    store
        .seed_api_key_for_protocol(
            "acct_provider_contract",
            server.uri(),
            ResponsesTransport::Http,
            protocol,
        )
        .await;
}

fn messages_operation(stream: bool) -> Operation {
    let body = json!({
        "model":"gpt-5.4", "max_tokens":128, "stream":stream,
        "thinking":{"type":"adaptive"}, "output_config":{"effort":"xhigh"},
        "messages":[
            {"role":"assistant","content":[{"type":"thinking","thinking":"prior thought","signature":"real-native-signature"},{"type":"text","text":"before"}]},
            {"role":"user","content":"hello"},
            {"role":"system","content":[],"output_config":{"effort":"medium"}}
        ],
        "future_option":{"preserve":true}
    });
    Operation::Generate(GenerateRequest::from_protocol_payload(
        ProtocolPayload::json_object("anthropic", body.as_object().unwrap().clone())
            .unwrap()
            .with_context(Map::from_iter([(
                "opaque_request_headers".to_owned(),
                json!([
                    ["anthropic-version", STANDARD.encode("2026-10-21")],
                    ["anthropic-beta", STANDARD.encode("native-feature")],
                    ["anthropic-workspace-id", STANDARD.encode("workspace-test")],
                    ["x-session-id", STANDARD.encode("external-session")],
                    [
                        "x-conversation-id",
                        STANDARD.encode("external-conversation")
                    ],
                    ["x-business-extension", STANDARD.encode("keep")]
                ]),
            )])),
    ))
}

fn chat_operation(stream: bool) -> Operation {
    let source = generate_with_downstream_headers();
    let Operation::Generate(source) = source else {
        unreachable!()
    };
    let mut body = json!({"model":"gpt-5.4", "stream":stream,
        "reasoning_effort":"xhigh", "stop":"END",
        "messages":[{"role":"user","content":"hello"}]});
    if stream {
        body["stream_options"] = json!({"include_usage":true});
    }
    Operation::Generate(GenerateRequest::from_protocol_payload(
        ProtocolPayload::json_object("chat_completions", body.as_object().unwrap().clone())
            .unwrap()
            .with_context(source.protocol_payload().context().clone()),
    ))
}

#[tokio::test]
async fn final_usage_before_truncation_keeps_only_explicitly_priceable_cost() {
    for (priced, long_cache, fast) in [
        (false, false, false),
        (true, false, false),
        (true, true, false),
        (true, false, true),
    ] {
        let server = MockServer::start().await;
        let store = Arc::new(MemoryAccountStore::default());
        seed(&store, &server, ApiKeyProtocol::Messages).await;
        let mut body = MESSAGES_SSE
            .split("event: message_stop")
            .next()
            .unwrap()
            .to_owned();
        if long_cache {
            body = body.replace(
                "\"cache_creation_input_tokens\":3",
                "\"cache_creation_input_tokens\":3,\"cache_creation\":{\"ephemeral_1h_input_tokens\":3}",
            );
        }
        if fast {
            body = body.replace(
                "\"output_tokens\":2",
                "\"output_tokens\":2,\"speed\":\"fast\"",
            );
        }
        Mock::given(method("POST"))
            .and(path("/messages"))
            .respond_with(ResponseTemplate::new(200).set_body_raw(body, "text/event-stream"))
            .expect(1)
            .mount(&server)
            .await;
        let pricing = if priced {
            serde_json::from_value(json!({"openai":{"gpt-5.4":{
                "multiplierBps":10000,"bands":{"standard":{
                    "input":"2","output":"4","cacheRead":"0.5","cacheWrite":"3"
                }}
            }}}))
            .unwrap()
        } else {
            Default::default()
        };
        let mut stream = provider(&store)
            .execute(
                planned_request("openai", messages_operation(true)),
                context_with_pricing(
                    "req_messages_truncated",
                    CancellationToken::new(),
                    FastMode::Default,
                    pricing,
                ),
            )
            .await
            .unwrap();
        let mut usage = Usage::new();
        let mut cost = None;
        let mut failed = false;
        while let Some(result) = stream.next().await {
            match result {
                Ok(event) => {
                    for fact in event.canonical_facts() {
                        match fact {
                            GatewayEvent::Usage(value) => usage.merge(value),
                            GatewayEvent::CalculatedCost(value) => {
                                cost = Some(value.clone().into_estimate())
                            }
                            _ => {}
                        }
                    }
                }
                Err(error) => {
                    assert_eq!(error.kind(), ProviderErrorKind::Protocol);
                    failed = true;
                }
            }
        }
        assert!(failed);
        assert_eq!(usage.input_tokens, Some(16));
        assert_eq!(usage.output_tokens, Some(2));
        if priced && !long_cache && !fast {
            assert_eq!(
                cost.unwrap().total().unwrap().amount().canonical(),
                "0.00004"
            );
        } else {
            assert!(cost.is_none());
        }
        server.verify().await;
    }
}

#[tokio::test]
async fn native_messages_preserve_json_sse_headers_and_real_signatures() {
    for streaming in [false, true] {
        let server = MockServer::start().await;
        let store = Arc::new(MemoryAccountStore::default());
        seed(&store, &server, ApiKeyProtocol::Messages).await;
        let json_response = "{ \"id\":\"msg_native\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"gpt-5.4\",\"content\":[{\"type\":\"text\",\"text\":\"hello\"}],\"stop_reason\":\"end_turn\",\"usage\":{\"input_tokens\":11,\"cache_read_input_tokens\":2,\"cache_creation_input_tokens\":3,\"output_tokens\":2},\"future\":true }\n";
        let raw = if streaming {
            MESSAGES_SSE
        } else {
            json_response
        };
        Mock::given(method("POST"))
            .and(path("/messages"))
            .and(header("x-api-key", "sk-api-test-only"))
            .and(header("anthropic-version", "2026-10-21"))
            .and(header("anthropic-beta", "native-feature"))
            .and(header("x-session-id", "external-session"))
            .and(header("x-conversation-id", "external-conversation"))
            .respond_with(ResponseTemplate::new(200).set_body_raw(
                raw,
                if streaming {
                    "text/event-stream"
                } else {
                    "application/json"
                },
            ))
            .expect(1)
            .mount(&server)
            .await;
        let operation = messages_operation(streaming);
        let original = operation.middleware_body().unwrap();
        let provider = provider(&store);
        let mut stream = provider
            .execute(
                planned_request("openai", operation),
                context("req_messages_native", CancellationToken::new()),
            )
            .await
            .unwrap();
        let mut received = Vec::new();
        let mut usage = Usage::new();
        let mut timings = ProviderResponseTimings::default();
        while let Some(event) = stream.next().await {
            let event = event.unwrap();
            if let Some(snapshot) = event.response_observation() {
                timings = snapshot.timings();
            }
            if let Some(wire) = event.wire_event() {
                assert_eq!(wire.protocol(), "anthropic");
                if let Some(raw) = wire.raw_sse_frame().or(wire.raw_json_body()) {
                    received.extend_from_slice(raw);
                }
            }
            for fact in event.canonical_facts() {
                if let GatewayEvent::Usage(newer) = fact {
                    usage.merge(newer);
                }
            }
        }
        assert!(timings.first_event_ms.is_some());
        assert!(timings.first_token_ms.is_some());
        assert!(timings.first_text_ms.is_some());
        assert!(timings.first_reasoning_ms.is_none());
        assert_eq!(received, raw.as_bytes());
        assert_eq!(usage.input_tokens, Some(16));
        assert_eq!(usage.cached_input_tokens, Some(2));
        assert_eq!(usage.cache_write_input_tokens, Some(3));
        assert_eq!(usage.output_tokens, Some(2));
        let requests = server.received_requests().await.unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&requests[0].body).unwrap(),
            serde_json::from_slice::<Value>(&original).unwrap()
        );
        assert!(!requests[0].headers.contains_key("chatgpt-account-id"));
        server.verify().await;
    }
}

#[tokio::test]
async fn chat_reaches_each_selected_protocol_with_target_header_boundaries() {
    for target in [ApiKeyProtocol::Messages, ApiKeyProtocol::Responses] {
        let server = MockServer::start().await;
        let store = Arc::new(MemoryAccountStore::default());
        seed(&store, &server, target).await;
        let (endpoint, response) = if target == ApiKeyProtocol::Messages {
            ("/messages", MESSAGES_SSE.to_owned())
        } else {
            (
                "/responses",
                format!(
                    "event: response.created\ndata: {{\"type\":\"response.created\",\"response\":{{\"id\":\"resp_scope_capture\",\"model\":\"gpt-5.4\",\"status\":\"in_progress\",\"output\":[]}}}}\n\n{CAPTURE_COMPLETED_SSE}"
                ),
            )
        };
        Mock::given(method("POST"))
            .and(path(endpoint))
            .respond_with(ResponseTemplate::new(200).set_body_raw(response, "text/event-stream"))
            .expect(1)
            .mount(&server)
            .await;
        let operation = chat_operation(true);
        let expected_protocol = operation.protocol().to_owned();
        let mut stream = provider(&store)
            .execute(
                planned_request("openai", operation),
                context("req_messages_translation", CancellationToken::new()),
            )
            .await
            .unwrap();
        let mut terminal_seen = false;
        while let Some(event) = stream.next().await {
            let event = event.unwrap();
            let terminal = event
                .canonical_facts()
                .iter()
                .any(|fact| matches!(fact, GatewayEvent::Completed(_)));
            for event in stream.translate_native_response(event, terminal).unwrap() {
                if let Some(wire) = event.wire_event() {
                    assert_eq!(wire.protocol(), expected_protocol);
                }
                terminal_seen |= event
                    .canonical_facts()
                    .iter()
                    .any(|fact| matches!(fact, GatewayEvent::Completed(_)));
            }
        }
        assert!(terminal_seen);
        let requests = server.received_requests().await.unwrap();
        let request = requests
            .iter()
            .find(|request| request.method == "POST")
            .unwrap();
        let headers = &request.headers;
        let body: Value = serde_json::from_slice(&request.body).unwrap();
        assert_eq!(headers.get("x-business-extension").unwrap(), "keep");
        if target == ApiKeyProtocol::Messages {
            assert_eq!(body["stop_sequences"], json!(["END"]));
            for name in [
                "session-id",
                "thread-id",
                "x-codex-future",
                "x-openai-internal-future",
            ] {
                assert!(!headers.contains_key(name));
            }
        } else {
            assert!(body.get("stop_sequences").is_none() && body.get("stop").is_none());
            assert_eq!(body["reasoning"]["effort"], "xhigh");
            assert!(body.get("max_output_tokens").is_none());
            for name in [
                "anthropic-version",
                "anthropic-beta",
                "anthropic-workspace-id",
            ] {
                assert!(!headers.contains_key(name));
            }
        }
        server.verify().await;
    }
}

#[tokio::test]
async fn chat_service_tiers_follow_the_selected_responses_upstream() {
    for api_key in [false, true] {
        for (options, oauth_tier, api_tier) in [
            (json!({"service_tier":"auto"}), None, Some("auto")),
            (json!({"service_tier":"default"}), None, Some("default")),
            (
                json!({"service_tier":"priority"}),
                Some("priority"),
                Some("priority"),
            ),
        ] {
            let server = MockServer::start().await;
            let store = Arc::new(MemoryAccountStore::default());
            if api_key {
                seed(&store, &server, ApiKeyProtocol::Responses).await;
            } else {
                create_account(&store, "acct_provider_contract").await;
            }
            Mock::given(method("POST"))
                .and(path(if api_key {
                    "/responses"
                } else {
                    "/codex/responses"
                }))
                .respond_with(
                    ResponseTemplate::new(200)
                        .set_body_raw(CAPTURE_COMPLETED_SSE, "text/event-stream"),
                )
                .expect(1)
                .mount(&server)
                .await;
            let mut body = json!({"model":"gpt-5.4","max_tokens":128,"stream":true,"messages":[{"role":"user","content":"hello"}]});
            body.as_object_mut()
                .unwrap()
                .extend(options.as_object().unwrap().clone());
            let operation = Operation::Generate(GenerateRequest::from_protocol_payload(
                ProtocolPayload::json_object("chat_completions", body.as_object().unwrap().clone())
                    .unwrap()
                    .with_context(Map::from_iter([("use_websocket".to_owned(), json!(false))])),
            ));
            let mut stream = provider_with_base_url(&store, server.uri())
                .execute(
                    planned_request("openai", operation),
                    context("req_translated_tier", CancellationToken::new()),
                )
                .await
                .unwrap();
            while let Some(event) = stream.next().await {
                event.unwrap();
            }
            let requests = server.received_requests().await.unwrap();
            let sent = captured_request_body(&requests[0]);
            let expected = if api_key { api_tier } else { oauth_tier };
            assert_eq!(sent.get("service_tier").and_then(Value::as_str), expected);
            let hint = expected.map_or_else(
                || "model=gpt-5.4".to_owned(),
                |tier| format!("model=gpt-5.4;tier={tier}"),
            );
            assert_eq!(requests[0].headers["x-codex-routing-hint"], hint);
            server.verify().await;
        }
    }
}

#[tokio::test]
async fn custom_messages_count_locally_without_billable_usage() {
    let rules = gateway_core::settings::prompt_rewrite::CompiledPromptRewrite::new(
        serde_json::from_value(
            json!([{"name":"客户端规则","matchMode":"regex", "pattern":r"repeated\s+prefix", "replacement":""}]),
        )
        .unwrap(),
    )
    .unwrap()
    .for_provider(&ProviderKind::new("openai").unwrap());
    let mut baseline = None;
    for (source, configured, system, oauth) in [
        ("anthropic", None, "rule", false),
        ("anthropic", rules.clone(), "repeated prefixrule", false),
        ("token-count", rules.clone(), "repeated prefixrule", false),
        ("anthropic", rules, "repeated prefixrule", true),
    ] {
        let server = MockServer::start().await;
        let store = Arc::new(MemoryAccountStore::default());
        if oauth {
            create_account(&store, "acct_provider_contract").await;
        } else {
            seed(&store, &server, ApiKeyProtocol::Messages).await;
        }
        let body = serde_json::to_vec(
            &json!({"system":system,"messages":[{"role":"user","content":"hello world"}]}),
        )
        .unwrap()
        .into();
        let operation = Operation::CountTokens(TokenCountRequest::from_raw_json(
            RawJsonPayload::new(source, body).unwrap(),
        ));
        let mut stream = provider(&store)
            .execute(
                planned_request("openai", operation),
                context_for_request(
                    RequestAttemptContext::new(
                        ModelRequestId::new("req_messages_count").unwrap(),
                        ClientApiKeyId::new("key_openai_contract").unwrap(),
                    )
                    .with_client_model_mapped(oauth)
                    .with_prompt_rewrite_rules(configured),
                    CancellationToken::new(),
                ),
            )
            .await
            .unwrap();
        let mut count = None;
        while let Some(event) = stream.next().await {
            let event = event.unwrap();
            assert!(!event.canonical_facts().iter().any(|fact| matches!(
                fact,
                GatewayEvent::Usage(_) | GatewayEvent::CalculatedCost(_)
            )));
            if let Some(wire) = event.wire_event() {
                assert_eq!(wire.protocol(), source);
                let body: Value = serde_json::from_slice(wire.raw_json_body().unwrap()).unwrap();
                count = body.get("input_tokens").and_then(Value::as_u64);
            }
        }
        let count = count.unwrap();
        assert!(count > 0);
        assert_eq!(count, *baseline.get_or_insert(count));
        assert!(server.received_requests().await.unwrap().is_empty());
    }
}

#[tokio::test]
async fn rewritten_messages_count_checks_body_with_routed_model() {
    let server = MockServer::start().await;
    let store = Arc::new(MemoryAccountStore::default());
    seed(&store, &server, ApiKeyProtocol::Messages).await;
    let rules = gateway_core::settings::prompt_rewrite::CompiledPromptRewrite::new(
        serde_json::from_value(json!([{
            "name":"Script rule", "matchMode":"prefix", "pattern":"Old", "replacement":"New"
        }]))
        .unwrap(),
    )
    .unwrap()
    .for_provider(&ProviderKind::new("openai").unwrap());
    let body =
        serde_json::to_vec(&json!({"system":"Old","messages":[{"role":"user","content":"hello"}]}))
            .unwrap();
    let limit = body.len();
    let operation = Operation::CountTokens(TokenCountRequest::from_raw_json(
        RawJsonPayload::new("anthropic", body.into()).unwrap(),
    ));
    let attempt = context_for_request(
        RequestAttemptContext::new(
            ModelRequestId::new("req_messages_count_limit").unwrap(),
            ClientApiKeyId::new("key_openai_contract").unwrap(),
        )
        .with_request_body_limit(limit)
        .with_prompt_rewrite_rules(rules),
        CancellationToken::new(),
    );
    let error = provider(&store)
        .execute(planned_request("openai", operation), attempt)
        .await
        .err()
        .expect("rewritten count must include routed model in its body limit");
    assert_eq!(error.kind(), ProviderErrorKind::InvalidRequest);
    assert_eq!(
        error.send_state(),
        gateway_core::upstream::UpstreamSendState::NotSent
    );
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn cancelled_local_count_returns_no_usage_or_result() {
    let server = MockServer::start().await;
    let store = Arc::new(MemoryAccountStore::default());
    seed(&store, &server, ApiKeyProtocol::Messages).await;
    let cancel = CancellationToken::new();
    let operation = Operation::CountTokens(TokenCountRequest::from_raw_json(
        RawJsonPayload::new(
            "anthropic",
            Bytes::from_static(br#"{"messages":[{"role":"user","content":"hello"}]}"#),
        )
        .unwrap(),
    ));
    let mut stream = provider(&store)
        .execute(
            planned_request("openai", operation),
            context("req_cancel_local_count", cancel.clone()),
        )
        .await
        .unwrap();
    cancel.cancel();
    assert!(
        matches!(stream.next().await, Some(Err(error)) if error.kind() == ProviderErrorKind::Cancelled)
    );
    assert!(stream.next().await.is_none());
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn official_messages_count_preserves_native_result_and_never_estimates_after_failure() {
    use gateway_core::engine::middleware::outbound::Target;

    for source in ["anthropic", "token-count"] {
        for status in [200, 429] {
            let server = MockServer::start().await;
            let store = Arc::new(MemoryAccountStore::default());
            store
                .seed_api_key_for_protocol(
                    "acct_provider_contract",
                    "https://api.anthropic.com/v1".to_owned(),
                    ResponsesTransport::Http,
                    ApiKeyProtocol::Messages,
                )
                .await;
            let expected_body = if status == 200 {
                "{ \"input_tokens\": 42 }\n"
            } else {
                "{\"type\":\"error\",\"error\":{\"type\":\"rate_limit_error\",\"message\":\"native count limited\"}}"
            };
            Mock::given(method("POST"))
                .and(path("/v1/messages/count_tokens"))
                .and(header("x-api-key", "sk-api-test-only"))
                .and(header("anthropic-version", "2023-06-01"))
                .respond_with(
                    ResponseTemplate::new(status).set_body_raw(expected_body, "application/json"),
                )
                .expect(1)
                .mount(&server)
                .await;
            let uri = format!("{}/v1/messages/count_tokens", server.uri());
            let attempt = outbound_context("req_native_messages_count", move |request| {
                // 验证官方目标已按原生计数准备，再通过现有出站挂载改向本地合同服务器
                let Target::Http {
                    method,
                    uri: original_uri,
                } = &request.target
                else {
                    panic!("原生计数必须使用 HTTP");
                };
                assert_eq!(method, reqwest::Method::POST);
                assert_eq!(
                    original_uri,
                    "https://api.anthropic.com/v1/messages/count_tokens"
                );
                assert!(!request.header_map().unwrap().contains_key("authorization"));
                let body: Value = serde_json::from_slice(&request.body).unwrap();
                assert_eq!(body["model"], "gpt-5.4");
                assert!(body.get("max_tokens").is_none());
                request.target = Target::Http {
                    method: reqwest::Method::POST,
                    uri: uri.parse().unwrap(),
                };
                Ok(())
            });
            let operation = Operation::CountTokens(TokenCountRequest::from_raw_json(
                RawJsonPayload::new(
                    source,
                    Bytes::from_static(br#"{"messages":[{"role":"user","content":"hello"}]}"#),
                )
                .unwrap(),
            ));
            let mut stream = provider(&store)
                .execute(planned_request("openai", operation), attempt)
                .await
                .unwrap();
            let mut raw = Vec::new();
            let mut failed = false;
            while let Some(event) = stream.next().await {
                match event {
                    Ok(event) => {
                        assert!(!event.canonical_facts().iter().any(|fact| matches!(
                            fact,
                            GatewayEvent::Usage(_) | GatewayEvent::CalculatedCost(_)
                        )));
                        if let Some(wire) = event.wire_event() {
                            assert_eq!(wire.protocol(), source);
                            if let Some(bytes) = wire.raw_json_body() {
                                raw.extend_from_slice(bytes);
                            }
                        }
                    }
                    Err(_) => failed = true,
                }
            }
            assert_eq!(failed, status != 200);
            if status == 200 {
                assert_eq!(raw, expected_body.as_bytes());
            } else {
                assert!(raw.is_empty());
            }
            server.verify().await;
        }
    }
}

#[tokio::test]
async fn chat_thinking_uses_selected_account_catalog_and_preserves_fast_betas() {
    let store = Arc::new(MemoryAccountStore::default());
    let adaptive = MockServer::start().await;
    let manual = MockServer::start().await;
    for (account, server, capabilities) in [
        (
            "acct_provider_contract",
            &adaptive,
            json!({"thinking":{"supported":true,"types":{"adaptive":{"supported":true},"enabled":{"supported":false},"disabled":{"supported":false}}},"effort":{"high":{"supported":true}}}),
        ),
        ("acct_manual", &manual, json!({})),
    ] {
        store
            .seed_api_key_for_protocol(
                account,
                server.uri(),
                ResponsesTransport::Http,
                ApiKeyProtocol::Messages,
            )
            .await;
        Mock::given(method("GET")).and(path("/models"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data":[{"id":"gpt-5.4","max_tokens":2048,"capabilities":capabilities}],"has_more":false})))
            .expect(1).mount(server).await;
        Mock::given(method("POST"))
            .and(path("/messages"))
            .respond_with(
                ResponseTemplate::new(200).set_body_raw(MESSAGES_SSE, "text/event-stream"),
            )
            .expect(2)
            .mount(server)
            .await;
    }
    let provider = provider_with_catalog_and_base_url(&store, adaptive.uri()).await;
    for _ in 0..2 {
        for account in ["acct_provider_contract", "acct_manual"] {
            let body = json!({"model":"unrelated-client-alias","messages":[{"role":"user","content":"hello"}],"max_completion_tokens":4096,"reasoning_effort":"high","tools":[{"type":"function","function":{"name":"echo","parameters":{"type":"object"}}}],"parallel_tool_calls":false,"service_tier":"priority"});
            let operation = Operation::Generate(GenerateRequest::from_protocol_payload(
                ProtocolPayload::json_object("chat_completions", body.as_object().unwrap().clone())
                    .unwrap()
                    .with_context(Map::from_iter([(
                        "opaque_request_headers".into(),
                        json!([
                            ["anthropic-beta", STANDARD.encode("feature-a")],
                            ["anthropic-beta", STANDARD.encode("feature-b")]
                        ]),
                    )])),
            ));
            let mut stream = Arc::clone(&provider)
                .execute(
                    planned_request("openai", operation),
                    diagnostic_context("req_messages_capabilities", account),
                )
                .await
                .unwrap();
            while let Some(event) = stream.next().await {
                event.unwrap();
            }
        }
    }
    for (server, thinking) in [
        (&adaptive, json!({"type":"adaptive"})),
        (&manual, json!({"type":"enabled","budget_tokens":2047})),
    ] {
        for request in server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .filter(|request| request.method == "POST")
        {
            let body: Value = serde_json::from_slice(&request.body).unwrap();
            assert_eq!(body["model"], "gpt-5.4");
            assert_eq!(body["thinking"], thinking);
            assert_eq!(body["max_tokens"], 2048);
            assert_eq!(body["speed"], "fast");
            assert!(body.get("service_tier").is_none());
            assert_eq!(
                body["tool_choice"],
                json!({"type":"auto","disable_parallel_tool_use":true})
            );
            assert_eq!(
                request.headers.get("anthropic-beta").unwrap(),
                "feature-a,feature-b,fast-mode-2026-02-01"
            );
        }
        server.verify().await;
    }
}

#[tokio::test]
async fn cancelled_messages_request_never_sends_generation_or_catalog_lookup() {
    let server = MockServer::start().await;
    let store = Arc::new(MemoryAccountStore::default());
    seed(&store, &server, ApiKeyProtocol::Messages).await;
    let cancellation = CancellationToken::new();
    cancellation.cancel();
    let result = provider(&store)
        .execute(
            planned_request("openai", generate_operation()),
            context("req_cancel_catalog", cancellation),
        )
        .await;
    assert!(matches!(result,Err(error) if error.kind()==ProviderErrorKind::Cancelled));
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn messages_json_and_sse_deliver_consistent_chat_terminal_states() {
    for (reason, expected_reason) in [
        ("end_turn", "stop"),
        ("max_tokens", "length"),
        ("refusal", "content_filter"),
    ] {
        let mut completions = Vec::new();
        for streaming in [false, true] {
            let server = MockServer::start().await;
            let store = Arc::new(MemoryAccountStore::default());
            seed(&store, &server, ApiKeyProtocol::Messages).await;
            let body = json!({"id":"msg_native","type":"message","role":"assistant","model":"gpt-5.4","content":[{"type":"text","text":"hello"}],"stop_reason":reason,"usage":{"input_tokens":11,"cache_read_input_tokens":2,"cache_creation_input_tokens":3,"output_tokens":2}});
            let response = if streaming {
                ResponseTemplate::new(200).set_body_raw(
                    MESSAGES_SSE.replace("end_turn", reason),
                    "text/event-stream",
                )
            } else {
                ResponseTemplate::new(200).set_body_json(body)
            };
            Mock::given(method("POST"))
                .and(path("/messages"))
                .respond_with(response)
                .expect(1)
                .mount(&server)
                .await;
            let mut stream = provider(&store)
                .execute(
                    planned_request("openai", chat_operation(streaming)),
                    context("req_messages_terminal", CancellationToken::new()),
                )
                .await
                .unwrap();
            let mut accumulator = gateway_protocol::chat_completions::ChatAccumulator::default();
            let mut completion = None;
            let mut terminal_count = 0;
            while let Some(event) = stream.next().await {
                let event = event.unwrap();
                let terminal = event
                    .canonical_facts()
                    .iter()
                    .any(|fact| matches!(fact, GatewayEvent::Completed(_)));
                for event in stream.translate_native_response(event, terminal).unwrap() {
                    terminal_count += usize::from(
                        event
                            .canonical_facts()
                            .iter()
                            .any(|fact| matches!(fact, GatewayEvent::Completed(_))),
                    );
                    if let Some(wire) = event.wire_event() {
                        assert_eq!(wire.protocol(), "chat_completions");
                        if wire.raw_json_body().is_some() {
                            completion = Some(
                                serde_json::from_slice(wire.raw_json_body().unwrap()).unwrap(),
                            );
                        } else {
                            accumulator.push(wire.data()).unwrap();
                        }
                    }
                }
            }
            assert_eq!(terminal_count, 1);
            let value = completion.unwrap_or_else(|| accumulator.finish().unwrap());
            assert_eq!(value["choices"][0]["finish_reason"], expected_reason);
            assert_eq!(value["usage"]["prompt_tokens"], 16);
            assert_eq!(value["usage"]["completion_tokens"], 2);
            completions.push(value);
            server.verify().await;
        }
        assert_eq!(completions[0]["choices"], completions[1]["choices"]);
        assert_eq!(completions[0]["usage"], completions[1]["usage"]);
    }
}

#[tokio::test]
async fn many_messages_json_blocks_stay_in_one_chat_completion() {
    let server = MockServer::start().await;
    let store = Arc::new(MemoryAccountStore::default());
    seed(&store, &server, ApiKeyProtocol::Messages).await;
    let content = (0..100)
        .map(|index| json!({"type":"text","text":format!("block {index}")}))
        .collect::<Vec<_>>();
    Mock::given(method("POST"))
        .and(path("/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"id":"msg_many","type":"message","role":"assistant","model":"gpt-5.4","content":content,"stop_reason":"max_tokens","usage":{"input_tokens":10,"output_tokens":100}})))
        .expect(1)
        .mount(&server)
        .await;
    let mut stream = provider(&store)
        .execute(
            planned_request("openai", chat_operation(false)),
            context("req_messages_many_blocks", CancellationToken::new()),
        )
        .await
        .unwrap();
    let mut received = Vec::new();
    while let Some(event) = stream.next().await {
        let event = event.unwrap();
        let terminal = event
            .canonical_facts()
            .iter()
            .any(|fact| matches!(fact, GatewayEvent::Completed(_)));
        for event in stream.translate_native_response(event, terminal).unwrap() {
            if let Some(wire) = event.wire_event() {
                received.push(wire.raw_json_body().map_or_else(
                    || wire.data().clone(),
                    |raw| serde_json::from_slice(raw).unwrap(),
                ));
            }
        }
    }
    assert_eq!(received.len(), 1);
    assert_eq!(received[0]["object"], "chat.completion");
    assert_eq!(received[0]["choices"][0]["finish_reason"], "length");
    let text = received[0]["choices"][0]["message"]["content"]
        .as_str()
        .unwrap();
    assert!(text.starts_with("block 0"));
    assert!(text.ends_with("block 99"));
    server.verify().await;
}

#[tokio::test]
async fn oversized_messages_json_is_rejected_before_wire_delivery() {
    let server = MockServer::start().await;
    let store = Arc::new(MemoryAccountStore::default());
    seed(&store, &server, ApiKeyProtocol::Messages).await;
    let mut body = br#"{"type":"message","id":"msg_big","model":"gpt-5.4","content":[],"stop_reason":"end_turn","usage":{}}"#.to_vec();
    body.resize(16 * 1024 * 1024 + 1, b' ');
    Mock::given(method("POST"))
        .and(path("/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(body, "application/json"))
        .mount(&server)
        .await;
    let mut stream = provider(&store)
        .execute(
            planned_request("openai", messages_operation(false)),
            context("req_big_json", CancellationToken::new()),
        )
        .await
        .unwrap();
    while let Some(event) = stream.next().await {
        match event {
            Err(err) => {
                assert_eq!(err.kind(), ProviderErrorKind::Protocol);
                return;
            }
            Ok(event) => assert!(event.wire_event().is_none()),
        }
    }
    panic!("超限的 JSON 必须失败");
}

#[tokio::test]
async fn cold_directory_never_queries_models_during_generation() {
    let server = MockServer::start().await;
    let store = Arc::new(MemoryAccountStore::default());
    seed(&store, &server, ApiKeyProtocol::Messages).await;
    Mock::given(method("GET"))
        .and(path("/models"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(Duration::from_secs(2))
                .set_body_json(
                    json!({"data":[{"id":"gpt-5.4","max_tokens":2048}],"has_more":false}),
                ),
        )
        .expect(0)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(MESSAGES_SSE, "text/event-stream"))
        .expect(2)
        .mount(&server)
        .await;
    let provider = provider(&store);
    for _ in 0..2 {
        let mut stream = provider
            .clone()
            .execute(
                planned_request("openai", chat_operation(true)),
                context("req_slow_catalog", CancellationToken::new()),
            )
            .await
            .unwrap();
        while let Some(event) = stream.next().await {
            event.unwrap();
        }
    }
    let limits = server
        .received_requests()
        .await
        .unwrap()
        .into_iter()
        .filter(|r| r.method == "POST")
        .map(|r| {
            serde_json::from_slice::<Value>(&r.body).unwrap()["max_tokens"]
                .as_u64()
                .unwrap()
        })
        .collect::<Vec<_>>();
    assert_eq!(limits, [32000, 32000]);
    server.verify().await;
}

#[tokio::test]
async fn native_generation_and_counts_cannot_select_another_protocol_with_the_same_model() {
    for (target, operation) in [
        (ApiKeyProtocol::Messages, generate_operation()),
        (ApiKeyProtocol::Responses, messages_operation(false)),
        (
            ApiKeyProtocol::Responses,
            Operation::CountTokens(TokenCountRequest::from_raw_json(
                RawJsonPayload::new(
                    "anthropic",
                    Bytes::from_static(br#"{"messages":[{"role":"user","content":"hello"}]}"#),
                )
                .unwrap(),
            )),
        ),
    ] {
        let server = MockServer::start().await;
        let store = Arc::new(MemoryAccountStore::default());
        seed(&store, &server, target).await;
        let error = provider(&store)
            .execute(
                planned_request("openai", operation),
                context("req_no_native_conversion", CancellationToken::new()),
            )
            .await
            .err()
            .expect("same model name cannot authorize a different protocol");
        assert_eq!(error.kind(), ProviderErrorKind::NoEligibleAccount);
        assert_eq!(error.send_state(), UpstreamSendState::NotSent);
        assert!(server.received_requests().await.unwrap().is_empty());
    }
}

#[tokio::test]
async fn mapped_messages_reject_deferred_tools_before_sending_to_codex() {
    let server = MockServer::start().await;
    let store = Arc::new(MemoryAccountStore::default());
    create_account(&store, "acct_provider_contract").await;
    let provider = provider_with_base_url(&store, server.uri());
    let body = json!({
        "model":"group/claude-opus-5.5","max_tokens":128,"stream":true,
        "tools":[{"name":"lookup","defer_loading":true,"input_schema":{"type":"object"}}],
        "messages":[{"role":"user","content":"hello"}]
    });
    let operation = Operation::Generate(GenerateRequest::from_protocol_payload(
        ProtocolPayload::json_object("anthropic", body.as_object().unwrap().clone()).unwrap(),
    ));
    let error = provider
        .execute(
            planned_request("openai", operation),
            mapped_messages_context(),
        )
        .await
        .err()
        .expect("deferred tools require a client retry");
    assert_eq!(error.kind(), ProviderErrorKind::InvalidRequest);
    assert!(
        gateway_core::error::GatewayError::from_provider(&error)
            .client_message()
            .contains("tool search")
    );
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn mapped_messages_use_oauth_and_return_tool_use_to_the_client() {
    let server = MockServer::start().await;
    let store = Arc::new(MemoryAccountStore::default());
    create_account(&store, "acct_provider_contract").await;
    let provider = provider_with_base_url(&store, server.uri());
    let model = "group/claude-opus-5.5";
    let body = json!({
        "model": model, "max_tokens": 128, "stream": true,
        "system": "Keep replies concise.",
        "tools": [
            {"name":"DeferredToolPlaceholder","defer_loading":true,"input_schema":{"type":"object","properties":{}}},
            {"name":"lookup","input_schema":{"type":"object"}}
        ],
        "messages": [
            {"role":"user","content":"hello"},
            {"role":"assistant","content":[{"type":"tool_use","id":"call_previous","name":"lookup","input":{}}]},
            {"role":"user","content":[{"type":"tool_result","tool_use_id":"call_previous","content":"result"}]}
        ]
    });
    let operation = Operation::Generate(GenerateRequest::from_protocol_payload(
        ProtocolPayload::json_object("anthropic", body.as_object().unwrap().clone())
            .unwrap()
            .with_context(Map::from_iter([
                ("use_websocket".to_owned(), json!(false)),
                (
                    "opaque_request_headers".to_owned(),
                    json!([
                        ["anthropic-version", STANDARD.encode("2023-06-01")],
                        ["anthropic-beta", STANDARD.encode("test-beta")],
                        [
                            "x-claude-code-session-id",
                            STANDARD.encode("46af42c5-d7e1-407d-8f8f-ccc8cb157d66")
                        ],
                        ["session-id", STANDARD.encode("explicit-session")],
                        ["thread-id", STANDARD.encode("explicit-thread")],
                        ["x-client-request-id", STANDARD.encode("explicit-request")],
                        ["x-business-extension", STANDARD.encode("keep")]
                    ]),
                ),
            ])),
    ));
    let error = Arc::clone(&provider)
        .execute(
            planned_request("openai", operation.clone()),
            context("req_unmapped_messages", CancellationToken::new()),
        )
        .await
        .err()
        .expect("mapping must authorize the conversion");
    assert_eq!(error.kind(), ProviderErrorKind::NoEligibleAccount);
    assert!(server.received_requests().await.unwrap().is_empty());

    let tool = json!({"id":"fc_tool","type":"function_call","call_id":"call_new","name":"lookup","arguments":"{\"query\": \"new\"}","status":"completed"});
    let frames = [
        json!({"type":"response.created","response":{"id":"resp_mapped","status":"in_progress","model":"gpt-5.4","output":[]}}),
        json!({"type":"response.output_item.added","output_index":0,"item":{"id":"fc_tool","type":"function_call","call_id":"call_new","name":"lookup","arguments":"","status":"in_progress"}}),
        json!({"type":"response.function_call_arguments.delta","item_id":"fc_tool","output_index":0,"delta":"{\"query\": "}),
        json!({"type":"response.output_item.done","output_index":0,"item":tool}),
        json!({"type":"response.completed","response":{"id":"resp_mapped","status":"completed","model":"gpt-5.4","output":[tool],"usage":{"input_tokens":9,"input_tokens_details":{"cached_tokens":3},"output_tokens":4,"total_tokens":13}}}),
    ];
    let sse = frames
        .iter()
        .map(|frame| format!("data: {frame}\n\n"))
        .collect::<String>();
    Mock::given(method("POST"))
        .and(path("/codex/responses"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(sse, "text/event-stream"))
        .expect(2)
        .mount(&server)
        .await;
    let mut stream = Arc::clone(&provider)
        .execute(
            planned_request("openai", operation),
            context_for_request(
                mapped_messages_request_context().with_openai_request_settings(
                    gateway_core::settings::OpenAiRequestSettings {
                        request_country: OpenAiRequestCountry::Custom {
                            country: "JP".into(),
                        },
                        ..Default::default()
                    },
                ),
                CancellationToken::new(),
            ),
        )
        .await
        .unwrap();
    let mut output = gateway_protocol::anthropic::MessagesAccumulator::default();
    let mut response = None;
    while let Some(event) = stream.next().await {
        let event = event.unwrap();
        let terminal = event
            .canonical_facts()
            .iter()
            .any(|fact| matches!(fact, GatewayEvent::Completed(_)));
        for event in stream.translate_native_response(event, terminal).unwrap() {
            if let Some(wire) = event.wire_event() {
                assert_eq!(wire.protocol(), "anthropic");
                if let Some(message) = output.push(wire.data()).unwrap() {
                    assert!(response.replace(message).is_none());
                }
            }
        }
    }
    output.finish().unwrap();
    let response = response.expect("a complete Messages response");
    assert_eq!(response["model"], model);
    assert_eq!(response["stop_reason"], "tool_use");
    assert_eq!(
        response["content"][0],
        json!({"type":"tool_use","id":"call_new","name":"lookup","input":{"query":"new"}})
    );
    assert_eq!(response["usage"]["input_tokens"], 6);
    assert_eq!(response["usage"]["cache_read_input_tokens"], 3);
    assert_eq!(response["usage"]["output_tokens"], 4);

    let requests = server.received_requests().await.unwrap();
    assert!(!requests[0].headers.contains_key("anthropic-version"));
    assert!(!requests[0].headers.contains_key("anthropic-beta"));
    let sent = captured_request_body(&requests[0]);
    assert_eq!(sent["model"], "gpt-5.4");
    assert_eq!(sent["request_country"], "JP");
    let headers = &requests[0].headers;
    let thread = headers["thread-id"].to_str().unwrap();
    assert_eq!(sent["client_metadata"]["thread_id"], thread);
    assert_ne!(sent["prompt_cache_key"], thread);
    assert_ne!(
        sent["prompt_cache_key"],
        headers["session-id"].to_str().unwrap()
    );
    assert_ne!(headers["x-client-request-id"], headers["thread-id"]);
    assert_eq!(sent["tool_choice"], "auto");
    assert_eq!(sent["parallel_tool_calls"], true);
    assert_eq!(sent["tools"][0]["name"], "lookup");
    assert_eq!(sent["tools"][0]["strict"], false);
    assert!(sent["input"].as_array().unwrap().iter().any(|item| {
        item["type"] == "function_call_output" && item["call_id"] == "call_previous"
    }));

    let native = json!({
        "model":"gpt-5.4", "stream":true, "store":false,
        "tools":[{"type":"function","name":"lookup","parameters":{"type":"object"},"strict":false}],
        "tool_choice":"auto", "parallel_tool_calls":true,
        "reasoning":{"effort":"medium"}, "include":["reasoning.encrypted_content"],
        "input":[
            {"type":"message","role":"developer","content":[{"type":"input_text","text":"Keep replies concise."}]},
            {"type":"message","role":"user","content":[{"type":"input_text","text":"hello"}]},
            {"type":"function_call","call_id":"call_previous","name":"lookup","arguments":"{}"},
            {"type":"function_call_output","call_id":"call_previous","output":"result"}
        ]
    });
    let operation = Operation::Generate(GenerateRequest::from_protocol_payload(
        ProtocolPayload::json_object("openai", native.as_object().unwrap().clone())
            .unwrap()
            .with_context(Map::from_iter([
                ("use_websocket".into(), json!(false)),
                (
                    "opaque_request_headers".into(),
                    json!([["x-app", STANDARD.encode("cli")]]),
                ),
            ])),
    ));
    let mut native_stream = provider
        .execute(
            planned_request("openai", operation),
            context("req_native_messages_comparison", CancellationToken::new()),
        )
        .await
        .unwrap();
    while let Some(event) = native_stream.next().await {
        event.unwrap();
    }
    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests[1].headers["x-app"], "cli");
    let native_sent = captured_request_body(&requests[1]);
    assert_eq!(native_sent.get("request_country"), Some(&Value::Null));
    for field in [
        "model",
        "input",
        "tools",
        "tool_choice",
        "parallel_tool_calls",
        "reasoning",
        "store",
        "stream",
        "include",
    ] {
        assert_eq!(sent[field], native_sent[field], "outbound field {field}");
    }
    server.verify().await;
}

#[tokio::test]
async fn mapped_messages_share_scoped_session_identity_across_http_and_websocket() {
    let server = MockServer::start().await;
    let store = Arc::new(MemoryAccountStore::default());
    let first_account = "acct_provider_contract";
    let second_account = "acct_scope_new";
    create_account(&store, first_account).await;
    let account = store.account(first_account).unwrap();
    assert!(
        store
            .save_account_catalog(
                &gateway_core::account::AccountCatalogObservation {
                    account_id: account.id().clone(),
                    revision: account.revision(),
                    plan: account.plan_type().map(str::to_owned),
                    etag: None,
                    observed_at: SystemTime::now(),
                },
                b"\0{\"models\":[{\"slug\":\"gpt-5.4\",\"display_name\":\"GPT-5.4\"}]}",
            )
            .await
            .unwrap()
    );
    let provider = provider_with_base_url(&store, server.uri());
    let session = "46af42c5-d7e1-407d-8f8f-ccc8cb157d66";
    let other_session = "d043c93d-f3ed-4ee4-ae53-ef46a62d73af";
    Mock::given(method("POST"))
        .and(path("/codex/responses"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            concat!(
                "data: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_cache\",\"status\":\"in_progress\",\"model\":\"gpt-5.4\",\"output\":[]}}\n\n",
                "data: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_cache\",\"status\":\"completed\",\"model\":\"gpt-5.4\",\"output\":[]}}\n\n",
            ),
            "text/event-stream",
        ))
        .expect(7)
        .mount(&server)
        .await;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let websocket_provider =
        provider_with_base_url(&store, format!("http://{}", listener.local_addr().unwrap()));
    let websocket = tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let mut session_id = None;
        let mut socket =
            crate::transport::accept_codex_test_websocket_with(socket, |request, _| {
                session_id = Some(request.headers()["session-id"].to_str().unwrap().to_owned());
                assert_eq!(
                    request.headers()["thread-id"],
                    request.headers()["session-id"]
                );
                assert_eq!(
                    request.headers()["x-client-request-id"],
                    request.headers()["thread-id"]
                );
                assert!(!request.headers().contains_key("x-claude-code-session-id"));
                assert!(!request.headers().contains_key("x-app"));
                assert_eq!(request.headers()["x-business-extension"], "keep");
            })
            .await;
        let frame = socket.next().await.unwrap().unwrap();
        let body: Value = serde_json::from_str(frame.to_text().unwrap()).unwrap();
        for event in [
            r#"{"type":"response.created","response":{"id":"resp_ws_cache","status":"in_progress","model":"gpt-5.4","output":[]}}"#,
            r#"{"type":"response.completed","response":{"id":"resp_ws_cache","status":"completed","model":"gpt-5.4","output":[]}}"#,
        ] {
            socket.send(Message::Text(event.into())).await.unwrap();
        }
        (session_id.unwrap(), body)
    });

    for (key, session, prompt, use_websocket, account, workspace) in [
        (
            "key_openai_contract",
            Some(session),
            "first",
            false,
            first_account,
            None,
        ),
        (
            "key_openai_contract",
            Some(session),
            "changed input",
            false,
            first_account,
            None,
        ),
        (
            "key_openai_contract",
            Some(session),
            "new connection",
            true,
            first_account,
            None,
        ),
        (
            "key_openai_contract",
            Some(other_session),
            "first",
            false,
            first_account,
            None,
        ),
        (
            "key_openai_other",
            Some(session),
            "first",
            false,
            first_account,
            None,
        ),
        (
            "key_openai_contract",
            None,
            "first",
            false,
            first_account,
            None,
        ),
        (
            "key_openai_contract",
            Some(session),
            "same local account, new workspace",
            false,
            first_account,
            Some("workspace_reauthorized"),
        ),
        (
            "key_openai_contract",
            Some(session),
            "first",
            false,
            second_account,
            None,
        ),
    ] {
        if let Some(workspace) = workspace {
            store.set_oauth_workspace(account, workspace);
        }
        if account == second_account {
            store
                .set_enabled(&ProviderAccountId::new(first_account).unwrap(), false)
                .await
                .unwrap();
            create_account(&store, second_account).await;
        }
        let body = json!({
            "model":"group/claude-opus-5.5", "max_tokens":128, "stream":true,
            "messages":[{"role":"user","content":prompt}],
            "thinking":{"type":"adaptive","display":"summarized"},
        });
        let mut headers = vec![
            json!(["x-app", STANDARD.encode("cli")]),
            json!(["x-business-extension", STANDARD.encode("keep")]),
        ];
        if let Some(session) = session {
            headers.push(json!([
                "x-claude-code-session-id",
                STANDARD.encode(session)
            ]));
        }
        let context_fields = Map::from_iter([
            ("use_websocket".into(), json!(use_websocket)),
            ("opaque_request_headers".into(), json!(headers)),
        ]);
        let operation = Operation::Generate(GenerateRequest::from_protocol_payload(
            ProtocolPayload::json_object("anthropic", body.as_object().unwrap().clone())
                .unwrap()
                .with_context(context_fields),
        ));
        let context = context_for_request(
            RequestAttemptContext::new(
                ModelRequestId::new("req_mapped_cache_key").unwrap(),
                ClientApiKeyId::new(key).unwrap(),
            )
            .with_protocol("anthropic")
            .with_client_model_mapped(true)
            .with_request_location(Some(global_request_location())),
            CancellationToken::new(),
        );
        let selected_provider = if use_websocket {
            &websocket_provider
        } else {
            &provider
        };
        let mut stream = Arc::clone(selected_provider)
            .execute(planned_request("openai", operation), context)
            .await
            .unwrap();
        assert_eq!(stream.metadata().provider_account_id().as_str(), account);
        while let Some(event) = stream.next().await {
            event.unwrap();
        }
    }

    let requests = server.received_requests().await.unwrap();
    assert!(
        requests
            .iter()
            .all(|request| !request.headers.contains_key("x-claude-code-session-id"))
    );
    let bodies: Vec<_> = requests.iter().map(captured_request_body).collect();
    assert_eq!(bodies[0]["reasoning"]["summary"], "auto");
    assert!(bodies[6]["reasoning"].get("summary").is_none());
    let cache_key = bodies[0]["prompt_cache_key"].as_str().unwrap();
    uuid::Uuid::parse_str(cache_key).expect("scoped session identity");
    assert_ne!(cache_key, session);
    assert_eq!(bodies[1]["prompt_cache_key"], cache_key);
    assert_ne!(bodies[2]["prompt_cache_key"].as_str().unwrap(), cache_key);
    assert_ne!(bodies[3]["prompt_cache_key"].as_str().unwrap(), cache_key);
    assert!(bodies[4].get("prompt_cache_key").is_none());
    assert_ne!(bodies[5]["prompt_cache_key"].as_str().unwrap(), cache_key);
    assert_ne!(bodies[6]["prompt_cache_key"].as_str().unwrap(), cache_key);
    assert_ne!(bodies[5]["prompt_cache_key"], bodies[6]["prompt_cache_key"]);
    assert_eq!(
        bodies[5]["client_metadata"]["x-codex-installation-id"],
        bodies[0]["client_metadata"]["x-codex-installation-id"]
    );
    for (request, body) in requests.iter().zip(bodies.iter()) {
        assert!(!request.headers.contains_key("x-app"));
        assert_eq!(request.headers["x-business-extension"], "keep");
        assert!(body.get("request_country").is_none());
        assert_eq!(
            request
                .headers
                .get("session-id")
                .and_then(|value| value.to_str().ok()),
            body["prompt_cache_key"].as_str()
        );
        assert_eq!(
            body["client_metadata"]["session_id"],
            body["prompt_cache_key"]
        );
        assert_eq!(
            request
                .headers
                .get("thread-id")
                .and_then(|value| value.to_str().ok()),
            body["prompt_cache_key"].as_str()
        );
        assert_eq!(
            body["client_metadata"]["thread_id"],
            body["prompt_cache_key"]
        );
        if let Some(thread) = request.headers.get("thread-id") {
            assert_eq!(&request.headers["x-client-request-id"], thread);
        } else {
            assert!(request.headers.contains_key("x-client-request-id"));
        }
        for name in [
            "x-codex-window-id",
            "x-codex-turn-metadata",
            "x-codex-turn-state",
            "x-codex-beta-features",
        ] {
            assert!(!request.headers.contains_key(name));
        }
    }
    let (websocket_session, websocket_body) = websocket.await.unwrap();
    assert!(websocket_body.get("request_country").is_none());
    assert_eq!(websocket_body["reasoning"]["summary"], "auto");
    assert_eq!(websocket_session, cache_key);
    assert_eq!(websocket_body["client_metadata"]["session_id"], cache_key);
    assert_eq!(websocket_body["client_metadata"]["thread_id"], cache_key);
    assert_eq!(websocket_body["prompt_cache_key"], cache_key);
}

#[tokio::test]
async fn mapped_messages_reasoning_summary_respects_model_and_thinking_settings() {
    let server = MockServer::start().await;
    let store = Arc::new(MemoryAccountStore::default());
    create_account(&store, "acct_provider_contract").await;
    Mock::given(method("GET"))
        .and(path("/codex/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "models": [
                {"slug":"gpt-5.4","display_name":"GPT-5.4"},
                {"slug":"gpt-no-summary","display_name":"No summary","supports_reasoning_summary_parameter":false},
            ]
        })))
        .expect(1)
        .mount(&server)
        .await;
    let provider = provider_with_catalog_and_base_url(&store, server.uri()).await;
    let cases = [
        (
            "gpt-5.4",
            json!({"type":"adaptive","display":"summarized"}),
            Some("auto"),
        ),
        ("gpt-5.4", json!({"type":"adaptive"}), None),
        ("gpt-5.4", Value::Null, None),
        (
            "gpt-5.4",
            json!({"type":"adaptive","display":"omitted"}),
            None,
        ),
        (
            "gpt-5.4",
            json!({"type":"adaptive","display":"updates"}),
            None,
        ),
        ("gpt-5.4", json!({"type":"disabled"}), None),
        (
            "gpt-no-summary",
            json!({"type":"adaptive","display":"summarized"}),
            None,
        ),
    ];
    Mock::given(method("POST"))
        .and(path("/codex/responses"))
        .respond_with(|request: &wiremock::Request| {
            let request = captured_request_body(request);
            let model = &request["model"];
            let created = json!({"type":"response.created","response":{"id":"resp_summary_test","status":"in_progress","model":model,"output":[]}});
            let completed = json!({"type":"response.completed","response":{"id":"resp_summary_test","status":"completed","model":model,"output":[]}});
            ResponseTemplate::new(200).set_body_raw(
                format!("data: {created}\n\ndata: {completed}\n\n"),
                "text/event-stream",
            )
        })
        .expect(cases.len() as u64)
        .mount(&server)
        .await;
    for (model, thinking, _) in &cases {
        let mut body = json!({
            "model":"group/claude-opus-5.5", "max_tokens":128, "stream":true,
            "messages":[{"role":"user","content":"hello"}],
        });
        if !thinking.is_null() {
            body["thinking"] = thinking.clone();
        }
        let operation = Operation::Generate(GenerateRequest::from_protocol_payload(
            ProtocolPayload::json_object("anthropic", body.as_object().unwrap().clone())
                .unwrap()
                .with_context(Map::from_iter([("use_websocket".into(), json!(false))])),
        ));
        let mut stream = Arc::clone(&provider)
            .execute(
                planned_request_for_model("openai", operation, model),
                mapped_messages_context(),
            )
            .await
            .unwrap();
        while let Some(event) = stream.next().await {
            event.unwrap_or_else(|error| panic!("{model} with {thinking}: {error:?}"));
        }
    }
    let requests = server.received_requests().await.unwrap();
    let requests = requests
        .iter()
        .filter(|request| request.method.as_str() == "POST");
    for (request, (model, _, expected)) in requests.zip(cases) {
        let body = captured_request_body(request);
        assert_eq!(body["model"], model);
        assert_eq!(
            body["reasoning"].get("summary").and_then(Value::as_str),
            expected
        );
    }
    server.verify().await;
}

#[tokio::test]
async fn mapped_messages_report_upstream_failures_and_truncated_streams() {
    for (response_text, failure) in [(false, true), (true, true), (true, false)] {
        let server = MockServer::start().await;
        let store = Arc::new(MemoryAccountStore::default());
        create_account(&store, "acct_provider_contract").await;
        let mut frames = vec![
            json!({"type":"response.created","response":{"id":"resp_failure","status":"in_progress","model":"gpt-5.4","output":[]}}),
        ];
        if response_text {
            frames.push(json!({"type":"response.output_text.delta","output_index":0,"content_index":0,"delta":"partial output"}));
        }
        if failure {
            frames.push(json!({"type":"response.failed","response":{"id":"resp_failure","status":"failed","error":{"code":"invalid_prompt","message":"fixture upstream rejection"}}}));
        }
        let sse = frames
            .iter()
            .map(|frame| format!("data: {frame}\n\n"))
            .collect::<String>();
        Mock::given(method("POST"))
            .and(path("/codex/responses"))
            .respond_with(ResponseTemplate::new(200).set_body_raw(sse, "text/event-stream"))
            .expect(1)
            .mount(&server)
            .await;
        let operation = messages_operation(true);
        let Operation::Generate(generate) = &operation else {
            unreachable!()
        };
        let mut source_context = generate.protocol_payload().context().clone();
        source_context.insert("use_websocket".into(), json!(false));
        let operation = operation
            .replace_protocol_wire(None, source_context)
            .unwrap();
        let mut stream = provider_with_base_url(&store, server.uri())
            .execute(
                planned_request("openai", operation),
                mapped_messages_context(),
            )
            .await
            .unwrap();
        let mut output = Vec::new();
        let mut error = loop {
            match stream
                .next()
                .await
                .expect("missing terminal must be an error")
            {
                Ok(event) => {
                    for translated in stream.translate_native_response(event, false).unwrap() {
                        if let Some(wire) = translated.wire_event() {
                            output.push(wire.data().clone());
                        }
                    }
                }
                Err(error) => break error,
            }
        };
        for event in error.take_atomic_client_events() {
            if let Some(wire) = event.wire_event() {
                assert_eq!(wire.protocol(), "anthropic");
                output.push(wire.data().clone());
            }
        }
        assert_eq!(error.send_state(), UpstreamSendState::Sent);
        assert_eq!(
            output
                .iter()
                .any(|event| event["type"] == "content_block_delta"),
            response_text
        );
        assert!(!output.iter().any(|event| event["type"] == "message_stop"));
        let error_frames = output
            .iter()
            .filter(|event| event["type"] == "error")
            .collect::<Vec<_>>();
        if failure {
            assert_eq!(error_frames.len(), 1);
            assert_eq!(error_frames[0]["error"]["type"], "invalid_request_error");
            assert_eq!(
                error_frames[0]["error"]["message"],
                "fixture upstream rejection"
            );
        } else {
            assert_eq!(error.kind(), ProviderErrorKind::Protocol);
            assert!(error_frames.is_empty());
        }
        server.verify().await;
    }
}

fn mapped_messages_context() -> AttemptContext {
    context_for_request(mapped_messages_request_context(), CancellationToken::new())
}

fn mapped_messages_request_context() -> RequestAttemptContext {
    RequestAttemptContext::new(
        ModelRequestId::new("req_mapped_messages").unwrap(),
        ClientApiKeyId::new("key_openai_contract").unwrap(),
    )
    .with_protocol("anthropic")
    .with_client_model_mapped(true)
    .with_request_location(Some(global_request_location()))
}
