//! `cantus init` — idempotently scaffold `cantus.toml`, `.cantus/taste.md`, and `docs/00-cantus.md`.

use std::fs;
use std::path::Path;
use std::process::ExitCode;

use anyhow::{Context, Result};
use cantus_core::{TasteRule, render_taste_md};
use clap::Args;

use crate::workspace::MANIFEST_FILE;

/// Arguments for `cantus init`.
#[derive(Debug, Args)]
pub struct InitArgs {
    /// Project name written into `cantus.toml` (defaults to the root directory name).
    #[arg(long, value_name = "NAME")]
    pub name: Option<String>,

    /// Overwrite an existing `cantus.toml`.
    #[arg(long)]
    pub force: bool,
}

/// Execute `cantus init`.
pub fn run(root: &Path, args: &InitArgs) -> Result<ExitCode> {
    fs::create_dir_all(root)
        .with_context(|| format!("failed to create root directory `{}`", root.display()))?;

    let project_name = args
        .name
        .clone()
        .or_else(|| {
            root.file_name()
                .map(|n| n.to_string_lossy().trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| "project".to_string());

    let manifest_path = root.join(MANIFEST_FILE);
    let taste_path = root.join(".cantus/taste.md");
    let doc_path = root.join("docs/00-cantus.md");

    // 1. Write `cantus.toml` (only if absent unless `--force`).
    if manifest_path.exists() && !args.force {
        println!("skipped  {MANIFEST_FILE} (already exists; pass --force to overwrite)");
    } else {
        let existed = manifest_path.exists();
        let manifest_content = render_starter_manifest(root, &project_name);
        fs::write(&manifest_path, manifest_content)
            .with_context(|| format!("failed to write `{}`", manifest_path.display()))?;
        println!(
            "{}  {MANIFEST_FILE}",
            if existed { "updated" } else { "created" }
        );
    }

    // 2. Write `.cantus/taste.md` if absent.
    if taste_path.exists() {
        println!("skipped  .cantus/taste.md (already exists)");
    } else {
        if let Some(parent) = taste_path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("failed to create `{}`", parent.display()))?;
        }
        let starter_rules = starter_taste_rules();
        fs::write(&taste_path, render_taste_md(&starter_rules))
            .with_context(|| format!("failed to write `{}`", taste_path.display()))?;
        println!("created  .cantus/taste.md");
    }

    // 3. Write `docs/00-cantus.md` if absent.
    if doc_path.exists() {
        println!("skipped  docs/00-cantus.md (already exists)");
    } else {
        if let Some(parent) = doc_path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("failed to create `{}`", parent.display()))?;
        }
        fs::write(&doc_path, render_starter_contract_doc(&project_name))
            .with_context(|| format!("failed to write `{}`", doc_path.display()))?;
        println!("created  docs/00-cantus.md");
    }

    // 4. Install the 4 universal skills into `.agents/skills/` without overwriting existing files.
    let installed_skills = crate::commands::hook::sync_embedded_skills(root, false)?;
    for rel in &installed_skills {
        println!("created  {rel}");
    }

    println!("cantus initialized in {}", root.display());
    Ok(ExitCode::SUCCESS)
}

fn render_starter_manifest(root: &Path, project_name: &str) -> String {
    let mut detected_dirs = Vec::new();
    for candidate in ["crates", "src"] {
        if root.join(candidate).is_dir() {
            detected_dirs.push(candidate);
        }
    }

    let escaped_name = toml::Value::String(project_name.to_string()).to_string();
    let mut bound_paths = vec!["  \"cantus.toml\",".to_string()];
    for dir in &detected_dirs {
        bound_paths.push(format!("  \"{dir}/\","));
    }
    let bound_paths_toml = bound_paths.join("\n");

    let watch_roots_toml: String = detected_dirs
        .iter()
        .map(|d| format!("\"{d}/\""))
        .collect::<Vec<_>>()
        .join(", ");

    format!(
        r#"# Cantus engineering truth manifest (Schema v1)
# Bind live contracts to exact files or `/` directory prefixes (no globs).

version = 1

[project]
name = {escaped_name}
taste_file = ".cantus/taste.md"
taste_db = ".cantus/taste.db"
vendors_dir = ".vendors"
watch_roots = [{watch_roots_toml}]

[[topic]]
id = "architecture"
aka = ["boundaries", "invariants", "overview"]

[[contract]]
id = "CANTUS-00"
path = "docs/00-cantus.md"
owns = ["architecture"]
paths = [
{bound_paths_toml}
]
summary = "Top-level architecture contract for {project_name}: boundaries, invariants, and verification gates."
invariants = [
  "Bind contracts to exact files or `/` directory prefixes; never use fragile globs.",
  "Every topic has exactly one owning contract across the repository.",
  "Keep architecture boundaries verifiable by deterministic static checks.",
]
"#
    )
}

fn starter_taste_rules() -> Vec<TasteRule> {
    vec![
        TasteRule {
            id: "T-01".to_string(),
            category: "职责边界优先".to_string(),
            statement: "不为假想的未来需求提前抽取泛型或插件框架，也不为减少模块数把不同职责强耦合堆在一起。".to_string(),
            source: None,
        },
        TasteRule {
            id: "T-02".to_string(),
            category: "文档准入".to_string(),
            statement: "契约只写读代码推不出的内容（不变量、边界、非显然取舍与验收判据），不把代码流程抄成自然语言伪代码。".to_string(),
            source: None,
        },
        TasteRule {
            id: "T-03".to_string(),
            category: "确定性优先".to_string(),
            statement: "能用静态分析、类型系统、编译器 lint 或 CLI 门禁拦截的问题，不靠长提示词祈祷自律。".to_string(),
            source: None,
        },
    ]
}

fn render_starter_contract_doc(project_name: &str) -> String {
    format!(
        r#"# CANTUS-00 · {project_name} Live Contract

> Record only what cannot be inferred from reading the code: architecture boundaries, invariants, non-obvious trade-offs, and executable verification criteria.

## 1. Scope & Boundaries

- Repository: `{project_name}`
- Manifest: `cantus.toml`

## 2. Non-Negotiable Invariants

1. All path bindings in `cantus.toml` must point to existing files or `/` directory prefixes.
2. Each declared `[[topic]]` has exactly one owning `[[contract]]`.
3. Cross-module dependencies follow the acyclic `[[module]]` topology.

## 3. Verification Gates

Run `cantus check --strict` and `cantus verify` before merging changes.
"#
    )
}
