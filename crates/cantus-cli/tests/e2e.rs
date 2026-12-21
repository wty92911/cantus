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
/// 2-crate layout for authentic self-bootstrap verification.
fn setup_real_cantus_bootstrap(root: &Path) {
    fs::create_dir_all(root.join("docs")).unwrap();
    fs::create_dir_all(root.join(".cantus")).unwrap();
    fs::create_dir_all(root.join("crates/cantus-core/src")).unwrap();
    fs::create_dir_all(root.join("crates/cantus-cli/src")).unwrap();

    let real_manifest = fs::read_to_string(repo_root_manifest_path())
        .expect("failed to read real repository cantus.toml");
    fs::write(root.join("cantus.toml"), real_manifest).unwrap();

    fs::write(
        root.join("Cargo.toml"),
        "[workspace]\nresolver = \"2\"\nmembers = [\"crates/cantus-core\", \"crates/cantus-cli\"]\n",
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
        root.join("crates/cantus-cli/Cargo.toml"),
        "[package]\nname = \"cantus-cli\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\ncantus-core = { path = \"../cantus-core\" }\n",
    )
    .unwrap();
    fs::write(
        root.join("crates/cantus-cli/src/main.rs"),
        "fn main() { let _ = cantus_core::pure_fn(); }\n",
    )
    .unwrap();

    fs::write(
        root.join("docs/00-cantus-m0.md"),
        "# CANTUS-00 · Architecture\n\nPure 2-crate CLI.\n",
    )
    .unwrap();
    fs::write(
        root.join("docs/01-core-validation-and-context.md"),
        "# CANTUS-01 · Core Validation & Context\n\nPure in-memory engine.\n",
    )
    .unwrap();

    fs::write(
        root.join(".cantus/taste.md"),
        "# Taste\n\n- **T-01 [职责边界优先]**：不为假想需求提前抽象。\n- **T-02 [确定性优先]**：用静态检查拦截边界违规。\n",
    )
    .unwrap();
}

#[test]
fn test_init_creates_manifest_docs_and_taste_idempotently() {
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
    // Does not scatter `.agents/skills/` until `cantus hook install` is invoked.
    assert!(!tmp.path().join(".agents/skills").exists());

    let init_again = run_cantus(tmp.path(), &["init"]);
    assert_eq!(init_again.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&init_again.stdout).contains("skipped"));

    let check_out = run_cantus(tmp.path(), &["check", "--json"]);
    assert_eq!(check_out.status.code(), Some(0));
    let report: Value = serde_json::from_slice(&check_out.stdout).unwrap();
    assert_eq!(report["ok"], Value::Bool(true));
    assert_eq!(report["summary"]["error_count"], Value::from(0));
}

#[test]
fn test_real_bootstrap_negative_injection_1_missing_bound_path_exits_1() {
    let tmp = tempdir().unwrap();
    setup_real_cantus_bootstrap(tmp.path());

    let clean = run_cantus(tmp.path(), &["check", "--strict"]);
    assert_eq!(
        clean.status.code(),
        Some(0),
        "clean stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&clean.stdout),
        String::from_utf8_lossy(&clean.stderr)
    );

    fs::remove_file(tmp.path().join("docs/00-cantus-m0.md")).unwrap();

    let out = run_cantus(tmp.path(), &["check", "--strict", "--json"]);
    assert_eq!(out.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["ok"], Value::Bool(false));
    let errors = report["errors"].as_array().unwrap();
    assert!(errors.iter().any(|e| e["kind"] == "missing_path"));
}

