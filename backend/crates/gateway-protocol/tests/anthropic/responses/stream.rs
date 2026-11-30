//! 验证 Responses 转 Messages 的工具参数一致性与完整 JSON 投影

use gateway_protocol::anthropic::{MessageError, ResponsesToMessagesStream};
use serde_json::json;

#[test]
fn completed_tool_arguments_must_agree_with_streamed_arguments() {
    let request = json!({"model": "model-alias"});
    let mut stream = ResponsesToMessagesStream::new(request.as_object().unwrap());
    stream
        .push(&json!({
            "type":"response.output_item.added",
            "output_index":0,
            "item":{"type":"function_call","call_id":"call_1","name":"lookup","arguments":""}
        }))
        .unwrap();
    stream
        .push(&json!({
            "type":"response.function_call_arguments.delta",
            "output_index":0,
            "delta":"{\"query\":\"old\"}"
        }))
        .unwrap();
    let error = stream
        .push(&json!({
            "type":"response.output_item.done",
            "output_index":0,
            "item":{"type":"function_call","call_id":"call_1","name":"lookup","arguments":"{\"query\":\"new\"}"}
        }))
        .unwrap_err();
    assert!(matches!(error, MessageError::InvalidEvent(_)));
    assert!(matches!(
        stream.finish(),
        Err(MessageError::IncompleteStream)
    ));
}

#[test]
fn complete_responses_json_keeps_messages_alias_and_usage() {
    let request = json!({"model":"model-alias"});
    let mut stream = ResponsesToMessagesStream::new(request.as_object().unwrap());
    let message = stream
        .complete_json(&json!({
            "id":"resp_1","model":"model-target","status":"completed",
            "output":[{"type":"message","content":[{"type":"output_text","text":"hello"}]}],
            "usage":{"input_tokens":9,"input_tokens_details":{"cached_tokens":3},"output_tokens":1}
        }))
        .unwrap();
    assert_eq!(message["model"], "model-alias");
    assert_eq!(message["content"], json!([{"type":"text","text":"hello"}]));
    assert_eq!(message["stop_reason"], "end_turn");
    assert_eq!(message["usage"]["input_tokens"], 6);
    assert_eq!(message["usage"]["cache_read_input_tokens"], 3);
    stream.finish().unwrap();
}
