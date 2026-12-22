//! 以完整出站请求和已完成助手消息的摘要验证 Messages 增量续接

use gateway_protocol::anthropic::messages_continuation_input;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::transport::protocol::websocket::X_CODEX_WS_STREAM_REQUEST_START_MS_CLIENT_METADATA_KEY;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct MessagesContinuation {
    settings: [u8; 32],
    prefix: [u8; 32],
    input_len: usize,
}

impl MessagesContinuation {
    pub(super) fn capture(
        body: &Map<String, Value>,
        previous: Option<&Self>,
    ) -> Option<(Self, Option<usize>)> {
        if body
            .get("type")
            .is_some_and(|kind| kind != "response.create")
            || body.contains_key("previous_response_id")
            || body.get("generate").and_then(Value::as_bool) == Some(false)
        {
            return None;
        }
        let input = body.get("input")?.as_array()?;
        let settings = settings_hash(body)?;
        let previous = previous.filter(|previous| {
            previous.settings == settings
                && input.get(previous.input_len).is_some_and(|item| {
                    matches!(
                        item["type"].as_str(),
                        Some("function_call_output" | "tool_search_output")
                    ) || (item["type"] == "message" && item["role"] == "user")
                })
        });
        let mut prefix = [0; 32];
        let mut matched = None;
        for (index, item) in input.iter().enumerate() {
            prefix = push_item(prefix, item)?;
            if previous.is_some_and(|previous| {
                previous.input_len == index + 1 && previous.prefix == prefix
            }) {
                matched = Some(index + 1);
            }
        }
        Some((
            Self {
                settings,
                prefix,
                input_len: input.len(),
            },
            matched,
        ))
    }

    pub(super) fn complete(
        mut self,
        response: &Value,
        streamed_output: Option<&[Value]>,
    ) -> Option<Self> {
        for item in messages_continuation_input(response, streamed_output)? {
            self.prefix = push_item(self.prefix, &item)?;
            self.input_len += 1;
        }
        Some(self)
    }
}

// 终态可能只携带 ID 和用量，只在当前响应期间暂存已完成的输出条目
pub(super) struct StreamedMessagesOutput {
    items: Option<Vec<Option<Value>>>,
    indexed: Option<bool>,
    unindexed_added: usize,
    unindexed_pending: bool,
    bytes: usize,
}

impl StreamedMessagesOutput {
    pub(super) fn new() -> Self {
        Self {
            items: Some(Vec::new()),
            indexed: None,
            unindexed_added: 0,
            unindexed_pending: false,
            bytes: 0,
        }
    }

    pub(super) fn observe(&mut self, event_type: &str, event: &Value, frame_bytes: usize) {
        const MAX_ITEMS: usize = 256;
        const MAX_BYTES: usize = 256 * 1024;
        if !event_type.starts_with("response.output_")
            && !event_type.starts_with("response.content_part.")
            && !event_type.starts_with("response.reasoning_")
            && !event_type.starts_with("response.function_call_arguments.")
            && !event_type.starts_with("response.refusal.")
            && !event_type.starts_with("response.custom_tool_call_input.")
            && !event_type.starts_with("response.web_search_call.")
        {
            return;
        }
        let Some(items) = &mut self.items else {
            return;
        };
        let output_index = event.get("output_index");
        let indexed = output_index.is_some();
        if self
            .indexed
            .replace(indexed)
            .is_some_and(|previous| previous != indexed)
        {
            self.items = None;
            return;
        }
        let done = event_type == "response.output_item.done";
        let index = if let Some(value) = output_index {
            value.as_u64().and_then(|index| usize::try_from(index).ok())
        } else if done {
            self.unindexed_added = self.unindexed_added.saturating_sub(1);
            self.unindexed_pending = false;
            Some(items.len())
        } else {
            self.unindexed_pending = true;
            if event_type == "response.output_item.added" {
                self.unindexed_added += 1;
                if self.unindexed_added > MAX_ITEMS {
                    self.items = None;
                }
            }
            return;
        };
        let Some(index) = index.filter(|index| *index < MAX_ITEMS) else {
            self.items = None;
            return;
        };
        if items.get(index).is_some_and(Option::is_some) {
            self.items = None;
            return;
        }
        if items.len() <= index {
            items.resize_with(index + 1, || None);
        }
        if done {
            self.bytes = self.bytes.saturating_add(frame_bytes);
            if self.bytes > MAX_BYTES || !event["item"].is_object() {
                self.items = None;
            } else {
                items[index] = Some(event["item"].clone());
            }
        }
    }

    pub(super) fn finish(self) -> Option<Vec<Value>> {
        if self.unindexed_added != 0 || self.unindexed_pending {
            return None;
        }
        self.items?.into_iter().collect()
    }
}

fn push_item(prefix: [u8; 32], item: &Value) -> Option<[u8; 32]> {
    let mut digest = Sha256::new();
    digest.update(prefix);
    digest.update(serde_json::to_vec(item).ok()?);
    Some(digest.finalize().into())
}

fn settings_hash(body: &Map<String, Value>) -> Option<[u8; 32]> {
    let mut digest = Sha256::new();
    for (name, value) in body {
        if name == "input" {
            continue;
        }
        if name == "client_metadata"
            && let Some(metadata) = value.as_object()
        {
            // 仅忽略每次发送时自动更新的时间，其他出站参数变化须重放完整历史
            let fields: Vec<_> = metadata
                .iter()
                .filter(|(name, _)| *name != X_CODEX_WS_STREAM_REQUEST_START_MS_CLIENT_METADATA_KEY)
                .collect();
            digest.update(serde_json::to_vec(&(name, fields)).ok()?);
        } else {
            digest.update(serde_json::to_vec(&(name, value)).ok()?);
        }
    }
    Some(digest.finalize().into())
}
