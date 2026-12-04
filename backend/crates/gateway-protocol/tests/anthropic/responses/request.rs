//! 验证 Messages 的工具选择限制及历史回放在 Responses 中的语义

use gateway_protocol::anthropic::{
    MessageError, ResponsesToMessagesStream, messages_to_responses_request,
};
use serde_json::json;

#[test]
fn mapped_messages_reject_unsupported_search_protocol_and_unpaired_references() {
    let mut request = json!({"model":"model-alias","max_tokens":128,"messages":[{"role":"user","content":"hello"}]});
    for (field, value) in [
        (
            "tools",
            json!([{"name":"lookup","defer_loading":true,"input_schema":{"type":"object"}}]),
        ),
        (
            "tools",
            json!([
                {"name":"DeferredToolPlaceholder","defer_loading":true,"input_schema":{"type":"object","properties":{}}},
                {"name":"ToolSearch","input_schema":{"type":"object"}}
            ]),
        ),
        (
            "tools",
            json!([{"type":"tool_search_tool_bm25_20251119","name":"tool_search_tool_bm25"}]),
        ),
        (
            "messages",
            json!([{"role":"user","content":[{"type":"tool_reference","tool_name":"lookup"}]}]),
        ),
        (
            "messages",
            json!([{"role":"assistant","content":[{"type":"server_tool_use","name":"tool_search_tool_regex","id":"srvtoolu_1","input":{}}]}]),
        ),
        (
            "messages",
            json!([{"role":"assistant","content":[{"type":"tool_search_tool_result","tool_use_id":"srvtoolu_1","content":{"type":"tool_search_tool_search_result","tool_references":[]}}]}]),
        ),
        (
            "messages",
            json!([{"role":"user","content":[{"type":"tool_result","tool_use_id":"call_search","content":[{"type":"tool_reference","tool_name":"lookup"}]}]}]),
        ),
    ] {
        let mut unsupported = request.clone();
        unsupported[field] = value;
        let error = messages_to_responses_request(unsupported.as_object().unwrap()).unwrap_err();
        assert!(
            matches!(error, MessageError::InvalidRequest(message) if message.contains("tool search"))
        );
    }

    request["tools"] =
        json!([{"name":"lookup","defer_loading":false,"input_schema":{"type":"object"}}]);
    let translated = messages_to_responses_request(request.as_object().unwrap()).unwrap();
    assert_eq!(translated["tools"][0]["name"], "lookup");
}

#[test]
fn mapped_messages_load_claude_code_tools_at_their_search_result() {
    let search = json!({
        "name":"ToolSearch","description":"Find tools",
        "input_schema":{"type":"object","properties":{"query":{"type":"string"}},"required":["query"]}
    });
    let placeholder = json!({"name":"DeferredToolPlaceholder","defer_loading":true,
        "input_schema":{"type":"object","properties":{}}});
    let mut request = json!({
        "model":"model-alias","max_tokens":128,"messages":[{"role":"user","content":"Find tool"}],
        "tools":[search,placeholder]
    });
    let first = messages_to_responses_request(request.as_object().unwrap()).unwrap();
    assert_eq!(
        first["tools"],
        json!([{
            "type":"tool_search","execution":"client","description":"Find tools",
            "parameters":search["input_schema"]
        }])
    );

    let lookup = "mcp__probe__lookup";
    let parameters =
        json!({"type":"object","properties":{"key":{"type":"string"}},"required":["key"]});
    request["tools"].as_array_mut().unwrap().push(json!({
        "name":lookup, "description":"Look up a test key","input_schema":parameters,"defer_loading":true,
    }));
    request["messages"].as_array_mut().unwrap().extend([
        json!({"role":"assistant","content":[{"type":"tool_use","id":"call_search","name":"ToolSearch","input":{"query":"select:mcp__probe__lookup"}}]}),
        json!({"role":"user","content":[{"type":"tool_result","tool_use_id":"call_search","content":[
            {"type":"tool_reference","tool_name":lookup}
        ]}]}),
        json!({"role":"assistant","content":[{"type":"tool_use","id":"call_lookup","name":lookup,"input":{"key":"demo"}}]}),
        json!({"role":"user","content":[{"type":"tool_result","tool_use_id":"call_lookup","content":"Found the key"}]}),
    ]);
    let translated = messages_to_responses_request(request.as_object().unwrap()).unwrap();
    assert_eq!(translated["tools"], first["tools"]);
    let input = translated["input"].as_array().unwrap();
    assert_eq!(
        input[1],
        json!({
            "type":"tool_search_call","execution":"client","call_id":"call_search","status":"completed",
            "arguments":{"query":"select:mcp__probe__lookup"}
        })
    );
    assert_eq!(
        input[2],
        json!({
            "type":"tool_search_output","execution":"client","call_id":"call_search","status":"completed",
            "tools":[{"type":"function","name":lookup,"parameters":parameters,
                "description":"Look up a test key","strict":false,"defer_loading":true}]
        })
    );
    assert_eq!(
        input[3],
        json!({
            "type":"function_call","call_id":"call_lookup","name":lookup,"arguments":"{\"key\":\"demo\"}"
        })
    );
    assert_eq!(
        input[4],
        json!({
            "type":"function_call_output","call_id":"call_lookup","output":"Found the key"
        })
    );

    let mut repeated = request.clone();
    repeated["messages"].as_array_mut().unwrap().extend([
        json!({"role":"assistant","content":[{"type":"tool_use","id":"call_again","name":"ToolSearch","input":{"query":"lookup"}}]}),
        json!({"role":"user","content":[{"type":"tool_result","tool_use_id":"call_again","content":[
            {"type":"tool_reference","tool_name":lookup}
        ]}]}),
    ]);
    let translated = messages_to_responses_request(repeated.as_object().unwrap()).unwrap();
    assert_eq!(translated["input"][2]["tools"].as_array().unwrap().len(), 1);
    assert_eq!(translated["input"][6]["tools"], json!([]));

    repeated["tools"][2]["defer_loading"] = json!(false);
    let translated = messages_to_responses_request(repeated.as_object().unwrap()).unwrap();
    assert_eq!(translated["tools"][1]["name"], lookup);
    assert_eq!(translated["input"][2]["tools"], json!([]));
    assert_eq!(translated["input"][6]["tools"], json!([]));

    let result = &mut request["messages"][2]["content"][0]["content"];
    result[0]["tool_name"] = json!("mcp__probe__unavailable");
    assert!(matches!(
        messages_to_responses_request(request.as_object().unwrap()),
        Err(MessageError::InvalidRequest(message)) if message.contains("tool_reference")
    ));
    request["messages"].as_array_mut().unwrap().truncate(3);
    request["messages"][2]["content"][0]["content"] = json!("No matching deferred tools found");
    request["messages"].as_array_mut().unwrap().extend([
        json!({"role":"assistant","content":[{"type":"tool_use","id":"call_again","name":"ToolSearch","input":{"query":"lookup"}}]}),
        json!({"role":"user","content":[{"type":"tool_result","tool_use_id":"call_again","content":[
            {"type":"tool_reference","tool_name":lookup}
        ]}]}),
    ]);
    let translated = messages_to_responses_request(request.as_object().unwrap()).unwrap();
    assert_eq!(translated["input"][2]["tools"], json!([]));
    assert_eq!(translated["input"][4]["tools"][0]["name"], lookup);
}

