# CANTUS-02 · 人类项目总览与工程偏好账本

> 父契约：`CANTUS-00`（[`docs/00-cantus-m0.md`](00-cantus-m0.md)） · 依赖：`CANTUS-01` · 治理范围：`crates/cantus-taste/`、`crates/cantus-cli/src/commands/view.rs`

## 1. 设计目标

对于人类负责人，最终并不关心 Agent 中间怎么拆分任务、跑了多少轮试错（那是 `cadre` 的职责）；人类需要的是**随时花 3 分钟从 `Cantus` 看穿整座项目的规矩、架构、边界、品味和最近演进**。

## 2. 人类总览边界（`cantus map` & `cantus view`）

- **`cantus map`**：终端一屏纯文本总览，按顺序展示项目健康度、父子契约树、模块依赖与导入/跨语言模式禁令、合并偏好摘要（标注 `repo`/`global` 来源，支持 `--no-global`）、调研 `GO/NO-GO` 结论以及最近动过规矩/架构的 Git 提交。
- **`cantus view`**：生成**零服务器、零 CDN、单文件响应式静态 HTML**（默认 `.cantus/overview.html`，不提交进 Git），手机与电脑直接打开即可审阅：
  - 简洁分层 SVG 模块依赖图与 `import_rule` / `pattern_rule` 门禁标签（拒绝高噪音蜘蛛网）；
  - 可展开阅读正文的父子契约树；
  - 标注 `repo` / `global` 来源的工程偏好与前置调研结论卡（支持 `--no-global`）；
  - 规矩与架构变更时间线。
- **安全不变量**：所有进入 HTML 与 SVG 的仓库文本、路径、提交信息必须经过严格 HTML 转义，杜绝本地 XSS。

## 3. 工程偏好账本与全局继承边界（`cantus-taste`）

- `cantus-taste` 是全仓唯一允许依赖 `rusqlite` 的 crate。
- `promote` 与 `add`（含 `--global` 全局偏好）全程在 SQLite `BEGIN IMMEDIATE` 跨进程写锁内执行，先校验输入与来源条目、记录 `taste_promotions` 审计行、原子写回 `taste.md` 再提交事务，并支持对已落盘相同规则幂等恢复，避免并发写丢规则。
- 全局个人偏好默认读取 `~/.config/cantus/taste.md`（可用 `CANTUS_GLOBAL_TASTE` 覆盖或设为空关闭），与仓库 `.cantus/taste.md` 合并时按 `(category, statement)` 去重且仓库规则优先覆盖全局规则。
