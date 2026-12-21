//! Pure parsing, merging, and rendering for `.cantus/taste.md` and global personal taste.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

/// Origin of a taste rule (`global` personal config vs `repo` local manifest).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TasteSource {
    /// Personal global taste file (`~/.config/cantus/taste.md` or `CANTUS_GLOBAL_TASTE`).
    Global,
    /// Repository-local `.cantus/taste.md`.
    Repo,
}

impl TasteSource {
    /// Short lowercase label used in CLI output.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Global => "global",
            Self::Repo => "repo",
        }
    }
}

/// A single engineering taste rule stored in `taste.md`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TasteRule {
    /// Stable rule ID such as `T-01`.
    pub id: String,
    /// Short category label such as `职责边界优先`.
    pub category: String,
    /// One-sentence operational rule.
    pub statement: String,
    /// Optional origin (`global` or `repo`) populated when merging layered taste files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<TasteSource>,
}

/// Parse `- **T-01 [Category]**：Statement` lines from a taste markdown file.
pub fn parse_taste_md(content: &str) -> Vec<TasteRule> {
    let mut rules = Vec::new();
    for raw_line in content.lines() {
        let line = raw_line.trim();
        let Some(rest) = line.strip_prefix("- **") else {
            continue;
        };
        let Some((header, tail)) = rest.split_once("**") else {
            continue;
        };
        let statement = tail
            .trim_start()
            .strip_prefix('：')
            .or_else(|| tail.trim_start().strip_prefix(':'))
            .map(str::trim)
            .unwrap_or_default();
        if statement.is_empty() {
            continue;
        }
        let header = header.trim();
        let (id, category) = if let Some((id_part, cat_rest)) = header.split_once('[') {
            let cat = cat_rest.strip_suffix(']').unwrap_or(cat_rest).trim();
            (id_part.trim().to_string(), cat.to_string())
        } else {
            (header.to_string(), "通用".to_string())
        };
        if !id.is_empty() {
            rules.push(TasteRule {
                id,
                category,
                statement: statement.to_string(),
                source: None,
            });
        }
    }
    rules
}

/// Parse taste rules from markdown and tag every rule with its [`TasteSource`].
pub fn parse_taste_md_with_source(content: &str, source: TasteSource) -> Vec<TasteRule> {
    parse_taste_md(content)
        .into_iter()
        .map(|mut rule| {
            rule.source = Some(source);
            rule
        })
        .collect()
}

/// Merge global and repository taste rules.
///
/// Repository rules come first so they win tight Hook line/byte budgets. Any global rule whose
/// trimmed `(category, statement)` duplicates a repository rule is omitted so repo overrides global.
pub fn merge_taste_rules(global: Vec<TasteRule>, repo: Vec<TasteRule>) -> Vec<TasteRule> {
    let mut merged = Vec::with_capacity(repo.len() + global.len());
    let mut seen: HashSet<(String, String)> = HashSet::new();

    for mut rule in repo {
        rule.source = Some(TasteSource::Repo);
        let key = (
            rule.category.trim().to_string(),
            rule.statement.trim().to_string(),
        );
        if seen.insert(key) {
            merged.push(rule);
        }
    }

    for mut rule in global {
        rule.source = Some(TasteSource::Global);
        let key = (
            rule.category.trim().to_string(),
            rule.statement.trim().to_string(),
        );
        if seen.insert(key) {
            merged.push(rule);
        }
    }

    merged
}

/// Render a canonical `taste.md` document from ordered rules.
pub fn render_taste_md(rules: &[TasteRule]) -> String {
    let mut out = String::from(
        "# Taste · 工程偏好规则\n\n\
         > 本文件由 `cantus taste add` 或人工维护，供实现与独立只读评审加载。\n\
         > 每条规则保持一句话；无实证支撑或长期不触发的规则应及时退役。\n\n",
    );
    for rule in rules {
        out.push_str(&format!(
            "- **{} [{}]**：{}\n",
            rule.id, rule.category, rule.statement
        ));
    }
    out
}

/// Compute the next sequential `T-NN` identifier.
pub fn next_rule_id(rules: &[TasteRule]) -> String {
    let max_num = rules
        .iter()
        .filter_map(|r| r.id.strip_prefix("T-"))
        .filter_map(|num| num.parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    format!("T-{:02}", max_num.saturating_add(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_should_roundtrip_taste_md() {
        let sample = "# Taste\n\n- **T-01 [职责边界优先]**：不为假想需求提前抽象。\n- **T-02 [文档准入]**: 只写读代码推不出的内容。\n";
        let rules = parse_taste_md(sample);
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[0].id, "T-01");
        assert_eq!(rules[0].category, "职责边界优先");
        assert_eq!(rules[1].id, "T-02");
        assert_eq!(next_rule_id(&rules), "T-03");

        let rendered = render_taste_md(&rules);
        let reparsed = parse_taste_md(&rendered);
        assert_eq!(reparsed, rules);
    }

    #[test]
    fn test_should_merge_global_and_repo_taste_with_source_and_dedup() {
        let global = parse_taste_md_with_source(
            "- **T-01 [平实命名]**：一律使用直白工程术语。\n- **T-02 [职责边界优先]**：不为假想需求提前抽象。\n",
            TasteSource::Global,
        );
        let repo = parse_taste_md_with_source(
            "- **T-01 [职责边界优先]**：不为假想需求提前抽象。\n- **T-02 [测试门禁]**：每次改动附带自动化回归测试。\n",
            TasteSource::Repo,
        );

        let merged = merge_taste_rules(global, repo);
        assert_eq!(merged.len(), 3);
        assert_eq!(merged[0].source, Some(TasteSource::Repo));
        assert_eq!(merged[0].category, "职责边界优先");
        assert_eq!(merged[1].source, Some(TasteSource::Repo));
        assert_eq!(merged[1].category, "测试门禁");
        assert_eq!(merged[2].source, Some(TasteSource::Global));
        assert_eq!(merged[2].category, "平实命名");
    }
}
