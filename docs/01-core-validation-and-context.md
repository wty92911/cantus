# CANTUS-01 · 校验引擎与精简上下文编译

> 父契约：`CANTUS-00`（[`docs/00-cantus-m0.md`](00-cantus-m0.md)） · 治理范围：`crates/cantus-core/`

## 1. 职责边界

`cantus-core` 是 `Cantus` 唯一的纯内存领域内核，接收调用方构造的 `RepoSnapshot`，输出确定性的 `CheckReport` 与 `ContextBundle`。它不直接读取磁盘、不调用 `git` 或 `cargo`，也不依赖 SQLite。

## 2. 核心不变量与非显然取舍

1. **契约树无环且双向追踪**：
   - `[[contract]]` 支持可选 `parent` 与 `depends_on`；`validate_repo` 在同一合并图上做环检测并拒绝悬空引用。
   - 改动子契约绑定的代码时，`affected_contracts` 列出直接命中契约，`ancestor_contracts` 向上带出父契约；改动父契约或上游契约正文时，`needs_recheck` 自动列出所有子契约与下游依赖契约，避免“改父漏子”。
2. **多语言源码导入与静态模式双重门禁**：
   - `[[import_rule]]` 同时覆盖多语言源码导入扫描（支持 Rust/Swift/Go/TS/JS/Python 注释与字符串剥离，避免 Python `//` 整除误判）与 `Cargo.toml` / `cargo metadata` 解析出的真实包名；
   - `[[pattern_rule]]` 支持按路径与文件扩展名扫描字面子串或线性时间正则（`regex-lite`，零 IO、防 ReDoS），默认跳过注释而保留字符串字面量（可拦截 `Command::new("osascript")` 与 `withAnimation` 等真实禁令），并支持 `allowed_paths` 白名单。
3. **文档质量与契约新鲜度均做软告警而非死板报错**：
   - 契约正文超过 `max_doc_lines`（默认 250 行）、出现超大非图代码块（默认 > 40 行）或残留未包裹反引号的 `TODO`/`TBD` 时，产出 `warnings`；
   - 当 `git diff` 改动了某契约绑定的代码文件却未改动其对应 `docs/*.md` 时，在 `warnings` 中产出 `contract_drift` 非阻断提醒，保持现有退出码语义。
4. **Hook 分层投影与硬预算**：
   - 命中子契约时优先展示子契约不变量与适用 `forbid_patterns`，再以 1 行带出父契约摘要；合并偏好规则按 `repo` 优先于 `global` 排序并标注来源，所有多行字段压平后按实际字节数与行数裁切，确保原始输出永不突破预算。
