# 项目协作约定

按用户意图和会话上下文主动执行仓库技能，无需点名。根据当前任务理解“继续”“验收一下”等省略请求

| 任务 | 技能 |
| --- | --- |
| 需求评估、排障、开发、修复、代码审查、修改或审查常规文档或验收实现，含“看下这个 Issue”“改弹窗文案” | [cpr-dev-guide](.agents/skills/cpr-dev-guide/SKILL.md) |
| 准备、创建、更新或审查 PR，回复讨论或处理审查意见 | [cpr-github-pr](.agents/skills/cpr-github-pr/SKILL.md)，涉及实现自审、PR 审查或修改代码与项目文档时叠加开发指南 |
| 草拟、提交、补充或回复 Issue | [cpr-github-issue](.agents/skills/cpr-github-issue/SKILL.md) |
| 独立网关插件开发、接入排查、审查、验收、构建、打包或分发 | [cpr-plugin-dev](.agents/skills/cpr-plugin-dev/SKILL.md)，仅构建、打包或分发已有插件时无需开发指南。只改宿主能力时仅走开发指南的插件分支 |
| 规划版本、编写或审阅发布说明、Telegram 版本公告、打发行 tag、正式或预发行发布、失败恢复及产物验收 | [cpr-release](.agents/skills/cpr-release/SKILL.md) |

首次完整读取命中的 `SKILL.md`。按行为影响和实际文件叠加领域，确定方案或给出审查结论前完成所有适用的必读项，包括引用中要求执行的规范。流程全文读取，指定章节只读该节，其他资料随步骤补充

审查默认只读。修复、提交、推送、发布和合并按当前授权执行。普通提交不创建 PR，排障不发布 Issue，发版准备不写远端。不得读取无关凭据或在提交、截图和报告中泄露密钥、代理认证、令牌或请求转储

## 上游合并保留 fork 改动

- 普通样式调整和小修复随代码提交，无需逐条维护清单。审核或合并上游时，由执行者从上次已合入的上游版本分别比较当前 fork 和目标上游版本。主仓及受影响的 UI 子模块各用自己的基线，沿文件、组件和调用链核对两边的改动
- 合并后对照合并前的 fork，核对最终代码是否保留受影响的行为和样式，包括自动合并的部分。样式用相同数据、主题和视口对照，行为按影响运行回归。已确认的退化在合并授权范围内修复并复测。确需改变既有用法时由维护者决定，未验证的场景如实记录
- 长期清单优先记录维护者明确依赖、仅从 Git 差异难以识别的关键用法，例如 Claude Code 通过 Key 模型映射调用 Codex OAuth。复用[现有验收参考](docs/fork-compatibility.md)，普通改动由执行者从 Git 核对，无需维护者登记

## 任务延续与收尾

- 续接或压缩时保留目标、授权、阶段、已读规范路径与关键约束、验证命令与结果、对应代码状态和待办
- 复用仍适用的规范与证据。规范变化、进入新领域或上下文缺失时补读对应条款。远端更新或解决冲突后按差异和依赖影响补验
- 按[验证停止条件](CONTRIBUTING.md#验证)停止扩围，完成已授权的交付并确认结果

<!-- CODEGRAPH_START -->
## CodeGraph

In repositories indexed by CodeGraph (a `.codegraph/` directory exists at the repo root), reach for it BEFORE grep/find or reading files when you need to understand or locate code:

- **Index freshness**: Run `codegraph sync` from the repository root before the first code query in a task. After pulling updates, switching branches, or changing code, run it again before the next query so symbols and call paths match the working tree. If synchronization fails, report the failure and verify against current source rather than treating the index as current.
- **MCP tools** (when available): `codegraph_explore` answers most code questions in one call — the relevant symbols' verbatim source plus the call paths between them. `codegraph_node` returns one symbol's source + callers, or reads a whole file with line numbers. If the tools are listed but deferred, load them by name via tool search.
- **Shell** (always works): `codegraph explore "<symbol names or question>"` and `codegraph node <symbol-or-file>` print the same output.

If there is no `.codegraph/` directory, skip CodeGraph entirely — indexing is the user's decision.
<!-- CODEGRAPH_END -->

## Code Review Rules

- 按[审查标准](CONTRIBUTING.md#审查标准)核对目标分支、实际提交或工作区差异、调用链与测试。追查特殊分支的原始场景，不为通过检查放宽规则
- 用中文先判断问题是否成立、方案是否合理，再区分必须修复、可选建议和验证缺口。聚焦本次引入或加重的问题，指出位置、触发条件、影响与最小修复方向。建议复用时给出现有实现
- 页面 PR 按[界面验证](CONTRIBUTING.md#界面验证)核对实际截图、交互证据和本轮验收分工。缺少必需截图时指出待补材料
- 按实际影响定级，不为绕过工具过滤抬高优先级。说明审查范围，未发现问题不代表维护者批准
