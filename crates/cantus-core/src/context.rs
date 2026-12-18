//! Bounded context compiler for `cantus context --for-path`.

use serde::{Deserialize, Serialize};

use crate::schema::CantusManifest;
use crate::taste::TasteRule;
use crate::validate::{normalize_rel_path, path_matches_pattern};

/// Hard output budget for PreToolUse Hook injection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContextBudget {
    /// Maximum rendered lines (default: 20).
    pub max_lines: usize,
    /// Maximum UTF-8 byte length (default: 1536).
    pub max_bytes: usize,
}

impl Default for ContextBudget {
    fn default() -> Self {
        Self {
            max_lines: 20,
            max_bytes: 1536,
        }
    }
}

/// Module boundary summary for the target path.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModuleContext {
    /// Module name.
    pub name: String,
    /// Architectural role.
    pub role: String,
    /// Allowed workspace dependencies.
    pub allow_deps: Vec<String>,
}

/// One matched contract ordered by path specificity.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ContractHit {
    /// Contract ID.
    pub id: String,
    /// Relative markdown doc path.
    pub path: String,
    /// Specific bound path pattern that matched.
    pub matched_pattern: String,
    /// One-sentence summary.
    pub summary: String,
    /// Hard invariants.
    pub invariants: Vec<String>,
}

/// Import restriction applicable to the target path.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ImportRuleHint {
    /// Rule name.
    pub name: String,
    /// Forbidden symbols for this path.
    pub forbidden_symbols: Vec<String>,
    /// Rationale.
    pub reason: String,
}

/// Structured context bundle returned by `cantus context --format json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ContextBundle {
    /// Normalized target file path.
    pub target_path: String,
    /// Owning module if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module: Option<ModuleContext>,
    /// Matching contracts sorted by most-specific path first.
    pub contracts: Vec<ContractHit>,
    /// Import restrictions forbidding specific symbols in this file.
    pub forbidden_imports: Vec<ImportRuleHint>,
    /// Active engineering taste rules.
    pub taste_rules: Vec<TasteRule>,
}

impl ContextBundle {
    /// True when the target path is outside all governed contracts and modules.
    pub fn is_empty(&self) -> bool {
        self.module.is_none() && self.contracts.is_empty() && self.forbidden_imports.is_empty()
    }
}

/// Compile exact governance context for `target_path`.
pub fn compile_context(
    manifest: &CantusManifest,
    taste_rules: &[TasteRule],
    target_path: &str,
) -> ContextBundle {
    let norm = normalize_rel_path(target_path);

    let module = manifest
        .module
        .iter()
        .filter(|m| path_matches_pattern(&norm, &m.path))
        .max_by_key(|m| m.path.len())
        .map(|m| ModuleContext {
            name: m.name.clone(),
            role: m.role.clone(),
            allow_deps: m.allow_deps.clone(),
        });

    let mut scored_contracts: Vec<(usize, ContractHit)> = Vec::new();
    for contract in &manifest.contract {
        let mut best_match: Option<(usize, String)> = None;
        if normalize_rel_path(&contract.path) == norm {
            best_match = Some((usize::MAX, contract.path.clone()));
        }
        for pat in &contract.paths {
            if path_matches_pattern(&norm, pat) {
                let score = if pat.ends_with('/') {
                    pat.len()
                } else {
                    usize::MAX - 1
                };
                if best_match.as_ref().is_none_or(|(s, _)| score > *s) {
                    best_match = Some((score, pat.clone()));
                }
            }
        }
        if let Some((score, matched_pattern)) = best_match {
            scored_contracts.push((
                score,
                ContractHit {
                    id: contract.id.clone(),
                    path: contract.path.clone(),
                    matched_pattern,
                    summary: contract.summary.clone(),
                    invariants: contract.invariants.clone(),
                },
            ));
        }
    }
    scored_contracts.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.id.cmp(&b.1.id)));
    let contracts: Vec<ContractHit> = scored_contracts.into_iter().map(|(_, hit)| hit).collect();

    let forbidden_imports: Vec<ImportRuleHint> = manifest
        .import_rule
        .iter()
        .filter(|rule| {
            !rule
                .allowed_paths
                .iter()
                .any(|p| path_matches_pattern(&norm, p))
        })
        .map(|rule| ImportRuleHint {
            name: rule.name.clone(),
            forbidden_symbols: rule.symbols.clone(),
            reason: rule.reason.clone(),
        })
        .collect();

    ContextBundle {
        target_path: norm,
        module,
        contracts,
        forbidden_imports,
        taste_rules: taste_rules.to_vec(),
    }
}

