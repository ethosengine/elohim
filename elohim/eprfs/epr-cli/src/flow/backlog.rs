//! Backlog items as intents with a stable head (design 2026-12-12,
//! `genesis/docs/superpowers/specs/2026-12-12-backlog-items-as-intents-design.md`).
//!
//! Every file under `genesis/data/timeline/backlog/` is an item, addressed `backlog:<slug>`, and
//! every numbered row of a row ledger is an item, addressed `backlog:<slug>/row-<N>`. The intent
//! of each is a function of that address alone, scoped to the file's head
//! `atom_cid(PinnedRef { id: "backlog:<slug>", version: 1 })`, exactly as a station's intent is a
//! function of `(habit, name)`. Rewording an item never moves its CID.
//!
//! A row is either a `## Row <N>` heading, or a table row whose first cell is a number in a table
//! whose header's first cell is `#` or `Row`. A number that appears twice in one file names no
//! row: neither occurrence is derived, as the station design derives neither of two lines that
//! declare one name, and the reader reports it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use cid::Cid;
use elohim_epr_rea::{atom_cid, AgentRef, Intent, PinnedRef, ReaVerb, ResourceSpec};

use super::FlowResult;

/// Where backlog files live, from the repository root.
pub const BACKLOG_DIR: &str = "genesis/data/timeline/backlog";
/// Slot 0 of a one-file item's `classified_as`.
pub const ITEM_TAG: &str = "backlog-item";
/// Slot 0 of a row's `classified_as`.
pub const ROW_TAG: &str = "backlog-row";
/// Who raises a backlog intent: the projector reading the tree, as `tool:decompose` raises a
/// station's.
pub const RAISED_BY: &str = "tool:backlog";

/// The head every intent of one backlog file is scoped to.
pub fn head(slug: &str) -> FlowResult<Cid> {
    Ok(atom_cid(&PinnedRef {
        id: format!("backlog:{slug}"),
        version: 1,
    })?)
}

/// The address of a file item or of one row.
pub fn address(slug: &str, row: Option<u32>) -> String {
    match row {
        Some(n) => format!("{slug}/row-{n}"),
        None => slug.to_string(),
    }
}

/// The intent of a backlog item: a function of its slug and row number only.
pub fn intent_for(slug: &str, row: Option<u32>) -> FlowResult<(Cid, Intent)> {
    let tag = if row.is_some() { ROW_TAG } else { ITEM_TAG };
    let intent = Intent {
        action: ReaVerb::Produce,
        resource_spec: ResourceSpec {
            classified_as: vec![tag.to_string(), address(slug, row)],
            quantity: None,
        },
        in_scope_of: head(slug)?,
        raised_by: AgentRef(RAISED_BY.to_string()),
    };
    Ok((atom_cid(&intent)?, intent))
}

/// Whether an intent is a backlog intent, and its address when it is.
pub fn address_of(intent: &Intent) -> Option<&str> {
    if intent.raised_by.0 != RAISED_BY {
        return None;
    }
    match intent.resource_spec.classified_as.as_slice() {
        [tag, address, ..] if tag == ITEM_TAG || tag == ROW_TAG => Some(address),
        _ => None,
    }
}

/// Parse `backlog:<slug>` or `backlog:<slug>/row-<N>`.
pub fn parse_address(text: &str) -> Option<(String, Option<u32>)> {
    let rest = text.trim().strip_prefix("backlog:")?;
    match rest.rsplit_once("/row-") {
        Some((slug, n)) if !slug.is_empty() => Some((slug.to_string(), Some(n.parse().ok()?))),
        Some(_) => None,
        None if !rest.is_empty() && !rest.contains('/') => Some((rest.to_string(), None)),
        None => None,
    }
}

/// One row as found in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub number: u32,
    /// 1-based line of the heading or table row.
    pub line: usize,
    /// The heading or row text, as written, for `declared:` readings.
    pub text: String,
}

/// The rows of one file: those numbered once, and the numbers used more than once.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Rows {
    pub rows: Vec<Row>,
    pub duplicated: Vec<u32>,
}

fn heading_row(line: &str) -> Option<u32> {
    let rest = line.strip_prefix("## Row ")?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let after = &rest[digits.len()..];
    if digits.is_empty() || !(after.is_empty() || after.starts_with([' ', '—', '-', ':', '.'])) {
        return None;
    }
    digits.parse().ok()
}

fn cells(line: &str) -> Option<Vec<&str>> {
    let inner = line.trim().strip_prefix('|')?;
    Some(
        inner
            .trim_end_matches('|')
            .split('|')
            .map(str::trim)
            .collect(),
    )
}

fn is_separator(line: &str) -> bool {
    cells(line).is_some_and(|c| {
        !c.is_empty()
            && c.iter()
                .all(|cell| !cell.is_empty() && cell.chars().all(|ch| matches!(ch, '-' | ':')))
    })
}

