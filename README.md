# Cantus

**人定边界与结果，多 Agent 自主收敛，只在越界或需要拍板时打扰人。**

`Cantus` 是一个 **Git 原生、零 LLM 依赖、零 C 依赖的纯 Rust 单二进制工程真值与静态门禁 CLI**（MIT / Apache-2.0）。

- **管什么**：活契约树与新鲜度提醒（`cantus.toml` + `docs/`）、模块依赖拓扑与跨语言静态导入/模式禁令（`check`）、一键验收执行（`verify`）、编辑前按路径自动注入精简约束（`context` + `hook`）、终端一屏总览（`map`），以及支持全局继承的纯文本工程偏好（`taste`）。
- **不管什么**：不碰 Agent 调度器、worktree 班次交接、PR 合并机器人或消息通道，通过标准 JSON CLI 与任意 Claude Code / Codex / Cursor / T3 Code 工作流正交组合。

## 快速开始

```bash
cargo install --path crates/cantus-cli

# 1. 初始化 cantus.toml、.cantus/taste.md 与 docs/00-cantus.md
cantus init

# 2. 按宿主安装编辑前自动约束注入 Hook（Claude Code / Cursor / Codex）
cantus hook install --host claude

# 3. 终端一屏看透项目健康度、契约树、拓扑与偏好
cantus map

# 4. 静态校验路径、契约树、跨语言禁令、调研卡片、契约漂移与未映射变更
cantus check --strict

# 5. 一键执行 cantus.toml 中声明的全部 [[verifier]]
cantus verify

# 6. 一行沉淀仓库或全局（~/.config/cantus/taste.md）偏好规则
cantus taste add --category "平实命名" --statement "内部概念与 CLI 子命令一律使用直白工程术语。" --global
cantus taste list
```

## 跨语言 `[[pattern_rule]]` 示例

对 `.rs`、`.swift`、`.ts`、`.tsx`、`.go`、`.py` 等源码执行 `<50ms` 零 IO 静态禁令（自动跳过注释、保留字符串字面量）：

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

打 `v*` tag 后，[`.github/workflows/release.yml`](.github/workflows/release.yml) 会自动发布 `cantus-aarch64-apple-darwin.tar.gz`、`cantus-x86_64-unknown-linux-gnu.tar.gz` 与 `SHA256SUMS.txt`：

```yaml
      - name: Install cantus
        env:
          CANTUS_VERSION: v0.1.0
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
- **自举真值清单**：[`cantus.toml`](cantus.toml)
- **工程偏好规则**：[`.cantus/taste.md`](.cantus/taste.md)
- **实测 Spike 证据**：[`docs/research/spike-hook-latency.md`](docs/research/spike-hook-latency.md)
