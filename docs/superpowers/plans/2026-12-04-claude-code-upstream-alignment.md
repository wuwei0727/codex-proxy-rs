# Claude Code 到 OpenAI 的完整交付与验收计划

范围是 Claude Code 经 CPR 的 Client Key 模型映射调用 Codex OAuth。目标是把可对齐的出站会话字段补齐，验证工具、续接和恢复，再把验收过的代码随自己的 `main` 和 `latest` 正式上线。系统提示、工具定义、权限和上下文压缩仍由 Claude Code 提供，验收按转换后的协议与实际行为判断。 [当前 Messages 接口](../../api.md#messages-请求)

## 已确认的基线

- 官方行为基线为 Codex CLI `0.173.0` 使用 ChatGPT 登录的出站源码。已验收版本 `1a676b479` 的 CPR 出站样本已对上 `originator`、`version` 和 WebSocket 的 `openai-beta`。使用 Claude Code `2.1.335` 实机验证了普通工具、多轮增量、旧会话恢复和 MCP。 [官方出站请求构造](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/core/src/client.rs#L1367-L1387)
- 该线上样本已有稳定的 `prompt_cache_key`，`session-id`、`thread-id`、`x-codex-window-id` 缺省。官方源码把 `session-id` 用于缓存亲和，当前证据确认字段差异。缓存读取量和首字延迟的影响由本计划的对照实测判断。 [官方缓存路由](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/core/src/client.rs#L789-L821)
- 计划起点的 `origin/main` 为 `39487a5c5`，已验收镜像为 `test-1a676b479d`。正式发布须包含验收分支的续接、隐私规则修复和测试，以及本计划实际落地的修改。

## 实现和处理决策

- [x] **补齐出站会话和线程身份。** 显式映射且成功识别 Claude Code 会话时，HTTP/SSE 与 WebSocket 默认共用 `prompt_cache_key`、会话 ID 和线程 ID。出站 `x-client-request-id` 默认随线程 ID。标识由 Client Key、Claude 会话和所选 OAuth 账号身份派生。同一本地记录改授权至另一上游用户或工作区时切换标识。没有有效会话标识时走完整历史路径，显式请求头和出站隐私规则保留优先级。 [Claude 会话识别](../../../backend/crates/gateway-protocol/src/anthropic/session.rs) · [映射会话亲和](../../../backend/crates/providers/openai/src/credential/affinity.rs) · [出站关联字段处理](../../../backend/crates/providers/openai/src/transport/correlation.rs)
- [x] **只填能确认的运行元数据。** Claude Messages 提供可识别的会话 ID，裸映射请求中的窗口、轮次和功能标记保持缺省。官方轮次状态由上游签发，仅供同一轮次及账号重试使用。 [官方 WebSocket 请求头](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/core/src/client.rs#L1687-L1713) · [官方轮次状态](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/core/src/client.rs#L374-L398)
- [x] **用数据决定首轮建连配置。** WebSocket 握手达到 `800 ms` 预算后，HTTP/SSE 成功完成。后续请求复用后台建成的 WebSocket。对照组各有 1/6 次回退，沿用现有预算。官方以 `generate:false` 帧预热，请求转换未新增预热帧。 [CPR 传输选择](../../../backend/crates/providers/openai/src/transport/client/stream.rs) · [官方预热帧](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/core/src/client.rs#L2559-L2574)
- [x] **保留工具和正文语义。** 合同测试核对工具定义、`tool_choice`、`parallel_tool_calls`、`reasoning` 和工具结果。Claude Code 实测 MCP 预加载直接成功，启用搜索时收到 `400` 后补发完整定义并成功调用同一工具。 [CPR 请求转换](../../../backend/crates/gateway-protocol/src/anthropic/responses/request.rs) · [Claude Code 工具搜索配置](https://code.claude.com/docs/en/mcp#configure-tool-search)

## 一次完整验收的场景

每项记录所用版本、场景、实际结果和证据。真实上游验证使用现有 Key 模型映射的测试会话，记录脱敏的请求摘要、传输、输入项数和请求关联 ID。

| 场景 | 通过标准 |
| --- | --- |
| 基本映射和普通对话 | Claude Code 经显式 Key 映射命中目标模型，出站为 Codex Responses，流式输出正常完成 |
| 普通工具和失败结果 | 在临时目录完成读文件、修改测试文件和重新读取。读取缺失文件时，失败结果关联到正确的工具调用 |
| 工具配置和 MCP | 显式工具选择和并行限制被保留。MCP 预加载直接成功，延迟搜索回退后工具执行成功 |
| 会话身份一致性 | 核对 HTTP/SSE 与 WebSocket 的 `session-id`、`thread-id`、`x-client-request-id` 和正文关联字段。同 Key、会话和账号重连或恢复时身份稳定，换 Key、换会话或换账号时隔离。没有有效会话 ID 时完整请求仍能成功 |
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
- VPS-01 候选镜像使用 Claude Code `2.1.335` 验证读文件、缺失文件错误、编辑、新会话重读、MCP 与 `--resume`。链式读文件 `cc-align-97210e81aa` 实际出站先走 HTTP/SSE 全量 3 项，再走 WebSocket 全量 5 项，随后连续 3 次各发 1 项并携带 `previous_response_id`。
- VPS-01 正式版本为 `3.61.0`，源码 `0b81984e556c225eae57de0077a2a6c1caba969b`，`latest` 镜像摘要为 `sha256:772944c70e4ceeabed8b7e71d9d9a1715b2cb6aa1c7bb5b9dee403e2247b9a48`。公网复测 `cc-align-e1586ccd5e` 的五轮全部成功，出站依次发送 HTTP/SSE 全量 3 项、WebSocket 全量 5 项、三次 WebSocket 增量各 1 项。旧会话 `--resume` 的 `cc-align-ad57979069` 走 HTTP/SSE 全量 11 项，随后 `cc-align-c319a54d23` 走新 WebSocket 全量 13 项，两次均恢复正确答案。官方 Codex CLI 公网生成通过。 [正式镜像工作流](https://github.com/wuwei0727/codex-proxy-rs/actions/runs/47182019290)
- 缓存对照 `cc-perf-1a676b-session-pairs` 使用同一 OAuth 账号、模型、推理档位和两组输入前缀。每个版本各 2 次首发和 4 次复用 WebSocket。第一次握手回退 HTTP/SSE 后，候选版在 HTTP 与 WebSocket 发送相同的 `session-id`，WebSocket 正文的会话 ID 与缓存键也一致。

| 指标 | 升级前 `1a676b479` | 候选 `0b81984e5` |
| --- | ---: | ---: |
| 首发首字延迟 | 6,720 / 1,865 ms | 4,218 / 2,240 ms |
| WebSocket 复用的首字延迟中位数 | 1,244 ms | 1,111 ms |
| WebSocket 复用中读取 2,432 个缓存 Token 的次数 | 1/4 | 4/4 |
| 回退 HTTP/SSE 次数 | 1/6 | 1/6 |

这组样本中复用 WebSocket 的缓存命中更频繁。样本量不足以估计总体命中率或首字延迟变化。

### 本机 CLI 出站对照

- 初次 Codex 冒烟测试继承了 T3 独立配置，实际使用 `api.openai.com`。用本机日常配置重跑后，VPS-01 记录 Codex CLI `0.173.0` 原生 `/v1/responses` WebSocket 生成成功，执行 ID 为 `req_01a23d67c41b718ba42459ee315391e3`。
- Claude Code `2.1.335` 经 `/v1/messages` 进入 CPR，追踪标记为 `cpr-local-cc-c994d1f7ab72` 与 `cpr-local-cc-ws-45f1373ca763`。两个 CLI 使用同一上游 OAuth 账号、`gpt-6.2-sol` 和 `medium`，返回同一测试文本。两条链路的上游 WebSocket 握手中，`User-Agent`、`originator`、`version` 和 `openai-beta` 一致。
- 原生路径出站按账号映射会话、线程和缓存标识。原生样本带 `thread-id`、`x-codex-window-id`、`x-codex-turn-metadata` 和 `reasoning.summary: "auto"`。Claude Code 映射样本省略这些字段，出站 `x-client-request-id` 为单独的 UUID。同一 Claude 会话的 HTTP/SSE 与 WebSocket 样本保持相同的 `session-id` 和缓存键。
- 这次原生 Codex 的模型目录请求 `GET /v1/models` 返回 `503` 并触发重试。客户端还报过一次 WebSocket 连接错误，随后 `/v1/responses` 成功升级并完成生成。模型目录的触发条件及修复见下方排查记录。

### 官方 Codex CLI 0.173.0 源码对照

官方默认 ChatGPT 登录地址为 `https://chatgpt.com/backend-api/codex/responses`。对照 VPS-01 正式版留存的 10 条成功出站记录，包括 1 条原生 Codex、2 条 Claude Code 无工具请求、5 条工具链请求及 2 条旧会话恢复。同一批样本使用相同 OAuth 账号和模型。记录为脱敏摘要，原生 WebSocket 正文 237,909 字节，超出诊断解析上限。Claude Code 无工具 WebSocket 帧可确认全部 11 个顶层字段。 [官方上游地址](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/model-provider-info/src/lib.rs#L474-L492)

| 字段或行为 | 官方直连源码 | Claude Code 经 CPR |
| --- | --- | --- |
| 客户端画像 | 默认 `originator=codex_cli_rs`，`version` 来自构建版本，`User-Agent` 还包含运行平台和终端信息 | 两条 CPR 出站样本的 `originator`、`version`、`User-Agent` 和 WebSocket `openai-beta` 一致。原生直连的 UA 由实际终端生成。 [官方 UA](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/login/src/auth/default_client.rs#L152-L184) |
| 客户端附加头 | Codex 默认请求头及 Responses 握手不构造 `x-app`。普通 ChatGPT OAuth 推理根据模型及服务档位构造 `x-codex-routing-hint` | 9 条映射记录均带 `x-app: cli`，原生记录缺省。映射过滤处理了 Anthropic 和 Claude Code 专用前缀，`x-app` 经现有额外头规则透传。两个入口的出站路由提示均为 `model=gpt-6.2-sol`。 [官方路由提示](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/core/src/client.rs#L1551-L1567) · [映射头过滤](../../../backend/crates/providers/openai/src/provider/messages/bridge.rs#L60) |
| 普通生成字段 | `stream=true`、`store=false`，`include` 包含 `reasoning.encrypted_content`，模型和推理档位来自本次请求 | Claude Code 出站样本确认这三个默认字段。这次两个客户端都实际发送 `gpt-6.2-sol` 和 `medium`。 [官方请求正文](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/core/src/client.rs#L1322-L1387) |
| 推理摘要 | 由所选 Provider、模型能力和摘要配置决定是否发送 `reasoning.summary` | 实测原生请求为 `summary: "auto"`，Claude Code 转换只提供 `effort`。这项差异影响请求是否显式要求摘要。 [官方推理参数](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/core/src/client.rs#L1216-L1237) · [CPR 转换](../../../backend/crates/gateway-protocol/src/anthropic/responses/request.rs) |
| 国家字段 | 默认省略 `request_country`，由服务端判断来源。可信宿主可显式设置国家或未知 | CPR 默认策略显式发送 `request_country: null`，出站样本已确认。现有 OAuth 透传策略可保留下游缺省。 [官方国家语义](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/protocol/src/request_country.rs#L9-L43) · [CPR 请求设置](../../api.md#openai-请求设置) |
| 会话和请求 ID | 普通会话使用会话派生缓存键，同时发送线程、窗口及有条件的轮次元数据。HTTP 与 WebSocket 请求头以线程 ID 填充 `x-client-request-id` | 可解析的映射帧包含 `client_metadata.session_id` 和账号安装 ID，会话 ID 与缓存键相同。映射请求使用独立的 `x-client-request-id`，连接复用时沿用原握手头。线程、窗口、轮次和 `x-codex-beta-features` 在映射样本缺省。 [官方元数据](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/core/src/responses_metadata.rs#L361-L425) · [官方 HTTP 请求头](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/codex-api/src/endpoint/responses.rs#L99-L111) · [官方 WebSocket 请求头](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/core/src/client.rs#L1687-L1717) |
| 续接和预热 | 可用 `generate:false` 预热，后续 WebSocket 回合用 `previous_response_id`。有同轮上游签发的 `turn-state` 时回传 | CPR 后台握手，超出预算走 HTTP/SSE。历史和连接状态匹配时发送增量，换连接时完整回放。两个方案都发送 WebSocket 请求开始时间，时间取各自发送阶段。 [官方 WebSocket 帧](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/core/src/client.rs#L2559-L2574) · [官方时间字段](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/core/src/client.rs#L2926-L2939) |
| 工具选择和并行限制 | 普通生成指定 `tool_choice: "auto"`，并行值跟随提示的工具调用选项及模型协议 | 无实际工具且未指定工具选择时省略这两个字段。带工具时默认 `auto`，显式工具选择和并行限制按 Claude Code 请求转换。 [官方请求正文](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/core/src/client.rs#L1367-L1387) · [CPR 转换](../../../backend/crates/gateway-protocol/src/anthropic/responses/request.rs) |
| 其他条件字段 | `text.verbosity`、`prompt_cache_options.ttl`、摘要流式交付选项、Responses Lite 和额外 `include` 由配置、模型或功能开关启用。普通请求结构没有 `top_p` | 可解析的映射帧没有这些选项。转换会保留 Claude Code 显式传入的 `top_p`，这组无工具请求未观察到该字段。 [官方请求结构](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/codex-api/src/common.rs#L407-L437) · [CPR 转换](../../../backend/crates/gateway-protocol/src/anthropic/responses/request.rs) |

官方 Codex 会请求带 `client_version` 的模型目录，和 `/responses` 生成分开处理。这次已经观察到的业务失败是模型目录的 `503`。推理摘要和国家字段属于有语义的参数差异，当前生成样本均成功。 [官方模型目录请求](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/codex-api/src/endpoint/models.rs#L37-L65)

上表是 `0b81984e5` 的修复前记录。显式 Claude Code 映射现在过滤 `x-app`。所选 OAuth 账号目录支持推理摘要且请求显式指定 `thinking.display: "summarized"` 时，发送 `reasoning.summary: "auto"`。国家策略为默认值时省略 `request_country`。HTTP/SSE 与 WebSocket 默认使用同一个账号隔离后的线程 ID，重新建连和恢复历史时沿用。 [映射行为](../../api.md#messages-请求) · [官方摘要能力](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/protocol/src/openai_models.rs#L425-L430) · [Anthropic 摘要显示](https://platform.claude.com/docs/en/build-with-claude/thinking#controlling-thinking-display)

### 模型目录 503 排查

- `2026-12-04 03:35:31–03:35:46`，本机 Codex 的 12 次 `/v1/models` 请求由 CPR 返回 `503`，同一轮 `/v1/responses` 成功。该 Key 的账号组只有一个 OpenAI OAuth 账号，目录读取依赖它的有效快照。
- `09:22:36`，使用同一份本机配置执行 `codex debug models`，VPS-01 实际返回 `200`，客户端收到 12 个模型，包含 `gpt-6.2-sol`。只读检查确认该账号当前目录与凭据版本、套餐均匹配。复查标记为 `cpr-model503-2fabb91458ba`。
- `10:53:39–10:53:49`，使用同一份日常配置运行 Codex App Server `0.173.0`。旧镜像 `0b81984e5` 的 `/v1/models` 先返回 `200`，`/v1/responses` 升级为 WebSocket 并成功生成，随后目录连续 4 次返回 `503`，最终重试返回 `200`。复现标记为 `cpr-app-native-36c568db5237`。
- 旧实现中，OAuth 续期和响应 Cookie 写回都会提高凭据版本。单账号组在新版本目录发布前会返回 `503`。03:35 的日志只保留 `http_rejection`，无法确认当时具体触发动作。 [目录读取与账号范围](../../../backend/crates/providers/openai/src/credential/catalog/mod.rs)
- 同一 OAuth 授权的凭据维护和目录版本更新在同一个 PostgreSQL 事务内提交。凭据更新等待已持锁的目录写入完成后，以新语句读取已提交的首份目录。内存失效和定时刷新都先合并匹配当前凭据和套餐的持久化目录，再发布新快照。客户端模型目录另有 Key 授权范围内的数据库回退。 [凭据写回](../../../backend/crates/gateway-store/src/postgres/provider_accounts/core_adapter.rs) · [目录快照](../../../backend/crates/providers/openai/src/credential/catalog/refresh.rs)
- 本地模拟上游覆盖续期和 Cookie 写回后立即读目录、同一 Key 的多个账号、启动时令牌已过期及续期恢复、匹配 ETag 时保留原目录、发生真实凭据更换后旧目录失效。PostgreSQL 测试让首份目录写入先持有账号锁，再让续期等待，从数据库验证保留原目录、ETag、观测时间，以及旧版本写入被拒绝。

### 最终镜像与公网复验

- VPS-01 于 `11:07` 升级到 `3.61.0`，源码 `b77cd4c177fe76fd0bfe0494d91e9be1a5786f21`。镜像摘要 `sha256:aedd34750798be697e23741432490fb941ff5c0f5936542ea647c8fe93fa894f`。应用、PostgreSQL 和 Redis 健康，内网与公网 `/healthz` 返回 `204`。本地 OpenAI Provider 1,251 项测试、目录专项及严格 Clippy 通过。 [镜像构建](https://github.com/wuwei0727/codex-proxy-rs/actions/runs/47255229734)
- 本机 Codex CLI 和 App Server `0.173.0` 公网生成成功。App Server 复查 `cpr-app-native-b4c9df6ea4ed` 的生成前后两次 `/v1/models` 都返回 `200`。原生 CLI 生成 `cpr-local-native-0c1250cee749` 前后目录也为 `200`。验收窗口内，同一账号的凭据与目录版本从 `800` 同步推进至 `802`，目录正文指纹和观测时间保留，随后 `cpr-model503-4b511a70b951` 仍返回 12 个模型。
- Claude Code `2.1.336` 通过链式读文件、缺失文件回传、`--resume`、编辑和 MCP。链式测试 `cc-align-ad644513e0` 的五轮依次发送 HTTP/SSE 全量 3 项、WebSocket 全量 5 项、三次 WebSocket 增量各 1 项。出站均不带 `x-app`，两种传输的 `thread-id`、`session-id` 和默认 `x-client-request-id` 一致。`--resume` 样本 `cc-align-3c7139c486` 保持原线程并成功续接。公网测试中本机有少量 TLS 重连，服务端记录的这些生成请求均成功。
- 无工具的 Messages 对照 `cc-align-wire-4a49b7b10c` 验证了显式 `summarized` 时 HTTP/SSE 与 WebSocket 出站都包含 `reasoning.summary: "auto"`，缺省和 `omitted` 样本省略摘要。可解析的 WebSocket 正文均省略默认的 `request_country`，且 `client_metadata.thread_id` 与握手的 `thread-id` 相等。原生 Codex 的窗口、轮次及功能开关仍由原生客户端状态决定。
