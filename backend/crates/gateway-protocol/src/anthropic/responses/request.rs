//! 将 Messages 请求、工具历史和推理设置投影为 Responses

use serde_json::{Map, Value, json};

use super::{
    super::{MessageError, messages_request_effort, validate_request},
    content,
};

const TOOL_SEARCH_UNSUPPORTED: MessageError = MessageError::InvalidRequest(
    "This route does not support Anthropic tool search (defer_loading or tool_reference). Retry with all tools loaded upfront.",
);
const DEFERRED_TOOL_PLACEHOLDER: &str = "DeferredToolPlaceholder";

pub fn messages_to_responses_request(
    request: &Map<String, Value>,
) -> Result<Map<String, Value>, MessageError> {
    validate_request(request)?;
    let tools = request.get("tools").and_then(Value::as_array);
    let choice = request.get("tool_choice");
    // Claude Code 也会为没有搜索工具的请求附带占位声明
    // 有 ToolSearch 时客户端仍须重发完整定义，因为 MCP 工具的 schema 可能尚未发送
    let omit_placeholder = choice.is_none_or(|choice| {
        choice["type"] != "tool" || choice["name"] != DEFERRED_TOOL_PLACEHOLDER
    }) && tools
        .is_some_and(|tools| tools.iter().all(|tool| tool["name"] != "ToolSearch"));
    let tool_definitions = tools
        .into_iter()
        .flatten()
        .filter(|tool| !omit_placeholder || !is_deferred_tool_placeholder(tool));
    for tool in tool_definitions.clone() {
        let kind = tool["type"].as_str().unwrap_or_default();
        if tool["defer_loading"] == true || kind.starts_with("tool_search_tool_") {
            return Err(TOOL_SEARCH_UNSUPPORTED);
        }
        if kind.starts_with("web_search_") && !tool["max_uses"].is_null() {
            return Err(MessageError::InvalidRequest(
                "The Responses upstream cannot enforce the web search usage limit.",
            ));
        }
    }
    let mut result = Map::new();
    copy_fields(
        request,
        &mut result,
        &["model", "stream", "temperature", "top_p"],
    );
    // speed 与服务档位不是同一概念，按 CPA 映射显式 fast，其余使用目标协议的档位
    if request.get("speed").and_then(Value::as_str) == Some("fast") {
        result.insert("service_tier".into(), json!("priority"));
    } else if let Some(tier) = request.get("service_tier").and_then(Value::as_str) {
        match tier {
            "auto" => {
                result.insert("service_tier".into(), json!("auto"));
            }
            "standard_only" => {
                result.insert("service_tier".into(), json!("default"));
            }
            _ => {}
        }
    }
    if let Some(max_tokens) = request.get("max_tokens") {
        result.insert("max_output_tokens".into(), max_tokens.clone());
    }
    let mut input = Vec::new();
    let system = content::blocks(request.get("system"))
        .iter()
        .filter_map(|block| content::to_responses_content(block, false))
        .collect::<Vec<_>>();
    if !system.is_empty() {
        input.push(json!({"type":"message","role":"developer","content":system}));
    }
    for message in request
        .get("messages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let role = message
            .get("role")
            .and_then(Value::as_str)
            .unwrap_or("user");
        append_message_items(&mut input, role, content::blocks(message.get("content")))?;
    }
    result.insert("input".into(), Value::Array(input));
    let has_tools = tool_definitions.clone().next().is_some();
    if tools.is_some() {
        result.insert(
            "tools".into(),
            Value::Array(messages_tools(tool_definitions)),
        );
    }
    if choice.is_some() || has_tools {
        let kind = choice
            .and_then(|choice| choice.get("type"))
            .and_then(Value::as_str)
            .unwrap_or("auto");
        let translated_choice = match kind {
            "any" => json!("required"),
            "none" => json!("none"),
            "tool" => {
                json!({"type":"function","name":choice.and_then(|choice| choice.get("name"))})
            }
            _ => json!("auto"),
        };
        result.insert("tool_choice".into(), translated_choice);
        let parallel = choice
            .and_then(|choice| choice.get("disable_parallel_tool_use"))
            .and_then(Value::as_bool)
            != Some(true);
        result.insert("parallel_tool_calls".into(), json!(parallel));
    }
    result.insert("reasoning".into(), to_responses(request));
    result.insert("include".into(), json!(["reasoning.encrypted_content"]));
    if let Some(format) = request.get("output_config").and_then(|v| v.get("format")) {
        let mut format = format.clone();
        if format.get("type").and_then(Value::as_str) == Some("json_schema") {
            format["name"] = json!("response");
        }
        result.insert("text".into(), json!({"format":format}));
    }
    Ok(result)
}

fn is_deferred_tool_placeholder(tool: &Value) -> bool {
    tool["name"] == DEFERRED_TOOL_PLACEHOLDER
        && tool["type"].is_null()
        && tool["defer_loading"] == true
        && tool["input_schema"].as_object().is_some_and(|schema| {
            schema.len() == 2
                && schema.get("type").is_some_and(|kind| kind == "object")
                && schema
                    .get("properties")
                    .and_then(Value::as_object)
                    .is_some_and(Map::is_empty)
        })
}

