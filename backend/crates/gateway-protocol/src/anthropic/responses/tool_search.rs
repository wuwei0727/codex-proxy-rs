//! 转换 Claude Code 客户端工具搜索的调用和按需返回的工具定义

use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use super::{super::MessageError, content::function_tool};

pub(super) const NAME: &str = "ToolSearch";
pub(super) const PLACEHOLDER: &str = "DeferredToolPlaceholder";
pub(super) const UNSUPPORTED: MessageError = MessageError::InvalidRequest(
    "Client tool search requires a matching ToolSearch call and full definitions for tool_reference entries.",
);

pub(super) fn is_placeholder(tool: &Value) -> bool {
    tool["name"] == PLACEHOLDER
        && tool["type"].is_null()
        && tool["defer_loading"] == true
        && tool["input_schema"].as_object().is_some_and(|schema| {
            schema.len() == 2
                && schema.get("type").is_some_and(|kind| kind == "object")
                && schema
                    .get("properties")
                    .and_then(Value::as_object)
                    .is_some_and(|properties| properties.is_empty())
        })
}

pub(super) fn is_declaration(tool: &Value) -> bool {
    tool["name"] == NAME
        && is_function(tool)
        && tool["defer_loading"] != true
        && tool
            .pointer("/input_schema/properties/query/type")
            .and_then(Value::as_str)
            == Some("string")
}

pub(super) fn declaration(tool: &Value) -> Value {
    let mut declaration = json!({
        "type":"tool_search", "execution":"client", "parameters":tool["input_schema"],
    });
    if let Some(description) = tool.get("description") {
        declaration["description"] = description.clone();
    }
    declaration
}

fn is_function(tool: &Value) -> bool {
    tool["type"].is_null() || tool["type"] == "custom"
}

pub(super) fn is_client_call(item: &Value) -> bool {
    item["type"] == "tool_search_call"
        && item["execution"] == "client"
        && item["call_id"].as_str().is_some_and(|id| !id.is_empty())
        && item["arguments"].is_object()
        && (item["status"].is_null() || item["status"] == "completed")
}

pub(super) fn as_messages_call(item: &Value) -> Value {
    json!({"type":"tool_use","id":item["call_id"],"name":NAME,"input":item["arguments"]})
}

#[derive(Default)]
pub(super) struct ToolSearch<'a> {
    enabled: bool,
    definitions: HashMap<&'a str, &'a Value>,
    loaded: HashSet<&'a str>,
    pending: HashSet<String>,
}

impl<'a> ToolSearch<'a> {
    pub(super) fn new(enabled: bool) -> Self {
        Self {
            enabled,
            ..Self::default()
        }
    }

    pub(super) fn register(&mut self, tool: &'a Value) -> Result<(), MessageError> {
        if self.enabled
            && is_function(tool)
            && tool["input_schema"].is_object()
            && let Some(name) = tool["name"]
                .as_str()
                .filter(|name| !name.is_empty() && !matches!(*name, NAME | PLACEHOLDER))
        {
            if self.definitions.insert(name, tool).is_some() {
                return Err(UNSUPPORTED);
            }
        } else if tool["defer_loading"] == true {
            return Err(UNSUPPORTED);
        }
        Ok(())
    }

    pub(super) fn call(&mut self, block: &Value) -> Result<Option<Value>, MessageError> {
        if !self.enabled || block["name"] != NAME {
            return Ok(None);
        }
        let id = block["id"]
            .as_str()
            .filter(|id| !id.is_empty() && block["input"].is_object())
            .ok_or(UNSUPPORTED)?;
        if !self.pending.insert(id.to_owned()) {
            return Err(UNSUPPORTED);
        }
        Ok(Some(json!({
            "type":"tool_search_call","execution":"client","call_id":id,
            "status":"completed","arguments":block["input"],
        })))
    }

    pub(super) fn output(&mut self, block: &Value) -> Result<Option<Value>, MessageError> {
        let Some(id) = block["tool_use_id"]
            .as_str()
            .filter(|id| self.pending.remove(*id))
        else {
            return Ok(None);
        };
        let mut tools = Vec::new();
        if block["is_error"] != true {
            for reference in block["content"].as_array().into_iter().flatten() {
                if reference["type"] != "tool_reference" {
                    continue;
                }
                let (name, definition) = reference["tool_name"]
                    .as_str()
                    .and_then(|name| self.definitions.get_key_value(name))
                    .ok_or(UNSUPPORTED)?;
                // 已加载的工具在后续轮次仍可调用，每份定义只在首次加载时展开
                if definition["defer_loading"] == true && self.loaded.insert(name) {
                    let mut tool = function_tool(definition);
                    tool["defer_loading"] = json!(true);
                    tools.push(tool);
                }
            }
        }
        // Responses 客户端搜索用空列表表示未找到工具，失败结果不能加载任何定义
        Ok(Some(json!({
            "type":"tool_search_output","execution":"client","call_id":id,
            "status":"completed","tools":tools,
        })))
    }
}
