//! End-to-end integration tests invoking the compiled `cantus` binary.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;
use tempfile::tempdir;

fn cantus_bin() -> &'static str {
    env!("CARGO_BIN_EXE_cantus")
}

fn repo_root_manifest_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../cantus.toml")
}

fn run_cantus(root: &Path, args: &[&str]) -> Output {
    run_cantus_with_env(root, args, &[("CANTUS_GLOBAL_TASTE", "")])
}

fn run_cantus_with_env(root: &Path, args: &[&str], envs: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new(cantus_bin());
    cmd.arg("--root").arg(root).args(args);
    for &(k, v) in envs {
        cmd.env(k, v);
    }
    cmd.output().expect("failed to run cantus binary")
}

fn run_cantus_stdin(root: &Path, args: &[&str], stdin_payload: &str) -> Output {
    let mut child = Command::new(cantus_bin())
        .arg("--root")
        .arg(root)
        .args(args)
        .env("CANTUS_GLOBAL_TASTE", "")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn cantus binary");

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(stdin_payload.as_bytes())
            .expect("failed to write stdin");
    }

    child.wait_with_output().expect("failed to wait on cantus")
}

fn run_git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("failed to execute git");
    assert!(
        out.status.success(),
        "git {:?} failed:\nstdout: {}\nstderr: {}",
        args,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// Build a temporary workspace using the ACTUAL repository `cantus.toml` and minimal matching
/// crate layout for authentic self-bootstrap verification.
fn setup_real_cantus_bootstrap(root: &Path) {
    fs::create_dir_all(root.join("docs")).unwrap();
    fs::create_dir_all(root.join(".cantus")).unwrap();
    fs::create_dir_all(root.join("crates/cantus-core/src")).unwrap();
    fs::create_dir_all(root.join("crates/cantus-taste/src")).unwrap();
    fs::create_dir_all(root.join("crates/cantus-cli/src")).unwrap();

    // Copy the actual root `cantus.toml` from this repository.
    let real_manifest = fs::read_to_string(repo_root_manifest_path())
        .expect("failed to read real repository cantus.toml");
    fs::write(root.join("cantus.toml"), real_manifest).unwrap();

    fs::write(
        root.join("Cargo.toml"),
        "[workspace]\nresolver = \"2\"\nmembers = [\"crates/cantus-core\", \"crates/cantus-taste\", \"crates/cantus-cli\"]\n",
    )
    .unwrap();

    fs::write(
        root.join("crates/cantus-core/Cargo.toml"),
        "[package]\nname = \"cantus-core\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    fs::write(
        root.join("crates/cantus-core/src/lib.rs"),
        "pub fn pure_fn() -> u32 { 42 }\n",
    )
    .unwrap();

    fs::write(
        root.join("crates/cantus-taste/Cargo.toml"),
        "[package]\nname = \"cantus-taste\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\ncantus-core = { path = \"../cantus-core\" }\n",
    )
    .unwrap();
    fs::write(
        root.join("crates/cantus-taste/src/lib.rs"),
        "pub fn store() -> u32 { cantus_core::pure_fn() }\n",
    )
    .unwrap();

    fs::write(
        root.join("crates/cantus-cli/Cargo.toml"),
        "[package]\nname = \"cantus-cli\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\ncantus-core = { path = \"../cantus-core\" }\ncantus-taste = { path = \"../cantus-taste\" }\n",
    )
    .unwrap();
    fs::create_dir_all(root.join("crates/cantus-cli/src/commands")).unwrap();
    fs::write(
        root.join("crates/cantus-cli/src/main.rs"),
        "fn main() { let _ = cantus_taste::store(); }\n",
    )
    .unwrap();
    fs::write(
        root.join("crates/cantus-cli/src/commands/view.rs"),
        "pub fn ok() {}\n",
    )
    .unwrap();

    fs::write(
        root.join("docs/00-cantus-m0.md"),
        "# CANTUS-00 · Architecture\n\nPure core, isolated taste storage.\n",
    )
    .unwrap();
    fs::write(
        root.join("docs/01-core-validation-and-context.md"),
        "# CANTUS-01 · Core Validation & Context\n\nPure in-memory engine.\n",
    )
    .unwrap();
    fs::write(
        root.join("docs/02-human-overview-and-taste.md"),
        "# CANTUS-02 · Human Overview & Taste\n\nSingle-file HTML overview and SQLite ledger.\n",
    )
    .unwrap();

    fs::write(
        root.join(".cantus/taste.md"),
        "# Taste\n\n- **T-01 [架构克制]**：不为假想需求提前抽象。\n- **T-02 [确定性优先]**：用静态检查拦截边界违规。\n",
    )
    .unwrap();
}

#[test]
fn test_init_creates_manifest_docs_taste_and_four_universal_skills() {
    let tmp = tempdir().unwrap();

    let init_out = run_cantus(tmp.path(), &["init", "--name", "sample-app"]);
    assert_eq!(
        init_out.status.code(),
        Some(0),
        "init stderr: {}",
        String::from_utf8_lossy(&init_out.stderr)
    );
    assert!(tmp.path().join("cantus.toml").is_file());
    assert!(tmp.path().join(".cantus/taste.md").is_file());
    assert!(tmp.path().join("docs/00-cantus.md").is_file());

    for skill in [
        "cantus-research",
        "cantus-arch",
        "cantus-implement",
        "cantus-review",
    ] {
        let skill_path = tmp.path().join(format!(".agents/skills/{skill}/SKILL.md"));
        assert!(
            skill_path.is_file(),
            "expected `cantus init` to install `{}`",
            skill_path.display()
        );
    }

    // Customize one skill file and verify re-running `cantus init` does not overwrite it.
    let custom_skill = tmp.path().join(".agents/skills/cantus-research/SKILL.md");
    fs::write(&custom_skill, "# Custom Local Skill\n").unwrap();

    let init_again = run_cantus(tmp.path(), &["init"]);
    assert_eq!(init_again.status.code(), Some(0));
    let stdout_again = String::from_utf8_lossy(&init_again.stdout);
    assert!(stdout_again.contains("skipped"));
    assert_eq!(
        fs::read_to_string(&custom_skill).unwrap(),
        "# Custom Local Skill\n"
    );

    // Running check on freshly initialized repo exits 0.
    let check_out = run_cantus(tmp.path(), &["check", "--json"]);
    assert_eq!(
        check_out.status.code(),
        Some(0),
        "check stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&check_out.stdout),
        String::from_utf8_lossy(&check_out.stderr)
    );
    let report: Value = serde_json::from_slice(&check_out.stdout).unwrap();
    assert_eq!(report["ok"], Value::Bool(true));
    assert_eq!(report["summary"]["error_count"], Value::from(0));
}

#[test]
fn test_real_bootstrap_negative_injection_1_missing_bound_path_exits_1() {
    let tmp = tempdir().unwrap();
    setup_real_cantus_bootstrap(tmp.path());

    // Sanity: clean real-bootstrap workspace passes first.
    let clean = run_cantus(tmp.path(), &["check", "--strict"]);
    assert_eq!(
        clean.status.code(),
        Some(0),
        "clean stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&clean.stdout),
        String::from_utf8_lossy(&clean.stderr)
    );

    // Injection 1: remove a bound path (`docs/00-cantus-m0.md`) from the real manifest workspace.
    fs::remove_file(tmp.path().join("docs/00-cantus-m0.md")).unwrap();

    let out = run_cantus(tmp.path(), &["check", "--strict", "--json"]);
    assert_eq!(out.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["ok"], Value::Bool(false));
    let errors = report["errors"].as_array().unwrap();
    assert!(
        errors.iter().any(|e| e["kind"] == "missing_path"),
        "expected missing_path violation, got: {report}"
    );
}

#[test]
fn test_real_bootstrap_negative_injection_2_duplicate_topic_owner_exits_1() {
    let tmp = tempdir().unwrap();
    setup_real_cantus_bootstrap(tmp.path());

    // Injection 2: append a second contract claiming ownership of `cantus-architecture`.
    let manifest_path = tmp.path().join("cantus.toml");
    let mut manifest = fs::read_to_string(&manifest_path).unwrap();
    manifest.push_str(
        r#"
[[contract]]
id = "CANTUS-DUP"
path = "docs/00-cantus-m0.md"
owns = ["cantus-architecture"]
paths = ["crates/cantus-cli/"]
summary = "Duplicate owner for cantus-architecture."
"#,
    );
    fs::write(&manifest_path, manifest).unwrap();

    let out = run_cantus(tmp.path(), &["check", "--strict", "--json"]);
    assert_eq!(out.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["ok"], Value::Bool(false));
    let errors = report["errors"].as_array().unwrap();
    assert!(
        errors.iter().any(|e| e["kind"] == "duplicate_topic_owner"),
        "expected duplicate_topic_owner violation, got: {report}"
    );
}

#[test]
fn test_real_bootstrap_negative_injection_3_unused_cargo_rusqlite_and_reverse_dep_exit_1() {
    let tmp = tempdir().unwrap();
    setup_real_cantus_bootstrap(tmp.path());

    // Injection 3a (no cycle, exercises `cargo metadata --no-deps`):
    // Declare `rusqlite` ONLY in `crates/cantus-core/Cargo.toml` (completely unused in `.rs`!)
    // and renamed via `package = "rusqlite"` to ensure package-level rule catches it.
    fs::write(
        tmp.path().join("crates/cantus-core/Cargo.toml"),
        "[package]\nname = \"cantus-core\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\ndb = { package = \"rusqlite\", version = \"0.32\" }\n",
    )
    .unwrap();

    let out_meta = run_cantus(tmp.path(), &["check", "--strict", "--json"]);
    assert_eq!(out_meta.status.code(), Some(1));
    let report_meta: Value = serde_json::from_slice(&out_meta.stdout).unwrap();
    let errors_meta = report_meta["errors"].as_array().unwrap();
    assert!(
        errors_meta
            .iter()
            .any(|e| e["kind"] == "forbidden_import"
                && e["location"] == "crates/cantus-core/Cargo.toml"),
        "expected Cargo.toml forbidden_import for unused rusqlite, got: {report_meta}"
    );

    // Injection 3b (adds reverse module dependency `cantus-core` -> `cantus-cli` creating a cycle,
    // exercising the `Cargo.toml` TOML fallback path for BOTH forbidden_import & forbidden_module_dep).
    fs::write(
        tmp.path().join("crates/cantus-core/Cargo.toml"),
        "[package]\nname = \"cantus-core\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\ndb = { package = \"rusqlite\", version = \"0.32\" }\ncantus-cli = { path = \"../cantus-cli\" }\n",
    )
    .unwrap();

    let out = run_cantus(tmp.path(), &["check", "--strict", "--json"]);
    assert_eq!(out.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["ok"], Value::Bool(false));
    let errors = report["errors"].as_array().unwrap();
    assert!(
        errors
            .iter()
            .any(|e| e["kind"] == "forbidden_import"
                && e["location"] == "crates/cantus-core/Cargo.toml"),
        "expected forbidden_import violation, got: {report}"
    );
    assert!(
        errors.iter().any(|e| e["kind"] == "forbidden_module_dep"),
        "expected forbidden_module_dep violation, got: {report}"
    );
}

#[test]
fn test_real_bootstrap_negative_injection_4_unmapped_watch_root_file_strict_exits_2() {
    let tmp = tempdir().unwrap();
    setup_real_cantus_bootstrap(tmp.path());

    // Initialize git repo and commit baseline.
    run_git(tmp.path(), &["init"]);
    run_git(tmp.path(), &["config", "user.email", "test@cantus.local"]);
    run_git(tmp.path(), &["config", "user.name", "Cantus Test"]);
    run_git(tmp.path(), &["add", "."]);
    run_git(tmp.path(), &["commit", "-m", "baseline"]);

    // Baseline check --strict exits 0.
    let baseline = run_cantus(tmp.path(), &["check", "--strict"]);
    assert_eq!(baseline.status.code(), Some(0));

    // Injection 4: create a brand-new unmapped file `crates/orphan/src/lib.rs` under `watch_roots` (`crates/`).
    fs::create_dir_all(tmp.path().join("crates/orphan/src")).unwrap();
    fs::write(
        tmp.path().join("crates/orphan/src/lib.rs"),
        "pub fn unmapped() {}\n",
    )
    .unwrap();

    // Non-strict exits 0 (no hard errors) while still reporting unmapped_changes.
    let non_strict = run_cantus(tmp.path(), &["check", "--json"]);
    assert_eq!(non_strict.status.code(), Some(0));
    let non_strict_report: Value = serde_json::from_slice(&non_strict.stdout).unwrap();
    assert_eq!(
        non_strict_report["unmapped_changes"],
        serde_json::json!(["crates/orphan/src/lib.rs"])
    );

    // Strict exits 2.
    let strict = run_cantus(tmp.path(), &["check", "--strict", "--json"]);
    assert_eq!(strict.status.code(), Some(2));
    let strict_report: Value = serde_json::from_slice(&strict.stdout).unwrap();
    assert_eq!(strict_report["ok"], Value::Bool(true));
    assert_eq!(
        strict_report["unmapped_changes"],
        serde_json::json!(["crates/orphan/src/lib.rs"])
    );

    // Also verify `--base HEAD` picks up the untracked file and exits 2 under `--strict`.
    let base_check = run_cantus(tmp.path(), &["check", "--base", "HEAD", "--strict"]);
    assert_eq!(base_check.status.code(), Some(2));
}

#[test]
fn test_p0_research_refuses_non_git_vendor_dir_and_leaves_main_head_untouched() {
    let tmp = tempdir().unwrap();
    setup_real_cantus_bootstrap(tmp.path());

    // Initialize main git repo with 2 commits so HEAD is unambiguous.
    run_git(tmp.path(), &["init"]);
    run_git(tmp.path(), &["config", "user.email", "test@cantus.local"]);
    run_git(tmp.path(), &["config", "user.name", "Cantus Test"]);
    run_git(tmp.path(), &["add", "."]);
    run_git(tmp.path(), &["commit", "-m", "main commit 1"]);
    fs::write(tmp.path().join("README.md"), "# Main Repo\n").unwrap();
    run_git(tmp.path(), &["add", "README.md"]);
    run_git(tmp.path(), &["commit", "-m", "main commit 2"]);

    let head_before = run_git(tmp.path(), &["rev-parse", "HEAD"]);

    // Create a local upstream git repo with a tag `v1`.
    let vendor_src = tempdir().unwrap();
    let repo_dir = vendor_src.path().join("fake-repo");
    fs::create_dir_all(&repo_dir).unwrap();
    run_git(&repo_dir, &["init"]);
    run_git(&repo_dir, &["config", "user.email", "test@cantus.local"]);
    run_git(&repo_dir, &["config", "user.name", "Cantus Test"]);
    fs::write(repo_dir.join("lib.rs"), "pub fn upstream() {}\n").unwrap();
    run_git(&repo_dir, &["add", "."]);
    run_git(&repo_dir, &["commit", "-m", "upstream init"]);
    run_git(&repo_dir, &["tag", "v1"]);

    // Plant a plain non-git directory at `.vendors/fake-repo`.
    let poisoned_dir = tmp.path().join(".vendors/fake-repo");
    fs::create_dir_all(&poisoned_dir).unwrap();
    fs::write(poisoned_dir.join("note.txt"), "not a git repo\n").unwrap();

    let vendor_url = format!("file://{}", repo_dir.display());
    let out = run_cantus(
        tmp.path(),
        &[
            "research",
            "study",
            "poisoned",
            "--vendor",
            &vendor_url,
            "--ref",
            "v1",
        ],
    );
    assert_ne!(
        out.status.code(),
        Some(0),
        "expected failure when `.vendors/fake-repo` is a plain non-git dir"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains(".git") || stderr.contains("refusing to reuse"),
        "expected clear refusal message, got: {stderr}"
    );

    // Main repo HEAD must remain completely untouched.
    let head_after = run_git(tmp.path(), &["rev-parse", "HEAD"]);
    assert_eq!(head_before, head_after);
    assert!(!tmp.path().join("docs/research/study-poisoned.md").exists());
}

#[test]
fn test_research_spike_and_study_verify_gates() {
    let tmp = tempdir().unwrap();
    setup_real_cantus_bootstrap(tmp.path());

    // 1. Scaffold spike card under default `docs/research/`.
    let spike_out = run_cantus(tmp.path(), &["research", "spike", "hook-latency", "--json"]);
    assert_eq!(
        spike_out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&spike_out.stderr)
    );
    let spike_json: Value = serde_json::from_slice(&spike_out.stdout).unwrap();
    assert_eq!(
        spike_json["card_path"],
        "docs/research/spike-hook-latency.md"
    );

    let spike_path = tmp.path().join("docs/research/spike-hook-latency.md");
    assert!(spike_path.is_file());

    // Refuses to overwrite existing card.
    let dup_out = run_cantus(tmp.path(), &["research", "spike", "hook-latency"]);
    assert_eq!(dup_out.status.code(), Some(1));

    // 2. Blank template with TBD MUST fail `cantus research verify`.
    let fail_verify = run_cantus(
        tmp.path(),
        &[
            "research",
            "verify",
            "docs/research/spike-hook-latency.md",
            "--json",
        ],
    );
    assert_eq!(fail_verify.status.code(), Some(1));
    let fail_json: Value = serde_json::from_slice(&fail_verify.stdout).unwrap();
    assert_eq!(fail_json["ok"], Value::Bool(false));
    assert!(!fail_json["reasons"].as_array().unwrap().is_empty());

    // 3. Completed spike with real measured numbers and `Decision: GO` MUST pass `verify`.
    fs::write(
        &spike_path,
        r#"# Spike · hook-latency

## Hypothesis

- Cold-start `cantus context` completes in under 50 ms on a standard workspace.
- Success threshold: p99 < 50 ms.

## Runnable Proof

- Command: `hyperfine --warmup 3 'cantus context --for-path crates/cantus-core/src/lib.rs'`
- Environment: macOS arm64 release build.

## Measured Numbers

| Metric | Target | Observed |
|---|---:|---:|
| Cold start p50 | < 50 ms | 4.1 ms |
| Cold start p99 | < 50 ms | 8.7 ms |

## Verdict (GO | NO-GO)

- Decision: GO
- Evidence-backed rationale: Measured p99 latency of 8.7 ms is well within the 50 ms budget.
- Next action: Wire into PreToolUse hooks for Claude Code and Cursor.
"#,
    )
    .unwrap();

    let pass_verify = run_cantus(
        tmp.path(),
        &[
            "research",
            "verify",
            "docs/research/spike-hook-latency.md",
            "--json",
        ],
    );
    assert_eq!(
        pass_verify.status.code(),
        Some(0),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&pass_verify.stdout),
        String::from_utf8_lossy(&pass_verify.stderr)
    );
    let pass_json: Value = serde_json::from_slice(&pass_verify.stdout).unwrap();
    assert_eq!(pass_json["ok"], Value::Bool(true));

    // 4. Study card with vendor clone + verify failure/pass.
    let vendor_src = tempdir().unwrap();
    let repo_dir = vendor_src.path().join("upstream-ref");
    fs::create_dir_all(&repo_dir).unwrap();
    run_git(&repo_dir, &["init"]);
    run_git(&repo_dir, &["config", "user.email", "test@cantus.local"]);
    run_git(&repo_dir, &["config", "user.name", "Cantus Test"]);
    fs::write(repo_dir.join("README.md"), "# Upstream Reference\n").unwrap();
    run_git(&repo_dir, &["add", "."]);
    run_git(&repo_dir, &["commit", "-m", "init upstream"]);

    let vendor_url = format!("file://{}", repo_dir.display());
    let study_out = run_cantus(
        tmp.path(),
        &[
            "research",
            "study",
            "upstream-ref",
            "--vendor",
            &vendor_url,
            "--json",
        ],
    );
    assert_eq!(study_out.status.code(), Some(0));
    let study_json: Value = serde_json::from_slice(&study_out.stdout).unwrap();
    assert_eq!(
        study_json["card_path"],
        "docs/research/study-upstream-ref.md"
    );
    assert_eq!(study_json["vendor"]["dir"], ".vendors/upstream-ref");

    // Blank study fails verify.
    let study_fail = run_cantus(
        tmp.path(),
        &["research", "verify", "docs/research/study-upstream-ref.md"],
    );
    assert_eq!(study_fail.status.code(), Some(1));

    // Completed study with Adopted, Avoided, and concrete path:line citation passes verify.
    fs::write(
        tmp.path().join("docs/research/study-upstream-ref.md"),
        format!(
            r#"# Study · upstream-ref

## Why

- Validate upstream module boundaries before implementing our scanner.

## Vendor Pin

- Upstream: `{vendor_url}`
- Local clone: `.vendors/upstream-ref`
- Pinned SHA: `{}`

## Adopted

- Keep pure in-memory validation separate from filesystem walkers.

## Avoided

- Skip dynamic plugin loaders and runtime scripting hooks.

## Key Citations (file:line)

- `.vendors/upstream-ref/README.md:1` — top-level architectural contract
"#,
            study_json["vendor"]["commit_sha"].as_str().unwrap()
        ),
    )
    .unwrap();

    let study_pass = run_cantus(
        tmp.path(),
        &["research", "verify", "docs/research/study-upstream-ref.md"],
    );
    assert_eq!(
        study_pass.status.code(),
        Some(0),
        "stdout: {}",
        String::from_utf8_lossy(&study_pass.stdout)
    );
}

