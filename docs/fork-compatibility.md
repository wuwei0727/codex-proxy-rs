# 自定义功能保留清单

本页提供已知定制的验收参考。上游合并按[项目规则](../AGENTS.md#上游合并保留-fork-改动)从 Git 核对小改动，长期补记维护者明确依赖的关键用法。受影响的条目及验收结果记录在该版的审核或合并报告。

## 模型映射与调用

| 要保留的行为 | 怎么验收 |
| --- | --- |
| **每个 API Key 独立设置模型映射。** 同一个客户端模型名可在不同 Key 下指向不同目标，优先级为 Key 映射、插件别名、全局映射 | 在两个 Key 保存不同规则，刷新后读回。用同一个别名分别做生成、计数和目录查询，确认路由到各自获准的目标。检查 [Key 映射回归](../backend/crates/gateway-core/tests/engine/execution/mod.rs) 和 [Key 编辑器](../frontend/src/views/keys/components/ApiKeyFormModal.vue) |
| **Claude Code 通过 Key 的显式映射调用 Codex OAuth。** 原有别名、账号分组权限和 Anthropic Messages 响应继续生效 | 用测试 Key 从 `/v1/messages` 走映射，核对实际选到的账号和模型，再验证工具调用往返、流式终态、用量、报错与断流。检查 [Provider 合同测试](../backend/crates/providers/openai/tests/provider/contract/messages/mod.rs)，它使用模拟上游；单节点部署后用已有 Claude Code 映射完成真实请求 |

## 用量和管理页面

| 要保留的行为 | 怎么验收 |
| --- | --- |
| **请求记录可以组合筛选并手动刷新。** 时间、平台、账号、Key 和模型可一起筛选，按筛选范围展示汇总和估算费用 | 在 [用量页](../frontend/src/views/usage/index.vue) 同时选择账号、Key 和模型，再切换平台和时间段。核对列表和汇总卡片的总数、成功率、用量和估算费用，检查清除条件与手动刷新 |
| **用量表和 Key 用量明细保留列宽记忆、列顺序和显隐。** 共享表格默认表头居中，列可设独立对齐及内边距 | 拖动列宽、调整顺序和隐藏列后刷新，检查各表独立还原。双击拖动柄恢复单列宽度，并验证恢复全部默认、固定列和窄屏横向滚动。清空旧偏好后，核对模型 125px、推理强度 75px 并左对齐、端点 120px。参见 [主站列定义](../frontend/src/components/usage-records-table/columns.ts) 和 [共享表格](../modules/ui/src/components/table/Table.vue) |
| **用量记录和详情支持账号脱敏。** 账号单元格分行显示账号、Key 名和账号备注，备注等于邮箱时仍显示 | 切换脱敏，核对列表和详情中的账号信息。用长账号名及备注与邮箱相同的测试记录确认分行、截断和备注显示。参见 [请求记录表](../frontend/src/components/usage-records-table/index.vue) |
| **用量表保留套餐徽标的配色、档位文案和提示。** 窄列的长套餐名可换行 | 对照 API Key、Pro 100 / 200 / 500 及旧套餐记录，查看 [套餐徽标](../frontend/src/components/account-plan-badge/index.vue) 的配色、文案、悬浮说明和窄列换行 |
| **平台和传输标识保持紧凑。** 平台列省去独立认证图标。同一传输协议显示单个徽标，转换链路用一个徽标区分接入与上游 | 构造同协议和异协议记录，检查平台列、认证提示、单色或双色徽标和接入／上游提示。参见 [平台图标](../frontend/src/components/ProviderIconGroup.vue) 和 [传输徽标](../frontend/src/components/usage-records-table/UsageTransportBadge.vue) |
| **请求时间、耗时、Token 和费用按用量表的紧凑样式展示。** 时分秒在上、月日在下；首包和总耗时对齐，详情图标贴近数值；Token 细项与费用数字右对齐 | 用同时含首包、总耗时、缓存和费用的记录对照日常表格。检查 [时间](../frontend/src/components/usage-records-table/UsageTimeCell.vue)、[耗时](../frontend/src/components/usage-records-table/UsageLatencyCell.vue)、[Token](../frontend/src/components/usage-records-table/UsageTokenCell.vue) 和 [费用](../frontend/src/components/usage-records-table/UsageBillingCell.vue) 的格式、位置及弹层 |
| **账号、分组、Key 和代理页保留紧凑页头及表格布局。** 账号页概览用紧凑卡片，窄屏分行 | 逐页对比标题高度和表格可视区，检查 [账号概览卡](../frontend/src/views/accounts/components/AccountOverviewCards.vue) 和 [共享页头](../modules/ui/src/components/page-header/PageHeader.vue) 在宽窄视口下的排布 |
| **侧栏保留紧凑模式和当前项高亮。** 展开和折叠各自使用紧凑尺寸，分组开合时高亮位置跟随当前项 | 切换不同页面及分组、折叠再展开，检查当前项高亮和底部操作排布。参见 [主站侧栏](../frontend/src/layout/components/AppSidebar.vue) 和 [导航组件](../modules/ui/src/components/sidebar/components/SidebarNav.vue) |
| **表单错误在字段下方正常换行并撑开布局。** 空字符串的单选显示占位提示 | 用长额度校验消息检查错误与后续字段的布局和关联。在 [单选组件](../modules/ui/src/components/select/composables/useSelect.ts) 清空选值，确认占位提示恢复。参见 [表单项](../modules/ui/src/components/form/FormItem.vue) |

## 镜像更新

| 要保留的行为 | 怎么验收 |
| --- | --- |
| **Docker 更新区分本 fork 镜像与上游动态。** 自有镜像带可核对的版本和提交，管理页提供检查和更新入口 | 用 [镜像工作流](../.github/workflows/docker.yml) 构建并核对运行版本。运行 [更新发现测试](../backend/crates/gateway-host/tests/system_update/docker.rs)，核对相同、落后和分叉提交的提示，检查 [Docker 更新面板](../frontend/src/layout/components/system-update-modal/DockerUpdatePanel.vue) |
