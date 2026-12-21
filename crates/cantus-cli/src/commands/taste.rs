//! `cantus taste` — manage repo `.cantus/taste.md` and global `~/.config/cantus/taste.md`.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result, anyhow};
use cantus_core::{TasteRule, TasteSource, next_rule_id, parse_taste_md, render_taste_md};
use clap::{Args, Subcommand};
use serde::Serialize;

use crate::workspace::{
    GLOBAL_TASTE_ENV, load_manifest, load_merged_taste_rules, resolve_global_taste_path,
    resolve_repo_path,
};

static TEMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Arguments for `cantus taste`.
#[derive(Debug, Args)]
pub struct TasteArgs {
    /// Taste rule action (`add` or `list`).
    #[command(subcommand)]
    pub command: TasteCommand,
}

/// Subcommands under `cantus taste`.
#[derive(Debug, Subcommand)]
pub enum TasteCommand {
    /// Append a taste rule to repo `.cantus/taste.md` (or global personal taste with `--global`).
    Add(AddArgs),
    /// List active taste rules (merged repo + global by default).
    List(ListArgs),
}

/// Arguments for `cantus taste add`.
#[derive(Debug, Args)]
pub struct AddArgs {
    /// Short category label for the rule (e.g. `平实命名`).
    #[arg(long, value_name = "CATEGORY")]
    pub category: String,

    /// One-sentence operational rule to append.
    #[arg(long, value_name = "STATEMENT")]
    pub statement: String,

    /// Write to personal global taste (`~/.config/cantus/taste.md` or `CANTUS_GLOBAL_TASTE`).
    #[arg(long)]
    pub global: bool,

    /// Emit machine-readable JSON output.
    #[arg(long)]
    pub json: bool,
}

/// Arguments for `cantus taste list`.
#[derive(Debug, Args)]
pub struct ListArgs {
    /// Disable inheriting personal global taste (`~/.config/cantus/taste.md`).
    #[arg(long)]
    pub no_global: bool,

    /// Emit machine-readable JSON output.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Serialize)]
struct AddOutput {
    rule: TasteRule,
    scope: TasteSource,
    target: String,
}

/// Return true when the command operates exclusively on global personal taste and
/// does not require a repository `cantus.toml`.
pub fn is_global_only(args: &TasteArgs) -> bool {
    matches!(&args.command, TasteCommand::Add(add_args) if add_args.global)
}

/// Execute global-only `cantus taste` commands without requiring a repository manifest.
pub fn run_global(args: &TasteArgs) -> Result<ExitCode> {
    let TasteCommand::Add(add_args) = &args.command else {
        return Err(anyhow!(
            "global execution is only supported for `cantus taste add --global`"
        ));
    };
    run_add_global(add_args)
}

/// Execute `cantus taste` inside a Cantus repository.
pub fn run(root: &Path, args: &TasteArgs) -> Result<ExitCode> {
    let manifest = load_manifest(root)?;

    match &args.command {
        TasteCommand::Add(add_args) => {
            if add_args.global {
                return run_add_global(add_args);
            }
            let taste_md_path = resolve_repo_path(root, &manifest.project.taste_file)?;
            let mut rule =
                append_rule_atomic(&taste_md_path, &add_args.category, &add_args.statement)?;
            rule.source = Some(TasteSource::Repo);
            let output = AddOutput {
                rule,
                scope: TasteSource::Repo,
                target: manifest.project.taste_file.clone(),
            };
            emit_add_output(&output, add_args.json)?;
        }
        TasteCommand::List(list_args) => {
            let rules = load_merged_taste_rules(root, &manifest, !list_args.no_global)?;
            if list_args.json {
                println!("{}", serde_json::to_string_pretty(&rules)?);
            } else if rules.is_empty() {
                println!("no taste rules configured");
            } else {
                let show_source = rules.iter().any(|r| r.source == Some(TasteSource::Global));
                for rule in &rules {
                    match (show_source, rule.source) {
                        (true, Some(src)) => println!(
                            "- {} [{}][{}]：{}",
                            rule.id,
                            src.as_str(),
                            rule.category,
                            rule.statement
                        ),
                        _ => println!("- {} [{}]：{}", rule.id, rule.category, rule.statement),
                    }
                }
            }
        }
    }

    Ok(ExitCode::SUCCESS)
}

fn run_add_global(add_args: &AddArgs) -> Result<ExitCode> {
    let global_md_path = resolve_global_taste_path().ok_or_else(|| {
        anyhow!(
            "cannot resolve global taste path (set `HOME` or `{GLOBAL_TASTE_ENV}` to a non-empty file path)"
        )
    })?;

    let mut rule = append_rule_atomic(&global_md_path, &add_args.category, &add_args.statement)?;
    rule.source = Some(TasteSource::Global);

    let output = AddOutput {
        rule,
        scope: TasteSource::Global,
        target: global_md_path.display().to_string(),
    };
    emit_add_output(&output, add_args.json)?;
    Ok(ExitCode::SUCCESS)
}

fn append_rule_atomic(taste_md_path: &Path, category: &str, statement: &str) -> Result<TasteRule> {
    let category = category.trim();
    let statement = statement.trim();
    if category.is_empty() {
        return Err(anyhow!("`--category` must not be empty"));
    }
    if statement.is_empty() {
        return Err(anyhow!("`--statement` must not be empty"));
    }

    let existing_content = match fs::read_to_string(taste_md_path) {
        Ok(content) => content,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(err) => {
            return Err(err)
                .with_context(|| format!("failed to read `{}`", taste_md_path.display()));
        }
    };

    let mut rules = parse_taste_md(&existing_content);
    if let Some(existing) = rules
        .iter()
        .find(|r| r.category == category && r.statement == statement)
        .cloned()
    {
        return Ok(existing);
    }

    let new_rule = TasteRule {
        id: next_rule_id(&rules),
        category: category.to_string(),
        statement: statement.to_string(),
        source: None,
    };
    rules.push(new_rule.clone());

    let rendered = render_taste_md(&rules);
    atomic_write(taste_md_path, rendered.as_bytes())
        .with_context(|| format!("failed to write `{}`", taste_md_path.display()))?;

    Ok(new_rule)
}

fn atomic_write(target: &Path, content: &[u8]) -> Result<(), std::io::Error> {
    let parent_dir = match target.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    fs::create_dir_all(parent_dir)?;

    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("taste.md");
    let pid = std::process::id();

    let (tmp_path, mut file) = create_unique_temp_file(parent_dir, file_name, pid)?;
    let write_res = (|| -> Result<(), std::io::Error> {
        file.write_all(content)?;
        file.sync_all()?;
        Ok(())
    })();
    drop(file);

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    if let Err(err) = fs::rename(&tmp_path, target) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    Ok(())
}

fn create_unique_temp_file(
    parent_dir: &Path,
    file_name: &str,
    pid: u32,
) -> Result<(PathBuf, fs::File), std::io::Error> {
    for _ in 0..64 {
        let seq = TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = parent_dir.join(format!(".{file_name}.tmp.{pid}.{seq}"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => return Ok((candidate, file)),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "unable to allocate unique temporary file for atomic write",
    ))
}

fn emit_add_output(output: &AddOutput, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(output)?);
    } else {
        println!(
            "added {} [{}][{}]: {} (updated {})",
            output.rule.id,
            output.scope.as_str(),
            output.rule.category,
            output.rule.statement,
            output.target
        );
    }
    Ok(())
}
