//! SQLite-backed taste ledger (`cantus-taste`).
//!
//! Only crate permitted to depend on `rusqlite`.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use cantus_core::{TasteEntry, TasteRule, next_rule_id, parse_taste_md, render_taste_md};
use chrono::Utc;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use thiserror::Error;

const CREATE_TASTE_ENTRIES_SQL: &str = "
PRAGMA journal_mode = WAL;
PRAGMA busy_timeout = 5000;
CREATE TABLE IF NOT EXISTS taste_entries (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    scope TEXT NOT NULL,
    ai_proposal TEXT NOT NULL,
    human_decision TEXT NOT NULL,
    reason TEXT NOT NULL,
    created_at TEXT NOT NULL,
    promoted_rule_id TEXT
);
";

static TEMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);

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

/// Persistent SQLite taste ledger.
#[derive(Debug)]
pub struct TasteStore {
    conn: Mutex<Connection>,
}

impl TasteStore {
    /// Open or initialize the SQLite database at `db_path`.
    pub fn open(db_path: &Path) -> Result<Self, TasteError> {
        if let Some(parent) = db_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }

        let conn = Connection::open(db_path)?;
        conn.execute_batch(CREATE_TASTE_ENTRIES_SQL)?;

        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    /// Record a new correction tuple.
    pub fn record(&self, entry: &NewTasteEntry) -> Result<TasteEntry, TasteError> {
        let scope = require_non_empty("scope", &entry.scope)?;
        let ai_proposal = require_non_empty("ai_proposal", &entry.ai_proposal)?;
        let human_decision = require_non_empty("human_decision", &entry.human_decision)?;
        let reason = require_non_empty("reason", &entry.reason)?;
        let created_at = Utc::now().to_rfc3339();

        let conn = self.lock_conn();
        conn.execute(
            "INSERT INTO taste_entries (scope, ai_proposal, human_decision, reason, created_at, promoted_rule_id) \
             VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
            params![scope, ai_proposal, human_decision, reason, &created_at],
        )?;
        let id = conn.last_insert_rowid();

        Ok(TasteEntry {
            id,
            scope: scope.to_string(),
            ai_proposal: ai_proposal.to_string(),
            human_decision: human_decision.to_string(),
            reason: reason.to_string(),
            created_at,
            promoted_rule_id: None,
        })
    }

    /// List entries (optionally only unpromoted ones).
    pub fn list(&self, unpromoted_only: bool) -> Result<Vec<TasteEntry>, TasteError> {
        let sql = if unpromoted_only {
            "SELECT id, scope, ai_proposal, human_decision, reason, created_at, promoted_rule_id \
             FROM taste_entries \
             WHERE promoted_rule_id IS NULL \
             ORDER BY id ASC"
        } else {
            "SELECT id, scope, ai_proposal, human_decision, reason, created_at, promoted_rule_id \
             FROM taste_entries \
             ORDER BY id ASC"
        };

        let conn = self.lock_conn();
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt.query_map([], |row| {
            Ok(TasteEntry {
                id: row.get(0)?,
                scope: row.get(1)?,
                ai_proposal: row.get(2)?,
                human_decision: row.get(3)?,
                reason: row.get(4)?,
                created_at: row.get(5)?,
                promoted_rule_id: row.get(6)?,
            })
        })?;

        let mut entries = Vec::new();
        for row in rows {
            entries.push(row?);
        }
        Ok(entries)
    }

    /// Group unpromoted entries into scope clusters ready for distillation.
    pub fn distill(&self, existing_rules: &[TasteRule]) -> Result<Vec<DistillCluster>, TasteError> {
        let unpromoted = self.list(true)?;
        if unpromoted.is_empty() {
            return Ok(Vec::new());
        }

        let mut grouped: BTreeMap<String, Vec<TasteEntry>> = BTreeMap::new();
        for entry in unpromoted {
            let normalized_scope = entry.scope.trim().to_lowercase();
            grouped.entry(normalized_scope).or_default().push(entry);
        }

        let mut clusters: Vec<(String, Vec<TasteEntry>)> = grouped.into_iter().collect();
        clusters.sort_by(|(scope_a, entries_a), (scope_b, entries_b)| {
            entries_b
                .len()
                .cmp(&entries_a.len())
                .then_with(|| scope_a.cmp(scope_b))
        });

        let first_id = next_rule_id(existing_rules);
        let start_num = first_id
            .strip_prefix("T-")
            .and_then(|num| num.parse::<u32>().ok())
            .unwrap_or(1);

        let result = clusters
            .into_iter()
            .enumerate()
            .map(|(idx, (scope, entries))| {
                let offset = u32::try_from(idx).unwrap_or(u32::MAX);
                let suggested_rule_id = format!("T-{:02}", start_num.saturating_add(offset));
                DistillCluster {
                    scope,
                    entries,
                    suggested_rule_id,
                }
            })
            .collect();

        Ok(result)
    }

