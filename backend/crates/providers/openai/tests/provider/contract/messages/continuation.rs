//! 验证映射 Messages 的 WebSocket 增量、分叉与完整回放

use super::*;
use crate::transport::privacy::{policy, workspace_rule};

const SESSION: &str = "c88393c2-e6ed-4c96-a865-21649308be5c";

type Upstream = tokio_tungstenite::WebSocketStream<TcpStream>;

async fn upstream() -> (Arc<MemoryAccountStore>, TcpListener, String) {
    let store = Arc::new(MemoryAccountStore::default());
    create_account(&store, "acct_provider_contract").await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    (store, listener, url)
}

async fn accept(listener: &TcpListener) -> Upstream {
    let (stream, _) = listener.accept().await.unwrap();
    crate::transport::accept_codex_test_websocket_with(stream, |request, _| {
        let headers = request.headers();
        assert_eq!(headers["thread-id"], headers["session-id"]);
        assert_eq!(headers["x-client-request-id"], headers["thread-id"]);
    })
    .await
}

async fn read_frame(socket: &mut Upstream) -> Value {
    let frame = socket.next().await.unwrap().unwrap();
    serde_json::from_str(frame.to_text().unwrap()).unwrap()
}

async fn write_frame(socket: &mut Upstream, event: Value) {
    socket
        .send(Message::Text(event.to_string().into()))
        .await
        .unwrap();
}

async fn start(socket: &mut Upstream, id: &str) {
    write_frame(
        socket,
        json!({"type":"response.created","response":{"id":id,"model":"gpt-5.4","status":"in_progress","output":[]}}),
    )
    .await;
}

async fn complete(socket: &mut Upstream, id: &str, output: Value) {
    start(socket, id).await;
    write_frame(
        socket,
        json!({
            "type":"response.completed",
            "response":{"id":id,"object":"response","model":"gpt-5.4","status":"completed","output":output,
            "usage":{"input_tokens":10,"output_tokens":3,"total_tokens":13}}
        }),
    )
    .await;
}

async fn complete_from_events(socket: &mut Upstream, id: &str, output: Value, indexed: bool) {
    start(socket, id).await;
    for (index, item) in output.as_array().unwrap().iter().enumerate() {
        let mut event = json!({"type":"response.output_item.done","item":item});
        if indexed {
            event["output_index"] = json!(index);
        }
        write_frame(socket, event).await;
    }
    write_frame(
        socket,
        json!({"type":"response.completed","response":{"id":id,
            "usage":{"input_tokens":10,"output_tokens":3,"total_tokens":13}}}),
    )
    .await;
}

fn user(text: &str) -> Value {
    json!({"role":"user","content":text})
}

fn text_output(text: &str) -> Value {
    json!([{"type":"message","role":"assistant","content":[{"type":"output_text","text":text}]}])
}

fn assistant(response: &Value) -> Value {
    json!({"role":"assistant","content":response["content"]})
}

async fn request(
    provider: &Arc<CodexProvider>,
    messages: &[Value],
    tool_description: &str,
) -> Value {
    request_with_tools(
        provider,
        messages,
        json!([
            {"name":"lookup","description":tool_description,"input_schema":{"type":"object"}}
        ]),
    )
    .await
}

async fn request_with_tools(
    provider: &Arc<CodexProvider>,
    messages: &[Value],
    tools: Value,
) -> Value {
    let body = json!({
        "model":"group/claude-opus-5.5","max_tokens":512,"stream":true,
        "thinking":{"type":"adaptive"}, "output_config":{"effort":"high"},
        "tools":tools,
        "messages":messages
    });
    let operation = Operation::Generate(GenerateRequest::from_protocol_payload(
        ProtocolPayload::json_object("anthropic", body.as_object().unwrap().clone())
            .unwrap()
            .with_context(Map::from_iter([(
                "opaque_request_headers".into(),
                json!([["x-claude-code-session-id", STANDARD.encode(SESSION)]]),
            )])),
    ));
    let mut stream = Arc::clone(provider)
        .execute(
            planned_request("openai", operation),
            context_for_request(
                mapped_messages_request_context().with_privacy(Some(
                    provider_openai::transport::privacy::compile(&policy(vec![workspace_rule(
                        "masked",
                    )]))
                    .unwrap(),
                )),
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
            if let Some(wire) = event.wire_event()
                && let Some(message) = output.push(wire.data()).unwrap()
            {
                assert!(response.replace(message).is_none());
            }
        }
    }
    output.finish().unwrap();
    response.unwrap()
}

