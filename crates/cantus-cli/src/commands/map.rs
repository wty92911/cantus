//! `cantus map` — 1-screen terminal & JSON architecture overview for humans and agents.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::{Command, ExitCode};

use anyhow::{Context, Result};
use cantus_core::{
    CantusManifest, CheckReport, ContractDef, ImportRuleDef, ModuleDef, PatternRuleDef, TasteRule,
    TasteSource, normalize_rel_path, validate_repo,
};
use clap::Args;
use serde::Serialize;

use crate::scanner::build_repo_snapshot;
use crate::workspace::{MANIFEST_FILE, load_manifest, load_merged_taste_rules, resolve_repo_path};

/// Arguments for `cantus map`.
#[derive(Debug, Args)]
pub struct MapArgs {
    /// Emit machine-readable JSON overview to stdout.
    #[arg(long)]
    pub json: bool,

    /// Git base ref or commit SHA for diff-aware health checks.
    #[arg(long, value_name = "SHA")]
    pub base: Option<String>,

    /// Disable inheriting personal global taste (`~/.config/cantus/taste.md`).
    #[arg(long)]
    pub no_global: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
struct ContractOverview {
    id: String,
    path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent: Option<String>,
    depends_on: Vec<String>,
    owns: Vec<String>,
    paths: Vec<String>,
    summary: String,
    invariants: Vec<String>,
    line_count: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
struct ResearchCardOverview {
    path: String,
    kind: String,
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    verdict: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
struct RuleCommitOverview {
    sha: String,
    date: String,
    subject: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
struct OverviewModel {
    project_name: String,
    description: Option<String>,
    health: CheckReport,
    contracts: Vec<ContractOverview>,
    modules: Vec<ModuleDef>,
    import_rules: Vec<ImportRuleDef>,
    pattern_rules: Vec<PatternRuleDef>,
    taste_rules: Vec<TasteRule>,
    research_cards: Vec<ResearchCardOverview>,
    recent_rule_commits: Vec<RuleCommitOverview>,
}

/// Execute `cantus map`.
pub fn run(root: &Path, args: &MapArgs) -> Result<ExitCode> {
    let model = collect_overview(root, args.base.as_deref(), !args.no_global)?;
    if args.json {
        println!("{}", serde_json::to_string_pretty(&model)?);
    } else {
        print_terminal_map(&model);
    }
    Ok(ExitCode::SUCCESS)
}

fn collect_overview(
    root: &Path,
    base: Option<&str>,
    include_global_taste: bool,
) -> Result<OverviewModel> {
    let manifest = load_manifest(root)?;
    let snapshot = build_repo_snapshot(root, &manifest, base)?;
    let health = validate_repo(&manifest, &snapshot);
    let taste_rules = load_merged_taste_rules(root, &manifest, include_global_taste)?;

    let mut contracts = Vec::new();
    for contract in &manifest.contract {
        contracts.push(load_contract_overview(root, contract));
    }
    contracts.sort_by(|a, b| a.id.cmp(&b.id));

    let research_cards = scan_research_cards(root)?;
    let recent_rule_commits = collect_recent_rule_commits(root, &manifest);

    Ok(OverviewModel {
        project_name: manifest.project.name.clone(),
        description: manifest.project.description.clone(),
        health,
        contracts,
        modules: manifest.module.clone(),
        import_rules: manifest.import_rule.clone(),
        pattern_rules: manifest.pattern_rule.clone(),
        taste_rules,
        research_cards,
        recent_rule_commits,
    })
}

fn load_contract_overview(root: &Path, contract: &ContractDef) -> ContractOverview {
    let line_count = resolve_repo_path(root, &contract.path)
        .ok()
        .and_then(|abs| fs::read_to_string(abs).ok())
        .map(|s| s.lines().count())
        .unwrap_or(0);

    ContractOverview {
        id: contract.id.clone(),
        path: contract.path.clone(),
        parent: contract.parent.clone(),
        depends_on: contract.depends_on.clone(),
        owns: contract.owns.clone(),
        paths: contract.paths.clone(),
        summary: contract.summary.clone(),
        invariants: contract.invariants.clone(),
        line_count,
    }
}

fn print_terminal_map(model: &OverviewModel) {
    let status = if model.health.ok { "OK" } else { "FAILED" };
    match model
        .description
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(desc) => println!("{} — {}", model.project_name, desc),
        None => println!("{}", model.project_name),
    }
    println!(
        "Health: {status} ({} error(s), {} warning(s), {} unmapped change(s))",
        model.health.summary.error_count,
        model.health.summary.warning_count,
        model.health.summary.unmapped_change_count
    );

