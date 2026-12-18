//! `cantus show <ID>` — inspect a contract's metadata and authoritative markdown content.

use std::fs;
use std::path::Path;
use std::process::ExitCode;

use anyhow::{Context, Result, anyhow};
use cantus_core::ContractDef;
use clap::Args;
use serde::Serialize;

use crate::workspace::{load_manifest, resolve_repo_path};

/// Arguments for `cantus show`.
#[derive(Debug, Args)]
pub struct ShowArgs {
    /// Contract ID (exact match preferred, case-insensitive fallback).
    pub id: String,

    /// Emit JSON with contract metadata and full markdown content.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Serialize)]
struct ShowOutput<'a> {
    contract: &'a ContractDef,
    content: String,
}

/// Execute `cantus show`.
pub fn run(root: &Path, args: &ShowArgs) -> Result<ExitCode> {
    let manifest = load_manifest(root)?;

    let contract = manifest
        .contract
        .iter()
        .find(|c| c.id == args.id)
        .or_else(|| {
            manifest
                .contract
                .iter()
                .find(|c| c.id.eq_ignore_ascii_case(&args.id))
        })
        .ok_or_else(|| {
            let available: Vec<&str> = manifest.contract.iter().map(|c| c.id.as_str()).collect();
            if available.is_empty() {
                anyhow!(
                    "contract `{}` not found (no contracts declared in cantus.toml)",
                    args.id
                )
            } else {
                anyhow!(
                    "contract `{}` not found (available: {})",
                    args.id,
                    available.join(", ")
                )
            }
        })?;

    let doc_path = resolve_repo_path(root, &contract.path)?;
    let content = fs::read_to_string(&doc_path)
        .with_context(|| format!("failed to read contract document `{}`", doc_path.display()))?;

    if args.json {
        let payload = ShowOutput { contract, content };
        println!("{}", serde_json::to_string_pretty(&payload)?);
    } else {
        println!("Contract : {}", contract.id);
        println!("Path     : {}", contract.path);
        if !contract.owns.is_empty() {
            println!("Owns     : {}", contract.owns.join(", "));
        }
        if !contract.paths.is_empty() {
            println!("Paths    : {}", contract.paths.join(", "));
        }
        println!("Summary  : {}", contract.summary);
        if !contract.invariants.is_empty() {
            println!("Invariants:");
            for inv in &contract.invariants {
                println!("  ! {inv}");
            }
        }
        println!("\n---\n");
        print!("{content}");
        if !content.ends_with('\n') {
            println!();
        }
    }

    Ok(ExitCode::SUCCESS)
}
