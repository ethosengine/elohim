//! Backlog items as intents with a stable head (design 2026-12-12,
//! `genesis/docs/superpowers/specs/2026-12-12-backlog-items-as-intents-design.md`).
//!
//! Every file under `genesis/data/timeline/backlog/` is an item, addressed `backlog:<slug>`, and
//! every numbered row of a row ledger is an item, addressed `backlog:<slug>/row-<N>`. The intent
//! of each is a function of that address alone, scoped to the file's head
//! `atom_cid(PinnedRef { id: "backlog:<slug>", version: 1 })`, exactly as a station's intent is a
//! function of `(habit, name)`. Rewording an item never moves its CID.
//!
//! A row is declared in one of three ways, and nothing else in a file is a row (design §2, as
//! settled by the integration pass of 2026-12-12 over the 816 files at dev):
//!
//! - a heading `## Row <N>` followed by nothing or by a title separator (` —`, ` –`, ` -`, `:`,
//!   `.`). `## Row <N>, delta …` and `## Row <N> detail …` add to row N and declare nothing;
//! - a table row whose first cell is a number, in a table whose header's first cell is `Row`;
//! - the same in a table whose header's first cell is `#`, only in a file the backlog directory
//!   declares a row ledger, in its governance package
//!   (`genesis/data/timeline/backlog/.epr-meta/timeline-backlog.ledgers.md`, [`LEDGERS_FILE`]). A
//!   `#` column numbers measurements, chain links and call sites as often as it numbers work, and
//!   an intent once minted is never withdrawn, so the directory says which files are ledgers.
//!
//! A heading that repeats a table row's number is that row's detail section, the same row. A
//! number declared twice by headings, or twice by table rows, names no row: neither occurrence
//! is derived, as the station design derives neither of two lines that declare one name, and the
//! reader reports it. `CLUSTERS.md` is the directory's map (its `.epr-meta`) and not an item.

use crate::flow::ledger_view::LocalFlowStore;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use cid::Cid;
use elohim_epr_rea::{atom_cid, AgentRef, Intent, PinnedRef, ReaVerb, ResourceSpec};

use super::{FlowError, FlowResult};

/// Where backlog files live, from the repository root.
pub const BACKLOG_DIR: &str = "genesis/data/timeline/backlog";
/// Slot 0 of a one-file item's `classified_as`.
pub const ITEM_TAG: &str = "backlog-item";
/// Slot 0 of a row's `classified_as`.
pub const ROW_TAG: &str = "backlog-row";
/// The backlog directory's declaration of which files are row ledgers, beside its manifest.
pub const LEDGERS_FILE: &str =
    "genesis/data/timeline/backlog/.epr-meta/timeline-backlog.ledgers.md";
/// The one format of [`LEDGERS_FILE`] this reader knows (`epr-ledgers-version`).
pub const LEDGERS_VERSION: &str = "1";

/// Which backlog files are row ledgers: file-name patterns, from [`LEDGERS_FILE`].
#[derive(Debug, Clone, Default)]
pub struct Ledgers {
    patterns: Vec<glob::Pattern>,
}

impl Ledgers {
    /// Patterns as written, for a declaration read from elsewhere (tests).
    pub fn of(patterns: &[&str]) -> FlowResult<Self> {
        let mut out = Vec::new();
        for p in patterns {
            out.push(glob::Pattern::new(p).map_err(|e| {
                FlowError::InvalidArguments(format!("ledger pattern `{p}` is not a glob: {e}"))
            })?);
        }
        Ok(Self { patterns: out })
    }

    /// Whether the file named `file_name` (`<slug>.md`) is declared a row ledger.
    pub fn declares(&self, file_name: &str) -> bool {
        self.patterns.iter().any(|p| p.matches(file_name))
    }

