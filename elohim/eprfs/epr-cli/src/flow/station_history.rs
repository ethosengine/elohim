//! The history of every habit's stations file, and the lineage read from it (design
//! `genesis/docs/superpowers/specs/2026-12-10-station-is-a-stage-of-its-habits-process-design.md`,
//! §4 "Every version is derived" and §7).
//!
//! [`discover`] lists the stations files of the working tree, the way the habit census lists the
//! atoms beside them. [`History::read`] walks the first-parent history of HEAD over those files,
//! followed by habit id and not by path, with the station check's own log reader
//! ([`super::station_check::log_paths`]), and adds the working tree as the next revision when a
//! file differs from HEAD (§7, "An uncommitted file"). The projector stages a spec for every
//! revision that parses; the readers derive lineage from the same walk, and nothing is written
//! for it.
//!
//! Decisions where the design is silent, each fixed by a test in `tests/flow_station_switch.rs`:
//!
//! - H1. The walk runs only when the working tree holds a stations file. A tree with none reads
//!   exactly as before, and pays no history walk (measured at 3 to 5 s on dev's history). A spec
//!   of a habit whose file has left the tree is therefore not staged by a checkout that holds no
//!   stations file at all.
//! - H2. History is parsed by [`stations_file::parse`] alone: whether the atom sat beside a file
//!   in an earlier revision is the check's question (refusal 1), not the reader's.
//! - H3. In a clone cut short, a station born at the shallow boundary itself (the oldest commit
//!   held, which shows every file it holds as added) reads `unresolved`, because the revision
//!   before its birth is not held. One born at any later revision reads as usual, even when it is
//!   the first revision of its own habit's file, since the parent revision is held.
//! - H4. A name removed with no successor ever born naming it, and not retired (refused by check
//!   4, but possible in history made before the check), reads `refers to <old>, since removed`:
//!   §8's rows do not cover it. A name whose successors were born and are all retired now reads
//!   §8's `refers to <old>, since retired`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use super::habit_census::keep_named;
use super::station_check;
use super::stations_file::{self, ParseError, Rule, StationsFile, FILE_SUFFIX};

/// The label of the working tree when it is read as the next revision.
pub const UNCOMMITTED: &str = "uncommitted";

/// Every stations file in the working tree, repository-relative and sorted: git's index and its
/// untracked files, as the habit census lists atoms, or a walk where git cannot answer.
pub fn discover(root: &Path) -> Vec<String> {
    let output = crate::process::build_command(
        "git",
        &[
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
            "*.stations.md",
        ],
        root,
        &[],
    )
    .output();
    let mut out = BTreeSet::new();
    match output {
        Ok(output) if output.status.success() => {
            for raw in output.stdout.split(|b| *b == 0).filter(|s| !s.is_empty()) {
                let Ok(rel) = std::str::from_utf8(raw) else {
                    continue;
                };
                if keep_named(Path::new(rel), FILE_SUFFIX)
                    && std::fs::symlink_metadata(root.join(rel)).is_ok_and(|m| m.is_file())
                {
                    out.insert(rel.to_string());
                }
            }
        }
        _ => walk(root, root, &mut out),
    }
    out.into_iter().collect()
}

fn walk(root: &Path, dir: &Path, out: &mut BTreeSet<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path: PathBuf = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            if matches!(
                entry.file_name().to_str(),
                Some(".git" | "target" | "node_modules" | "fixtures" | "__tests__" | "worktrees")
            ) {
                continue;
            }
            walk(root, &path, out);
        } else if kind.is_file() && keep_named(&path, FILE_SUFFIX) {
            // By bytes: a path that is not UTF-8 is skipped, never decoded lossily into a name
            // another file may hold.
            if let Some(rel) = path.strip_prefix(root).ok().and_then(Path::to_str) {
                out.insert(rel.to_string());
            }
        }
    }
}

/// One habit's stations file at one revision of the timeline.
#[derive(Debug, Clone)]
pub enum FileState {
    /// No stations file for the habit in that tree.
    Absent,
    /// A file that does not parse (or two files for one habit): passed over by lineage.
    Unreadable(Vec<ParseError>),
    Parsed(StationsFile),
}