#[test]
fn test_context_strict_raw_stdout_budget_multiline_and_host_json_protocols() {
    let tmp = tempdir().unwrap();
    setup_real_cantus_bootstrap(tmp.path());

    // Inject multi-line summary & invariants in `cantus.toml`.
    let manifest_path = tmp.path().join("cantus.toml");
    let manifest = fs::read_to_string(&manifest_path).unwrap();
    let multiline_manifest = manifest.replace(
        "summary = \"Cantus 是零 LLM 依赖、Git 原生的工程真值与前置调研 CLI，不碰 runner/worktree 调度，与 cadre 通过 JSON CLI 正交组合。\"",
        "summary = \"\"\"\nLine 1 of summary\nLine 2 of summary\nLine 3 of summary\n\"\"\"",
    );
    fs::write(&manifest_path, multiline_manifest).unwrap();

    // Add plenty of taste rules (including multi-line statements) to saturate the budget.
    let mut taste_md = String::from("# Taste\n\n");
    for i in 1..=25 {
        taste_md.push_str(&format!(
            "- **T-{i:02} [品味]**：保持克制，不引入多余抽象层和不必要的间接调用（规则 {i}）。\n"
        ));
    }
    fs::write(tmp.path().join(".cantus/taste.md"), taste_md).unwrap();

    // 1. Plain hook format: RAW stdout bytes MUST be <= 1536 (including trailing `\n`) and <= 20 lines.
    let out = run_cantus(
        tmp.path(),
        &[
            "context",
            "--for-path",
            "crates/cantus-core/src/lib.rs",
            "--format",
            "hook",
        ],
    );
    assert_eq!(out.status.code(), Some(0));
    assert!(
        out.stdout.len() <= 1536,
        "raw stdout exceeded 1536 bytes: {}",
        out.stdout.len()
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(!stdout.trim().is_empty());
    assert!(stdout.lines().count() <= 20, "exceeded 20 lines:\n{stdout}");
    assert!(stdout.contains("CANTUS-00"));
    assert!(stdout.contains("cantus-core"));
    assert!(stdout.contains("rusqlite"));

    // Tight byte cap check: raw stdout (including trailing `\n`) <= 200 bytes.
    let tight = run_cantus(
        tmp.path(),
        &[
            "context",
            "--for-path",
            "crates/cantus-core/src/lib.rs",
            "--format",
            "hook",
            "--max-bytes",
            "200",
        ],
    );
    assert_eq!(tight.status.code(), Some(0));
    assert!(
        tight.stdout.len() <= 200,
        "raw stdout exceeded 200 bytes: {}",
        tight.stdout.len()
    );

    // 2. `--hook-host claude` produces valid Claude Code PreToolUse JSON payload.
    let abs_file = tmp.path().join("crates/cantus-core/src/lib.rs");
    let hook_input = serde_json::json!({
        "tool_name": "Edit",
        "tool_input": {
            "file_path": abs_file.to_string_lossy()
        }
    })
    .to_string();

    let claude_out = run_cantus_stdin(
        tmp.path(),
        &[
            "context",
            "--stdin-hook",
            "--format",
            "hook",
            "--hook-host",
            "claude",
        ],
        &hook_input,
    );
    assert_eq!(claude_out.status.code(), Some(0));
    let claude_json: Value = serde_json::from_slice(&claude_out.stdout).unwrap();
    assert_eq!(
        claude_json["hookSpecificOutput"]["hookEventName"],
        "PreToolUse"
    );
    let claude_ctx = claude_json["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap();
    assert!(claude_ctx.contains("CANTUS-00"));
    assert!(claude_ctx.lines().count() <= 20);

    // 3. `--hook-host cursor` produces valid Cursor preToolUse JSON payload.
    let cursor_out = run_cantus_stdin(
        tmp.path(),
        &[
            "context",
            "--stdin-hook",
            "--format",
            "hook",
            "--hook-host",
            "cursor",
        ],
        &hook_input,
    );
    assert_eq!(cursor_out.status.code(), Some(0));
    let cursor_json: Value = serde_json::from_slice(&cursor_out.stdout).unwrap();
    assert_eq!(cursor_json["continue"], Value::Bool(true));
    let cursor_ctx = cursor_json["additionalContext"].as_str().unwrap();
    assert!(cursor_ctx.contains("CANTUS-00"));
    assert!(cursor_ctx.lines().count() <= 20);

    // 4. Silent exit 0 on unmapped path or path outside repo root for all host formats.
    let minimal_tmp = tempdir().unwrap();
    fs::write(
        minimal_tmp.path().join("cantus.toml"),
        "version = 1\n\n[project]\nname = \"minimal\"\n",
    )
    .unwrap();
    for host in ["plain", "claude", "cursor"] {
        let silent = run_cantus(
            minimal_tmp.path(),
            &[
                "context",
                "--for-path",
                "random/notes.txt",
                "--format",
                "hook",
                "--hook-host",
                host,
            ],
        );
        assert_eq!(silent.status.code(), Some(0));
        assert!(
            silent.stdout.is_empty(),
            "expected silent stdout for host `{host}`, got: {}",
            String::from_utf8_lossy(&silent.stdout)
        );
    }

    let outside_payload =
        serde_json::json!({ "tool_input": { "file_path": "/etc/hosts" } }).to_string();
    let outside_out = run_cantus_stdin(
        tmp.path(),
        &[
            "context",
            "--stdin-hook",
            "--format",
            "hook",
            "--hook-host",
            "claude",
        ],
        &outside_payload,
    );
    assert_eq!(outside_out.status.code(), Some(0));
    assert!(outside_out.stdout.is_empty());
}

#[test]
fn test_hook_install_claude_cursor_and_codex_idempotency_and_protocol() {
    let tmp = tempdir().unwrap();
    setup_real_cantus_bootstrap(tmp.path());

    // Pre-populate `.claude/settings.json` with existing keys and another hook.
    let claude_dir = tmp.path().join(".claude");
    fs::create_dir_all(&claude_dir).unwrap();
    let settings_path = claude_dir.join("settings.json");
    fs::write(
        &settings_path,
        r#"{
  "model": "claude-sonnet-4",
  "permissions": {
    "allow": ["Bash(cargo test:*)"]
  },
  "hooks": {
    "PostToolUse": [
      {
        "matcher": "Write",
        "hooks": [{"type": "command", "command": "echo done"}]
      }
    ],
    "PreToolUse": [
      {
        "matcher": "Bash",
        "hooks": [{"type": "command", "command": "echo pre-bash"}]
      }
    ]
  }
}
"#,
    )
    .unwrap();

    // 1. Claude install merges `--hook-host claude` and preserves existing keys.
    let first_claude = run_cantus(
        tmp.path(),
        &["hook", "install", "--host", "claude", "--json"],
    );
    assert_eq!(first_claude.status.code(), Some(0));
    let first_claude_report: Value = serde_json::from_slice(&first_claude.stdout).unwrap();
    assert_eq!(first_claude_report["status"], "installed");

    let parsed: Value = serde_json::from_str(&fs::read_to_string(&settings_path).unwrap()).unwrap();
    assert_eq!(parsed["model"], "claude-sonnet-4");
    assert_eq!(parsed["permissions"]["allow"][0], "Bash(cargo test:*)");
    assert_eq!(parsed["hooks"]["PostToolUse"].as_array().unwrap().len(), 1);
    let pre = parsed["hooks"]["PreToolUse"].as_array().unwrap();
    assert_eq!(pre.len(), 2);
    assert_eq!(
        pre[1]["hooks"][0]["command"],
        "cantus context --stdin-hook --format hook --hook-host claude"
    );

    // Claude second install is idempotent.
    let second_claude = run_cantus(
        tmp.path(),
        &["hook", "install", "--host", "claude", "--json"],
    );
    assert_eq!(second_claude.status.code(), Some(0));
    let second_claude_report: Value = serde_json::from_slice(&second_claude.stdout).unwrap();
    assert_eq!(second_claude_report["status"], "already_installed");

    // 2. Cursor install writes lowercase `preToolUse` and `--hook-host cursor` idempotently.
    let cursor_first = run_cantus(
        tmp.path(),
        &["hook", "install", "--host", "cursor", "--json"],
    );
    assert_eq!(cursor_first.status.code(), Some(0));
    let cursor_report: Value = serde_json::from_slice(&cursor_first.stdout).unwrap();
    assert_eq!(cursor_report["status"], "installed");

    let cursor_hooks_path = tmp.path().join(".cursor/hooks.json");
    let cursor_parsed: Value =
        serde_json::from_str(&fs::read_to_string(&cursor_hooks_path).unwrap()).unwrap();
    assert!(cursor_parsed["hooks"].get("PreToolUse").is_none());
    let cursor_pre = cursor_parsed["hooks"]["preToolUse"].as_array().unwrap();
    assert_eq!(cursor_pre.len(), 1);
    assert_eq!(
        cursor_pre[0]["command"],
        "cantus context --stdin-hook --format hook --hook-host cursor"
    );

    let cursor_second = run_cantus(
        tmp.path(),
        &["hook", "install", "--host", "cursor", "--json"],
    );
    assert_eq!(cursor_second.status.code(), Some(0));
    let cursor_second_report: Value = serde_json::from_slice(&cursor_second.stdout).unwrap();
    assert_eq!(cursor_second_report["status"], "already_installed");

    // 3. Codex install writes `.agents/skills/cantus-context/SKILL.md` + 4 universal skills.
    let codex_out = run_cantus(
        tmp.path(),
        &["hook", "install", "--host", "codex", "--json"],
    );
    assert_eq!(codex_out.status.code(), Some(0));
    let codex_report: Value = serde_json::from_slice(&codex_out.stdout).unwrap();
    assert!(
        codex_report["message"]
            .as_str()
            .unwrap()
            .contains("skill-driven discovery")
    );
    for skill in [
        "cantus-research",
        "cantus-arch",
        "cantus-implement",
        "cantus-review",
        "cantus-context",
    ] {
        assert!(
            tmp.path()
                .join(format!(".agents/skills/{skill}/SKILL.md"))
                .is_file(),
            "expected skill {skill} to be installed"
        );
    }
}

#[test]
fn test_invalid_base_ref_and_git_mv_rename_tracks_both_old_and_new_paths() {
    let tmp = tempdir().unwrap();
    setup_real_cantus_bootstrap(tmp.path());

    run_git(tmp.path(), &["init"]);
    run_git(tmp.path(), &["config", "user.email", "test@cantus.local"]);
    run_git(tmp.path(), &["config", "user.name", "Cantus Test"]);
    run_git(tmp.path(), &["add", "."]);
    run_git(tmp.path(), &["commit", "-m", "baseline"]);

    // 1. Passing an existing filename (`cantus.toml`) as `--base` MUST return an error.
    let bad_base = run_cantus(tmp.path(), &["check", "--base", "cantus.toml"]);
    assert_eq!(bad_base.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&bad_base.stderr);
    assert!(
        stderr.contains("invalid `--base`") || stderr.contains("commit"),
        "expected clear invalid --base error, got: {stderr}"
    );

    // 2. Rename a file from a mapped crate into an unmapped orphan crate via `git mv`.
    fs::create_dir_all(tmp.path().join("crates/orphan/src")).unwrap();
    run_git(
        tmp.path(),
        &[
            "mv",
            "crates/cantus-core/src/lib.rs",
            "crates/orphan/src/moved.rs",
        ],
    );

    // Working-tree `git status` path must capture BOTH old (affected child + ancestor parent) and new (unmapped).
    let status_out = run_cantus(tmp.path(), &["check", "--strict", "--json"]);
    assert_eq!(status_out.status.code(), Some(2));
    let status_report: Value = serde_json::from_slice(&status_out.stdout).unwrap();
    assert_eq!(
        status_report["affected_contracts"],
        serde_json::json!(["CANTUS-01"])
    );
    assert_eq!(
        status_report["ancestor_contracts"],
        serde_json::json!(["CANTUS-00"])
    );
    assert_eq!(
        status_report["unmapped_changes"],
        serde_json::json!(["crates/orphan/src/moved.rs"])
    );

    // `--base HEAD` `git diff --name-status -z` path must ALSO capture BOTH old and new paths.
    let base_out = run_cantus(
        tmp.path(),
        &["check", "--base", "HEAD", "--strict", "--json"],
    );
    assert_eq!(base_out.status.code(), Some(2));
    let base_report: Value = serde_json::from_slice(&base_out.stdout).unwrap();
    assert_eq!(
        base_report["affected_contracts"],
        serde_json::json!(["CANTUS-01"])
    );
    assert_eq!(
        base_report["ancestor_contracts"],
        serde_json::json!(["CANTUS-00"])
    );
    assert_eq!(
        base_report["unmapped_changes"],
        serde_json::json!(["crates/orphan/src/moved.rs"])
    );
}

#[test]
fn test_parent_doc_change_propagates_needs_recheck_and_map_view_work() {
    let tmp = tempdir().unwrap();
    setup_real_cantus_bootstrap(tmp.path());

    run_git(tmp.path(), &["init"]);
    run_git(tmp.path(), &["config", "user.email", "test@cantus.local"]);
    run_git(tmp.path(), &["config", "user.name", "Cantus Test"]);
    run_git(tmp.path(), &["add", "."]);
    run_git(tmp.path(), &["commit", "-m", "baseline"]);

    // Modify parent contract doc -> child contracts MUST appear in `needs_recheck`.
    fs::write(
        tmp.path().join("docs/00-cantus-m0.md"),
        "# CANTUS-00 · Updated Parent\n\nNew global rule.\n",
    )
    .unwrap();

    let check_out = run_cantus(tmp.path(), &["check", "--strict", "--json"]);
    assert_eq!(check_out.status.code(), Some(0));
    let report: Value = serde_json::from_slice(&check_out.stdout).unwrap();
    assert_eq!(
        report["affected_contracts"],
        serde_json::json!(["CANTUS-00"])
    );
    assert_eq!(
        report["needs_recheck"],
        serde_json::json!(["CANTUS-01", "CANTUS-02"])
    );

    // `cantus map` prints human tree and `cantus view` generates single-file HTML.
    let map_out = run_cantus(tmp.path(), &["map"]);
    assert_eq!(map_out.status.code(), Some(0));
    let map_text = String::from_utf8_lossy(&map_out.stdout);
    assert!(map_text.contains("CANTUS-00"));
    assert!(map_text.contains("CANTUS-01"));
    assert!(map_text.contains("CANTUS-02"));

    let view_out = run_cantus(tmp.path(), &["view", "--json"]);
    assert_eq!(view_out.status.code(), Some(0));
    let view_json: Value = serde_json::from_slice(&view_out.stdout).unwrap();
    assert_eq!(view_json["ok"], Value::Bool(true));

    let html_path = tmp.path().join(".cantus/overview.html");
    assert!(html_path.is_file());
    let html = fs::read_to_string(&html_path).unwrap();
    assert!(html.contains("<svg"));
    assert!(html.contains("CANTUS-00"));
    assert!(html.contains("CANTUS-01"));
    assert!(html.contains("cantus-core"));
}

#[test]
fn test_show_contract_and_rejects_traversal_and_symlink_escape() {
    let tmp = tempdir().unwrap();
    setup_real_cantus_bootstrap(tmp.path());

    // 1. Valid case-insensitive lookup & JSON output.
    let out = run_cantus(tmp.path(), &["show", "cantus-00", "--json"]);
    assert_eq!(out.status.code(), Some(0));
    let payload: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(payload["contract"]["id"], "CANTUS-00");
    assert!(payload["content"].as_str().unwrap().contains("# CANTUS-00"));

    // 2. Reject lexical path traversal (`../outside.md`).
    let outside = tempdir().unwrap();
    let secret_file = outside.path().join("secret.md");
    fs::write(&secret_file, "TOP_SECRET_DATA\n").unwrap();

    let manifest_path = tmp.path().join("cantus.toml");
    let mut manifest = fs::read_to_string(&manifest_path).unwrap();
    manifest.push_str(
        r#"
[[contract]]
id = "TRAVERSAL"
path = "../secret.md"
summary = "Traversal test"
"#,
    );
    fs::write(&manifest_path, &manifest).unwrap();

    let trav_out = run_cantus(tmp.path(), &["show", "TRAVERSAL"]);
    assert_eq!(trav_out.status.code(), Some(1));
    assert!(!String::from_utf8_lossy(&trav_out.stdout).contains("TOP_SECRET_DATA"));

    // 3. Reject symlink inside repo pointing outside repo root.
    #[cfg(unix)]
    {
        let link_path = tmp.path().join("docs/escape.md");
        std::os::unix::fs::symlink(&secret_file, &link_path).unwrap();

        manifest.push_str(
            r#"
[[contract]]
id = "SYMLINK-ESCAPE"
path = "docs/escape.md"
summary = "Symlink escape test"
"#,
        );
        fs::write(&manifest_path, &manifest).unwrap();

        let sym_out = run_cantus(tmp.path(), &["show", "SYMLINK-ESCAPE"]);
        assert_eq!(sym_out.status.code(), Some(1));
        assert!(!String::from_utf8_lossy(&sym_out.stdout).contains("TOP_SECRET_DATA"));
        let stderr = String::from_utf8_lossy(&sym_out.stderr);
        assert!(
            stderr.contains("outside repository root") || stderr.contains("symlink"),
            "expected symlink escape error, got: {stderr}"
        );
    }
}

#[test]
fn test_taste_flywheel_end_to_end() {
    let tmp = tempdir().unwrap();
    setup_real_cantus_bootstrap(tmp.path());

    // 1. Record two corrections in the same scope.
    let rec1 = run_cantus(
        tmp.path(),
        &[
            "taste",
            "record",
            "--scope",
            "arch",
            "--ai",
            "Introduce a generic plugin trait for 1 consumer",
            "--decision",
            "Use a concrete struct",
            "--reason",
            "Avoid speculative abstraction before 2-3 consumers exist",
            "--json",
        ],
    );
    assert_eq!(rec1.status.code(), Some(0));
    let rec1_json: Value = serde_json::from_slice(&rec1.stdout).unwrap();
    let id1 = rec1_json["id"].as_i64().unwrap();

    let rec2 = run_cantus(
        tmp.path(),
        &[
            "taste",
            "record",
            "--scope",
            "arch",
            "--ai",
            "Split helper into 2 extra crates",
            "--decision",
            "Keep inside cantus-core",
            "--reason",
            "Only split crates for deployment or hard dependency isolation",
            "--json",
        ],
    );
    assert_eq!(rec2.status.code(), Some(0));
    let rec2_json: Value = serde_json::from_slice(&rec2.stdout).unwrap();
    let id2 = rec2_json["id"].as_i64().unwrap();

    // 2. Distill clusters unpromoted corrections.
    let distill = run_cantus(tmp.path(), &["taste", "distill", "--json"]);
    assert_eq!(distill.status.code(), Some(0));
    let clusters: Value = serde_json::from_slice(&distill.stdout).unwrap();
    assert_eq!(clusters.as_array().unwrap().len(), 1);
    assert_eq!(clusters[0]["scope"], "arch");
    assert_eq!(clusters[0]["entries"].as_array().unwrap().len(), 2);

    // 3. Promote into `.cantus/taste.md` and mark ledger entries.
    let entries_arg = format!("{id1},{id2}");
    let promote = run_cantus(
        tmp.path(),
        &[
            "taste",
            "promote",
            "--category",
            "架构克制",
            "--statement",
            "没有真实依赖隔离需求前禁止拆新 crate。",
            "--entries",
            &entries_arg,
            "--json",
        ],
    );
    assert_eq!(promote.status.code(), Some(0));
    let promote_json: Value = serde_json::from_slice(&promote.stdout).unwrap();
    assert_eq!(promote_json["entries_marked"], 2);
    let rule_id = promote_json["rule"]["id"].as_str().unwrap();

    // 4. Verify `.cantus/taste.md` updated and `cantus context` immediately surfaces the promoted rule.
    let ctx = run_cantus(
        tmp.path(),
        &[
            "context",
            "--for-path",
            "crates/cantus-core/src/lib.rs",
            "--format",
            "json",
        ],
    );
    assert_eq!(ctx.status.code(), Some(0));
    let ctx_json: Value = serde_json::from_slice(&ctx.stdout).unwrap();
    let has_rule = ctx_json["taste_rules"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == rule_id);
    assert!(
        has_rule,
        "expected promoted taste rule {rule_id} in context"
    );

    // 5. Unpromoted list is now empty.
    let list_unpromoted = run_cantus(tmp.path(), &["taste", "list", "--json"]);
    assert_eq!(list_unpromoted.status.code(), Some(0));
    let remaining: Value = serde_json::from_slice(&list_unpromoted.stdout).unwrap();
    assert!(remaining.as_array().unwrap().is_empty());
}

#[test]
fn test_verify_runs_verifiers_in_order_with_only_required_only_and_json() {
    let tmp = tempdir().unwrap();
    fs::write(
        tmp.path().join("cantus.toml"),
        r#"
version = 1

[project]
name = "verify-demo"

[[verifier]]
id = "step-1"
cmd = "echo first-ok"
required = true

[[verifier]]
id = "step-optional-fail"
cmd = "echo optional-err >&2 && exit 3"
required = false

[[verifier]]
id = "step-required-fail"
cmd = "echo req-err >&2 && exit 2"
required = true
"#,
    )
    .unwrap();

    // 1. Running all verifiers fails with exit 1 because `step-required-fail` is required,
    //    while preserving declaration order in JSON output.
    let all_out = run_cantus(tmp.path(), &["verify", "--json"]);
    assert_eq!(all_out.status.code(), Some(1));
    let all_json: Value = serde_json::from_slice(&all_out.stdout).unwrap();
    assert_eq!(all_json["ok"], Value::Bool(false));
    assert_eq!(all_json["passed_count"], 1);
    assert_eq!(all_json["failed_count"], 2);
    assert_eq!(all_json["required_failed_count"], 1);
    let results = all_json["results"].as_array().unwrap();
    assert_eq!(results.len(), 3);
    assert_eq!(results[0]["id"], "step-1");
    assert_eq!(results[0]["passed"], Value::Bool(true));
    assert_eq!(results[1]["id"], "step-optional-fail");
    assert_eq!(results[1]["passed"], Value::Bool(false));
    assert_eq!(results[1]["exit_code"], 3);
    assert_eq!(results[2]["id"], "step-required-fail");
    assert_eq!(results[2]["passed"], Value::Bool(false));
    assert_eq!(results[2]["exit_code"], 2);

    // 2. `--only step-1,step-optional-fail` exits 0 because the only failure is optional.
    let opt_out = run_cantus(
        tmp.path(),
        &["verify", "--only", "step-1,step-optional-fail", "--json"],
    );
    assert_eq!(opt_out.status.code(), Some(0));
    let opt_json: Value = serde_json::from_slice(&opt_out.stdout).unwrap();
    assert_eq!(opt_json["ok"], Value::Bool(true));
    assert_eq!(opt_json["passed_count"], 1);
    assert_eq!(opt_json["failed_count"], 1);
    assert_eq!(opt_json["required_failed_count"], 0);

    // 3. `--required-only` skips `step-optional-fail`.
    let req_out = run_cantus(tmp.path(), &["verify", "--required-only", "--json"]);
    assert_eq!(req_out.status.code(), Some(1));
    let req_json: Value = serde_json::from_slice(&req_out.stdout).unwrap();
    let req_ids: Vec<&str> = req_json["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap())
        .collect();
    assert_eq!(req_ids, vec!["step-1", "step-required-fail"]);

    // 4. Unknown `--only` ID fails fast with exit 1 and actionable stderr.
    let bad_only = run_cantus(tmp.path(), &["verify", "--only", "nonexistent"]);
    assert_eq!(bad_only.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&bad_only.stderr).contains("unknown verifier"),
        "stderr: {}",
        String::from_utf8_lossy(&bad_only.stderr)
    );
}

#[test]
fn test_cross_language_pattern_rules_block_swift_rust_ts_go_py_and_hint_in_context() {
    let tmp = tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("docs")).unwrap();
    fs::create_dir_all(tmp.path().join("macos/Sources/TacetApp")).unwrap();
    fs::create_dir_all(tmp.path().join("crates/core/src")).unwrap();
    fs::create_dir_all(tmp.path().join("web")).unwrap();
    fs::create_dir_all(tmp.path().join("scripts")).unwrap();

    fs::write(
        tmp.path().join("docs/00.md"),
        "# MIXED-00\n\nMixed Rust + Swift contract.\n",
    )
    .unwrap();
    fs::write(
        tmp.path().join("cantus.toml"),
        r#"
version = 1

[project]
name = "tacet-sim"

[[contract]]
id = "MIXED-00"
path = "docs/00.md"
paths = ["macos/Sources/", "crates/core/"]
summary = "Mixed language boundaries."

[[pattern_rule]]
name = "no-swiftui-animation"
paths = ["macos/Sources/"]
extensions = ["swift"]
patterns = ["withAnimation"]
allowed_paths = ["macos/Sources/TacetApp/LegacyAllowed.swift"]
reason = "No implicit/explicit SwiftUI animations."

[[pattern_rule]]
name = "no-osascript"
extensions = ["rs", "swift", "py", "ts", "go"]
patterns = ["osascript"]
reason = "Forbid osascript shelling out."

[[pattern_rule]]
name = "no-eval-regex"
extensions = ["ts"]
patterns = ["\\beval\\s*\\("]
regex = true
reason = "Forbid dynamic eval."
"#,
    )
    .unwrap();

    fs::write(
        tmp.path().join("macos/Sources/TacetApp/AppView.swift"),
        "// withAnimation is banned\nstruct AppView {\n  func go() { withAnimation { } }\n}\n",
    )
    .unwrap();
    fs::write(
        tmp.path()
            .join("macos/Sources/TacetApp/LegacyAllowed.swift"),
        "func ok() { withAnimation { } }\n",
    )
    .unwrap();
    fs::write(
        tmp.path().join("crates/core/src/lib.rs"),
        "pub fn bad() { let _ = std::process::Command::new(\"osascript\"); }\n",
    )
    .unwrap();
    fs::write(
        tmp.path().join("web/index.ts"),
        "export function run(s: string) { return eval(s); }\n",
    )
    .unwrap();
    fs::write(
        tmp.path().join("scripts/clean.py"),
        "# osascript comment is ignored\nval = 7 // 2\n",
    )
    .unwrap();

    // 1. `cantus check --json` catches all 3 forbidden patterns with exact file:line locations.
    let check_out = run_cantus(tmp.path(), &["check", "--json"]);
    assert_eq!(check_out.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&check_out.stdout).unwrap();
    let errors = report["errors"].as_array().unwrap();
    assert_eq!(errors.len(), 3, "unexpected errors: {report}");
    assert!(errors.iter().any(|e| {
        e["kind"] == "forbidden_pattern"
            && e["subject"] == "no-swiftui-animation"
            && e["location"] == "macos/Sources/TacetApp/AppView.swift:3"
    }));
    assert!(errors.iter().any(|e| {
        e["kind"] == "forbidden_pattern"
            && e["subject"] == "no-osascript"
            && e["location"] == "crates/core/src/lib.rs:1"
    }));
    assert!(errors.iter().any(|e| {
        e["kind"] == "forbidden_pattern"
            && e["subject"] == "no-eval-regex"
            && e["location"] == "web/index.ts:1"
    }));

    // 2. `cantus context` proactively surfaces applicable `pattern_rule` for Swift target.
    let ctx_out = run_cantus(
        tmp.path(),
        &[
            "context",
            "--for-path",
            "macos/Sources/TacetApp/AppView.swift",
            "--format",
            "hook",
        ],
    );
    assert_eq!(ctx_out.status.code(), Some(0));
    let ctx_text = String::from_utf8_lossy(&ctx_out.stdout);
    assert!(ctx_text.contains("forbid_patterns: withAnimation, osascript"));
}