#[test]
fn test_real_bootstrap_negative_injection_2_duplicate_topic_owner_exits_1() {
    let tmp = tempdir().unwrap();
    setup_real_cantus_bootstrap(tmp.path());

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
    assert!(
        report["errors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "duplicate_topic_owner")
    );
}

#[test]
fn test_real_bootstrap_negative_injection_3_unused_cargo_forbidden_dep_and_reverse_dep_exit_1() {
    let tmp = tempdir().unwrap();
    setup_real_cantus_bootstrap(tmp.path());

    // Injection 3a (cargo metadata path): renamed `rusqlite` in Cargo.toml, unused in `.rs`.
    fs::write(
        tmp.path().join("crates/cantus-core/Cargo.toml"),
        "[package]\nname = \"cantus-core\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\ndb = { package = \"rusqlite\", version = \"0.32\" }\n",
    )
    .unwrap();

    let out_meta = run_cantus(tmp.path(), &["check", "--strict", "--json"]);
    assert_eq!(out_meta.status.code(), Some(1));
    let report_meta: Value = serde_json::from_slice(&out_meta.stdout).unwrap();
    assert!(
        report_meta["errors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "forbidden_import"
                && e["location"] == "crates/cantus-core/Cargo.toml")
    );

    // Injection 3b (TOML fallback path): adds reverse dep `cantus-core` -> `cantus-cli`.
    fs::write(
        tmp.path().join("crates/cantus-core/Cargo.toml"),
        "[package]\nname = \"cantus-core\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\ndb = { package = \"rusqlite\", version = \"0.32\" }\ncantus-cli = { path = \"../cantus-cli\" }\n",
    )
    .unwrap();

    let out = run_cantus(tmp.path(), &["check", "--strict", "--json"]);
    assert_eq!(out.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let errors = report["errors"].as_array().unwrap();
    assert!(errors.iter().any(|e| e["kind"] == "forbidden_import"));
    assert!(errors.iter().any(|e| e["kind"] == "forbidden_module_dep"));
}

#[test]
fn test_real_bootstrap_negative_injection_4_unmapped_watch_root_file_strict_exits_2() {
    let tmp = tempdir().unwrap();
    setup_real_cantus_bootstrap(tmp.path());

    run_git(tmp.path(), &["init"]);
    run_git(tmp.path(), &["config", "user.email", "test@cantus.local"]);
    run_git(tmp.path(), &["config", "user.name", "Cantus Test"]);
    run_git(tmp.path(), &["add", "."]);
    run_git(tmp.path(), &["commit", "-m", "baseline"]);

    assert_eq!(
        run_cantus(tmp.path(), &["check", "--strict"]).status.code(),
        Some(0)
    );

    fs::create_dir_all(tmp.path().join("crates/orphan/src")).unwrap();
    fs::write(
        tmp.path().join("crates/orphan/src/lib.rs"),
        "pub fn unmapped() {}\n",
    )
    .unwrap();

    let non_strict = run_cantus(tmp.path(), &["check", "--json"]);
    assert_eq!(non_strict.status.code(), Some(0));
    let non_strict_report: Value = serde_json::from_slice(&non_strict.stdout).unwrap();
    assert_eq!(
        non_strict_report["unmapped_changes"],
        serde_json::json!(["crates/orphan/src/lib.rs"])
    );

    let strict = run_cantus(tmp.path(), &["check", "--strict", "--json"]);
    assert_eq!(strict.status.code(), Some(2));
    let base_check = run_cantus(tmp.path(), &["check", "--base", "HEAD", "--strict"]);
    assert_eq!(base_check.status.code(), Some(2));
}

#[test]
fn test_check_validates_research_spike_and_study_cards() {
    let tmp = tempdir().unwrap();
    setup_real_cantus_bootstrap(tmp.path());
    fs::create_dir_all(tmp.path().join("docs/research")).unwrap();

    // Incomplete spike fails `cantus check`.
    let spike_path = tmp.path().join("docs/research/spike-latency.md");
    fs::write(&spike_path, "# Spike\n\n- Decision: TBD\n").unwrap();

    let fail_out = run_cantus(tmp.path(), &["check", "--json"]);
    assert_eq!(fail_out.status.code(), Some(1));
    let fail_json: Value = serde_json::from_slice(&fail_out.stdout).unwrap();
    assert!(
        fail_json["errors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "invalid_research_card"
                && e["location"] == "docs/research/spike-latency.md")
    );

    // Completed spike passes `cantus check`.
    fs::write(
        &spike_path,
        "# Spike · latency\n\n- Decision: GO\n- Measured: 4.1 ms\n",
    )
    .unwrap();
    let pass_out = run_cantus(tmp.path(), &["check", "--strict"]);
    assert_eq!(pass_out.status.code(), Some(0));
}

#[test]
fn test_context_strict_raw_stdout_budget_multiline_and_host_json_protocols() {
    let tmp = tempdir().unwrap();
    setup_real_cantus_bootstrap(tmp.path());

    let mut taste_md = String::from("# Taste\n\n");
    for i in 1..=25 {
        taste_md.push_str(&format!(
            "- **T-{i:02} [品味]**：保持克制，不引入多余抽象层和不必要的间接调用（规则 {i}）。\n"
        ));
    }
    fs::write(tmp.path().join(".cantus/taste.md"), taste_md).unwrap();

    // 1. Plain hook format respects 20 lines & 1536 raw stdout bytes.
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
    assert!(out.stdout.len() <= 1536);
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(!stdout.trim().is_empty());
    assert!(stdout.lines().count() <= 20);
    assert!(stdout.contains("CANTUS-01"));
    assert!(stdout.contains("cantus-core"));
    assert!(stdout.contains("forbid_patterns: std::fs, std::process"));

    // Tight byte cap check.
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
    assert!(tight.stdout.len() <= 200);

    // 2. Claude & Cursor host JSON protocols.
    let abs_file = tmp.path().join("crates/cantus-core/src/lib.rs");
    let hook_input = serde_json::json!({
        "tool_name": "Edit",
        "tool_input": { "file_path": abs_file.to_string_lossy() }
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

    // 3. Silent exit 0 outside repo root.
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
fn test_hook_install_claude_cursor_and_codex_idempotency_and_single_skill() {
    let tmp = tempdir().unwrap();
    setup_real_cantus_bootstrap(tmp.path());

    let claude_dir = tmp.path().join(".claude");
    fs::create_dir_all(&claude_dir).unwrap();
    let settings_path = claude_dir.join("settings.json");
    fs::write(
        &settings_path,
        r#"{"model": "claude-sonnet-4", "hooks": {"PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "echo hi"}]}]}}"#,
    )
    .unwrap();

    // Claude install merges without clobbering existing keys and installs single `cantus` skill.
    let first_claude = run_cantus(
        tmp.path(),
        &["hook", "install", "--host", "claude", "--json"],
    );
    assert_eq!(first_claude.status.code(), Some(0));
    let parsed: Value = serde_json::from_str(&fs::read_to_string(&settings_path).unwrap()).unwrap();
    assert_eq!(parsed["model"], "claude-sonnet-4");
    assert_eq!(parsed["hooks"]["PreToolUse"].as_array().unwrap().len(), 2);
    assert!(tmp.path().join(".agents/skills/cantus/SKILL.md").is_file());

    // Second install is idempotent.
    let second_claude = run_cantus(
        tmp.path(),
        &["hook", "install", "--host", "claude", "--json"],
    );
    let second_json: Value = serde_json::from_slice(&second_claude.stdout).unwrap();
    assert_eq!(second_json["status"], "already_installed");

    // Cursor install writes lowercase `preToolUse`.
    let cursor_out = run_cantus(
        tmp.path(),
        &["hook", "install", "--host", "cursor", "--json"],
    );
    assert_eq!(cursor_out.status.code(), Some(0));
    let cursor_parsed: Value =
        serde_json::from_str(&fs::read_to_string(tmp.path().join(".cursor/hooks.json")).unwrap())
            .unwrap();
    assert_eq!(
        cursor_parsed["hooks"]["preToolUse"][0]["command"],
        "cantus context --stdin-hook --format hook --hook-host cursor"
    );

    // Codex install reports already_installed because `.agents/skills/cantus/SKILL.md` exists.
    let codex_out = run_cantus(
        tmp.path(),
        &["hook", "install", "--host", "codex", "--json"],
    );
    assert_eq!(codex_out.status.code(), Some(0));
    let codex_json: Value = serde_json::from_slice(&codex_out.stdout).unwrap();
    assert_eq!(codex_json["status"], "already_installed");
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

    let bad_base = run_cantus(tmp.path(), &["check", "--base", "cantus.toml"]);
    assert_eq!(bad_base.status.code(), Some(1));

    fs::create_dir_all(tmp.path().join("crates/orphan/src")).unwrap();
    run_git(
        tmp.path(),
        &[
            "mv",
            "crates/cantus-core/src/lib.rs",
            "crates/orphan/src/moved.rs",
        ],
    );

    for args in [
        &["check", "--strict", "--json"][..],
        &["check", "--base", "HEAD", "--strict", "--json"][..],
    ] {
        let out = run_cantus(tmp.path(), args);
        assert_eq!(out.status.code(), Some(2));
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(
            report["affected_contracts"],
            serde_json::json!(["CANTUS-01"])
        );
        assert_eq!(
            report["ancestor_contracts"],
            serde_json::json!(["CANTUS-00"])
        );
        assert_eq!(
            report["unmapped_changes"],
            serde_json::json!(["crates/orphan/src/moved.rs"])
        );
    }
}

#[test]
fn test_parent_doc_change_propagates_needs_recheck_and_map_works() {
    let tmp = tempdir().unwrap();
    setup_real_cantus_bootstrap(tmp.path());

    run_git(tmp.path(), &["init"]);
    run_git(tmp.path(), &["config", "user.email", "test@cantus.local"]);
    run_git(tmp.path(), &["config", "user.name", "Cantus Test"]);
    run_git(tmp.path(), &["add", "."]);
    run_git(tmp.path(), &["commit", "-m", "baseline"]);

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
    assert_eq!(report["needs_recheck"], serde_json::json!(["CANTUS-01"]));

    let map_out = run_cantus(tmp.path(), &["map"]);
    assert_eq!(map_out.status.code(), Some(0));
    let map_text = String::from_utf8_lossy(&map_out.stdout);
    assert!(map_text.contains("CANTUS-00"));
    assert!(map_text.contains("CANTUS-01"));
    assert!(map_text.contains("no-io-in-cantus-core"));
}

#[test]
fn test_show_contract_and_rejects_traversal_and_symlink_escape() {
    let tmp = tempdir().unwrap();
    setup_real_cantus_bootstrap(tmp.path());

    let out = run_cantus(tmp.path(), &["show", "cantus-00", "--json"]);
    assert_eq!(out.status.code(), Some(0));
    let payload: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(payload["contract"]["id"], "CANTUS-00");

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
    }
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

    let all_out = run_cantus(tmp.path(), &["verify", "--json"]);
    assert_eq!(all_out.status.code(), Some(1));
    let all_json: Value = serde_json::from_slice(&all_out.stdout).unwrap();
    assert_eq!(all_json["ok"], Value::Bool(false));
    assert_eq!(all_json["passed_count"], 1);
    assert_eq!(all_json["failed_count"], 2);
    assert_eq!(all_json["required_failed_count"], 1);

    let opt_out = run_cantus(
        tmp.path(),
        &["verify", "--only", "step-1,step-optional-fail", "--json"],
    );
    assert_eq!(opt_out.status.code(), Some(0));
    let opt_json: Value = serde_json::from_slice(&opt_out.stdout).unwrap();
    assert_eq!(opt_json["ok"], Value::Bool(true));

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

    let bad_only = run_cantus(tmp.path(), &["verify", "--only", "nonexistent"]);
    assert_eq!(bad_only.status.code(), Some(1));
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
        "pub fn bad() { let _ = Command::new(\"osascript\"); }\n",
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

    let check_out = run_cantus(tmp.path(), &["check", "--json"]);
    assert_eq!(check_out.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&check_out.stdout).unwrap();
    let errors = report["errors"].as_array().unwrap();
    assert_eq!(errors.len(), 3, "unexpected errors: {report}");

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
fn test_global_taste_inheritance_no_global_and_taste_add_list() {
    let tmp = tempdir().unwrap();
    setup_real_cantus_bootstrap(tmp.path());

    let global_dir = tempdir().unwrap();
    let global_taste_path = global_dir.path().join("global-taste.md");
    let global_taste_str = global_taste_path.to_string_lossy().to_string();

    // 1. Add a global taste rule from OUTSIDE any repo (pure file atomic write, no `.db` created).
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
    assert_eq!(add_global.status.code(), Some(0));
    let add_global_json: Value = serde_json::from_slice(&add_global.stdout).unwrap();
    assert_eq!(add_global_json["scope"], "global");
    assert_eq!(add_global_json["rule"]["id"], "T-01");
    assert!(global_taste_path.is_file());
    assert!(!global_taste_path.with_extension("db").exists());

    // 2. Add a repo taste rule and verify idempotency on duplicate add.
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
    assert_eq!(add_repo_json["rule"]["id"], "T-03");

    let add_dup = run_cantus_with_env(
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
    let add_dup_json: Value = serde_json::from_slice(&add_dup.stdout).unwrap();
    assert_eq!(add_dup_json["rule"]["id"], "T-03");

    // 3. `cantus taste list`, `context`, and `map` merge global + repo and honor `--no-global`.
    let list_merged = run_cantus_with_env(
        tmp.path(),
        &["taste", "list", "--json"],
        &[("CANTUS_GLOBAL_TASTE", &global_taste_str)],
    );
    let list_json: Value = serde_json::from_slice(&list_merged.stdout).unwrap();
    let list_arr = list_json.as_array().unwrap();
    assert!(
        list_arr
            .iter()
            .any(|r| r["source"] == "global" && r["category"] == "极简UI")
    );
    assert!(
        list_arr
            .iter()
            .any(|r| r["source"] == "repo" && r["category"] == "单测闭环")
    );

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
    let ctx_ng_json: Value = serde_json::from_slice(&ctx_no_global.stdout).unwrap();
    assert!(
        !ctx_ng_json["taste_rules"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["source"] == "global")
    );

    let map_out = run_cantus_with_env(
        tmp.path(),
        &["map"],
        &[("CANTUS_GLOBAL_TASTE", &global_taste_str)],
    );
    assert_eq!(map_out.status.code(), Some(0));
    let map_text = String::from_utf8_lossy(&map_out.stdout);
    assert!(map_text.contains("repo") && map_text.contains("global"));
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

    fs::write(
        tmp.path().join("crates/cantus-core/src/lib.rs"),
        "pub fn pure_fn() -> u32 { 99 }\n",
    )
    .unwrap();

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
                && w["location"] == "docs/01-core-validation-and-context.md")
    );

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
