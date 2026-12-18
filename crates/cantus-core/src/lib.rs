//! Pure in-memory domain core for Cantus.
//!
//! Zero filesystem IO, zero database drivers, zero network/LLM dependencies.

pub mod context;
pub mod error;
pub mod schema;
pub mod taste;
pub mod validate;

pub use context::{
    ContextBudget, ContextBundle, ContractHit, ImportRuleHint, ModuleContext, compile_context,
    format_hook_output,
};
pub use error::CoreError;
pub use schema::{
    CantusManifest, ContractDef, ImportRuleDef, ModuleDef, ProjectConfig, TopicDef, VerifierDef,
};
pub use taste::{TasteEntry, TasteRule, next_rule_id, parse_taste_md, render_taste_md};
pub use validate::{
    CheckReport, CheckSummary, ModuleEdge, RepoSnapshot, SourceFile, Violation, ViolationKind,
    normalize_rel_path, path_matches_pattern, validate_repo,
};
