# CANTUS-01 · 校验引擎与精简上下文编译

> 父契约：`CANTUS-00`（[`docs/00-cantus-m0.md`](00-cantus-m0.md)） · 治理范围：`crates/cantus-core/`

## 1. 职责边界

`cantus-core` 是 `Cantus` 唯一的纯内存领域内核，接收调用方构造的 `RepoSnapshot`，输出确定性的 `CheckReport` 与 `ContextBundle`。它不直接读取磁盘、不调用 `git` 或 `cargo`，也不依赖 SQLite。

## 2. 核心不变量与非显然取舍

1. **契约树无环且双向追踪**：
   - `[[contract]]` 支持可选 `parent` 与 `depends_on`；`validate_repo` 在同一合并图上做环检测并拒绝悬空引用。
   - 改动子契约绑定的代码时，`affected_contracts` 列出直接命中契约，`ancestor_contracts` 向上带出父契约；改动父契约或上游契约正文时，`needs_recheck` 自动列出所有子契约与下游依赖契约，避免“改父漏子”。
2. **源码与清单双重导入门禁**：
   - `[[import_rule]]` 同时覆盖源码符号扫描（跳过注释、字符串与 Rust 多行原始字符串）与 `Cargo.toml` / `cargo metadata` 解析出的真实包名，堵住“声明依赖但源码未 `use` 或重命名 crate”的漏洞。
3. **文档质量做软告警而非死板报错**：
   - 契约正文超过 `max_doc_lines`（默认 250 行）、出现超大非图代码块（默认 > 40 行）或残留未包裹反引号的 `TODO`/`TBD` 时，产出 `warnings` 提示拆分父子契约或清理，不粗暴阻断正常提交。
4. **Hook 分层投影与硬预算**：
   - 命中子契约时优先展示子契约不变量，再以 1 行带出父契约摘要；所有多行字段压平后按实际字节数与行数裁切，确保原始输出永不突破预算。
