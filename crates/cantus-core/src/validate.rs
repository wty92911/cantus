//! Pure in-memory validation engine for `cantus check`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use regex_lite::Regex;
use serde::{Deserialize, Serialize};

use crate::schema::{
    CantusManifest, ContractDef, PatternRuleDef, SUPPORTED_MANIFEST_VERSION, normalize_extension,
};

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
    /// Contract markdown contents keyed by normalized relative path for doc quality checks.
    pub contract_docs: BTreeMap<String, String>,
    /// Research cards under `docs/research/*.md` keyed by normalized relative path.
    pub research_docs: BTreeMap<String, String>,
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
    /// Two contracts claim ownership of the same topic.
    DuplicateTopicOwner,
    /// Duplicate contract ID.
    DuplicateContractId,
    /// Contract `parent` or `depends_on` references an unknown contract ID.
    UnknownContractRef,
    /// Contract `parent` / `depends_on` graph contains a cycle.
    ContractCycle,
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
    /// `[[pattern_rule]]` declaration has invalid extension, empty pattern, or invalid regex.
    InvalidPatternRule,
    /// Source file matches a forbidden `[[pattern_rule]]` outside `allowed_paths`.
    ForbiddenPattern,
    /// Research Spike/Study card under `docs/research/` is incomplete or lacks a GO/NO-GO verdict.
    InvalidResearchCard,
    /// Live contract document exceeds soft line threshold (consider splitting into child contracts).
    DocTooLong,
    /// Live contract document embeds a large non-diagram code block (pseudocode smell).
    DocPseudocodeBlock,
    /// Live contract document still contains `TODO` or `TBD` placeholders.
    DocPlaceholder,
    /// Bound code changed in diff without touching the governing contract markdown file.
    ContractDrift,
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
    /// Number of directly affected contracts for the current diff.
    pub affected_contract_count: usize,
    /// Number of ancestor contracts pulled in by child contract changes.
    pub ancestor_contract_count: usize,
    /// Number of downstream contracts needing recheck because an upstream/parent contract changed.
    pub needs_recheck_count: usize,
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
    /// Non-fatal quality signals (e.g. doc length, pseudocode, or contract drift warnings).
    pub warnings: Vec<Violation>,
    /// Contracts directly impacted by `changed_files`.
    pub affected_contracts: Vec<String>,
    /// Ancestor contracts above `affected_contracts` via `parent`.
    #[serde(default)]
    pub ancestor_contracts: Vec<String>,
    /// Child or dependent contracts that should be re-checked because a parent/upstream contract doc changed.
    #[serde(default)]
    pub needs_recheck: Vec<String>,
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
    let mut warnings = Vec::new();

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
    if has_forbidden_path_syntax(&manifest.project.taste_file) {
        errors.push(Violation {
            kind: ViolationKind::InvalidPathPattern,
            subject: "project.taste_file".to_string(),
            message: format!(
                "project path `{}` uses forbidden absolute, glob, or traversal syntax",
                manifest.project.taste_file
            ),
            location: Some("cantus.toml".to_string()),
        });
    }

    // 1. Validate watch_roots syntax & existence.
    for root in &manifest.project.watch_roots {
        check_bound_path(root, "project.watch_roots", snapshot, &mut errors, true);
    }

    // 2. Validate unique contract IDs, topic ownership uniqueness, contract paths, and doc quality.
    let mut contracts_by_id: BTreeMap<&str, &ContractDef> = BTreeMap::new();
    let mut topic_owners: HashMap<&str, &str> = HashMap::new();

    for contract in &manifest.contract {
        if contracts_by_id
            .insert(contract.id.as_str(), contract)
            .is_some()
        {
            errors.push(Violation {
                kind: ViolationKind::DuplicateContractId,
                subject: contract.id.clone(),
                message: format!("duplicate contract id `{}`", contract.id),
                location: Some("cantus.toml".to_string()),
            });
        }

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
            } else if let Some(doc_content) = snapshot.contract_docs.get(&doc_path) {
                lint_contract_doc(
                    contract,
                    &doc_path,
                    doc_content,
                    manifest.project.max_doc_lines,
                    manifest.project.max_code_block_lines,
                    &mut warnings,
                );
            }
        }

        for topic_id in &contract.owns {
            if let Some(prev_owner) = topic_owners.insert(topic_id.as_str(), &contract.id) {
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

        for bound in &contract.paths {
            check_bound_path(bound, &contract.id, snapshot, &mut errors, false);
        }
    }

    // 2b. Validate contract hierarchy (`parent` & `depends_on` existence + acyclicity).
    validate_contract_graph(&manifest.contract, &contracts_by_id, &mut errors);

    // 2c. Validate research Spike / Study cards under `docs/research/*.md`.
    validate_research_docs(&snapshot.research_docs, &mut errors);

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

    // Check observed module edges against BOTH `allow_deps` AND `[[import_rule]]`.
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

    // 4b. Validate and compile `[[pattern_rule]]` definitions.
    let compiled_pattern_rules =
        compile_pattern_rules(&manifest.pattern_rule, snapshot, &mut errors);

    for src in &snapshot.source_files {
        let norm_path = normalize_rel_path(&src.path);
        let ext = file_extension(&norm_path);
        let (no_comments, no_comments_or_strings) =
            strip_comments_and_strings_for_ext(&src.content, ext.as_deref());

        if !manifest.import_rule.is_empty() {
            let imported = scan_imported_symbols_from_stripped(
                &no_comments,
                &no_comments_or_strings,
                ext.as_deref(),
            );
            if !imported.is_empty() {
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
        }

        for rule in &compiled_pattern_rules {
            if !rule.paths.is_empty()
                && !rule
                    .paths
                    .iter()
                    .any(|p| path_matches_pattern(&norm_path, p))
            {
                continue;
            }
            if !rule.extensions.is_empty()
                && ext
                    .as_deref()
                    .is_none_or(|e| !rule.extensions.iter().any(|re| re == e))
            {
                continue;
            }
            if rule
                .allowed_paths
                .iter()
                .any(|p| path_matches_pattern(&norm_path, p))
            {
                continue;
            }

            for matcher in &rule.matchers {
                if let Some(line_no) = find_first_matching_line(&no_comments, matcher) {
                    errors.push(Violation {
                        kind: ViolationKind::ForbiddenPattern,
                        subject: rule.name.clone(),
                        message: format!(
                            "forbidden pattern `{}` matched outside allowed_paths {:?}: {}",
                            matcher.raw(),
                            rule.allowed_paths,
                            rule.reason
                        ),
                        location: Some(format!("{norm_path}:{line_no}")),
                    });
                }
            }
        }
    }

    // 5. Compute bidirectional diff impact:
    //    - affected_contracts: contracts whose doc or bound paths changed
    //    - ancestor_contracts: parent chain above affected_contracts
    //    - needs_recheck: child or dependent contracts whose parent/upstream contract doc changed
    //    - stale_contracts: contracts whose bound files changed without touching their docs/*.md
    //    - unmapped_changes: changed files under watch_roots hitting no contract
    let mut affected_set: BTreeSet<String> = BTreeSet::new();
    let mut doc_changed_ids: BTreeSet<String> = BTreeSet::new();
    let mut code_changed_by_contract: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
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
            if doc_matches {
                doc_changed_ids.insert(contract.id.clone());
            } else if bound_matches {
                code_changed_by_contract
                    .entry(contract.id.clone())
                    .or_default()
                    .insert(changed.clone());
            }
            if doc_matches || bound_matches {
                affected_set.insert(contract.id.clone());
                matched_any = true;
            }
        }
        if !matched_any && snapshot.existing_files.contains(&changed) {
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

    // Emit non-blocking contract drift warnings when bound code changed without touching docs/*.md.
    for (contract_id, changed_files) in &code_changed_by_contract {
        if doc_changed_ids.contains(contract_id) {
            continue;
        }
        if let Some(contract) = contracts_by_id.get(contract_id.as_str()) {
            let doc_path = normalize_rel_path(&contract.path);
            let sample = changed_files
                .iter()
                .next()
                .map(String::as_str)
                .unwrap_or("");
            let file_count = changed_files.len();
            let detail = if file_count == 1 {
                format!("`{sample}`")
            } else {
                format!("{file_count} files including `{sample}`")
            };
            warnings.push(Violation {
                kind: ViolationKind::ContractDrift,
                subject: contract_id.clone(),
                message: format!(
                    "bound code changed ({detail}) without updating contract doc `{doc_path}`; verify whether invariants or boundaries drifted"
                ),
                location: Some(doc_path),
            });
        }
    }

    let mut ancestor_set: BTreeSet<String> = BTreeSet::new();
    for id in &affected_set {
        let mut cur = contracts_by_id
            .get(id.as_str())
            .and_then(|c| c.parent.as_deref());
        let mut visited: HashSet<&str> = HashSet::new();
        while let Some(parent_id) = cur {
            if !visited.insert(parent_id) {
                break;
            }
            if !affected_set.contains(parent_id) && contracts_by_id.contains_key(parent_id) {
                ancestor_set.insert(parent_id.to_string());
            }
            cur = contracts_by_id
                .get(parent_id)
                .and_then(|c| c.parent.as_deref());
        }
    }

    // Reverse graph: upstream_id -> downstream contract IDs (children + dependents).
    let mut reverse_edges: HashMap<&str, Vec<&str>> = HashMap::new();
    for contract in &manifest.contract {
        if let Some(parent_id) = contract.parent.as_deref() {
            reverse_edges
                .entry(parent_id)
                .or_default()
                .push(contract.id.as_str());
        }
        for dep_id in &contract.depends_on {
            reverse_edges
                .entry(dep_id.as_str())
                .or_default()
                .push(contract.id.as_str());
        }
    }

    let mut needs_recheck_set: BTreeSet<String> = BTreeSet::new();
    let mut expanded: HashSet<&str> = HashSet::new();
    let mut queue: Vec<&str> = doc_changed_ids.iter().map(String::as_str).collect();
    while let Some(upstream) = queue.pop() {
        if !expanded.insert(upstream) {
            continue;
        }
        if let Some(downstreams) = reverse_edges.get(upstream) {
            for &child in downstreams {
                if child != upstream {
                    needs_recheck_set.insert(child.to_string());
                    if !expanded.contains(child) {
                        queue.push(child);
                    }
                }
            }
        }
    }

    let affected_contracts: Vec<String> = affected_set.into_iter().collect();
    let ancestor_contracts: Vec<String> = ancestor_set.into_iter().collect();
    let needs_recheck: Vec<String> = needs_recheck_set.into_iter().collect();
    let unmapped_changes: Vec<String> = unmapped_set.into_iter().collect();
    let summary = CheckSummary {
        error_count: errors.len(),
        warning_count: warnings.len(),
        affected_contract_count: affected_contracts.len(),
        ancestor_contract_count: ancestor_contracts.len(),
        needs_recheck_count: needs_recheck.len(),
        unmapped_change_count: unmapped_changes.len(),
    };

    CheckReport {
        ok: errors.is_empty(),
        errors,
        warnings,
        affected_contracts,
        ancestor_contracts,
        needs_recheck,
        unmapped_changes,
        summary,
    }
}

fn validate_contract_graph(
    contracts: &[ContractDef],
    contracts_by_id: &BTreeMap<&str, &ContractDef>,
    errors: &mut Vec<Violation>,
) {
    for contract in contracts {
        if let Some(parent_id) = contract.parent.as_deref() {
            if parent_id == contract.id {
                errors.push(Violation {
                    kind: ViolationKind::ContractCycle,
                    subject: contract.id.clone(),
                    message: format!("contract `{}` cannot be its own parent", contract.id),
                    location: Some("cantus.toml".to_string()),
                });
            } else if !contracts_by_id.contains_key(parent_id) {
                errors.push(Violation {
                    kind: ViolationKind::UnknownContractRef,
                    subject: contract.id.clone(),
                    message: format!(
                        "contract `{}` references unknown parent `{parent_id}`",
                        contract.id
                    ),
                    location: Some("cantus.toml".to_string()),
                });
            }
        }

        for dep_id in &contract.depends_on {
            if dep_id == &contract.id {
                errors.push(Violation {
                    kind: ViolationKind::ContractCycle,
                    subject: contract.id.clone(),
                    message: format!("contract `{}` cannot depend on itself", contract.id),
                    location: Some("cantus.toml".to_string()),
                });
            } else if !contracts_by_id.contains_key(dep_id.as_str()) {
                errors.push(Violation {
                    kind: ViolationKind::UnknownContractRef,
                    subject: contract.id.clone(),
                    message: format!(
                        "contract `{}` references unknown depends_on contract `{dep_id}`",
                        contract.id
                    ),
                    location: Some("cantus.toml".to_string()),
                });
            }
        }
    }

    // Detect cycles across combined parent + depends_on edges.
    let mut state: HashMap<&str, u8> = HashMap::new();
    let mut reported: HashSet<String> = HashSet::new();
    for &id in contracts_by_id.keys() {
        if state.get(id).copied().unwrap_or(0) == 0 {
            let mut stack = Vec::new();
            dfs_contract_cycle(
                id,
                contracts_by_id,
                &mut state,
                &mut stack,
                &mut reported,
                errors,
            );
        }
    }
}

fn dfs_contract_cycle<'a>(
    node: &'a str,
    contracts: &BTreeMap<&'a str, &'a ContractDef>,
    state: &mut HashMap<&'a str, u8>,
    stack: &mut Vec<&'a str>,
    reported: &mut HashSet<String>,
    errors: &mut Vec<Violation>,
) {
    state.insert(node, 1);
    stack.push(node);

    if let Some(def) = contracts.get(node) {
        let mut neighbors: Vec<&'a str> = Vec::new();
        if let Some(parent) = def.parent.as_deref()
            && parent != node
            && contracts.contains_key(parent)
        {
            neighbors.push(parent);
        }
        for dep in &def.depends_on {
            if dep.as_str() != node && contracts.contains_key(dep.as_str()) {
                neighbors.push(dep.as_str());
            }
        }

        for next in neighbors {
            match state.get(next).copied().unwrap_or(0) {
                0 => dfs_contract_cycle(next, contracts, state, stack, reported, errors),
                1 => {
                    if let Some(pos) = stack.iter().position(|&n| n == next) {
                        let mut cycle: Vec<&str> = stack[pos..].to_vec();
                        cycle.push(next);
                        let key = cycle.join(" -> ");
                        if reported.insert(key.clone()) {
                            errors.push(Violation {
                                kind: ViolationKind::ContractCycle,
                                subject: node.to_string(),
                                message: format!("cyclic contract relationship detected: {key}"),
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

fn lint_contract_doc(
    contract: &ContractDef,
    doc_path: &str,
    content: &str,
    max_doc_lines: usize,
    max_code_block_lines: usize,
    warnings: &mut Vec<Violation>,
) {
    let total_lines = content.lines().count();
    if max_doc_lines > 0 && total_lines > max_doc_lines {
        warnings.push(Violation {
            kind: ViolationKind::DocTooLong,
            subject: contract.id.clone(),
            message: format!(
                "contract doc `{doc_path}` has {total_lines} lines (soft limit {max_doc_lines}); consider splitting into parent + child contracts"
            ),
            location: Some(doc_path.to_string()),
        });
    }

    let mut in_fence = false;
    let mut fence_lang = String::new();
    let mut fence_start_line = 0usize;
    let mut fence_lines = 0usize;
    let mut reported_placeholder = false;

    for (idx, raw_line) in content.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw_line.trim();

        if let Some(rest) = trimmed.strip_prefix("```") {
            if !in_fence {
                in_fence = true;
                fence_lang = rest.trim().to_ascii_lowercase();
                fence_start_line = line_no;
                fence_lines = 0;
            } else {
                let is_diagram = matches!(
                    fence_lang.as_str(),
                    "" | "text" | "ascii" | "plain" | "mermaid"
                );
                if max_code_block_lines > 0 && !is_diagram && fence_lines > max_code_block_lines {
                    warnings.push(Violation {
                        kind: ViolationKind::DocPseudocodeBlock,
                        subject: contract.id.clone(),
                        message: format!(
                            "contract doc `{doc_path}` embeds a {fence_lines}-line `{fence_lang}` code block (soft limit {max_code_block_lines}); keep implementation details in code, not specs"
                        ),
                        location: Some(format!("{doc_path}:{fence_start_line}")),
                    });
                }
                in_fence = false;
            }
            continue;
        }

        if in_fence {
            fence_lines += 1;
            continue;
        }

        if !reported_placeholder && contains_placeholder_token(trimmed) {
            warnings.push(Violation {
                kind: ViolationKind::DocPlaceholder,
                subject: contract.id.clone(),
                message: format!(
                    "contract doc `{doc_path}` contains unresolved placeholder (`TBD`/`TODO`) at line {line_no}"
                ),
                location: Some(format!("{doc_path}:{line_no}")),
            });
            reported_placeholder = true;
        }
    }
}

fn contains_placeholder_token(line: &str) -> bool {
    // Ignore inline code spans like `` `TBD` `` when documenting rules about placeholders.
    let mut outside_backticks = String::with_capacity(line.len());
    let mut in_tick = false;
    for ch in line.chars() {
        if ch == '`' {
            in_tick = !in_tick;
            outside_backticks.push(' ');
        } else if !in_tick {
            outside_backticks.push(ch);
        }
    }
    outside_backticks
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| matches!(word, "TBD" | "TODO"))
}

fn validate_research_docs(research_docs: &BTreeMap<String, String>, errors: &mut Vec<Violation>) {
    for (raw_path, content) in research_docs {
        let path = normalize_rel_path(raw_path);
        let file_name = path.rsplit('/').next().unwrap_or(path.as_str());
        let is_spike = file_name.starts_with("spike-");
        let is_study = file_name.starts_with("study-");
        if !is_spike && !is_study {
            continue;
        }

        let mut reasons = Vec::new();
        if content.trim().is_empty() {
            reasons.push("research card is empty");
        }
        if content.lines().any(contains_tbd_outside_backticks) {
            reasons.push("research card still contains `TBD` placeholder");
        }
        if is_spike && !has_spike_verdict(content) {
            reasons.push("spike card must include an explicit `Decision: GO` or `Decision: NO-GO`");
        }
        if is_study
            && (!has_non_empty_h2(content, "Adopted") || !has_non_empty_h2(content, "Avoided"))
        {
            reasons
                .push("study card must include non-empty `## Adopted` and `## Avoided` sections");
        }

        for reason in reasons {
            errors.push(Violation {
                kind: ViolationKind::InvalidResearchCard,
                subject: file_name.to_string(),
                message: reason.to_string(),
                location: Some(path.clone()),
            });
        }
    }
}

fn contains_tbd_outside_backticks(line: &str) -> bool {
    let mut outside = String::with_capacity(line.len());
    let mut in_tick = false;
    for ch in line.chars() {
        if ch == '`' {
            in_tick = !in_tick;
            outside.push(' ');
        } else if !in_tick {
            outside.push(ch);
        }
    }
    outside
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| word.eq_ignore_ascii_case("TBD"))
}

fn has_spike_verdict(content: &str) -> bool {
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
    false
}

fn has_non_empty_h2(content: &str, heading_name: &str) -> bool {
    let mut in_section = false;
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(heading) = trimmed.strip_prefix("## ") {
            if in_section {
                break;
            }
            let h = heading.trim();
            if h.eq_ignore_ascii_case(heading_name)
                || h.to_ascii_lowercase()
                    .starts_with(&format!("{} ", heading_name.to_ascii_lowercase()))
            {
                in_section = true;
            }
            continue;
        }
        if in_section && !trimmed.is_empty() && !trimmed.starts_with("```") {
            let body = trimmed.trim_start_matches(['-', '*', ' ']).trim();
            if !body.is_empty() && !body.ends_with(':') {
                return true;
            }
        }
    }
    false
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

enum PatternMatcher {
    Literal(String),
    Regex { raw: String, regex: Regex },
}

impl PatternMatcher {
    fn raw(&self) -> &str {
        match self {
            Self::Literal(s) => s.as_str(),
            Self::Regex { raw, .. } => raw.as_str(),
        }
    }

    fn matches_line(&self, line: &str) -> bool {
        match self {
            Self::Literal(pat) => line.contains(pat.as_str()),
            Self::Regex { regex, .. } => regex.is_match(line),
        }
    }
}

struct CompiledPatternRule {
    name: String,
    paths: Vec<String>,
    extensions: Vec<String>,
    matchers: Vec<PatternMatcher>,
    allowed_paths: Vec<String>,
    reason: String,
}

fn compile_pattern_rules(
    rules: &[PatternRuleDef],
    snapshot: &RepoSnapshot,
    errors: &mut Vec<Violation>,
) -> Vec<CompiledPatternRule> {
    let mut compiled = Vec::new();
    let mut seen_names: HashSet<&str> = HashSet::new();

    for rule in rules {
        if rule.name.trim().is_empty() {
            errors.push(Violation {
                kind: ViolationKind::InvalidPatternRule,
                subject: "pattern_rule".to_string(),
                message: "pattern_rule `name` must not be empty".to_string(),
                location: Some("cantus.toml".to_string()),
            });
        } else if !seen_names.insert(rule.name.as_str()) {
            errors.push(Violation {
                kind: ViolationKind::InvalidPatternRule,
                subject: rule.name.clone(),
                message: format!("duplicate pattern_rule name `{}`", rule.name),
                location: Some("cantus.toml".to_string()),
            });
        }

        for p in &rule.paths {
            check_bound_path(p, &rule.name, snapshot, errors, false);
        }
        for allowed in &rule.allowed_paths {
            check_bound_path(allowed, &rule.name, snapshot, errors, false);
        }

        let mut normalized_exts = Vec::new();
        for raw_ext in &rule.extensions {
            if let Some(ext) = normalize_extension(raw_ext) {
                normalized_exts.push(ext);
            } else {
                errors.push(Violation {
                    kind: ViolationKind::InvalidPatternRule,
                    subject: rule.name.clone(),
                    message: format!(
                        "pattern_rule `{}` has invalid extension `{raw_ext}` (expected plain extension like `swift` or `rs`)",
                        rule.name
                    ),
                    location: Some("cantus.toml".to_string()),
                });
            }
        }

        if rule.patterns.is_empty() {
            errors.push(Violation {
                kind: ViolationKind::InvalidPatternRule,
                subject: rule.name.clone(),
                message: format!(
                    "pattern_rule `{}` must declare at least one pattern",
                    rule.name
                ),
                location: Some("cantus.toml".to_string()),
            });
            continue;
        }

        let mut matchers = Vec::new();
        for raw_pat in &rule.patterns {
            if raw_pat.is_empty() {
                errors.push(Violation {
                    kind: ViolationKind::InvalidPatternRule,
                    subject: rule.name.clone(),
                    message: format!(
                        "pattern_rule `{}` contains an empty pattern string",
                        rule.name
                    ),
                    location: Some("cantus.toml".to_string()),
                });
                continue;
            }
            if rule.regex {
                match Regex::new(raw_pat) {
                    Ok(regex) => matchers.push(PatternMatcher::Regex {
                        raw: raw_pat.clone(),
                        regex,
                    }),
                    Err(err) => errors.push(Violation {
                        kind: ViolationKind::InvalidPatternRule,
                        subject: rule.name.clone(),
                        message: format!(
                            "pattern_rule `{}` has invalid regex `{raw_pat}`: {err}",
                            rule.name
                        ),
                        location: Some("cantus.toml".to_string()),
                    }),
                }
            } else {
                matchers.push(PatternMatcher::Literal(raw_pat.clone()));
            }
        }

        if !matchers.is_empty() {
            compiled.push(CompiledPatternRule {
                name: rule.name.clone(),
                paths: rule.paths.clone(),
                extensions: normalized_exts,
                matchers,
                allowed_paths: rule.allowed_paths.clone(),
                reason: rule.reason.clone(),
            });
        }
    }

    compiled
}

fn find_first_matching_line(content: &str, matcher: &PatternMatcher) -> Option<usize> {
    for (idx, line) in content.lines().enumerate() {
        if matcher.matches_line(line) {
            return Some(idx + 1);
        }
    }
    None
}

fn file_extension(norm_path: &str) -> Option<String> {
    let file_name = norm_path.rsplit('/').next()?;
    let (_, ext) = file_name.rsplit_once('.')?;
    normalize_extension(ext)
}

/// Deterministically extract imported root symbols -> first 1-based line number,
/// skipping comments and string literals (including multi-line Rust raw strings `r#"..."#`).
pub fn scan_imported_symbols(content: &str) -> HashMap<String, usize> {
    let (no_comments, no_comments_or_strings) =
        strip_comments_and_strings_for_ext(content, Some("rs"));
    scan_imported_symbols_from_stripped(&no_comments, &no_comments_or_strings, Some("rs"))
}

fn scan_imported_symbols_from_stripped(
    no_comments: &str,
    no_comments_or_strings: &str,
    ext: Option<&str>,
) -> HashMap<String, usize> {
    let mut found: HashMap<String, usize> = HashMap::new();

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
        } else if let Some(rest) = strip_import_prefix(line)
            && !rest.contains(" from ")
            && let Some(sym) = extract_leading_ident(rest)
        {
            found.entry(sym).or_insert(line_no);
        }
    }

    let is_go = ext == Some("go");
    let mut in_go_import_block = false;
    for (idx, raw_line) in no_comments.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }

        if is_go {
            if in_go_import_block {
                if let Some(before_close) = line.split(')').next() {
                    if let Some(pkg) = extract_first_double_quoted(before_close) {
                        found.entry(pkg).or_insert(line_no);
                    }
                    if line.contains(')') {
                        in_go_import_block = false;
                    }
                }
                continue;
            }
            if let Some(rest) = line.strip_prefix("import")
                && rest
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_whitespace() || c == '(')
            {
                let trimmed = rest.trim_start();
                if let Some(after_paren) = trimmed.strip_prefix('(') {
                    if let Some(pkg) = extract_first_double_quoted(after_paren) {
                        found.entry(pkg).or_insert(line_no);
                    }
                    if !after_paren.contains(')') {
                        in_go_import_block = true;
                    }
                } else if let Some(pkg) = extract_first_double_quoted(trimmed) {
                    found.entry(pkg).or_insert(line_no);
                }
            }
        }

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

fn strip_import_prefix(line: &str) -> Option<&str> {
    if let Some(rest) = line.strip_prefix("import ") {
        return Some(rest.trim_start());
    }
    // Swift supports `@testable import Foo` and access-level imports like `internal import Foo`.
    for prefix in [
        "@testable ",
        "@_exported ",
        "public ",
        "internal ",
        "private ",
        "fileprivate ",
        "package ",
    ] {
        if let Some(after) = line.strip_prefix(prefix) {
            let trimmed = after.trim_start();
            if let Some(rest) = trimmed.strip_prefix("import ") {
                return Some(rest.trim_start());
            }
        }
    }
    None
}

fn extract_first_double_quoted(s: &str) -> Option<String> {
    let start = s.find('"')?;
    let inner = &s[start + 1..];
    let end = inner.find('"')?;
    let pkg = inner[..end].trim();
    if pkg.is_empty() {
        None
    } else {
        Some(pkg.to_string())
    }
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

fn strip_comments_and_strings_for_ext(content: &str, ext: Option<&str>) -> (String, String) {
    let mut no_comments = String::with_capacity(content.len());
    let mut code_only = String::with_capacity(content.len());
    let chars: Vec<char> = content.chars().collect();
    let len = chars.len();
    let mut i = 0;

    let is_python = ext == Some("py");
    let is_rust = ext == Some("rs");
    let is_js_like = matches!(ext, Some("ts" | "tsx" | "js" | "jsx"));
    let supports_single_quoted_string = is_python || is_js_like;
    let supports_backtick_string = ext == Some("go") || is_js_like;

    while i < len {
        // Python `#` line comments (never treat `//` or `/*` as comments in Python).
        if is_python && chars[i] == '#' {
            while i < len && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }

        // C-style `//` and `/* ... */` comments (non-Python languages).
        if !is_python && i + 1 < len && chars[i] == '/' && chars[i + 1] == '/' {
            while i < len && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }

        if !is_python && i + 1 < len && chars[i] == '/' && chars[i + 1] == '*' {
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

        // Rust raw strings `r#"..."#` / `br#"..."#`.
        if is_rust && let Some((prefix_len, hashes)) = detect_rust_raw_string(&chars, i) {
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

        // Quoted strings: `"..."`, JS/Python `'...'`, and Go/JS `` `...` ``.
        let quote_escape = if chars[i] == '"' {
            Some(('"', true))
        } else if supports_single_quoted_string && chars[i] == '\'' {
            Some(('\'', true))
        } else if supports_backtick_string && chars[i] == '`' {
            Some(('`', is_js_like))
        } else {
            None
        };

        if let Some((delim, allow_escape)) = quote_escape {
            no_comments.push(delim);
            code_only.push(' ');
            i += 1;
            while i < len {
                let c = chars[i];
                no_comments.push(c);
                if c == '\n' {
                    code_only.push('\n');
                    i += 1;
                } else if allow_escape && c == '\\' && i + 1 < len {
                    no_comments.push(chars[i + 1]);
                    if chars[i + 1] == '\n' {
                        code_only.push('\n');
                    }
                    i += 2;
                } else {
                    i += 1;
                    if c == delim {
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
    fn test_should_track_parent_child_ancestors_and_recheck_propagation() {
        let toml = r#"
version = 1

[project]
name = "demo"
watch_roots = ["crates/"]

[[contract]]
id = "ROOT-00"
path = "docs/00.md"
owns = ["root"]
paths = ["cantus.toml"]
summary = "Root contract"
invariants = ["Global invariant"]

[[contract]]
id = "CHILD-01"
parent = "ROOT-00"
path = "docs/01.md"
owns = ["child"]
paths = ["crates/core/"]
summary = "Child contract"
invariants = ["Child invariant"]

[[contract]]
id = "PEER-02"
depends_on = ["ROOT-00"]
path = "docs/02.md"
owns = ["peer"]
paths = ["crates/cli/"]
summary = "Dependent peer"
invariants = ["Peer invariant"]
"#;
        let manifest = CantusManifest::from_toml_str(toml).unwrap();
        let mut snap = base_snapshot();
        snap.existing_files.insert("cantus.toml".to_string());
        snap.existing_files.insert("docs/01.md".to_string());
        snap.existing_files.insert("docs/02.md".to_string());

        // Case 1: changing child code surfaces ancestor ROOT-00.
        snap.changed_files = vec!["crates/core/src/lib.rs".to_string()];
        let report1 = validate_repo(&manifest, &snap);
        assert!(report1.ok);
        assert_eq!(report1.affected_contracts, vec!["CHILD-01"]);
        assert_eq!(report1.ancestor_contracts, vec!["ROOT-00"]);
        assert!(report1.needs_recheck.is_empty());

        // Case 2: changing parent doc flags both CHILD-01 and PEER-02 for recheck.
        snap.changed_files = vec!["docs/00.md".to_string()];
        let report2 = validate_repo(&manifest, &snap);
        assert!(report2.ok);
        assert_eq!(report2.affected_contracts, vec!["ROOT-00"]);
        assert_eq!(report2.needs_recheck, vec!["CHILD-01", "PEER-02"]);

        // Case 3: changing BOTH parent and child docs simultaneously STILL flags CHILD-01 for recheck.
        snap.changed_files = vec!["docs/00.md".to_string(), "docs/01.md".to_string()];
        let report3 = validate_repo(&manifest, &snap);
        assert!(report3.ok);
        assert_eq!(report3.needs_recheck, vec!["CHILD-01", "PEER-02"]);
    }

    #[test]
    fn test_should_reject_contract_cycles_and_unknown_parent() {
        let toml = r#"
version = 1

[project]
name = "demo"

[[contract]]
id = "A"
parent = "B"
path = "docs/00.md"
summary = "A"

[[contract]]
id = "B"
parent = "A"
depends_on = ["MISSING"]
path = "docs/00.md"
summary = "B"
"#;
        let manifest = CantusManifest::from_toml_str(toml).unwrap();
        let snap = base_snapshot();
        let report = validate_repo(&manifest, &snap);
        assert!(!report.ok);
        assert!(
            report
                .errors
                .iter()
                .any(|v| v.kind == ViolationKind::ContractCycle)
        );
        assert!(
            report
                .errors
                .iter()
                .any(|v| v.kind == ViolationKind::UnknownContractRef)
        );
    }

    #[test]
    fn test_should_warn_on_long_doc_pseudocode_block_and_placeholders() {
        let mut manifest = sample_manifest();
        manifest.project.max_doc_lines = 10;
        manifest.project.max_code_block_lines = 3;

        let mut snap = base_snapshot();
        let mut doc = String::from("# Spec\n\nNeeds work TBD\n\n```rust\n");
        for i in 0..6 {
            doc.push_str(&format!("let x_{i} = {i};\n"));
        }
        doc.push_str("```\n\n```text\n");
        for _ in 0..6 {
            doc.push_str("diagram line\n");
        }
        doc.push_str("```\n");
        snap.contract_docs.insert("docs/00.md".to_string(), doc);

        let report = validate_repo(&manifest, &snap);
        assert!(report.ok); // warnings do not break `ok`
        let kinds: Vec<ViolationKind> = report.warnings.iter().map(|w| w.kind).collect();
        assert!(kinds.contains(&ViolationKind::DocTooLong));
        assert!(kinds.contains(&ViolationKind::DocPseudocodeBlock));
        assert!(kinds.contains(&ViolationKind::DocPlaceholder));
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
            parent: None,
            depends_on: vec![],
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
        snap.existing_files
            .insert("crates/orphan/src/lib.rs".to_string());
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
        snap.module_edges.push(ModuleEdge {
            from_module: "core".to_string(),
            to_module: "rusqlite".to_string(),
            via: "crates/core/Cargo.toml".to_string(),
            is_workspace_member: false,
        });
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

    #[test]
    fn test_should_enforce_cross_language_pattern_rules_with_literal_regex_and_allowlist() {
        let toml = r#"
version = 1

[project]
name = "tacet"

[[pattern_rule]]
name = "no-swiftui-animation"
paths = ["macos/Sources/"]
extensions = [".swift"]
patterns = ["withAnimation"]
allowed_paths = ["macos/Sources/Allowed.swift"]
reason = "Tacet forbids SwiftUI animations."

[[pattern_rule]]
name = "no-osascript"
extensions = ["rs", "swift", "py", "ts", "go"]
patterns = ["osascript"]
reason = "Never shell out to osascript."

[[pattern_rule]]
name = "no-raw-html-regex"
extensions = ["tsx", "ts"]
patterns = ["dangerouslySetInnerHTML\\s*="]
regex = true
reason = "Avoid XSS sink."
"#;
        let manifest = CantusManifest::from_toml_str(toml).unwrap();
        let mut snap = RepoSnapshot::default();
        snap.existing_dirs.insert("macos/".to_string());
        snap.existing_dirs.insert("macos/Sources/".to_string());
        snap.existing_files
            .insert("macos/Sources/AppView.swift".to_string());
        snap.existing_files
            .insert("macos/Sources/Allowed.swift".to_string());
        snap.existing_files
            .insert("crates/daemon/src/main.rs".to_string());
        snap.existing_files.insert("scripts/helper.py".to_string());
        snap.existing_files.insert("web/App.tsx".to_string());
        snap.existing_files.insert("cmd/agent/main.go".to_string());

        // 1. Swift file violating withAnimation on line 3 (line 1 comment ignored).
        snap.source_files.push(SourceFile {
            path: "macos/Sources/AppView.swift".to_string(),
            content: "// Never call withAnimation here\nfunc tap() {\n    withAnimation { shown = true }\n}\n"
                .to_string(),
        });
        // 2. Allowlisted Swift file should NOT trigger.
        snap.source_files.push(SourceFile {
            path: "macos/Sources/Allowed.swift".to_string(),
            content: "func ok() { withAnimation {} }\n".to_string(),
        });
        // 3. Rust file invoking osascript inside string literal SHOULD trigger.
        snap.source_files.push(SourceFile {
            path: "crates/daemon/src/main.rs".to_string(),
            content: "fn run() {\n    let _ = Command::new(\"osascript\");\n}\n".to_string(),
        });
        // 4. Python file mentioning osascript only in `#` comment should NOT trigger (and `//` division is kept).
        snap.source_files.push(SourceFile {
            path: "scripts/helper.py".to_string(),
            content: "# osascript is forbidden\nx = 10 // 2\n".to_string(),
        });
        // 5. TSX file matching regex pattern SHOULD trigger.
        snap.source_files.push(SourceFile {
            path: "web/App.tsx".to_string(),
            content: "export const C = () => <div dangerouslySetInnerHTML = {{ __html: x }} />;\n"
                .to_string(),
        });
        // 6. Go file with osascript in raw backtick string SHOULD trigger.
        snap.source_files.push(SourceFile {
            path: "cmd/agent/main.go".to_string(),
            content: "package main\n// osascript comment\nconst cmd = `/usr/bin/osascript`\n"
                .to_string(),
        });

        let report = validate_repo(&manifest, &snap);
        assert!(!report.ok);
        let pattern_errors: Vec<&Violation> = report
            .errors
            .iter()
            .filter(|v| v.kind == ViolationKind::ForbiddenPattern)
            .collect();
        assert_eq!(pattern_errors.len(), 4, "got: {pattern_errors:?}");
        assert!(
            pattern_errors
                .iter()
                .any(|v| v.subject == "no-swiftui-animation"
                    && v.location.as_deref() == Some("macos/Sources/AppView.swift:3"))
        );
        assert!(pattern_errors.iter().any(|v| v.subject == "no-osascript"
            && v.location.as_deref() == Some("crates/daemon/src/main.rs:2")));
        assert!(
            pattern_errors
                .iter()
                .any(|v| v.subject == "no-raw-html-regex"
                    && v.location.as_deref() == Some("web/App.tsx:1"))
        );
        assert!(
            pattern_errors.iter().any(|v| v.subject == "no-osascript"
                && v.location.as_deref() == Some("cmd/agent/main.go:3"))
        );
    }

    #[test]
    fn test_should_reject_invalid_pattern_rule_regex_and_extension() {
        let toml = r#"
version = 1

[project]
name = "demo"

[[pattern_rule]]
name = "bad-regex"
extensions = ["*.rs"]
patterns = ["[unclosed"]
regex = true
reason = "test"
"#;
        let manifest = CantusManifest::from_toml_str(toml).unwrap();
        let snap = RepoSnapshot::default();
        let report = validate_repo(&manifest, &snap);
        assert!(!report.ok);
        let invalid_count = report
            .errors
            .iter()
            .filter(|v| v.kind == ViolationKind::InvalidPatternRule)
            .count();
        assert_eq!(invalid_count, 2);
    }

    #[test]
    fn test_should_scan_swift_go_and_python_imports() {
        let toml = r#"
version = 1

[project]
name = "polyglot"

[[import_rule]]
name = "no-net-http"
symbols = ["net/http", "WebKit", "requests"]
allowed_paths = []
reason = "Keep offline."
"#;
        let manifest = CantusManifest::from_toml_str(toml).unwrap();
        let mut snap = RepoSnapshot::default();
        snap.source_files.push(SourceFile {
            path: "macos/App.swift".to_string(),
            content: "// import WebKit\n@testable import WebKit\n".to_string(),
        });
        snap.source_files.push(SourceFile {
            path: "cmd/main.go".to_string(),
            content: "package main\nimport (\n\t\"fmt\"\n\t\"net/http\"\n)\n".to_string(),
        });
        snap.source_files.push(SourceFile {
            path: "tools/clean.py".to_string(),
            content: "# import requests\nprint('ok')\n".to_string(),
        });

        let report = validate_repo(&manifest, &snap);
        assert!(!report.ok);
        let import_errs: Vec<&Violation> = report
            .errors
            .iter()
            .filter(|v| v.kind == ViolationKind::ForbiddenImport)
            .collect();
        assert_eq!(import_errs.len(), 2, "got: {import_errs:?}");
        assert!(
            import_errs
                .iter()
                .any(|v| v.location.as_deref() == Some("macos/App.swift:2"))
        );
        assert!(
            import_errs
                .iter()
                .any(|v| v.location.as_deref() == Some("cmd/main.go:4"))
        );
    }

    #[test]
    fn test_should_emit_non_blocking_contract_drift_warning_when_code_changes_without_doc() {
        let manifest = sample_manifest();
        let mut snap = base_snapshot();

        // Case 1: code changed, doc NOT changed -> non-blocking ContractDrift warning.
        snap.changed_files = vec!["crates/core/src/lib.rs".to_string()];
        let report1 = validate_repo(&manifest, &snap);
        assert!(report1.ok);
        assert!(
            report1
                .warnings
                .iter()
                .any(|w| w.kind == ViolationKind::ContractDrift
                    && w.subject == "C-00"
                    && w.location.as_deref() == Some("docs/00.md"))
        );

        // Case 2: code AND doc both changed -> no ContractDrift warning.
        snap.changed_files = vec![
            "crates/core/src/lib.rs".to_string(),
            "docs/00.md".to_string(),
        ];
        let report2 = validate_repo(&manifest, &snap);
        assert!(report2.ok);
        assert!(
            !report2
                .warnings
                .iter()
                .any(|w| w.kind == ViolationKind::ContractDrift)
        );

        // Case 3: only doc changed -> no ContractDrift warning.
        snap.changed_files = vec!["docs/00.md".to_string()];
        let report3 = validate_repo(&manifest, &snap);
        assert!(report3.ok);
        assert!(
            !report3
                .warnings
                .iter()
                .any(|w| w.kind == ViolationKind::ContractDrift)
        );
    }

    #[test]
    fn test_should_validate_research_spike_and_study_cards() {
        let manifest = sample_manifest();
        let mut snap = base_snapshot();

        // Incomplete spike (TBD + no GO/NO-GO) fails.
        snap.research_docs.insert(
            "docs/research/spike-bad.md".to_string(),
            "# Spike\n\n- Decision: TBD\n".to_string(),
        );
        // Valid spike passes.
        snap.research_docs.insert(
            "docs/research/spike-good.md".to_string(),
            "# Spike\n\n- Decision: GO\n".to_string(),
        );
        // Valid study passes.
        snap.research_docs.insert(
            "docs/research/study-good.md".to_string(),
            "# Study\n\n## Adopted\n- Clean core.\n\n## Avoided\n- Bloat.\n".to_string(),
        );

        let report = validate_repo(&manifest, &snap);
        assert!(!report.ok);
        let card_errs: Vec<&Violation> = report
            .errors
            .iter()
            .filter(|v| v.kind == ViolationKind::InvalidResearchCard)
            .collect();
        assert!(!card_errs.is_empty());
        assert!(
            card_errs
                .iter()
                .all(|v| v.location.as_deref() == Some("docs/research/spike-bad.md"))
        );
    }
}