impl FileState {
    pub fn parsed(&self) -> Option<&StationsFile> {
        match self {
            Self::Parsed(file) => Some(file),
            _ => None,
        }
    }
}

/// One step of a habit's history: the timeline index, the file's path when there is one, its
/// text, and how it reads.
#[derive(Debug, Clone)]
pub struct Step {
    pub index: usize,
    pub path: Option<String>,
    pub text: Option<String>,
    pub state: FileState,
}

/// The stations files' history over HEAD's first parents, with the working tree as a last
/// revision when it differs.
#[derive(Debug, Clone, Default)]
pub struct History {
    /// Revisions that changed a stations file, oldest first, by full object ID; the last is
    /// [`UNCOMMITTED`] when the working tree differs from HEAD for some habit.
    pub timeline: Vec<String>,
    /// Each habit's steps, in timeline order.
    pub habits: BTreeMap<String, Vec<Step>>,
    /// Why earlier revisions are not all here, when the clone is cut short.
    pub cut_short: Option<String>,
    /// The timeline index of the shallow boundary commit, when the clone is cut short and that
    /// commit holds a stations file: a station born there has no held parent revision (H3).
    pub boundary: Option<usize>,
    /// Why the history could not be read at all, when it could not; the working tree is still
    /// read as the one revision known.
    pub issue: Option<String>,
}

/// A station's address in the history: `(habit, name)`.
pub type Named = (String, String);

impl History {
    /// The empty history of a tree with no stations file (H1).
    pub fn none() -> Self {
        Self::default()
    }

    /// Walk HEAD's first-parent history of the stations files, then add the working tree's files
    /// (`working`, from [`discover`]) as the next revision where they differ from HEAD.
    pub fn read(root: &Path, working: &[String]) -> Self {
        let mut history = Self::default();
        if working.is_empty() {
            return history;
        }
        match committed(root) {
            Ok((timeline, habits, cut, boundary)) => {
                history.timeline = timeline;
                history.habits = habits;
                history.cut_short = cut;
                history.boundary = boundary;
            }
            Err(issue) => history.issue = Some(issue),
        }
        history.add_working(root, working);
        history
    }

    /// Presence compares current wording only. No lineage is inferred from this snapshot.
    pub(super) fn working_only(root: &Path) -> Self {
        let mut history = Self::none();
        history.add_working(root, &discover(root));
        history
    }

    fn add_working(&mut self, root: &Path, working: &[String]) {
        let mut now: BTreeMap<String, Vec<&String>> = BTreeMap::new();
        for rel in working {
            now.entry(station_check::habit_of(rel).to_string())
                .or_default()
                .push(rel);
        }
        let mut pending: Vec<(String, Step)> = Vec::new();
        let index = self.timeline.len();
        let habits: BTreeSet<String> = now.keys().chain(self.habits.keys()).cloned().collect();
        for habit in habits {
            let paths = now.get(&habit).cloned().unwrap_or_default();
            let step = working_step(root, &habit, &paths, index);
            let differs = match self.habits.get(&habit).and_then(|steps| steps.last()) {
                None => !matches!(step.state, FileState::Absent),
                Some(last) => last.text != step.text || last.path != step.path,
            };
            if differs {
                pending.push((habit, step));
            }
        }
        if pending.is_empty() {
            return;
        }
        self.timeline.push(UNCOMMITTED.to_string());
        for (habit, step) in pending {
            self.habits.entry(habit).or_default().push(step);
        }
    }

    /// The label of a timeline index: a short object ID, or `uncommitted`.
    pub fn label(&self, index: usize) -> String {
        match self.timeline.get(index) {
            Some(sha) if sha == UNCOMMITTED => UNCOMMITTED.to_string(),
            Some(sha) => sha[..sha.len().min(12)].to_string(),
            None => "unknown".to_string(),
        }
    }

    /// Whether a timeline index is the working tree's.
    pub fn is_uncommitted(&self, index: usize) -> bool {
        self.timeline.get(index).is_some_and(|s| s == UNCOMMITTED)
    }

