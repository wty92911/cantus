//! End-to-end integration tests invoking the compiled `cantus` binary.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use serde_json::Value;
use tempfile::tempdir;

fn cantus_bin() -> &'static str {
    env!("CARGO_BIN_EXE_cantus")
}

fn run_cantus(root: &Path, args: &[&str]) -> Output {
    Command::new(cantus_bin())
        .arg("--root")
        .arg(root)
        .args(args)
        .output()
        .expect("failed to run cantus binary")
}

fn run_cantus_stdin(root: &Path, args: &[&str], stdin_payload: &str) -> Output {
    let mut child = Command::new(cantus_bin())
        .arg("--root")
        .arg(root)
        .args(args)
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

fn run_git(dir: &Path, args: &[&str]) {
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
}

/// Build a clean mini-workspace fixture mirroring Cantus's own 3-crate topology.
fn setup_mini_workspace(root: &Path) {
    fs::create_dir_all(root.join("docs")).unwrap();
    fs::create_dir_all(root.join(".cantus")).unwrap();
    fs::create_dir_all(root.join("crates/demo-core/src")).unwrap();
    fs::create_dir_all(root.join("crates/demo-taste/src")).unwrap();
    fs::create_dir_all(root.join("crates/demo-cli/src")).unwrap();

    fs::write(
        root.join("Cargo.toml"),
        "[workspace]\nresolver = \"2\"\nmembers = [\"crates/demo-core\", \"crates/demo-taste\", \"crates/demo-cli\"]\n",
    )
    .unwrap();

    fs::write(
        root.join("crates/demo-core/Cargo.toml"),
        "[package]\nname = \"demo-core\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    fs::write(
        root.join("crates/demo-core/src/lib.rs"),
        "pub fn pure_fn() -> u32 { 42 }\n",
    )
    .unwrap();

    fs::write(
        root.join("crates/demo-taste/Cargo.toml"),
        "[package]\nname = \"demo-taste\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\ndemo-core = { path = \"../demo-core\" }\n",
    )
    .unwrap();
    fs::write(
        root.join("crates/demo-taste/src/lib.rs"),
        "pub fn store() -> u32 { demo_core::pure_fn() }\n",
    )
    .unwrap();

    fs::write(
        root.join("crates/demo-cli/Cargo.toml"),
        "[package]\nname = \"demo-cli\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\ndemo-core = { path = \"../demo-core\" }\ndemo-taste = { path = \"../demo-taste\" }\n",
    )
    .unwrap();
    fs::write(
        root.join("crates/demo-cli/src/main.rs"),
        "fn main() { let _ = demo_taste::store(); }\n",
    )
    .unwrap();

    fs::write(
        root.join("docs/00-arch.md"),
        "# DEMO-00 Architecture\n\nPure core, isolated taste storage.\n",
    )
    .unwrap();

    fs::write(
        root.join(".cantus/taste.md"),
        "# Taste\n\n- **T-01 [架构克制]**：不为假想需求提前抽象。\n- **T-02 [确定性优先]**：用静态检查拦截边界违规。\n",
    )
    .unwrap();

    fs::write(
        root.join("cantus.toml"),
        r#"version = 1

[project]
name = "demo"
taste_file = ".cantus/taste.md"
taste_db = ".cantus/taste.db"
vendors_dir = ".vendors"
watch_roots = ["crates/"]

[[topic]]
id = "core-arch"
aka = ["architecture"]

[[contract]]
id = "DEMO-00"
path = "docs/00-arch.md"
owns = ["core-arch"]
paths = [
  "cantus.toml",
  "crates/demo-core/",
  "crates/demo-taste/",
  "crates/demo-cli/",
]
summary = "Keep demo-core pure and offline."
invariants = [
  "demo-core must have zero storage dependencies.",
  "Every topic has a single owner.",
]

[[module]]
name = "demo-core"
path = "crates/demo-core/"
role = "domain"
allow_deps = []

[[module]]
name = "demo-taste"
path = "crates/demo-taste/"
role = "storage"
allow_deps = ["demo-core"]

[[module]]
name = "demo-cli"
path = "crates/demo-cli/"
role = "app"
allow_deps = ["demo-core", "demo-taste"]

[[import_rule]]
name = "sqlite-only-in-taste"
symbols = ["rusqlite"]
allowed_paths = ["crates/demo-taste/"]
reason = "SQLite driver may only appear inside demo-taste."
"#,
    )
    .unwrap();
}

#[test]
fn test_init_and_check_pass_exit_0() {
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

    // Running init a second time without --force is idempotent.
    let init_again = run_cantus(tmp.path(), &["init"]);
    assert_eq!(init_again.status.code(), Some(0));
    let stdout_again = String::from_utf8_lossy(&init_again.stdout);
    assert!(stdout_again.contains("skipped"));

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
fn test_negative_injection_1_missing_bound_path_exits_1() {
    let tmp = tempdir().unwrap();
    setup_mini_workspace(tmp.path());

    // Sanity: clean workspace passes first.
    let clean = run_cantus(tmp.path(), &["check", "--strict"]);
    assert_eq!(clean.status.code(), Some(0));

    // Injection 1: bind a non-existent path in cantus.toml.
    let manifest_path = tmp.path().join("cantus.toml");
    let manifest = fs::read_to_string(&manifest_path).unwrap();
    let broken = manifest.replace(
        "\"crates/demo-cli/\",",
        "\"crates/demo-cli/\",\n  \"crates/demo-core/src/ghost.rs\",",
    );
    fs::write(&manifest_path, broken).unwrap();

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
fn test_negative_injection_2_duplicate_topic_owner_exits_1() {
    let tmp = tempdir().unwrap();
    setup_mini_workspace(tmp.path());

    // Injection 2: add a second contract claiming ownership of `core-arch`.
    let manifest_path = tmp.path().join("cantus.toml");
    let mut manifest = fs::read_to_string(&manifest_path).unwrap();
    manifest.push_str(
        r#"
[[contract]]
id = "DEMO-01"
path = "docs/00-arch.md"
owns = ["core-arch"]
paths = ["crates/demo-cli/"]
summary = "Duplicate owner."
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
fn test_negative_injection_3_forbidden_import_and_module_dep_exit_1() {
    let tmp = tempdir().unwrap();
    setup_mini_workspace(tmp.path());

    // Injection 3a: forbidden symbol import (`rusqlite`) inside demo-core.
    // Keep the fixture string on a single line so self-checks on this test file do not match.
    fs::write(
        tmp.path().join("crates/demo-core/src/lib.rs"),
        "use rusqlite::Connection;\npub fn pure_fn() -> u32 { 42 }\n",
    )
    .unwrap();

    // Injection 3b: forbidden reverse module dependency (`demo-core` -> `demo-cli`).
    // Note: this also creates a workspace cycle causing `cargo metadata` to fail,
    // verifying our `Cargo.toml` TOML fallback catches the forbidden edge deterministically.
    fs::write(
        tmp.path().join("crates/demo-core/Cargo.toml"),
        "[package]\nname = \"demo-core\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\ndemo-cli = { path = \"../demo-cli\" }\n",
    )
    .unwrap();

    let out = run_cantus(tmp.path(), &["check", "--strict", "--json"]);
    assert_eq!(out.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["ok"], Value::Bool(false));
    let errors = report["errors"].as_array().unwrap();
    assert!(
        errors.iter().any(|e| e["kind"] == "forbidden_import"),
        "expected forbidden_import violation, got: {report}"
    );
    assert!(
        errors.iter().any(|e| e["kind"] == "forbidden_module_dep"),
        "expected forbidden_module_dep violation, got: {report}"
    );
}

#[test]
fn test_negative_injection_4_unmapped_watch_root_file_strict_exits_2() {
    let tmp = tempdir().unwrap();
    setup_mini_workspace(tmp.path());

    // Initialize git repo and commit baseline.
    run_git(tmp.path(), &["init"]);
    run_git(tmp.path(), &["config", "user.email", "test@cantus.local"]);
    run_git(tmp.path(), &["config", "user.name", "Cantus Test"]);
    run_git(tmp.path(), &["add", "."]);
    run_git(tmp.path(), &["commit", "-m", "baseline"]);

    // Baseline check --strict exits 0.
    let baseline = run_cantus(tmp.path(), &["check", "--strict"]);
    assert_eq!(baseline.status.code(), Some(0));

    // Injection 4: create a brand-new unmapped file under `watch_roots` (`crates/`).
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
fn test_context_for_path_and_stdin_hook_budgets_and_silence() {
    let tmp = tempdir().unwrap();
    setup_mini_workspace(tmp.path());

    // Add plenty of taste rules to exercise truncation within budget.
    let mut taste_md = String::from("# Taste\n\n");
    for i in 1..=25 {
        taste_md.push_str(&format!(
            "- **T-{i:02} [品味]**：保持克制，不引入多余抽象层和不必要的间接调用（规则 {i}）。\n"
        ));
    }
    fs::write(tmp.path().join(".cantus/taste.md"), taste_md).unwrap();

    // 1. `--for-path` hook format enforces line <= 20 and byte <= 1536 budgets.
    let out = run_cantus(
        tmp.path(),
        &[
            "context",
            "--for-path",
            "crates/demo-core/src/lib.rs",
            "--format",
            "hook",
        ],
    );
    assert_eq!(out.status.code(), Some(0));
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(!stdout.trim().is_empty());
    assert!(stdout.lines().count() <= 20, "exceeded 20 lines:\n{stdout}");
    assert!(
        stdout.trim_end_matches('\n').len() <= 1536,
        "exceeded 1536 bytes: {}",
        stdout.len()
    );
    assert!(stdout.contains("DEMO-00"));
    assert!(stdout.contains("demo-core"));
    assert!(stdout.contains("rusqlite"));

    // 2. `--stdin-hook` with absolute path under repo root normalizes and returns context.
    let abs_file = tmp.path().join("crates/demo-core/src/lib.rs");
    let payload = serde_json::json!({
        "tool_name": "Edit",
        "tool_input": {
            "file_path": abs_file.to_string_lossy()
        }
    })
    .to_string();
    let hook_out = run_cantus_stdin(
        tmp.path(),
        &["context", "--stdin-hook", "--format", "hook"],
        &payload,
    );
    assert_eq!(hook_out.status.code(), Some(0));
    let hook_stdout = String::from_utf8(hook_out.stdout).unwrap();
    assert!(hook_stdout.contains("[cantus] crates/demo-core/src/lib.rs"));
    assert!(hook_stdout.lines().count() <= 20);
    assert!(hook_stdout.trim_end_matches('\n').len() <= 1536);

    // 3. Silent empty output on unmapped path when no contracts/modules/import rules apply.
    let minimal_tmp = tempdir().unwrap();
    fs::write(
        minimal_tmp.path().join("cantus.toml"),
        "version = 1\n\n[project]\nname = \"minimal\"\n",
    )
    .unwrap();
    let silent_out = run_cantus(
        minimal_tmp.path(),
        &[
            "context",
            "--for-path",
            "random/notes.txt",
            "--format",
            "hook",
        ],
    );
    assert_eq!(silent_out.status.code(), Some(0));
    assert!(
        silent_out.stdout.is_empty(),
        "expected silent stdout on unmapped path, got: {}",
        String::from_utf8_lossy(&silent_out.stdout)
    );

    // 4. Silent exit 0 on `--stdin-hook` path outside repo root or missing file_path.
    let outside_payload =
        serde_json::json!({ "tool_input": { "file_path": "/etc/hosts" } }).to_string();
    let outside_out = run_cantus_stdin(
        tmp.path(),
        &["context", "--stdin-hook", "--format", "hook"],
        &outside_payload,
    );
    assert_eq!(outside_out.status.code(), Some(0));
    assert!(outside_out.stdout.is_empty());

    let missing_field_out = run_cantus_stdin(
        tmp.path(),
        &["context", "--stdin-hook", "--format", "hook"],
        r#"{"tool_input": {"command": "ls"}}"#,
    );
    assert_eq!(missing_field_out.status.code(), Some(0));
    assert!(missing_field_out.stdout.is_empty());
}

#[test]
fn test_show_contract_case_insensitive_and_json() {
    let tmp = tempdir().unwrap();
    setup_mini_workspace(tmp.path());

    let out = run_cantus(tmp.path(), &["show", "demo-00", "--json"]);
    assert_eq!(out.status.code(), Some(0));
    let payload: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(payload["contract"]["id"], "DEMO-00");
    assert!(
        payload["content"]
            .as_str()
            .unwrap()
            .contains("# DEMO-00 Architecture")
    );
}

#[test]
fn test_prelude_spike_and_study_cards() {
    let tmp = tempdir().unwrap();
    setup_mini_workspace(tmp.path());

    // Spike card creation without vendor.
    let spike_out = run_cantus(tmp.path(), &["prelude", "spike", "fast-scanner", "--json"]);
    assert_eq!(
        spike_out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&spike_out.stderr)
    );
    let spike_json: Value = serde_json::from_slice(&spike_out.stdout).unwrap();
    assert_eq!(
        spike_json["card_path"],
        "docs/prelude/spike-fast-scanner.md"
    );

    let card_path = tmp.path().join("docs/prelude/spike-fast-scanner.md");
    assert!(card_path.is_file());
    let content = fs::read_to_string(&card_path).unwrap();
    assert!(content.contains("## Hypothesis"));
    assert!(content.contains("## Runnable Proof"));
    assert!(content.contains("## Measured Numbers"));
    assert!(content.contains("## Verdict (GO | NO-GO)"));

    // Refuses to overwrite existing card.
    let dup_out = run_cantus(tmp.path(), &["prelude", "spike", "fast-scanner"]);
    assert_eq!(dup_out.status.code(), Some(1));

    // Study card creation with a local git repository as `--vendor`.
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
            "prelude",
            "study",
            "upstream-ref",
            "--vendor",
            &vendor_url,
            "--json",
        ],
    );
    assert_eq!(
        study_out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&study_out.stderr)
    );
    let study_json: Value = serde_json::from_slice(&study_out.stdout).unwrap();
    assert_eq!(
        study_json["card_path"],
        "docs/prelude/study-upstream-ref.md"
    );
    assert_eq!(study_json["vendor"]["dir"], ".vendors/upstream-ref");
    assert!(study_json["vendor"]["commit_sha"].as_str().unwrap().len() >= 7);
    assert!(tmp.path().join(".vendors/upstream-ref/README.md").is_file());
    let study_md =
        fs::read_to_string(tmp.path().join("docs/prelude/study-upstream-ref.md")).unwrap();
    assert!(study_md.contains("## Why"));
    assert!(study_md.contains("## Vendor Pin"));
    assert!(study_md.contains("## Architecture Map"));
    assert!(study_md.contains("## Adopted"));
    assert!(study_md.contains("## Avoided"));
    assert!(study_md.contains("## Key Citations (file:line)"));
}

#[test]
fn test_hook_install_claude_preserves_existing_keys_and_is_idempotent() {
    let tmp = tempdir().unwrap();
    setup_mini_workspace(tmp.path());

    // Pre-populate `.claude/settings.json` with existing user configuration and another hook.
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

    // First install merges cleanly.
    let first = run_cantus(
        tmp.path(),
        &["hook", "install", "--host", "claude", "--json"],
    );
    assert_eq!(first.status.code(), Some(0));
    let first_report: Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(first_report["status"], "installed");

    let parsed: Value = serde_json::from_str(&fs::read_to_string(&settings_path).unwrap()).unwrap();
    assert_eq!(parsed["model"], "claude-sonnet-4");
    assert_eq!(parsed["permissions"]["allow"][0], "Bash(cargo test:*)");
    assert_eq!(parsed["hooks"]["PostToolUse"].as_array().unwrap().len(), 1);
    let pre = parsed["hooks"]["PreToolUse"].as_array().unwrap();
    assert_eq!(pre.len(), 2);
    assert_eq!(pre[0]["matcher"], "Bash");
    assert_eq!(
        pre[1]["hooks"][0]["command"],
        "cantus context --stdin-hook --format hook"
    );

    // Second install is idempotent and does not duplicate entries.
    let second = run_cantus(
        tmp.path(),
        &["hook", "install", "--host", "claude", "--json"],
    );
    assert_eq!(second.status.code(), Some(0));
    let second_report: Value = serde_json::from_slice(&second.stdout).unwrap();
    assert_eq!(second_report["status"], "already_installed");

    let parsed_again: Value =
        serde_json::from_str(&fs::read_to_string(&settings_path).unwrap()).unwrap();
    assert_eq!(
        parsed_again["hooks"]["PreToolUse"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // Verify Cursor & Codex hosts also succeed cleanly.
    let cursor_out = run_cantus(
        tmp.path(),
        &["hook", "install", "--host", "cursor", "--dry-run", "--json"],
    );
    assert_eq!(cursor_out.status.code(), Some(0));
    assert!(!tmp.path().join(".cursor/hooks.json").exists());

    let codex_out = run_cantus(
        tmp.path(),
        &["hook", "install", "--host", "codex", "--json"],
    );
    assert_eq!(codex_out.status.code(), Some(0));
    assert!(
        tmp.path()
            .join(".agents/skills/cantus-context/SKILL.md")
            .is_file()
    );
    for skill in [
        "cantus-prelude",
        "cantus-score",
        "cantus-play",
        "cantus-tuner",
    ] {
        assert!(
            tmp.path()
                .join(format!(".agents/skills/{skill}/SKILL.md"))
                .is_file(),
            "expected embedded skill {skill} to be installed"
        );
    }
}

#[test]
fn test_taste_flywheel_end_to_end() {
    let tmp = tempdir().unwrap();
    setup_mini_workspace(tmp.path());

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
            "crates/core/src/lib.rs",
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