    /// Read [`LEDGERS_FILE`] under `root`. An absent file declares no ledger. A file this reader
    /// cannot read as version 1 with a non-empty `ledgers:` list of file-name globs is refused by
    /// name: reading every `#` table instead would mint rows no one declared, and they could not
    /// be taken back.
    pub fn load(root: &Path) -> FlowResult<Self> {
        let path = root.join(LEDGERS_FILE);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        };
        let refuse = |why: String| FlowError::Read {
            path: path.clone(),
            source: std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("{why}; no row is read from a `#` table until it is fixed"),
            ),
        };
        let fm = super::parse_frontmatter(&text);
        match fm
            .get("epr-ledgers-version")
            .map(|v| v.trim().trim_matches('"'))
        {
            Some(LEDGERS_VERSION) => {}
            Some(other) => {
                return Err(refuse(format!(
                    "`epr-ledgers-version: {other}` is not a format this reader knows; it knows \
                     {LEDGERS_VERSION}"
                )))
            }
            None => return Err(refuse("it has no `epr-ledgers-version`".into())),
        }
        if fm.get("ledgers").is_some() {
            return Err(refuse(
                "`ledgers:` must be a list of file-name globs, one `- <glob>` per line".into(),
            ));
        }
        let patterns = fm.list("ledgers");
        if patterns.is_empty() {
            return Err(refuse("it declares no `ledgers:` list".into()));
        }
        for p in patterns {
            if p.is_empty() || p.contains('/') || !p.ends_with(".md") {
                return Err(refuse(format!(
                    "ledger `{p}` is not a file-name glob ending in `.md` (no directory part)"
                )));
            }
        }
        let refs: Vec<&str> = patterns.iter().map(String::as_str).collect();
        Self::of(&refs).map_err(|e| refuse(e.to_string()))
    }
}
/// Files in the backlog directory that are not items: `CLUSTERS.md` is the map of the cluster
/// ledgers ("the map, never the content", the directory's `.epr-meta`).
pub const NOT_ITEMS: [&str; 1] = ["CLUSTERS.md"];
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
    let declares = after.is_empty()
        || [" —", " –", " -", "—", ":", "."]
            .iter()
            .any(|sep| after.starts_with(sep));
    if digits.is_empty() || !declares {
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

/// Find the rows of a backlog file's text. `ledger` says whether the directory declares the file a
/// row ledger ([`Ledgers`]): with it, a `#`-headed table is a ledger as a `Row`-headed one always
/// is.
pub fn rows(text: &str, ledger: bool) -> Rows {
    let lines: Vec<&str> = text.lines().collect();
    // Each declaration with whether it is a heading.
    let mut found: Vec<(Row, bool)> = Vec::new();
    // Whether the current table is a row ledger (see the module documentation).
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
            found.push((
                Row {
                    number: n,
                    line: i + 1,
                    text: line.to_string(),
                },
                true,
            ));
            continue;
        }
        let Some(c) = cells(line) else {
            ledger_table = false;
            continue;
        };
        if lines.get(i + 1).is_some_and(|next| is_separator(next)) {
            ledger_table = match c.first().copied() {
                Some("Row") => true,
                Some("#") => ledger,
                _ => false,
            };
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
            found.push((
                Row {
                    number: n,
                    line: i + 1,
                    text: line.to_string(),
                },
                false,
            ));
        }
    }
    // Per number: how many headings and how many table rows declare it.
    let mut count: BTreeMap<u32, (usize, usize)> = BTreeMap::new();
    for (r, heading) in &found {
        let entry = count.entry(r.number).or_default();
        if *heading {
            entry.0 += 1;
        } else {
            entry.1 += 1;
        }
    }
    let duplicated: Vec<u32> = count
        .iter()
        .filter(|(_, (h, t))| *h > 1 || *t > 1)
        .map(|(n, _)| *n)
        .collect();
    // One row per number, read at its first declaration in the file.
    let mut rows: Vec<Row> = Vec::new();
    for (r, _) in found {
        if !duplicated.contains(&r.number) && !rows.iter().any(|seen| seen.number == r.number) {
            rows.push(r);
        }
    }
    Rows { rows, duplicated }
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

/// Every backlog file under the root, sorted by slug, read against the directory's declared row
/// ledgers. A ledgers declaration this reader cannot read refuses the whole read.
pub fn files(root: &Path) -> FlowResult<Vec<File>> {
    let ledgers = Ledgers::load(root)?;
    let dir = root.join(BACKLOG_DIR);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("md")
            || path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| NOT_ITEMS.contains(&n))
        {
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
        let ledger = ledgers.declares(&format!("{slug}.md"));
        out.push(File {
            slug,
            path,
            declared,
            rows: rows(&text, ledger),
        });
    }
    out.sort_by(|a, b| a.slug.cmp(&b.slug));
    Ok(out)
}

/// One item as read: where it is, what its frontmatter or heading declares, and what the ledger
/// folds it to.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Reading {
    pub address: String,
    pub intent: String,
    /// The card fold over the commitments that satisfy this item (design §4).
    pub state: String,
    /// The file's `status:` or the row's heading text, shown and never folded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub declared: Option<String>,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    /// Only explicit station links and file-level habit declarations establish placement.
    pub habits: Vec<String>,
    pub stations: Vec<String>,
    /// All matching commitments, including history. The card fold alone decides state.
    pub commitments: Vec<String>,
}

