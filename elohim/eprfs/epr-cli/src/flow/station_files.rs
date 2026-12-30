//! The switch (design
//! `genesis/docs/superpowers/specs/2026-12-10-station-is-a-stage-of-its-habits-process-design.md`,
//! §8, §9 and §15 item 3): for a habit that has a stations file, the file declares its stations,
//! and each named plan line of that habit is read by the first row of §8's table that fits.
//!
//! This module is half of the one lookup, [`super::stations::declared`], and nothing reads a
//! stations file or classifies a plan line apart from it: [`read_files`] reads each habit's file
//! in the tree being read (whether or not it parses), [`classify`] reads the named plan lines of
//! the habits that have one, and [`stations_of`] turns each live station of a file that parses
//! into the same [`Station`] the first slice's readers already take, with what the file adds in
//! [`FileStation`]. A habit with no stations file never reaches this module, and reads exactly as
//! the first slice built it.
//!
//! Decisions where the design is silent, each fixed by a test in `tests/flow_station_switch.rs`:
//!
//! - S1. `differs from the declaration` compares titles as a plan line's title is read (the
//!   `(serves …)` suffix, markup, trailing tags and runs of whitespace set aside), and compares
//!   tags only when the plan line carries tags of its own (§8).
//! - S2. A station the working tree declares and HEAD's file does not reads `uncommitted` and is
//!   not claimable; a station HEAD declares in a file that differs from HEAD is claimable by no
//!   one either (§5 refuses the claim), and reads the revision as `uncommitted`.
//! - S3. A named plan line whose habit's file does not parse reads `unreadable declaration`, with
//!   the file's first error and the count of the rest.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::Serialize;

use super::gaps;
use super::station_history::{History, Link};
use super::stations::{address, intent_for, Station};
use super::stations_file::{self, ParseError, StationsFile};

/// A habit's stations file in the tree being read.
#[derive(Debug, Clone, Serialize)]
pub struct DeclaringFile {
    pub habit: String,
    /// The file's repository-relative path.
    pub path: String,
    /// The habit's atom beside it.
    pub atom: String,
    /// Which revision the declaration was read from: the short ID of the last commit that
    /// changed the file, or `uncommitted` when the working tree differs from HEAD (§5).
    pub revision: String,
    /// Whether the file differs from HEAD: nothing of the habit is claimable then (§8).
    pub uncommitted: bool,
    /// `unreadable declaration: …` when the file does not parse: it then declares nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unreadable: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<u32>,
    /// `habit:<id>@<version>`, the pin a claim made now records (§5).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spec: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spec_cid: Option<String>,
    /// The file's frontmatter `requires_env:`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub requires_env: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub retired: Vec<RetiredReading>,
    /// Names an earlier revision declared live that the file now holds in neither list.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<RemovedReading>,
    /// Revisions of the file that do not parse, which lineage passes over (§7).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub passed_over: Vec<String>,
    /// Why earlier revisions are not all read: a history cut short, or one git could not give.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub history: Option<String>,
    #[serde(skip)]
    pub file: Option<StationsFile>,
    /// The file as HEAD holds it, when it parses there.
    #[serde(skip)]
    pub committed: Option<StationsFile>,
}

/// A retired station of a file (§7, "Retiring").
#[derive(Debug, Clone, Serialize)]
pub struct RetiredReading {
    pub name: String,
    pub address: String,
    pub intent: String,
    pub line: usize,
    pub reason: String,
}

/// A name removed in an earlier revision (§8's row for it).
#[derive(Debug, Clone, Serialize)]
pub struct RemovedReading {
    pub name: String,
    pub address: String,
    pub intent: String,
    /// The revision that removed it.
    pub removed_in: String,
    /// `refers to <old>, now <successors>`, `… since retired` or `… since removed`.
    pub reading: String,
}

