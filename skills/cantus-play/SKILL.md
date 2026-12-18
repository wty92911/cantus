---
name: cantus-play
description: Cantus Play (Implementation Worker) skill for single or parallel worktree voices. Use when implementing code in a Cantus-governed repo: loads path constraints via PreToolUse Hook or `cantus context --for-path`, obeys `.cantus/taste.md` and `allow_deps`, iterates autonomously until all `[[verifier]]` commands and `cantus check --strict` pass green, and returns a concise evidence-backed handoff.
---

# Cantus Play · 对位实现（Implementation Worker）

> 角色：**多声部对位执行者（单声部或并行 Worktree 声部）**。在已锁定的 `Cantus` 与 `Score` 边界内自主迭代收敛，不破底线，全绿交接。

## 编辑前强制召回（零自律协议）

1. **优先依赖 `PreToolUse` Hook**：若宿主已安装 Hook（`cantus hook install --host claude|cursor|codex`），每次编辑受控文件前都会自动注入 ≤ 20 行精准约束（所属模块 `allow_deps`、`forbid_imports`、命中契约不变量与品味要点）。
2. **Hook 未触发时手动先查再改**：在修改任何受控路径前，先执行：
   ```bash
   cantus context --for-path <target-file> --format hook
   ```
3. **按需深读，拒绝全量污染**：仅当 Hook 摘要被截断或涉及细粒度协议时，运行 `cantus show <ID>` 精读对应活契约；不盲目通读全仓文档。

## 实现期铁律

- **死守模块与符号边界**：严格遵守 `[[module]].allow_deps` 与 `[[import_rule]]`。若发现架构边界确实不合理，立即停手并输出最小 `Topology Patch` 交由 `cantus-score` / Lead 审图，**严禁私自放宽 `cantus.toml` 或绕过门禁**。
- **落实工程品味（`.cantus/taste.md`）**：
  - **T-01 架构克制**：只做当前需求所需的最小抽象，不为假想未来加泛型/trait/插件层；
  - **T-03 确定性优先**：约束尽量下沉到类型系统、静态检查与单测，而不是写注释祈祷；
  - **T-05 纯减法洁癖**：替换旧逻辑或脚手架完成使命后，在**同一提交**彻底删除旧代码、旧配置与死分支。
- **零债务交付**：
  - 禁止残留 `TODO` / `FIXME`、死代码、调试打印或无正当理由的 lint 静默（`#[allow(...)]`、`@ts-ignore`、`# noqa`）；
  - 遵守契约级编码底线（如 Rust 核心库 `#![forbid(unsafe_code)]`、生产路径禁用 `unwrap()`/`expect()`）。
- **防止未映射源码漂移**：若在 `[project].watch_roots` 下新增源码文件或子目录，确认其落在现有 `[[contract]].paths` 覆盖范围内，避免 `cantus check --strict` 返回退出码 `2`（`unmapped_changes`）。

## 自主闭环验收循环（隔离 Worktree 内完成）

在提交或交接前，**自主循环排查并修复，直到以下全部命令全绿**（不向人类推送中间报错或半成品进度，遵守 **T-06 静默优先**）：

1. 运行 `cantus.toml` 中所有 `required = true` 的 `[[verifier]]` 命令（如 fmt / clippy / test / 基准）；
2. 运行结构与拓扑严格门禁：
   ```bash
   cantus check --strict
   ```
   确认退出码为 **`0`**（`0 errors` 且 `0 unmapped_changes`）；
3. 为新增行为与关键边界补齐自动化单测（含必要的负向用例）；
4. 复核 `git status` 与 `git diff --stat`，确认无临时文件、`.vendors/` 污染或无关改动。

## 极简实证交接格式

任务收敛后，只交付以下紧凑交接块（有命令与实测数字，零废话）：

```markdown
## Handoff · <short-title>
- Changed: `<file1>`, `<file2>` — <一句话说明改动>
- Verifiers:
  - `<verifier-1 cmd>` -> PASS (exit 0, <关键数字：如 24 tests passed, 0 warnings>)
  - `<verifier-2 cmd>` -> PASS (exit 0)
- Cantus Check: `cantus check --strict` -> PASS (exit 0, affected: `<CANTUS-XX>`, unmapped: 0)
- Taste / Boundary Notes: <无特殊取舍写 None；若有设计取舍一句话说明，供 `cantus-tuner` 评审>
```

## 何时必须停下升级（不硬撑）

- 需求与已有 `[[contract]]` 不变量直接冲突；
- 必须修改 `cantus.toml` 的模块依赖边或 `[[import_rule]]`（走 `Topology Patch`）；
- 遇到不可逆单向门（数据迁移破坏、公开 CLI/JSON 协议不兼容、外部凭据缺失）。
