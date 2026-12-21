//! `cantus map` and `cantus view` — repository architecture overview for humans and browsers.

use std::collections::{BTreeMap, BTreeSet};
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

/// Arguments for `cantus view`.
#[derive(Debug, Args)]
pub struct ViewArgs {
    /// Output path for the generated HTML overview (repo-relative).
    #[arg(long, default_value = ".cantus/overview.html", value_name = "PATH")]
    pub out: String,

    /// Open the generated file in the default browser (best-effort).
    #[arg(long)]
    pub open: bool,

    /// Git base ref or commit SHA for diff-aware health checks.
    #[arg(long, value_name = "SHA")]
    pub base: Option<String>,

    /// Disable inheriting personal global taste (`~/.config/cantus/taste.md`).
    #[arg(long)]
    pub no_global: bool,

    /// Emit JSON with output path instead of a human path line.
    #[arg(long)]
    pub json: bool,
}

/// Collected contract row for overview rendering.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ContractOverview {
    pub id: String,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    pub depends_on: Vec<String>,
    pub owns: Vec<String>,
    pub paths: Vec<String>,
    pub summary: String,
    pub invariants: Vec<String>,
    pub line_count: usize,
    #[serde(skip_serializing)]
    pub doc_content: String,
}

/// Research card metadata from `docs/research/*.md`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ResearchCardOverview {
    pub path: String,
    pub kind: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verdict: Option<String>,
}

/// Git commit touching governance artifacts.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RuleCommitOverview {
    pub sha: String,
    pub date: String,
    pub subject: String,
}

/// Full repository overview model shared by `map` and `view`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverviewModel {
    pub project_name: String,
    pub description: Option<String>,
    pub health: CheckReport,
    pub contracts: Vec<ContractOverview>,
    pub modules: Vec<ModuleDef>,
    pub import_rules: Vec<ImportRuleDef>,
    pub pattern_rules: Vec<PatternRuleDef>,
    pub taste_rules: Vec<TasteRule>,
    pub research_cards: Vec<ResearchCardOverview>,
    pub recent_rule_commits: Vec<RuleCommitOverview>,
}

#[derive(Debug, Serialize)]
struct MapJsonContract {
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

#[derive(Debug, Serialize)]
struct MapJsonModel<'a> {
    project_name: &'a str,
    description: &'a Option<String>,
    health: &'a CheckReport,
    contracts: Vec<MapJsonContract>,
    modules: &'a [ModuleDef],
    import_rules: &'a [ImportRuleDef],
    pattern_rules: &'a [PatternRuleDef],
    taste_rules: &'a [TasteRule],
    research_cards: &'a [ResearchCardOverview],
    recent_rule_commits: &'a [RuleCommitOverview],
}

#[derive(Debug, Serialize)]
struct ViewJsonOutput {
    out: String,
    ok: bool,
}

/// Execute `cantus map`.
pub fn run_map(root: &Path, args: &MapArgs) -> Result<ExitCode> {
    let model = collect_overview(root, args.base.as_deref(), !args.no_global)?;

    if args.json {
        let payload = map_json_model(&model);
        println!("{}", serde_json::to_string_pretty(&payload)?);
    } else {
        print_terminal_map(&model);
    }

    Ok(ExitCode::SUCCESS)
}

/// Execute `cantus view`.
pub fn run_view(root: &Path, args: &ViewArgs) -> Result<ExitCode> {
    let model = collect_overview(root, args.base.as_deref(), !args.no_global)?;
    let out_abs = resolve_repo_path(root, &args.out)?;

    if let Some(parent) = out_abs.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create parent directory `{}`", parent.display()))?;
    }

    let html = render_overview_html(&model);
    fs::write(&out_abs, &html)
        .with_context(|| format!("failed to write `{}`", out_abs.display()))?;

    if args.open {
        open_in_browser_best_effort(&out_abs);
    }

    let rel_out = normalize_rel_path(&args.out);
    if args.json {
        let payload = ViewJsonOutput {
            out: rel_out,
            ok: true,
        };
        println!("{}", serde_json::to_string_pretty(&payload)?);
    } else {
        println!("wrote {rel_out}");
    }

    Ok(ExitCode::SUCCESS)
}

