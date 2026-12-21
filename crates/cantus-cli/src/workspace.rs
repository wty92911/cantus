//! Workspace root discovery, manifest loading, and safe repo-contained path resolution.

use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use cantus_core::validate::has_forbidden_path_syntax;
use cantus_core::{
    CantusManifest, TasteRule, TasteSource, merge_taste_rules, normalize_rel_path, parse_taste_md,
    parse_taste_md_with_source,
};

/// Manifest file name at the root of a Cantus-managed repository.
pub const MANIFEST_FILE: &str = "cantus.toml";

/// Optional environment variable overriding the global personal taste file path.
pub const GLOBAL_TASTE_ENV: &str = "CANTUS_GLOBAL_TASTE";

/// Resolve the repository root directory.
///
/// - If `explicit` is supplied, uses it directly (resolving relative paths against cwd).
/// - If `allow_cwd_fallback` is true (used by `cantus init`), defaults to the current directory.
/// - Otherwise, searches upward from the current directory for the nearest ancestor containing
///   `cantus.toml`.
pub fn resolve_root(explicit: Option<&Path>, allow_cwd_fallback: bool) -> Result<PathBuf> {
    if let Some(path) = explicit {
        let abs = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()
                .context("failed to determine current working directory")?
                .join(path)
        };
        if abs.exists() {
            return std::fs::canonicalize(&abs)
                .with_context(|| format!("failed to canonicalize root `{}`", abs.display()));
        }
        return Ok(abs);
    }

    let cwd = std::env::current_dir().context("failed to determine current working directory")?;
    if allow_cwd_fallback {
        return Ok(cwd);
    }

    find_manifest_ancestor(&cwd).ok_or_else(|| {
        anyhow!(
            "could not find `{MANIFEST_FILE}` in `{}` or any ancestor directory (run `cantus init` or pass `--root <PATH>`)",
            cwd.display()
        )
    })
}

/// Best-effort root resolution for `--stdin-hook` mode where missing manifests must fail silently.
pub fn try_resolve_root_for_hook(
    explicit: Option<&Path>,
    target_hint: Option<&str>,
) -> Option<PathBuf> {
    if let Some(path) = explicit {
        let abs = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir().ok()?.join(path)
        };
        let root = std::fs::canonicalize(&abs).unwrap_or(abs);
        return root.join(MANIFEST_FILE).is_file().then_some(root);
    }

    if let Ok(cwd) = std::env::current_dir()
        && let Some(found) = find_manifest_ancestor(&cwd)
    {
        return Some(found);
    }

    if let Some(hint) = target_hint {
        let hint_path = Path::new(hint);
        if hint_path.is_absolute()
            && let Some(found) = find_manifest_ancestor(hint_path)
        {
            return Some(found);
        }
    }

    None
}

/// Find the nearest ancestor directory containing `cantus.toml`.
pub fn find_manifest_ancestor(start: &Path) -> Option<PathBuf> {
    let base = if start.is_file() {
        start.parent()?
    } else {
        start
    };
    for ancestor in base.ancestors() {
        if ancestor.join(MANIFEST_FILE).is_file() {
            return Some(
                std::fs::canonicalize(ancestor).unwrap_or_else(|_| ancestor.to_path_buf()),
            );
        }
    }
    None
}

/// Read and parse `cantus.toml` from `root`.
pub fn load_manifest(root: &Path) -> Result<CantusManifest> {
    let manifest_path = root.join(MANIFEST_FILE);
    let raw = std::fs::read_to_string(&manifest_path)
        .with_context(|| format!("failed to read `{}`", manifest_path.display()))?;
    CantusManifest::from_toml_str(&raw)
        .with_context(|| format!("failed to parse `{}`", manifest_path.display()))
}

/// Safely resolve a repository-relative path inside `root`.
///
/// Rejects forbidden path syntax (absolute paths, `..`, globs, backslashes) and verifies
/// via canonicalization (including non-existent tails) that no symlink escapes `root`.
pub fn resolve_repo_path(root: &Path, raw_rel: &str) -> Result<PathBuf> {
    if has_forbidden_path_syntax(raw_rel) {
        return Err(anyhow!(
            "path `{raw_rel}` uses forbidden absolute, glob, backslash, or traversal syntax"
        ));
    }

    let norm = normalize_rel_path(raw_rel);
    let trimmed = norm.trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(anyhow!(
            "path `{raw_rel}` must be a non-empty repository-relative path"
        ));
    }

    let canon_root = std::fs::canonicalize(root).with_context(|| {
        format!(
            "failed to canonicalize repository root `{}`",
            root.display()
        )
    })?;

    let rel_clean = resolve_relative_components(Path::new(trimmed)).ok_or_else(|| {
        anyhow!(
            "path `{raw_rel}` escapes repository root `{}`",
            canon_root.display()
        )
    })?;
    if rel_clean.as_os_str().is_empty() {
        return Err(anyhow!(
            "path `{raw_rel}` must point inside repository root `{}`",
            canon_root.display()
        ));
    }

    let candidate = canon_root.join(&rel_clean);
    let resolved = canonicalize_with_nonexistent_tail(&candidate).ok_or_else(|| {
        anyhow!(
            "path `{raw_rel}` could not be safely resolved inside repository root `{}`",
            canon_root.display()
        )
    })?;

    if !resolved.starts_with(&canon_root) {
        return Err(anyhow!(
            "path `{raw_rel}` resolves outside repository root `{}` (symlink escape rejected)",
            canon_root.display()
        ));
    }

    Ok(resolved)
}

