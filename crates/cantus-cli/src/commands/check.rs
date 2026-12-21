//! `cantus check` — deterministic validation of `cantus.toml`, module topology, imports, and diff impact.

use std::path::Path;
use std::process::ExitCode;

use anyhow::Result;
use cantus_core::{CheckReport, Violation, ViolationKind, validate_repo};
use clap::Args;

use crate::scanner::build_repo_snapshot;
use crate::workspace::load_manifest;

/// Arguments for `cantus check`.
#[derive(Debug, Args)]
pub struct CheckArgs {
    /// Git base ref or commit SHA used to compute `changed_files` via `git diff --name-status <SHA>`.
    #[arg(long, value_name = "SHA")]
    pub base: Option<String>,

    /// Fail with exit code 2 when any changed file under `watch_roots` is unmapped.
    #[arg(long)]
    pub strict: bool,

    /// Emit machine-readable JSON report to stdout.
    #[arg(long)]
    pub json: bool,
}

/// Execute `cantus check`.
pub fn run(root: &Path, args: &CheckArgs) -> Result<ExitCode> {
    let manifest = load_manifest(root)?;
    let snapshot = build_repo_snapshot(root, &manifest, args.base.as_deref())?;
    let report = validate_repo(&manifest, &snapshot);

    if args.json {
        let rendered = serde_json::to_string_pretty(&report)?;
        println!("{rendered}");
    } else {
        print_human_report(&report, args.strict);
    }

    if !report.ok {
        return Ok(ExitCode::from(1));
    }
    if args.strict && !report.unmapped_changes.is_empty() {
        return Ok(ExitCode::from(2));
    }
    Ok(ExitCode::SUCCESS)
}

fn print_human_report(report: &CheckReport, strict: bool) {
    let strict_failed = report.ok && strict && !report.unmapped_changes.is_empty();

    if !report.ok {
        println!(
            "cantus check: FAILED ({} error(s), {} warning(s))",
            report.summary.error_count, report.summary.warning_count
        );
    } else if strict_failed {
        println!(
            "cantus check: STRICT FAILED ({} unmapped change(s) under watch_roots)",
            report.summary.unmapped_change_count
        );
    } else {
        println!(
            "cantus check: OK (0 errors, {} warning(s), {} affected contract(s), {} unmapped change(s))",
            report.summary.warning_count,
            report.summary.affected_contract_count,
            report.summary.unmapped_change_count
        );
    }

    if !report.errors.is_empty() {
        println!("\nErrors:");
        for err in &report.errors {
            print_violation("error", err);
        }
    }

    if !report.warnings.is_empty() {
        println!("\nWarnings:");
        for warn in &report.warnings {
            print_violation("warn", warn);
        }
    }

    if !report.affected_contracts.is_empty() {
        println!(
            "\nAffected contracts: {}",
            report.affected_contracts.join(", ")
        );
    }

    if !report.ancestor_contracts.is_empty() {
        println!(
            "Ancestor contracts: {}",
            report.ancestor_contracts.join(", ")
        );
    }

    if !report.needs_recheck.is_empty() {
        println!(
            "Needs recheck (parent/upstream changed): {}",
            report.needs_recheck.join(", ")
        );
    }

    if !report.unmapped_changes.is_empty() {
        println!("\nUnmapped changes under watch_roots:");
        for path in &report.unmapped_changes {
            println!("  - {path}");
        }
    }
}

fn print_violation(level: &str, v: &Violation) {
    let kind = violation_kind_label(v.kind);
    match &v.location {
        Some(loc) => println!("  [{level}][{kind}] ({}) {loc}: {}", v.subject, v.message),
        None => println!("  [{level}][{kind}] ({}): {}", v.subject, v.message),
    }
}

fn violation_kind_label(kind: ViolationKind) -> &'static str {
    match kind {
        ViolationKind::SchemaVersion => "schema_version",
        ViolationKind::InvalidPathPattern => "invalid_path_pattern",
        ViolationKind::MissingPath => "missing_path",
        ViolationKind::DuplicateTopicOwner => "duplicate_topic_owner",
        ViolationKind::DuplicateContractId => "duplicate_contract_id",
        ViolationKind::UnknownContractRef => "unknown_contract_ref",
        ViolationKind::ContractCycle => "contract_cycle",
        ViolationKind::DuplicateModuleName => "duplicate_module_name",
        ViolationKind::UnknownModuleDep => "unknown_module_dep",
        ViolationKind::ForbiddenModuleDep => "forbidden_module_dep",
        ViolationKind::ModuleCycle => "module_cycle",
        ViolationKind::ForbiddenImport => "forbidden_import",
        ViolationKind::InvalidPatternRule => "invalid_pattern_rule",
        ViolationKind::ForbiddenPattern => "forbidden_pattern",
        ViolationKind::InvalidResearchCard => "invalid_research_card",
        ViolationKind::DocTooLong => "doc_too_long",
        ViolationKind::DocPseudocodeBlock => "doc_pseudocode_block",
        ViolationKind::DocPlaceholder => "doc_placeholder",
        ViolationKind::ContractDrift => "contract_drift",
        ViolationKind::UnmappedChange => "unmapped_change",
    }
}
