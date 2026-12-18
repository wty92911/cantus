# Cantus 仓库约定

默认中文；代码标识符、协议名与 CLI 参数保留英文。

## 核心铁律（以 `cantus.toml` 和 `docs/00-cantus-m0.md` 为唯一真值）

1. **内核零 LLM 依赖**：不引入网络客户端或大模型 SDK；所有门禁纯确定性、离线、`< 100 ms`。
2. **安全与错误边界**：所有 crate 继承 workspace `#![forbid(unsafe_code)]`；生产代码禁止 `unwrap()`、`expect()`、`panic!()`（测试模块允许按需豁免）。库层用 `thiserror`，CLI 应用层用 `anyhow`。
3. **模块拓扑严禁越界**：`cantus-core` 零 IO / 零数据库依赖；`rusqlite` 仅允许出现在 `cantus-taste`。
4. **验证门禁**：任何 Rust 改动提交前必须通过：
   ```bash
   cargo fmt --all -- --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   cargo run --quiet -p cantus-cli -- check --strict
   ```
5. **洁癖**：不留 `TODO`、死代码或废弃注解；不添加 AI 归属署名（`Co-Authored-By`）。
