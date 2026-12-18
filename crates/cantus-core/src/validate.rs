//! Pure in-memory validation engine for `cantus check`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::schema::{CantusManifest, SUPPORTED_MANIFEST_VERSION};

/// Directed dependency edge observed between a module and a dependency package.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModuleEdge {
    /// Dependent module name (matched by module path or package name).
    pub from_module: String,
    /// Target package / module name (resolved real package name even if renamed in Cargo.toml).
    pub to_module: String,
    /// Source of this edge (e.g. `crates/cantus-cli/Cargo.toml`).
    pub via: String,
    /// True when `to_module` is a member of the same workspace (must be registered in `[[module]]`).
    #[serde(default)]
    pub is_workspace_member: bool,
}

/// One source file supplied for deterministic import-boundary scanning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFile {
    /// Normalized repository-relative path.
    pub path: String,
    /// UTF-8 source contents.
    pub content: String,
}

/// Pure in-memory repository snapshot consumed by [`validate_repo`].
#[derive(Debug, Clone, Default)]
pub struct RepoSnapshot {
    /// Existing relative file paths (normalized with forward slashes, no leading `./`).
    pub existing_files: BTreeSet<String>,
    /// Existing relative directory paths (normalized with trailing `/`).
    pub existing_dirs: BTreeSet<String>,
    /// Observed workspace & external dependency edges.
    pub module_edges: Vec<ModuleEdge>,
    /// Source files scanned for symbol-level `[[import_rule]]` compliance.
    pub source_files: Vec<SourceFile>,
    /// Changed file paths (from `git diff` / working tree) for impact & unmapped detection.
    pub changed_files: Vec<String>,
}

/// Machine-readable violation category.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ViolationKind {
    /// Unsupported manifest schema version.
    SchemaVersion,
    /// Forbidden glob wildcard or malformed path syntax.
    InvalidPathPattern,
    /// Bound file or directory does not exist on disk.
    MissingPath,
    /// Topic referenced in `owns` was never declared in `[[topic]]`.
    UndeclaredTopic,
    /// Two contracts claim ownership of the same topic.
    DuplicateTopicOwner,
    /// Duplicate contract ID.
    DuplicateContractId,
    /// Duplicate module name.
    DuplicateModuleName,
    /// `allow_deps` or a workspace dependency edge references an undeclared module.
    UnknownModuleDep,
    /// Observed dependency violates `allow_deps`.
    ForbiddenModuleDep,
    /// Module dependency graph contains a cycle.
    ModuleCycle,
    /// Source file or manifest imports a symbol outside `allowed_paths`.
    ForbiddenImport,
    /// Changed file inside `watch_roots` is not governed by any contract.
    UnmappedChange,
}

/// Single diagnostic violation reported by `cantus check`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Violation {
    /// Category of violation.
    pub kind: ViolationKind,
    /// Contract, module, rule, or topic identifier.
    pub subject: String,
    /// Actionable human-readable explanation.
    pub message: String,
    /// Optional offending file path or path:line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
}

/// Summary counters for quick CLI & CI inspection.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CheckSummary {
    /// Total hard errors.
    pub error_count: usize,
    /// Total warnings.
    pub warning_count: usize,
    /// Number of affected contracts for the current diff.
    pub affected_contract_count: usize,
    /// Number of unmapped changed files under `watch_roots`.
    pub unmapped_change_count: usize,
}

/// Full structured report produced by [`validate_repo`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CheckReport {
    /// True when `errors` is empty.
    pub ok: bool,
    /// Hard structural, topology, or import violations (exit code 1).
    pub errors: Vec<Violation>,
    /// Non-fatal warnings.
    pub warnings: Vec<Violation>,
    /// Contracts impacted by `changed_files`.
    pub affected_contracts: Vec<String>,
    /// Changed files under `watch_roots` matching no contract (exit code 2 under `--strict`).
    pub unmapped_changes: Vec<String>,
    /// Summary counters.
    pub summary: CheckSummary,
}

