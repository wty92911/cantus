//! Pure in-memory domain core for Cantus.
//!
//! Zero filesystem IO, zero database drivers, zero network/LLM dependencies.

pub mod context;
pub mod error;
pub mod schema;
pub mod taste;
pub mod validate;

pub use context::{
    AncestorHint, ContextBudget, ContextBundle, ContractHit, ImportRuleHint, ModuleContext,
    PatternRuleHint, compile_context, format_hook_output,
};
pub use error::CoreError;
pub use schema::{
    CantusManifest, ContractDef, DEFAULT_MAX_CODE_BLOCK_LINES, DEFAULT_MAX_DOC_LINES,
    ImportRuleDef, ModuleDef, PatternRuleDef, ProjectConfig, TopicDef, VerifierDef,
    normalize_extension,
};
pub use taste::{
    TasteEntry, TasteRule, TasteSource, merge_taste_rules, next_rule_id, parse_taste_md,
    parse_taste_md_with_source, render_taste_md,
};
pub use validate::{
    CheckReport, CheckSummary, ModuleEdge, RepoSnapshot, SourceFile, Violation, ViolationKind,
    has_forbidden_path_syntax, normalize_rel_path, path_matches_pattern, validate_repo,
};