    /// Atomically append a promoted rule into `taste_md_path` and mark source entries.
    pub fn promote(
        &self,
        taste_md_path: &Path,
        category: &str,
        statement: &str,
        entry_ids: &[i64],
    ) -> Result<PromoteResult, TasteError> {
        let category = require_non_empty("category", category)?;
        let statement = require_non_empty("statement", statement)?;

        let existing_content = match fs::read_to_string(taste_md_path) {
            Ok(content) => content,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(err) => return Err(TasteError::Io(err)),
        };

        let mut rules = parse_taste_md(&existing_content);
        let rule_id = next_rule_id(&rules);
        let new_rule = TasteRule {
            id: rule_id,
            category: category.to_string(),
            statement: statement.to_string(),
        };
        rules.push(new_rule.clone());

        let rendered = render_taste_md(&rules);
        atomic_write(taste_md_path, rendered.as_bytes())?;

        let mut conn = self.lock_conn();
        let tx = conn.transaction()?;
        let mut entries_marked = 0usize;
        {
            let mut stmt = tx.prepare(
                "UPDATE taste_entries \
                 SET promoted_rule_id = ?1 \
                 WHERE id = ?2 AND promoted_rule_id IS NULL",
            )?;
            for &entry_id in entry_ids {
                let updated = stmt.execute(params![&new_rule.id, entry_id])?;
                entries_marked = entries_marked.saturating_add(updated);
            }
        }
        tx.commit()?;

        Ok(PromoteResult {
            rule: new_rule,
            entries_marked,
        })
    }

    fn lock_conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn require_non_empty<'a>(field: &str, value: &'a str) -> Result<&'a str, TasteError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(TasteError::InvalidInput(format!(
            "{field} must not be empty"
        )));
    }
    Ok(trimmed)
}