    /// The last step of a habit: what the working tree holds.
    pub fn current(&self, habit: &str) -> Option<&Step> {
        self.habits.get(habit).and_then(|steps| steps.last())
    }

    /// The last committed step of a habit: what HEAD holds.
    pub fn at_head(&self, habit: &str) -> Option<&Step> {
        self.habits
            .get(habit)?
            .iter()
            .rev()
            .find(|step| !self.is_uncommitted(step.index))
    }

    /// The parsed file of `habit` at the latest step at or before `index` that parsed, skipping
    /// any that do not (§7, "A revision that does not parse is passed over"). `None` when the
    /// latest step at or before `index` is a removal.
    fn parsed_at(&self, habit: &str, index: usize, strictly_before: bool) -> Option<&StationsFile> {
        let steps = self.habits.get(habit)?;
        for step in steps.iter().rev() {
            if step.index > index || (strictly_before && step.index == index) {
                continue;
            }
            match &step.state {
                FileState::Parsed(file) => return Some(file),
                FileState::Absent => return None,
                FileState::Unreadable(_) => continue,
            }
        }
        None
    }

    /// The first index at which `name` appears in `habit`'s file, live or retired.
    pub fn born(&self, habit: &str, name: &str) -> Option<usize> {
        self.habits.get(habit)?.iter().find_map(|step| {
            step.state
                .parsed()
                .filter(|file| names(file).contains(name))
                .map(|_| step.index)
        })
    }

    /// Whether some parsed revision of `habit` strictly before `index` declared `name` live.
    fn ever_live_before(&self, habit: &str, name: &str, index: usize) -> bool {
        self.habits.get(habit).is_some_and(|steps| {
            steps.iter().any(|step| {
                step.index < index
                    && step
                        .state
                        .parsed()
                        .is_some_and(|file| file.station(name).is_some())
            })
        })
    }

    /// Stations born at exactly `index`, in any habit's file, with their resolved `Was:` entries.
    fn born_at(&self, index: usize) -> Vec<(Named, Vec<Named>)> {
        let mut out = Vec::new();
        for (habit, steps) in &self.habits {
            let Some(file) = steps
                .iter()
                .find(|s| s.index == index)
                .and_then(|s| s.state.parsed())
            else {
                continue;
            };
            for station in &file.stations {
                if self.born(habit, &station.name) == Some(index) {
                    let was = station.was.iter().map(|w| resolve(habit, w)).collect();
                    out.push(((habit.clone(), station.name.clone()), was));
                }
            }
        }
        out
    }

    /// Where a station's lineage comes from (§7): each predecessor its `Was:` names at its birth
    /// revision, as `formerly` (it continues it, and its records fold in) or `descends from`, and
    /// through whatever that predecessor had itself continued.
    pub fn lineage(&self, habit: &str, name: &str) -> Vec<Link> {
        let mut out = Vec::new();
        self.lineage_into(habit, name, None, &mut out, &mut BTreeSet::new());
        out
    }

