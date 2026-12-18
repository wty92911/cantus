//! `cantus research` — mount isolated `.vendors/` references, scaffold 1-page Study / Spike
//! cards, and verify completed research evidence.

use std::fs;
use std::path::Path;
use std::process::{Command, ExitCode};

use anyhow::{Context, Result, anyhow};
use cantus_core::normalize_rel_path;
use clap::{Args, Subcommand};
use serde::Serialize;

use crate::workspace::{load_manifest, resolve_repo_path, to_repo_relative};

/// Arguments for `cantus research`.
#[derive(Debug, Args)]
pub struct ResearchArgs {
    /// Research action (`study`, `spike`, or `verify`).
    #[command(subcommand)]
    pub command: ResearchCommand,
}

/// Subcommands under `cantus research`.
#[derive(Debug, Subcommand)]
pub enum ResearchCommand {
    /// Mount an optional isolated `.vendors/` repo and scaffold a 1-page Study card.
    Study(CardArgs),
    /// Mount an optional isolated `.vendors/` repo and scaffold a 1-page Spike card.
    Spike(CardArgs),
    /// Verify a completed Study or Spike card has no placeholders and includes required evidence.
    Verify(VerifyArgs),
}

/// Arguments for `cantus research study` and `cantus research spike`.
#[derive(Debug, Args)]
pub struct CardArgs {
    /// Short kebab-case identifier for the card filename (`<kind>-<slug>.md`).
    pub slug: String,

    /// Optional upstream git repository URL to shallow-clone into `vendors_dir`.
    #[arg(long, value_name = "GIT_URL")]
    pub vendor: Option<String>,

    /// Optional git ref (tag, branch, or commit) to fetch and check out in the vendor clone.
    #[arg(long = "ref", value_name = "REF")]
    pub git_ref: Option<String>,

    /// Output directory for the research markdown card (repo-relative).
    #[arg(long, default_value = "docs/research", value_name = "DIR")]
    pub dir: String,

    /// Emit machine-readable JSON output.
    #[arg(long)]
    pub json: bool,
}

/// Arguments for `cantus research verify`.
#[derive(Debug, Args)]
pub struct VerifyArgs {
    /// Path to the Study or Spike markdown card inside the repository.
    pub path: String,

    /// Emit machine-readable JSON output.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CardKind {
    Study,
    Spike,
}

impl CardKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Study => "study",
            Self::Spike => "spike",
        }
    }
}

#[derive(Debug, Serialize)]
struct VendorPin {
    url: String,
    dir: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    requested_ref: Option<String>,
    commit_sha: String,
}

#[derive(Debug, Serialize)]
struct ResearchCardOutput {
    kind: String,
    slug: String,
    card_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    vendor: Option<VendorPin>,
}

#[derive(Debug, Serialize)]
struct VerifyOutput {
    ok: bool,
    path: String,
    kind: String,
    reasons: Vec<String>,
}

/// Placeholder tokens forbidden in completed Study / Spike cards.
const FORBIDDEN_PLACEHOLDERS: &[&str] = &[
    "<git-url>",
    "<path>:<line>",
    "<commit-sha>",
    "<observation>",
    ".vendors/<repo>",
];

/// Execute `cantus research`.
pub fn run(root: &Path, args: &ResearchArgs) -> Result<ExitCode> {
    match &args.command {
        ResearchCommand::Study(card_args) => run_card(root, CardKind::Study, card_args),
        ResearchCommand::Spike(card_args) => run_card(root, CardKind::Spike, card_args),
        ResearchCommand::Verify(verify_args) => run_verify(root, verify_args),
    }
}