#[tokio::test]
async fn mapped_claude_code_search_loads_tools_and_survives_incremental_and_full_replay() {
    const LOOKUP: &str = "mcp__probe__lookup";
    let (store, listener, url) = upstream().await;
    let provider = provider_with_base_url(&store, url);
    let server = tokio::spawn(async move {
        let mut socket = accept(&listener).await;
        let first = read_frame(&mut socket).await;
        assert_eq!(first["tools"].as_array().unwrap().len(), 1);
        assert_eq!(first["tools"][0]["type"], "tool_search");
        assert_eq!(first["tools"][0]["execution"], "client");
        let search_call = json!({
            "id":"ts_probe","type":"tool_search_call","execution":"client","call_id":"call_search",
            "status":"completed","arguments":{"query":format!("select:{LOOKUP}")}
        });
        complete_from_events(&mut socket, "resp_search", json!([search_call]), true).await;

        let search = read_frame(&mut socket).await;
        assert_eq!(search["previous_response_id"], "resp_search");
        assert_eq!(search["tools"], first["tools"]);
        let search_result = json!({
            "type":"tool_search_output","execution":"client","call_id":"call_search","status":"completed",
            "tools":[{"type":"function","name":LOOKUP,"defer_loading":true,"strict":false,
                "parameters":{"type":"object","properties":{"key":{"type":"string"}}}}]
        });
        assert_eq!(search["input"], json!([search_result]));
        complete(
            &mut socket,
            "resp_lookup",
            json!([{
                "type":"function_call","id":"fc_probe","call_id":"call_lookup","name":LOOKUP,
                "arguments":"{\"key\":\"demo\"}","status":"completed"
            }]),
        )
        .await;

        let lookup = read_frame(&mut socket).await;
        assert_eq!(lookup["previous_response_id"], "resp_lookup");
        assert_eq!(
            lookup["input"],
            json!([
                {"type":"function_call_output","call_id":"call_lookup","output":"synthetic result"}
            ])
        );
        complete(&mut socket, "resp_result", text_output("Found it")).await;

        let replay = read_frame(&mut socket).await;
        assert!(replay.get("previous_response_id").is_none());
        assert_eq!(replay["tools"], first["tools"]);
        assert_eq!(replay["input"][1]["type"], "tool_search_call");
        assert_eq!(replay["input"][1]["call_id"], "call_search");
        assert_eq!(replay["input"][2], search_result);
        assert_eq!(replay["input"][3]["name"], LOOKUP);
        assert!(replay["input"][3].get("namespace").is_none());
        assert_eq!(replay["input"][4], lookup["input"][0]);
        complete(&mut socket, "resp_replay", text_output("Replayed")).await;
    });
    let mut tools = json!([
        {"name":"ToolSearch","description":"Find tools","input_schema":{"type":"object","properties":{"query":{"type":"string"}}}},
        {"name":"DeferredToolPlaceholder","defer_loading":true,"input_schema":{"type":"object","properties":{}}}
    ]);
    let mut history = vec![user("Find a tool")];
    let first = request_with_tools(&provider, &history, tools.clone()).await;
    assert_eq!(first["stop_reason"], "tool_use");
    assert_eq!(
        first["content"],
        json!([{
            "type":"tool_use","id":"call_search","name":"ToolSearch","input":{"query":format!("select:{LOOKUP}")}
        }])
    );
    history.push(assistant(&first));
    history.push(json!({"role":"user","content":[{
        "type":"tool_result","tool_use_id":"call_search","content":[{"type":"tool_reference","tool_name":LOOKUP}]
    }]}));
    tools.as_array_mut().unwrap().push(json!({
        "name":LOOKUP,"defer_loading":true,"input_schema":{"type":"object","properties":{"key":{"type":"string"}}}
    }));
    let lookup = request_with_tools(&provider, &history, tools.clone()).await;
    assert_eq!(lookup["content"][0]["name"], LOOKUP);
    history.push(assistant(&lookup));
    history.push(json!({"role":"user","content":[
        {"type":"tool_result","tool_use_id":"call_lookup","content":"synthetic result"}
    ]}));
    let result = request_with_tools(&provider, &history, tools.clone()).await;
    assert_eq!(result["content"][0]["text"], "Found it");

    history[0] = user("Find the same tool on my branch");
    let replay = request_with_tools(&provider, &history, tools).await;
    assert_eq!(replay["content"][0]["text"], "Replayed");
    server.await.unwrap();
}

