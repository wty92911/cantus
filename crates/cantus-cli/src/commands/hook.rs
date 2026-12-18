//! `cantus hook install` — idempotently wire host hooks (Claude Code, Cursor) or Codex skills.

use std::fs;
use std::path::Path;
use std::process::ExitCode;

use anyhow::{Context, Result, anyhow};
use clap::{Args, Subcommand, ValueEnum};
use serde::Serialize;
use serde_json::{Map, Value, json};

/// Hook invocation command wired into Claude Code `.claude/settings.json`.
const CLAUDE_HOOK_COMMAND: &str = "cantus context --stdin-hook --format hook --hook-host claude";

/// Hook invocation command wired into Cursor `.cursor/hooks.json`.
const CURSOR_HOOK_COMMAND: &str = "cantus context --stdin-hook --format hook --hook-host cursor";

/// Embedded universal Cantus skills synced into `.agents/skills/`.
const EMBEDDED_SKILLS: &[(&str, &str)] = &[
    (
        "cantus-research",
        include_str!("../../../../skills/cantus-research/SKILL.md"),
    ),
    (
        "cantus-arch",
        include_str!("../../../../skills/cantus-arch/SKILL.md"),
    ),
    (
        "cantus-implement",
        include_str!("../../../../skills/cantus-implement/SKILL.md"),
    ),
    (
        "cantus-review",
        include_str!("../../../../skills/cantus-review/SKILL.md"),
    ),
];

/// Target agent host for `cantus hook install`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum HookHost {
    /// Claude Code (`.claude/settings.json`).
    Claude,
    /// Cursor IDE / CLI (`.cursor/hooks.json`).
    Cursor,
    /// OpenAI Codex (`.agents/skills/` skill-driven discovery).
    Codex,
}

impl HookHost {
    fn as_str(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Cursor => "cursor",
            Self::Codex => "codex",
        }
    }
}

/// Arguments for `cantus hook`.
#[derive(Debug, Args)]
pub struct HookArgs {
    /// Hook management action.
    #[command(subcommand)]
    pub command: HookCommand,
}

/// Subcommands under `cantus hook`.
#[derive(Debug, Subcommand)]
pub enum HookCommand {
    /// Install host hook wiring (Claude Code / Cursor) or Codex skills idempotently without clobbering existing settings.
    Install(HookInstallArgs),
}

/// Arguments for `cantus hook install`.
#[derive(Debug, Args)]
pub struct HookInstallArgs {
    /// Target host (`claude`, `cursor`, or `codex`).
    #[arg(long, value_enum)]
    pub host: HookHost,

    /// Preview changes without writing any files.
    #[arg(long)]
    pub dry_run: bool,

    /// Emit machine-readable JSON output.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Serialize)]
struct HookInstallReport {
    host: String,
    target_path: String,
    status: String,
    dry_run: bool,
    skills_installed: Vec<String>,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    preview: Option<String>,
}

/// Execute `cantus hook`.
pub fn run(root: &Path, args: &HookArgs) -> Result<ExitCode> {
    match &args.command {
        HookCommand::Install(install_args) => run_install(root, install_args),
    }
}

fn run_install(root: &Path, args: &HookInstallArgs) -> Result<ExitCode> {
    let skills_installed = sync_embedded_skills(root, args.dry_run)?;
    let mut report = match args.host {
        HookHost::Claude => install_claude(root, args.dry_run)?,
        HookHost::Cursor => install_cursor(root, args.dry_run)?,
        HookHost::Codex => install_codex(root, args.dry_run)?,
    };
    report.skills_installed = skills_installed;

    if args.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        let mode = if report.dry_run { " (dry-run)" } else { "" };
        println!(
            "[{}] {} -> {}{mode}",
            report.host, report.target_path, report.status
        );
        println!("{}", report.message);
        if report.dry_run
            && let Some(preview) = &report.preview
        {
            println!("\n--- preview ---\n{preview}");
        }
    }

    Ok(ExitCode::SUCCESS)
}

/// Idempotently sync the 4 universal Cantus skills into `.agents/skills/` without overwriting
/// any existing skill files. Returns the list of newly installed (or would-be-installed) paths.
pub fn sync_embedded_skills(root: &Path, dry_run: bool) -> Result<Vec<String>> {
    let mut installed = Vec::new();
    for &(name, content) in EMBEDDED_SKILLS {
        let rel = format!(".agents/skills/{name}/SKILL.md");
        let abs = root.join(&rel);
        if abs.exists() {
            continue;
        }
        if !dry_run {
            write_file_creating_parents(&abs, content)?;
        }
        installed.push(rel);
    }
    Ok(installed)
}