/// Collect manifest, validation, contracts, taste rules, research cards, and git history.
pub fn collect_overview(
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
        contracts.push(load_contract_overview(root, contract)?);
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

fn load_contract_overview(root: &Path, contract: &ContractDef) -> Result<ContractOverview> {
    let doc_content = match resolve_repo_path(root, &contract.path) {
        Ok(abs) => fs::read_to_string(&abs).unwrap_or_default(),
        Err(_) => String::new(),
    };
    let line_count = doc_content.lines().count();

    Ok(ContractOverview {
        id: contract.id.clone(),
        path: contract.path.clone(),
        parent: contract.parent.clone(),
        depends_on: contract.depends_on.clone(),
        owns: contract.owns.clone(),
        paths: contract.paths.clone(),
        summary: contract.summary.clone(),
        invariants: contract.invariants.clone(),
        line_count,
        doc_content,
    })
}

fn map_json_model(model: &OverviewModel) -> MapJsonModel<'_> {
    let contracts = model
        .contracts
        .iter()
        .map(|c| MapJsonContract {
            id: c.id.clone(),
            path: c.path.clone(),
            parent: c.parent.clone(),
            depends_on: c.depends_on.clone(),
            owns: c.owns.clone(),
            paths: c.paths.clone(),
            summary: c.summary.clone(),
            invariants: c.invariants.clone(),
            line_count: c.line_count,
        })
        .collect();
    MapJsonModel {
        project_name: &model.project_name,
        description: &model.description,
        health: &model.health,
        contracts,
        modules: &model.modules,
        import_rules: &model.import_rules,
        pattern_rules: &model.pattern_rules,
        taste_rules: &model.taste_rules,
        research_cards: &model.research_cards,
        recent_rule_commits: &model.recent_rule_commits,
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
            print_contract_branch(model, root, "", is_last_root, is_last_root, &mut visited);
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

    println!("\nResearch");
    if model.research_cards.is_empty() {
        println!("  (no cards in docs/research/)");
    } else {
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
    let mut line = format!(
        "{prefix}{branch} [{}] {} — {} ({inv} invariants)",
        contract.id, contract.path, contract.summary
    );
    if !contract.depends_on.is_empty() {
        line.push_str(&format!("  depends_on: {}", contract.depends_on.join(", ")));
    }
    if is_root && prefix.is_empty() {
        line = format!(
            "{branch} [{}] {} — {} ({inv} invariants)",
            contract.id, contract.path, contract.summary
        );
        if !contract.depends_on.is_empty() {
            line.push_str(&format!("  depends_on: {}", contract.depends_on.join(", ")));
        }
    }
    println!("{line}");

    let child_prefix = if prefix.is_empty() && is_root {
        if is_last {
            "   ".to_string()
        } else {
            "│  ".to_string()
        }
    } else if is_last {
        format!("{prefix}   ")
    } else {
        format!("{prefix}│  ")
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
        let kind = research_card_kind(name);
        let title = extract_md_title(&content).unwrap_or_else(|| name.to_string());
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

fn research_card_kind(filename: &str) -> &'static str {
    if filename.starts_with("spike-") {
        "spike"
    } else if filename.starts_with("study-") {
        "study"
    } else {
        "note"
    }
}

fn extract_md_title(content: &str) -> Option<String> {
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("# ") {
            let title = rest.trim();
            if !title.is_empty() {
                return Some(title.to_string());
            }
        }
    }
    None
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
    if !root.join(".git").is_dir() {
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
    cmd.arg("log").arg("-n").arg("8");
    cmd.arg("--format=%h%x1f%cs%x1f%s");
    cmd.arg("--");
    for path in &paths {
        cmd.arg(path);
    }

    let output = match cmd.output() {
        Ok(o) => o,
        Err(_) => return Vec::new(),
    };
    if !output.status.success() {
        return Vec::new();
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut commits = Vec::new();
    for line in stdout.lines() {
        let parts: Vec<&str> = line.split('\x1f').collect();
        if parts.len() != 3 {
            continue;
        }
        commits.push(RuleCommitOverview {
            sha: parts[0].to_string(),
            date: parts[1].to_string(),
            subject: parts[2].to_string(),
        });
    }
    commits
}

fn open_in_browser_best_effort(path: &Path) {
    let path_str = path.to_string_lossy();
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("open").arg(path_str.as_ref()).status();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = Command::new("xdg-open").arg(path_str.as_ref()).status();
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

/// Escape `&`, `<`, `>`, `"`, and `'` for safe HTML/SVG text insertion.
pub fn escape_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn render_overview_html(model: &OverviewModel) -> String {
    let title = escape_html(&model.project_name);
    let desc = escape_html(
        model
            .description
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or("Engineering truth overview"),
    );
    let health_badge = if model.health.ok {
        r#"<span class="badge pass">PASS</span>"#
    } else {
        r#"<span class="badge fail">FAIL</span>"#
    };

    let mut body = String::new();
    body.push_str(&render_health_bar(model, health_badge, &desc));
    body.push_str(&render_module_topology_section(model));
    body.push_str(&render_contract_tree_section(model));
    body.push_str(&render_taste_research_section(model));
    body.push_str(&render_timeline_section(model));

    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8"/>
<meta name="viewport" content="width=device-width, initial-scale=1"/>
<title>{title} · Cantus Overview</title>
<style>
:root {{
  --bg: #f6f7f9;
  --card: #ffffff;
  --text: #1a1d23;
  --muted: #5c6370;
  --border: #e2e5ea;
  --accent: #2563eb;
  --pass: #16a34a;
  --fail: #dc2626;
  --pill-bg: #eef2ff;
}}
@media (prefers-color-scheme: dark) {{
  :root:not([data-theme="light"]) {{
    --bg: #0f1115;
    --card: #171a21;
    --text: #e8eaed;
    --muted: #9aa0a8;
    --border: #2a2f3a;
    --accent: #60a5fa;
    --pass: #4ade80;
    --fail: #f87171;
    --pill-bg: #1e293b;
  }}
}}
html[data-theme="dark"] {{
  --bg: #0f1115;
  --card: #171a21;
  --text: #e8eaed;
  --muted: #9aa0a8;
  --border: #2a2f3a;
  --accent: #60a5fa;
  --pass: #4ade80;
  --fail: #f87171;
  --pill-bg: #1e293b;
}}
html[data-theme="light"] {{
  --bg: #f6f7f9;
  --card: #ffffff;
  --text: #1a1d23;
  --muted: #5c6370;
  --border: #e2e5ea;
  --accent: #2563eb;
  --pass: #16a34a;
  --fail: #dc2626;
  --pill-bg: #eef2ff;
}}
* {{ box-sizing: border-box; }}
body {{
  margin: 0;
  font-family: system-ui, -apple-system, Segoe UI, Roboto, sans-serif;
  background: var(--bg);
  color: var(--text);
  line-height: 1.5;
}}
.wrap {{ max-width: 1100px; margin: 0 auto; padding: 1rem 1.25rem 3rem; }}
header.hero {{
  background: var(--card);
  border: 1px solid var(--border);
  border-radius: 12px;
  padding: 1.25rem 1.5rem;
  margin-bottom: 1.25rem;
}}
header.hero h1 {{ margin: 0 0 0.35rem; font-size: 1.5rem; }}
header.hero p {{ margin: 0; color: var(--muted); }}
.stats {{ display: flex; flex-wrap: wrap; gap: 0.75rem 1.25rem; margin-top: 1rem; font-size: 0.9rem; color: var(--muted); }}
.badge {{
  display: inline-block;
  font-size: 0.75rem;
  font-weight: 700;
  letter-spacing: 0.04em;
  padding: 0.2rem 0.55rem;
  border-radius: 999px;
  margin-left: 0.5rem;
  vertical-align: middle;
}}
.badge.pass {{ background: color-mix(in srgb, var(--pass) 18%, transparent); color: var(--pass); }}
.badge.fail {{ background: color-mix(in srgb, var(--fail) 18%, transparent); color: var(--fail); }}
.badge.go {{ background: color-mix(in srgb, var(--pass) 18%, transparent); color: var(--pass); }}
.badge.nogo {{ background: color-mix(in srgb, var(--fail) 18%, transparent); color: var(--fail); }}
section {{
  background: var(--card);
  border: 1px solid var(--border);
  border-radius: 12px;
  padding: 1.25rem 1.5rem;
  margin-bottom: 1.25rem;
}}
section h2 {{ margin: 0 0 1rem; font-size: 1.1rem; }}
.pill-row {{ display: flex; flex-wrap: wrap; gap: 0.5rem; margin-top: 0.75rem; }}
.pill {{
  font-size: 0.8rem;
  padding: 0.25rem 0.65rem;
  border-radius: 999px;
  background: var(--pill-bg);
  border: 1px solid var(--border);
}}
.grid-2 {{
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 1rem;
}}
@media (max-width: 720px) {{
  .grid-2 {{ grid-template-columns: 1fr; }}
}}
.card {{
  border: 1px solid var(--border);
  border-radius: 10px;
  padding: 0.85rem 1rem;
  margin-bottom: 0.75rem;
}}
.card h3 {{ margin: 0 0 0.35rem; font-size: 0.95rem; }}
.meta {{ font-size: 0.85rem; color: var(--muted); }}
ul.compact {{ margin: 0.35rem 0 0; padding-left: 1.2rem; }}
ul.compact li {{ margin: 0.15rem 0; }}
.contract-children {{ margin-left: 0.75rem; border-left: 2px solid var(--border); padding-left: 0.75rem; }}
details summary {{
  cursor: pointer;
  margin-top: 0.5rem;
}}
.doc-content {{
  font-size: 0.9rem;
  border-top: 1px solid var(--border);
  padding-top: 0.75rem;
  margin-top: 0.5rem;
}}
.doc-content pre {{
  background: var(--bg);
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 0.75rem;
  overflow-x: auto;
  font-size: 0.82rem;
}}
.doc-content code {{
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 0.85em;
}}
.doc-content h1, .doc-content h2, .doc-content h3 {{ margin: 0.75rem 0 0.35rem; font-size: 1rem; }}
.svg-wrap {{ width: 100%; overflow-x: auto; }}
svg text {{ font-family: system-ui, sans-serif; fill: var(--text); }}
.theme-btn {{
  float: right;
  font-size: 0.8rem;
  padding: 0.35rem 0.65rem;
  border-radius: 8px;
  border: 1px solid var(--border);
  background: var(--bg);
  color: var(--text);
  cursor: pointer;
}}
.timeline li {{ margin: 0.35rem 0; font-size: 0.9rem; }}
.sha {{ font-family: ui-monospace, monospace; color: var(--accent); }}
</style>
</head>
<body>
<div class="wrap">
<button type="button" class="theme-btn" id="theme-toggle" aria-label="Toggle color theme">Theme</button>
{body}
</div>
<script>
(function() {{
  var root = document.documentElement;
  var btn = document.getElementById('theme-toggle');
  var stored = null;
  try {{ stored = localStorage.getItem('cantus-theme'); }} catch (e) {{}}
  if (stored === 'light' || stored === 'dark') {{
    root.setAttribute('data-theme', stored);
  }}
  btn.addEventListener('click', function() {{
    var cur = root.getAttribute('data-theme');
    var next = cur === 'dark' ? 'light' : 'dark';
    if (!cur) {{
      next = window.matchMedia('(prefers-color-scheme: dark)').matches ? 'light' : 'dark';
    }}
    root.setAttribute('data-theme', next);
    try {{ localStorage.setItem('cantus-theme', next); }} catch (e) {{}}
  }});
}})();
</script>
</body>
</html>"#
    )
}

fn render_health_bar(model: &OverviewModel, health_badge: &str, desc: &str) -> String {
    let name = escape_html(&model.project_name);
    format!(
        r#"<header class="hero">
<h1>{name}{health_badge}</h1>
<p>{desc}</p>
<div class="stats">
<span>Contracts: {}</span>
<span>Modules: {}</span>
<span>Taste rules: {}</span>
<span>Research cards: {}</span>
<span>Warnings: {}</span>
<span>Unmapped: {}</span>
</div>
</header>"#,
        model.contracts.len(),
        model.modules.len(),
        model.taste_rules.len(),
        model.research_cards.len(),
        model.health.summary.warning_count,
        model.health.summary.unmapped_change_count
    )
}

fn render_module_topology_section(model: &OverviewModel) -> String {
    let svg = render_module_topology_svg(model);
    let mut pills = String::new();
    for rule in &model.import_rules {
        let symbols = escape_html(&format!("{:?}", rule.symbols));
        pills.push_str(&format!(
            r#"<span class="pill">import: {} — {symbols}</span>"#,
            escape_html(&rule.name),
        ));
    }
    for rule in &model.pattern_rules {
        let patterns = escape_html(&format!("{:?}", rule.patterns));
        pills.push_str(&format!(
            r#"<span class="pill">pattern: {} — {patterns}</span>"#,
            escape_html(&rule.name),
        ));
    }
    format!(
        r#"<section id="topology">
<h2>Module topology</h2>
<div class="svg-wrap">{svg}</div>
<div class="pill-row">{pills}</div>
</section>"#
    )
}

fn render_module_topology_svg(model: &OverviewModel) -> String {
    if model.modules.is_empty() {
        return r#"<p class="meta">No modules declared.</p>"#.to_string();
    }

    let depths = module_depths(&model.modules);
    let max_depth = depths.values().copied().max().unwrap_or(0);
    let col_w = 180i32;
    let row_h = 56i32;
    let pad_x = 24i32;
    let pad_y = 24i32;

    let mut by_depth: BTreeMap<usize, Vec<&ModuleDef>> = BTreeMap::new();
    for module in &model.modules {
        let d = *depths.get(&module.name).unwrap_or(&0);
        by_depth.entry(d).or_default().push(module);
    }
    for group in by_depth.values_mut() {
        group.sort_by(|a, b| a.name.cmp(&b.name));
    }

    let cols = max_depth + 1;
    let max_rows = by_depth.values().map(|v| v.len()).max().unwrap_or(1);
    let width = pad_x * 2 + col_w * cols as i32;
    let height = pad_y * 2 + row_h * max_rows as i32;

    let mut positions: BTreeMap<String, (i32, i32)> = BTreeMap::new();
    for (depth, group) in &by_depth {
        for (row, module) in group.iter().enumerate() {
            let x = pad_x + *depth as i32 * col_w;
            let y = pad_y + row as i32 * row_h;
            positions.insert(module.name.clone(), (x, y));
        }
    }

    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}" role="img" aria-label="Module topology">"#
    );
    svg.push_str(
        r#"<defs><marker id="arrow" markerWidth="8" markerHeight="8" refX="6" refY="3" orient="auto"><path d="M0,0 L6,3 L0,6 Z" fill="var(--accent)"/></marker></defs>"#,
    );

    for module in &model.modules {
        for dep in &module.allow_deps {
            if let (Some(&(x1, y1)), Some(&(x2, y2))) =
                (positions.get(&module.name), positions.get(dep))
            {
                let bx1 = x1 + 150;
                let by1 = y1 + 22;
                let bx2 = x2 + 10;
                let by2 = y2 + 22;
                svg.push_str(&format!(
                    r#"<line x1="{bx1}" y1="{by1}" x2="{bx2}" y2="{by2}" stroke="var(--accent)" stroke-width="1.5" marker-end="url(#arrow)"/>"#
                ));
            }
        }
    }

    for module in &model.modules {
        if let Some(&(x, y)) = positions.get(&module.name) {
            let label = escape_html(&format!("{} ({})", module.name, module.role));
            svg.push_str(&format!(
                r#"<rect x="{x}" y="{y}" width="150" height="44" rx="8" fill="var(--card)" stroke="var(--border)"/>"#
            ));
            svg.push_str(&format!(
                r#"<text x="{tx}" y="{ty}" text-anchor="middle" font-size="12">{label}</text>"#,
                tx = x + 75,
                ty = y + 26
            ));
        }
    }

    svg.push_str("</svg>");
    svg
}

fn module_depths(modules: &[ModuleDef]) -> BTreeMap<String, usize> {
    let mut memo: BTreeMap<String, usize> = BTreeMap::new();
    for module in modules {
        let mut visiting = BTreeSet::new();
        depth_of(module.name.as_str(), modules, &mut memo, &mut visiting);
    }
    memo
}

fn depth_of(
    name: &str,
    modules: &[ModuleDef],
    memo: &mut BTreeMap<String, usize>,
    visiting: &mut BTreeSet<String>,
) -> usize {
    if let Some(&d) = memo.get(name) {
        return d;
    }
    if !visiting.insert(name.to_string()) {
        return 0;
    }
    let Some(def) = modules.iter().find(|m| m.name == name) else {
        visiting.remove(name);
        memo.insert(name.to_string(), 0);
        return 0;
    };
    let depth = if def.allow_deps.is_empty() {
        0
    } else {
        def.allow_deps
            .iter()
            .map(|dep| depth_of(dep.as_str(), modules, memo, visiting) + 1)
            .max()
            .unwrap_or(0)
    };
    visiting.remove(name);
    memo.insert(name.to_string(), depth);
    depth
}

fn render_contract_tree_section(model: &OverviewModel) -> String {
    let mut html = String::from(r#"<section id="contracts"><h2>Contract tree</h2>"#);
    if has_contract_graph_errors(&model.health) {
        html.push_str(
            r#"<div class="card"><p>Contract hierarchy contains duplicate IDs or cycles. Run <code>cantus check</code> and fix structural errors before rendering the tree.</p></div>"#,
        );
        html.push_str("</section>");
        return html;
    }
    let roots = contract_roots(&model.contracts);
    if roots.is_empty() {
        html.push_str(r#"<p class="meta">No contracts declared.</p>"#);
    } else {
        html.push_str("<div>");
        let mut visited: BTreeSet<&str> = BTreeSet::new();
        for root in roots {
            html.push_str(&render_contract_card(model, root, &mut visited));
        }
        html.push_str("</div>");
    }
    html.push_str("</section>");
    html
}

fn render_contract_card<'a>(
    model: &'a OverviewModel,
    contract: &'a ContractOverview,
    visited: &mut BTreeSet<&'a str>,
) -> String {
    if !visited.insert(contract.id.as_str()) {
        return format!(
            r#"<div class="card"><p class="meta">[{}] cycle skipped</p></div>"#,
            escape_html(&contract.id)
        );
    }
    let id = escape_html(&contract.id);
    let path = escape_html(&contract.path);
    let summary = escape_html(&contract.summary);
    let owns = escape_html(&contract.owns.join(", "));
    let paths = escape_html(&contract.paths.join(", "));
    let inv_list: String = contract
        .invariants
        .iter()
        .map(|i| format!("<li>{}</li>", escape_html(i)))
        .collect();
    let doc_html = markdown_to_safe_html(&contract.doc_content);

    let mut card = format!(
        r#"<div class="card"><h3>[{id}] <span class="meta">{path}</span></h3>
<p>{summary}</p>
<p class="meta">Owns: {owns}</p>
<p class="meta">Paths: {paths}</p>
<ul class="compact">{inv_list}</ul>
<details><summary>Full contract document ({lines} lines)</summary>
<div class="doc-content">{doc_html}</div>
</details></div>"#,
        lines = contract.line_count
    );

    let children = contract_children(&model.contracts, &contract.id);
    if !children.is_empty() {
        card.push_str(r#"<div class="contract-children">"#);
        for child in children {
            card.push_str(&render_contract_card(model, child, visited));
        }
        card.push_str("</div>");
    }
    card
}

fn render_taste_research_section(model: &OverviewModel) -> String {
    let mut taste_col = String::from(r#"<div class="card"><h3>Taste rules</h3>"#);
    if model.taste_rules.is_empty() {
        taste_col.push_str(r#"<p class="meta">No rules in taste file.</p>"#);
    } else {
        taste_col.push_str("<ul class=\"compact\">");
        let show_source = model
            .taste_rules
            .iter()
            .any(|r| r.source == Some(TasteSource::Global));
        for rule in &model.taste_rules {
            let source_pill = match (show_source, rule.source) {
                (true, Some(src)) => format!(
                    r#" <span class="pill">{}</span>"#,
                    escape_html(src.as_str())
                ),
                _ => String::new(),
            };
            taste_col.push_str(&format!(
                "<li><strong>{}</strong>{source_pill} [{}] — {}</li>",
                escape_html(&rule.id),
                escape_html(&rule.category),
                escape_html(&rule.statement)
            ));
        }
        taste_col.push_str("</ul>");
    }
    taste_col.push_str("</div>");

    let mut research_col = String::from(r#"<div class="card"><h3>Research</h3>"#);
    if model.research_cards.is_empty() {
        research_col.push_str(r#"<p class="meta">No cards in docs/research/.</p>"#);
    } else {
        research_col.push_str("<ul class=\"compact\">");
        for card in &model.research_cards {
            let badge = match card.verdict.as_deref() {
                Some("GO") => r#"<span class="badge go">GO</span>"#,
                Some("NO-GO") => r#"<span class="badge nogo">NO-GO</span>"#,
                _ => "",
            };
            research_col.push_str(&format!(
                "<li>{} ({}) — {} {badge}</li>",
                escape_html(&card.path),
                escape_html(&card.kind),
                escape_html(&card.title)
            ));
        }
        research_col.push_str("</ul>");
    }
    research_col.push_str("</div>");

    format!(
        r#"<section id="taste-research"><h2>Taste &amp; research</h2><div class="grid-2">{taste_col}{research_col}</div></section>"#
    )
}

fn render_timeline_section(model: &OverviewModel) -> String {
    let mut items = String::new();
    if model.recent_rule_commits.is_empty() {
        items.push_str(r#"<li class="meta">No git history available.</li>"#);
    } else {
        for commit in &model.recent_rule_commits {
            items.push_str(&format!(
                r#"<li><span class="sha">{}</span> {} — {}</li>"#,
                escape_html(&commit.sha),
                escape_html(&commit.date),
                escape_html(&commit.subject)
            ));
        }
    }
    format!(
        r#"<section id="timeline"><h2>Recent architecture &amp; rule changes</h2><ul class="timeline">{items}</ul></section>"#
    )
}

fn markdown_to_safe_html(md: &str) -> String {
    if md.trim().is_empty() {
        return r#"<p class="meta">(empty document)</p>"#.to_string();
    }

    let mut html = String::new();
    let mut in_code = false;
    let mut code_buf = String::new();
    let mut list_open = false;

    let close_list = |html: &mut String, list_open: &mut bool| {
        if *list_open {
            html.push_str("</ul>");
            *list_open = false;
        }
    };

    for line in md.lines() {
        if line.trim_start().starts_with("```") {
            if in_code {
                close_list(&mut html, &mut list_open);
                html.push_str("<pre><code>");
                html.push_str(&escape_html(&code_buf));
                html.push_str("</code></pre>");
                code_buf.clear();
                in_code = false;
            } else {
                close_list(&mut html, &mut list_open);
                in_code = true;
            }
            continue;
        }
        if in_code {
            code_buf.push_str(line);
            code_buf.push('\n');
            continue;
        }

        let trimmed = line.trim();
        if trimmed.is_empty() {
            close_list(&mut html, &mut list_open);
            continue;
        }

        if let Some(rest) = trimmed.strip_prefix("# ") {
            close_list(&mut html, &mut list_open);
            html.push_str(&format!("<h1>{}</h1>", escape_html(rest.trim())));
        } else if let Some(rest) = trimmed.strip_prefix("## ") {
            close_list(&mut html, &mut list_open);
            html.push_str(&format!("<h2>{}</h2>", escape_html(rest.trim())));
        } else if let Some(rest) = trimmed.strip_prefix("### ") {
            close_list(&mut html, &mut list_open);
            html.push_str(&format!("<h3>{}</h3>", escape_html(rest.trim())));
        } else if let Some(rest) = trimmed.strip_prefix("- ") {
            if !list_open {
                html.push_str("<ul class=\"compact\">");
                list_open = true;
            }
            html.push_str(&format!("<li>{}</li>", escape_html(rest.trim())));
        } else {
            close_list(&mut html, &mut list_open);
            html.push_str(&format!("<p>{}</p>", escape_html(trimmed)));
        }
    }

    if in_code {
        html.push_str("<pre><code>");
        html.push_str(&escape_html(&code_buf));
        html.push_str("</code></pre>");
    }
    close_list(&mut html, &mut list_open);
    html
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use cantus_core::{CheckSummary, ModuleDef};

    #[test]
    fn escape_html_should_encode_special_chars() {
        let got = escape_html(r#"& < > " '"#);
        assert_eq!(got, "&amp; &lt; &gt; &quot; &#39;");
    }

    #[test]
    fn contract_children_should_sort_by_id() {
        let contracts = vec![
            ContractOverview {
                id: "B".into(),
                path: "b.md".into(),
                parent: Some("ROOT".into()),
                depends_on: vec![],
                owns: vec![],
                paths: vec![],
                summary: "b".into(),
                invariants: vec![],
                line_count: 0,
                doc_content: String::new(),
            },
            ContractOverview {
                id: "A".into(),
                path: "a.md".into(),
                parent: Some("ROOT".into()),
                depends_on: vec![],
                owns: vec![],
                paths: vec![],
                summary: "a".into(),
                invariants: vec![],
                line_count: 0,
                doc_content: String::new(),
            },
        ];
        let kids = contract_children(&contracts, "ROOT");
        assert_eq!(kids.len(), 2);
        assert_eq!(kids[0].id, "A");
        assert_eq!(kids[1].id, "B");
    }

    #[test]
    fn contract_roots_should_sort_by_id() {
        let contracts = vec![
            ContractOverview {
                id: "Z".into(),
                path: "z.md".into(),
                parent: None,
                depends_on: vec![],
                owns: vec![],
                paths: vec![],
                summary: "z".into(),
                invariants: vec![],
                line_count: 0,
                doc_content: String::new(),
            },
            ContractOverview {
                id: "A".into(),
                path: "a.md".into(),
                parent: None,
                depends_on: vec![],
                owns: vec![],
                paths: vec![],
                summary: "a".into(),
                invariants: vec![],
                line_count: 0,
                doc_content: String::new(),
            },
        ];
        let roots = contract_roots(&contracts);
        assert_eq!(roots[0].id, "A");
        assert_eq!(roots[1].id, "Z");
    }

    #[test]
    fn render_html_should_not_allow_script_injection_from_project_name() {
        let model = OverviewModel {
            project_name: r#"</title><script>alert(1)</script>"#.into(),
            description: Some("x".into()),
            health: CheckReport {
                ok: true,
                errors: vec![],
                warnings: vec![],
                affected_contracts: vec![],
                ancestor_contracts: vec![],
                needs_recheck: vec![],
                unmapped_changes: vec![],
                summary: CheckSummary {
                    error_count: 0,
                    warning_count: 0,
                    affected_contract_count: 0,
                    ancestor_contract_count: 0,
                    needs_recheck_count: 0,
                    unmapped_change_count: 0,
                },
            },
            contracts: vec![],
            modules: vec![],
            import_rules: vec![],
            pattern_rules: vec![],
            taste_rules: vec![],
            research_cards: vec![],
            recent_rule_commits: vec![],
        };
        let html = render_overview_html(&model);
        assert!(!html.contains("<script>alert(1)</script>"));
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    }

    #[test]
    fn svg_topology_should_escape_module_names() {
        let model = OverviewModel {
            project_name: "demo".into(),
            description: None,
            health: CheckReport {
                ok: true,
                errors: vec![],
                warnings: vec![],
                affected_contracts: vec![],
                ancestor_contracts: vec![],
                needs_recheck: vec![],
                unmapped_changes: vec![],
                summary: CheckSummary {
                    error_count: 0,
                    warning_count: 0,
                    affected_contract_count: 0,
                    ancestor_contract_count: 0,
                    needs_recheck_count: 0,
                    unmapped_change_count: 0,
                },
            },
            contracts: vec![],
            modules: vec![ModuleDef {
                name: r#"<evil>"#.into(),
                path: "crates/evil/".into(),
                role: "app".into(),
                allow_deps: vec![],
            }],
            import_rules: vec![],
            pattern_rules: vec![],
            taste_rules: vec![],
            research_cards: vec![],
            recent_rule_commits: vec![],
        };
        let svg = render_module_topology_svg(&model);
        assert!(!svg.contains("<evil>"));
        assert!(svg.contains("&lt;evil&gt;"));
    }
}
