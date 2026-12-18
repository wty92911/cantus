//! Repository scanner building an in-memory [`RepoSnapshot`] for `cantus check`.

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, anyhow};
use cantus_core::{CantusManifest, ModuleEdge, RepoSnapshot, SourceFile, normalize_rel_path};
use serde::Deserialize;

/// Maximum source file size scanned for symbol imports (512 KiB).
const MAX_SOURCE_BYTES: u64 = 512 * 1024;

/// Directory names always excluded from repository walking.
const IGNORED_DIRS: &[&str] = &[".git", "target", "node_modules", ".vendors"];

/// Source file extensions scanned for `[[import_rule]]` compliance.
const SOURCE_EXTENSIONS: &[&str] = &["rs", "ts", "tsx", "js", "jsx", "py"];

/// Build a full [`RepoSnapshot`] for `root` against `manifest`.
pub fn build_repo_snapshot(
    root: &Path,
    manifest: &CantusManifest,
    base_sha: Option<&str>,
) -> Result<RepoSnapshot> {
    let mut snapshot = RepoSnapshot::default();

    let ignored_rel_dirs = build_ignored_rel_dirs(manifest);
    let ignored_file_prefixes = build_ignored_file_prefixes(manifest);

    walk_repo(
        root,
        root,
        &ignored_rel_dirs,
        &ignored_file_prefixes,
        &mut snapshot,
    )?;

    snapshot.module_edges = extract_rust_module_edges(root, manifest);
    snapshot.changed_files = collect_changed_files(root, base_sha)?;

    Ok(snapshot)
}

fn build_ignored_rel_dirs(manifest: &CantusManifest) -> HashSet<String> {
    let mut set = HashSet::new();
    let vendors = normalize_rel_path(&manifest.project.vendors_dir);
    let vendors_trimmed = vendors.trim_end_matches('/');
    if !vendors_trimmed.is_empty() {
        set.insert(vendors_trimmed.to_string());
    }
    set
}

fn build_ignored_file_prefixes(manifest: &CantusManifest) -> Vec<String> {
    let mut prefixes = vec![".cantus/taste.db".to_string()];
    let taste_db = normalize_rel_path(&manifest.project.taste_db);
    if !taste_db.is_empty() && !prefixes.iter().any(|p| p == &taste_db) {
        prefixes.push(taste_db);
    }
    prefixes
}

fn walk_repo(
    root: &Path,
    dir: &Path,
    ignored_rel_dirs: &HashSet<String>,
    ignored_file_prefixes: &[String],
    snapshot: &mut RepoSnapshot,
) -> Result<()> {
    let entries = fs::read_dir(dir)
        .with_context(|| format!("failed to read directory `{}`", dir.display()))?;

    let mut children: Vec<fs::DirEntry> = Vec::new();
    for entry_res in entries {
        children.push(
            entry_res.with_context(|| {
                format!("failed to read directory entry in `{}`", dir.display())
            })?,
        );
    }
    children.sort_by_key(fs::DirEntry::file_name);

    for entry in children {
        let file_type = entry.file_type().with_context(|| {
            format!("failed to read file type for `{}`", entry.path().display())
        })?;

        // Never follow symlinks to avoid cycles or escaping the repo.
        if file_type.is_symlink() {
            continue;
        }

        let path = entry.path();
        let file_name = entry.file_name();
        let file_name_str = file_name.to_string_lossy();

        let rel = match path.strip_prefix(root) {
            Ok(p) => normalize_rel_path(&p.to_string_lossy()),
            Err(_) => continue,
        };

        if file_type.is_dir() {
            if IGNORED_DIRS.contains(&file_name_str.as_ref()) || ignored_rel_dirs.contains(&rel) {
                continue;
            }
            snapshot.existing_dirs.insert(format!("{rel}/"));
            walk_repo(
                root,
                &path,
                ignored_rel_dirs,
                ignored_file_prefixes,
                snapshot,
            )?;
        } else if file_type.is_file() {
            if ignored_file_prefixes.iter().any(|p| rel.starts_with(p)) {
                continue;
            }
            snapshot.existing_files.insert(rel.clone());

            if is_scannable_source(&path)
                && let Ok(meta) = entry.metadata()
                && meta.len() <= MAX_SOURCE_BYTES
                && let Ok(content) = fs::read_to_string(&path)
            {
                snapshot
                    .source_files
                    .push(SourceFile { path: rel, content });
            }
        }
    }

    Ok(())
}

fn is_scannable_source(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    SOURCE_EXTENSIONS
        .iter()
        .any(|allowed| ext.eq_ignore_ascii_case(allowed))
}

#[derive(Debug, Deserialize)]
struct CargoMetadata {
    packages: Vec<CargoMetadataPackage>,
}

#[derive(Debug, Deserialize)]
struct CargoMetadataPackage {
    name: String,
    manifest_path: String,
    #[serde(default)]
    dependencies: Vec<CargoMetadataDep>,
}