fn install_claude(root: &Path, dry_run: bool) -> Result<HookInstallReport> {
    let rel_path = ".claude/settings.json";
    let abs_path = root.join(rel_path);

    let mut doc = read_or_init_json_object(&abs_path)?;
    let root_obj = doc
        .as_object_mut()
        .ok_or_else(|| anyhow!("`{rel_path}` must contain a top-level JSON object"))?;

    let hooks_obj = ensure_child_object(root_obj, "hooks", rel_path)?;
    let pre_tool_use = ensure_child_array(hooks_obj, "PreToolUse", rel_path)?;

    if has_cantus_hook_entry(pre_tool_use) {
        return Ok(HookInstallReport {
            host: HookHost::Claude.as_str().to_string(),
            target_path: rel_path.to_string(),
            status: "already_installed".to_string(),
            dry_run,
            skills_installed: Vec::new(),
            message: format!(
                "Cantus PreToolUse hook is already present in `{rel_path}`; no changes made."
            ),
            preview: None,
        });
    }

    pre_tool_use.push(json!({
        "matcher": "Edit|Write|MultiEdit",
        "hooks": [
            {
                "type": "command",
                "command": CLAUDE_HOOK_COMMAND
            }
        ]
    }));

    let mut serialized = serde_json::to_string_pretty(&doc)?;
    serialized.push('\n');

    if !dry_run {
        write_file_creating_parents(&abs_path, &serialized)?;
    }

    Ok(HookInstallReport {
        host: HookHost::Claude.as_str().to_string(),
        target_path: rel_path.to_string(),
        status: if dry_run {
            "would_install".to_string()
        } else {
            "installed".to_string()
        },
        dry_run,
        skills_installed: Vec::new(),
        message: format!(
            "Merged Cantus PreToolUse hook (`{CLAUDE_HOOK_COMMAND}`) into `{rel_path}` while preserving all existing keys."
        ),
        preview: dry_run.then_some(serialized),
    })
}

fn install_cursor(root: &Path, dry_run: bool) -> Result<HookInstallReport> {
    let rel_path = ".cursor/hooks.json";
    let abs_path = root.join(rel_path);

    let mut doc = read_or_init_json_object(&abs_path)?;
    let root_obj = doc
        .as_object_mut()
        .ok_or_else(|| anyhow!("`{rel_path}` must contain a top-level JSON object"))?;

    if !root_obj.contains_key("version") {
        root_obj.insert("version".to_string(), json!(1));
    }

    let hooks_obj = ensure_child_object(root_obj, "hooks", rel_path)?;
    let pre_tool_use = ensure_child_array(hooks_obj, "preToolUse", rel_path)?;

    if has_cantus_hook_entry(pre_tool_use) {
        return Ok(HookInstallReport {
            host: HookHost::Cursor.as_str().to_string(),
            target_path: rel_path.to_string(),
            status: "already_installed".to_string(),
            dry_run,
            skills_installed: Vec::new(),
            message: format!(
                "Cantus preToolUse hook is already present in `{rel_path}`; no changes made."
            ),
            preview: None,
        });
    }

    pre_tool_use.push(json!({
        "matcher": "Edit|Write",
        "command": CURSOR_HOOK_COMMAND
    }));

    let mut serialized = serde_json::to_string_pretty(&doc)?;
    serialized.push('\n');

    if !dry_run {
        write_file_creating_parents(&abs_path, &serialized)?;
    }

    Ok(HookInstallReport {
        host: HookHost::Cursor.as_str().to_string(),
        target_path: rel_path.to_string(),
        status: if dry_run {
            "would_install".to_string()
        } else {
            "installed".to_string()
        },
        dry_run,
        skills_installed: Vec::new(),
        message: format!(
            "Merged Cantus preToolUse hook (`{CURSOR_HOOK_COMMAND}`) into `{rel_path}` while preserving all existing keys."
        ),
        preview: dry_run.then_some(serialized),
    })
}