fn run_card(root: &Path, kind: CardKind, args: &CardArgs) -> Result<ExitCode> {
    validate_slug(&args.slug)?;
    let manifest = load_manifest(root)?;

    let vendor_pin = if let Some(url) = &args.vendor {
        Some(mount_vendor(
            root,
            &manifest.project.vendors_dir,
            url,
            args.git_ref.as_deref(),
        )?)
    } else {
        None
    };

    // Validate output directory is safely contained inside repo root.
    let _abs_dir = resolve_repo_path(root, &args.dir)
        .with_context(|| format!("invalid `--dir` value `{}`", args.dir))?;
    let rel_dir = normalize_rel_path(&args.dir);
    let rel_dir_trimmed = rel_dir.trim_end_matches('/');

    let file_name = format!("{}-{}.md", kind.as_str(), args.slug);
    let rel_card_path = format!("{rel_dir_trimmed}/{file_name}");
    let abs_card_path = resolve_repo_path(root, &rel_card_path)?;

    if abs_card_path.exists() {
        return Err(anyhow!(
            "research card `{rel_card_path}` already exists; refusing to overwrite"
        ));
    }

    if let Some(parent) = abs_card_path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create directory `{}`", parent.display()))?;
    }

    let card_content = match kind {
        CardKind::Study => render_study_card(&args.slug, vendor_pin.as_ref()),
        CardKind::Spike => render_spike_card(&args.slug, vendor_pin.as_ref()),
    };

    fs::write(&abs_card_path, card_content).with_context(|| {
        format!(
            "failed to write research card `{}`",
            abs_card_path.display()
        )
    })?;

    let result = ResearchCardOutput {
        kind: kind.as_str().to_string(),
        slug: args.slug.clone(),
        card_path: rel_card_path.clone(),
        vendor: vendor_pin,
    };

    if args.json {
        println!("{}", serde_json::to_string_pretty(&result)?);
    } else {
        println!("created  {rel_card_path}");
        if let Some(pin) = &result.vendor {
            println!("vendor   {} @ {}", pin.dir, pin.commit_sha);
        }
    }

    Ok(ExitCode::SUCCESS)
}

fn run_verify(root: &Path, args: &VerifyArgs) -> Result<ExitCode> {
    let rel_path = if Path::new(&args.path).is_absolute() {
        to_repo_relative(root, &args.path).ok_or_else(|| {
            anyhow!(
                "research card `{}` lies outside repository root `{}`",
                args.path,
                root.display()
            )
        })?
    } else {
        normalize_rel_path(&args.path)
    };

    let abs_path = resolve_repo_path(root, &rel_path)?;
    if !abs_path.is_file() {
        return Err(anyhow!(
            "research card `{rel_path}` does not exist or is not a file"
        ));
    }

    let content = fs::read_to_string(&abs_path)
        .with_context(|| format!("failed to read research card `{}`", abs_path.display()))?;

    let file_name = abs_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();

    let kind = if file_name.starts_with("spike-") {
        "spike"
    } else if file_name.starts_with("study-") {
        "study"
    } else {
        "card"
    };

    let mut reasons = Vec::new();

    if content.trim().is_empty() {
        reasons.push("card file is empty".to_string());
    }

    if contains_tbd_token(&content) {
        reasons.push("card still contains `TBD` placeholder(s)".to_string());
    }

    for &placeholder in FORBIDDEN_PLACEHOLDERS {
        if content.contains(placeholder) {
            reasons.push(format!(
                "card still contains unfilled placeholder token `{placeholder}`"
            ));
        }
    }

    match kind {
        "spike" => {
            if !has_explicit_spike_decision(&content) {
                reasons.push(
                    "spike card must include an explicit `Decision: GO` or `Decision: NO-GO` line"
                        .to_string(),
                );
            }
            if !has_non_empty_measured_section(&content) {
                reasons.push(
                    "spike card must include a non-empty `## Measured ...` section with observed data"
                        .to_string(),
                );
            }
        }
        "study" => {
            if !has_non_empty_section(&content, "Adopted") {
                reasons
                    .push("study card must include a non-empty `## Adopted` section".to_string());
            }
            if !has_non_empty_section(&content, "Avoided") {
                reasons
                    .push("study card must include a non-empty `## Avoided` section".to_string());
            }
            if !has_concrete_path_line_citation(&content) {
                reasons.push(
                    "study card must include at least one concrete `path:line` source citation"
                        .to_string(),
                );
            }
        }
        _ => {}
    }

    let ok = reasons.is_empty();
    let report = VerifyOutput {
        ok,
        path: rel_path.clone(),
        kind: kind.to_string(),
        reasons,
    };

    if args.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else if report.ok {
        println!("cantus research verify: OK ({rel_path})");
    } else {
        println!("cantus research verify: FAILED ({rel_path})");
        for reason in &report.reasons {
            println!("  - {reason}");
        }
    }

    if report.ok {
        Ok(ExitCode::SUCCESS)
    } else {
        Ok(ExitCode::from(1))
    }
}

fn validate_slug(slug: &str) -> Result<()> {
    let trimmed = slug.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed != slug
    {
        return Err(anyhow!(
            "invalid slug `{slug}`: must be non-empty and contain no path separators or whitespace padding"
        ));
    }
    Ok(())
}

