//! `epr flow station add` and `epr flow station adopt [--seal]` (design
//! `genesis/docs/superpowers/specs/2026-12-10-station-is-a-stage-of-its-habits-process-design.md`,
//! §7 "Verbs do the bookkeeping" and §8 "Adopting a plan's stations").
//!
//! Both verbs edit stations files in the checkout they run in, and write each file whole only
//! after the edited text parses. `adopt` is whole or nothing per habit: a habit with any refused
//! station has nothing written, and every reason is printed. `adopt --seal` writes no file: it
//! reads the committed files and records one clearing ruling per standing claim the adoption
//! left stale, in the ledger of the checkout `--root` names.
//!
//! Decisions where the design is silent, each fixed by a test in `tests/flow_station_switch.rs`:
//!
//! - V1. The words `adopt` compares also set aside where `**` sits on the declaring line: a plan
//!   writes `**A — title**`, and the file's grammar can only write `**A** — title`, so the two
//!   could never be "the same words" otherwise. The title is copied with the closing `**` dropped.
//! - V2. `--seal` clears a claim only when the words it was sealed against are the words the
//!   adoption moved: its sealed digest is the digest of the plan line's span in the parent of the
//!   commit that last changed the stations file. A claim that was already stale before adoption
//!   is listed and left stale.
//! - V3. `add` and `adopt` raise a file's `version` by one per run, and a file they create is at
//!   version 1, whatever else the run declares.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use cid::Cid;
use elohim_epr_rea::{FlowRecord, FlowStore, SidecarFlowStore};
use serde::Serialize;

use super::gaps;
use super::station_files::LineClass;
use super::stations::{self, Declared, Station};
use super::stations_file::{self, FILE_SUFFIX, RETIRED_HEADING};
use super::{FlowError, FlowResult};

/// The reason every clearing ruling `--seal` records carries (§8).
pub const SEAL_REASON: &str = "adopted: declaration moved, words unchanged";

fn refuse(message: impl Into<String>) -> FlowError {
    FlowError::InvalidArguments(message.into())
}

// ---------------------------------------------------------------------------
// writing a stations file
// ---------------------------------------------------------------------------

/// One station as a verb writes it.
#[derive(Debug, Clone, Default)]
pub struct NewStation {
    pub name: String,
    pub title: String,
    pub requires: Vec<String>,
    pub after: Vec<String>,
    pub checks: Vec<String>,
    /// The `Verify:` paragraph's lines, as written in the plan.
    pub verify: Vec<String>,
}

impl NewStation {
    fn block(&self) -> String {
        let mut line = format!("- **{}** — {}", self.name, self.title.trim());
        for cap in &self.requires {
            line.push_str(&format!(" @requires:{cap}"));
        }
        let mut out = vec![line];
        for (keyword, entries) in [("After:", &self.after), ("Checks:", &self.checks)] {
            if !entries.is_empty() {
                out.push(String::new());
                out.push(format!("  {keyword} {}", entries.join(", ")));
            }
        }
        if !self.verify.is_empty() {
            out.push(String::new());
            out.extend(self.verify.iter().map(|l| format!("  {}", l.trim_start())));
        }
        out.join("\n") + "\n"
    }
}

/// The text of a new stations file at version 1 holding `stations`.
fn new_file(habit: &str, stations: &[NewStation]) -> String {
    let body: Vec<String> = stations.iter().map(NewStation::block).collect();
    format!(
        "---\nepr-stations-version: {}\nhabit: {habit}\nversion: 1\n---\n\n{}",
        stations_file::FORMAT_VERSION,
        body.join("\n")
    )
}

/// `text` with `stations` added before `## Retired` (or at the end) and `version` raised by one.
fn extended_file(text: &str, version: u32, stations: &[NewStation]) -> FlowResult<String> {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let mut fence = 0;
    let mut raised = false;
    for line in lines.iter_mut() {
        if line == "---" {
            fence += 1;
            if fence == 2 {
                break;
            }
            continue;
        }
        if fence == 1 && line.starts_with("version:") {
            *line = format!("version: {}", version + 1);
            raised = true;
        }
    }
    if !raised {
        return Err(refuse(
            "the stations file's `version:` line could not be found",
        ));
    }
    let at = lines
        .iter()
        .position(|l| l == RETIRED_HEADING)
        .unwrap_or(lines.len());
    let mut insert: Vec<String> = Vec::new();
    if at > 0 && !lines[at - 1].trim().is_empty() {
        insert.push(String::new());
    }
    for station in stations {
        insert.extend(station.block().lines().map(str::to_string));
        insert.push(String::new());
    }
    if at == lines.len() {
        insert.pop();
    }
    lines.splice(at..at, insert);
    Ok(lines.join("\n") + "\n")
}