    fn lineage_into(
        &self,
        habit: &str,
        name: &str,
        via: Option<&str>,
        out: &mut Vec<Link>,
        seen: &mut BTreeSet<Named>,
    ) {
        if !seen.insert((habit.to_string(), name.to_string())) {
            return;
        }
        let Some(birth) = self.born(habit, name) else {
            return;
        };
        let Some(file) = self.parsed_at(habit, birth, false) else {
            return;
        };
        let Some(station) = file.station(name) else {
            return;
        };
        if station.was.is_empty() {
            return;
        }
        if self.boundary == Some(birth) {
            out.push(Link {
                relation: Relation::Unresolved,
                station: super::stations::address(habit, name),
                via: via.map(str::to_string),
                birth: self.label(birth),
            });
            return;
        }
        let born_here = self.born_at(birth);
        let entries: Vec<Named> = station.was.iter().map(|w| resolve(habit, w)).collect();
        for (ph, pn) in &entries {
            let address = super::stations::address(ph, pn);
            if !self.ever_live_before(ph, pn, birth) {
                out.push(Link {
                    relation: Relation::UnknownPredecessor,
                    station: address,
                    via: via.map(str::to_string),
                    birth: self.label(birth),
                });
                continue;
            }
            let live_in_parent = self
                .parsed_at(ph, birth, true)
                .is_some_and(|f| f.station(pn).is_some());
            let gone_at_r = self
                .parsed_at(ph, birth, false)
                .is_none_or(|f| !names(f).contains(pn.as_str()));
            let others_name_it = born_here.iter().any(|(other, was)| {
                other != &(habit.to_string(), name.to_string())
                    && was.contains(&(ph.clone(), pn.clone()))
            });
            let continues = entries.len() == 1 && live_in_parent && gone_at_r && !others_name_it;
            let relation = if continues {
                Relation::Formerly
            } else {
                Relation::DescendsFrom
            };
            out.push(Link {
                relation,
                station: address.clone(),
                via: via.map(str::to_string),
                birth: self.label(birth),
            });
            // Through whatever the predecessor had itself continued: folded when the whole chain
            // continues, shown as history beneath a descent otherwise.
            let mut chain = Vec::new();
            self.lineage_into(ph, pn, Some(&address), &mut chain, seen);
            for mut link in chain {
                if relation == Relation::DescendsFrom && link.relation == Relation::Formerly {
                    link.relation = Relation::DescendsFrom;
                }
                out.push(link);
            }
        }
    }

    /// Names `habit`'s file declared live in some revision and the working tree's file holds in
    /// neither list: removed in an earlier revision, each with the index that removed it.
    pub fn removed(&self, habit: &str) -> Vec<(String, usize)> {
        let Some(steps) = self.habits.get(habit) else {
            return Vec::new();
        };
        let now: BTreeSet<&str> = match self.current(habit).map(|s| &s.state) {
            Some(FileState::Parsed(file)) => names(file),
            _ => BTreeSet::new(),
        };
        let mut live_last: BTreeMap<String, usize> = BTreeMap::new();
        let mut out: BTreeMap<String, usize> = BTreeMap::new();
        for step in steps {
            match &step.state {
                FileState::Unreadable(_) => continue,
                FileState::Absent => {
                    for name in live_last.keys() {
                        out.entry(name.clone()).or_insert(step.index);
                    }
                    live_last.clear();
                }
                FileState::Parsed(file) => {
                    let live: BTreeSet<&str> =
                        file.stations.iter().map(|s| s.name.as_str()).collect();
                    for name in live_last.keys() {
                        if !live.contains(name.as_str()) {
                            out.entry(name.clone()).or_insert(step.index);
                        }
                    }
                    live_last = live.iter().map(|n| (n.to_string(), step.index)).collect();
                }
            }
        }
        out.into_iter()
            .filter(|(name, _)| !now.contains(name.as_str()))
            .collect()
    }

    /// The successors of a name removed at `index` (§8): the stations born there, in any habit's
    /// file, naming it; one later removed gives way to its own successors; a retired one is left
    /// out. `None` when nothing was born naming it at all (H4).
    pub fn successors(&self, habit: &str, name: &str, index: usize) -> Option<Vec<String>> {
        let mut seen = BTreeSet::new();
        self.successors_inner(habit, name, index, &mut seen)
    }

    fn successors_inner(
        &self,
        habit: &str,
        name: &str,
        index: usize,
        seen: &mut BTreeSet<Named>,
    ) -> Option<Vec<String>> {
        if !seen.insert((habit.to_string(), name.to_string())) {
            return Some(Vec::new());
        }
        let target = (habit.to_string(), name.to_string());
        let born: Vec<Named> = self
            .born_at(index)
            .into_iter()
            .filter(|(_, was)| was.contains(&target))
            .map(|(named, _)| named)
            .collect();
        if born.is_empty() {
            return None;
        }
        let mut out = Vec::new();
        for (sh, sn) in born {
            let current = self.current(&sh).and_then(|s| s.state.parsed());
            if current.is_some_and(|f| f.station(&sn).is_some()) {
                out.push(super::stations::address(&sh, &sn));
                continue;
            }
            if current.is_some_and(|f| f.retired.iter().any(|r| r.name == sn)) {
                continue;
            }
            if let Some((_, at)) = self.removed(&sh).into_iter().find(|(n, _)| *n == sn) {
                if let Some(next) = self.successors_inner(&sh, &sn, at, seen) {
                    out.extend(next);
                }
            }
        }
        Some(out)
    }