fn mount_vendor(
    root: &Path,
    vendors_dir: &str,
    url: &str,
    requested_ref: Option<&str>,
) -> Result<VendorPin> {
    let repo_name = derive_repo_name(url)?;

    // Ensure `vendors_dir` and target clone path stay safely inside `root`.
    let _abs_vendors = resolve_repo_path(root, vendors_dir)?;
    let rel_vendors = normalize_rel_path(vendors_dir);
    let rel_vendors_trimmed = rel_vendors.trim_end_matches('/');
    let rel_target = format!("{rel_vendors_trimmed}/{repo_name}");
    let abs_target = resolve_repo_path(root, &rel_target)?;

    if let Some(parent) = abs_target.parent() {
        fs::create_dir_all(parent).with_context(|| {
            format!("failed to create vendors directory `{}`", parent.display())
        })?;
    }

    if abs_target.exists() {
        verify_isolated_vendor_repo(&abs_target, &rel_target, url)?;
    } else {
        let clone_out = Command::new("git")
            .args(["clone", "--depth", "1", url])
            .arg(&abs_target)
            .output()
            .with_context(|| format!("failed to execute `git clone` for `{url}`"))?;

        if !clone_out.status.success() {
            let stderr = String::from_utf8_lossy(&clone_out.stderr);
            return Err(anyhow!(
                "`git clone --depth 1 {url}` failed: {}",
                stderr.trim()
            ));
        }

        verify_isolated_vendor_repo(&abs_target, &rel_target, url)?;
    }

    if let Some(git_ref) = requested_ref {
        let fetch_out = Command::new("git")
            .arg("-C")
            .arg(&abs_target)
            .args(["fetch", "--depth", "1", "origin", git_ref])
            .output()
            .with_context(|| format!("failed to execute `git fetch` for ref `{git_ref}`"))?;

        if fetch_out.status.success() {
            let checkout_out = Command::new("git")
                .arg("-C")
                .arg(&abs_target)
                .args(["checkout", "FETCH_HEAD"])
                .output()
                .context("failed to execute `git checkout FETCH_HEAD`")?;
            if !checkout_out.status.success() {
                let stderr = String::from_utf8_lossy(&checkout_out.stderr);
                return Err(anyhow!(
                    "`git checkout FETCH_HEAD` failed: {}",
                    stderr.trim()
                ));
            }
        } else {
            // Fall back to checking out a locally available ref inside the isolated clone.
            let checkout_out = Command::new("git")
                .arg("-C")
                .arg(&abs_target)
                .args(["checkout", git_ref])
                .output()
                .with_context(|| format!("failed to execute `git checkout {git_ref}`"))?;
            if !checkout_out.status.success() {
                let fetch_err = String::from_utf8_lossy(&fetch_out.stderr);
                let checkout_err = String::from_utf8_lossy(&checkout_out.stderr);
                return Err(anyhow!(
                    "failed to resolve ref `{git_ref}` (fetch: {}; checkout: {})",
                    fetch_err.trim(),
                    checkout_err.trim()
                ));
            }
        }
    }

    let rev_out = Command::new("git")
        .arg("-C")
        .arg(&abs_target)
        .args(["rev-parse", "HEAD"])
        .output()
        .context("failed to execute `git rev-parse HEAD`")?;

    if !rev_out.status.success() {
        let stderr = String::from_utf8_lossy(&rev_out.stderr);
        return Err(anyhow!(
            "`git rev-parse HEAD` failed in `{}`: {}",
            abs_target.display(),
            stderr.trim()
        ));
    }

    let commit_sha = String::from_utf8_lossy(&rev_out.stdout).trim().to_string();
    Ok(VendorPin {
        url: url.to_string(),
        dir: rel_target,
        requested_ref: requested_ref.map(ToString::to_string),
        commit_sha,
    })
}