/// What a stations file says of one of its live stations, beyond the first slice's fields.
#[derive(Debug, Clone, Serialize)]
pub struct FileStation {
    /// Stable backlog intent addresses this station promises to answer.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub satisfies: Vec<String>,
    /// Verification paragraph for the sprint evidence view.
    #[serde(skip)]
    pub verify: Option<String>,
    pub atom: String,
    /// The revision the declaration was read from, or `uncommitted`.
    pub revision: String,
    /// The station is in the working tree's file and not live in HEAD's: not claimable (§7).
    pub uncommitted: bool,
    /// `habit:<id>@<version>` of the file as read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spec: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spec_cid: Option<String>,
    /// The file's `requires_env:`, which the station inherits when it has no tags of its own.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub file_requires_env: Vec<String>,
    /// Its `Checks:`, each with the command that runs it (§6).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<CheckReading>,
    /// `checked by reading only`: a `Verify:` and no `Checks:` (§6).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked: Option<&'static str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub after: Vec<String>,
    /// Its lineage (§7): `formerly`, `descends from`, `unknown predecessor`, `unresolved`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lineage: Vec<Link>,
    /// The plan lines that refer to it, `path:line`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub references: Vec<String>,
    /// Every committed revision of the habit's file that parses: its spec CID and version, the
    /// set a claim's `spec:` pin is read against (§5).
    #[serde(skip)]
    pub known_specs: Vec<(String, u32)>,
}

/// One `Checks:` id as a reader prints it.
#[derive(Debug, Clone, Serialize)]
pub struct CheckReading {
    pub id: String,
    /// The command that runs it: `just test mesh <feature>` or `just gate <project>`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// `unknown check` when no scenario carries the tag, or no manifest names the project.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reading: Option<&'static str>,
}

/// The reading of `checks` with no machine check (§6).
pub const CHECKED_BY_READING: &str = "checked by reading only";
/// The reading of a check that names nothing in the tree (§9).
pub const UNKNOWN_CHECK: &str = "unknown check";

/// The class of a named plan line whose habit has a stations file (§8's rows 4 to 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum LineClass {
    /// A reference to a live station.
    Reference,
    /// A name in no revision of the file: proposed, not declared.
    Proposal,
    /// The habit's file does not parse.
    Unreadable,
    /// A retired station.
    RefersRetired,
    /// A name removed in an earlier revision.
    RefersRemoved,
}

/// One named plan line of a habit that has a stations file.
#[derive(Debug, Clone, Serialize)]
pub struct PlanLine {
    pub path: String,
    pub line: usize,
    pub habit: String,
    pub name: String,
    pub address: String,
    pub class: LineClass,
    /// What a reader prints: `reference`, `proposal`, `unreadable declaration: …`, `refers to a
    /// retired station`, `refers to <old>, now <successors>` …
    pub reading: String,
    /// The box as typed. Display and the tick guard only.
    pub ticked: bool,
    /// `differs from the declaration`, on a reference whose title or own tags differ (§8).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub differs: Option<String>,
    /// For a proposal: the command that declares it (§8).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(skip)]
    pub title: String,
    #[serde(skip)]
    pub requires_env: Vec<String>,
    /// The first slice's wording span of the line, which `adopt` compares (§8).
    #[serde(skip)]
    pub span: String,
}

impl PlanLine {
    /// Whether the line's station is counted at its declaration rather than on this line: a
    /// reference, or a line naming a retired or removed station (§8).
    pub fn counted_at_declaration(&self) -> bool {
        matches!(
            self.class,
            LineClass::Reference | LineClass::RefersRetired | LineClass::RefersRemoved
        )
    }
}

/// The reading `differs from the declaration`.
pub const DIFFERS: &str = "differs from the declaration";

