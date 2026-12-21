# CANTUS-00 · 总体架构与 CLI 契约

> **本页只写读代码推不出的内容**：终态边界、2-Crate 模块拓扑、不可违背的不变量、对外 CLI 契约与机器验收判据。

---

## 1. 终态目标

交付一个零 C 依赖、零 LLM 依赖的纯 Rust 单二进制 `cantus` 与 1 份宿主无关的通用技能（[`skills/cantus/SKILL.md`](../skills/cantus/SKILL.md)）：

1. **静态真值与跨语言门禁（`cantus check`）**：`< 100 ms` 校验 `cantus.toml`——路径存在性、`owns` 主题唯一性、契约树无环与双向影响传播、工作区模块依赖边与环检测、包与源码级 `[[import_rule]]`、跨语言（`.rs`/`.swift`/`.ts`/`.tsx`/`.go`/`.py`）字面/正则 `[[pattern_rule]]`、`docs/research/*.md` Spike/Study 卡片完整性，以及基于 `git diff` 的 `contract_drift` 非阻断提醒与 `unmapped_changes`；
2. **一键验收门禁（`cantus verify`）**：按声明顺序执行 `cantus.toml` 中的 `[[verifier]]`，支持 `--json`、`--only <id>`、`--required-only`，消除多处命令重复维护；
3. **编辑前自动约束注入（`cantus context` + `cantus hook install`）**：按宿主协议（Claude Code `PreToolUse` / Cursor `preToolUse` / 终端纯文本）在 `< 50 ms` 内返回 `<= 20 行 / <= 1,536 字节` 的精简约束；
4. **终端一屏总览与纯文本偏好（`cantus map` + `cantus taste`）**：终端一屏看清项目边界、契约树、拓扑与偏好；支持继承 `~/.config/cantus/taste.md`（`CANTUS_GLOBAL_TASTE` 覆盖 / `--no-global` 关闭），通过 `cantus taste add` 原子写入纯文本 `taste.md`。

---

## 2. 模块依赖拓扑（2 Crate 极简结构）

```text
           ┌─────────────────────────────────────────┐
           │           crates/cantus-cli             │
           │  • clap CLI + JSON / 宿主 Hook 适配     │
           │  • git diff 扫描、verifier 执行、落盘   │
           └────────────────────┬────────────────────┘
                                │
           ┌────────────────────▼────────────────────┐
           │           crates/cantus-core            │
           │         (纯内存 · 零 IO 副作用)         │
           │  • cantus.toml 解析与契约/拓扑校验      │
           │  • 跨语言 import/pattern/research 校验  │
           │  • 偏好合并与 ≤20 行上下文编译器        │
           └─────────────────────────────────────────┘
```

---

## 3. 不可违背的不变量

1. **零 LLM、零网络、零 C 依赖**：纯 Rust 静态单二进制，所有智能推理步骤通过标准 JSON CLI 交给宿主 Agent。
2. **Git 即历史，当前树只存现行真值**：拒绝多头文档、冗余数据库与过程流水账。
3. **不越界做调度**：永不内置 runner、worktree 调度器或 PR 机器人，与执行层严格正交。
4. **安全仓内路径，禁用 glob**：所有配置路径必须为干净的仓内相对路径，禁止 glob、绝对路径、`..` 与符号链接逃逸。
5. **Hook 输出硬预算**：`cantus context` 的紧凑输出严格保证最终 stdout `<= 20 行` 且 `<= 1,536 字节`（多行字段自动压平）。

---

## 4. 对外 CLI 契约

| 命令 | 定位 | 退出码 / 输出契约 |
|---|---|---|
| `cantus init [--name] [--force]` | 幂等初始化 `cantus.toml`、`.cantus/taste.md`、`docs/00-cantus.md` | 幂等，不覆盖已有文件 |
| `cantus check [--base <ref>] [--strict] [--json]` | 全量/增量契约、拓扑、跨语言禁令、`docs/research/*.md`、漂移与未映射检查 | 通过 `0`；硬错误 `1`；`--strict` 未映射变动 `2` |
| `cantus verify [--only <id>] [--required-only] [--json]` | 顺序执行 `[[verifier]]` 并输出结构化耗时与状态 | 必选项全过 `0`；任一 `required = true` 失败 `1` |
| `cantus context [--for-path <p>] [--stdin-hook] [--format hook\|json] [--hook-host plain\|claude\|cursor] [--no-global]` | 按路径召回契约摘要、不变量、禁令与合并偏好 | `plain` ≤ 20 行 / ≤ 1536 字节；未命中静默 |
| `cantus show <ID> [--json]` | 查看完整契约文档 | 仓内安全路径读取 |
| `cantus map [--base <ref>] [--no-global] [--json]` | 终端一屏总览项目健康度、契约树、拓扑与偏好 | 人类审阅 / JSON 导出 |
| `cantus taste add\|list` | 原子追加或查看仓库 / `--global` 全局偏好规则 | 纯文本原子落盘，幂等去重 |
| `cantus hook install --host claude\|cursor\|codex [--dry-run]` | 幂等合并宿主 Hook 并同步 `.agents/skills/cantus/SKILL.md` | 保留用户已有配置 |
