//! 验证 Messages 的工具选择限制及历史回放在 Responses 中的语义

use gateway_protocol::anthropic::{
    MessageError, ResponsesToMessagesStream, messages_to_responses_request,
};
use serde_json::json;

#[test]
fn mapped_messages_require_tools_to_be_loaded_upfront() {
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
