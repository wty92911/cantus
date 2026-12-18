# Spike · hook-latency

## Hypothesis

- Concrete technical assumption to prove or falsify: A single-binary Rust `cantus context` PreToolUse hook can parse `cantus.toml` + `.cantus/taste.md`, compile bounded governance context (`<= 20` lines, `<= 1,536` bytes), and emit plain/Claude/Cursor host payloads in `< 50 ms` per invocation without spawning `git` or `cargo`.
- Success threshold: `p50 < 20 ms`, `p95 < 50 ms`, raw stdout `<= 20` lines and `<= 1,536` bytes, valid host JSON for `claude` and `cursor`.

## Runnable Proof

- Command / script executed:
  ```bash
  ./target/release/cantus context --for-path crates/cantus-core/src/lib.rs --format hook
  ./target/release/cantus context --for-path crates/cantus-core/src/lib.rs --format hook --hook-host claude
  ./target/release/cantus context --for-path crates/cantus-core/src/lib.rs --format hook --hook-host cursor
  ```
- Environment & inputs: Apple M3 Pro (macOS, `aarch64-apple-darwin`), `rustc 1.100.1`, release binary `target/release/cantus` (`4.0 MB`), 10 consecutive cold subprocess runs against repository `cantus.toml` and `.cantus/taste.md`.

## Measured Numbers

| Metric | Target | Observed |
|---|---:|---:|
| Cold subprocess latency (`p50`) | `< 20 ms` | `6.41 ms` |
| Cold subprocess latency (`p95`) | `< 50 ms` | `11.48 ms` |
| Plain hook stdout lines | `<= 20` | `13` |
| Plain hook stdout UTF-8 bytes | `<= 1,536` | `1,444` |
| Claude / Cursor JSON protocol | valid JSON with `additionalContext` | `PASS` |

## Verdict (GO | NO-GO)

- Decision: GO
- Evidence-backed rationale: Subprocess invocation overhead plus manifest/taste parsing stays around `6.4 ms` (`p95 11.5 ms`), well below the `50 ms` interactive hook budget, with hard line/byte truncation and native Claude/Cursor JSON injection verified.
- Next action: Keep `cantus context` strictly free of `git` and `cargo` subprocess calls as the rule set grows.
