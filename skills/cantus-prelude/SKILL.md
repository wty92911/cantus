---
name: cantus-prelude
description: Cantus Prelude (Scout / Researcher) skill. Use before designing or coding in an unfamiliar domain, when upstream prior art exists, or when key technical/performance assumptions need a <=15-minute runnable Spike (GO / NO-GO) via `cantus prelude study|spike`.
---

# Cantus Prelude · 先验调研与 Spike（Scout / Researcher）

> 对应原语：**`Prelude`**。回答唯一问题：**外部标杆怎么做的？核心假设经实测成立吗（`GO / NO-GO`）？**

## 适用时机

- 进入陌生技术域、新协议、新依赖选型，或存在值得借鉴的成熟开源/内部标杆仓；
- 架构方案依赖尚未验证的性能、兼容性或集成假设；
- 用户要求“先调研 / 源码考古 / 跑个 Spike / 看看标杆怎么实现”。

## 标准工作流

1. **挂载隔离上游并建卡**
   - 源码考古：`cantus prelude study <slug> [--vendor <url>]`
   - 假设验证：`cantus prelude spike <slug> [--vendor <url>]`
   - 上游仓库以 pinned commit SHA 隔离挂载在 `.vendors/`（不污染主仓 git 提交，不拷贝上游代码进主仓）。
2. **Study：读一手真实源码**
   - 直接阅读 `.vendors/<repo>` 的入口、核心数据结构、边界处理与测试；
   - 提取“**采用什么（Adopted）**”与“**刻意避开什么（Avoided）**”，每条结论必须附精确 `repo@<sha>:<file>:<line>` 证据。
3. **Spike：≤ 15 分钟可运行实证**
   - 针对最危险的 1–2 个核心假设，写最小可执行验证（临时目录、最小测试或单文件基准脚本）；
   - 真实运行并记录**可复现命令 + 实测数字**（延迟、内存、吞吐、退出码或真实输出）；
   - 得出明确裁决 **`GO`** 或 **`NO-GO`**，测完立即清理临时脚手架（遵守 `.cantus/taste.md` **T-05 纯减法**）。
4. **交付 1 页决策卡**
   - 输出控制在 1 页以内，直接作为下游 `cantus-score`（架构与契约设计）的输入，然后收手。

## 1 页决策卡格式

### Study 卡片
```markdown
# Prelude Study · <slug>
- Source: `<url>@<short-sha>` (mounted at `.vendors/<name>`)
- Question: <一句话核心问题>

## Adopted（借鉴）
- <设计点> — 依据：`<repo>:<file>:<line>`；适配本项目原因：<一句话>

## Avoided（避坑）
- <反模式或过度设计> — 依据：`<repo>:<file>:<line>`；不采用原因：<一句话>

## Input to Score
- <给 `cantus-score` 的 2–3 条硬约束或边界建议>
```

### Spike 卡片
```markdown
# Prelude Spike · <slug>
- Hypothesis: <待验证的核心假设>
- Verdict: `GO` | `NO-GO`

## Runnable Evidence（≤ 15 min 实证）
- Command: `<可复现命令>`
- Measured: `<实测指标：延迟 / 吞吐 / 内存 / 退出码>`

## Decision & Next Step
- <为何 GO/NO-GO；若 NO-GO，给出具体替代方向>
```

## 硬禁令（Anti-Patterns）

- **禁止凭记忆盲猜**：有上游标杆或本地 `.vendors/` 源码时，必须读一手代码并标 `file:line`（**T-04 先证后干**）。
- **禁止写成 10 页重设计方案**：调研不是全量设计文档，也不得把源码抄成自然语言伪代码（**T-02 文档准入**）。
- **禁止无实证 Spike**：没有真实运行命令、实测数字和明确 `GO / NO-GO` 结论的 Spike 视为未完成。
- **禁止污染主仓**：不得把 `.vendors/` 源码或临时 Spike 脚手架混入主仓业务代码提交。