#[derive(Debug, Deserialize)]
struct CargoMetadataDep {
    name: String,
    #[serde(default)]
    kind: Option<String>,
}

/// Extract Rust workspace module dependency edges via `cargo metadata --no-deps`,
/// falling back gracefully to parsing module `Cargo.toml` files if `cargo metadata`
/// fails (e.g. cyclic dependency, non-workspace repo, or missing Cargo).
fn extract_rust_module_edges(root: &Path, manifest: &CantusManifest) -> Vec<ModuleEdge> {
    let root_cargo = root.join("Cargo.toml");
    if root_cargo.is_file()
        && let Some(edges) = try_cargo_metadata_edges(root, &root_cargo)
    {
        return edges;
    }

    extract_cargo_toml_fallback_edges(root, manifest)
}

fn try_cargo_metadata_edges(root: &Path, root_cargo: &Path) -> Option<Vec<ModuleEdge>> {
    let output = Command::new("cargo")
        .arg("metadata")
        .arg("--no-deps")
        .arg("--format-version")
        .arg("1")
        .arg("--manifest-path")
        .arg(root_cargo)
        .current_dir(root)
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    let meta: CargoMetadata = serde_json::from_slice(&output.stdout).ok()?;
    let canon_root = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());

    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut edges = Vec::new();

    for pkg in meta.packages {
        let via = rel_manifest_display(root, &canon_root, Path::new(&pkg.manifest_path));
        for dep in pkg.dependencies {
            if dep.kind.as_deref() == Some("dev") {
                continue;
            }
            if seen.insert((pkg.name.clone(), dep.name.clone())) {
                edges.push(ModuleEdge {
                    from_module: pkg.name.clone(),
                    to_module: dep.name,
                    via: via.clone(),
                });
            }
        }
    }

    Some(edges)
}

fn rel_manifest_display(root: &Path, canon_root: &Path, manifest_path: &Path) -> String {
    if let Ok(rel) = manifest_path.strip_prefix(root) {
        return normalize_rel_path(&rel.to_string_lossy());
    }
    if let Ok(rel) = manifest_path.strip_prefix(canon_root) {
        return normalize_rel_path(&rel.to_string_lossy());
    }
    if let Ok(canon_manifest) = fs::canonicalize(manifest_path)
        && let Ok(rel) = canon_manifest.strip_prefix(canon_root)
    {
        return normalize_rel_path(&rel.to_string_lossy());
    }
    "cargo metadata".to_string()
}

fn extract_cargo_toml_fallback_edges(root: &Path, manifest: &CantusManifest) -> Vec<ModuleEdge> {
    let mut candidate_manifests: BTreeSet<PathBuf> = BTreeSet::new();

    let root_cargo = root.join("Cargo.toml");
    if root_cargo.is_file() {
        candidate_manifests.insert(root_cargo);
    }

    for module in &manifest.module {
        let dir = module.path.trim_end_matches('/');
        if !dir.is_empty() {
            let cargo_path = root.join(dir).join("Cargo.toml");
            if cargo_path.is_file() {
                candidate_manifests.insert(cargo_path);
            }
        }
    }

    let crates_dir = root.join("crates");
    if crates_dir.is_dir()
        && let Ok(entries) = fs::read_dir(&crates_dir)
    {
        for entry in entries.flatten() {
            let cargo_path = entry.path().join("Cargo.toml");
            if cargo_path.is_file() {
                candidate_manifests.insert(cargo_path);
            }
        }
    }

    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut edges = Vec::new();

    for cargo_path in candidate_manifests {
        let Ok(raw) = fs::read_to_string(&cargo_path) else {
            continue;
        };
        let Ok(doc) = toml::from_str::<toml::Value>(&raw) else {
            continue;
        };
        let Some(pkg_name) = doc
            .get("package")
            .and_then(|p| p.get("name"))
            .and_then(toml::Value::as_str)
        else {
            continue;
        };

        let via = cargo_path
            .strip_prefix(root)
            .map(|p| normalize_rel_path(&p.to_string_lossy()))
            .unwrap_or_else(|_| "Cargo.toml".to_string());

        for section in ["dependencies", "build-dependencies"] {
            if let Some(table) = doc.get(section).and_then(toml::Value::as_table) {
                collect_toml_dep_edges(pkg_name, &via, table, &mut seen, &mut edges);
            }
        }

        if let Some(targets) = doc.get("target").and_then(toml::Value::as_table) {
            for target_cfg in targets.values() {
                for section in ["dependencies", "build-dependencies"] {
                    if let Some(table) = target_cfg.get(section).and_then(toml::Value::as_table) {
                        collect_toml_dep_edges(pkg_name, &via, table, &mut seen, &mut edges);
                    }
                }
            }
        }
    }

    edges
}

