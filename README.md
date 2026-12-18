# Cantus

**人定边界与结果，多 Agent 自主收敛，只在真正需要拍板时打扰人。**

## 为什么叫 Cantus？

名字灵感来自复调音乐中的 **Cantus Firmus**——先定一条极简、不可违背的主干，其余部分围绕它自由展开但不破底线。在日常使用与文档中，项目只使用直白、通用的工程术语（契约、调研、架构、偏好、门禁），不堆砌隐喻。

## 定位与边界

`Cantus` 是一个 **Git 原生、零 LLM 依赖、单二进制的工程真值与人类项目总览 CLI**（Rust，MIT / Apache-2.0）。

- **管什么**：前置调研与 Spike 验证（`research`）、父子活契约树（`cantus.toml` + `docs/`）、模块依赖与导入隔离门禁（`check`）、编辑前按路径自动注入精简约束（`context` + `hook`）、人类 3 分钟看透项目的终端与单文件 HTML 总览（`map` / `view`），以及人类纠偏规则沉淀（`taste`）。
- **不管什么**：不碰 Agent 运行器调度、worktree 班次交接、PR 合并机器人或消息通道——这些属于执行组织内核（如 [`cadre`](https://github.com/wty92911/cadre)），两者通过标准 JSON CLI 正交组合，也可配合任意 Claude Code / Codex / Cursor / T3 Code 会话独立使用。

## 四个核心概念

| 概念 | 职责 | 解决什么问题 |
|---|---|---|
| **1. 前置调研（Research）** | 挂载 `.vendors/` 源码考古（Study）或 15 分钟可运行验证（Spike） | 先用实测数据给出 `GO / NO-GO`，防止凭印象盲干 |
| **2. 活契约树（Contracts）** | 只写读代码推不出的不变量、边界与验收判据；支持 `parent`/`depends_on` 双向追踪与单主题唯一 Owner | 避免长篇伪代码 Spec、文档多头矛盾与“改父漏子” |
| **3. 依赖拓扑（Modules & Import Rules）** | 声明模块允许依赖边与包/源码级导入作用域，由 `cantus check` 静态锁边 | 防止多 Agent 并行修改时破坏模块边界 |
| **4. 人类总览与工程偏好（Map / View / Taste）** | `cantus map` 一屏看透项目、`cantus view` 生成零服务器响应式 HTML；`cantus taste` 将纠偏沉淀为 `.cantus/taste.md` | 让负责人随时高效 review 规矩与架构，替代刷屏式汇报 |

## 快速开始

```bash
cargo install --path crates/cantus-cli

# 1. 初始化 cantus.toml、.cantus/taste.md 与 4 套通用技能
cantus init

# 2. 按宿主安装编辑前自动约束注入 Hook（Claude Code / Cursor / Codex）
cantus hook install --host claude

# 3. 3 分钟从人类视角看透项目（终端一屏 / 单文件静态 HTML）
cantus map
cantus view --open

# 4. 校验路径绑定、契约树、模块依赖边界、文档健康与未映射变更
cantus check --strict

# 5. 前置调研与 Spike 证据校验
cantus research spike my-hypothesis
cantus research verify docs/research/spike-my-hypothesis.md

# 6. 记录人工纠偏并提炼为长期偏好规则
cantus taste record --scope arch --ai "提前抽泛型层" --decision "保留具体结构" --reason "目前只有 1 个消费者"
cantus taste distill
cantus taste promote --category "职责边界优先" --statement "出现第 2–3 个真实消费者前不抽泛型层。" --entries 1
```

## 文档

- **总体架构契约（父）**：[`docs/00-cantus-m0.md`](docs/00-cantus-m0.md)
  - **子契约 · 校验与上下文引擎**：[`docs/01-core-validation-and-context.md`](docs/01-core-validation-and-context.md)
  - **子契约 · 人类总览与偏好账本**：[`docs/02-human-overview-and-taste.md`](docs/02-human-overview-and-taste.md)
- **自举真值清单**：[`cantus.toml`](cantus.toml)
- **工程偏好规则**：[`.cantus/taste.md`](.cantus/taste.md)
- **实测 Spike 证据**：[`docs/research/spike-hook-latency.md`](docs/research/spike-hook-latency.md)