#[test]
fn ordinary_function_named_tool_search_can_still_be_forced() {
    let request = json!({
        "model":"model-alias","max_tokens":128,"messages":[{"role":"user","content":"Find tool"}],
        "tools":[{"name":"ToolSearch","input_schema":{"type":"object","properties":{"query":{"type":"string"}}}}],
        "tool_choice":{"type":"tool","name":"ToolSearch"}
    });
    let translated = messages_to_responses_request(request.as_object().unwrap()).unwrap();
    assert_eq!(translated["tools"][0]["type"], "function");
    assert_eq!(
        translated["tool_choice"],
        json!({"type":"function","name":"ToolSearch"})
    );
}

#[test]
fn mapped_messages_replay_reasoning_and_parallel_tool_results() {
    let mut request = json!({"model":"model-alias","max_tokens":128,"messages":[{"role":"user","content":"Inspect both files"}]});
    let reasoning =
        json!({"type":"reasoning","id":"rs_parent","summary":[],"encrypted_content":"gAAAAopaque"});
    let reply = ResponsesToMessagesStream::new(request.as_object().unwrap())
        .complete_json(&json!({
            "id":"resp_parent","status":"completed",
            "output":[
                reasoning,
                {"type":"function_call","call_id":"call_a","name":"read","arguments":"{\"path\":\"a\"}"},
                {"type":"function_call","call_id":"call_b","name":"read","arguments":"{\"path\":\"b\"}"}
            ]
        }))
        .unwrap();
    request["messages"].as_array_mut().unwrap().extend([
        json!({"role":"assistant","content":reply["content"]}),
        json!({"role":"user","content":[
            {"type":"tool_result","tool_use_id":"call_b","content":"file content","is_error":false},
            {"type":"tool_result","tool_use_id":"call_a","content":"File not found","is_error":true}
        ]}),
    ]);

    let translated = messages_to_responses_request(request.as_object().unwrap()).unwrap();
    let input = translated["input"].as_array().unwrap();
    assert_eq!(input[0]["content"][0]["text"], "Inspect both files");
    assert_eq!(input[1], reasoning);
    assert_eq!(input[2]["call_id"], "call_a");
    assert_eq!(input[3]["call_id"], "call_b");
    assert_eq!(
        input[4],
        json!({"type":"function_call_output","call_id":"call_b","output":"file content"})
    );
    assert_eq!(
        input[5],
        json!({"type":"function_call_output","call_id":"call_a","output":"Tool execution failed.\nFile not found"})
    );
}

#[test]
fn failed_tool_results_keep_content_blocks() {
    let request = json!({
        "model":"model-alias","max_tokens":128,
        "messages":[
            {"role":"assistant","content":[{"type":"tool_use","id":"call_a","name":"inspect","input":{}}]},
            {"role":"user","content":[{"type":"tool_result","tool_use_id":"call_a","is_error":true,"content":[
                {"type":"text","text":"Partial output"},
                {"type":"image","source":{"type":"url","url":"https://example.com/image.png"}}
            ]}]}
        ]
    });
    let translated = messages_to_responses_request(request.as_object().unwrap()).unwrap();
    assert_eq!(
        translated["input"][1]["output"],
        json!([
            {"type":"input_text","text":"Tool execution failed."},
            {"type":"input_text","text":"Partial output"},
            {"type":"input_image","image_url":"https://example.com/image.png"}
        ])
    );
}