/// Every backlog item under the root with its folded state.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Report {
    pub items: Vec<Reading>,
    /// Folded state -> count.
    pub by_state: BTreeMap<String, usize>,
    /// For file items: the `status:` spellings and how many files carry each.
    pub declared_files: BTreeMap<String, usize>,
    /// `<slug>: <number>` for every row number used more than once, which names no row.
    pub duplicated_rows: Vec<String>,
    /// Backlog intents in the ledger whose address this tree no longer declares (a row number now
    /// used twice, a row or file removed): listed with their state, never dropped (design §5).
    pub unaddressed: Vec<Unaddressed>,
    /// `read`, `absent` (no ledger yet: nothing is claimed, so every item is `open`), or
    /// `unreadable: <why>`, when every state reads `unread` and nothing is claimed about it.
    pub ledger: String,
}

/// A backlog intent of the ledger that no item of this tree carries.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Unaddressed {
    pub address: String,
    pub intent: String,
    pub state: String,
}

/// Folded state -> count, and file `status:` -> count, over `items`.
fn tally(items: &[Reading]) -> (BTreeMap<String, usize>, BTreeMap<String, usize>) {
    let mut by_state: BTreeMap<String, usize> = BTreeMap::new();
    let mut declared_files: BTreeMap<String, usize> = BTreeMap::new();
    for item in items {
        *by_state.entry(item.state.clone()).or_default() += 1;
        if item.line.is_none() {
            *declared_files
                .entry(item.declared.clone().unwrap_or_else(|| "(none)".into()))
                .or_default() += 1;
        }
    }
    (by_state, declared_files)
}

/// The ledger's records, without creating a ledger that is absent (a read verb writes nothing).
fn ledger_records(root: &Path) -> (Option<Vec<(Cid, elohim_epr_rea::FlowRecord)>>, String) {
    use elohim_epr_rea::FlowStore;
    if !crate::flow::plane::flows_present(root) {
        return (Some(Vec::new()), "absent".to_string());
    }
    match LocalFlowStore::open(root).and_then(|s| s.records()) {
        Ok(r) => (Some(r), "read".to_string()),
        Err(e) => (None, format!("unreadable: {e}")),
    }
}

/// Read every backlog item and fold its state from this checkout's ledger.
pub fn report(root: &Path) -> FlowResult<Report> {
    let (records, ledger) = ledger_records(root);
    let mut commitments: BTreeMap<Cid, Vec<String>> = BTreeMap::new();
    for (id, record) in records.iter().flatten() {
        if let elohim_epr_rea::FlowRecord::Commitment(c) = record {
            for intent in &c.satisfies {
                commitments.entry(*intent).or_default().push(id.to_string());
            }
        }
    }
    let mut items = Vec::new();
    let mut duplicated_rows = Vec::new();
    for file in files(root)? {
        let rel = super::rel_to_root(root, &file.path);
        for n in &file.rows.duplicated {
            duplicated_rows.push(format!("{}: {n}", file.slug));
        }
        let entries = std::iter::once((None, None, file.declared.clone())).chain(
            file.rows.rows.iter().map(|r| {
                (
                    Some(r.number),
                    Some(r.line),
                    Some(r.text.trim().to_string()),
                )
            }),
        );
        for (row, line, declared) in entries {
            let (cid, _) = intent_for(&file.slug, row)?;
            let state = match &records {
                // The index above has already identified every matching commitment.
                // Avoid scanning the entire ledger again for each unscheduled ask.
                Some(records) if !commitments.contains_key(&cid) => {
                    super::reconciliation::station_state_of(root, &[], records)
                }
                Some(records) => super::reconciliation::station_state(root, records, &cid),
                None => "unread",
            };
            items.push(Reading {
                address: format!("backlog:{}", address(&file.slug, row)),
                commitments: commitments.remove(&cid).unwrap_or_default(),
                habits: Vec::new(),
                stations: Vec::new(),
                intent: cid.to_string(),
                state: state.to_string(),
                declared,
                path: rel.clone(),
                line,
            });
        }
    }
    let mut unaddressed = Vec::new();
    if let Some(records) = &records {
        let named: std::collections::BTreeSet<&str> =
            items.iter().map(|i| i.intent.as_str()).collect();
        let mut seen = std::collections::BTreeSet::new();
        for (cid, record) in records {
            let elohim_epr_rea::FlowRecord::Intent(intent) = record else {
                continue;
            };
            let Some(address) = address_of(intent) else {
                continue;
            };
            let id = cid.to_string();
            if named.contains(id.as_str()) || !seen.insert(id.clone()) {
                continue;
            }
            unaddressed.push(Unaddressed {
                address: format!("backlog:{address}"),
                state: super::reconciliation::station_state(root, records, cid).to_string(),
                intent: id,
            });
        }
    }
    let (by_state, declared_files) = tally(&items);
    Ok(Report {
        items,
        by_state,
        declared_files,
        duplicated_rows,
        unaddressed,
        ledger,
    })
}

