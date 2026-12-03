# Claude Code 到 OpenAI 的完整交付与验收计划

范围是 Claude Code 经 CPR 的 Client Key 模型映射调用 Codex OAuth。目标是把可对齐的出站会话字段补齐，验证工具、续接和恢复，再把验收过的代码随自己的 `main` 和 `latest` 正式上线。系统提示、工具定义、权限和上下文压缩仍由 Claude Code 提供，验收按转换后的协议与实际行为判断。 [当前 Messages 接口](../../api.md#messages-请求)

## 已确认的基线

- 直连基线为官方 Codex CLI `0.173.0` 使用 ChatGPT 登录发往 OpenAI。已验收版本 `1a676b479` 的 CPR 出站样本已对上 `originator`、`version` 和 WebSocket 的 `openai-beta`。使用 Claude Code `2.1.335` 实机验证了普通工具、多轮增量、旧会话恢复和 MCP。官方 Codex CLI 经 CPR 的原生 Responses 请求也已通过实测。 [官方出站请求构造](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/core/src/client.rs#L1367-L1387)
- 该线上样本已有稳定的 `prompt_cache_key`，`session-id`、`thread-id`、`x-codex-window-id` 缺省。官方源码把 `session-id` 用于缓存亲和，当前证据确认字段差异。缓存读取量和首字延迟的影响由本计划的对照实测判断。 [官方缓存路由](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/core/src/client.rs#L789-L821)
- 计划起点的 `origin/main` 为 `39487a5c5`，已验收镜像为 `test-1a676b479d`。正式发布须包含验收分支的续接、隐私规则修复和测试，以及本计划实际落地的修改。

## 实现和处理决策

- [x] **补齐出站会话身份。** 显式映射且成功识别 Claude Code 会话时，HTTP/SSE 与 WebSocket 使用同一标识填充 `prompt_cache_key`、`session-id` 和 `client_metadata.session_id`。标识由 Client Key、Claude 会话和所选 OAuth 账号身份派生。同一本地记录改授权至另一上游用户或工作区时切换标识。已有映射会话会使用新的缓存键。没有有效会话标识时走完整历史路径，显式 `session-id` 及出站隐私规则继续生效。 [Claude 会话识别](../../../backend/crates/gateway-protocol/src/anthropic/session.rs) · [映射会话亲和](../../../backend/crates/providers/openai/src/credential/affinity.rs) · [出站关联字段处理](../../../backend/crates/providers/openai/src/transport/correlation.rs)
- [x] **确认可可靠映射的元数据。** Claude Messages 提供可识别的会话 ID，缺少对应的 Codex 线程、上下文窗口序号和轮次边界。裸映射请求保持 `thread-id`、窗口字段和 `x-codex-turn-state` 缺省。官方轮次状态由上游签发，仅供同一轮次及账号重试使用。CPR 继续使用现有请求关联 ID。 [官方 WebSocket 请求头](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/core/src/client.rs#L1687-L1713) · [官方轮次状态](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/core/src/client.rs#L374-L398)
- [ ] **用数据决定首轮建连配置。** 验证 WebSocket 握手超过预算时 HTTP/SSE 可成功，具备连接池会话时后台建连完成后可继续走 WebSocket。查看首字延迟和回退比例。只有冷启动表现需要优化时才用现有 `openai_websocket_pool.fast_path_budget_ms` 做对照，依据结果选用预算。官方 `generate:false` 预热作为对照行为记录。 [CPR 传输选择](../../../backend/crates/providers/openai/src/transport/client/stream.rs) · [官方预热帧](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/core/src/client.rs#L2559-L2574)
- [ ] **保留工具和正文语义。** 相同模型、推理档位和测试输入下，核对工具定义、`tool_choice`、`parallel_tool_calls`、`reasoning` 和工具结果的转换。MCP 同时验收 `ENABLE_TOOL_SEARCH=false` 的首次发送完整定义路线，以及开启搜索后 Claude Code 补发定义的回退路线。 [CPR 请求转换](../../../backend/crates/gateway-protocol/src/anthropic/responses/request.rs) · [Claude Code 工具搜索配置](https://code.claude.com/docs/en/mcp#configure-tool-search)

## 一次完整验收的场景

每项记录所用版本、场景、实际结果和证据。真实上游验证使用现有 Key 模型映射的测试会话，记录脱敏的请求摘要、传输、输入项数和请求关联 ID。

| 场景 | 通过标准 |
| --- | --- |
| 基本映射和普通对话 | Claude Code 经显式 Key 映射命中目标模型，出站为 Codex Responses，流式输出正常完成 |
| 普通工具和失败结果 | 在临时目录完成读文件、修改测试文件和重新读取。读取缺失文件时，失败结果关联到正确的工具调用 |
| 工具配置和 MCP | 显式工具选择和并行限制被保留。MCP 预加载直接成功，延迟搜索回退后工具执行成功 |
| 会话身份一致性 | 核对 HTTP/SSE 与 WebSocket 的 `session-id` 和正文关联字段。同 Key、会话和账号重连身份稳定，换 Key、换会话或换账号时隔离。没有有效会话 ID 时完整请求仍能成功 |
| 连续工具回合和用户多轮 | 复用同一上游 WebSocket 时，至少观察到连续两个可续接回合携带 `previous_response_id`，只发送当轮新增输入且正常完成 |
| 回退、断线和恢复 | 冷握手预算超时走 HTTP/SSE 并成功。更换上游连接后用 Claude Code `--resume` 恢复前文，出站回放完整历史。旧响应 ID 被明确拒绝时，现有一次完整重发路径通过 |
| 历史变动、隐私和插件 | 历史前缀或请求选项变化时完整回放。仅改写轮次元数据且请求选项稳定时仍可续接。改写历史或续接 ID 的规则、应用出站插件时走现有完整回放路径 |
| 上游失败和截断 | 用合同测试复现上游拒绝及流式响应截断，客户端收到对应错误，已交付内容保持单次 |
| 原生客户端和入口回归 | 未启用 Claude Code 映射的请求按现有路由和权限处理。运行原生 Responses HTTP/SSE 与 WebSocket 合同回归，使用官方 Codex CLI 经 CPR 完成实际生成请求 |
| 缓存和首字表现 | 固定账号、模型、推理档位、输入前缀和传输方式，仅切换出站会话标识做成对对照。记录冷启动和预热后的样本数、缓存读取 Token、首字延迟和回退情况，按实测注明收益、无明确差异或数据不足 |

本地复用 [Messages 合同测试](../../../backend/crates/providers/openai/tests/provider/contract/messages/mod.rs) 和 [增量续接测试](../../../backend/crates/providers/openai/tests/provider/contract/messages/continuation.rs)。在仓库根目录运行协议、Provider 和 API 回归，以及格式和 Clippy 检查。

```powershell
$env:RUST_MIN_STACK = '16777216'
cargo +1.99.1 fmt --manifest-path backend/Cargo.toml --all --check
cargo +1.99.1 test --manifest-path backend/Cargo.toml -p gateway-protocol -p provider-openai -p gateway-api --test main --locked
cargo +1.99.1 clippy --manifest-path backend/Cargo.toml -p gateway-protocol -p provider-openai -p gateway-api --all-targets --all-features --locked -- -D warnings
```

## 正式发布和上线收尾

- [ ] 固定候选源码提交和镜像版本，跑完上述验收场景。发现影响验收的缺陷，在本轮修复后复测相关场景和原生回归。
- [ ] 将通过验收的提交并入自己的 `origin/main`，等待 Docker 工作流发布 `latest`，核对正式镜像指向包含这些修复的源码提交。 [镜像构建工作流](../../../.github/workflows/docker.yml)
- [ ] 按现有部署流程记录上一个验收通过的镜像，执行 `cpr update --check`，再切换到已核对的正式镜像。核对运行镜像和源码版本，确认 `/healthz` 返回 `204`。 [镜像升级与恢复](../../../deploy/README.md#镜像升级与源码构建)
- [ ] 用正式镜像从公网重跑 Claude Code 工具回合、增量续接、旧会话恢复和官方 Codex CLI 生成。若发现发布造成的回归，按部署流程恢复上一个验收通过的镜像，修复后再走受影响场景。
- [ ] 汇总一份验收结果，包含最终源码和镜像版本、实际通过的场景、缓存和延迟实测、线程与轮次状态的处理结论，以及 `latest` 的部署结果。

**收尾标准**是功能场景通过，正式镜像上线并通过公网复测，缓存对照和有条件的字段处理均有明确结论。后续常规更新从自己的 `latest` 取得这套修复。
