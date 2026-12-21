# CANTUS-00 · M0 工程契约

> **本页只写读代码推不出的内容**：终态边界、模块拓扑、不可违背的不变量、对外 CLI 与 `cadre` 集成契约，以及机器可跑的验收判据。

---

## 1. M0 终态目标

交付一个零运行时依赖的 Rust 单二进制 `cantus` 与 4 套宿主无关的通用 Agent 技能（Claude Code / Codex / Cursor / T3 Code / `cadre`）：

1. **静态真值与跨语言依赖/模式门禁（`cantus check`）**：`< 100 ms` 校验 `cantus.toml`——路径存在性、主题唯一性、工作区模块依赖边与环检测、包与源码级 `[[import_rule]]` 隔离、跨语言（`.rs`/`.swift`/`.ts`/`.tsx`/`.go`/`.py` 等）字面/正则 `[[pattern_rule]]` 禁令，以及基于 `git diff` 的影响面、`contract_drift` 契约新鲜度非阻断提醒与 `unmapped_changes`（含 rename 源路径）；
2. **一键验收门禁（`cantus verify`）**：按声明顺序执行 `cantus.toml` 中的 `[[verifier]]`，支持 `--json`、`--only <id>`、`--required-only`，消除 `Makefile` 与清单命令重复维护；
3. **编辑前自动约束注入（`cantus context` + `cantus hook install`）**：按宿主协议（Claude Code `PreToolUse` JSON / Cursor `preToolUse` JSON / 终端纯文本）在 `< 50 ms` 内返回 `<= 20 行 / <= 1,536 字节` 的精简约束（含适用 `pattern_rule` 与合并后的 `repo`/`global` 偏好规则），不靠 Agent 自律，也不塞入全量文档；
4. **前置调研与 Spike 验证（`cantus research`）**：将参考仓库安全隔离挂载到 `.vendors/`（校验独立 Git 顶层与 origin，绝不误操作主仓库），生成 1 页 `Study` / `Spike` 卡片，并通过 `cantus research verify` 校验已完成卡片含实测数据与 `GO / NO-GO` 结论；
5. **工程偏好账本与全局继承（`cantus taste`）**：支持继承 `~/.config/cantus/taste.md`（`CANTUS_GLOBAL_TASTE` 覆盖 / `--no-global` 关闭）；提供 `taste add` 一行写入仓库或 `--global` 全局规则，同时保留 SQLite（WAL + 跨进程写锁事务）`record -> distill -> promote` 完整流程。

---

## 2. 模块依赖拓扑（3 Crate 极简结构）

```text
                      ┌─────────────────────────────────────────┐
                      │           crates/cantus-cli             │
                      │  • clap CLI + JSON / 宿主 Hook 适配     │
                      │  • git diff 影响面扫描 & unmapped 检测  │
                      │  • research (.vendors 隔离挂载与校验)   │
                      │  • init / hook install (内嵌 4 套技能)  │
                      └──────────────┬───────────────┬──────────┘
                                     │               │
                      ┌──────────────▼─────┐   ┌─────▼─────────────────┐
                      │ crates/cantus-core │◀──│  crates/cantus-taste  │
                      │ (纯内存 · 零IO依赖) │   │  (唯一允许 rusqlite)  │
                      │ • cantus.toml 解析  │   │  • 纠偏四元组账本     │
                      │ • 路径/主题唯一校验 │   │  • 聚类与待提炼导出   │
                      │ • 拓扑边与导入门禁  │   │  • taste.md 原子写入  │
                      │ • 精简上下文编译器  │   └───────────────────────┘
                      └────────────────────┘
```

**只拆 3 个 crate 的理由**：
- `cantus-core` 零数据库、零文件系统、零子进程，所有校验与上下文编译可做毫秒级纯内存单测；
- `cantus-taste` 独占 `rusqlite`（由 `cantus.toml` 的 `sqlite-only-in-taste` 同时在 `Cargo.toml` 和源码层锁死）；
- `cantus-cli` 负责全部外部边界（CLI、Git、文件系统、宿主 Hook 配置）。

---

## 3. 不可违背的不变量