/// Find the rows of a backlog file's text.
pub fn rows(text: &str) -> Rows {
    let lines: Vec<&str> = text.lines().collect();
    let mut found: Vec<Row> = Vec::new();
    // Whether the current table is a row ledger: its header's first cell is `#` or `Row`.
    let mut ledger_table = false;
    let mut in_fence = false;
    for (i, line) in lines.iter().enumerate() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        if let Some(n) = heading_row(line) {
            found.push(Row {
                number: n,
                line: i + 1,
                text: line.to_string(),
            });
            continue;
        }
        let Some(c) = cells(line) else {
            ledger_table = false;
            continue;
        };
        if lines.get(i + 1).is_some_and(|next| is_separator(next)) {
            ledger_table = matches!(c.first().copied(), Some("#") | Some("Row"));
            continue;
        }
        if !ledger_table || is_separator(line) {
            continue;
        }
        if let Some(Ok(n)) = c
            .first()
            .filter(|f| !f.is_empty() && f.chars().all(|ch| ch.is_ascii_digit()))
            .map(|f| f.parse::<u32>())
        {
            found.push(Row {
                number: n,
                line: i + 1,
                text: line.to_string(),
            });
        }
    }
    let mut count: BTreeMap<u32, usize> = BTreeMap::new();
    for r in &found {
        *count.entry(r.number).or_default() += 1;
    }
    let duplicated: Vec<u32> = count
        .iter()
        .filter(|(_, c)| **c > 1)
        .map(|(n, _)| *n)
        .collect();
    found.retain(|r| count[&r.number] == 1);
    Rows {
        rows: found,
        duplicated,
    }
}

/// One backlog file, read.
#[derive(Debug, Clone)]
pub struct File {
    pub slug: String,
    pub path: PathBuf,
    /// The frontmatter `status:` as written, shown as `declared:` and never folded.
    pub declared: Option<String>,
    pub rows: Rows,
}

/// Every backlog file under the root, sorted by slug.
pub fn files(root: &Path) -> FlowResult<Vec<File>> {
    let dir = root.join(BACKLOG_DIR);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("md") {
            continue;
        }
        let Some(slug) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .map(str::to_string)
        else {
            continue;
        };
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let declared = super::parse_frontmatter(&text)
            .get("status")
            .map(|s| s.trim().trim_matches('"').to_string())
            .filter(|s| !s.is_empty());
        out.push(File {
            slug,
            path,
            declared,
            rows: rows(&text),
        });
    }
    out.sort_by(|a, b| a.slug.cmp(&b.slug));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The worked example of design §2, computed at dev 1db0d186: these bytes are the contract.
    #[test]
    fn row_224_has_the_pinned_cids() {
        assert_eq!(
            head("steward-device-arrival-open-items")
                .unwrap()
                .to_string(),
            "bafyreignsqfmjaw4gvthobmqiwwwyt26acbtnp46cmqcxkdkb32la57ede"
        );
        let (cid, intent) = intent_for("steward-device-arrival-open-items", Some(224)).unwrap();
        assert_eq!(
            cid.to_string(),
            "bafyreifv7slfgukl4zauquwc6ouzehqokq6bhsbwqfed7yegxxepei7tnu"
        );
        assert_eq!(
            address_of(&intent),
            Some("steward-device-arrival-open-items/row-224")
        );
    }

    #[test]
    fn a_file_item_and_a_row_differ_and_are_both_backlog() {
        let (file, fi) = intent_for("x", None).unwrap();
        let (row, ri) = intent_for("x", Some(1)).unwrap();
        assert_ne!(file, row);
        assert_eq!(fi.in_scope_of, ri.in_scope_of);
        assert_eq!(address_of(&fi), Some("x"));
        assert_eq!(address_of(&ri), Some("x/row-1"));
    }

    #[test]
    fn addresses_parse() {
        assert_eq!(parse_address("backlog:a-b"), Some(("a-b".into(), None)));
        assert_eq!(
            parse_address("backlog:a-b/row-12"),
            Some(("a-b".into(), Some(12)))
        );
        assert_eq!(parse_address("backlog:a-b/row-x"), None);
        assert_eq!(parse_address("backlog:/row-1"), None);
        assert_eq!(parse_address("habit:a"), None);
    }

    #[test]
    fn headings_and_ledger_tables_are_rows_and_other_tables_are_not() {
        let text = "\
# T

## Row 1 — first (OPEN)

text

## Row 2: second

## Rowan is not a row

| # | Item |
|---|------|
| 3 | three |
| 4 | four |

| Step | Count |
|---|---|
| 5 | not a row |

```
## Row 9 in a fence
```
";
        let r = rows(text);
        assert_eq!(
            r.rows.iter().map(|r| r.number).collect::<Vec<_>>(),
            vec![1, 2, 3, 4]
        );
        assert_eq!(r.rows[0].line, 3);
        assert!(r.duplicated.is_empty());
    }

    #[test]
    fn a_number_used_twice_names_no_row() {
        let text = "## Row 1 — a\n\n## Row 1 — b\n\n## Row 2 — c\n";
        let r = rows(text);
        assert_eq!(r.rows.iter().map(|r| r.number).collect::<Vec<_>>(), vec![2]);
        assert_eq!(r.duplicated, vec![1]);
    }

    #[test]
    fn rewording_a_row_does_not_move_its_cid() {
        let before = rows("## Row 7 — old words\n");
        let after = rows("## Row 7 — new words, reworded (LANDED)\n");
        let cid = |r: &Rows| intent_for("s", Some(r.rows[0].number)).unwrap().0;
        assert_eq!(cid(&before), cid(&after));
    }
}
