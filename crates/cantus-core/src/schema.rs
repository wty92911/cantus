//! Schema definitions for `cantus.toml`.

use serde::{Deserialize, Serialize};

use crate::CoreError;

/// Supported `cantus.toml` schema version.
pub const SUPPORTED_MANIFEST_VERSION: u32 = 1;

/// Default soft line budget for a single live contract document.
pub const DEFAULT_MAX_DOC_LINES: usize = 250;

/// Default soft line budget for a single non-diagram fenced code block inside a contract doc.
pub const DEFAULT_MAX_CODE_BLOCK_LINES: usize = 40;

/// Top-level `cantus.toml` truth manifest.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CantusManifest {
    /// Schema version (must equal `1`).
    pub version: u32,
    /// Project-level paths, watch roots, and doc quality thresholds.
    pub project: ProjectConfig,
    /// Declared topic vocabulary.
    #[serde(default)]
    pub topic: Vec<TopicDef>,
    /// Live contracts bound to exact files or directory prefixes.
    #[serde(default)]
    pub contract: Vec<ContractDef>,
    /// Module topology registry.
    #[serde(default)]
    pub module: Vec<ModuleDef>,
    /// Symbol-level import isolation rules.
    #[serde(default)]
    pub import_rule: Vec<ImportRuleDef>,
    /// Cross-language static source pattern prohibition rules.
    #[serde(default)]
    pub pattern_rule: Vec<PatternRuleDef>,
    /// Machine-executable verification commands.
    #[serde(default)]
    pub verifier: Vec<VerifierDef>,
}

impl CantusManifest {
    /// Parse a `cantus.toml` document from UTF-8 text.
    pub fn from_toml_str(input: &str) -> Result<Self, CoreError> {
        let manifest: Self = toml::from_str(input)?;
        if manifest.version != SUPPORTED_MANIFEST_VERSION {
            return Err(CoreError::UnsupportedVersion {
                found: manifest.version,
                supported: SUPPORTED_MANIFEST_VERSION,
            });
        }
        Ok(manifest)
    }
}

/// Project metadata and default artifact locations.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ProjectConfig {
    /// Repository or workspace name.
    pub name: String,
    /// Optional one-line project purpose shown in `cantus map` and `cantus view`.
    #[serde(default)]
    pub description: Option<String>,
    /// Relative path to the human-curated taste rules markdown file.
    #[serde(default = "default_taste_file")]
    pub taste_file: String,
    /// Relative path to the local SQLite taste ledger.
    #[serde(default = "default_taste_db")]
    pub taste_db: String,
    /// Relative path to the isolated `.vendors` directory for `cantus research`.
    #[serde(default = "default_vendors_dir")]
    pub vendors_dir: String,
    /// Directory prefixes whose source changes should be covered by at least one contract.
    #[serde(default)]
    pub watch_roots: Vec<String>,
    /// Soft max line count per live contract document before suggesting a parent/child split.
    #[serde(default = "default_max_doc_lines")]
    pub max_doc_lines: usize,
    /// Soft max line count per non-diagram fenced code block inside a live contract document.
    #[serde(default = "default_max_code_block_lines")]
    pub max_code_block_lines: usize,
}

fn default_taste_file() -> String {
    ".cantus/taste.md".to_string()
}

fn default_taste_db() -> String {
    ".cantus/taste.db".to_string()
}

fn default_vendors_dir() -> String {
    ".vendors".to_string()
}

fn default_max_doc_lines() -> usize {
    DEFAULT_MAX_DOC_LINES
}

fn default_max_code_block_lines() -> usize {
    DEFAULT_MAX_CODE_BLOCK_LINES
}

/// Single declared topic in the repository vocabulary.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TopicDef {
    /// Canonical topic identifier.
    pub id: String,
    /// Optional search aliases for agents and reviewers.
    #[serde(default)]
    pub aka: Vec<String>,
}

/// A live contract bound to exact files or `/` directory prefixes.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ContractDef {
    /// Short unique contract identifier (e.g. `CANTUS-00`).
    pub id: String,
    /// Relative path to the authoritative markdown file.
    pub path: String,
    /// Optional parent contract ID forming an acyclic contract hierarchy.
    #[serde(default)]
    pub parent: Option<String>,
    /// Optional upstream contract IDs this contract depends on.
    #[serde(default)]
    pub depends_on: Vec<String>,
    /// Canonical topics owned exclusively by this contract.
    #[serde(default)]
    pub owns: Vec<String>,
    /// Exact files or `/` directory prefixes governed by this contract.
    #[serde(default)]
    pub paths: Vec<String>,
    /// One-sentence summary injected into Hook context.
    pub summary: String,
    /// Hard invariants injected into Hook context.
    #[serde(default)]
    pub invariants: Vec<String>,
}

/// Registered module in the architecture dependency topology.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ModuleDef {
    /// Canonical module or crate name.
    pub name: String,
    /// Directory prefix (ending with `/`) owning this module's source files.
    pub path: String,
    /// Architectural role label (e.g. `domain`, `storage`, `app`).
    pub role: String,
    /// Allowed intra-workspace module dependencies.
    #[serde(default)]
    pub allow_deps: Vec<String>,
}

/// Symbol-level import boundary rule.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ImportRuleDef {
    /// Unique rule name.
    pub name: String,
    /// Package or module symbols governed by this rule.
    pub symbols: Vec<String>,
    /// Directory prefixes or exact files permitted to import `symbols` (empty means globally forbidden).
    #[serde(default)]
    pub allowed_paths: Vec<String>,
    /// Human-readable architectural rationale.
    pub reason: String,
}

/// Cross-language static source pattern prohibition rule.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PatternRuleDef {
    /// Unique rule name.
    pub name: String,
    /// Optional exact files or `/` directory prefixes to scan (empty means all scanned source files).
    #[serde(default)]
    pub paths: Vec<String>,
    /// Optional file extensions to scan, e.g. `["swift", "rs"]` (empty means all scanned source files).
    #[serde(default)]
    pub extensions: Vec<String>,
    /// Forbidden literal substrings or regex patterns (when `regex = true`).
    pub patterns: Vec<String>,
    /// Interpret `patterns` as regular expressions instead of literal substrings.
    #[serde(default)]
    pub regex: bool,
    /// Exact files or `/` directory prefixes exempted from this rule.
    #[serde(default)]
    pub allowed_paths: Vec<String>,
    /// Human-readable architectural or taste rationale.
    pub reason: String,
}

/// Normalize a file extension (stripping an optional leading `.` and lowercasing).
///
/// Returns `None` if empty or containing forbidden path/glob characters.
pub fn normalize_extension(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let without_dot = trimmed.strip_prefix('.').unwrap_or(trimmed);
    if without_dot.is_empty() {
        return None;
    }
    if !without_dot
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+'))
    {
        return None;
    }
    Some(without_dot.to_ascii_lowercase())
}

/// Executable verification command.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct VerifierDef {
    /// Unique verifier ID.
    pub id: String,
    /// Shell command executed by CI / `cadre`.
    pub cmd: String,
    /// Whether passing is mandatory.
    #[serde(default = "default_true")]
    pub required: bool,
}

fn default_true() -> bool {
    true
}