    println!("\nContract Tree");
    if has_contract_graph_errors(&model.health) {
        println!(
            "  (skipped: contract hierarchy contains duplicate IDs or cycles — fix `cantus check` errors first)"
        );
    } else {
        let roots = contract_roots(&model.contracts);
        let mut visited: BTreeSet<&str> = BTreeSet::new();
        for (idx, root) in roots.iter().enumerate() {
            let is_last_root = idx + 1 == roots.len();
            print_contract_branch(model, root, "", is_last_root, true, &mut visited);
        }
        if roots.is_empty() {
            println!("  (no contracts)");
        }
    }

    println!("\nModule Topology");
    if model.modules.is_empty() {
        println!("  (no modules)");
    } else {
        for module in &model.modules {
            let deps = if module.allow_deps.is_empty() {
                "(none)".to_string()
            } else {
                module.allow_deps.join(", ")
            };
            println!("  {} ({}) -> {deps}", module.name, module.role);
        }
    }
    if !model.import_rules.is_empty() {
        println!("  import_rules:");
        for rule in &model.import_rules {
            println!(
                "    • {}: symbols {:?} @ {:?} — {}",
                rule.name, rule.symbols, rule.allowed_paths, rule.reason
            );
        }
    }
    if !model.pattern_rules.is_empty() {
        println!("  pattern_rules:");
        for rule in &model.pattern_rules {
            let mode = if rule.regex { "regex" } else { "literal" };
            println!(
                "    • {} ({mode}): patterns {:?} ext {:?} @ {:?} — {}",
                rule.name, rule.patterns, rule.extensions, rule.paths, rule.reason
            );
        }
    }

    println!("\nTaste Rules");
    let count = model.taste_rules.len();
    if count == 0 {
        println!("  0 rules");
    } else {
        let global_count = model
            .taste_rules
            .iter()
            .filter(|r| r.source == Some(TasteSource::Global))
            .count();
        let repo_count = count.saturating_sub(global_count);
        let breakdown = if global_count > 0 {
            format!(" ({repo_count} repo, {global_count} global)")
        } else {
            String::new()
        };
        let preview: Vec<String> = model
            .taste_rules
            .iter()
            .take(5)
            .map(|r| match (global_count > 0, r.source) {
                (true, Some(src)) => format!("{} [{}][{}]", r.id, src.as_str(), r.category),
                _ => format!("{} [{}]", r.id, r.category),
            })
            .collect();
        println!("  {count} rules{breakdown}: {}", preview.join(", "));
        if count > 5 {
            println!("  … and {} more", count - 5);
        }
    }

    if !model.research_cards.is_empty() {
        println!("\nResearch");
        for card in &model.research_cards {
            let badge = match card.verdict.as_deref() {
                Some("GO") => " [GO]",
                Some("NO-GO") => " [NO-GO]",
                _ => "",
            };
            println!("  • {} ({}) — {}{badge}", card.path, card.kind, card.title);
        }
    }

    println!("\nRecent Governance Changes");
    for commit in model.recent_rule_commits.iter().take(5) {
        println!("  {} {} {}", commit.sha, commit.date, commit.subject);
    }
    if model.recent_rule_commits.is_empty() {
        println!("  (no git history or non-git repository)");
    }
}

fn contract_roots(contracts: &[ContractOverview]) -> Vec<&ContractOverview> {
    let ids: BTreeSet<&str> = contracts.iter().map(|c| c.id.as_str()).collect();
    let mut roots: Vec<&ContractOverview> = contracts
        .iter()
        .filter(|c| {
            c.parent
                .as_deref()
                .map(|p| !ids.contains(p))
                .unwrap_or(true)
        })
        .collect();
    roots.sort_by(|a, b| a.id.cmp(&b.id));
    roots
}

fn contract_children<'a>(
    contracts: &'a [ContractOverview],
    parent_id: &str,
) -> Vec<&'a ContractOverview> {
    let mut kids: Vec<&ContractOverview> = contracts
        .iter()
        .filter(|c| c.parent.as_deref() == Some(parent_id))
        .collect();
    kids.sort_by(|a, b| a.id.cmp(&b.id));
    kids
}

fn has_contract_graph_errors(health: &CheckReport) -> bool {
    health.errors.iter().any(|e| {
        matches!(
            e.kind,
            cantus_core::ViolationKind::ContractCycle
                | cantus_core::ViolationKind::DuplicateContractId
        )
    })
}

fn print_contract_branch<'a>(
    model: &'a OverviewModel,
    contract: &'a ContractOverview,
    prefix: &str,
    is_last: bool,
    is_root: bool,
    visited: &mut BTreeSet<&'a str>,
) {
    if !visited.insert(contract.id.as_str()) {
        println!("{prefix}└─ [{}] (cycle skipped)", contract.id);
        return;
    }
    let branch = if is_last { "└─" } else { "├─" };
    let inv = contract.invariants.len();
    let base_prefix = if is_root && prefix.is_empty() {
        ""
    } else {
        prefix
    };
    let mut line = format!(
        "{base_prefix}{branch} [{}] {} — {} ({inv} invariants)",
        contract.id, contract.path, contract.summary
    );
    if !contract.depends_on.is_empty() {
        line.push_str(&format!("  depends_on: {}", contract.depends_on.join(", ")));
    }
    println!("{line}");

    let child_prefix = if is_last {
        format!("{base_prefix}   ")
    } else {
        format!("{base_prefix}│  ")
    };

    let children = contract_children(&model.contracts, &contract.id);
    for (idx, child) in children.iter().enumerate() {
        let last_child = idx + 1 == children.len();
        print_contract_branch(model, child, &child_prefix, last_child, false, visited);
    }
}