#[tokio::test]
async fn mapped_messages_continue_tools_and_user_turns_only_when_the_history_and_options_match() {
    let (store, listener, url) = upstream().await;
    let provider = provider_with_base_url(&store, url);
    let server = tokio::spawn(async move {
        let mut socket = accept(&listener).await;
        let first = read_frame(&mut socket).await;
        let thread_id = first["client_metadata"]["thread_id"].as_str().unwrap();
        assert_eq!(first["prompt_cache_key"], thread_id);
        assert!(first.get("previous_response_id").is_none());
        assert_eq!(first["input"].as_array().unwrap().len(), 1);
        complete_from_events(&mut socket, "resp_tool", json!([
            {"type":"reasoning","id":"rs_fixture","summary":[],"encrypted_content":"opaque-reasoning"},
            {"type":"function_call","id":"fc_fixture","call_id":"call_lookup","name":"lookup","arguments":"{\"query\": \"file\"}","status":"completed"}
        ]), true).await;

        let tool = read_frame(&mut socket).await;
        assert_eq!(tool["client_metadata"]["thread_id"], thread_id);
        assert_eq!(tool["previous_response_id"], "resp_tool");
        assert_eq!(
            tool["input"],
            json!([
                {"type":"function_call_output","call_id":"call_lookup","output":"file contents"}
            ])
        );
        complete_from_events(
            &mut socket,
            "resp_result",
            text_output("I found the file"),
            false,
        )
        .await;

        let next = read_frame(&mut socket).await;
        assert_eq!(next["client_metadata"]["thread_id"], thread_id);
        assert_eq!(next["previous_response_id"], "resp_result");
        assert_eq!(
            next["input"],
            json!([
                {"type":"message","role":"user","content":[{"type":"input_text","text":"Summarize it"}]}
            ])
        );
        complete(&mut socket, "resp_summary", text_output("Summary")).await;

        let changed_tools = read_frame(&mut socket).await;
        assert!(changed_tools.get("previous_response_id").is_none());
        assert_eq!(changed_tools["input"].as_array().unwrap().len(), 8);
        assert_eq!(
            changed_tools["tools"][0]["description"],
            "New tool instructions"
        );
        complete(
            &mut socket,
            "resp_new_tools",
            text_output("New instructions applied"),
        )
        .await;

        let fork = read_frame(&mut socket).await;
        assert!(fork.get("previous_response_id").is_none());
        assert_eq!(
            fork["input"][0]["content"][0]["text"],
            "Edited earlier input"
        );
        complete(&mut socket, "resp_fork", text_output("Forked")).await;
    });

    let mut history = vec![user("Read the file")];
    let first = request(&provider, &history, "Look up a file").await;
    assert_eq!(first["stop_reason"], "tool_use");
    history.push(assistant(&first));
    history.push(json!({"role":"user","content":[{"type":"tool_result","tool_use_id":"call_lookup","content":"file contents"}]}));
    let second = request(&provider, &history, "Look up a file").await;
    history.push(assistant(&second));
    history.push(user("Summarize it"));
    let third = request(&provider, &history, "Look up a file").await;
    history.push(assistant(&third));
    history.push(user("Use the new instructions"));
    let fourth = request(&provider, &history, "New tool instructions").await;
    history.push(assistant(&fourth));
    history.push(user("Continue from the edited input"));
    history[0] = user("Edited earlier input");
    let fork = request(&provider, &history, "New tool instructions").await;
    assert_eq!(fork["id"], "resp_fork");
    server.await.unwrap();
}

