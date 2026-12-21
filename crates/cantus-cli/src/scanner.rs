//! Repository scanner building an in-memory [`RepoSnapshot`] for `cantus check`.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, anyhow};
use cantus_core::{
    CantusManifest, ModuleEdge, RepoSnapshot, SourceFile, normalize_extension, normalize_rel_path,
    path_matches_pattern,
};
use serde::Deserialize;

/// Maximum source file size scanned for symbol imports and pattern rules (512 KiB).
const MAX_SOURCE_BYTES: u64 = 512 * 1024;

/// Directory names always excluded from repository walking.
const IGNORED_DIRS: &[&str] = &[".git", "target", "node_modules", ".vendors"];

/// Default source file extensions scanned for `[[import_rule]]` and `[[pattern_rule]]` compliance.
const SOURCE_EXTENSIONS: &[&str] = &["rs", "swift", "ts", "tsx", "js", "jsx", "go", "py"];

/// Build a full [`RepoSnapshot`] for `root` against `manifest`.
pub fn build_repo_snapshot(
    root: &Path,
    manifest: &CantusManifest,
    base_sha: Option<&str>,
) -> Result<RepoSnapshot> {
    let mut snapshot = RepoSnapshot::default();

    let ignored_rel_dirs = build_ignored_rel_dirs(manifest);
    let ignored_file_prefixes = build_ignored_file_prefixes(manifest);
    let scan_extensions = build_scan_extensions(manifest);

    walk_repo(
        root,
        root,
        &ignored_rel_dirs,
        &ignored_file_prefixes,
        &scan_extensions,
        &mut snapshot,
    )?;

    snapshot.module_edges = extract_rust_module_edges(root, manifest);
    snapshot.contract_docs = load_contract_docs(root, manifest);
    snapshot.changed_files = collect_changed_files(root, base_sha)?;

    Ok(snapshot)
}

fn load_contract_docs(
    root: &Path,
    manifest: &CantusManifest,
) -> std::collections::BTreeMap<String, String> {
    let mut docs = std::collections::BTreeMap::new();
    for contract in &manifest.contract {
        if cantus_core::has_forbidden_path_syntax(&contract.path) || contract.path.ends_with('/') {
            continue;
        }
        let norm = normalize_rel_path(&contract.path);
        if docs.contains_key(&norm) {
            continue;
        }
        if let Ok(abs) = crate::workspace::resolve_repo_path(root, &contract.path)
            && let Ok(content) = fs::read_to_string(&abs)
        {
            docs.insert(norm, content);
        }
    }
    docs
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

fn build_scan_extensions(manifest: &CantusManifest) -> HashSet<String> {
    let mut exts: HashSet<String> = SOURCE_EXTENSIONS.iter().map(|s| (*s).to_string()).collect();
    for rule in &manifest.pattern_rule {
        for raw_ext in &rule.extensions {
            if let Some(norm) = normalize_extension(raw_ext) {
                exts.insert(norm);
            }
        }
    }
    exts
}

fn walk_repo(
    root: &Path,
    dir: &Path,
    ignored_rel_dirs: &HashSet<String>,
    ignored_file_prefixes: &[String],
    scan_extensions: &HashSet<String>,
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
                scan_extensions,
                snapshot,
            )?;
        } else if file_type.is_file() {
            if ignored_file_prefixes.iter().any(|p| rel.starts_with(p)) {
                continue;
            }
            snapshot.existing_files.insert(rel.clone());

            if is_scannable_source(&path, scan_extensions)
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

fn is_scannable_source(path: &Path, scan_extensions: &HashSet<String>) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    scan_extensions.contains(&ext.to_ascii_lowercase())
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
        && let Some(edges) = try_cargo_metadata_edges(root, &root_cargo, manifest)
    {
        return edges;
    }

    extract_cargo_toml_fallback_edges(root, manifest)
}

/// Match a package's repo-relative `Cargo.toml` path against `manifest.module` directory prefixes
/// (most-specific prefix wins), falling back to `pkg_name` if no module prefix matches.
fn resolve_module_name(manifest: &CantusManifest, via_rel: &str, pkg_name: &str) -> String {
    manifest
        .module
        .iter()
        .filter(|m| path_matches_pattern(via_rel, &m.path))
        .max_by_key(|m| m.path.len())
        .map(|m| m.name.clone())
        .unwrap_or_else(|| pkg_name.to_string())
}