/// Each habit's stations file in the working tree, read with its history.
pub fn read_files(history: &History) -> Vec<DeclaringFile> {
    let mut out = Vec::new();
    for habit in history.habits.keys() {
        let Some(step) = history.current(habit) else {
            continue;
        };
        let Some(path) = step.path.clone() else {
            continue; // the habit has no file now
        };
        let uncommitted = history.is_uncommitted(step.index);
        let committed = history
            .at_head(habit)
            .and_then(|s| s.state.parsed().cloned());
        let history_note = history.issue.clone().or_else(|| history.cut_short.clone());
        let mut file = DeclaringFile {
            habit: habit.clone(),
            atom: super::station_check::sibling(&path, &format!("{habit}.habit.md")),
            path,
            revision: history.label(step.index),
            uncommitted,
            unreadable: None,
            version: None,
            spec: None,
            spec_cid: None,
            requires_env: Vec::new(),
            retired: Vec::new(),
            removed: Vec::new(),
            passed_over: history.passed_over(habit),
            history: history_note,
            file: None,
            committed,
        };
        match &step.state {
            super::station_history::FileState::Parsed(parsed) => {
                file.version = Some(parsed.version);
                file.spec = Some(pin(habit, parsed.version));
                file.spec_cid = stations_file::spec_cid(parsed).ok().map(|c| c.to_string());
                file.requires_env = parsed.requires_env.clone();
                file.retired = parsed
                    .retired
                    .iter()
                    .map(|r| RetiredReading {
                        name: r.name.clone(),
                        address: address(habit, &r.name),
                        intent: intent_of(habit, &r.name),
                        line: r.line,
                        reason: r.reason.clone(),
                    })
                    .collect();
                file.removed = history
                    .removed(habit)
                    .into_iter()
                    .map(|(name, at)| RemovedReading {
                        address: address(habit, &name),
                        intent: intent_of(habit, &name),
                        removed_in: history.label(at),
                        reading: removed_reading(history, habit, &name, at),
                        name,
                    })
                    .collect();
                file.file = Some(parsed.clone());
            }
            super::station_history::FileState::Unreadable(errors) => {
                file.unreadable = Some(unreadable(errors));
            }
            super::station_history::FileState::Absent => continue,
        }
        out.push(file);
    }
    out
}

/// `habit:<id>@<version>`.
pub fn pin(habit: &str, version: u32) -> String {
    format!("{}@{version}", stations_file::spec_id(habit))
}

fn intent_of(habit: &str, name: &str) -> String {
    intent_for(habit, name)
        .map(|(cid, _)| cid.to_string())
        .unwrap_or_default()
}

/// `unreadable declaration: <first error>` and how many more (S3).
fn unreadable(errors: &[ParseError]) -> String {
    match errors {
        [] => "unreadable declaration".into(),
        [one] => format!("unreadable declaration: {one}"),
        [first, rest @ ..] => format!(
            "unreadable declaration: {first} (and {} more error(s))",
            rest.len()
        ),
    }
}

/// §8's reading of a name removed at `at`, marked `uncommitted` when the working tree removed it.
fn removed_reading(history: &History, habit: &str, name: &str, at: usize) -> String {
    let old = address(habit, name);
    let reading = match history.successors(habit, name, at) {
        Some(now) if !now.is_empty() => format!("refers to {old}, now {}", now.join(", ")),
        Some(_) => format!("refers to {old}, since retired"),
        None => format!("refers to {old}, since removed"),
    };
    if history.is_uncommitted(at) {
        format!("{reading} (uncommitted)")
    } else {
        reading
    }
}