/// Normalize a repository-relative path to POSIX forward slashes without leading `./`.
pub fn normalize_rel_path(path: &str) -> String {
    let mut s = path.replace('\\', "/");
    while let Some(stripped) = s.strip_prefix("./") {
        s = stripped.to_string();
    }
    while let Some(stripped) = s.strip_prefix('/') {
        s = stripped.to_string();
    }
    s
}

/// Return true if a raw configured path contains forbidden glob metacharacters, absolute root,
/// Windows drive prefix, backslashes, or traversal (`..`).
pub fn has_forbidden_path_syntax(pattern: &str) -> bool {
    pattern.is_empty()
        || pattern.contains('*')
        || pattern.contains('?')
        || pattern.contains('[')
        || pattern.contains(']')
        || pattern.contains('\\')
        || pattern.starts_with('/')
        || pattern.split('/').any(|seg| seg == "..")
        || pattern.as_bytes().get(1) == Some(&b':')
}

/// Check whether `target_path` matches a Cantus exact file or `/` directory prefix pattern.
pub fn path_matches_pattern(target_path: &str, pattern: &str) -> bool {
    let target = normalize_rel_path(target_path);
    let pat = normalize_rel_path(pattern);
    if pat.ends_with('/') {
        target.starts_with(&pat) || format!("{target}/") == pat
    } else {
        target == pat
    }
}