/// Verify that `abs_target` is an isolated git repository rooted exactly at `abs_target`
/// whose `origin` remote matches `expected_url`.
///
/// This prevents `git -C <abs_target>` from ever walking upward into the main repository.
fn verify_isolated_vendor_repo(
    abs_target: &Path,
    rel_target: &str,
    expected_url: &str,
) -> Result<()> {
    if !abs_target.is_dir() {
        return Err(anyhow!(
            "refusing to reuse `{rel_target}`: path exists and is not a directory"
        ));
    }

    if !abs_target.join(".git").exists() {
        return Err(anyhow!(
            "refusing to reuse `{rel_target}`: directory exists without `.git` (would risk operating on parent repository)"
        ));
    }

    let canon_target = fs::canonicalize(abs_target).with_context(|| {
        format!(
            "failed to canonicalize vendor dir `{}`",
            abs_target.display()
        )
    })?;

    let top_out = Command::new("git")
        .arg("-C")
        .arg(&canon_target)
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .with_context(|| {
            format!(
                "failed to verify git top-level for `{}`",
                canon_target.display()
            )
        })?;

    if !top_out.status.success() {
        let stderr = String::from_utf8_lossy(&top_out.stderr);
        return Err(anyhow!(
            "refusing to reuse `{rel_target}`: `git rev-parse --show-toplevel` failed ({})",
            stderr.trim()
        ));
    }

    let top_raw = String::from_utf8_lossy(&top_out.stdout).trim().to_string();
    let canon_top = fs::canonicalize(&top_raw).with_context(|| {
        format!("failed to canonicalize git top-level `{top_raw}` for `{rel_target}`")
    })?;

    if canon_top != canon_target {
        return Err(anyhow!(
            "refusing to reuse `{rel_target}`: git top-level `{}` does not equal target directory `{}`",
            canon_top.display(),
            canon_target.display()
        ));
    }

    let origin_out = Command::new("git")
        .arg("-C")
        .arg(&canon_target)
        .args(["remote", "get-url", "origin"])
        .output()
        .with_context(|| {
            format!(
                "failed to read `origin` remote URL for `{}`",
                canon_target.display()
            )
        })?;

    if !origin_out.status.success() {
        let stderr = String::from_utf8_lossy(&origin_out.stderr);
        return Err(anyhow!(
            "refusing to reuse `{rel_target}`: missing or unreadable `origin` remote ({})",
            stderr.trim()
        ));
    }

    let existing_origin = String::from_utf8_lossy(&origin_out.stdout)
        .trim()
        .to_string();
    if normalize_git_url(&existing_origin) != normalize_git_url(expected_url) {
        return Err(anyhow!(
            "refusing to reuse `{rel_target}`: existing origin `{existing_origin}` does not match requested vendor `{expected_url}`"
        ));
    }

    Ok(())
}

fn normalize_git_url(url: &str) -> String {
    let trimmed = url.trim().trim_end_matches('/');
    let without_git = trimmed.strip_suffix(".git").unwrap_or(trimmed);
    without_git.trim_end_matches('/').to_string()
}

fn derive_repo_name(url: &str) -> Result<String> {
    let trimmed = url.trim().trim_end_matches('/');
    let without_git = trimmed.strip_suffix(".git").unwrap_or(trimmed);
    let last_segment = without_git
        .rsplit(['/', ':'])
        .next()
        .unwrap_or_default()
        .trim();

    let sanitized: String = last_segment
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect();

    if sanitized.is_empty() || sanitized == "." || sanitized == ".." {
        return Err(anyhow!(
            "could not derive a valid repository folder name from vendor URL `{url}`"
        ));
    }
    Ok(sanitized)
}

fn contains_tbd_token(content: &str) -> bool {
    content
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| word.eq_ignore_ascii_case("TBD"))
}

fn has_explicit_spike_decision(content: &str) -> bool {
    for raw_line in content.lines() {
        let cleaned: String = raw_line
            .trim()
            .trim_start_matches(['-', '*', ' '])
            .chars()
            .filter(|&c| c != '`' && c != '*')
            .collect();
        if let Some(rest) = cleaned.strip_prefix("Decision:") {
            let val = rest.trim();
            if val.contains('|') {
                continue;
            }
            if val == "GO"
                || val == "NO-GO"
                || val.starts_with("GO ")
                || val.starts_with("GO(")
                || val.starts_with("GO—")
                || val.starts_with("GO:")
                || val.starts_with("NO-GO ")
                || val.starts_with("NO-GO(")
                || val.starts_with("NO-GO—")
                || val.starts_with("NO-GO:")
            {
                return true;
            }
        }
    }
    false
}

fn has_non_empty_measured_section(content: &str) -> bool {
    let Some(lines) = extract_h2_section_lines(content, |heading| {
        let lower = heading.to_ascii_lowercase();
        lower.contains("measured") || heading.contains("实测")
    }) else {
        return false;
    };

    let mut i = 0;
    while i < lines.len() {
        let trimmed = lines[i].trim();
        if trimmed.is_empty() {
            i += 1;
            continue;
        }
        // Skip markdown table header row immediately preceding a `|---|` separator row.
        if trimmed.starts_with('|')
            && lines
                .get(i + 1)
                .is_some_and(|next| is_markdown_table_separator(next.trim()))
        {
            i += 2;
            continue;
        }
        if is_markdown_table_separator(trimmed) {
            i += 1;
            continue;
        }
        if is_substantive_content_line(trimmed) {
            return true;
        }
        i += 1;
    }

    false
}