#[test]
fn test_global_taste_inheritance_no_global_and_taste_add_shortcut() {
    let tmp = tempdir().unwrap();
    setup_real_cantus_bootstrap(tmp.path());

    let global_dir = tempdir().unwrap();
    let global_taste_path = global_dir.path().join("global-taste.md");
    let global_taste_str = global_taste_path.to_string_lossy().to_string();

    // 1. Add a global taste rule via one-line `cantus taste add --global` from OUTSIDE any repo.
    let outside_dir = tempdir().unwrap();
    let add_global = Command::new(cantus_bin())
        .current_dir(outside_dir.path())
        .env("CANTUS_GLOBAL_TASTE", &global_taste_str)
        .args([
            "taste",
            "add",
            "--global",
            "--category",
            "极简UI",
            "--statement",
            "低饱和极简界面，不做多余动效。",
            "--json",
        ])
        .output()
        .expect("failed to run global taste add");
    assert_eq!(
        add_global.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&add_global.stderr)
    );
    let add_global_json: Value = serde_json::from_slice(&add_global.stdout).unwrap();
    assert_eq!(add_global_json["scope"], "global");
    assert_eq!(add_global_json["rule"]["id"], "T-01");
    assert_eq!(add_global_json["rule"]["source"], "global");
    assert!(global_taste_path.is_file());

    // 2. Add a repo taste rule via one-line `cantus taste add`.
    let add_repo = run_cantus_with_env(
        tmp.path(),
        &[
            "taste",
            "add",
            "--category",
            "单测闭环",
            "--statement",
            "每次新增命令同步补齐端到端测试。",
            "--json",
        ],
        &[("CANTUS_GLOBAL_TASTE", &global_taste_str)],
    );
    assert_eq!(add_repo.status.code(), Some(0));
    let add_repo_json: Value = serde_json::from_slice(&add_repo.stdout).unwrap();
    assert_eq!(add_repo_json["scope"], "repo");
    assert_eq!(add_repo_json["rule"]["id"], "T-03");
    assert_eq!(add_repo_json["rule"]["source"], "repo");

    // 3. `cantus context` merges global + repo taste rules and labels sources.
    let ctx_merged = run_cantus_with_env(
        tmp.path(),
        &[
            "context",
            "--for-path",
            "crates/cantus-core/src/lib.rs",
            "--format",
            "json",
        ],
        &[("CANTUS_GLOBAL_TASTE", &global_taste_str)],
    );
    assert_eq!(ctx_merged.status.code(), Some(0));
    let ctx_json: Value = serde_json::from_slice(&ctx_merged.stdout).unwrap();
    let rules = ctx_json["taste_rules"].as_array().unwrap();
    assert!(
        rules
            .iter()
            .any(|r| r["source"] == "global" && r["category"] == "极简UI")
    );
    assert!(
        rules
            .iter()
            .any(|r| r["source"] == "repo" && r["category"] == "单测闭环")
    );

    // 4. `--no-global` excludes global taste rules in `context`, `map`, and `view`.
    let ctx_no_global = run_cantus_with_env(
        tmp.path(),
        &[
            "context",
            "--for-path",
            "crates/cantus-core/src/lib.rs",
            "--format",
            "json",
            "--no-global",
        ],
        &[("CANTUS_GLOBAL_TASTE", &global_taste_str)],
    );
    assert_eq!(ctx_no_global.status.code(), Some(0));
    let ctx_ng_json: Value = serde_json::from_slice(&ctx_no_global.stdout).unwrap();
    assert!(
        !ctx_ng_json["taste_rules"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["source"] == "global")
    );

    // 5. `cantus map` & `cantus view` display merged sources (`global` and `repo`).
    let map_out = run_cantus_with_env(
        tmp.path(),
        &["map"],
        &[("CANTUS_GLOBAL_TASTE", &global_taste_str)],
    );
    assert_eq!(map_out.status.code(), Some(0));
    let map_text = String::from_utf8_lossy(&map_out.stdout);
    assert!(
        map_text.contains("repo") && map_text.contains("global"),
        "map: {map_text}"
    );

    let view_out = run_cantus_with_env(
        tmp.path(),
        &["view"],
        &[("CANTUS_GLOBAL_TASTE", &global_taste_str)],
    );
    assert_eq!(view_out.status.code(), Some(0));
    let html = fs::read_to_string(tmp.path().join(".cantus/overview.html")).unwrap();
    assert!(html.contains(">global<"));
    assert!(html.contains(">repo<"));
    assert!(html.contains("极简UI"));
}

