# CANTUS-00 · M0 定旋律（活契约草案 · 待 Lead 审图拍板）

> **本页只写读代码推不出的东西**：终态边界、模块拓扑、不可违背的不变量、对外 CLI / `cadre` 咬合契约，以及机器可跑的验收判据。

---

## 1. M0 终态目标

交付一个零运行时依赖的 Rust 单二进制 `cantus` 与一套宿主无关的通用 Skill / Hook 包（Claude Code / Codex / Cursor / T3 Code / `cadre`）：

1. **真值与拓扑门禁（`cantus check`）**：`< 100 ms` 静态校验 `cantus.toml`——路径存在性、主题唯一性、Rust workspace/源码依赖边合法性、符号 `import_rule` 隔离、以及基于 `git diff` 的变更影响面与 `unmapped_changes`；
2. **零自律路径召回（`cantus context` + `PreToolUse` Hook）**：Agent 编辑任何文件前，由 Hook 自动调用 `cantus context --for-path <file> --format hook`，返回 ≤ 20 行精准约束（命中的契约摘要、不变量、所属模块允许依赖与相关品味条目），彻底杜绝全量文档污染上下文；
3. **先验调研原语（`cantus prelude`）**：一键将上游参考仓库隔离挂载到 `.vendors/`（不污染主仓库提交），生成结构化的 `Study`（源码考古）或 `Spike`（强制带可运行验证与 `GO / NO-GO` 结论）卡片；
4. **品味捕获与蒸馏底座（`cantus taste`）**：本地 SQLite 记录人类每一次驳回/纠偏四元组 `(scope, ai_proposal, human_decision, reason)`，提供待蒸馏素材导出与确认收编回 `.cantus/taste.md` 的闭环，供跨模型只读 Critic 消费，替代看不过来的 L2 汇报流。

---

## 2. 模块拓扑（Score · 3 Crate 极简骨架）

```text
                      ┌─────────────────────────────────────────┐
                      │           crates/cantus-cli             │
                      │  • clap CLI + --json / --format hook    │
                      │  • git diff 影响面扫描 & unmapped 检测  │
                      │  • prelude (.vendors 挂载与模板生成)     │
                      │  • hook install (Claude/Cursor/Codex)   │
                      └──────────────┬───────────────┬──────────┘
                                     │               │
                      ┌──────────────▼─────┐   ┌─────▼─────────────────┐
                      │ crates/cantus-core │◀──│  crates/cantus-taste  │
                      │ (纯内存 · 零IO依赖) │   │  (唯一允许 rusqlite)  │
                      │ • cantus.toml 解析  │   │  • 纠偏四元组账本     │
                      │ • 路径/主题唯一校验 │   │  • 聚类/待蒸馏导出    │
                      │ • 拓扑边与符号门禁  │   │  • taste.md 原子收编  │
                      │ • ≤20行上下文编译器 │   └───────────────────────┘
                      └────────────────────┘
```

**为什么只拆 3 个 crate**：
- `cantus-core` 零数据库、零子进程，所有门禁算法与上下文编译可做毫秒级纯内存单测和负向注入测试；
- `cantus-taste` 独占 `rusqlite`（由 `cantus.toml` 的 `sqlite-only-in-taste` 锁死）；
- `cantus-cli` 负责全部外部边界（CLI、Git、文件系统、Hook 生成）。

---

## 3. 不可违背的不变量（Cantus Firmus）