/// Validate a manifest against an in-memory repository snapshot.
pub fn validate_repo(manifest: &CantusManifest, snapshot: &RepoSnapshot) -> CheckReport {
    let mut errors = Vec::new();
    let warnings = Vec::new();

    if manifest.version != SUPPORTED_MANIFEST_VERSION {
        errors.push(Violation {
            kind: ViolationKind::SchemaVersion,
            subject: "version".to_string(),
            message: format!(
                "unsupported schema version {} (expected {})",
                manifest.version, SUPPORTED_MANIFEST_VERSION
            ),
            location: Some("cantus.toml".to_string()),
        });
    }

    // 0. Validate project configured paths against traversal/absolute syntax.
    for (field, raw) in [
        ("project.taste_file", manifest.project.taste_file.as_str()),
        ("project.taste_db", manifest.project.taste_db.as_str()),
        ("project.vendors_dir", manifest.project.vendors_dir.as_str()),
    ] {
        if has_forbidden_path_syntax(raw) {
            errors.push(Violation {
                kind: ViolationKind::InvalidPathPattern,
                subject: field.to_string(),
                message: format!(
                    "project path `{raw}` uses forbidden absolute, glob, or traversal syntax"
                ),
                location: Some("cantus.toml".to_string()),
            });
        }
    }

    // 1. Validate watch_roots syntax & existence.
    for root in &manifest.project.watch_roots {
        check_bound_path(root, "project.watch_roots", snapshot, &mut errors, true);
    }

    // 2. Validate declared topics, unique contract IDs, topic ownership, and contract paths.
    let declared_topics: HashSet<&str> = manifest.topic.iter().map(|t| t.id.as_str()).collect();
    let mut seen_contracts: HashSet<&str> = HashSet::new();
    let mut topic_owners: HashMap<&str, &str> = HashMap::new();

    for contract in &manifest.contract {
        if !seen_contracts.insert(contract.id.as_str()) {
            errors.push(Violation {
                kind: ViolationKind::DuplicateContractId,
                subject: contract.id.clone(),
                message: format!("duplicate contract id `{}`", contract.id),
                location: Some("cantus.toml".to_string()),
            });
        }

        // Validate RAW contract doc path BEFORE normalization so `/etc/passwd` is rejected.
        if has_forbidden_path_syntax(&contract.path) || contract.path.ends_with('/') {
            errors.push(Violation {
                kind: ViolationKind::InvalidPathPattern,
                subject: contract.id.clone(),
                message: format!(
                    "contract `{}` doc path `{}` must be a clean repo-relative file path",
                    contract.id, contract.path
                ),
                location: Some(contract.path.clone()),
            });
        } else {
            let doc_path = normalize_rel_path(&contract.path);
            if !snapshot.existing_files.contains(&doc_path) {
                errors.push(Violation {
                    kind: ViolationKind::MissingPath,
                    subject: contract.id.clone(),
                    message: format!(
                        "contract `{}` markdown file `{}` does not exist",
                        contract.id, doc_path
                    ),
                    location: Some(doc_path),
                });
            }
        }

        // Topic declarations and unique owner enforcement.
        for topic_id in &contract.owns {
            if !declared_topics.contains(topic_id.as_str()) {
                errors.push(Violation {
                    kind: ViolationKind::UndeclaredTopic,
                    subject: contract.id.clone(),
                    message: format!(
                        "contract `{}` owns undeclared topic `{}`; declare it in [[topic]] first",
                        contract.id, topic_id
                    ),
                    location: Some("cantus.toml".to_string()),
                });
            } else if let Some(prev_owner) = topic_owners.insert(topic_id.as_str(), &contract.id) {
                errors.push(Violation {
                    kind: ViolationKind::DuplicateTopicOwner,
                    subject: topic_id.clone(),
                    message: format!(
                        "topic `{}` has multiple owners: `{}` and `{}`",
                        topic_id, prev_owner, contract.id
                    ),
                    location: Some("cantus.toml".to_string()),
                });
            }
        }

        // Bound code paths must be exact files or `/` directories and physically exist.
        for bound in &contract.paths {
            check_bound_path(bound, &contract.id, snapshot, &mut errors, false);
        }
    }

    // 3. Validate modules, allow_deps, cycles, and observed dependency edges.
    let mut modules_by_name: BTreeMap<&str, &crate::schema::ModuleDef> = BTreeMap::new();
    for module in &manifest.module {
        if modules_by_name
            .insert(module.name.as_str(), module)
            .is_some()
        {
            errors.push(Violation {
                kind: ViolationKind::DuplicateModuleName,
                subject: module.name.clone(),
                message: format!("duplicate module `{}` in [[module]]", module.name),
                location: Some("cantus.toml".to_string()),
            });
        }
        check_bound_path(&module.path, &module.name, snapshot, &mut errors, true);
    }

    for module in &manifest.module {
        for dep in &module.allow_deps {
            if !modules_by_name.contains_key(dep.as_str()) {
                errors.push(Violation {
                    kind: ViolationKind::UnknownModuleDep,
                    subject: module.name.clone(),
                    message: format!(
                        "module `{}` lists unknown module `{}` in allow_deps",
                        module.name, dep
                    ),
                    location: Some("cantus.toml".to_string()),
                });
            }
        }
    }

    detect_module_cycles(&modules_by_name, &mut errors);

    // 4. Validate import_rule syntax & allowed_paths existence first.
    for rule in &manifest.import_rule {
        for allowed in &rule.allowed_paths {
            check_bound_path(allowed, &rule.name, snapshot, &mut errors, false);
        }
    }

    // Check observed module edges against BOTH `allow_deps` AND `[[import_rule]]`
    // (closing the Cargo.toml unused/renamed dependency loophole).
    for edge in &snapshot.module_edges {
        let edge_via = normalize_rel_path(&edge.via);

        if let Some(from_mod) = modules_by_name.get(edge.from_module.as_str()) {
            if edge.from_module != edge.to_module {
                if modules_by_name.contains_key(edge.to_module.as_str()) {
                    if !from_mod.allow_deps.iter().any(|d| d == &edge.to_module) {
                        errors.push(Violation {
                            kind: ViolationKind::ForbiddenModuleDep,
                            subject: edge.from_module.clone(),
                            message: format!(
                                "module `{}` depends on `{}` (via {}), which is not permitted by allow_deps {:?}",
                                edge.from_module, edge.to_module, edge.via, from_mod.allow_deps
                            ),
                            location: Some(edge.via.clone()),
                        });
                    }
                } else if edge.is_workspace_member {
                    errors.push(Violation {
                        kind: ViolationKind::UnknownModuleDep,
                        subject: edge.from_module.clone(),
                        message: format!(
                            "module `{}` depends on unregistered workspace crate `{}` (via {}); register it in [[module]] or remove the dependency",
                            edge.from_module, edge.to_module, edge.via
                        ),
                        location: Some(edge.via.clone()),
                    });
                }
            }
        }

        // Enforce symbol-level `[[import_rule]]` on resolved package dependencies too
        // (normalize `-` vs `_` so Rust crate names like `async-openai` match `async_openai`).
        let normalized_dep = edge.to_module.replace('-', "_");
        for rule in &manifest.import_rule {
            let is_allowed = rule
                .allowed_paths
                .iter()
                .any(|p| path_matches_pattern(&edge_via, p));
            if is_allowed {
                continue;
            }
            for sym in &rule.symbols {
                let normalized_sym = sym.replace('-', "_");
                if edge.to_module == *sym || normalized_dep == normalized_sym {
                    errors.push(Violation {
                        kind: ViolationKind::ForbiddenImport,
                        subject: rule.name.clone(),
                        message: format!(
                            "package `{}` declared as dependency outside allowed_paths {:?}: {}",
                            edge.to_module, rule.allowed_paths, rule.reason
                        ),
                        location: Some(edge.via.clone()),
                    });
                }
            }
        }
    }

    // Scan source files for symbol-level `[[import_rule]]` compliance.
    for src in &snapshot.source_files {
        let norm_path = normalize_rel_path(&src.path);
        let imported = scan_imported_symbols(&src.content);
        if imported.is_empty() {
            continue;
        }
        for rule in &manifest.import_rule {
            let is_allowed = rule
                .allowed_paths
                .iter()
                .any(|p| path_matches_pattern(&norm_path, p));
            if is_allowed {
                continue;
            }
            for sym in &rule.symbols {
                if let Some(&line_no) = imported.get(sym.as_str()) {
                    errors.push(Violation {
                        kind: ViolationKind::ForbiddenImport,
                        subject: rule.name.clone(),
                        message: format!(
                            "symbol `{}` imported outside allowed_paths {:?}: {}",
                            sym, rule.allowed_paths, rule.reason
                        ),
                        location: Some(format!("{norm_path}:{line_no}")),
                    });
                }
            }
        }
    }

    // 5. Compute diff impact (affected_contracts + unmapped_changes under watch_roots).
    let mut affected_set: BTreeSet<String> = BTreeSet::new();
    let mut unmapped_set: BTreeSet<String> = BTreeSet::new();

    for raw_changed in &snapshot.changed_files {
        let changed = normalize_rel_path(raw_changed);
        if changed.is_empty() {
            continue;
        }
        let mut matched_any = false;
        for contract in &manifest.contract {
            let doc_matches = normalize_rel_path(&contract.path) == changed;
            let bound_matches = contract
                .paths
                .iter()
                .any(|p| path_matches_pattern(&changed, p));
            if doc_matches || bound_matches {
                affected_set.insert(contract.id.clone());
                matched_any = true;
            }
        }
        if !matched_any {
            let in_watch_root = manifest
                .project
                .watch_roots
                .iter()
                .any(|root| path_matches_pattern(&changed, root));
            if in_watch_root {
                unmapped_set.insert(changed);
            }
        }
    }

    let affected_contracts: Vec<String> = affected_set.into_iter().collect();
    let unmapped_changes: Vec<String> = unmapped_set.into_iter().collect();
    let summary = CheckSummary {
        error_count: errors.len(),
        warning_count: warnings.len(),
        affected_contract_count: affected_contracts.len(),
        unmapped_change_count: unmapped_changes.len(),
    };

    CheckReport {
        ok: errors.is_empty(),
        errors,
        warnings,
        affected_contracts,
        unmapped_changes,
        summary,
    }
}