impl Report {
    /// Read one level of placement. A file's owner does not answer every row in a ledger.
    pub(super) fn place(&mut self, root: &Path, unplaced: bool) -> FlowResult<()> {
        let declarations = super::stations::declared(root);
        super::stations::require_complete(&declarations)?;
        if let Some(issue) = declarations
            .files
            .iter()
            .find_map(|f| f.unreadable.as_ref())
        {
            return Err(FlowError::InvalidArguments(format!(
                "incomplete backlog placement: {issue}"
            )));
        }
        let mut links: BTreeMap<&str, Vec<&super::stations::Station>> = BTreeMap::new();
        for s in &declarations.stations {
            if let Some(d) = &s.declaration {
                for link in &d.satisfies {
                    links.entry(link).or_default().push(s);
                }
            }
        }
        let habits = super::habit_census::read(root)?.unwrap_or_default();
        for item in &mut self.items {
            if item.line.is_none() {
                let fm = super::parse_frontmatter(&std::fs::read_to_string(root.join(&item.path))?);
                for key in ["serves", "habits", "habit"] {
                    for name in fm.list(key).iter().map(String::as_str).chain(fm.get(key)) {
                        if habits.iter().any(|h| h.id == name) {
                            item.habits.push(name.to_owned());
                        }
                    }
                }
            }
            for s in links.get(item.address.as_str()).into_iter().flatten() {
                item.stations.push(s.address.clone());
                item.habits.push(s.habit.clone());
            }
            item.habits.sort();
            item.habits.dedup();
        }
        if unplaced {
            self.items.retain(|item| item.habits.is_empty());
            (self.by_state, self.declared_files) = tally(&self.items);
        }
        Ok(())
    }

    /// The report narrowed to one address, every count taken over what remains (an item, or a
    /// ledger intent the tree no longer declares). `None` when neither carries the address.
    pub fn only(mut self, address: &str) -> Option<Report> {
        self.items.retain(|r| r.address == address);
        self.unaddressed.retain(|u| u.address == address);
        if self.items.is_empty() && self.unaddressed.is_empty() {
            return None;
        }
        let slug = parse_address(address).map(|(slug, _)| slug)?;
        let row = parse_address(address).and_then(|(_, row)| row);
        self.duplicated_rows
            .retain(|d| row.is_none() && d.split_once(": ").is_some_and(|(s, _)| s == slug));
        let (by_state, declared_files) = tally(&self.items);
        self.by_state = by_state;
        self.declared_files = declared_files;
        Some(self)
    }

    /// Print the summary, then every item whose fold is not `open` (or every item, with `all`),
    /// each with its declared text beside it, shown and never folded.
    pub fn render(&self, all: bool) {
        let files = self.items.iter().filter(|i| i.line.is_none()).count();
        println!(
            "epr flow backlog — {} items ({} files, {} rows); ledger {}",
            self.items.len(),
            files,
            self.items.len() - files,
            self.ledger
        );
        println!("  by folded state:");
        for (state, n) in &self.by_state {
            println!("    {state:26} {n:>5}");
        }
        println!("  files by declared status (shown, never folded):");
        for (status, n) in &self.declared_files {
            println!("    {status:26} {n:>5}");
        }
        if !self.duplicated_rows.is_empty() {
            println!(
                "  row numbers used twice, which name no row ({}): {}",
                self.duplicated_rows.len(),
                self.duplicated_rows.join(", ")
            );
        }
        if !self.unaddressed.is_empty() {
            println!(
                "  in the ledger, no longer declared by this tree ({}):",
                self.unaddressed.len()
            );
            for u in &self.unaddressed {
                println!("    {:26} {}", u.state, u.address);
            }
        }
        if self.ledger.starts_with("unreadable") && !all {
            println!(
                "  the ledger could not be read, so no state is claimed; `--all` lists every item"
            );
            return;
        }
        let shown: Vec<&Reading> = self
            .items
            .iter()
            .filter(|i| all || i.state != "open")
            .collect();
        if shown.is_empty() {
            println!("  no item has a commitment yet; `--all` lists every item");
            return;
        }
        for i in shown {
            let at = i.line.map_or(String::new(), |l| format!(":{l}"));
            println!("  {:26} {}  ({}{at})", i.state, i.address, i.path);
            if !i.habits.is_empty() {
                println!(
                    "    habits {} · stations {}",
                    i.habits.join(", "),
                    i.stations.join(", ")
                );
            }
            if let Some(declared) = &i.declared {
                println!("    declared: {}", clip(declared, 96));
            }
        }
    }
}