fn scan_research_cards(root: &Path) -> Result<Vec<ResearchCardOverview>> {
    let rel_dir = "docs/research";
    let abs_dir = root.join(rel_dir);
    if !abs_dir.is_dir() {
        return Ok(Vec::new());
    }

    let mut cards = Vec::new();
    let entries = fs::read_dir(&abs_dir)
        .with_context(|| format!("failed to read `{}`", abs_dir.display()))?;
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.ends_with(".md") {
            continue;
        }
        let rel_path = format!("{rel_dir}/{name}");
        let content = fs::read_to_string(&path).unwrap_or_default();
        let kind = if name.starts_with("spike-") {
            "spike"
        } else if name.starts_with("study-") {
            "study"
        } else {
            "note"
        };
        let title = content
            .lines()
            .find_map(|l| l.trim().strip_prefix("# ").map(str::trim))
            .filter(|s| !s.is_empty())
            .unwrap_or(name)
            .to_string();
        let verdict = extract_decision_verdict(&content);
        cards.push(ResearchCardOverview {
            path: rel_path,
            kind: kind.to_string(),
            title,
            verdict,
        });
    }
    cards.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(cards)
}

fn extract_decision_verdict(content: &str) -> Option<String> {
    for raw_line in content.lines() {
        let cleaned: String = raw_line
            .trim()
            .trim_start_matches(['-', '*', ' '])
            .chars()
            .filter(|&c| c != '`' && c != '*')
            .collect();
        let Some(rest) = cleaned.strip_prefix("Decision:") else {
            continue;
        };
        let val = rest.trim();
        if val.contains("TBD") || val.contains('|') {
            continue;
        }
        if val == "GO"
            || val.starts_with("GO ")
            || val.starts_with("GO(")
            || val.starts_with("GO—")
            || val.starts_with("GO:")
        {
            return Some("GO".to_string());
        }
        if val == "NO-GO"
            || val.starts_with("NO-GO ")
            || val.starts_with("NO-GO(")
            || val.starts_with("NO-GO—")
            || val.starts_with("NO-GO:")
        {
            return Some("NO-GO".to_string());
        }
    }
    None
}

fn collect_recent_rule_commits(root: &Path, manifest: &CantusManifest) -> Vec<RuleCommitOverview> {
    if !root.join(".git").exists() {
        return Vec::new();
    }

    let mut paths: BTreeSet<String> = BTreeSet::new();
    paths.insert(MANIFEST_FILE.to_string());
    paths.insert(normalize_rel_path(&manifest.project.taste_file));
    for contract in &manifest.contract {
        paths.insert(normalize_rel_path(&contract.path));
    }

    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(root);
    cmd.args(["log", "-n", "8", "--format=%h%x1f%cs%x1f%s", "--"]);
    for path in &paths {
        cmd.arg(path);
    }

    let Ok(output) = cmd.output() else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }

    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            let parts: Vec<&str> = line.split('\x1f').collect();
            (parts.len() == 3).then(|| RuleCommitOverview {
                sha: parts[0].to_string(),
                date: parts[1].to_string(),
                subject: parts[2].to_string(),
            })
        })
        .collect()
}