#[test]
fn test_contract_drift_hint_emits_non_blocking_warning_in_check_and_json() {
    let tmp = tempdir().unwrap();
    setup_real_cantus_bootstrap(tmp.path());

    run_git(tmp.path(), &["init"]);
    run_git(tmp.path(), &["config", "user.email", "test@cantus.local"]);
    run_git(tmp.path(), &["config", "user.name", "Cantus Test"]);
    run_git(tmp.path(), &["add", "."]);
    run_git(tmp.path(), &["commit", "-m", "baseline"]);

    // Modify code bound to CANTUS-01 without touching `docs/01-core-validation-and-context.md`.
    fs::write(
        tmp.path().join("crates/cantus-core/src/lib.rs"),
        "pub fn pure_fn() -> u32 { 99 }\n",
    )
    .unwrap();

    // `cantus check --strict --json` MUST still exit 0 (non-blocking) while surfacing `contract_drift`.
    let drift_out = run_cantus(tmp.path(), &["check", "--strict", "--json"]);
    assert_eq!(drift_out.status.code(), Some(0));
    let drift_json: Value = serde_json::from_slice(&drift_out.stdout).unwrap();
    assert_eq!(drift_json["ok"], Value::Bool(true));
    assert!(
        drift_json["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w["kind"] == "contract_drift"
                && w["subject"] == "CANTUS-01"
                && w["location"] == "docs/01-core-validation-and-context.md"),
        "expected contract_drift warning, got: {drift_json}"
    );

    // Human output also mentions the stale contract.
    let human_out = run_cantus(tmp.path(), &["check", "--strict"]);
    assert_eq!(human_out.status.code(), Some(0));
    let human_text = String::from_utf8_lossy(&human_out.stdout);
    assert!(human_text.contains("contract_drift"));
    assert!(human_text.contains("CANTUS-01"));

    // Updating the contract doc clears the drift warning.
    fs::write(
        tmp.path().join("docs/01-core-validation-and-context.md"),
        "# CANTUS-01 · Core Validation & Context\n\nUpdated invariant.\n",
    )
    .unwrap();
    let synced_out = run_cantus(tmp.path(), &["check", "--strict", "--json"]);
    assert_eq!(synced_out.status.code(), Some(0));
    let synced_json: Value = serde_json::from_slice(&synced_out.stdout).unwrap();
    assert!(
        !synced_json["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w["kind"] == "contract_drift")
    );
}

#[test]
fn test_init_solo_profile_low_ceremony_and_smooth_upgrade() {
    let tmp = tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("src")).unwrap();
    fs::write(tmp.path().join("src/main.rs"), "fn main() {}\n").unwrap();

    // 1. Initialize in `solo` profile.
    let init_out = run_cantus(
        tmp.path(),
        &["init", "--name", "solo-app", "--profile", "solo"],
    );
    assert_eq!(
        init_out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&init_out.stderr)
    );
    assert!(tmp.path().join("cantus.toml").is_file());
    assert!(tmp.path().join(".cantus/taste.md").is_file());
    assert!(tmp.path().join("docs/00-cantus.md").is_file());
    // Low ceremony: solo does not scatter `.agents/skills/` until the user opts in via `hook install`.
    assert!(!tmp.path().join(".agents/skills").exists());

    let manifest_raw = fs::read_to_string(tmp.path().join("cantus.toml")).unwrap();
    assert!(manifest_raw.contains("solo profile"));
    assert!(!manifest_raw.contains("\nwatch_roots = ["));

    // 2. Adding an experimental file under a new directory does NOT fail `check --strict` in solo mode.
    run_git(tmp.path(), &["init"]);
    run_git(tmp.path(), &["config", "user.email", "test@cantus.local"]);
    run_git(tmp.path(), &["config", "user.name", "Cantus Test"]);
    run_git(tmp.path(), &["add", "."]);
    run_git(tmp.path(), &["commit", "-m", "solo baseline"]);

    fs::create_dir_all(tmp.path().join("experiments")).unwrap();
    fs::write(tmp.path().join("experiments/try.rs"), "fn exp() {}\n").unwrap();
    let solo_check = run_cantus(tmp.path(), &["check", "--strict"]);
    assert_eq!(solo_check.status.code(), Some(0));

    // 3. Smooth upgrade to full team skeleton via `--profile team --force` installs skills without losing user taste/doc.
    let upgrade_out = run_cantus(
        tmp.path(),
        &["init", "--name", "solo-app", "--profile", "team", "--force"],
    );
    assert_eq!(upgrade_out.status.code(), Some(0));
    assert!(
        tmp.path()
            .join(".agents/skills/cantus-implement/SKILL.md")
            .is_file()
    );
}