/// The habit's atom path and the stations file path beside it.
fn paths_of(root: &Path, habit: &str) -> FlowResult<(String, String)> {
    let atom = super::registers::read_habits(root)?
        .into_iter()
        .find(|h| h.id == habit)
        .and_then(|h| h.source)
        .ok_or_else(|| refuse(format!("habit `{habit}` has no atom in this tree")))?;
    let file = super::station_check::sibling(&atom, &format!("{habit}{FILE_SUFFIX}"));
    Ok((atom, file))
}

/// Parse `text` as `habit`'s file, so nothing that does not parse is ever written.
fn checked(habit: &str, rel: &str, text: &str) -> FlowResult<()> {
    stations_file::parse(habit, text)
        .map(|_| ())
        .map_err(|errors| {
            refuse(format!(
                "the edited {rel} would not parse, so nothing was written: {}",
                errors
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("; ")
            ))
        })
}

fn write(root: &Path, rel: &str, text: &str) -> FlowResult<()> {
    let path = root.join(rel);
    std::fs::write(&path, text).map_err(FlowError::Io)
}

// ---------------------------------------------------------------------------
// add
// ---------------------------------------------------------------------------

/// What `epr flow station add` did.
#[derive(Debug, Serialize)]
pub struct AddOutcome {
    pub address: String,
    pub file: String,
    pub created: bool,
    pub version: u32,
}

/// `epr flow station add <habit>/<name> --title <t> …`: declare one station in its habit's file,
/// creating the file at version 1, else raising its version by one.
pub fn add(root: &Path, address: &str, station: NewStation) -> FlowResult<AddOutcome> {
    let Some((habit, name)) = address.split_once('/') else {
        return Err(refuse(format!("`{address}` is not <habit>/<name>")));
    };
    if !stations_file::is_station_name(name) {
        return Err(refuse(format!("`{name}` is not a station name")));
    }
    if station.title.trim().is_empty() {
        return Err(refuse("a station needs a --title"));
    }
    let station = NewStation {
        name: name.to_string(),
        ..station
    };
    let (_, rel) = paths_of(root, habit)?;
    let existing = match std::fs::read_to_string(root.join(&rel)) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(source) => {
            return Err(FlowError::Read {
                path: root.join(&rel),
                source,
            })
        }
    };
    let (text, created, version) = match existing {
        None => (new_file(habit, std::slice::from_ref(&station)), true, 1),
        Some(text) => {
            let file = stations_file::parse(habit, &text).map_err(|errors| {
                refuse(format!(
                    "{rel} does not parse, so nothing is added to it: {}",
                    errors
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join("; ")
                ))
            })?;
            if file.station(name).is_some() || file.retired.iter().any(|r| r.name == name) {
                return Err(refuse(format!(
                    "{rel} already declares `{name}`; a name is never reused"
                )));
            }
            (
                extended_file(&text, file.version, std::slice::from_ref(&station))?,
                false,
                file.version + 1,
            )
        }
    };
    checked(habit, &rel, &text)?;
    write(root, &rel, &text)?;
    Ok(AddOutcome {
        address: address.to_string(),
        file: rel,
        created,
        version,
    })
}

// ---------------------------------------------------------------------------
// adopt
// ---------------------------------------------------------------------------

/// One habit's part of an adoption.
#[derive(Debug, Serialize)]
pub struct AdoptedHabit {
    pub habit: String,
    pub file: String,
    /// Written: the file was created or extended.
    pub written: bool,
    pub created: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<u32>,
    /// Stations declared by this run.
    pub declared: Vec<String>,
    /// Names the file already declared with the same words, left as they were.
    pub left: Vec<String>,
    /// Every reason the habit was refused; nothing was written for it then.
    pub refused: Vec<String>,
}

/// What `epr flow station adopt <plan>` did.
#[derive(Debug, Serialize)]
pub struct AdoptOutcome {
    pub plan: String,
    pub habits: Vec<AdoptedHabit>,
    /// Plans whose `Verify:` paragraphs moved into a stations file.
    pub plans_edited: Vec<String>,
}

impl AdoptOutcome {
    pub fn refused(&self) -> bool {
        self.habits.iter().any(|h| !h.refused.is_empty())
    }

