//! `cantus prelude` — mount isolated `.vendors/` references and scaffold 1-page Study / Spike cards.

use std::fs;
use std::path::Path;
use std::process::{Command, ExitCode};

use anyhow::{Context, Result, anyhow};
use cantus_core::normalize_rel_path;
use clap::{Args, ValueEnum};
use serde::Serialize;

use crate::workspace::load_manifest;

/// Kind of prelude research artifact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum PreludeKind {
    /// Upstream source archaeology card.
    Study,
    /// Time-boxed runnable proof with measured numbers and GO / NO-GO verdict.
    Spike,
}

impl PreludeKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Study => "study",
            Self::Spike => "spike",
        }
    }
}

/// Arguments for `cantus prelude`.
#[derive(Debug, Args)]
pub struct PreludeArgs {
    /// Research artifact kind (`study` or `spike`).
    #[arg(value_enum)]
    pub kind: PreludeKind,

    /// Short kebab-case identifier for the card filename (`<kind>-<slug>.md`).
    pub slug: String,

    /// Optional upstream git repository URL to shallow-clone into `vendors_dir`.
    #[arg(long, value_name = "GIT_URL")]
    pub vendor: Option<String>,

    /// Optional git ref (tag, branch, or commit) to fetch and check out in the vendor clone.
    #[arg(long = "ref", value_name = "REF")]
    pub git_ref: Option<String>,

    /// Output directory for the prelude markdown card (repo-relative).
    #[arg(long, default_value = "docs/prelude", value_name = "DIR")]
    pub dir: String,

    /// Emit machine-readable JSON output.
    #[arg(long)]
    pub json: bool,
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
struct PreludeOutput {
    kind: String,
    slug: String,
    card_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    vendor: Option<VendorPin>,
}

/// Execute `cantus prelude`.
pub fn run(root: &Path, args: &PreludeArgs) -> Result<ExitCode> {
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

    let rel_dir = normalize_rel_path(&args.dir);
    let rel_dir_trimmed = rel_dir.trim_end_matches('/');
    if rel_dir_trimmed.is_empty() || rel_dir_trimmed.contains("..") {
        return Err(anyhow!(
            "invalid `--dir` value `{}`: must be a clean repo-relative directory",
            args.dir
        ));
    }

    let file_name = format!("{}-{}.md", args.kind.as_str(), args.slug);
    let rel_card_path = format!("{rel_dir_trimmed}/{file_name}");
    let abs_card_path = root.join(&rel_card_path);

    if abs_card_path.exists() {
        return Err(anyhow!(
            "prelude card `{rel_card_path}` already exists; refusing to overwrite"
        ));
    }

    if let Some(parent) = abs_card_path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create directory `{}`", parent.display()))?;
    }

    let card_content = match args.kind {
        PreludeKind::Study => render_study_card(&args.slug, vendor_pin.as_ref()),
        PreludeKind::Spike => render_spike_card(&args.slug, vendor_pin.as_ref()),
    };

    fs::write(&abs_card_path, card_content)
        .with_context(|| format!("failed to write prelude card `{}`", abs_card_path.display()))?;

    let result = PreludeOutput {
        kind: args.kind.as_str().to_string(),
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
    let rel_vendors = normalize_rel_path(vendors_dir);
    let rel_vendors_trimmed = rel_vendors.trim_end_matches('/');
    let rel_target = format!("{rel_vendors_trimmed}/{repo_name}");
    let abs_target = root.join(&rel_target);

    if let Some(parent) = abs_target.parent() {
        fs::create_dir_all(parent).with_context(|| {
            format!("failed to create vendors directory `{}`", parent.display())
        })?;
    }

    if !abs_target.exists() {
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
            // Fall back to checking out a locally available ref.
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