/// Read each named plan line of a habit that has a stations file by §8's table (rows 4 to 8;
/// rows 1 to 3 are the first slice's and are read before a line reaches here).
pub fn classify(
    files: &[DeclaringFile],
    history: &History,
    named: Vec<(String, gaps::StationLine)>,
) -> Vec<PlanLine> {
    let by_habit: BTreeMap<&str, &DeclaringFile> =
        files.iter().map(|f| (f.habit.as_str(), f)).collect();
    let mut out = Vec::new();
    for (path, line) in named {
        let Some(file) = by_habit.get(line.habit.as_str()) else {
            continue;
        };
        let addr = address(&line.habit, &line.name);
        let mut row = PlanLine {
            path,
            line: line.line,
            habit: line.habit.clone(),
            name: line.name.clone(),
            address: addr.clone(),
            class: LineClass::Proposal,
            reading: "proposal".into(),
            ticked: line.ticked,
            differs: None,
            command: None,
            title: line.title.clone(),
            requires_env: line.requires_env.clone(),
            span: line.span.clone(),
        };
        if let Some(why) = &file.unreadable {
            row.class = LineClass::Unreadable;
            row.reading = why.clone();
        } else if let Some(parsed) = &file.file {
            if let Some(declared) = parsed.station(&line.name) {
                row.class = LineClass::Reference;
                row.reading = "reference".into();
                row.differs = differs(&line, declared);
            } else if parsed.retired.iter().any(|r| r.name == line.name) {
                row.class = LineClass::RefersRetired;
                row.reading = "refers to a retired station".into();
            } else if let Some(removed) = file.removed.iter().find(|r| r.name == line.name) {
                row.class = LineClass::RefersRemoved;
                row.reading = removed.reading.clone();
            } else if history.ever_named(&line.habit, &line.name) {
                // Named in an earlier revision under `## Retired` and since gone: refusal 8 keeps
                // that out of dev, so the reading is the retired one.
                row.class = LineClass::RefersRetired;
                row.reading = "refers to a retired station".into();
            } else {
                row.command = Some(add_command(&line, &file.habit));
            }
        }
        out.push(row);
    }
    out
}

/// The command that declares a proposal in its habit's stations file (§8).
fn add_command(line: &gaps::StationLine, habit: &str) -> String {
    let mut command = format!(
        "epr flow station add {} --title {}",
        address(habit, &line.name),
        shell_quote(&line.title)
    );
    for cap in &line.requires_env {
        command.push_str(&format!(" --requires {cap}"));
    }
    command
}

fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// `differs from the declaration` (§8, S1).
fn differs(line: &gaps::StationLine, declared: &stations_file::DeclaredStation) -> Option<String> {
    let mut what = Vec::new();
    // The same canonical byte comparison `adopt` makes (§8): the title of the plan line's
    // rewriting against the declared title, both without trailing tags and whitespace.
    let first = line.span.split('\n').next().unwrap_or_default();
    if super::station_verbs::canonical_title(first.trim_start()) != declared.title {
        what.push("title");
    }
    if !line.requires_env.is_empty() {
        let own: BTreeSet<&String> = line.requires_env.iter().collect();
        let theirs: BTreeSet<&String> = declared.requires_env.iter().collect();
        if own != theirs {
            what.push("@requires: tags");
        }
    }
    (!what.is_empty()).then(|| format!("{DIFFERS} ({})", what.join(" and ")))
}

/// Each live station of each file that parses, as a [`Station`].
pub fn stations_of(
    root: Option<&Path>,
    files: &[DeclaringFile],
    history: &History,
    lines: &[PlanLine],
) -> Vec<Station> {
    let mut checks = root.map(CheckIndex::new);
    let mut out = Vec::new();
    for file in files {
        let Some(parsed) = &file.file else {
            continue;
        };
        // Every station in this file shares the same revision history.
        let specs = known_specs(history, &file.habit);
        for declared in &parsed.stations {
            let Ok((intent, _)) = intent_for(&file.habit, &declared.name) else {
                continue;
            };
            let addr = address(&file.habit, &declared.name);
            let in_head = file
                .committed
                .as_ref()
                .is_some_and(|c| c.station(&declared.name).is_some());
            let extra = FileStation {
                satisfies: declared.satisfies.clone(),
                verify: declared.verify.clone(),
                atom: file.atom.clone(),
                revision: file.revision.clone(),
                uncommitted: !in_head,
                spec: file.spec.clone(),
                spec_cid: file.spec_cid.clone(),
                file_requires_env: file.requires_env.clone(),
                checks: declared
                    .checks
                    .iter()
                    .map(|id| {
                        // A captured view has no checkout in which to resolve a live command.
                        checks.as_mut().map_or_else(
                            || CheckReading {
                                id: id.to_owned(),
                                command: None,
                                reading: Some("check command not captured"),
                            },
                            |index| index.read(id),
                        )
                    })
                    .collect(),
                checked: (declared.checks.is_empty() && declared.verify.is_some())
                    .then_some(CHECKED_BY_READING),
                after: declared.after.clone(),
                lineage: history.lineage(&file.habit, &declared.name),
                references: lines
                    .iter()
                    .filter(|l| l.class == LineClass::Reference && l.address == addr)
                    .map(|l| format!("{}:{}", l.path, l.line))
                    .collect(),
                known_specs: specs.clone(),
            };
            out.push(Station {
                habit: file.habit.clone(),
                name: declared.name.clone(),
                address: addr,
                path: file.path.clone(),
                line: declared.line,
                ticked: false,
                title: declared.title.clone(),
                requires_env: declared.requires_env.clone(),
                wording: declared.wording(),
                intent: intent.to_string(),
                span: declared.span.clone(),
                declaration: Some(Box::new(extra)),
            });
        }
    }
    out
}