fn atomic_write(target: &Path, content: &[u8]) -> Result<(), std::io::Error> {
    let parent_dir = match target.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    fs::create_dir_all(parent_dir)?;

    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("taste.md");
    let pid = std::process::id();

    let (tmp_path, mut file) = create_unique_temp_file(parent_dir, file_name, pid)?;

    let write_result = (|| -> Result<(), std::io::Error> {
        file.write_all(content)?;
        file.sync_all()?;
        Ok(())
    })();
    drop(file);

    if let Err(err) = write_result {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = fs::rename(&tmp_path, target) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    Ok(())
}

fn create_unique_temp_file(
    parent_dir: &Path,
    file_name: &str,
    pid: u32,
) -> Result<(PathBuf, fs::File), std::io::Error> {
    for _ in 0..64 {
        let seq = TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = parent_dir.join(format!(".{file_name}.tmp.{pid}.{seq}"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => return Ok((candidate, file)),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }

    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "unable to allocate unique temporary file for atomic write",
    ))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use chrono::DateTime;
    use tempfile::tempdir;

    fn sample_entry(scope: &str, proposal: &str) -> NewTasteEntry {
        NewTasteEntry {
            scope: scope.to_string(),
            ai_proposal: proposal.to_string(),
            human_decision: "keep it minimal".to_string(),
            reason: "avoid premature abstraction".to_string(),
        }
    }

    #[test]
    fn test_open_creates_nested_parent_dirs_and_enables_wal() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("nested/state/taste.db");

        let store = TasteStore::open(&db_path).unwrap();
        assert!(db_path.exists());

        let journal_mode: String = store
            .lock_conn()
            .query_row("PRAGMA journal_mode;", [], |row| row.get(0))
            .unwrap();
        assert_eq!(journal_mode.to_lowercase(), "wal");
    }

    #[test]
    fn test_record_trims_fields_sets_rfc3339_timestamp_and_persists() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("taste.db");
        let store = TasteStore::open(&db_path).unwrap();

        let recorded = store
            .record(&NewTasteEntry {
                scope: "  arch  ".to_string(),
                ai_proposal: "  add generic plugin layer  ".to_string(),
                human_decision: "  direct module call  ".to_string(),
                reason: "  only one caller exists  ".to_string(),
            })
            .unwrap();

        assert_eq!(recorded.id, 1);
        assert_eq!(recorded.scope, "arch");
        assert_eq!(recorded.ai_proposal, "add generic plugin layer");
        assert_eq!(recorded.human_decision, "direct module call");
        assert_eq!(recorded.reason, "only one caller exists");
        assert_eq!(recorded.promoted_rule_id, None);
        assert!(DateTime::parse_from_rfc3339(&recorded.created_at).is_ok());

        // Reopen database to verify persistence.
        drop(store);
        let reopened = TasteStore::open(&db_path).unwrap();
        let all = reopened.list(false).unwrap();
        assert_eq!(all, vec![recorded]);
    }

    #[test]
    fn test_record_rejects_empty_or_whitespace_fields() {
        let dir = tempdir().unwrap();
        let store = TasteStore::open(&dir.path().join("taste.db")).unwrap();

        let cases = [
            NewTasteEntry {
                scope: "   ".to_string(),
                ai_proposal: "p".to_string(),
                human_decision: "d".to_string(),
                reason: "r".to_string(),
            },
            NewTasteEntry {
                scope: "arch".to_string(),
                ai_proposal: "".to_string(),
                human_decision: "d".to_string(),
                reason: "r".to_string(),
            },
            NewTasteEntry {
                scope: "arch".to_string(),
                ai_proposal: "p".to_string(),
                human_decision: "\t\n".to_string(),
                reason: "r".to_string(),
            },
            NewTasteEntry {
                scope: "arch".to_string(),
                ai_proposal: "p".to_string(),
                human_decision: "d".to_string(),
                reason: " ".to_string(),
            },
        ];

        for invalid in cases {
            let err = store.record(&invalid).unwrap_err();
            assert!(matches!(err, TasteError::InvalidInput(_)));
        }

        assert!(store.list(false).unwrap().is_empty());
    }

    #[test]
    fn test_list_orders_by_id_asc_and_filters_unpromoted() {
        let dir = tempdir().unwrap();
        let store = TasteStore::open(&dir.path().join("taste.db")).unwrap();
        let taste_md = dir.path().join(".cantus/taste.md");

        let e1 = store.record(&sample_entry("arch", "p1")).unwrap();
        let e2 = store.record(&sample_entry("docs", "p2")).unwrap();
        let e3 = store.record(&sample_entry("cli", "p3")).unwrap();

        store
            .promote(&taste_md, "架构克制", "只为真实调用者建模。", &[e2.id])
            .unwrap();

        let all = store.list(false).unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].id, e1.id);
        assert_eq!(all[0].promoted_rule_id, None);
        assert_eq!(all[1].id, e2.id);
        assert_eq!(all[1].promoted_rule_id.as_deref(), Some("T-01"));
        assert_eq!(all[2].id, e3.id);
        assert_eq!(all[2].promoted_rule_id, None);

        let unpromoted = store.list(true).unwrap();
        assert_eq!(unpromoted.len(), 2);
        assert_eq!(unpromoted[0].id, e1.id);
        assert_eq!(unpromoted[1].id, e3.id);
    }

    #[test]
    fn test_distill_groups_normalizes_sorts_and_assigns_sequential_ids() {
        let dir = tempdir().unwrap();
        let store = TasteStore::open(&dir.path().join("taste.db")).unwrap();
        let taste_md = dir.path().join("taste.md");

        // cli: 1 entry, docs: 2 entries (mixed case), arch: 2 entries, zeta: 1 promoted entry
        let _cli = store.record(&sample_entry("cli", "c1")).unwrap();
        let d1 = store.record(&sample_entry("Docs", "d1")).unwrap();
        let d2 = store.record(&sample_entry("docs", "d2")).unwrap();
        let a1 = store.record(&sample_entry("arch", "a1")).unwrap();
        let a2 = store.record(&sample_entry("ARCH", "a2")).unwrap();
        let z1 = store.record(&sample_entry("zeta", "z1")).unwrap();

        // Mark zeta entry as promoted so it should be excluded from distill.
        store
            .promote(&taste_md, "测试", "已提升条目不进入蒸馏。", &[z1.id])
            .unwrap();

        let existing_rules = vec![
            TasteRule {
                id: "T-01".to_string(),
                category: "A".to_string(),
                statement: "s1".to_string(),
            },
            TasteRule {
                id: "T-06".to_string(),
                category: "B".to_string(),
                statement: "s6".to_string(),
            },
        ];

        let clusters = store.distill(&existing_rules).unwrap();
        assert_eq!(clusters.len(), 3);

        // Count DESC (2, 2, 1), tie-broken by scope ASC ("arch" before "docs").
        assert_eq!(clusters[0].scope, "arch");
        assert_eq!(clusters[0].suggested_rule_id, "T-07");
        assert_eq!(clusters[0].entries, vec![a1, a2]);

        assert_eq!(clusters[1].scope, "docs");
        assert_eq!(clusters[1].suggested_rule_id, "T-08");
        assert_eq!(clusters[1].entries, vec![d1, d2]);

        assert_eq!(clusters[2].scope, "cli");
        assert_eq!(clusters[2].suggested_rule_id, "T-09");
        assert_eq!(clusters[2].entries.len(), 1);
    }

    #[test]
    fn test_distill_returns_empty_when_no_unpromoted_entries() {
        let dir = tempdir().unwrap();
        let store = TasteStore::open(&dir.path().join("taste.db")).unwrap();

        let clusters = store.distill(&[]).unwrap();
        assert!(clusters.is_empty());
    }

    #[test]
    fn test_promote_validates_inputs_and_does_not_create_file_on_error() {
        let dir = tempdir().unwrap();
        let store = TasteStore::open(&dir.path().join("taste.db")).unwrap();
        let taste_md = dir.path().join(".cantus/taste.md");

        let err1 = store
            .promote(&taste_md, "  ", "valid rule", &[])
            .unwrap_err();
        assert!(matches!(err1, TasteError::InvalidInput(_)));

        let err2 = store.promote(&taste_md, "arch", "\n\t ", &[]).unwrap_err();
        assert!(matches!(err2, TasteError::InvalidInput(_)));

        assert!(!taste_md.exists());
    }

    #[test]
    fn test_promote_atomic_file_write_appends_to_existing_rules_and_leaves_no_temp_files() {
        let dir = tempdir().unwrap();
        let store = TasteStore::open(&dir.path().join("taste.db")).unwrap();
        let cantus_dir = dir.path().join(".cantus");
        let taste_md = cantus_dir.join("taste.md");

        let e1 = store.record(&sample_entry("arch", "p1")).unwrap();
        let e2 = store.record(&sample_entry("arch", "p2")).unwrap();

        let first = store
            .promote(
                &taste_md,
                "  架构克制 ",
                " 不为假想需求提前抽象。 ",
                &[e1.id, e2.id],
            )
            .unwrap();
        assert_eq!(
            first.rule,
            TasteRule {
                id: "T-01".to_string(),
                category: "架构克制".to_string(),
                statement: "不为假想需求提前抽象。".to_string(),
            }
        );
        assert_eq!(first.entries_marked, 2);

        let e3 = store.record(&sample_entry("docs", "p3")).unwrap();
        let second = store
            .promote(&taste_md, "文档准入", "只写读代码推不出的内容。", &[e3.id])
            .unwrap();
        assert_eq!(second.rule.id, "T-02");
        assert_eq!(second.entries_marked, 1);

        let content = fs::read_to_string(&taste_md).unwrap();
        let parsed = parse_taste_md(&content);
        assert_eq!(parsed, vec![first.rule, second.rule]);

        // Ensure no leftover temporary files remain in `.cantus/`.
        let files: Vec<String> = fs::read_dir(&cantus_dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(files, vec!["taste.md".to_string()]);
    }

    #[test]
    fn test_promote_double_promote_idempotency_and_duplicate_ids() {
        let dir = tempdir().unwrap();
        let store = TasteStore::open(&dir.path().join("taste.db")).unwrap();
        let taste_md = dir.path().join("taste.md");

        let e1 = store.record(&sample_entry("arch", "p1")).unwrap();
        let e2 = store.record(&sample_entry("arch", "p2")).unwrap();

        // Pass duplicate e1.id and nonexistent id 999.
        let first = store
            .promote(&taste_md, "架构克制", "规则一。", &[e1.id, e1.id, 999])
            .unwrap();
        assert_eq!(first.rule.id, "T-01");
        assert_eq!(first.entries_marked, 1);

        // Promoting e1 again alongside unpromoted e2 should only mark e2 and preserve e1's T-01.
        let second = store
            .promote(&taste_md, "架构克制", "规则二。", &[e1.id, e2.id])
            .unwrap();
        assert_eq!(second.rule.id, "T-02");
        assert_eq!(second.entries_marked, 1);

        // Re-promoting already promoted IDs marks 0 entries and does not overwrite promoted_rule_id.
        let third = store
            .promote(&taste_md, "架构克制", "规则三。", &[e1.id, e2.id])
            .unwrap();
        assert_eq!(third.rule.id, "T-03");
        assert_eq!(third.entries_marked, 0);

        let all = store.list(false).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].id, e1.id);
        assert_eq!(all[0].promoted_rule_id.as_deref(), Some("T-01"));
        assert_eq!(all[1].id, e2.id);
        assert_eq!(all[1].promoted_rule_id.as_deref(), Some("T-02"));
    }
}