fn check_bound_path(
    raw: &str,
    subject: &str,
    snapshot: &RepoSnapshot,
    errors: &mut Vec<Violation>,
    require_dir: bool,
) {
    if has_forbidden_path_syntax(raw) {
        errors.push(Violation {
            kind: ViolationKind::InvalidPathPattern,
            subject: subject.to_string(),
            message: format!(
                "path `{raw}` uses forbidden glob, absolute, or traversal syntax; use exact repo-relative files or `/` directory prefixes"
            ),
            location: Some(raw.to_string()),
        });
        return;
    }

    let norm = normalize_rel_path(raw);
    if require_dir && !norm.ends_with('/') {
        errors.push(Violation {
            kind: ViolationKind::InvalidPathPattern,
            subject: subject.to_string(),
            message: format!("directory path `{raw}` must end with `/`"),
            location: Some(raw.to_string()),
        });
        return;
    }

    if norm.ends_with('/') {
        if !snapshot.existing_dirs.contains(&norm) {
            errors.push(Violation {
                kind: ViolationKind::MissingPath,
                subject: subject.to_string(),
                message: format!("bound directory `{norm}` does not exist"),
                location: Some(norm),
            });
        }
    } else if !snapshot.existing_files.contains(&norm) {
        errors.push(Violation {
            kind: ViolationKind::MissingPath,
            subject: subject.to_string(),
            message: format!(
                "bound file `{norm}` does not exist (if it is a directory, end with `/`)"
            ),
            location: Some(norm),
        });
    }
}

