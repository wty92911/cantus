//! `cantus taste` — record human corrections, list ledger entries, distill clusters, and promote rules.

use std::fs;
use std::path::Path;
use std::process::ExitCode;

use anyhow::{Context, Result, anyhow};
use cantus_taste::{NewTasteEntry, TasteStore};
use clap::{Args, Subcommand};

use crate::workspace::{load_manifest, load_taste_rules, resolve_repo_path};

/// Arguments for `cantus taste`.
#[derive(Debug, Args)]
pub struct TasteArgs {
    /// Taste ledger action.
    #[command(subcommand)]
    pub command: TasteCommand,
}

/// Subcommands under `cantus taste`.
#[derive(Debug, Subcommand)]
pub enum TasteCommand {
    /// Record a human correction / rejection tuple `(scope, ai_proposal, human_decision, reason)`.
    Record(RecordArgs),
    /// List recorded taste entries (unpromoted by default).
    List(ListArgs),
    /// Group unpromoted entries by scope for distillation into `.cantus/taste.md`.
    Distill(DistillArgs),
    /// Promote a distilled rule into `.cantus/taste.md` and mark source entries as promoted.
    Promote(PromoteArgs),
}

/// Arguments for `cantus taste record`.
#[derive(Debug, Args)]
pub struct RecordArgs {
    /// Scope or topic tag (e.g. `arch`, `docs`, `cli`).
    #[arg(long, value_name = "SCOPE")]
    pub scope: String,

    /// What the AI proposed or produced.
    #[arg(long, value_name = "PROPOSAL")]
    pub ai: String,

    /// What the human lead decided instead.
    #[arg(long, value_name = "DECISION")]
    pub decision: String,

    /// Concise underlying rationale.
    #[arg(long, value_name = "REASON")]
    pub reason: String,

    /// Emit machine-readable JSON output.
    #[arg(long)]
    pub json: bool,
}

/// Arguments for `cantus taste list`.
#[derive(Debug, Args)]
pub struct ListArgs {
    /// Include already-promoted entries as well.
    #[arg(long)]
    pub all: bool,

    /// Emit machine-readable JSON output.
    #[arg(long)]
    pub json: bool,
}

/// Arguments for `cantus taste distill`.
#[derive(Debug, Args)]
pub struct DistillArgs {
    /// Emit machine-readable JSON output.
    #[arg(long)]
    pub json: bool,
}

/// Arguments for `cantus taste promote`.
#[derive(Debug, Args)]
pub struct PromoteArgs {
    /// Short category label for the promoted rule (e.g. `架构克制`).
    #[arg(long, value_name = "CATEGORY")]
    pub category: String,

    /// One-sentence operational rule to append to `.cantus/taste.md`.
    #[arg(long, value_name = "STATEMENT")]
    pub statement: String,

    /// Comma-separated ledger entry IDs to mark as promoted (e.g. `1,2`).
    #[arg(long, value_name = "IDS")]
    pub entries: Option<String>,

    /// Emit machine-readable JSON output.
    #[arg(long)]
    pub json: bool,
}

/// Execute `cantus taste`.
pub fn run(root: &Path, args: &TasteArgs) -> Result<ExitCode> {
    let manifest = load_manifest(root)?;
    let db_path = resolve_repo_path(root, &manifest.project.taste_db)?;
    let taste_md_path = resolve_repo_path(root, &manifest.project.taste_file)?;

    if let Some(parent) = db_path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create directory `{}`", parent.display()))?;
    }

    let store = TasteStore::open(&db_path)
        .with_context(|| format!("failed to open taste ledger `{}`", db_path.display()))?;

    match &args.command {
        TasteCommand::Record(rec) => {
            let input = NewTasteEntry {
                scope: rec.scope.clone(),
                ai_proposal: rec.ai.clone(),
                human_decision: rec.decision.clone(),
                reason: rec.reason.clone(),
            };
            let entry = store
                .record(&input)
                .context("failed to record taste entry")?;
            if rec.json {
                println!("{}", serde_json::to_string_pretty(&entry)?);
            } else {
                println!(
                    "recorded taste entry #{} [{}]: {} -> {}",
                    entry.id, entry.scope, entry.ai_proposal, entry.human_decision
                );
            }
        }
        TasteCommand::List(list_args) => {
            let entries = store
                .list(!list_args.all)
                .context("failed to list taste entries")?;
            if list_args.json {
                println!("{}", serde_json::to_string_pretty(&entries)?);
            } else if entries.is_empty() {
                if list_args.all {
                    println!("no taste entries recorded");
                } else {
                    println!("no unpromoted taste entries (pass --all to see promoted entries)");
                }
            } else {
                for entry in &entries {
                    let status = entry
                        .promoted_rule_id
                        .as_deref()
                        .map(|id| format!("promoted:{id}"))
                        .unwrap_or_else(|| "pending".to_string());
                    println!(
                        "#{} [{}] ({}) ai: {} | decision: {} | reason: {}",
                        entry.id,
                        entry.scope,
                        status,
                        entry.ai_proposal,
                        entry.human_decision,
                        entry.reason
                    );
                }
            }
        }
        TasteCommand::Distill(distill_args) => {
            let existing_rules = load_taste_rules(root, &manifest)?;
            let clusters = store
                .distill(&existing_rules)
                .context("failed to distill taste entries")?;
            if distill_args.json {
                println!("{}", serde_json::to_string_pretty(&clusters)?);
            } else if clusters.is_empty() {
                println!("no unpromoted taste entries ready for distillation");
            } else {
                for cluster in &clusters {
                    println!(
                        "scope `{}` ({} entries, suggested next rule: {}):",
                        cluster.scope,
                        cluster.entries.len(),
                        cluster.suggested_rule_id
                    );
                    for entry in &cluster.entries {
                        println!(
                            "  - #{}: ai `{}` -> decision `{}` (reason: {})",
                            entry.id, entry.ai_proposal, entry.human_decision, entry.reason
                        );
                    }
                }
            }
        }
        TasteCommand::Promote(promote_args) => {
            let entry_ids = parse_entry_ids(promote_args.entries.as_deref())?;
            if let Some(parent) = taste_md_path.parent() {
                fs::create_dir_all(parent).with_context(|| {
                    format!("failed to create directory `{}`", parent.display())
                })?;
            }
            let result = store
                .promote(
                    &taste_md_path,
                    &promote_args.category,
                    &promote_args.statement,
                    &entry_ids,
                )
                .context("failed to promote taste rule")?;
            if promote_args.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "promoted {} [{}]: {} (marked {} entry/entries, updated {})",
                    result.rule.id,
                    result.rule.category,
                    result.rule.statement,
                    result.entries_marked,
                    manifest.project.taste_file
                );
            }
        }
    }

    Ok(ExitCode::SUCCESS)
}

fn parse_entry_ids(raw: Option<&str>) -> Result<Vec<i64>> {
    let Some(text) = raw else {
        return Ok(Vec::new());
    };
    let mut ids = Vec::new();
    for part in text.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let id = trimmed.parse::<i64>().map_err(|_| {
            anyhow!(
                "invalid entry ID `{trimmed}` in `--entries`: expected comma-separated integers"
            )
        })?;
        ids.push(id);
    }
    Ok(ids)
}