    pub fn render(&self) -> String {
        let mut out = String::new();
        for h in &self.habits {
            if !h.refused.is_empty() {
                out.push_str(&format!("refused {} — nothing written for it:\n", h.habit));
                for why in &h.refused {
                    out.push_str(&format!("  {why}\n"));
                }
                continue;
            }
            out.push_str(&format!(
                "{} {} (version {}): declared {}; left as declared {}\n",
                if h.created {
                    "created"
                } else if h.written {
                    "extended"
                } else {
                    "unchanged"
                },
                h.file,
                h.version.map_or("?".into(), |v| v.to_string()),
                list(&h.declared),
                list(&h.left)
            ));
        }
        for plan in &self.plans_edited {
            out.push_str(&format!("moved Verify: paragraphs out of {plan}\n"));
        }
        if !self.refused() {
            out.push_str(&format!(
                "commit the files, then run `epr flow station adopt {} --seal --session <id>` \
                 to clear the claims this left stale\n",
                self.plan
            ));
        }
        out
    }
}

fn list(names: &[String]) -> String {
    if names.is_empty() {
        "none".into()
    } else {
        names.join(", ")
    }
}

/// One plan line to adopt.
#[derive(Debug, Clone)]
struct Source {
    path: String,
    /// 1-based.
    line: usize,
    name: String,
    span: String,
    own_tags: Vec<String>,
    plan_tags: Vec<String>,
    held: bool,
}

/// Words compared under §8: the `(serves …)` suffix, each line's leading whitespace, the tags
/// taken from the plan's frontmatter and (V1) the placement of `**` set aside; empty lines are
/// not words.
pub fn adopt_words(span: &str, set_aside: &[String]) -> String {
    let mut out = Vec::new();
    for (i, line) in span.lines().enumerate() {
        let mut line = line.trim_start().to_string();
        if i == 0 {
            line = gaps::without_serves(&line);
            for cap in set_aside {
                line = line.replace(&format!(" @requires:{cap}"), "");
            }
        }
        let line = line.replace("**", "");
        let line = line.trim_end();
        if !line.is_empty() {
            out.push(line.to_string());
        }
    }
    out.join("\n")
}

/// The plan's text with each moved `Verify:` paragraph removed.
fn without_verify(text: &str, stations: &[usize]) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut drop: BTreeSet<usize> = BTreeSet::new();
    for &line in stations {
        if let Some((start, end)) = gaps::verify_paragraph(&lines, line - 1) {
            drop.extend(start..end);
            if start > 0 && lines[start - 1].trim().is_empty() {
                drop.insert(start - 1);
            }
        }
    }
    let kept: Vec<&str> = lines
        .iter()
        .enumerate()
        .filter(|(i, _)| !drop.contains(i))
        .map(|(_, l)| *l)
        .collect();
    let mut out = kept.join("\n");
    if text.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// What a plan line moves into the file.
fn new_station(root: &Path, source: &Source) -> NewStation {
    let text = std::fs::read_to_string(root.join(&source.path)).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    let raw = lines.get(source.line - 1).copied().unwrap_or_default();
    let body = gaps::without_serves(gaps::after_box_of(raw));
    let body = super::env_scope::strip_requires_tags(&body);
    let (token, rest) = body.split_once(" — ").unwrap_or(("", body.as_str()));
    let mut title = rest.trim().to_string();
    // V1: `**A — title**` closes its emphasis after the title; the file's grammar cannot.
    if token.trim_start().starts_with("**") && !token.trim_end().ends_with("**") {
        if let Some(stripped) = title.strip_suffix("**") {
            title = stripped.trim_end().to_string();
        }
    }
    let verify = gaps::verify_paragraph(&lines, source.line - 1)
        .map(|(start, end)| lines[start..end].iter().map(|l| l.to_string()).collect())
        .unwrap_or_default();
    NewStation {
        name: source.name.clone(),
        title,
        requires: if source.own_tags.is_empty() {
            source.plan_tags.clone()
        } else {
            source.own_tags.clone()
        },
        verify,
        ..NewStation::default()
    }
}

fn plan_tags(root: &Path, rel: &str) -> Vec<String> {
    std::fs::read_to_string(root.join(rel))
        .map(|text| super::placement::requires_env_of(&super::parse_frontmatter(&text)))
        .unwrap_or_default()
}

fn held(rel: &str) -> bool {
    super::scope::ZONES
        .iter()
        .any(|(_, held)| rel.starts_with(&format!("{held}/")))
}