1. **内核零 LLM 与网络依赖**：不内嵌模型调用、不花 token、不依赖外部在线服务；所有智能推理步骤通过标准 JSON CLI + Skill 交给宿主 Agent。
2. **Git 即历史，当前树只存现行真值**：只保留 4 个核心概念（Research、Contract、Module/Import Rules、Taste），拒绝多头文档与过程流水账。
3. **不越界做调度**：永不内置 runner、worktree 调度器、班次交接或 PR 机器人，与 `cadre` 严格保持正交。
4. **安全仓内路径，禁用 glob**：所有配置路径必须为干净的仓内相对路径，禁止 glob、绝对路径、`..` 与符号链接逃逸，且 `cantus check` 校验存在性。
5. **Hook 输出硬预算**：`cantus context` 的紧凑输出严格保证最终 stdout `<= 20 行` 且 `<= 1,536 字节`（多行字段自动压平），超限时给出 `cantus show <ID>` 按需深读提示。

---

## 4. 对外 CLI 与 `cadre` 集成契约

| 命令 | 定位 | 退出码 / 输出契约 | 与 `cadre` 的咬合点 |
|---|---|---|---|
| `cantus init [--name] [--profile solo\|team] [--force]` | 幂等初始化治理骨架；`team`（默认）含完整骨架与 4 套技能，`solo` 精简低仪式感且可平滑升级 | 幂等，不覆盖已有文件 | 新建项目起步 |
| `cantus check [--base <ref>] [--strict] [--json]` | 全量/增量契约校验 + 拓扑/导入/跨语言 `pattern_rule` 门禁 + `contract_drift` 软提醒 + `unmapped_changes` | 通过 `0`；存在硬错误 `1`；`--strict` 存在未映射变动 `2` | 直接挂入 `cadre` 的 `VER-9` 凭证命令 |
| `cantus verify [--only <id>] [--required-only] [--json]` | 按顺序执行 `cantus.toml` 中的 `[[verifier]]` 并输出结构化耗时与状态 | 所有必选 verifier 通过 `0`；任一 `required = true` 失败 `1` | 单一验收命令源 |
| `cantus context [--for-path <p>] [--stdin-hook] [--format hook\|json] [--hook-host plain\|claude\|cursor] [--no-global]` | 精确召回治理该路径的契约摘要、不变量、依赖/模式禁令与合并偏好规则 | `plain` ≤ 20 行 / ≤ 1536 字节；`claude`/`cursor` 输出宿主标准 JSON 注入字段；未命中静默 | ① 接编辑前 Hook；② 喂给 `cadre-packet` 交接包 |
| `cantus show <ID> [--json]` | 查看完整契约文档 | 仓内安全路径读取，打印元数据与正文 | Agent 按需深读 |
| `cantus research study\|spike <slug> [--vendor <url>] [--ref <ref>]` & `cantus research verify <file>` | 隔离挂载 `.vendors/` 生成 1 页调研卡片，并校验已完成卡片非空且有明确 `GO / NO-GO` 证据 | 校验通过 `0`，残留占位符或缺少实测结论返回非零 | `cadre` 探索型目标的标准产出物与门禁 |
| `cantus taste record\|list\|distill\|promote\|add` | 记录纠偏、聚类提炼或一步写入仓库/`--global` 全局偏好规则 | SQLite 写锁事务 + 原子落盘 | 接驳回与纠偏回调 |
| `cantus hook install --host claude\|cursor\|codex [--dry-run]` | 幂等合并宿主 Hook 配置并同步 4 套通用技能到 `.agents/skills/` | 保留用户已有配置；Codex 明确以 `.agents/skills/` 方式接入 | 零侵入接入现有宿主 |

---

## 5. M0 机器可跑验收判据（Verifier）

1. **工程门禁全绿**：`cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` 零警告通过，核心库 `#![forbid(unsafe_code)]`。
2. **真实自举负向门禁 4/4 命中**：直接基于真实 `cantus.toml` 注入 4 类破坏——① 删除被绑定路径、② 制造双 Owner 主题、③ `cantus-core` 违规引用或 `Cargo.toml` 声明 `rusqlite`/反向依赖、④ 在 `crates/` 下新增未登记目录文件——`cantus check --strict` 必须 **4/4 精准报错并返回预期退出码（1 / 1 / 1 / 2）**。
3. **Hook 延迟、宿主协议与预算实测**：`cantus context` 冷启动 `< 50 ms`，`plain` 原始 stdout `<= 20 行 / <= 1,536 字节`，`claude` / `cursor` 宿主模式输出合法 JSON 注入结构。
4. **端到端闭环与真实 Spike 证据**：实测跑通 `taste record -> distill -> promote -> context`、并发 `promote` 不丢规则，且 `cantus research verify docs/research/spike-hook-latency.md` 校验通过。