/// Load repository-local taste rules from `manifest.project.taste_file` if it exists.
pub fn load_taste_rules(root: &Path, manifest: &CantusManifest) -> Result<Vec<TasteRule>> {
    let taste_path = resolve_repo_path(root, &manifest.project.taste_file)?;
    if !taste_path.is_file() {
        return Ok(Vec::new());
    }
    let raw = std::fs::read_to_string(&taste_path)
        .with_context(|| format!("failed to read `{}`", taste_path.display()))?;
    Ok(parse_taste_md(&raw))
}

/// Resolve the personal global taste markdown path.
///
/// - Honors `CANTUS_GLOBAL_TASTE` when set (empty value disables global taste).
/// - Defaults to `~/.config/cantus/taste.md`.
pub fn resolve_global_taste_path() -> Option<PathBuf> {
    if let Ok(raw_env) = std::env::var(GLOBAL_TASTE_ENV) {
        let trimmed = raw_env.trim();
        if trimmed.is_empty() {
            return None;
        }
        return Some(expand_leading_tilde(trimmed));
    }

    home_dir().map(|home| home.join(".config").join("cantus").join("taste.md"))
}

/// Load global personal taste rules tagged with [`TasteSource::Global`]; returns empty if absent.
pub fn load_global_taste_rules() -> Result<Vec<TasteRule>> {
    let Some(global_path) = resolve_global_taste_path() else {
        return Ok(Vec::new());
    };
    if !global_path.is_file() {
        return Ok(Vec::new());
    }
    let raw = std::fs::read_to_string(&global_path)
        .with_context(|| format!("failed to read global taste `{}`", global_path.display()))?;
    Ok(parse_taste_md_with_source(&raw, TasteSource::Global))
}

/// Load and merge repository taste rules with optional personal global taste rules,
/// tagging every rule with its origin (`repo` or `global`).
pub fn load_merged_taste_rules(
    root: &Path,
    manifest: &CantusManifest,
    include_global: bool,
) -> Result<Vec<TasteRule>> {
    let repo_rules: Vec<TasteRule> = load_taste_rules(root, manifest)?
        .into_iter()
        .map(|mut r| {
            r.source = Some(TasteSource::Repo);
            r
        })
        .collect();

    if !include_global {
        return Ok(repo_rules);
    }

    let global_rules = load_global_taste_rules()?;
    Ok(merge_taste_rules(global_rules, repo_rules))
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn expand_leading_tilde(raw: &str) -> PathBuf {
    if raw == "~"
        && let Some(home) = home_dir()
    {
        return home;
    }
    if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\"))
        && let Some(home) = home_dir()
    {
        return home.join(rest);
    }
    PathBuf::from(raw)
}

/// Convert an absolute or repo-relative path into a normalized repo-relative POSIX path.
///
/// Returns `None` if the path is empty, escapes `root` lexically, or resolves outside `root`
/// through a symlink.
pub fn to_repo_relative(root: &Path, input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }

    let trailing_slash = trimmed.ends_with('/') || trimmed.ends_with('\\');
    let canon_root = canonicalize_with_nonexistent_tail(root)?;
    let raw_path = Path::new(trimmed);

    let candidate: PathBuf = if raw_path.is_absolute() {
        raw_path.to_path_buf()
    } else {
        let rel_lex = resolve_relative_components(raw_path)?;
        canon_root.join(rel_lex)
    };

    // Always verify canonical containment inside `canon_root` so symlinks inside the repo
    // pointing to external targets (e.g. `/etc/passwd`) are rejected.
    let resolved = canonicalize_with_nonexistent_tail(&candidate)?;
    let rel = resolved.strip_prefix(&canon_root).ok()?;
    let rel_clean = resolve_relative_components(rel)?;

    let mut norm = normalize_rel_path(&rel_clean.to_string_lossy());
    if trailing_slash && !norm.is_empty() && !norm.ends_with('/') {
        norm.push('/');
    }
    if norm.is_empty() { None } else { Some(norm) }
}

fn canonicalize_with_nonexistent_tail(path: &Path) -> Option<PathBuf> {
    if path.exists() {
        return std::fs::canonicalize(path).ok();
    }

    let mut tail_parts = Vec::new();
    let mut cur = path;
    while !cur.exists() {
        // Fail closed on dangling symlinks rather than treating them as non-existent paths.
        if std::fs::symlink_metadata(cur).is_ok() {
            return None;
        }
        let name = cur.file_name()?.to_os_string();
        tail_parts.push(name);
        cur = cur.parent()?;
    }

    let mut base = std::fs::canonicalize(cur).ok()?;
    for part in tail_parts.into_iter().rev() {
        base.push(part);
    }
    Some(base)
}

fn resolve_relative_components(path: &Path) -> Option<PathBuf> {
    let mut stack: Vec<&std::ffi::OsStr> = Vec::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::Normal(seg) => stack.push(seg),
            Component::ParentDir => {
                stack.pop()?;
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    let mut out = PathBuf::new();
    for seg in stack {
        out.push(seg);
    }
    Some(out)
}