fn try_cargo_metadata_edges(
    root: &Path,
    root_cargo: &Path,
    manifest: &CantusManifest,
) -> Option<Vec<ModuleEdge>> {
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

    // First pass: collect workspace package names and map package names -> declared module names.
    let mut workspace_members: HashSet<String> = HashSet::new();
    let mut pkg_to_module: HashMap<String, String> = HashMap::new();
    let mut resolved_pkgs: Vec<(String, String, Vec<CargoMetadataDep>)> = Vec::new();

    for pkg in meta.packages {
        let via = rel_manifest_display(root, &canon_root, Path::new(&pkg.manifest_path));
        let from_module = resolve_module_name(manifest, &via, &pkg.name);
        workspace_members.insert(pkg.name.clone());
        pkg_to_module.insert(pkg.name.clone(), from_module.clone());
        resolved_pkgs.push((from_module, via, pkg.dependencies));
    }

    // Second pass: emit edges with accurate `from_module`, resolved `to_module`, and
    // `is_workspace_member` flag (preserving external deps like `rusqlite` with real `dep.name`).
    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut edges = Vec::new();

    for (from_module, via, dependencies) in resolved_pkgs {
        for dep in dependencies {
            if dep.kind.as_deref() == Some("dev") {
                continue;
            }
            let is_workspace_member = workspace_members.contains(&dep.name);
            let to_module = pkg_to_module
                .get(&dep.name)
                .cloned()
                .unwrap_or_else(|| dep.name.clone());
            if seen.insert((from_module.clone(), to_module.clone())) {
                edges.push(ModuleEdge {
                    from_module: from_module.clone(),
                    to_module,
                    via: via.clone(),
                    is_workspace_member,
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
    let mut workspace_dep_packages: HashMap<String, String> = HashMap::new();

    let root_cargo = root.join("Cargo.toml");
    if root_cargo.is_file() {
        candidate_manifests.insert(root_cargo.clone());
        if let Ok(raw_root) = fs::read_to_string(&root_cargo)
            && let Ok(root_doc) = toml::from_str::<toml::Value>(&raw_root)
            && let Some(ws) = root_doc.get("workspace")
        {
            if let Some(members) = ws.get("members").and_then(toml::Value::as_array) {
                for member in members.iter().filter_map(toml::Value::as_str) {
                    if !member.contains('*') {
                        let cargo_path = root.join(member).join("Cargo.toml");
                        if cargo_path.is_file() {
                            candidate_manifests.insert(cargo_path);
                        }
                    }
                }
            }
            if let Some(ws_deps) = ws.get("dependencies").and_then(toml::Value::as_table) {
                for (dep_key, dep_val) in ws_deps {
                    if let Some(real_pkg) = dep_val.get("package").and_then(toml::Value::as_str) {
                        workspace_dep_packages.insert(dep_key.clone(), real_pkg.to_string());
                    }
                }
            }
        }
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

    // Pass 1: parse packages and build workspace member & module maps.
    let mut workspace_members: HashSet<String> = HashSet::new();
    let mut pkg_to_module: HashMap<String, String> = HashMap::new();
    let mut parsed_packages: Vec<(String, String, toml::Value)> = Vec::new();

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
            .map(ToString::to_string)
        else {
            continue;
        };

        let via = cargo_path
            .strip_prefix(root)
            .map(|p| normalize_rel_path(&p.to_string_lossy()))
            .unwrap_or_else(|_| "Cargo.toml".to_string());

        let from_module = resolve_module_name(manifest, &via, &pkg_name);
        workspace_members.insert(pkg_name.clone());
        pkg_to_module.insert(pkg_name, from_module.clone());
        parsed_packages.push((from_module, via, doc));
    }

    // Pass 2: collect edges with accurate `is_workspace_member` and resolved package names.
    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut edges = Vec::new();

    for (from_module, via, doc) in parsed_packages {
        for section in ["dependencies", "build-dependencies"] {
            if let Some(table) = doc.get(section).and_then(toml::Value::as_table) {
                collect_toml_dep_edges(
                    &from_module,
                    &via,
                    table,
                    &workspace_members,
                    &pkg_to_module,
                    &workspace_dep_packages,
                    &mut seen,
                    &mut edges,
                );
            }
        }

        if let Some(targets) = doc.get("target").and_then(toml::Value::as_table) {
            for target_cfg in targets.values() {
                for section in ["dependencies", "build-dependencies"] {
                    if let Some(table) = target_cfg.get(section).and_then(toml::Value::as_table) {
                        collect_toml_dep_edges(
                            &from_module,
                            &via,
                            table,
                            &workspace_members,
                            &pkg_to_module,
                            &workspace_dep_packages,
                            &mut seen,
                            &mut edges,
                        );
                    }
                }
            }
        }
    }

    edges
}

#[allow(clippy::too_many_arguments)]
fn collect_toml_dep_edges(
    from_module: &str,
    via: &str,
    table: &toml::map::Map<String, toml::Value>,
    workspace_members: &HashSet<String>,
    pkg_to_module: &HashMap<String, String>,
    workspace_dep_packages: &HashMap<String, String>,
    seen: &mut HashSet<(String, String)>,
    edges: &mut Vec<ModuleEdge>,
) {
    for (dep_key, dep_val) in table {
        let dep_name = dep_val
            .get("package")
            .and_then(toml::Value::as_str)
            .or_else(|| {
                if dep_val.get("workspace").and_then(toml::Value::as_bool) == Some(true) {
                    workspace_dep_packages.get(dep_key).map(String::as_str)
                } else {
                    None
                }
            })
            .unwrap_or(dep_key.as_str());

        let is_workspace_member = workspace_members.contains(dep_name);
        let to_module = pkg_to_module
            .get(dep_name)
            .cloned()
            .unwrap_or_else(|| dep_name.to_string());

        if seen.insert((from_module.to_string(), to_module.clone())) {
            edges.push(ModuleEdge {
                from_module: from_module.to_string(),
                to_module,
                via: via.to_string(),
                is_workspace_member,
            });
        }
    }
}

/// Collect changed file paths relative to `root` from git.
///
/// Returns an empty list if `root` is not inside a git work tree (when `base_sha` is `None`).
/// Returns an error if `base_sha` is invalid or if `git` fails inside a detected git repository.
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
        let trimmed = sha.trim();
        if trimmed.is_empty() || trimmed.starts_with('-') {
            return Err(anyhow!(
                "invalid `--base` ref `{sha}`: must be a valid git commit ref or SHA"
            ));
        }

        // First verify and resolve `sha` strictly to a commit OID so filenames/pathspecs
        // (e.g. `cantus.toml`) or invalid refs are rejected with a clear error.
        let commit_spec = format!("{trimmed}^{{commit}}");
        let verify_out = Command::new("git")
            .arg("-C")
            .arg(root)
            .args(["rev-parse", "--verify", "--quiet", &commit_spec])
            .output()
            .context("failed to execute `git rev-parse --verify`")?;

        if !verify_out.status.success() {
            let stderr = String::from_utf8_lossy(&verify_out.stderr);
            let detail = stderr.trim();
            if detail.is_empty() {
                return Err(anyhow!(
                    "invalid `--base` ref `{sha}`: does not resolve to a git commit"
                ));
            }
            return Err(anyhow!(
                "invalid `--base` ref `{sha}`: does not resolve to a git commit ({detail})"
            ));
        }

        let oid = String::from_utf8_lossy(&verify_out.stdout)
            .trim()
            .to_string();
        if oid.is_empty() {
            return Err(anyhow!(
                "invalid `--base` ref `{sha}`: resolved to empty commit OID"
            ));
        }

        let diff_out = Command::new("git")
            .arg("-C")
            .arg(root)
            .args(["diff", "--name-status", "-z", &oid, "--"])
            .output()
            .context("failed to execute `git diff`")?;

        if !diff_out.status.success() {
            let stderr = String::from_utf8_lossy(&diff_out.stderr);
            return Err(anyhow!(
                "`git diff --name-status {oid} --` failed: {}",
                stderr.trim()
            ));
        }

        for raw in parse_name_status_z(&diff_out.stdout) {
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

        if !untracked_out.status.success() {
            let stderr = String::from_utf8_lossy(&untracked_out.stderr);
            return Err(anyhow!(
                "`git ls-files --others --exclude-standard -z` failed: {}",
                stderr.trim()
            ));
        }

        // `git ls-files` returns paths relative to `-C <root>`.
        for raw in parse_nul_paths(&untracked_out.stdout) {
            let norm = normalize_rel_path(&raw);
            if !norm.is_empty() {
                changed.insert(norm);
            }
        }
    } else {
        let status_out = Command::new("git")
            .arg("-C")
            .arg(root)
            .args(["status", "--porcelain=v1", "-uall", "-z"])
            .output()
            .context("failed to execute `git status --porcelain=v1 -uall -z`")?;

        if !status_out.status.success() {
            let stderr = String::from_utf8_lossy(&status_out.stderr);
            return Err(anyhow!(
                "`git status --porcelain=v1 -uall -z` failed inside git repository `{}`: {}",
                root.display(),
                stderr.trim()
            ));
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

/// Parse `git diff --name-status -z` output, including BOTH old and new paths for `R`/`C` entries.
fn parse_name_status_z(bytes: &[u8]) -> Vec<String> {
    let tokens: Vec<&[u8]> = bytes.split(|&b| b == 0).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let status = tokens[i];
        if status.is_empty() {
            i += 1;
            continue;
        }
        let first = status[0];
        if first == b'R' || first == b'C' {
            if let Some(old_path) = tokens.get(i + 1)
                && !old_path.is_empty()
            {
                out.push(String::from_utf8_lossy(old_path).to_string());
            }
            if let Some(new_path) = tokens.get(i + 2)
                && !new_path.is_empty()
            {
                out.push(String::from_utf8_lossy(new_path).to_string());
            }
            i += 3;
        } else {
            if let Some(path) = tokens.get(i + 1)
                && !path.is_empty()
            {
                out.push(String::from_utf8_lossy(path).to_string());
            }
            i += 2;
        }
    }
    out
}

/// Parse `git status --porcelain=v1 -uall -z` output, including BOTH destination and original
/// paths for `R`/`C` entries.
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
            if let Some(orig) = entries.get(i + 1)
                && !orig.is_empty()
            {
                out.push(String::from_utf8_lossy(orig).to_string());
            }
            i += 2;
        } else {
            i += 1;
        }
    }
    out
}