/// Format a [`ContextBundle`] for Hook injection under strict line & UTF-8 byte budgets.
///
/// Multi-line fields from `cantus.toml` or `taste.md` are flattened into single logical lines
/// before budget enforcement so actual output lines NEVER exceed `budget.max_lines`.
pub fn format_hook_output(bundle: &ContextBundle, budget: &ContextBudget) -> String {
    if bundle.is_empty() || budget.max_lines == 0 || budget.max_bytes == 0 {
        return String::new();
    }

    let mut lines: Vec<String> = Vec::new();
    lines.push(format!(
        "[cantus] {}",
        flatten_single_line(&bundle.target_path)
    ));

    if let Some(m) = &bundle.module {
        let deps = if m.allow_deps.is_empty() {
            "none (pure leaf)".to_string()
        } else {
            m.allow_deps.join(", ")
        };
        lines.push(format!(
            "module: {} ({}) | allow_deps: {}",
            flatten_single_line(&m.name),
            flatten_single_line(&m.role),
            flatten_single_line(&deps)
        ));
    }

    if !bundle.forbidden_imports.is_empty() {
        let forbidden: Vec<String> = bundle
            .forbidden_imports
            .iter()
            .flat_map(|r| r.forbidden_symbols.iter().cloned())
            .collect();
        lines.push(format!(
            "forbid_imports: {}",
            flatten_single_line(&forbidden.join(", "))
        ));
    }

    let mut first_contract_id: Option<&str> = None;
    for contract in &bundle.contracts {
        if first_contract_id.is_none() {
            first_contract_id = Some(&contract.id);
        }
        lines.push(format!(
            "contract {} ({}): {}",
            flatten_single_line(&contract.id),
            flatten_single_line(&contract.path),
            flatten_single_line(&contract.summary)
        ));
        for inv in &contract.invariants {
            lines.push(format!("  ! {}", flatten_single_line(inv)));
        }
    }

    if !bundle.taste_rules.is_empty() {
        lines.push("taste:".to_string());
        for rule in &bundle.taste_rules {
            lines.push(format!(
                "  - {} [{}]: {}",
                flatten_single_line(&rule.id),
                flatten_single_line(&rule.category),
                flatten_single_line(&rule.statement)
            ));
        }
    }

    let footer = first_contract_id
        .map(|id| format!("... truncated; run `cantus show {id}` for full contract"))
        .unwrap_or_else(|| "... truncated; run `cantus check` for full context".to_string());

    enforce_budget(&lines, budget, &footer)
}

fn flatten_single_line(input: &str) -> String {
    input
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn enforce_budget(lines: &[String], budget: &ContextBudget, footer: &str) -> String {
    let mut rendered: Vec<String> = Vec::new();
    let mut bytes_used = 0usize;
    let mut truncated = false;

    for (idx, line) in lines.iter().enumerate() {
        let remaining = lines.len() - idx;
        let sep = usize::from(!rendered.is_empty());
        let line_bytes = sep + line.len();
        let footer_bytes = if rendered.is_empty() {
            footer.len()
        } else {
            1 + footer.len()
        };

        let needs_reserve = remaining > 1;
        let max_lines_here = if needs_reserve {
            budget.max_lines.saturating_sub(1)
        } else {
            budget.max_lines
        };
        let max_bytes_here = if needs_reserve {
            budget.max_bytes.saturating_sub(footer_bytes)
        } else {
            budget.max_bytes
        };

        if rendered.len() >= max_lines_here || bytes_used + line_bytes > max_bytes_here {
            truncated = true;
            break;
        }
        rendered.push(line.clone());
        bytes_used += line_bytes;
    }

    if truncated {
        let sep = usize::from(!rendered.is_empty());
        if rendered.len() < budget.max_lines && bytes_used + sep + footer.len() <= budget.max_bytes
        {
            rendered.push(footer.to_string());
        }
    }

    let mut result = rendered.join("\n");
    if result.len() > budget.max_bytes {
        let mut end = budget.max_bytes;
        while end > 0 && !result.is_char_boundary(end) {
            end -= 1;
        }
        result.truncate(end);
    }
    result
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::CantusManifest;

    #[test]
    fn test_should_enforce_hook_line_and_byte_budget_even_with_multiline_fields() {
        let toml = r#"
version = 1

[project]
name = "cantus"
watch_roots = ["crates/"]

[[topic]]
id = "m0"

[[contract]]
id = "CANTUS-00"
path = "docs/00.md"
owns = ["m0"]
paths = ["crates/"]
summary = """
Line 1 of summary
Line 2 of summary
Line 3 of summary
"""
invariants = [
  "Inv 1\nSubline A\nSubline B",
  "Inv 2", "Inv 3", "Inv 4", "Inv 5", "Inv 6", "Inv 7", "Inv 8"
]

[[module]]
name = "cantus-core"
path = "crates/cantus-core/"
role = "domain"
allow_deps = []

[[import_rule]]
name = "no-sqlite"
symbols = ["rusqlite"]
allowed_paths = ["crates/cantus-taste/"]
reason = "pure core"
"#;
        let manifest = CantusManifest::from_toml_str(toml).unwrap();
        let tastes: Vec<TasteRule> = (1..=15)
            .map(|i| TasteRule {
                id: format!("T-{i:02}"),
                category: "品味".to_string(),
                statement: "保持克制，\n不要写多余抽象层。".to_string(),
            })
            .collect();

        let bundle = compile_context(&manifest, &tastes, "crates/cantus-core/src/lib.rs");
        let budget = ContextBudget::default();
        let output = format_hook_output(&bundle, &budget);

        assert!(!output.is_empty());
        assert!(output.lines().count() <= budget.max_lines);
        assert!(output.len() <= budget.max_bytes);
        assert!(output.contains("CANTUS-00"));
        assert!(output.contains("cantus-core"));
        assert!(output.contains("rusqlite"));
        assert!(output.contains("cantus show CANTUS-00"));
    }

    #[test]
    fn test_should_be_silent_on_unmapped_file() {
        let toml = r#"
version = 1
[project]
name = "demo"
"#;
        let manifest = CantusManifest::from_toml_str(toml).unwrap();
        let bundle = compile_context(&manifest, &[], "random/notes.txt");
        assert!(format_hook_output(&bundle, &ContextBudget::default()).is_empty());
    }
}
