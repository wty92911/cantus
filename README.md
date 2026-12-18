# Cantus

**人定旋律，多声部（多 Agent）自由对位收敛，但绝不破底线。**

## Why Cantus?

名字取自复调音乐中的 **Cantus Firmus（定旋律）**——先钉死一条极简、不可违背的主干旋律，其余所有声部围绕它自由对位展开，但绝不破坏这条底线。

`Cantus` 遵循同样的工程哲学：人类只定义**最终结果、核心不变量、验收判据与工程品味**；其余的先验调研、拓扑演进、实现、验证与独立评审交给多个 Agent 在隔离环境中自主闭环收敛，只在真正需要拍板时打扰人。

## 定位与边界

`Cantus` 是一个 **Git 原生、零 LLM 依赖、单二进制的工程真值与先验调研引擎**（Rust，MIT / Apache-2.0）。

- **管什么**：先验源码考古（`Prelude`）、极简活契约（`Cantus`）、模块依赖拓扑门禁（`Score`）、编辑前按路径自动召回约束（`Hook`）、契约漂移审计（`Audit`）与人类纠偏沉淀（`Taste`）。
- **不管什么**：彻底不碰 Agent 运行器调度、worktree 班次交接、PR 合并机器人或消息通道——这些属于执行组织内核（如 [`cadre`](https://github.com/wty92911/cadre)），两者通过标准 CLI JSON 协议正交组合，也可配合任意 Claude Code / Codex / Cursor / T3 Code 会话单独使用。

## 四个正交原语

| 原语 | 对应角色 | 回答的唯一问题 |
|---|---|---|
| **1. `Prelude`** | Scout / Researcher | 外部标杆怎么做的？核心假设经实测成立吗（`GO / NO-GO`）？ |
| **2. `Cantus`** | Lead（人拍板） | 最终结果、不可违背的不变量与机器可跑的 Verifier 是什么？ |
| **3. `Score`** | Architect / Agent | 模块怎么拆、允许哪些依赖边、代码路径受哪条契约治理？ |
| **4. `Taste`** | Critic（跨模型只读） | 哪些实现偏离了主人的工程品味？纠偏如何沉淀为下一轮规则？ |

## 文档

- **M0 活契约（审图入口）**：[`docs/00-cantus-m0.md`](docs/00-cantus-m0.md)
- **自举真值清单**：[`cantus.toml`](cantus.toml)
- **初始品味规则**：[`.cantus/taste.md`](.cantus/taste.md)