fn detect_module_cycles(
    modules: &BTreeMap<&str, &crate::schema::ModuleDef>,
    errors: &mut Vec<Violation>,
) {
    let mut state: HashMap<&str, u8> = HashMap::new();
    let mut reported: HashSet<String> = HashSet::new();

    for &name in modules.keys() {
        if state.get(name).copied().unwrap_or(0) == 0 {
            let mut stack = Vec::new();
            dfs_cycle(name, modules, &mut state, &mut stack, &mut reported, errors);
        }
    }
}

fn dfs_cycle<'a>(
    node: &'a str,
    modules: &BTreeMap<&'a str, &'a crate::schema::ModuleDef>,
    state: &mut HashMap<&'a str, u8>,
    stack: &mut Vec<&'a str>,
    reported: &mut HashSet<String>,
    errors: &mut Vec<Violation>,
) {
    state.insert(node, 1);
    stack.push(node);

    if let Some(def) = modules.get(node) {
        for dep in &def.allow_deps {
            let dep_str = dep.as_str();
            if !modules.contains_key(dep_str) {
                continue;
            }
            match state.get(dep_str).copied().unwrap_or(0) {
                0 => dfs_cycle(dep_str, modules, state, stack, reported, errors),
                1 => {
                    if let Some(pos) = stack.iter().position(|&n| n == dep_str) {
                        let mut cycle: Vec<&str> = stack[pos..].to_vec();
                        cycle.push(dep_str);
                        let key = cycle.join(" -> ");
                        if reported.insert(key.clone()) {
                            errors.push(Violation {
                                kind: ViolationKind::ModuleCycle,
                                subject: node.to_string(),
                                message: format!("cyclic module dependency detected: {key}"),
                                location: Some("cantus.toml".to_string()),
                            });
                        }
                    }
                }
                _ => {}
            }
        }
    }

    stack.pop();
    state.insert(node, 2);
}

/// Deterministically extract imported root symbols -> first 1-based line number,
/// skipping `//` comments, `/* ... */` block comments, and string literals (including
/// multi-line Rust raw strings `r#"..."#`).
pub fn scan_imported_symbols(content: &str) -> HashMap<String, usize> {
    let mut found: HashMap<String, usize> = HashMap::new();
    let (no_comments, no_comments_or_strings) = strip_comments_and_strings(content);

    for (idx, raw_line) in no_comments_or_strings.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }

        if let Some(rest) = strip_rust_use_prefix(line) {
            if let Some(sym) = extract_leading_ident(rest) {
                found.entry(sym).or_insert(line_no);
            }
        } else if let Some(rest) = line.strip_prefix("extern crate ")
            && let Some(sym) = extract_leading_ident(rest)
        {
            found.entry(sym).or_insert(line_no);
        }

        for sym in extract_rust_path_roots(line) {
            found.entry(sym).or_insert(line_no);
        }

        if let Some(rest) = line.strip_prefix("from ")
            && rest.contains(" import ")
            && let Some(sym) = extract_leading_ident(rest)
        {
            found.entry(sym).or_insert(line_no);
        } else if let Some(rest) = line.strip_prefix("import ")
            && !rest.contains(" from ")
            && let Some(sym) = extract_leading_ident(rest)
        {
            found.entry(sym).or_insert(line_no);
        }
    }

    for (idx, raw_line) in no_comments.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw_line.trim();
        if line.contains(" from ")
            && let Some(pkg) = extract_quoted_after(line, " from ")
        {
            found.entry(pkg).or_insert(line_no);
        }
        if let Some(pkg) = extract_quoted_after(line, "require(") {
            found.entry(pkg).or_insert(line_no);
        }
    }

    found
}

