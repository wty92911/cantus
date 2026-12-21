//! `cantus verify` — execute declared `[[verifier]]` commands from `cantus.toml` in order.

use std::collections::HashSet;
use std::path::Path;
use std::process::{Command, ExitCode};
use std::time::Instant;

use anyhow::{Context, Result, anyhow};
use cantus_core::VerifierDef;
use clap::Args;
use serde::Serialize;

use crate::workspace::load_manifest;

/// Arguments for `cantus verify`.
#[derive(Debug, Args)]
pub struct VerifyArgs {
    /// Run only the specified verifier ID(s) (repeatable or comma-separated).
    #[arg(long = "only", value_name = "ID", value_delimiter = ',')]
    pub only: Vec<String>,

    /// Run only verifiers with `required = true`.
    #[arg(long)]
    pub required_only: bool,

    /// Emit machine-readable JSON verification report to stdout.
    #[arg(long)]
    pub json: bool,
}

/// Execution outcome of a single `[[verifier]]` command.
#[derive(Debug, Clone, Serialize)]
pub struct VerifierResult {
    /// Verifier ID from `cantus.toml`.
    pub id: String,
    /// Executed shell command.
    pub cmd: String,
    /// Whether this verifier is mandatory.
    pub required: bool,
    /// True when the command exited with code 0.
    pub passed: bool,
    /// Process exit code, or `None` if terminated by signal / spawn failure.
    pub exit_code: Option<i32>,
    /// Elapsed execution time in milliseconds.
    pub duration_ms: u64,
    /// Captured stdout.
    pub stdout: String,
    /// Captured stderr.
    pub stderr: String,
}

/// Structured report emitted by `cantus verify --json`.
#[derive(Debug, Clone, Serialize)]
pub struct VerifyReport {
    /// True when every executed `required = true` verifier passed.
    pub ok: bool,
    /// Number of executed verifiers that passed.
    pub passed_count: usize,
    /// Number of executed verifiers that failed (required + optional).
    pub failed_count: usize,
    /// Number of failed verifiers with `required = true`.
    pub required_failed_count: usize,
    /// Total elapsed wall-clock milliseconds across all executed verifiers.
    pub total_duration_ms: u64,
    /// Per-verifier execution results in declaration order.
    pub results: Vec<VerifierResult>,
}

/// Execute `cantus verify`.
pub fn run(root: &Path, args: &VerifyArgs) -> Result<ExitCode> {
    let manifest = load_manifest(root)?;
    let selected = select_verifiers(&manifest.verifier, &args.only, args.required_only)?;

    let overall_start = Instant::now();
    let mut results = Vec::with_capacity(selected.len());
    for verifier in selected {
        results.push(run_single_verifier(root, verifier));
    }
    let total_duration_ms = u64::try_from(overall_start.elapsed().as_millis()).unwrap_or(u64::MAX);

    let passed_count = results.iter().filter(|r| r.passed).count();
    let failed_count = results.len().saturating_sub(passed_count);
    let required_failed_count = results.iter().filter(|r| r.required && !r.passed).count();
    let ok = required_failed_count == 0;

    let report = VerifyReport {
        ok,
        passed_count,
        failed_count,
        required_failed_count,
        total_duration_ms,
        results,
    };

    if args.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        print_human_report(&report);
    }

    if report.ok {
        Ok(ExitCode::SUCCESS)
    } else {
        Ok(ExitCode::from(1))
    }
}

fn select_verifiers<'a>(
    verifiers: &'a [VerifierDef],
    only: &[String],
    required_only: bool,
) -> Result<Vec<&'a VerifierDef>> {
    let mut filter_set: HashSet<&str> = HashSet::new();
    for raw_id in only {
        let trimmed = raw_id.trim();
        if trimmed.is_empty() {
            return Err(anyhow!("`--only` verifier ID must not be empty"));
        }
        if !verifiers.iter().any(|v| v.id == trimmed) {
            let available: Vec<&str> = verifiers.iter().map(|v| v.id.as_str()).collect();
            if available.is_empty() {
                return Err(anyhow!(
                    "unknown verifier `{trimmed}` (no `[[verifier]]` entries declared in cantus.toml)"
                ));
            }
            return Err(anyhow!(
                "unknown verifier `{trimmed}` (available: {})",
                available.join(", ")
            ));
        }
        filter_set.insert(trimmed);
    }

    let selected: Vec<&VerifierDef> = verifiers
        .iter()
        .filter(|v| filter_set.is_empty() || filter_set.contains(v.id.as_str()))
        .filter(|v| !required_only || v.required)
        .collect();

    Ok(selected)
}

fn run_single_verifier(root: &Path, verifier: &VerifierDef) -> VerifierResult {
    let started = Instant::now();
    let output_res = spawn_shell_command(root, &verifier.cmd);
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

    match output_res {
        Ok(output) => {
            let passed = output.status.success();
            let exit_code = output.status.code();
            let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
            let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
            VerifierResult {
                id: verifier.id.clone(),
                cmd: verifier.cmd.clone(),
                required: verifier.required,
                passed,
                exit_code,
                duration_ms,
                stdout,
                stderr,
            }
        }
        Err(err) => VerifierResult {
            id: verifier.id.clone(),
            cmd: verifier.cmd.clone(),
            required: verifier.required,
            passed: false,
            exit_code: None,
            duration_ms,
            stdout: String::new(),
            stderr: format!("failed to execute verifier command: {err:#}"),
        },
    }
}

fn spawn_shell_command(root: &Path, cmd: &str) -> Result<std::process::Output> {
    #[cfg(windows)]
    let mut command = {
        let mut c = Command::new("cmd");
        c.args(["/C", cmd]);
        c
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut c = Command::new("sh");
        c.args(["-c", cmd]);
        c
    };

    command
        .current_dir(root)
        .output()
        .with_context(|| format!("failed to spawn shell for `{cmd}`"))
}

fn print_human_report(report: &VerifyReport) {
    if report.results.is_empty() {
        println!("cantus verify: OK (0 verifiers selected)");
        return;
    }

    for res in &report.results {
        let tag = if res.passed {
            "PASS"
        } else if res.required {
            "FAIL"
        } else {
            "WARN"
        };
        let req_label = if res.required { "required" } else { "optional" };
        println!(
            "[{tag}] {} ({req_label}, {} ms) — {}",
            res.id, res.duration_ms, res.cmd
        );
        if !res.passed {
            if !res.stdout.trim().is_empty() {
                for line in res.stdout.lines() {
                    println!("  stdout | {line}");
                }
            }
            if !res.stderr.trim().is_empty() {
                for line in res.stderr.lines() {
                    println!("  stderr | {line}");
                }
            }
        }
    }

    let status = if report.ok { "OK" } else { "FAILED" };
    println!(
        "\ncantus verify: {status} ({} passed, {} failed, {} required failed, {} ms)",
        report.passed_count,
        report.failed_count,
        report.required_failed_count,
        report.total_duration_ms
    );
}
