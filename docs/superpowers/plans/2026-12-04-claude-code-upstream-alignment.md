# Claude Code 到 OpenAI 的完整交付与验收计划

范围是 Claude Code 经 CPR 的 Client Key 模型映射调用 Codex OAuth。目标是把可对齐的出站会话字段补齐，验证工具、续接和恢复，再把验收过的代码随自己的 `main` 和 `latest` 正式上线。系统提示、工具定义、权限和上下文压缩仍由 Claude Code 提供，验收按转换后的协议与实际行为判断。 [当前 Messages 接口](../../api.md#messages-请求)

## 已确认的基线

- 直连基线为官方 Codex CLI `0.173.0` 使用 ChatGPT 登录发往 OpenAI。已验收版本 `1a676b479` 的 CPR 出站样本已对上 `originator`、`version` 和 WebSocket 的 `openai-beta`。使用 Claude Code `2.1.335` 实机验证了普通工具、多轮增量、旧会话恢复和 MCP。官方 Codex CLI 经 CPR 的原生 Responses 请求也已通过实测。 [官方出站请求构造](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/core/src/client.rs#L1367-L1387)
- 该线上样本已有稳定的 `prompt_cache_key`，`session-id`、`thread-id`、`x-codex-window-id` 缺省。官方源码把 `session-id` 用于缓存亲和，当前证据确认字段差异。缓存读取量和首字延迟的影响由本计划的对照实测判断。 [官方缓存路由](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/core/src/client.rs#L789-L821)
- 计划起点的 `origin/main` 为 `39487a5c5`，已验收镜像为 `test-1a676b479d`。正式发布须包含验收分支的续接、隐私规则修复和测试，以及本计划实际落地的修改。

## 实现和处理决策

- [x] **补齐出站会话身份。** 显式映射且成功识别 Claude Code 会话时，HTTP/SSE 与 WebSocket 使用同一标识填充 `prompt_cache_key`、`session-id` 和 `client_metadata.session_id`。标识由 Client Key、Claude 会话和所选 OAuth 账号身份派生。同一本地记录改授权至另一上游用户或工作区时切换标识。已有映射会话会使用新的缓存键。没有有效会话标识时走完整历史路径，显式 `session-id` 及出站隐私规则继续生效。 [Claude 会话识别](../../../backend/crates/gateway-protocol/src/anthropic/session.rs) · [映射会话亲和](../../../backend/crates/providers/openai/src/credential/affinity.rs) · [出站关联字段处理](../../../backend/crates/providers/openai/src/transport/correlation.rs)
- [x] **确认可可靠映射的元数据。** Claude Messages 提供可识别的会话 ID，缺少对应的 Codex 线程、上下文窗口序号和轮次边界。裸映射请求保持 `thread-id`、窗口字段和 `x-codex-turn-state` 缺省。官方轮次状态由上游签发，仅供同一轮次及账号重试使用。CPR 继续使用现有请求关联 ID。 [官方 WebSocket 请求头](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/core/src/client.rs#L1687-L1713) · [官方轮次状态](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/core/src/client.rs#L374-L398)
- [x] **用数据决定首轮建连配置。** WebSocket 握手达到 `800 ms` 预算后，HTTP/SSE 成功完成。后续请求复用后台建成的 WebSocket。对照组各有 1/6 次回退，沿用现有预算。官方以 `generate:false` 帧预热，请求转换未新增预热帧。 [CPR 传输选择](../../../backend/crates/providers/openai/src/transport/client/stream.rs) · [官方预热帧](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/core/src/client.rs#L2559-L2574)
- [x] **保留工具和正文语义。** 合同测试核对工具定义、`tool_choice`、`parallel_tool_calls`、`reasoning` 和工具结果。Claude Code 实测 MCP 预加载直接成功，启用搜索时收到 `400` 后补发完整定义并成功调用同一工具。 [CPR 请求转换](../../../backend/crates/gateway-protocol/src/anthropic/responses/request.rs) · [Claude Code 工具搜索配置](https://code.claude.com/docs/en/mcp#configure-tool-search)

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
| 缓存和首字表现 | 固定账号、模型、推理档位和输入前缀，按相同传输方式配对比较升级前后的会话标识。记录冷启动和预热后的样本数、缓存读取 Token、首字延迟和回退情况 |

本地复用 [Messages 合同测试](../../../backend/crates/providers/openai/tests/provider/contract/messages/mod.rs) 和 [增量续接测试](../../../backend/crates/providers/openai/tests/provider/contract/messages/continuation.rs)。在仓库根目录运行协议、Provider 和 API 回归，以及格式和 Clippy 检查。

```powershell
$env:RUST_MIN_STACK = '16777216'
cargo +1.99.1 fmt --manifest-path backend/Cargo.toml --all --check
cargo +1.99.1 test --manifest-path backend/Cargo.toml -p gateway-protocol -p provider-openai -p gateway-api --test main --locked
cargo +1.99.1 clippy --manifest-path backend/Cargo.toml -p gateway-protocol -p provider-openai -p gateway-api --all-targets --all-features --locked -- -D warnings
```

## 正式发布和上线收尾

- [x] 固定候选源码 `0b81984e5` 与 `test-0b81984e55` 镜像，完成本地回归和公网候选验证。 [候选镜像工作流](https://github.com/wuwei0727/codex-proxy-rs/actions/runs/47179473089)
- [x] 将验收通过的源码 `0b81984e5` 并入自己的 `origin/main`，确认 Docker 工作流发布的 `latest` 对应同一提交。 [正式镜像工作流](https://github.com/wuwei0727/codex-proxy-rs/actions/runs/47182019290)
- [x] 保留上一份通过验收的候选镜像。VPS-01 通过 `cpr update --check` 后切换到正式镜像，内网及公网 `/healthz` 均返回 `204`。 [镜像升级与恢复](../../../deploy/README.md#镜像升级与源码构建)
- [x] 正式镜像通过公网 Claude Code 四步工具调用、连续增量续接、服务重建后的旧会话恢复，以及官方 Codex CLI 生成。
- [x] 在下方记录最终镜像、验收证据与性能对照。线程、窗口与轮次字段的处理依据见实现条目。

**收尾标准**是功能场景通过，正式镜像上线并通过公网复测，缓存对照和有条件的字段处理均有明确结论。后续常规更新从自己的 `latest` 取得这套修复。

## 验收记录

- 本地 2,110 项协议、Provider 和 API 测试通过，Rustfmt 和严格 Clippy 通过。合同测试覆盖换 Key、换会话、换账号、同本地账号换工作区、缺少会话 ID、旧响应 ID 被拒、历史变动、隐私、插件及原生入口。
- VPS-01 候选镜像使用 Claude Code `2.1.335` 验证读文件、缺失文件错误、编辑、新会话重读、MCP 与 `--resume`。链式读文件 `cc-align-97210e81aa` 实际出站先走 HTTP/SSE 全量 3 项，再走 WebSocket 全量 5 项，随后连续 3 次各发 1 项并携带 `previous_response_id`。官方 Codex CLI `0.173.0` 经 CPR 完成实际生成。
- VPS-01 正式版本为 `3.61.0`，源码 `0b81984e556c225eae57de0077a2a6c1caba969b`，`latest` 镜像摘要为 `sha256:772944c70e4ceeabed8b7e71d9d9a1715b2cb6aa1c7bb5b9dee403e2247b9a48`。公网复测 `cc-align-e1586ccd5e` 的五轮全部成功，出站依次发送 HTTP/SSE 全量 3 项、WebSocket 全量 5 项、三次 WebSocket 增量各 1 项。旧会话 `--resume` 的 `cc-align-ad57979069` 走 HTTP/SSE 全量 11 项，随后 `cc-align-c319a54d23` 走新 WebSocket 全量 13 项，两次均恢复正确答案。官方 Codex CLI 公网生成通过。 [正式镜像工作流](https://github.com/wuwei0727/codex-proxy-rs/actions/runs/47182019290)
- 缓存对照 `cc-perf-1a676b-session-pairs` 使用同一 OAuth 账号、模型、推理档位和两组输入前缀。每个版本各 2 次首发和 4 次复用 WebSocket。第一次握手回退 HTTP/SSE 后，候选版在 HTTP 与 WebSocket 发送相同的 `session-id`，WebSocket 正文的会话 ID 与缓存键也一致。

| 指标 | 升级前 `1a676b479` | 候选 `0b81984e5` |
| --- | ---: | ---: |
| 首发首字延迟 | 6,720 / 1,865 ms | 4,218 / 2,240 ms |
| WebSocket 复用的首字延迟中位数 | 1,244 ms | 1,111 ms |
| WebSocket 复用中读取 2,432 个缓存 Token 的次数 | 1/4 | 4/4 |
| 回退 HTTP/SSE 次数 | 1/6 | 1/6 |

这组样本中复用 WebSocket 的缓存命中更频繁。样本量不足以估计总体命中率或首字延迟变化。