1. **内核零 LLM 依赖**：不内嵌模型调用、不花 token、不依赖外部在线服务；所有智能步骤（读源码写 Study、聚类提炼 Taste、跨模型 Critic 盲审）通过标准 JSON CLI + Skill 交给宿主 Agent。
2. **Git 即历史，当前树只存现行真值**：只保留 4 个正交原语（`Prelude`、`Cantus`、`Score`、`Taste`），拒绝 10 类重型瀑布文档和决策流水账。
3. **不越界做调度**：永不内置 runner、worktree 管理器、班次交接或 PR 机器人，与 `cadre` 严格保持正交。
4. **精确路径，禁用脆弱 glob**：路径绑定必须精确命中文件或 `/` 结尾的目录前缀，且 `cantus check` 强校验路径物理存在，消灭幽灵绑定。
5. **Hook 输出硬预算**：`cantus context --for-path <file> --format hook` 单次输出严格封顶（默认 ≤ 20 行 / ≤ 1.5 KB），超限时按路径特异度截断并给出 `cantus show <ID>` 按需深读指令。

---

## 4. 对外 CLI 与 `cadre` 咬合契约

| 命令 | 定位 | 退出码 / 输出契约 | 与 `cadre` 的咬合点 |
|---|---|---|---|
| `cantus init` | 初始化 `cantus.toml`、`.cantus/taste.md` 与通用 Skills | 幂等，不覆盖已有真值 | 新建项目起步 |
| `cantus check [--base <sha>] [--strict] [--json]` | 全量/增量真值校验 + 依赖拓扑门禁 + `unmapped_changes` | 通过 `0`；存在硬错误（断链/双 Owner/违规依赖）返回 `1`；`--strict` 下存在未映射核心变动返回 `2` | 直接挂入 `cadre` 的 `VER-9` 凭证命令 |
| `cantus context --for-path <p> [--format hook\|json]` | 精确召回治理该路径的契约摘要、不变量、模块依赖白名单与品味规则 | `hook` 模式 ≤ 20 行极简文本；未命中静默输出空 | ① 接 `PreToolUse` Hook；② 喂给 `cadre-packet` 交接包 |
| `cantus prelude study\|spike <slug> [--vendor <url>]` | 挂载 `.vendors/` 源码（pinned SHA）并落盘 1 页调研/Spike 卡片 | 卡片必须包含 `Adopted / Avoided` 或 `GO / NO-GO` 实测证据段 | `cadre` 探索型目标的标准产出物 |
| `cantus taste record\|list\|distill\|promote` | 记录人工纠偏四元组、导出待提炼集群、一键将规则收编入 `taste.md` | SQLite 持久化 + `taste.md` 原子更新 | 接 `cadre` / `fishbone` 驳回与纠偏回调 |
| `cantus hook install --host claude\|cursor\|codex` | 写入标准 `PreToolUse` Hook 配置与 `.agents/skills/cantus-*` | 自动探测已有配置，不破坏原设置 | 零侵入接入现有终端与 IDE 宿主 |

---

## 5. M0 机器可跑验收判据（Verifier）

全部 4 项必须由自动化测试和真实命令给出绿色证据，缺一不可：

1. **工程门禁全绿**：`cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` 零警告通过，核心库 `#![forbid(unsafe_code)]`。
2. **自举负向门禁 4/4 命中**：在隔离临时夹具上对 `cantus` 自身规则故意注入 4 类破坏——① 删除被绑定路径、② 制造双 Owner 主题、③ `cantus-core` 违规引用 `rusqlite` 或反向依赖 `cantus-cli`、④ 在 `crates/` 下新增未映射源码文件——`cantus check --strict` 必须 **4/4 精准报错并返回非零退出码**。
3. **Hook 延迟与预算实测**：`cantus context --for-path crates/cantus-core/src/lib.rs --format hook` 单次冷启动耗时 **`< 50 ms`**，输出行数 **`<= 20 行`** 且精准包含 `CANTUS-00` 核心不变量与 `cantus-core` 零依赖约束。
4. **端到端联调闭环**：在本机真实跑通 `cantus prelude spike`、`cantus taste record -> distill -> promote` 写入 `.cantus/taste.md`，以及与 `/Users/terrytywang/Projects/cadre` 的一次 CLI 组合校验演示（`cadre` 可直接消费 `cantus check --json` 与 `cantus context --json`）。
