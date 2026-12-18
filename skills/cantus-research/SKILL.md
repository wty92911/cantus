---
name: cantus-research
description: Pre-implementation research and time-boxed Spike skill for Cantus. Use to mount pinned upstream repositories under `.vendors/`, read real source code, produce 1-page Study (`Adopted/Avoided`) or Spike (`GO/NO-GO`) cards, and verify completion via `cantus research verify`.
---

# Cantus Research · 前置调研与 Spike 验证

在进入陌生领域、参考业界标杆或押注关键技术假设前，先用一手源码和可运行实测锁定事实，避免沿着错误假设直接写代码（**T-04 先证后干**）。

## 执行步骤

1. **挂载参考源码并创建卡片**
   - 源码调研（Study）：
     ```bash
     cantus research study <slug> --vendor <git-url> [--ref <tag-or-sha>]
     ```
   - 假设验证（Spike，限时 15 分钟）：
     ```bash
     cantus research spike <slug> [--vendor <git-url>]
     ```
2. **产出可核验的 1 页证据**
   - **Study** 必须读真实源码并填满：引用精确的 `path:line`、明确写出 **Adopted（借鉴什么）** 与 **Avoided（刻意避开什么）**。
   - **Spike** 必须跑通最小可复现命令并贴出真实实测指标，给出明确二选一结论：`Decision: GO` 或 `Decision: NO-GO`。
3. **通过完成门禁**
   ```bash
   cantus research verify <docs/research/card.md>
   ```
   禁止把残留 `TBD` 或 `<...>` 占位符的空白模板当作调研完成。

## 纪律

- 只引用 `.vendors/` 中的真实行号，不凭记忆编造上游 API；
- 调研卡片控制在 1 页左右，只留直接支撑下一步决策的结论，不写成冗长重构设计稿。
