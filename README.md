# Cantus

**人定边界与结果，多 Agent 自主收敛，只在真正需要拍板时打扰人。**

## 为什么叫 Cantus？

名字灵感来自复调音乐中的 **Cantus Firmus**——先定一条极简、不可违背的主干，其余部分围绕它自由展开但不破底线。在日常使用与文档中，项目只使用直白、通用的工程术语（契约、调研、架构、偏好、门禁），不堆砌隐喻。

## 定位与边界

`Cantus` 是一个 **Git 原生、零 LLM 依赖、单二进制的工程真值与人类项目总览 CLI**（Rust，MIT / Apache-2.0）。

- **管什么**：前置调研与 Spike 验证（`research`）、父子活契约树与新鲜度提醒（`cantus.toml` + `docs/`）、模块依赖与跨语言静态导入/模式禁令（`check`）、一键验收执行（`verify`）、编辑前按路径自动注入精简约束（`context` + `hook`）、人类 3 分钟看透项目的终端与单文件 HTML 总览（`map` / `view`），以及支持全局继承与一行快捷沉淀的工程偏好（`taste`）。
- **不管什么**：不碰 Agent 运行器调度、worktree 班次交接、PR 合并机器人或消息通道——这些属于执行组织内核（如 [`cadre`](https://github.com/wty92911/cadre)），两者通过标准 JSON CLI 正交组合，也可配合任意 Claude Code / Codex / Cursor / T3 Code 会话独立使用。

## 四个核心概念

| 概念 | 职责 | 解决什么问题 |
|---|---|---|
| **1. 前置调研（Research）** | 挂载 `.vendors/` 源码考古（Study）或 15 分钟可运行验证（Spike） | 先用实测数据给出 `GO / NO-GO`，防止凭印象盲干 |
| **2. 活契约树（Contracts）** | 只写读代码推不出的不变量、边界与验收判据；支持 `parent`/`depends_on` 双向追踪与单主题唯一 Owner | 避免长篇伪代码 Spec、文档多头矛盾与“改父漏子” |
| **3. 依赖拓扑与跨语言模式禁令（Modules / Import & Pattern Rules）** | 声明模块允许依赖边、多语言导入作用域与字面/正则 `[[pattern_rule]]`，由 `cantus check` 静态锁边 | 防止多 Agent 并行修改越界，把高频软 `taste` 晋升为 `<50ms` 硬门禁 |
| **4. 一键验收、人类总览与工程偏好（Verify / Map / View / Taste）** | `cantus verify` 顺序执行 `[[verifier]]`；`map`/`view` 合并展示全局与仓库 `taste`；`taste add` 一行沉淀规则 | 消除 `Makefile` 重复维护，让负责人高效审阅规矩并跨仓复用个人偏好 |

## 快速开始

```bash
cargo install --path crates/cantus-cli

# 1. 初始化治理骨架（单人 0->1 起步可用 --profile solo，团队/多 Agent 默认 team）
cantus init --profile solo
# 或完整骨架：cantus init

# 2. 按宿主安装编辑前自动约束注入 Hook（Claude Code / Cursor / Codex）
cantus hook install --host claude

# 3. 3 分钟从人类视角看透项目（终端一屏 / 单文件静态 HTML，自动合并 ~/.config/cantus/taste.md）
cantus map
cantus view --open

# 4. 校验路径绑定、契约树、跨语言模式禁令、契约漂移提醒与未映射变更
cantus check --strict

# 5. 一键执行 cantus.toml 中声明的全部 [[verifier]]
cantus verify
cantus verify --required-only --json

# 6. 前置调研与 Spike 证据校验
cantus research spike my-hypothesis
cantus research verify docs/research/spike-my-hypothesis.md

# 7. 一行快捷沉淀偏好规则（仓库或 --global 全局），或走完整 record -> distill -> promote 账本
cantus taste add --category "平实命名" --statement "内部概念与 CLI 子命令一律使用直白工程术语。" --global
cantus taste add --category "界面克制" --statement "桌面端界面保持低饱和极简，不加多余动效。"
```

## 跨语言 `[[pattern_rule]]` 示例

对 `.rs`、`.swift`、`.ts`、`.tsx`、`.go`、`.py` 等源码执行 `<50ms` 零 IO 静态禁令（默认跳过注释、保留字符串字面量）：

```toml
[[pattern_rule]]
name = "no-swiftui-animation"
paths = ["macos/Sources/"]
extensions = ["swift"]
patterns = ["withAnimation"]
allowed_paths = []
reason = "桌面端 UI 禁止隐式/显式 SwiftUI 动画。"

[[pattern_rule]]
name = "no-osascript"
extensions = ["rs", "swift"]
patterns = ["osascript"]
reason = "禁止通过 osascript 驱动系统自动化。"
```

## 下游仓库 GitHub Actions 集成

打 `v*` tag 后，[`.github/workflows/release.yml`](.github/workflows/release.yml) 会自动发布 `cantus-aarch64-apple-darwin.tar.gz`、`cantus-x86_64-unknown-linux-gnu.tar.gz` 与 `SHA256SUMS.txt`。下游仓库无需硬编码本机路径即可在 CI 中直接安装并运行：

```yaml
      - name: Install cantus
        env:
          CANTUS_VERSION: v0.1.0 # 或改为 latest 下载最新 release
        run: |
          BASE_URL="https://github.com/wty92911/cantus/releases/download/${CANTUS_VERSION}"
          ARCHIVE="cantus-x86_64-unknown-linux-gnu.tar.gz"
          curl -fsSLO "${BASE_URL}/${ARCHIVE}"
          curl -fsSLO "${BASE_URL}/SHA256SUMS.txt"
          grep " ${ARCHIVE}$" SHA256SUMS.txt | sha256sum -c -
          tar -xzf "${ARCHIVE}" -C /usr/local/bin cantus
          cantus --version

      - name: Run Cantus gates
        run: |
          cantus check --base "${{ github.event.pull_request.base.sha || github.event.before }}" --strict
          cantus verify --required-only
```

## 文档

- **总体架构契约（父）**：[`docs/00-cantus-m0.md`](docs/00-cantus-m0.md)
  - **子契约 · 校验与上下文引擎**：[`docs/01-core-validation-and-context.md`](docs/01-core-validation-and-context.md)
  - **子契约 · 人类总览与偏好账本**：[`docs/02-human-overview-and-taste.md`](docs/02-human-overview-and-taste.md)
- **自举真值清单**：[`cantus.toml`](cantus.toml)
- **工程偏好规则**：[`.cantus/taste.md`](.cantus/taste.md)
- **实测 Spike 证据**：[`docs/research/spike-hook-latency.md`](docs/research/spike-hook-latency.md)
