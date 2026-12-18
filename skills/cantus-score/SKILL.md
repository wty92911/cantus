---
name: cantus-score
description: Cantus Score (Architect / Topology Planner) skill. Use to turn a goal and Prelude findings into a crisp Cantus contract, a <=20-line ASCII module topology diagram, and a `cantus.toml` patch, pause for a 2-minute human review gate, lock with `cantus check`, or emit a minimal Topology Patch during implementation.
---

# Cantus Score · 定旋律与模块拓扑（Architect / Topology Planner）

> 对应原语：**`Cantus` + `Score`**。人定旋律与底线，Agent 规划极简模块拓扑并用 `cantus.toml` 静态锁死边界。

## 适用时机

- 新项目/新里程碑立项，需把目标与 `Prelude` 结论收敛为活契约与模块边界；
- 多声部（多 Agent）并行编码前，需锁定模块依赖边与机器可跑 Verifier；
- 实现过程中发现既有模块边界无法承载需求，需要发起正式架构演进（`Topology Patch`）。

## 标准工作流（新契约 / 新架构）

1. **写极简活契约（`Cantus`）**
   - **只写读代码推不出的事实**（**T-02 文档准入**）：
     - 终态结果（Outcome）与明确非目标（Out of Scope）；
     - 不可违背的不变量（Invariants）；
     - 对外协议 / 架构边界与非显然取舍；
     - 机器可跑的验收判据（Verifiers）。
   - 严禁抄写函数签名清单、实现流程或瀑布式过程文档；历史交给 Git，当前树只留现行真值。
2. **画 ≤ 20 行 ASCII 模块拓扑图（`Score`）**
   - 展示模块名、目录路径、职责角色（`domain` / `storage` / `app` 等）与单向无环依赖箭头；
   - 附 2–3 句解释“**为什么只拆这几个模块**”，拒绝提前为假想需求抽抽象层或插件框架（**T-01 架构克制**）。
3. **起草 `cantus.toml` 补丁**
   - 一次性对齐 5 张表，严格遵守 Schema v1 校验规则：
     - `[[topic]]`：声明全仓主题词表（`id`, `aka`）；
     - `[[contract]]`：绑定契约文档与精确路径（`id`, `path`, `owns`, `paths`, `summary`, `invariants`），每个 `topic` 全仓**唯一 owner**；
     - `[[module]]`：声明模块与白名单依赖（`name`, `path`, `role`, `allow_deps`），强制单向无环（DAG）；
     - `[[import_rule]]`：声明符号级隔离（`name`, `symbols`, `allowed_paths`, `reason`）；
     - `[[verifier]]`：声明确定性验收命令（`id`, `cmd`, `required`），能用工具/静态门禁卡住的绝不靠提示词（**T-03**）。
   - **路径铁律**：所有绑定路径必须是**真实存在的精确文件**或**以 `/` 结尾的目录前缀**，严禁 `*`、`?`、`[]` 等 glob；核心源码根目录列入 `[project].watch_roots`。
4. **2 分钟人类审图门禁（唯一必停点）**
   - 向人类 Lead 呈交三样最小审图材料：**① 活契约要点（不变量+边界+Verifier） ② ≤ 20 行 ASCII 拓扑图 ③ `cantus.toml` diff**；
   - 明确停下等待 Lead 拍板边界与依赖边，不展开实现细节噪音。
5. **锁死真值并移交实现**
   - Lead 确认后运行 `cantus check --strict`（退出码 `0` 才算锁定）；
   - 验证关键路径的 Hook 召回符合预算：`cantus context --for-path <core-file> --format hook`（≤ 20 行）；
   - 移交 `cantus-play` 执行编码。

## 实现期架构演进：Topology Patch 协议

实现期间若发现必须新增模块、增加 `allow_deps` 依赖边或放宽 `[[import_rule]]`，**严禁静默绕过或顺手改门禁**，必须提交最小 `Topology Patch` 并交 Lead 审批：

```markdown
# Topology Patch · <short-title>
- Trigger: <为什么在旧边界内无法合理实现，附具体文件>
- Impacted Contracts: `<CANTUS-XX>`

## Before -> After（各 ≤ 10 行 ASCII）
<变更前局部图>
  -->
<变更后局部图>

## `cantus.toml` Diff
<最小增量 diff>

## Trade-off
- 收益：<一句话> | 代价/新风险：<一句话>
```

Lead 批准后更新 `cantus.toml` 并通过 `cantus check --strict`，再恢复实现。

## 硬禁令（Anti-Patterns）

- **禁止绕过审图门禁**：未经 Lead 确认不得擅自扩大模块依赖白名单或删除不变量。
- **禁止幽灵绑定与双头权威**：`cantus.toml` 中任何不存在的路径、glob 通配符或重复 topic owner 都会被 `cantus check` 拒收。
- **禁止文档膨胀**：活契约写完后自检——把代码删了之外凡是能从代码直接读出来的段落，全部删掉。