/// `epr flow station adopt <plan>` in the checkout `root` (§8): per habit the plan names, whole
/// or nothing.
pub fn adopt(root: &Path, plan: &str) -> FlowResult<AdoptOutcome> {
    if !root.join(plan).is_file() {
        return Err(refuse(format!("{plan} is not a file in this checkout")));
    }
    let declared = stations::declared(root);
    stations::require_complete(&declared)?;
    let mut habits: BTreeSet<String> = declared
        .stations
        .iter()
        .filter(|s| s.path == plan && s.declaration.is_none())
        .map(|s| s.habit.clone())
        .collect();
    habits.extend(
        declared
            .lines
            .iter()
            .filter(|l| l.path == plan)
            .map(|l| l.habit.clone()),
    );
    habits.extend(
        declared
            .collisions
            .iter()
            .filter(|c| c.at.iter().any(|at| at.starts_with(&format!("{plan}:"))))
            .filter_map(|c| c.address.split_once('/').map(|(h, _)| h.to_string())),
    );
    let mut out = AdoptOutcome {
        plan: plan.to_string(),
        habits: Vec::new(),
        plans_edited: Vec::new(),
    };
    let mut plan_edits: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut writes: Vec<(String, String)> = Vec::new();
    for habit in habits {
        let (row, edits) = adopt_habit(root, plan, &habit, &declared)?;
        if row.refused.is_empty() {
            if let Some(text) = edits.file_text {
                writes.push((row.file.clone(), text));
            }
            for (path, line) in edits.moved {
                plan_edits.entry(path).or_default().push(line);
            }
        }
        out.habits.push(row);
    }
    for (rel, text) in &writes {
        write(root, rel, text)?;
    }
    for (path, lines) in plan_edits {
        let text = std::fs::read_to_string(root.join(&path)).map_err(|source| FlowError::Read {
            path: root.join(&path),
            source,
        })?;
        let edited = without_verify(&text, &lines);
        if edited != text {
            write(root, &path, &edited)?;
            out.plans_edited.push(path);
        }
    }
    Ok(out)
}

struct HabitEdits {
    file_text: Option<String>,
    moved: Vec<(String, usize)>,
}