/// Check ids resolved against the tree, read once per lookup and only when a station has one.
struct CheckIndex<'a> {
    root: &'a Path,
    stories: Option<BTreeMap<String, BTreeSet<String>>>,
    gates: Option<BTreeSet<String>>,
}

impl<'a> CheckIndex<'a> {
    fn new(root: &'a Path) -> Self {
        Self {
            root,
            stories: None,
            gates: None,
        }
    }

    fn read(&mut self, id: &str) -> CheckReading {
        let root = self.root;
        let command = if let Some(tag) = id.strip_prefix("concern:") {
            self.stories
                .get_or_insert_with(|| super::walk::story_concerns(root))
                .get(tag)
                .and_then(|features| features.iter().next())
                .map(|feature| format!("just test mesh {feature}"))
        } else if let Some(project) = id.strip_prefix("gate:") {
            self.gates
                .get_or_insert_with(|| super::registers::gate_project_names(root))
                .contains(project)
                .then(|| format!("just gate {project}"))
        } else {
            None
        };
        CheckReading {
            id: id.to_string(),
            reading: command.is_none().then_some(UNKNOWN_CHECK),
            command,
        }
    }
}

/// The spec CID and version of every committed revision of `habit`'s file that parses.
fn known_specs(history: &History, habit: &str) -> Vec<(String, u32)> {
    history
        .habits
        .get(habit)
        .into_iter()
        .flatten()
        .filter(|step| !history.is_uncommitted(step.index))
        .filter_map(|step| step.state.parsed())
        .filter_map(|file| {
            stations_file::spec_cid(file)
                .ok()
                .map(|cid| (cid.to_string(), file.version))
        })
        .collect()
}

/// The slot a claim on a file-declared station pins its spec in (§5).
pub const SPEC_SLOT: &str = "spec:";
/// A claim made before the station's file existed, or by an older build.
pub const UNPINNED: &str = "unpinned";
/// A pin no committed revision of the habit's file derives.
pub const OUTSIDE: &str = "declared outside this tree's history";

/// How a claim's `spec:` pin reads now (§5): `habit:<id>@<n>` when it is the version read here,
/// `claimed against @<n>` when an earlier revision derives it, [`OUTSIDE`] when none does, and
/// [`UNPINNED`] when the claim carries none. Information only: nothing is refused on it.
pub fn pin_reading(station: &Station, slots: &[String]) -> String {
    let Some(pin) = super::stations::slot(slots, SPEC_SLOT) else {
        return UNPINNED.into();
    };
    let Some(declaration) = &station.declaration else {
        return UNPINNED.into();
    };
    if declaration.spec_cid.as_deref() == Some(pin) {
        return declaration.spec.clone().unwrap_or_else(|| pin.to_string());
    }
    match declaration.known_specs.iter().find(|(cid, _)| cid == pin) {
        Some((_, version)) => format!("claimed against @{version}"),
        None => OUTSIDE.into(),
    }
}
