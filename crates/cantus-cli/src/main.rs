//! Single-binary CLI entry point for Cantus.

#![forbid(unsafe_code)]

mod commands;
mod scanner;
mod workspace;

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Result;
use clap::{Parser, Subcommand};

use crate::commands::{check, context, hook, init, map, show, taste, verify};
use crate::workspace::resolve_root;

/// Cantus: zero-LLM, Git-native engineering truth manifest, static gates, bounded hook context, and taste rules.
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
    /// Idempotently initialize `cantus.toml`, `.cantus/taste.md`, and `docs/00-cantus.md`.
    Init(init::InitArgs),
    /// Validate `cantus.toml` path bindings, contract hierarchy, module topology, import/pattern rules, research cards, doc health, and diff impact.
    Check(check::CheckArgs),
    /// Execute declared `[[verifier]]` commands from `cantus.toml` in order and emit structured results.
    Verify(verify::VerifyArgs),
    /// Compile bounded governance context for a target file or PreToolUse hook payload.
    Context(context::ContextArgs),
    /// Display a contract's metadata and full markdown document.
    Show(show::ShowArgs),
    /// Print a 1-screen terminal overview of contract hierarchy, module topology, taste rules, and recent rule changes.
    Map(map::MapArgs),
    /// Add or list repository and global personal taste rules.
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
            map::run(&root, args)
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