fn adopt_habit(
    root: &Path,
    plan: &str,
    habit: &str,
    declared: &Declared,
) -> FlowResult<(AdoptedHabit, HabitEdits)> {
    let (_, rel) = paths_of(root, habit)?;
    let mut row = AdoptedHabit {
        habit: habit.to_string(),
        file: rel.clone(),
        written: false,
        created: false,
        version: None,
        declared: Vec::new(),
        left: Vec::new(),
        refused: Vec::new(),
    };
    let mut edits = HabitEdits {
        file_text: None,
        moved: Vec::new(),
    };
    for collision in declared
        .collisions
        .iter()
        .filter(|c| c.address.starts_with(&format!("{habit}/")))
    {
        row.refused.push(format!(
            "two plan lines declare `{}` ({}); change one of them in the plans first",
            collision.address,
            collision.at.join(", ")
        ));
    }
    let file = declared.files.iter().find(|f| f.habit == habit);
    let mut sources: Vec<Source> = Vec::new();
    let mut existing: Option<(String, u32)> = None;
    match file {
        None => {
            // Every station any plan in the tree declares for the habit (refusal 10).
            for s in declared
                .stations
                .iter()
                .filter(|s| s.habit == habit && s.declaration.is_none())
            {
                sources.push(source_of(
                    root,
                    s.path.clone(),
                    s.line,
                    &s.name,
                    &s.span,
                    &s.requires_env,
                ));
            }
        }
        Some(file) => {
            if let Some(why) = &file.unreadable {
                row.refused.push(format!("{} {why}", file.path));
            }
            let Some(parsed) = &file.file else {
                return Ok((row, edits));
            };
            let text = std::fs::read_to_string(root.join(&file.path)).map_err(|source| {
                FlowError::Read {
                    path: root.join(&file.path),
                    source,
                }
            })?;
            existing = Some((text, parsed.version));
            let mut proposed: BTreeMap<&str, Vec<&super::station_files::PlanLine>> =
                BTreeMap::new();
            for line in declared
                .lines
                .iter()
                .filter(|l| l.path == plan && l.habit == habit)
            {
                match line.class {
                    LineClass::Proposal => proposed.entry(&line.name).or_default().push(line),
                    LineClass::Reference => {
                        let source = source_of(
                            root,
                            line.path.clone(),
                            line.line,
                            &line.name,
                            &line.span,
                            &line.requires_env,
                        );
                        let declared_station = parsed.station(&line.name);
                        let theirs = declared_station.map(|d| d.span.clone()).unwrap_or_default();
                        let set_aside = added_tags(&source);
                        if adopt_words(&source.span, &[]) != adopt_words(&theirs, &set_aside) {
                            row.refused.push(format!(
                                "{} already declares `{}` with different words than {}:{}",
                                file.path, line.name, line.path, line.line
                            ));
                        } else if !row.left.contains(&line.name) {
                            row.left.push(line.name.clone());
                        }
                    }
                    _ => {}
                }
            }
            for (name, lines) in proposed {
                if lines.len() > 1 {
                    row.refused.push(format!(
                        "two plan lines declare `{habit}/{name}` ({}); change one of them first",
                        lines
                            .iter()
                            .map(|l| format!("{}:{}", l.path, l.line))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                    continue;
                }
                let l = lines[0];
                sources.push(source_of(
                    root,
                    l.path.clone(),
                    l.line,
                    &l.name,
                    &l.span,
                    &l.requires_env,
                ));
            }
        }
    }
    for source in &sources {
        if source.held && source.own_tags.is_empty() && source.plan_tags.is_empty() {
            row.refused.push(format!(
                "`{habit}/{}` comes from {}, a held plan, and resolves no requirement; declared \
                 as it stands it would come onto the plate",
                source.name, source.path
            ));
        }
    }
    if !row.refused.is_empty() {
        return Ok((row, edits));
    }
    let new: Vec<NewStation> = sources.iter().map(|s| new_station(root, s)).collect();
    // §8's comparison, for each station this run writes: the words in the file must be the plan's.
    for (source, station) in sources.iter().zip(&new) {
        let block = station.block();
        let theirs = block.strip_prefix("- ").unwrap_or(&block);
        if adopt_words(&source.span, &[]) != adopt_words(theirs, &added_tags(source)) {
            row.refused.push(format!(
                "`{habit}/{}` at {}:{} cannot be written in the file's grammar with the same \
                 words",
                source.name, source.path, source.line
            ));
        }
    }
    if !row.refused.is_empty() || new.is_empty() {
        row.version = existing.as_ref().map(|(_, v)| *v);
        return Ok((row, edits));
    }
    let text = match &existing {
        None => {
            row.created = true;
            row.version = Some(1);
            new_file(habit, &new)
        }
        Some((text, version)) => {
            row.version = Some(version + 1);
            extended_file(text, *version, &new)?
        }
    };
    if let Err(error) = checked(habit, &rel, &text) {
        row.refused.push(error.to_string());
        row.created = false;
        return Ok((row, edits));
    }
    row.written = true;
    row.declared = new.iter().map(|s| s.name.clone()).collect();
    edits.file_text = Some(text);
    edits.moved = sources.iter().map(|s| (s.path.clone(), s.line)).collect();
    Ok((row, edits))
}

fn source_of(
    root: &Path,
    path: String,
    line: usize,
    name: &str,
    span: &str,
    own_tags: &[String],
) -> Source {
    Source {
        plan_tags: plan_tags(root, &path),
        held: held(&path),
        path,
        line,
        name: name.to_string(),
        span: span.to_string(),
        own_tags: own_tags.to_vec(),
    }
}

/// The tags `adopt` writes that the plan line did not carry: its plan's, for a line with none.
fn added_tags(source: &Source) -> Vec<String> {
    if source.own_tags.is_empty() {
        source.plan_tags.clone()
    } else {
        Vec::new()
    }
}

// ---------------------------------------------------------------------------
// adopt --seal
// ---------------------------------------------------------------------------

/// One commitment `--seal` read.
#[derive(Debug, Serialize)]
pub struct SealRow {
    pub station: String,
    pub commitment: String,
    /// `cleared`, `accepted` (left for another session), `already fresh`, or why it stays stale.
    pub reading: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// What `epr flow station adopt <plan> --seal` did.
#[derive(Debug, Serialize)]
pub struct SealOutcome {
    pub plan: String,
    pub rows: Vec<SealRow>,
}

impl SealOutcome {
    pub fn render(&self) -> String {
        let mut out = String::new();
        for row in &self.rows {
            out.push_str(&format!(
                "{} {} — {}{}\n",
                row.station,
                row.commitment,
                row.reading,
                row.note
                    .as_deref()
                    .map(|n| format!(" (note {n})"))
                    .unwrap_or_default()
            ));
        }
        if self.rows.is_empty() {
            out.push_str("no claim on an adopted station reads stale\n");
        }
        out
    }
}

/// `--seal` (§8): in the checkout `checkout`, read each station the plan refers to from the
/// committed file, and record a clearing ruling under `session` in `ledger_root`'s ledger for each
/// standing claim the adoption alone left stale.
pub fn seal(
    checkout: &Path,
    ledger_root: &Path,
    plan: &str,
    session: &str,
) -> FlowResult<SealOutcome> {
    let declared = stations::declared(checkout);
    stations::require_complete(&declared)?;
    let refs: Vec<&Station> = declared
        .lines
        .iter()
        .filter(|l| l.path == plan && l.class == LineClass::Reference)
        .filter_map(|l| declared.find(&l.address))
        .collect();
    for station in &refs {
        if let Some(d) = &station.declaration {
            if d.revision == super::station_history::UNCOMMITTED || d.uncommitted {
                return Err(refuse(format!(
                    "{} differs from HEAD; commit it before --seal, which reads the committed \
                     declaration",
                    station.path
                )));
            }
        }
    }
    let records = SidecarFlowStore::open(ledger_root)?.records()?;
    let mut out = SealOutcome {
        plan: plan.to_string(),
        rows: Vec::new(),
    };
    let mut seen = BTreeSet::new();
    for station in refs {
        if !seen.insert(station.address.clone()) {
            continue;
        }
        let Ok(intent) = station.intent.parse::<Cid>() else {
            continue;
        };
        let moved = moved_digest(checkout, station);
        for (cid, record) in &records {
            let FlowRecord::Commitment(c) = record else {
                continue;
            };
            if !c.satisfies.contains(&intent) {
                continue;
            }
            let Some(sealed) =
                stations::slot(&c.resource_spec.classified_as, stations::WORDING_SLOT)
            else {
                continue;
            };
            if !super::reconciliation::commitment_stale(&records, station, cid, c) {
                continue;
            }
            let mut row = SealRow {
                station: station.address.clone(),
                commitment: cid.to_string(),
                reading: String::new(),
                note: None,
            };
            let state = super::reconciliation::commitment_state_of(ledger_root, &records, cid, c);
            if state == "accepted" {
                row.reading = "accepted; nothing written — a session other than the adopting one \
                               clears it"
                    .into();
            } else if moved.as_deref() != Some(sealed) {
                row.reading = format!(
                    "left stale: sealed {sealed}, which is not the words the adoption moved{}",
                    moved
                        .as_deref()
                        .map(|m| format!(" ({m})"))
                        .unwrap_or_else(|| " (those could not be read)".into())
                );
            } else {
                let outcome = super::note::note_with_options(
                    ledger_root,
                    &cid.to_string(),
                    "ruling",
                    SEAL_REASON,
                    None,
                    None,
                    &super::note::NoteActor {
                        as_ref: None,
                        session: Some(session.to_string()),
                    },
                    &super::acceptance::AcceptanceOptions {
                        wording: Some(station.wording.clone()),
                        ..Default::default()
                    },
                )?;
                row.reading = "cleared".into();
                row.note = Some(outcome.record_cid);
            }
            out.rows.push(row);
        }
    }
    Ok(out)
}

/// The digest of the plan line's span as it stood before the adoption (V2): read in the parent
/// of the commit that last changed the station's stations file.
fn moved_digest(checkout: &Path, station: &Station) -> Option<String> {
    let commit = git(checkout, &["log", "-1", "--format=%H", "--", &station.path])?;
    let commit = commit.trim();
    let reference = station.declaration.as_ref()?.references.first()?.clone();
    let (path, _) = reference.rsplit_once(':')?;
    let text = git(checkout, &["show", &format!("{commit}^:{path}")])?;
    let fm = super::parse_frontmatter(&text);
    gaps::stations(&text, &fm)
        .stations
        .into_iter()
        .find(|l| l.habit == station.habit && l.name == station.name)
        .map(|l| l.wording)
}

fn git(root: &Path, args: &[&str]) -> Option<String> {
    let output = crate::process::build_command("git", args, root, &[])
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The checkout a verb edits: the repository holding the current directory, else `fallback`.
pub fn checkout_here(fallback: &Path) -> PathBuf {
    std::env::current_dir()
        .ok()
        .and_then(|cwd| {
            git(&cwd, &["rev-parse", "--show-toplevel"]).map(|top| PathBuf::from(top.trim()))
        })
        .unwrap_or_else(|| fallback.to_path_buf())
}