fn strip_rust_use_prefix(line: &str) -> Option<&str> {
    if let Some(rest) = line.strip_prefix("use ") {
        return Some(rest.trim_start());
    }
    if let Some(after_pub) = line.strip_prefix("pub") {
        let after_pub = after_pub.trim_start();
        let after_vis = if after_pub.starts_with('(') {
            after_pub
                .split_once(')')
                .map(|(_, tail)| tail.trim_start())?
        } else {
            after_pub
        };
        if let Some(rest) = after_vis.strip_prefix("use ") {
            return Some(rest.trim_start());
        }
    }
    None
}

fn extract_leading_ident(s: &str) -> Option<String> {
    let trimmed = s.trim_start().trim_start_matches("::");
    let ident: String = trimmed
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if ident.is_empty() { None } else { Some(ident) }
}

fn extract_rust_path_roots(line: &str) -> Vec<String> {
    let mut roots = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i] == b':' && bytes[i + 1] == b':' {
            let mut start = i;
            while start > 0 {
                let b = bytes[start - 1];
                if b.is_ascii_alphanumeric() || b == b'_' {
                    start -= 1;
                } else {
                    break;
                }
            }
            if start < i {
                let preceded_by_colon = start >= 2 && &bytes[start - 2..start] == b"::";
                if !preceded_by_colon {
                    let root = &line[start..i];
                    if !matches!(root, "self" | "super" | "crate" | "std" | "core" | "alloc") {
                        roots.push(root.to_string());
                    }
                }
            }
            i += 2;
        } else {
            i += 1;
        }
    }
    roots
}

fn extract_quoted_after(line: &str, marker: &str) -> Option<String> {
    let idx = line.find(marker)?;
    let tail = line[idx + marker.len()..].trim_start();
    let quote = tail.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let inner = &tail[1..];
    let end = inner.find(quote)?;
    let pkg = &inner[..end];
    let root = pkg.split('/').next().unwrap_or(pkg);
    if root.is_empty() || root.starts_with('.') {
        None
    } else {
        Some(root.to_string())
    }
}

fn strip_comments_and_strings(content: &str) -> (String, String) {
    let mut no_comments = String::with_capacity(content.len());
    let mut code_only = String::with_capacity(content.len());
    let chars: Vec<char> = content.chars().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        if i + 1 < len && chars[i] == '/' && chars[i + 1] == '/' {
            while i < len && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }

        if i + 1 < len && chars[i] == '/' && chars[i + 1] == '*' {
            i += 2;
            while i < len {
                if chars[i] == '\n' {
                    no_comments.push('\n');
                    code_only.push('\n');
                    i += 1;
                } else if i + 1 < len && chars[i] == '*' && chars[i + 1] == '/' {
                    i += 2;
                    break;
                } else {
                    i += 1;
                }
            }
            continue;
        }

        if let Some((prefix_len, hashes)) = detect_rust_raw_string(&chars, i) {
            for &ch in &chars[i..i + prefix_len] {
                no_comments.push(ch);
            }
            code_only.push(' ');
            i += prefix_len;
            while i < len {
                let c = chars[i];
                no_comments.push(c);
                if c == '\n' {
                    code_only.push('\n');
                }
                if c == '"' && matches_hashes(&chars, i + 1, hashes) {
                    for _ in 0..hashes {
                        no_comments.push('#');
                    }
                    i += 1 + hashes;
                    break;
                }
                i += 1;
            }
            continue;
        }

        if chars[i] == '"' {
            no_comments.push('"');
            code_only.push(' ');
            i += 1;
            while i < len {
                let c = chars[i];
                no_comments.push(c);
                if c == '\n' {
                    code_only.push('\n');
                    i += 1;
                } else if c == '\\' && i + 1 < len {
                    no_comments.push(chars[i + 1]);
                    if chars[i + 1] == '\n' {
                        code_only.push('\n');
                    }
                    i += 2;
                } else {
                    i += 1;
                    if c == '"' {
                        break;
                    }
                }
            }
            continue;
        }

        if chars[i] == '\''
            && let Some(end_idx) = detect_char_literal_end(&chars, i)
        {
            for &ch in &chars[i..=end_idx] {
                no_comments.push(ch);
            }
            code_only.push(' ');
            i = end_idx + 1;
            continue;
        }

        let c = chars[i];
        no_comments.push(c);
        code_only.push(c);
        i += 1;
    }

    (no_comments, code_only)
}