fn install_codex(root: &Path, dry_run: bool) -> Result<HookInstallReport> {
    let rel_path = ".agents/skills/cantus-context/SKILL.md";
    let abs_path = root.join(rel_path);

    let skill_doc = render_codex_skill();
    let notice = "Note: Codex uses skill-driven discovery under `.agents/skills/` rather than a PreToolUse hook. \
         Installed `.agents/skills/cantus-{research,arch,implement,review,context}/SKILL.md`; \
         before editing any file, run `cantus context --for-path <path> --format hook`, \
         and before finishing, run `cantus check --strict`.";

    if abs_path.exists() {
        return Ok(HookInstallReport {
            host: HookHost::Codex.as_str().to_string(),
            target_path: rel_path.to_string(),
            status: "already_installed".to_string(),
            dry_run,
            skills_installed: Vec::new(),
            message: format!("`{rel_path}` already exists; left untouched. {notice}"),
            preview: None,
        });
    }

    if !dry_run {
        write_file_creating_parents(&abs_path, &skill_doc)?;
    }

    Ok(HookInstallReport {
        host: HookHost::Codex.as_str().to_string(),
        target_path: rel_path.to_string(),
        status: if dry_run {
            "would_install".to_string()
        } else {
            "installed".to_string()
        },
        dry_run,
        skills_installed: Vec::new(),
        message: format!("Wrote Codex skill wiring at `{rel_path}`. {notice}"),
        preview: dry_run.then_some(skill_doc),
    })
}

fn read_or_init_json_object(path: &Path) -> Result<Value> {
    if !path.exists() {
        return Ok(Value::Object(Map::new()));
    }
    let raw = fs::read_to_string(path)
        .with_context(|| format!("failed to read existing settings `{}`", path.display()))?;
    if raw.trim().is_empty() {
        return Ok(Value::Object(Map::new()));
    }
    let parsed: Value = serde_json::from_str(&raw).with_context(|| {
        format!(
            "existing `{}` is not valid JSON; refusing to overwrite",
            path.display()
        )
    })?;
    if !parsed.is_object() {
        return Err(anyhow!(
            "existing `{}` is not a JSON object; refusing to overwrite",
            path.display()
        ));
    }
    Ok(parsed)
}

fn ensure_child_object<'a>(
    parent: &'a mut Map<String, Value>,
    key: &str,
    rel_path: &str,
) -> Result<&'a mut Map<String, Value>> {
    let entry = parent
        .entry(key.to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    entry.as_object_mut().ok_or_else(|| {
        anyhow!("`{rel_path}` key `{key}` is not a JSON object; refusing to overwrite")
    })
}

fn ensure_child_array<'a>(
    parent: &'a mut Map<String, Value>,
    key: &str,
    rel_path: &str,
) -> Result<&'a mut Vec<Value>> {
    let entry = parent
        .entry(key.to_string())
        .or_insert_with(|| Value::Array(Vec::new()));
    entry.as_array_mut().ok_or_else(|| {
        anyhow!("`{rel_path}` key `{key}` is not a JSON array; refusing to overwrite")
    })
}

fn has_cantus_hook_entry(entries: &[Value]) -> bool {
    entries.iter().any(|entry| {
        if entry
            .get("command")
            .and_then(Value::as_str)
            .is_some_and(|cmd| cmd.contains("cantus context"))
        {
            return true;
        }
        entry
            .get("hooks")
            .and_then(Value::as_array)
            .is_some_and(|nested| {
                nested.iter().any(|h| {
                    h.get("command")
                        .and_then(Value::as_str)
                        .is_some_and(|cmd| cmd.contains("cantus context"))
                })
            })
    })
}

fn write_file_creating_parents(path: &Path, content: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create directory `{}`", parent.display()))?;
    }
    fs::write(path, content).with_context(|| format!("failed to write `{}`", path.display()))
}

fn render_codex_skill() -> String {
    r#"---
name: cantus-context
description: Load bounded Cantus architecture invariants before editing files and verify boundaries with `cantus check --strict`.
---

# Cantus Context & Check Wiring (Codex)

Codex uses skill-driven discovery under `.agents/skills/` rather than a PreToolUse hook.

1. Before modifying any file `<path>`, run:
   ```bash
   cantus context --for-path <path> --format hook
   ```
2. If you need full contract details referenced in the hook output, run:
   ```bash
   cantus show <CONTRACT_ID>
   ```
3. Before finishing changes, verify truth & module boundaries:
   ```bash
   cantus check --strict
   ```
"#
    .to_string()
}