    /// Whether `name` appears in any revision of `habit`'s file, or in the working tree's.
    pub fn ever_named(&self, habit: &str, name: &str) -> bool {
        self.born(habit, name).is_some()
    }

    /// The indexes of revisions of `habit` that do not parse and that lineage passes over.
    pub fn passed_over(&self, habit: &str) -> Vec<String> {
        self.habits
            .get(habit)
            .map(|steps| {
                steps
                    .iter()
                    .filter(|s| matches!(s.state, FileState::Unreadable(_)))
                    .map(|s| self.label(s.index))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Every parsed revision's file, of every habit, oldest first: what the projector stages.
    pub fn parsed_files(&self) -> impl Iterator<Item = (&str, &StationsFile)> + '_ {
        self.habits.values().flat_map(move |steps| {
            steps.iter().filter_map(move |step| {
                if self.is_uncommitted(step.index) {
                    return None;
                }
                step.state
                    .parsed()
                    .map(|file| (self.timeline[step.index].as_str(), file))
            })
        })
    }
}

/// How a station relates to an earlier one (§7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Relation {
    /// It continues the predecessor: the predecessor's records are folded into its state.
    Formerly,
    /// It descends from the predecessor: the records are shown as history and not folded.
    DescendsFrom,
    /// Its `Was:` names no station an earlier revision declared live.
    UnknownPredecessor,
    /// Its birth revision is not in this checkout's history.
    Unresolved,
}

impl Relation {
    pub fn label(self) -> &'static str {
        match self {
            Self::Formerly => "formerly",
            Self::DescendsFrom => "descends from",
            Self::UnknownPredecessor => "unknown predecessor",
            Self::Unresolved => "unresolved",
        }
    }
}

/// One link of a station's lineage.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Link {
    pub relation: Relation,
    /// The predecessor's address, `<habit>/<name>`, or the station itself for `unresolved`.
    pub station: String,
    /// The station through which this one is reached, for a predecessor's own predecessors.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
    /// The revision the link was decided at: the birth of the station that names it.
    pub birth: String,
}

fn names(file: &StationsFile) -> BTreeSet<&str> {
    file.stations
        .iter()
        .map(|s| s.name.as_str())
        .chain(file.retired.iter().map(|r| r.name.as_str()))
        .collect()
}

/// A `Was:` entry as `(habit, name)`: a bare name is of `habit`.
pub fn resolve(habit: &str, entry: &str) -> Named {
    match entry.split_once('/') {
        Some((other, name)) => (other.to_string(), name.to_string()),
        None => (habit.to_string(), entry.to_string()),
    }
}

/// A habit's file in the working tree, as `load` reads it.
fn working_step(root: &Path, habit: &str, paths: &[&String], index: usize) -> Step {
    match paths {
        [] => Step {
            index,
            path: None,
            text: None,
            state: FileState::Absent,
        },
        [one] => {
            let text = std::fs::read_to_string(root.join(one.as_str())).ok();
            let state = match stations_file::load(&root.join(one.as_str())) {
                Ok(file) => FileState::Parsed(file),
                Err(errors) => FileState::Unreadable(errors),
            };
            Step {
                index,
                path: Some((*one).clone()),
                text,
                state,
            }
        }
        many => Step {
            index,
            path: Some(many[0].clone()),
            text: None,
            state: FileState::Unreadable(vec![two_files(habit, many)]),
        },
    }
}

