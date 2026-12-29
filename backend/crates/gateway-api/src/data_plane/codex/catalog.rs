//! Codex 模型目录的原生对象保留、通用画像投影与客户端权限裁剪

use crate::data_plane::{
    error::{catalog_unavailable_response, ingress_error_response},
    service::DataPlaneService,
};
use axum::{
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use base64::Engine as _;
use gateway_core::{
    engine::execution::AuthenticatedClient,
    operation::Feature,
    routing::{PublicModelDescriptor, PublicModelProfile},
};
use gateway_protocol::request::Daybreak;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

const CODEX_BASE_INSTRUCTIONS: &str = "You are Codex, a coding agent. Follow the user's instructions and use the available tools to complete software engineering tasks. Inspect relevant files before editing, preserve unrelated changes, and verify the result.";

pub(crate) async fn model_catalog(
    service: &DataPlaneService,
    client: &AuthenticatedClient,
    version: &str,
) -> Response {
    if !valid_version(version) {
        return ingress_error_response(
            StatusCode::BAD_REQUEST,
            "Invalid client_version.",
            "invalid_request_error",
            "invalid_client_version",
        );
    }
    let (body, etag) = match projected_catalog(service, client, version).await {
        Ok(catalog) => catalog,
        Err(reason) => return catalog_unavailable_response(reason),
    };
    (
        [
            ("content-type", "application/json"),
            ("cache-control", "private, no-store"),
            ("etag", etag.as_str()),
        ],
        body,
    )
        .into_response()
}

// 使用本轮已鉴权的快照，不能把握手时的权限或上游单账号版本复用到下一轮
pub(crate) async fn response_catalog_etag(
    service: &DataPlaneService,
    client: &AuthenticatedClient,
    headers: &HeaderMap,
) -> Option<String> {
    let version = super::super::auth::identify_codex_client(headers)
        .and_then(|client| client.version().map(ToString::to_string))
        .or_else(|| {
            let ua = headers.get("user-agent")?.to_str().ok()?;
            let version = ua
                .strip_prefix("T3 Code/")?
                .split_ascii_whitespace()
                .next()?;
            valid_version(version).then(|| version.to_owned())
        })?;
    // 目录读取只用于提示客户端刷新，存储异常时不能阻塞生成
    tokio::time::timeout(
        std::time::Duration::from_millis(200),
        projected_catalog(service, client, &version),
    )
    .await
    .ok()?
    .ok()
    .map(|(_, etag)| etag)
}

fn valid_version(version: &str) -> bool {
    !version.is_empty()
        && version.len() <= 64
        && version
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b".-+".contains(&byte))
}

