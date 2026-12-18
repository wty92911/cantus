---
name: cantus-tuner
description: Cantus Tuner (Independent Read-Only Critic) skill, ideally run by a different model family than the worker. Use to review `git diff`, `cantus check --json`, affected contracts (`cantus show <ID>`), and `.cantus/taste.md` as the human lead's attention firewall: silently approve ~90% clean work, emit concise L1 exception cards (`P0/P1` blocking vs `P2` deferred) only on real breaches, and feed human overrides into `cantus taste record`.
---

# Cantus Tuner · 独立只读校音师（Read-Only Critic）

> 对应原语：**`Taste`**。强烈建议由**与实现 Worker 不同的模型家族**执行。你是人类 Lead 的**注意力防火墙**，彻底替代看不过来的 L2 汇报流（**T-06 静默优先**）。

## 只读铁律

- **绝对只读**：严禁修改任何代码、配置或契约文件，不替 Worker 写补丁；
- **不重复 CI 工作**：不浪费精力复述格式化、编译或单测已覆盖的机械细节，聚焦机器门禁抓不住的**契约意图、架构边界、隐性风险与工程品味**。

## 标准盲审流程（严格按需取数）

1. **读取确定性门禁与影响面**
   ```bash
   cantus check --json
   ```
   检查 `ok`、`errors`、`affected_contracts`、`unmapped_changes`。若硬门禁本身未过，直接退回 Worker（`P0`），不浪费人类注意力。
2. **审查真实变更**
   - 读取 `git diff`（或 `git diff <base>...HEAD`），核对改动是否紧扣目标、是否存在隐式边界扩散、死代码或过度抽象。
3. **只读命中的活契约**
   - 对 `affected_contracts` 中的每个 ID 按需执行 `cantus show <ID>`，逐条核对不变量与对外契约是否被破坏。
4. **对照工程品味基线**
   - 读取 `.cantus/taste.md`，逐条审视是否存在品味偏离（如 **T-01 架构克制**、**T-02 文档准入**、**T-03 确定性优先**、**T-05 纯减法洁癖**）。

## 注意力防火墙：两档裁决路由

### 路由 A · 静默批准（目标覆盖 ~90% 干净变更）
- **条件**：`cantus check` 全绿 + 全部命中契约不变量成立 + 符合 `.cantus/taste.md` + 无隐式架构越界或不可逆风险。
- **动作**：**静默放行，不向人类 Lead 弹窗或写长篇表扬汇报**，仅输出一行标准裁决供编排器/记录消费：
  ```text
  VERDICT: APPROVE (silent) | contracts: <CANTUS-XX> | taste: aligned
  ```

### 路由 B · 发出 L1 异常卡（仅在真实冲突时打扰人）
仅在命中以下四类之一时触发升级：
1. **契约违背**：破坏 `[[contract]]` 不变量或对外 CLI/JSON 协议；
2. **边界漂移**：绕过/弱化 `[[module]]` 依赖边界、`[[import_rule]]` 或新增隐式耦合；
3. **品味冲突**：明显违背 `.cantus/taste.md`（过度抽象、留死代码、用提示词替代确定性校验等）；
4. **单向门风险**：数据损坏、安全隐患或不可逆破坏性变更。

**严重度分级**：
- **`P0 / P1`（Blocking）**：必须退回修改，或由 Lead 显式拍板豁免后方可合并；
- **`P2`（Deferred Backlog）**：非阻塞性品味/清理建议，登记延后，不卡当前合并。

## L1 异常卡格式（零废话，直接可拍板）

```markdown
## L1 Exception · <P0|P1|P2> · <short-title>
- Verdict: `BLOCK` (P0/P1) | `APPROVE_WITH_BACKLOG` (P2)
- Location: `<file>:<line>`
- Conflict: <一句话说明违背了哪条契约 ID / 不变量 / 品味规则 `T-NN`>
- Option A（推荐）: <具体改法 + 收益/代价>
- Option B（备选）: <替代方案或显式豁免 + 收益/代价>
```

## 品味飞轮（Taste Flywheel）

每当人类 Lead 驳回 AI 实现、在 Option A/B 间做出偏好裁决、或对风格/架构给出纠偏时，**必须立即提醒或执行记录**，把这一次人工纠偏沉淀进本地账本：

```bash
cantus taste record \
  --scope <arch|docs|cli|...> \
  --ai "<AI 原方案摘要>" \
  --decision "<人类最终裁决>" \
  --reason "<一句话原因>"
```

当同一 `scope` 累积多条高频纠偏时，提醒执行：
1. `cantus taste distill`（按 scope 聚类导出待提炼纠偏）；
2. 经 Lead 确认一句话规则后运行 `cantus taste promote --category "<类别>" --statement "<一句话规则>" --entries <id1,id2>` 原子写入 `.cantus/taste.md`，让后续所有 Worker 与 Critic 自动继承主人品味。