fn collect_toml_dep_edges(
    from_module: &str,
    via: &str,
    table: &toml::map::Map<String, toml::Value>,
    seen: &mut HashSet<(String, String)>,
    edges: &mut Vec<ModuleEdge>,
) {
    for (dep_key, dep_val) in table {
        let dep_name = dep_val
            .get("package")
            .and_then(toml::Value::as_str)
            .unwrap_or(dep_key.as_str());
        if seen.insert((from_module.to_string(), dep_name.to_string())) {
            edges.push(ModuleEdge {
                from_module: from_module.to_string(),
                to_module: dep_name.to_string(),
                via: via.to_string(),
            });
        }
    }
}

/// Collect changed file paths relative to `root` from git.
///
/// Gracefully returns an empty list if `root` is not a git repository or `git` is unavailable.
fn collect_changed_files(root: &Path, base_sha: Option<&str>) -> Result<Vec<String>> {
    let Some(repo_subprefix) = git_repo_subprefix(root) else {
        if let Some(sha) = base_sha {
            return Err(anyhow!(
                "`--base {sha}` requires a git repository, but `{}` is not inside a git work tree",
                root.display()
            ));
        }
        return Ok(Vec::new());
    };

    let mut changed: BTreeSet<String> = BTreeSet::new();

    if let Some(sha) = base_sha {
        let diff_out = Command::new("git")
            .arg("-C")
            .arg(root)
            .args(["diff", "--name-only", "-z", sha])
            .output()
            .context("failed to execute `git diff`")?;

        if !diff_out.status.success() {
            let stderr = String::from_utf8_lossy(&diff_out.stderr);
            return Err(anyhow!(
                "`git diff --name-only {sha}` failed: {}",
                stderr.trim()
            ));
        }

        for raw in parse_nul_paths(&diff_out.stdout) {
            if let Some(rel) = strip_git_subprefix(&raw, &repo_subprefix) {
                changed.insert(rel);
            }
        }

        let untracked_out = Command::new("git")
            .arg("-C")
            .arg(root)
            .args(["ls-files", "--others", "--exclude-standard", "-z"])
            .output()
            .context("failed to execute `git ls-files`")?;

        if untracked_out.status.success() {
            // `git ls-files` returns paths relative to `-C <root>`.
            for raw in parse_nul_paths(&untracked_out.stdout) {
                let norm = normalize_rel_path(&raw);
                if !norm.is_empty() {
                    changed.insert(norm);
                }
            }
        }
    } else {
        let status_out = match Command::new("git")
            .arg("-C")
            .arg(root)
            .args(["status", "--porcelain=v1", "-uall", "-z"])
            .output()
        {
            Ok(out) => out,
            Err(_) => return Ok(Vec::new()),
        };

        if !status_out.status.success() {
            return Ok(Vec::new());
        }

        for raw in parse_porcelain_z(&status_out.stdout) {
            if let Some(rel) = strip_git_subprefix(&raw, &repo_subprefix) {
                changed.insert(rel);
            }
        }
    }

    Ok(changed.into_iter().collect())
}

/// If `root` is inside a git repository, returns the normalized relative prefix of `root`
/// inside the git top-level (empty string if `root` IS the git top-level).
fn git_repo_subprefix(root: &Path) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }

    let top_raw = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if top_raw.is_empty() {
        return None;
    }

    let canon_top = fs::canonicalize(&top_raw).unwrap_or_else(|_| PathBuf::from(&top_raw));
    let canon_root = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());

    let rel = canon_root.strip_prefix(&canon_top).ok()?;
    let norm = normalize_rel_path(&rel.to_string_lossy());
    if norm.is_empty() {
        Some(String::new())
    } else {
        Some(format!("{}/", norm.trim_end_matches('/')))
    }
}

fn strip_git_subprefix(path: &str, subprefix: &str) -> Option<String> {
    let norm = normalize_rel_path(path);
    if norm.is_empty() {
        return None;
    }
    if subprefix.is_empty() {
        return Some(norm);
    }
    norm.strip_prefix(subprefix)
        .filter(|rest| !rest.is_empty())
        .map(ToString::to_string)
}

fn parse_nul_paths(bytes: &[u8]) -> Vec<String> {
    bytes
        .split(|&b| b == 0)
        .filter(|slice| !slice.is_empty())
        .map(|slice| String::from_utf8_lossy(slice).to_string())
        .collect()
}

fn parse_porcelain_z(bytes: &[u8]) -> Vec<String> {
    let entries: Vec<&[u8]> = bytes.split(|&b| b == 0).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < entries.len() {
        let rec = entries[i];
        if rec.len() <= 3 {
            i += 1;
            continue;
        }
        let x = rec[0];
        let y = rec[1];
        let path = String::from_utf8_lossy(&rec[3..]).to_string();
        if !path.is_empty() {
            out.push(path);
        }
        // Renames/copies emit an extra NUL-terminated original path right after the new path.
        if x == b'R' || y == b'R' || x == b'C' || y == b'C' {
            i += 2;
        } else {
            i += 1;
        }
    }
    out
}