async fn projected_catalog(
    service: &DataPlaneService,
    client: &AuthenticatedClient,
    version: &str,
) -> Result<(Vec<u8>, String), &'static str> {
    let context = crate::middleware::current();
    let catalog = service
        .execution()
        .client_model_catalog(
            client,
            gateway_protocol::openai::OPENAI_PROTOCOL,
            version,
            context.as_ref().and_then(|ctx| ctx.extensions.peer_route()),
        )
        .await
        .map_err(|_| "无法读取 Codex 模型目录")?;
    let mut models = catalog
        .iter()
        .enumerate()
        .map(|(index, entry)| match entry {
            PublicModelDescriptor::Adapted(profile) => Ok(adapted_codex_model_json(profile, index)),
            PublicModelDescriptor::Native {
                model,
                payload,
                features,
            } => {
                if payload.protocol() != "codex" {
                    return Err("原生模型目录协议与 Codex 不匹配");
                }
                let mut value: Value = serde_json::from_slice(payload.body())
                    .map_err(|_| "Codex 模型目录条目不是有效 JSON")?;
                let object = value
                    .as_object_mut()
                    .ok_or("Codex 模型目录条目不是 JSON 对象")?;
                project_daybreak(object, features);
                // 别名只改变请求标识，能力、提示词、顺序等仍由上游目录决定
                object.insert("slug".to_owned(), Value::String(model.as_str().to_owned()));
                Ok(value)
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    if !client.policy().account_scope().permissions().subagents {
        for model in &mut models {
            model["multi_agent_version"] = json!("disabled");
        }
    }
    // 仅对客户端实际可见的目录取摘要，弱校验器在压缩前后保持一致
    #[derive(serde::Serialize)]
    struct Catalog {
        models: Vec<Value>,
    }
    let body = serde_json::to_vec(&Catalog { models }).map_err(|_| "Codex 模型目录序列化失败")?;
    let hash = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(&body));
    Ok((body, format!(r#"W/"{hash}""#)))
}

// 首选对象也可能来自被适配器接管的账号，只替换已知档位，保留标准档和未知字段
fn project_daybreak(model: &mut Map<String, Value>, features: &BTreeSet<Feature>) {
    let mut visible = features
        .iter()
        .filter_map(|feature| match feature {
            Feature::Daybreak(tier) => Some(*tier),
            _ => None,
        })
        .collect::<Vec<_>>();
    let available = !visible.is_empty();
    if !available
        && !model
            .get("available_access_programs")
            .is_some_and(|programs| programs["cyber"].is_array())
    {
        return;
    }
    let programs = model
        .entry("available_access_programs")
        .or_insert_with(|| json!({}));
    if !programs.is_object() {
        *programs = json!({});
    }
    let cyber = &mut programs["cyber"];
    // 保留首选来源的顺序和未知项目，只裁剪或补入已识别的档位
    if let Some(values) = cyber.as_array_mut() {
        values.retain(|value| {
            value
                .as_str()
                .and_then(Daybreak::parse)
                .is_none_or(|tier| visible.contains(&tier))
        });
        visible.retain(|tier| !values.iter().any(|value| value == tier.as_str()));
        values.extend(visible.into_iter().map(|tier| Value::from(tier.as_str())));
    } else {
        *cyber = Value::Array(
            visible
                .into_iter()
                .map(|tier| Value::from(tier.as_str()))
                .collect(),
        );
    }
    if available {
        programs["daybreak_availability"] = json!("available");
    } else if programs["daybreak_availability"] == "available"
        && let Some(programs) = programs.as_object_mut()
    {
        programs.remove("daybreak_availability");
    }
}

fn adapted_codex_model_json(profile: &PublicModelProfile, index: usize) -> Value {
    let id = profile.model().as_str();
    let presentation = profile.presentation();
    let reasoning_levels = presentation
        .supported_reasoning_efforts()
        .iter()
        .map(|effort| {
            json!({
                "effort": effort,
                "description": reasoning_effort_description(effort),
            })
        })
        .collect::<Vec<_>>();
    let reasoning_summary = presentation.reasoning_summary();
    let context_window = presentation.context_window_tokens();
    let max_context_window = presentation.max_context_window_tokens();
    let input_modalities = if presentation.image_input() {
        vec!["text", "image"]
    } else {
        vec!["text"]
    };
    let additional_speed_tiers = presentation
        .service_tiers()
        .iter()
        .filter_map(|tier| tier.speed_tier())
        .collect::<Vec<_>>();
    let service_tiers = presentation
        .service_tiers()
        .iter()
        .map(|tier| {
            json!({
                "id": tier.id(),
                "name": tier.name(),
                "description": tier.description(),
            })
        })
        .collect::<Vec<_>>();

    json!({
        "slug": id,
        "display_name": presentation.display_name().unwrap_or(id),
        "description": presentation.description(),
        "default_reasoning_level": presentation.default_reasoning_effort(),
        "supported_reasoning_levels": reasoning_levels,
        "shell_type": "shell_command",
        "visibility": if presentation.hidden() { "hide" } else { "list" },
        "supported_in_api": true,
        "priority": index.saturating_add(1),
        "additional_speed_tiers": additional_speed_tiers,
        "service_tiers": service_tiers,
        "availability_nux": Value::Null,
        "upgrade": Value::Null,
        "base_instructions": CODEX_BASE_INSTRUCTIONS,
        "model_messages": Value::Null,
        "include_skills_usage_instructions": false,
        "supports_reasoning_summary_parameter": reasoning_summary,
        "default_reasoning_summary": if reasoning_summary { "auto" } else { "none" },
        "support_verbosity": presentation.verbosity(),
        "default_verbosity": Value::Null,
        "apply_patch_tool_type": presentation.agent_tools().then_some("freeform"),
        "web_search_tool_type": "text",
        "truncation_policy": { "mode": "tokens", "limit": 10_000 },
        "supports_parallel_tool_calls": presentation.parallel_tool_calls(),
        "supports_image_detail_original": presentation.image_detail_original(),
        "context_window": context_window,
        "max_context_window": max_context_window,
        "effective_context_window_percent": 95,
        "experimental_supported_tools": [],
        "input_modalities": input_modalities,
        "supports_search_tool": presentation.search_tool(),
        // 通用画像没有 Responses Lite 支持依据，避免客户端启用未经声明的协议行为
        // 原生目录由 Native 分支保留上游字段，不经过此处
        "use_responses_lite": false,
    })
}

fn reasoning_effort_description(effort: &str) -> &'static str {
    match effort {
        "none" => "No reasoning",
        "minimal" => "Minimal reasoning",
        "low" => "Fast responses with lighter reasoning",
        "medium" => "Balances speed and reasoning depth for everyday tasks",
        "high" => "Greater reasoning depth for complex problems",
        "xhigh" => "Extra high reasoning depth for complex problems",
        "max" => "Maximum reasoning depth for the hardest problems",
        _ => "Provider-supported reasoning level",
    }
}
