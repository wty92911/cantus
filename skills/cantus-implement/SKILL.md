---
name: cantus-implement
description: Implementation worker skill for Cantus. Use when implementing tasks under `cantus.toml` governance: read bounded context before editing (`cantus context`), obey module dependency boundaries and `.cantus/taste.md`, and iterate autonomously until all required Verifiers and `cantus check --strict` pass green.
---

# Cantus Implement · 契约与门禁驱动实现

围绕已确认的结果边界、模块依赖拓扑与工程偏好自主闭环收敛，所有质量声明必须附带真实命令的绿色输出。

## 执行步骤

1. **编辑前加载精简约束**
   - Claude Code / Cursor 安装了 `cantus hook install` 后会在编辑前自动注入约束；
   - 在未启用 PreToolUse Hook 的宿主（如 Codex 或普通终端）中，编辑受控文件前先手动执行：
     ```bash
     cantus context --for-path <file> --format hook
     ```
   - 如输出截断并提示契约 ID，按需执行 `cantus show <CONTRACT_ID>` 展开，绝不全量翻阅无关文档。
2. **严守边界与偏好**
   - 严格遵守所在模块的 `allow_deps`、`[[import_rule]]`、`[[pattern_rule]]` 与合并后的全局/仓库 `taste.md`；
   - 不写 `TODO`、死代码、废弃注释或静默跳过 lint；不修改无关模块。
3. **自验证收口**
   - 运行 `cantus verify --required-only` 执行 `cantus.toml` 中所有必选 `[[verifier]]`（或单独运行 `cantus check --strict`）；
   - 若 `cantus check` 提示 `contract_drift`（改动了契约绑定代码但未检查对应 `docs/*.md`），核对不变量是否漂移并按需同步文档；
   - 全部返回退出码 `0` 后才汇报完成，并附简短的变更摘要与实测命令结果。
