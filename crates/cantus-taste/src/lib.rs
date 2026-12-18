//! SQLite-backed taste ledger (`cantus-taste`).
//!
//! Only crate permitted to depend on `rusqlite`.

use std::path::Path;

use cantus_core::{TasteEntry, TasteRule};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Errors returned by [`TasteStore`].
#[derive(Debug, Error)]
pub enum TasteError {
    /// SQLite error.
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// Filesystem IO error.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    /// Invalid input supplied by caller.
    #[error("invalid taste input: {0}")]
    InvalidInput(String),
}

/// Input payload for recording a human correction / rejection.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewTasteEntry {
    /// Scope tag (e.g. `arch`, `docs`, `cli`).
    pub scope: String,
    /// What the AI proposed or produced.
    pub ai_proposal: String,
    /// What the human lead decided instead.
    pub human_decision: String,
    /// Short rationale.
    pub reason: String,
}

/// One cluster of unpromoted corrections grouped by scope for distillation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DistillCluster {
    /// Scope tag.
    pub scope: String,
    /// Unpromoted entries in this scope.
    pub entries: Vec<TasteEntry>,
    /// Suggested next rule ID if promoted.
    pub suggested_rule_id: String,
}

/// Result of promoting one or more corrections into `.cantus/taste.md`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PromoteResult {
    /// Newly created rule written to `taste.md`.
    pub rule: TasteRule,
    /// Number of ledger entries marked as promoted.
    pub entries_marked: usize,
}

/// Persistent SQLite taste ledger (implementation completed in Phase 2).
#[derive(Debug)]
pub struct TasteStore {
    _marker: (),
}

impl TasteStore {
    /// Open or initialize the SQLite database at `db_path`.
    pub fn open(_db_path: &Path) -> Result<Self, TasteError> {
        Ok(Self { _marker: () })
    }

    /// Record a new correction tuple.
    pub fn record(&self, _entry: &NewTasteEntry) -> Result<TasteEntry, TasteError> {
        Err(TasteError::InvalidInput("not yet initialized".to_string()))
    }

    /// List entries (optionally only unpromoted ones).
    pub fn list(&self, _unpromoted_only: bool) -> Result<Vec<TasteEntry>, TasteError> {
        Ok(Vec::new())
    }

    /// Group unpromoted entries into scope clusters ready for distillation.
    pub fn distill(
        &self,
        _existing_rules: &[TasteRule],
    ) -> Result<Vec<DistillCluster>, TasteError> {
        Ok(Vec::new())
    }

    /// Atomically append a promoted rule into `taste_md_path` and mark source entries.
    pub fn promote(
        &self,
        _taste_md_path: &Path,
        _category: &str,
        _statement: &str,
        _entry_ids: &[i64],
    ) -> Result<PromoteResult, TasteError> {
        Err(TasteError::InvalidInput("not yet initialized".to_string()))
    }
}
