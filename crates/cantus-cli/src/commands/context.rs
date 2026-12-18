//! `cantus context` — ultra-fast bounded governance recall for PreToolUse hooks and handoffs.

use std::io::Read;
use std::path::Path;
use std::process::ExitCode;

use anyhow::{Result, anyhow};
use cantus_core::{ContextBudget, compile_context, format_hook_output};
use clap::{Args, ValueEnum};

use crate::workspace::{
    load_manifest, load_taste_rules, resolve_root, to_repo_relative, try_resolve_root_for_hook,
};

/// Output format for `cantus context`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ContextFormat {
    /// Bounded compact plain-text hook output.
    Hook,
    /// Structured JSON bundle.
    Json,
}

/// Arguments for `cantus context`.
#[derive(Debug, Args)]
pub struct ContextArgs {
    /// Target file or directory path (repo-relative or absolute inside repo root).
    #[arg(long, value_name = "PATH")]
    pub for_path: Option<String>,

    /// Read a PreToolUse hook JSON payload from stdin and extract its target file path.
    #[arg(long)]
    pub stdin_hook: bool,

    /// Output format (`hook` or `json`).
    #[arg(long, value_enum, default_value_t = ContextFormat::Hook)]
    pub format: ContextFormat,

    /// Maximum rendered lines in `hook` format.
    #[arg(long, default_value_t = 20)]
    pub max_lines: usize,

    /// Maximum UTF-8 byte size in `hook` format.
    #[arg(long, default_value_t = 1536)]
    pub max_bytes: usize,
}

/// Execute `cantus context` without invoking git or cargo (guaranteed < 50 ms).
pub fn run(explicit_root: Option<&Path>, args: &ContextArgs) -> Result<ExitCode> {
    if args.for_path.is_none() && !args.stdin_hook {
        return Err(anyhow!(
            "either `--for-path <PATH>` or `--stdin-hook` must be provided"
        ));
    }

    let raw_target = if let Some(path) = &args.for_path {
        Some(path.clone())
    } else if args.stdin_hook {
        extract_path_from_stdin()
    } else {
        None
    };

    let Some(target) = raw_target else {
        // Silent exit 0 when `--stdin-hook` payload has no file path.
        return Ok(ExitCode::SUCCESS);
    };

    let root = if args.stdin_hook && args.for_path.is_none() {
        let Some(found) = try_resolve_root_for_hook(explicit_root, Some(&target)) else {
            return Ok(ExitCode::SUCCESS);
        };
        found
    } else {
        resolve_root(explicit_root, false)?
    };

    let Some(rel_path) = to_repo_relative(&root, &target) else {
        // Target lies outside repository root: stay silent and exit 0.
        return Ok(ExitCode::SUCCESS);
    };

    let manifest = load_manifest(&root)?;
    let taste_rules = load_taste_rules(&root, &manifest)?;
    let bundle = compile_context(&manifest, &taste_rules, &rel_path);

    match args.format {
        ContextFormat::Hook => {
            let budget = ContextBudget {
                max_lines: args.max_lines,
                max_bytes: args.max_bytes,
            };
            let output = format_hook_output(&bundle, &budget);
            if !output.is_empty() {
                println!("{output}");
            }
        }
        ContextFormat::Json => {
            let rendered = serde_json::to_string_pretty(&bundle)?;
            println!("{rendered}");
        }
    }

    Ok(ExitCode::SUCCESS)
}

fn extract_path_from_stdin() -> Option<String> {
    let mut buf = String::new();
    std::io::stdin().read_to_string(&mut buf).ok()?;
    extract_path_from_hook_json(&buf)
}

/// Extract a target file path from a PreToolUse hook JSON payload.
pub fn extract_path_from_hook_json(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let val: serde_json::Value = serde_json::from_str(trimmed).ok()?;

    let candidates = [
        val.pointer("/tool_input/file_path"),
        val.pointer("/tool_input/path"),
        val.pointer("/tool_input/target_file"),
        val.get("file_path"),
        val.get("path"),
    ];

    for candidate in candidates.into_iter().flatten() {
        if let Some(s) = candidate.as_str() {
            let trimmed_path = s.trim();
            if !trimmed_path.is_empty() {
                return Some(trimmed_path.to_string());
            }
        }
    }

    None
}