/// `text` cut to at most `max` characters, marked with `…` when cut.
fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max - 1).collect();
    out.push('…');
    out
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

| Row | What | State |
|---|---|---|
| 3 | three | open |
| 4 | four | open |

| Step | Count |
|---|---|
| 5 | not a row |

```
## Row 9 in a fence
```
";
        let r = rows(text, false);
        assert_eq!(
            r.rows.iter().map(|r| r.number).collect::<Vec<_>>(),
            vec![1, 2, 3, 4]
        );
        assert_eq!(r.rows[0].line, 3);
        assert!(r.duplicated.is_empty());
    }

    /// The 18 measurement samples of `self-heal-alpha-ssr-post-bundle-swap-cold-fetch-stall` and
    /// the 8 chain links of `security-html5-app-iframe-same-origin-reads-session-token`: a `#`
    /// column in a file that does not declare a ledger numbers no rows.
    #[test]
    fn a_hash_table_is_a_ledger_only_where_the_file_declares_one() {
        let text = "\
| # | time (UTC) | `wall_ms` |
|---|---|---|
| 1 | 10:00 | 812 |
| 2 | 10:01 | 790 |
";
        assert!(rows(text, false).rows.is_empty());
        assert_eq!(
            rows(text, true)
                .rows
                .iter()
                .map(|r| r.number)
                .collect::<Vec<_>>(),
            vec![1, 2]
        );
    }

    /// `arch-frontend-bundle-seams-backlog`'s row 1 (table) and `## Row 1 detail — …`, and
    /// `arch-device-recognition-backlog`'s table of 28 with `## Row 1 — …` to `## Row 22 — …`
    /// sections: a heading that repeats a table row is that row, read at the table row.
    #[test]
    fn a_heading_that_repeats_a_table_row_is_the_same_row() {
        let text = "\
| # | Item |
|---|---|
| 1 | one |
| 2 | two |
| 3 | three |

## Row 0 — a row of its own

## Row 1 detail — candidate resolutions

## Row 2 — two, in full

## Row 3, delta (2026-11-21): an addition
";
        let r = rows(text, true);
        assert!(r.duplicated.is_empty(), "{:?}", r.duplicated);
        let numbers: Vec<u32> = r.rows.iter().map(|r| r.number).collect();
        assert_eq!(numbers, vec![1, 2, 3, 0]);
        assert_eq!(r.rows[0].line, 3, "row 1 reads at its table row");
        assert_eq!(r.rows[1].text, "| 2 | two |");
    }

    /// `steward-device-arrival-open-items`' 79 addenda (`## Row 43, delta …`, `## Row 18,
    /// addition …`) and `## Row 16 pickup agenda`: they add to a row and declare none.
    #[test]
    fn an_addendum_heading_declares_no_row() {
        for line in [
            "## Row 43, delta (2026-11-21): ruled, built",
            "## Row 16 pickup agenda (brainstorm handoff)",
            "## Row 1 detail — candidate resolutions",
            "## Rows 3 and 4",
        ] {
            assert_eq!(heading_row(line), None, "{line}");
        }
        for (line, n) in [
            ("## Row 224 — lane-ready", 224),
            ("## Row 7", 7),
            ("## Row 2: second", 2),
            ("## Row 5 - five", 5),
            ("## Row 6. six", 6),
        ] {
            assert_eq!(heading_row(line), Some(n), "{line}");
        }
    }

    #[test]
    fn a_number_used_twice_names_no_row() {
        let text = "## Row 1 — a\n\n## Row 1 — b\n\n## Row 2 — c\n";
        let r = rows(text, false);
        assert_eq!(r.rows.iter().map(|r| r.number).collect::<Vec<_>>(), vec![2]);
        assert_eq!(r.duplicated, vec![1]);
        // Two ledger tables of one file numbered from 1 each (the algedonic cluster's case).
        let tables = "\
| # | Item |
|---|---|
| 1 | a |
| 2 | b |

| # | Item |
|---|---|
| 1 | c |
";
        let r = rows(tables, true);
        assert_eq!(r.rows.iter().map(|r| r.number).collect::<Vec<_>>(), vec![2]);
        assert_eq!(r.duplicated, vec![1]);
    }

    /// Rewording a row, its declared status included, leaves its number and so its intent: read
    /// through [`files`], as the projector and the reader do.
    #[test]
    fn rewording_a_row_does_not_move_its_cid() {
        let dir = tempfile::tempdir().unwrap();
        let backlog = dir.path().join(BACKLOG_DIR);
        std::fs::create_dir_all(&backlog).unwrap();
        let read = |body: &str| {
            std::fs::write(backlog.join("s.md"), body).unwrap();
            let file = files(dir.path()).unwrap().remove(0);
            let row = file.rows.rows[0].clone();
            (
                row.number,
                intent_for(&file.slug, Some(row.number)).unwrap().0,
            )
        };
        let before = read("## Row 7 — old words (OPEN)\n");
        let after = read("# moved down\n\n## Row 7 — new words, reworded (LANDED)\n");
        assert_eq!(before, after);
    }

    #[test]
    fn the_map_is_not_an_item() {
        let dir = tempfile::tempdir().unwrap();
        let backlog = dir.path().join(BACKLOG_DIR);
        std::fs::create_dir_all(&backlog).unwrap();
        std::fs::write(
            backlog.join("CLUSTERS.md"),
            "| # | x |\n|---|---|\n| 1 | y |\n",
        )
        .unwrap();
        std::fs::write(backlog.join("a.md"), "---\nstatus: backlog\n---\n").unwrap();
        let slugs: Vec<String> = files(dir.path())
            .unwrap()
            .into_iter()
            .map(|f| f.slug)
            .collect();
        assert_eq!(slugs, vec!["a".to_string()]);
    }

    fn with_ledgers(atom: Option<&str>) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(BACKLOG_DIR).join(".epr-meta")).unwrap();
        if let Some(atom) = atom {
            std::fs::write(dir.path().join(LEDGERS_FILE), atom).unwrap();
        }
        dir
    }

    #[test]
    fn the_ledger_set_is_read_from_the_directory_declaration() {
        let dir = with_ledgers(Some(
            "---\nepr-ledgers-version: 1\nledgers:\n  - \"*-backlog.md\"\n  - named.md\n---\n# why\n",
        ));
        let ledgers = Ledgers::load(dir.path()).unwrap();
        assert!(ledgers.declares("arch-x-backlog.md"));
        assert!(ledgers.declares("named.md"));
        assert!(!ledgers.declares("self-heal-samples.md"));
        // No declaration: no file is a ledger, and `Row` tables and headings still read.
        let none = Ledgers::load(with_ledgers(None).path()).unwrap();
        assert!(!none.declares("arch-x-backlog.md"));
    }

    /// An unknown format or a malformed list is refused by name, never read as "every `#` table".
    #[test]
    fn a_ledgers_declaration_this_reader_cannot_read_is_refused_by_name() {
        for (atom, says) in [
            (
                "---\nepr-ledgers-version: 2\nledgers:\n  - a.md\n---\n",
                "`epr-ledgers-version: 2` is not a format this reader knows",
            ),
            ("---\nledgers:\n  - a.md\n---\n", "no `epr-ledgers-version`"),
            (
                "---\nepr-ledgers-version: 1\nledgers: \"*-backlog.md\"\n---\n",
                "must be a list",
            ),
            (
                "---\nepr-ledgers-version: 1\n---\n",
                "declares no `ledgers:` list",
            ),
            (
                "---\nepr-ledgers-version: 1\nledgers:\n  - sub/a.md\n---\n",
                "not a file-name glob",
            ),
            (
                "---\nepr-ledgers-version: 1\nledgers:\n  - \"[.md\"\n---\n",
                "not a glob",
            ),
        ] {
            let dir = with_ledgers(Some(atom));
            let err = Ledgers::load(dir.path()).unwrap_err().to_string();
            assert!(err.contains(LEDGERS_FILE), "{err}");
            assert!(err.contains(says), "{atom}: {err}");
            assert!(files(dir.path()).is_err(), "the whole read refuses");
        }
    }
}
