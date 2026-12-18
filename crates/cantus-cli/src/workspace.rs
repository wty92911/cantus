//! Workspace root discovery, manifest loading, and path normalization.

use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use cantus_core::{CantusManifest, TasteRule, normalize_rel_path, parse_taste_md};

/// Manifest file name at the root of a Cantus-managed repository.
pub const MANIFEST_FILE: &str = "cantus.toml";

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

/// Load taste rules from `manifest.project.taste_file` if it exists; returns empty vec if absent.
pub fn load_taste_rules(root: &Path, manifest: &CantusManifest) -> Result<Vec<TasteRule>> {
    let taste_path = root.join(&manifest.project.taste_file);
    if !taste_path.is_file() {
        return Ok(Vec::new());
    }
    let raw = std::fs::read_to_string(&taste_path)
        .with_context(|| format!("failed to read `{}`", taste_path.display()))?;
    Ok(parse_taste_md(&raw))
}

/// Convert an absolute or repo-relative path into a normalized repo-relative POSIX path.
///
/// Returns `None` if the path is empty or lies outside `root`.
pub fn to_repo_relative(root: &Path, input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }

    let trailing_slash = trimmed.ends_with('/') || trimmed.ends_with('\\');
    let raw_path = Path::new(trimmed);

    let rel_path: PathBuf = if raw_path.is_absolute() {
        strip_root_prefix(root, raw_path)?
    } else {
        resolve_relative_components(raw_path)?
    };

    let mut norm = normalize_rel_path(&rel_path.to_string_lossy());
    if trailing_slash && !norm.is_empty() && !norm.ends_with('/') {
        norm.push('/');
    }
    if norm.is_empty() { None } else { Some(norm) }
}

fn strip_root_prefix(root: &Path, target: &Path) -> Option<PathBuf> {
    if let Ok(rel) = target.strip_prefix(root) {
        return resolve_relative_components(rel);
    }

    let canon_root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    if let Ok(rel) = target.strip_prefix(&canon_root) {
        return resolve_relative_components(rel);
    }

    // Handle symlinks (e.g. /var -> /private/var on macOS) even when target file does not yet exist.
    let resolved_target = canonicalize_with_nonexistent_tail(target)?;
    let rel = resolved_target.strip_prefix(&canon_root).ok()?;
    resolve_relative_components(rel)
}

fn canonicalize_with_nonexistent_tail(path: &Path) -> Option<PathBuf> {
    if path.exists() {
        return std::fs::canonicalize(path).ok();
    }

    let mut tail_parts = Vec::new();
    let mut cur = path;
    while !cur.exists() {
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