fn two_files(habit: &str, paths: &[&String]) -> ParseError {
    ParseError {
        line: 1,
        rule: Rule::NameDuplicate,
        message: format!(
            "two stations files declare habit `{habit}`: {}",
            paths
                .iter()
                .map(|p| p.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

type Committed = (
    Vec<String>,
    BTreeMap<String, Vec<Step>>,
    Option<String>,
    Option<usize>,
);

/// HEAD's first-parent history of the stations files, by habit id.
fn committed(root: &Path) -> Result<Committed, String> {
    let head = crate::process::build_command(
        "git",
        &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"],
        root,
        &[],
    )
    .output()
    .map_err(|e| format!("git could not be run: {e}"))?;
    if !head.status.success() {
        // No commit yet: the history is empty, and every file is the working tree's.
        return Ok((Vec::new(), BTreeMap::new(), None, None));
    }
    let cut = station_check::cut_short(root).map_err(|e| e.to_string())?;
    let revisions =
        station_check::log_paths(root, "HEAD", &["*.stations.md"]).map_err(|e| e.to_string())?;
    let wanted: Vec<String> = revisions
        .iter()
        .flat_map(|r| {
            r.changes
                .iter()
                .filter(|c| c.kind != 'D' && station_check::is_stations(&c.path))
                .map(|c| c.blob.clone())
        })
        .collect();
    let mut blobs = super::habits::cat_file_batch(root, &wanted)
        .map_err(|e| e.to_string())?
        .into_iter();
    let mut tree: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut timeline = Vec::new();
    let mut habits: BTreeMap<String, Vec<Step>> = BTreeMap::new();
    for revision in &revisions {
        let mut touched = BTreeSet::new();
        for change in &revision.changes {
            if !station_check::is_stations(&change.path) {
                continue;
            }
            if change.kind == 'D' {
                tree.remove(&change.path);
            } else {
                tree.insert(change.path.clone(), blobs.next().flatten());
            }
            touched.insert(station_check::habit_of(&change.path).to_string());
        }
        if touched.is_empty() {
            continue;
        }
        let index = timeline.len();
        timeline.push(revision.sha.clone());
        for habit in touched {
            let paths: Vec<&String> = tree
                .keys()
                .filter(|p| station_check::habit_of(p) == habit)
                .collect();
            let step = match paths.as_slice() {
                [] => Step {
                    index,
                    path: None,
                    text: None,
                    state: FileState::Absent,
                },
                [one] => {
                    let text = tree.get(*one).cloned().flatten();
                    let state = match &text {
                        Some(text) => match stations_file::parse(&habit, text) {
                            Ok(file) => FileState::Parsed(file),
                            Err(errors) => FileState::Unreadable(errors),
                        },
                        None => FileState::Unreadable(vec![ParseError {
                            line: 1,
                            rule: Rule::Unreadable,
                            message: format!("{one}: blob not readable"),
                        }]),
                    };
                    Step {
                        index,
                        path: Some((*one).clone()),
                        text,
                        state,
                    }
                }
                many => Step {
                    index,
                    path: Some(many[0].clone()),
                    text: None,
                    state: FileState::Unreadable(vec![two_files(&habit, many)]),
                },
            };
            habits.entry(habit).or_default().push(step);
        }
    }
    // The boundary of a shallow clone is the oldest commit walked, with no parent held; it is a
    // revision of the timeline only when it holds a stations file.
    let boundary = cut.as_ref().and_then(|_| {
        let oldest = revisions.first().filter(|r| r.parent.is_none())?;
        (timeline.first() == Some(&oldest.sha)).then_some(0)
    });
    Ok((timeline, habits, cut, boundary))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// The fallback walk reads paths by bytes: a stations file whose name is not UTF-8 is
    /// skipped, never decoded into the name of another file (confirmation review item 7).
    #[test]
    fn the_fallback_walk_skips_a_name_that_is_not_utf8() {
        use std::os::unix::ffi::OsStrExt;
        let dir = std::env::temp_dir().join(format!("station-walk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let meta = dir.join(".epr-meta");
        std::fs::create_dir_all(&meta).unwrap();
        let invalid = std::ffi::OsStr::from_bytes(b"a\xff.stations.md");
        std::fs::write(meta.join(invalid), "x").unwrap();
        std::fs::write(meta.join("a\u{FFFD}.stations.md"), "x").unwrap();
        let mut out = BTreeSet::new();
        walk(&dir, &dir, &mut out);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            out.into_iter().collect::<Vec<_>>(),
            vec![".epr-meta/a\u{FFFD}.stations.md".to_string()]
        );
    }
}
