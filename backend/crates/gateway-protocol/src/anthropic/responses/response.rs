//! 将 Responses 终态和输出块投影为 Messages

use serde_json::{Value, json};

use super::{
    super::MessageError,
    content,
    request::append_message_items,
    tool_search::{self, ToolSearch},
};

/// 投影客户端能无损回传的助手内容，用于核对后续完整历史的前缀
pub fn messages_continuation_input(
    response: &Value,
    streamed_output: Option<&[Value]>,
) -> Option<Vec<Value>> {
    if response
        .get("status")
        .is_some_and(|status| status != "completed")
        || !response["error"].is_null()
    {
        return None;
    }
    let output = match (response.get("output"), streamed_output) {
        (Some(Value::Array(terminal)), Some(items)) if terminal.is_empty() || terminal == items => {
            items
        }
        (None, Some(items)) => items,
        (Some(Value::Array(terminal)), None) => terminal.as_slice(),
        _ => return None,
    };
    if output.is_empty() || !output.iter().all(is_replayable_item) {
        return None;
    }
    let mut input = Vec::new();
    append_message_items(
        &mut input,
        "assistant",
        output.iter().flat_map(responses_item_to_messages),
        &mut ToolSearch::new(output.iter().any(tool_search::is_client_call)),
    )
    .ok()?;
    (!input.is_empty()).then_some(input)
}

fn is_replayable_item(item: &Value) -> bool {
    match item["type"].as_str() {
        Some("message") => {
            item["role"] == "assistant"
                && item["encrypted_content"].is_null()
                && (item["phase"].is_null()
                    || matches!(item["phase"].as_str(), Some("commentary" | "final_answer")))
                && item["content"].as_array().is_some_and(|parts| {
                    !parts.is_empty()
                        && parts
                            .iter()
                            .all(|part| part["type"] == "output_text" && part["text"].is_string())
                })
        }
        Some("function_call") => {
            item["call_id"].as_str().is_some_and(|id| !id.is_empty())
                && item["name"].as_str().is_some_and(|name| !name.is_empty())
                && item["encrypted_function_args"].is_null()
                && item["encrypted_content"].is_null()
                && item["namespace"].is_null()
                && item["arguments"]
                    .as_str()
                    .and_then(|args| serde_json::from_str::<Value>(args).ok())
                    .is_some_and(|args| args.is_object())
        }
        Some("tool_search_call") => {
            tool_search::is_client_call(item) && item["encrypted_content"].is_null()
        }
        Some("reasoning") => true,
        _ => false,
    }
}

pub(super) fn complete_message(
    response: &Value,
    model: Option<&Value>,
) -> Result<Value, MessageError> {
    if response.get("error").is_some_and(|v| !v.is_null())
        || response.get("status").and_then(Value::as_str) == Some("failed")
    {
        return Ok(
            json!({"type":"error","error":responses_error_to_messages(response.get("error").unwrap_or(&Value::Null))}),
        );
    }
    let output =
        response
            .get("output")
            .and_then(Value::as_array)
            .ok_or(MessageError::InvalidEvent(
                "The Responses output must be an array.",
            ))?;
    let content = output
        .iter()
        .flat_map(responses_item_to_messages)
        .collect::<Vec<_>>();
    let has_tool = content
        .iter()
        .any(|block| block.get("type").and_then(Value::as_str) == Some("tool_use"));
    let stop = responses_stop_reason(response, has_tool);
    Ok(
        json!({"id":response.get("id").and_then(Value::as_str).unwrap_or("msg_responses"),"type":"message","role":"assistant","model":model.or_else(||response.get("model")),"content":content,"stop_reason":stop,"stop_sequence":null,"usage":responses_usage(response.get("usage").unwrap_or(&Value::Null))}),
    )
}

pub(super) fn responses_stop_reason(response: &Value, has_tool: bool) -> &'static str {
    if response.get("status").and_then(Value::as_str) == Some("incomplete") {
        match response
            .pointer("/incomplete_details/reason")
            .and_then(Value::as_str)
        {
            Some("content_filter") => "refusal",
            _ => "max_tokens",
        }
    } else if response.get("end_turn").and_then(Value::as_bool) == Some(false) {
        "pause_turn"
    } else if has_tool {
        "tool_use"
    } else {
        "end_turn"
    }
}

/// 转换上游 Responses 的独立失败事件，包括尚未交付任何内容时的拒绝
#[must_use]
pub fn responses_failure_to_messages(kind: &str, event: &Value) -> Option<Value> {
    if !matches!(kind, "error" | "response.failed") {
        return None;
    }
    let error = event
        .get("error")
        .or_else(|| event.pointer("/response/error"))
        .cloned()
        .unwrap_or_else(|| {
            json!({
                "type":"api_error",
                "message":event["message"].as_str().unwrap_or("The upstream response failed.")
            })
        });
    Some(json!({"type":"error","error":responses_error_to_messages(&error)}))
}

pub(super) fn responses_error_to_messages(error: &Value) -> Value {
    let source = error
        .get("type")
        .or_else(|| error.get("code"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    let kind = match source {
        "invalid_request_error" | "invalid_prompt" => "invalid_request_error",
        "authentication_error" => "authentication_error",
        "permission_error" => "permission_error",
        "not_found_error" => "not_found_error",
        "rate_limit_error" | "rate_limit_exceeded" => "rate_limit_error",
        "overloaded_error" => "overloaded_error",
        _ => "api_error",
    };
    json!({"type":kind,"message":error.get("message").and_then(Value::as_str).unwrap_or("The upstream response failed.")})
}

pub(super) fn responses_item_to_messages(item: &Value) -> Vec<Value> {
    match item.get("type").and_then(Value::as_str).unwrap_or_default() {
        "message" => item
            .get("content")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(content::to_messages_content)
            .collect(),
        "function_call" => vec![
            json!({"type":"tool_use","id":item.get("call_id").or_else(||item.get("id")),"name":item.get("name"),"input":item.get("arguments").and_then(Value::as_str).and_then(|v|serde_json::from_str::<Value>(v).ok()).filter(Value::is_object).unwrap_or_else(||json!({}))}),
        ],
        "custom_tool_call" => vec![
            json!({"type":"tool_use","id":item.get("call_id").or_else(||item.get("id")),"name":item.get("name"),"input":{"input":item.get("input").and_then(Value::as_str).unwrap_or_default()}}),
        ],
        "tool_search_call" if tool_search::is_client_call(item) => {
            vec![tool_search::as_messages_call(item)]
        }
        "reasoning" => vec![
            json!({"type":"thinking","thinking":content::reasoning_text(item),"signature":content::openai_carrier(item)}),
        ],
        _ => Vec::new(),
    }
}

pub(super) fn responses_usage(value: &Value) -> Value {
    let input = value
        .get("input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let cached = value
        .pointer("/input_tokens_details/cached_tokens")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let written = value
        .pointer("/input_tokens_details/cache_write_tokens")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    json!({"input_tokens": input.saturating_sub(cached).saturating_sub(written), "output_tokens": value.get("output_tokens").and_then(Value::as_u64).unwrap_or_default(), "cache_read_input_tokens": cached, "cache_creation_input_tokens": written})
}