fn has_non_empty_section(content: &str, heading_name: &str) -> bool {
    let Some(lines) = extract_h2_section_lines(content, |heading| {
        heading.eq_ignore_ascii_case(heading_name)
            || heading
                .to_ascii_lowercase()
                .starts_with(&format!("{} ", heading_name.to_ascii_lowercase()))
    }) else {
        return false;
    };

    lines
        .iter()
        .any(|line| is_substantive_content_line(line.trim()))
}

fn extract_h2_section_lines<F>(content: &str, matches_heading: F) -> Option<Vec<&str>>
where
    F: Fn(&str) -> bool,
{
    let mut in_section = false;
    let mut collected = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(heading) = trimmed.strip_prefix("## ") {
            if in_section {
                break;
            }
            if matches_heading(heading.trim()) {
                in_section = true;
            }
            continue;
        }
        if in_section {
            collected.push(line);
        }
    }
    in_section.then_some(collected)
}

fn is_markdown_table_separator(line: &str) -> bool {
    line.contains('-')
        && line
            .chars()
            .all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\t'))
}

fn is_substantive_content_line(trimmed: &str) -> bool {
    if trimmed.is_empty() || trimmed.starts_with("```") {
        return false;
    }
    // Reject empty bullet prompts like `- Patterns ... (and why):` with nothing filled in.
    let body = trimmed.trim_start_matches(['-', '*', ' ']).trim();
    !body.is_empty() && !body.ends_with(':')
}

fn has_concrete_path_line_citation(content: &str) -> bool {
    for raw_token in content.split_whitespace() {
        let token = raw_token.trim_matches(|c: char| {
            matches!(
                c,
                '`' | '(' | ')' | '[' | ']' | '{' | '}' | ',' | ';' | '\'' | '"'
            )
        });
        if token.contains("://") || token.contains('<') || token.contains('>') {
            continue;
        }
        let Some((path_part, line_part)) = token.rsplit_once(':') else {
            continue;
        };
        if path_part.is_empty() || (!path_part.contains('/') && !path_part.contains('.')) {
            continue;
        }
        let path_valid = path_part
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | '@'));
        if !path_valid {
            continue;
        }
        // Accept `<line>` or `<start>-<end>` where `<line>` is numeric (> 0 digits).
        let line_clean = line_part.trim_end_matches('.');
        let valid_line = if let Some((start, end)) = line_clean.split_once('-') {
            !start.is_empty()
                && !end.is_empty()
                && start.chars().all(|c| c.is_ascii_digit())
                && end.chars().all(|c| c.is_ascii_digit())
        } else {
            !line_clean.is_empty() && line_clean.chars().all(|c| c.is_ascii_digit())
        };
        if valid_line {
            return true;
        }
    }
    false
}

fn render_study_card(slug: &str, pin: Option<&VendorPin>) -> String {
    let vendor_section = match pin {
        Some(p) => {
            let ref_line = p
                .requested_ref
                .as_deref()
                .map(|r| format!("\n- Ref: `{r}`"))
                .unwrap_or_default();
            format!(
                "- Upstream: `{}`\n- Local clone: `{}`{}\n- Pinned SHA: `{}`",
                p.url, p.dir, ref_line, p.commit_sha
            )
        }
        None => "- Upstream: `<git-url>`\n- Local clone: `.vendors/<repo>`\n- Pinned SHA: `<commit-sha>`"
            .to_string(),
    };

    format!(
        r#"# Study · {slug}

## Why

- Problem or design question being investigated:
- Decision this study will unblock:

## Vendor Pin

{vendor_section}

## Architecture Map

- Core modules / entry points:
- Data flow & ownership boundaries:

## Adopted

- Patterns or mechanisms worth adopting (and why):

## Avoided

- Complexity, abstractions, or trade-offs intentionally rejected:

## Key Citations (file:line)

- `<path>:<line>` — <observation>
"#
    )
}

fn render_spike_card(slug: &str, pin: Option<&VendorPin>) -> String {
    let vendor_note = match pin {
        Some(p) => format!(
            "- Reference vendor: `{}` (`{}` @ `{}`)\n",
            p.url, p.dir, p.commit_sha
        ),
        None => String::new(),
    };

    format!(
        r#"# Spike · {slug}

## Hypothesis

- Concrete technical assumption to prove or falsify:
- Success threshold:

## Runnable Proof

{vendor_note}- Command / script executed:
- Environment & inputs:

## Measured Numbers

| Metric | Target | Observed |
|---|---:|---:|
| Latency / Throughput / Size | TBD | TBD |

## Verdict (GO | NO-GO)

- Decision: `TBD (GO | NO-GO)`
- Evidence-backed rationale:
- Next action:
"#
    )
}
