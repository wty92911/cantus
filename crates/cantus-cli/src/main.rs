//! Single-binary CLI entry point for Cantus.

#![forbid(unsafe_code)]

mod commands;
mod scanner;
mod workspace;

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Result;
use clap::{Parser, Subcommand};

use crate::commands::{check, context, hook, init, research, show, taste, verify, view};
use crate::workspace::resolve_root;

/// Cantus: zero-LLM, Git-native engineering truth manifest, research & spikes, bounded hook context, human overview, and taste ledger.
#[derive(Debug, Parser)]
#[command(name = "cantus", version, about)]
struct Cli {
    /// Repository root directory (defaults to nearest ancestor containing `cantus.toml`, or cwd for `init`).
    #[arg(long, global = true, value_name = "PATH")]
    root: Option<PathBuf>,

    /// Subcommand to execute.
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Idempotently initialize `cantus.toml`, `.cantus/taste.md`, `docs/00-cantus.md`, and 4 universal skills.
    Init(init::InitArgs),
    /// Validate `cantus.toml` path bindings, topic ownership, contract hierarchy, module topology, import/pattern rules, doc health, and diff impact.
    Check(check::CheckArgs),
    /// Execute declared `[[verifier]]` commands from `cantus.toml` in order and emit structured results.
    Verify(verify::VerifyArgs),
    /// Compile bounded governance context for a target file or PreToolUse hook payload.
    Context(context::ContextArgs),
    /// Display a contract's metadata and full markdown document.
    Show(show::ShowArgs),
    /// Print a 1-screen human overview of contract hierarchy, module topology, taste rules, research verdicts, and recent rule changes.
    Map(view::MapArgs),
    /// Generate a zero-server, single-file responsive HTML overview (`.cantus/overview.html`) for humans to review the project.
    View(view::ViewArgs),
    /// Mount isolated `.vendors/` references, scaffold Study/Spike cards, and verify completion.
    Research(research::ResearchArgs),
    /// Record human corrections, list entries, distill clusters, and promote rules to `.cantus/taste.md`.
    Taste(taste::TasteArgs),
    /// Install host hook or skill wiring (Claude Code, Cursor, or Codex).
    Hook(hook::HookArgs),
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match dispatch(cli) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("error: {err:#}");
            ExitCode::from(1)
        }
    }
}

fn dispatch(cli: Cli) -> Result<ExitCode> {
    match &cli.command {
        Command::Init(args) => {
            let root = resolve_root(cli.root.as_deref(), true)?;
            init::run(&root, args)
        }
        Command::Check(args) => {
            let root = resolve_root(cli.root.as_deref(), false)?;
            check::run(&root, args)
        }
        Command::Verify(args) => {
            let root = resolve_root(cli.root.as_deref(), false)?;
            verify::run(&root, args)
        }
        Command::Context(args) => context::run(cli.root.as_deref(), args),
        Command::Show(args) => {
            let root = resolve_root(cli.root.as_deref(), false)?;
            show::run(&root, args)
        }
        Command::Map(args) => {
            let root = resolve_root(cli.root.as_deref(), false)?;
            view::run_map(&root, args)
        }
        Command::View(args) => {
            let root = resolve_root(cli.root.as_deref(), false)?;
            view::run_view(&root, args)
        }
        Command::Research(args) => {
            let root = resolve_root(cli.root.as_deref(), false)?;
            research::run(&root, args)
        }
        Command::Taste(args) => {
            if taste::is_global_only(args) {
                taste::run_global(args)
            } else {
                let root = resolve_root(cli.root.as_deref(), false)?;
                taste::run(&root, args)
            }
        }
        Command::Hook(args) => {
            let root = resolve_root(cli.root.as_deref(), false)?;
            hook::run(&root, args)
        }
    }
}