fn copy_fields(source: &Map<String, Value>, target: &mut Map<String, Value>, fields: &[&str]) {
    for field in fields {
        if let Some(value) = source.get(*field) {
            target.insert((*field).into(), value.clone());
        }
    }
}

pub(super) fn append_message_items(
    input: &mut Vec<Value>,
    role: &str,
    blocks: impl IntoIterator<Item = Value>,
) -> Result<(), MessageError> {
    let mut parts = Vec::new();
    for block in blocks {
        match block["type"].as_str().unwrap_or_default() {
            "tool_use" => {
                flush_responses(input, role, &mut parts);
                input.push(json!({"type":"function_call","call_id":block.get("id"),"name":block.get("name"),"arguments":block.get("input").cloned().unwrap_or_else(||json!({})).to_string()}));
            }
            "tool_result" => {
                flush_responses(input, role, &mut parts);
                let output = tool_output_to_responses(&block)?;
                input.push(json!({"type":"function_call_output","call_id":block.get("tool_use_id"),"output":output}));
            }
            "tool_reference" | "tool_search_tool_result" => return Err(TOOL_SEARCH_UNSUPPORTED),
            "server_tool_use"
                if block["name"]
                    .as_str()
                    .is_some_and(|name| name.starts_with("tool_search_tool_")) =>
            {
                return Err(TOOL_SEARCH_UNSUPPORTED);
            }
            "thinking" | "redacted_thinking" => {
                flush_responses(input, role, &mut parts);
                if let Some(item) = content::restore_openai(&block) {
                    input.push(item);
                }
            }
            _ => {
                if let Some(part) = content::to_responses_content(&block, role == "assistant") {
                    parts.push(part);
                }
            }
        }
    }
    flush_responses(input, role, &mut parts);
    Ok(())
}

fn flush_responses(input: &mut Vec<Value>, role: &str, parts: &mut Vec<Value>) {
    if !parts.is_empty() {
        input.push(json!({"type":"message","role":role,"content":std::mem::take(parts)}));
    }
}

fn tool_output_to_responses(block: &Value) -> Result<Value, MessageError> {
    let failed = block["is_error"] == true;
    let content = block.get("content");
    // Responses 的工具结果没有 is_error 字段，把失败标记和原始结果一起交给模型
    const TOOL_FAILURE: &str = "Tool execution failed.";
    if let Some(Value::Array(blocks)) = content {
        let mut output = Vec::new();
        if failed {
            output.push(json!({"type":"input_text","text":TOOL_FAILURE}));
        }
        for block in blocks {
            if block["type"] == "tool_reference" {
                return Err(TOOL_SEARCH_UNSUPPORTED);
            }
            output.extend(content::to_responses_content(block, false));
        }
        return Ok(Value::Array(output));
    }
    let text = match content {
        Some(Value::String(text)) => text.clone(),
        Some(value) => value.to_string(),
        None => String::new(),
    };
    Ok(Value::String(if !failed {
        text
    } else if text.is_empty() {
        TOOL_FAILURE.to_owned()
    } else {
        format!("{TOOL_FAILURE}\n{text}")
    }))
}

fn to_responses(request: &Map<String, Value>) -> Value {
    let configured = messages_request_effort(request).map(str::to_ascii_lowercase);
    let thinking = request.get("thinking");
    let effort = match thinking
        .and_then(|value| value.get("type"))
        .and_then(Value::as_str)
    {
        Some("disabled") => "none".to_owned(),
        Some("enabled") => {
            let budget = thinking
                .and_then(|value| value.get("budget_tokens"))
                .and_then(Value::as_i64);
            match budget {
                Some(-1) => "auto",
                Some(0) => "none",
                Some(1..=512) => "minimal",
                Some(513..=1024) => "low",
                Some(1025..=8192) => "medium",
                Some(8193..=24576) => "high",
                Some(24577..) => "xhigh",
                _ => "medium",
            }
            .to_owned()
        }
        Some("adaptive" | "auto") => configured.unwrap_or_else(|| "xhigh".to_owned()),
        _ => configured.unwrap_or_else(|| "medium".to_owned()),
    };
    json!({"effort":effort})
}

fn messages_tools<'a>(tools: impl Iterator<Item = &'a Value>) -> Vec<Value> {
    tools.map(|tool| {
        let kind = tool.get("type").and_then(Value::as_str).unwrap_or_default();
        if kind.starts_with("web_search_") {
            let mut search = json!({"type":"web_search"});
            for field in ["allowed_domains", "blocked_domains"] {
                if let Some(v) = tool.get(field) { search["filters"][field] = v.clone(); }
            }
            if let Some(v) = tool.get("user_location") { search["user_location"] = v.clone(); }
            return search;
        }
        let mut result = json!({"type":"function","name":tool.get("name").and_then(Value::as_str).unwrap_or_default(),"parameters":tool.get("input_schema").cloned().unwrap_or_else(||json!({"type":"object","properties":{}}))});
        if let Some(description) = tool.get("description") {
            result["description"] = description.clone();
        }
        // Messages 工具默认允许可选参数，Responses 默认的严格模式会改变 schema
        result["strict"] = json!(tool.get("strict").and_then(Value::as_bool).unwrap_or(false));
        result
    }).collect()
}