#[tokio::test]
async fn mapped_messages_replay_full_history_once_when_upstream_rejects_the_connection_local_id() {
    let (store, listener, url) = upstream().await;
    let provider = provider_with_base_url(&store, url);
    let server = tokio::spawn(async move {
        let mut socket = accept(&listener).await;
        assert!(
            read_frame(&mut socket)
                .await
                .get("previous_response_id")
                .is_none()
        );
        complete(&mut socket, "resp_old", text_output("previous answer")).await;

        let incremental = read_frame(&mut socket).await;
        assert_eq!(incremental["previous_response_id"], "resp_old");
        write_frame(
            &mut socket,
            json!({"type":"response.created","response":{"id":"resp_rejected","output":[]}}),
        )
        .await;
        write_frame(&mut socket, json!({
            "type":"error","status":400,"error":{"code":"previous_response_not_found","message":"Previous response not found"}
        })).await;

        let mut socket = accept(&listener).await;
        let replay = read_frame(&mut socket).await;
        assert!(replay.get("previous_response_id").is_none());
        assert_eq!(replay["input"].as_array().unwrap().len(), 3);
        assert_eq!(replay["input"][1]["content"][0]["text"], "previous answer");
        complete(&mut socket, "resp_replayed", text_output("replayed answer")).await;

        let next = read_frame(&mut socket).await;
        assert_eq!(next["previous_response_id"], "resp_replayed");
        assert_eq!(next["input"].as_array().unwrap().len(), 1);
        complete(
            &mut socket,
            "resp_next",
            text_output("continued after replay"),
        )
        .await;
    });

    let mut history = vec![user("Hello")];
    let first = request(&provider, &history, "Look up a file").await;
    history.push(assistant(&first));
    history.push(user("What else?"));
    let replayed = request(&provider, &history, "Look up a file").await;
    assert_eq!(replayed["id"], "resp_replayed");
    history.push(assistant(&replayed));
    history.push(user("Go on"));
    let next = request(&provider, &history, "Look up a file").await;
    assert_eq!(next["id"], "resp_next");
    server.await.unwrap();
}

#[tokio::test]
async fn mapped_messages_can_replay_full_history_when_the_upstream_connection_is_gone() {
    let (store, listener, url) = upstream().await;
    let (closed_tx, closed_rx) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let mut socket = accept(&listener).await;
        let first = read_frame(&mut socket).await;
        let thread_id = first["client_metadata"]["thread_id"].as_str().unwrap();
        assert!(first.get("previous_response_id").is_none());
        assert_eq!(first["input"].as_array().unwrap().len(), 1);
        complete(&mut socket, "resp_first_connection", text_output("answer")).await;
        socket.send(Message::Close(None)).await.unwrap();
        // 等网关处理旧连接的关闭事件，再用同一个 Provider 发第二轮
        let _ = tokio::time::timeout(Duration::from_secs(3), socket.next())
            .await
            .unwrap();
        closed_tx.send(()).unwrap();

        let mut socket = accept(&listener).await;
        let replay = read_frame(&mut socket).await;
        assert_eq!(replay["client_metadata"]["thread_id"], thread_id);
        assert!(replay.get("previous_response_id").is_none());
        assert_eq!(replay["input"].as_array().unwrap().len(), 3);
        complete(&mut socket, "resp_after_reconnect", text_output("answer")).await;

        let mut socket = accept(&listener).await;
        let replay = read_frame(&mut socket).await;
        assert_eq!(replay["client_metadata"]["thread_id"], thread_id);
        assert!(replay.get("previous_response_id").is_none());
        assert_eq!(replay["input"].as_array().unwrap().len(), 5);
        complete(&mut socket, "resp_after_resume", text_output("resumed")).await;
    });

    let mut history = vec![user("First turn")];
    let provider = provider_with_base_url(&store, url.clone());
    let first = request(&provider, &history, "Look up a file").await;
    closed_rx.await.unwrap();

    history.push(assistant(&first));
    history.push(user("Continue the same conversation"));
    let resumed = request(&provider, &history, "Look up a file").await;
    assert_eq!(resumed["id"], "resp_after_reconnect");

    history.push(assistant(&resumed));
    history.push(user("Resume the saved conversation"));
    let restarted = provider_with_base_url(&store, url);
    let resumed = request(&restarted, &history, "Look up a file").await;
    assert_eq!(resumed["id"], "resp_after_resume");
    server.await.unwrap();
}
