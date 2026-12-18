---
name: cantus-arch
description: Architecture contract and module topology skill for Cantus. Use to turn a goal and research findings into a minimal live contract (only facts not deducible from code), a <=20-line ASCII module dependency diagram, and a `cantus.toml` boundary specification locked by `cantus check --strict`.
---

# Cantus Arch · 契约与模块边界设计

把模糊目标收敛成极简的**活契约 + 模块依赖拓扑**，交由人类 Lead 花 2 分钟审图拍板，然后交给 CI 静态锁边（**T-01 职责边界优先**、**T-02 文档准入**）。

## 执行步骤

1. **先读现有真值**
   - 读 `cantus.toml` 与 `.cantus/taste.md`，若前置调研存在则先读对应 `docs/research/*.md` 结论。
2. **只写读代码推不出的 4 项内容**
   - **终态边界**：做什么、明确不做什么；
   - **模块拓扑**：`<= 20 行` ASCII 依赖图（单向无环）+ 模块职责；
   - **硬不变量**：绝不可违背的系统性质与数据权威；
   - **机器验收判据（Verifier）**：能自动执行并返回退出码的命令与量化阈值。
3. **落盘 `cantus.toml` 并静态校验**
   - 声明 `[[topic]]`、`[[contract]]`（精确文件或 `/` 目录前缀，禁用 glob）、`[[module]]`、`[[import_rule]]`、`[[verifier]]`；
   - 运行 `cantus check --strict` 确认清单自洽。
4. **2 分钟人工审图**
   - 把拓扑图与 `cantus.toml` 摘要交 Lead 拍板（确认无过度抽象、无隐式循环依赖），通过后再进入实现。

## 实现期架构演进规则

实现中若发现既有模块边界不合理，**严禁偷偷越界或绕开检查**；改为提交一份极简 `Topology Patch`（变更前后拓扑对比 + 理由），内部重构直接同步 `cantus.toml` 并过 `cantus check`，涉及跨模块边界反转时再请 Lead 拍板。