fn detect_rust_raw_string(chars: &[char], idx: usize) -> Option<(usize, usize)> {
    if idx > 0 && (chars[idx - 1].is_ascii_alphanumeric() || chars[idx - 1] == '_') {
        return None;
    }
    let mut cursor = idx;
    if chars.get(cursor) == Some(&'b') && chars.get(cursor + 1) == Some(&'r') {
        cursor += 2;
    } else if chars.get(cursor) == Some(&'r') {
        cursor += 1;
    } else {
        return None;
    }
    let mut hashes = 0usize;
    while chars.get(cursor) == Some(&'#') {
        hashes += 1;
        cursor += 1;
    }
    if chars.get(cursor) == Some(&'"') {
        Some((cursor - idx + 1, hashes))
    } else {
        None
    }
}

fn matches_hashes(chars: &[char], start: usize, count: usize) -> bool {
    if start + count > chars.len() {
        return false;
    }
    (0..count).all(|offset| chars[start + offset] == '#')
}

fn detect_char_literal_end(chars: &[char], idx: usize) -> Option<usize> {
    if chars.get(idx + 1) == Some(&'\\') {
        let mut j = idx + 2;
        while j < chars.len() && j <= idx + 6 {
            if chars[j] == '\'' {
                return Some(j);
            }
            if chars[j] == '\n' {
                return None;
            }
            j += 1;
        }
        None
    } else if chars.get(idx + 2) == Some(&'\'') && chars.get(idx + 1) != Some(&'\n') {
        Some(idx + 2)
    } else {
        None
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn sample_manifest() -> CantusManifest {
        let toml = r#"
version = 1

[project]
name = "demo"
watch_roots = ["crates/"]

[[topic]]
id = "core-arch"
aka = ["架构"]

[[contract]]
id = "C-00"
path = "docs/00.md"
owns = ["core-arch"]
paths = ["crates/core/"]
summary = "Core is pure."
invariants = ["No IO in core."]

[[module]]
name = "core"
path = "crates/core/"
role = "domain"
allow_deps = []

[[module]]
name = "cli"
path = "crates/cli/"
role = "app"
allow_deps = ["core"]

[[import_rule]]
name = "sqlite-only-in-cli"
symbols = ["rusqlite"]
allowed_paths = ["crates/cli/"]
reason = "No SQLite in core."
"#;
        CantusManifest::from_toml_str(toml).unwrap()
    }

    fn base_snapshot() -> RepoSnapshot {
        let mut snap = RepoSnapshot::default();
        snap.existing_files.insert("docs/00.md".to_string());
        snap.existing_files
            .insert("crates/core/src/lib.rs".to_string());
        snap.existing_files
            .insert("crates/cli/src/main.rs".to_string());
        snap.existing_dirs.insert("crates/".to_string());
        snap.existing_dirs.insert("crates/core/".to_string());
        snap.existing_dirs.insert("crates/cli/".to_string());
        snap
    }

    #[test]
    fn test_should_pass_clean_repo() {
        let manifest = sample_manifest();
        let mut snap = base_snapshot();
        snap.module_edges.push(ModuleEdge {
            from_module: "cli".to_string(),
            to_module: "core".to_string(),
            via: "crates/cli/Cargo.toml".to_string(),
            is_workspace_member: true,
        });
        snap.changed_files
            .push("crates/core/src/lib.rs".to_string());

        let report = validate_repo(&manifest, &snap);
        assert!(report.ok);
        assert_eq!(report.affected_contracts, vec!["C-00"]);
        assert!(report.unmapped_changes.is_empty());
    }

    #[test]
    fn test_should_catch_all_four_negative_injections() {
        let mut manifest = sample_manifest();
        manifest.contract[0]
            .paths
            .push("crates/core/deleted.rs".to_string());
        manifest.contract.push(crate::ContractDef {
            id: "C-01".to_string(),
            path: "docs/00.md".to_string(),
            owns: vec!["core-arch".to_string()],
            paths: vec!["crates/cli/".to_string()],
            summary: "Dup".to_string(),
            invariants: vec![],
        });

        let mut snap = base_snapshot();
        snap.module_edges.push(ModuleEdge {
            from_module: "core".to_string(),
            to_module: "cli".to_string(),
            via: "crates/core/Cargo.toml".to_string(),
            is_workspace_member: true,
        });
        snap.source_files.push(SourceFile {
            path: "crates/core/src/lib.rs".to_string(),
            content: "// rusqlite::Connection is ignored in comment\nuse rusqlite::Connection;\n"
                .to_string(),
        });
        snap.changed_files
            .push("crates/orphan/src/lib.rs".to_string());

        let report = validate_repo(&manifest, &snap);
        assert!(!report.ok);
        let kinds: Vec<ViolationKind> = report.errors.iter().map(|v| v.kind).collect();
        assert!(kinds.contains(&ViolationKind::MissingPath));
        assert!(kinds.contains(&ViolationKind::DuplicateTopicOwner));
        assert!(kinds.contains(&ViolationKind::ForbiddenModuleDep));
        assert!(kinds.contains(&ViolationKind::ForbiddenImport));
        assert_eq!(report.unmapped_changes, vec!["crates/orphan/src/lib.rs"]);
    }

    #[test]
    fn test_should_catch_cargo_dep_import_rule_and_unregistered_workspace_dep() {
        let manifest = sample_manifest();
        let mut snap = base_snapshot();
        // Unused/renamed `rusqlite` declared in core's Cargo.toml must fail even with no source `use`.
        snap.module_edges.push(ModuleEdge {
            from_module: "core".to_string(),
            to_module: "rusqlite".to_string(),
            via: "crates/core/Cargo.toml".to_string(),
            is_workspace_member: false,
        });
        // Dependency on unregistered workspace crate must fail.
        snap.module_edges.push(ModuleEdge {
            from_module: "cli".to_string(),
            to_module: "secret-internal".to_string(),
            via: "crates/cli/Cargo.toml".to_string(),
            is_workspace_member: true,
        });

        let report = validate_repo(&manifest, &snap);
        assert!(!report.ok);
        assert!(
            report
                .errors
                .iter()
                .any(|v| v.kind == ViolationKind::ForbiddenImport)
        );
        assert!(
            report
                .errors
                .iter()
                .any(|v| v.kind == ViolationKind::UnknownModuleDep)
        );
    }

    #[test]
    fn test_should_reject_absolute_contract_doc_path() {
        let mut manifest = sample_manifest();
        manifest.contract[0].path = "/docs/00.md".to_string();
        let snap = base_snapshot();
        let report = validate_repo(&manifest, &snap);
        assert!(!report.ok);
        assert!(
            report
                .errors
                .iter()
                .any(|v| v.kind == ViolationKind::InvalidPathPattern)
        );
    }

    #[test]
    fn test_should_ignore_comments_and_strings_when_scanning_imports() {
        let code = r####"
// use rusqlite::Connection;
/* rusqlite::open() */
const DOC: &str = "use rusqlite::Connection;";
const RAW: &str = r#"
use rusqlite::Connection;
let _ = rusqlite::Connection::open_in_memory();
"#;
fn main() {}
"####;
        let symbols = scan_imported_symbols(code);
        assert!(!symbols.contains_key("rusqlite"));
    }

    #[test]
    fn test_should_detect_module_cycle() {
        let mut manifest = sample_manifest();
        manifest.module[0].allow_deps.push("cli".to_string());
        let snap = base_snapshot();
        let report = validate_repo(&manifest, &snap);
        assert!(!report.ok);
        assert!(
            report
                .errors
                .iter()
                .any(|v| v.kind == ViolationKind::ModuleCycle)
        );
    }
}
