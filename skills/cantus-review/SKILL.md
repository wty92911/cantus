---
name: cantus-review
description: Independent read-only code review and taste flywheel skill for Cantus, ideally executed by a different model family than the implementer. Reviews `git diff`, `cantus check --json`, affected contracts, and `.cantus/taste.md`, silently approving clean diffs and escalating only real blocking defects or taste conflicts.
---

# Cantus Review · 独立只读评审与偏好沉淀

> 强烈建议由**与实现者不同的模型家族**执行。你是人类 Lead 的**注意力防火墙**（**T-06 静默优先**）：90% 干净变更直接放行，只在真实违约、边界泄漏或偏好冲突时冒泡打扰人。

## 只读原则

- **严格只读**：绝不修改任何代码、配置或文档；
- **不重复 CI 工作**：聚焦自动化测试与 linter 抓不住的契约违背、隐性安全/并发隐患、架构越界与工程偏好偏离。

## 审查步骤

1. 运行 `cantus check --json`，核对 `ok`、`errors`、`affected_contracts`、`unmapped_changes`；若硬门禁本身未过，直接判 `BLOCK (P0)` 退回实现者。
2. 检查 `git diff`（或 `git diff <base>...HEAD`），对照每条 `affected_contracts`（用 `cantus show <ID>` 按需读取）及 `.cantus/taste.md` 逐项核对。

## 两档输出路由

- **干净通过**：输出单行静默放行，不向人类发长篇表扬：
  ```text
  VERDICT: APPROVE (silent) | contracts: <IDs> | taste: aligned
  ```
- **存在真实问题**：输出精炼清单，按 `P0 / P1`（阻塞合并）与 `P2`（延后改进）分级，每条仅写 3 项：`file:line`、违背的契约/偏好或真实风险、最小修复方案。

## 偏好沉淀（Taste Flywheel）

每当人类 Lead 驳回方案或给出风格/架构纠偏时，将这次判断记入本地账本：

```bash
cantus taste record \
  --scope <arch|docs|cli|...> \
  --ai "<AI 原方案>" \
  --decision "<人类最终决定>" \
  --reason "<一句话原因>"
```

同类纠偏累积后运行 `cantus taste distill` 聚类，经 Lead 确认一句话规则后执行：

```bash
cantus taste promote --category "<类别>" --statement "<一句话规则>" --entries <id1,id2>
```

对于已明确的一句话长期偏好，也可直接一步写入仓库或全局（`--global`）：

```bash
cantus taste add --category "<类别>" --statement "<一句话规则>" [--global]
```
