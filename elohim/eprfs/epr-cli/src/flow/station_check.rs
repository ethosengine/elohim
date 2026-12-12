//! `epr flow station check <base>..<tip>`: the ten refusals of §5 of the design
//! `genesis/docs/superpowers/specs/2026-12-10-station-is-a-stage-of-its-habits-process-design.md`.
//!
//! The verb reads each first-parent revision in the range that changes a stations file, or that
//! removes or moves a habit's atom (a file left without its atom does not load; with rename
//! detection off a move is a delete and an add, so the delete is what is read), and refuses a
//! revision on any of the ten refusals. A revision may be refused under several numbers, and each
//! is reported. Refusals 2, 5 and 7 speak of any earlier revision, so the
//! walk starts at the repository's first commit and carries each habit's history up to the range;
//! the other refusals compare a revision with its first parent. Files are followed by habit id,
//! the `<id>` of `<id>.stations.md`, and not by path, so a file that moves with its atom is the
//! same file.
//!
//! Every file is read through landing 1's [`stations_file::load_from`], over blobs read from the
//! object store with `git log` and `git cat-file --batch` (through `crate::process`); nothing is
//! checked out. Refusal 10 reads the parent's plan declarations with
//! [`stations::declared_captured`](super::stations::declared_captured) over the parent tree's
//! blobs.
//!
//! Decisions where §5 is silent, each fixed by a test in `tests/flow_station_check.rs`:
//!
//! - D1. A revision whose file for a habit does not parse is passed over by the history: the
//!   next revision is compared with the last revision of that habit's file that parsed.
//! - D2. Two stations files for one habit id in one tree are refused under refusal 1: which one
//!   declares the habit cannot be told.
//! - D3. A habit's atom is found by its file name, `<id>.habit.md`, as `load` finds it.
//! - D4. A name that was retired counts as "had and then retired" for refusal 5 even if it was
//!   never live (a file born with it under `## Retired`).
//! - D5. A range that changes no stations file and removes or moves no habit atom passes without
//!   reading the rest of the history, so a checkout cut short is refused only when there is something
//!   to judge.
//! - D6. A parent tree whose recipe registry cannot be read refuses the first revision at which a
//!   stations file loads under refusal 10, naming why: the plan declarations it would compare are
//!   unknown. A parent tree with no registry declares no plan station.
//! - D7. Refusals 2 and 3 are reported at the frontmatter's `version:` line.
//! - D8. A stations file that leaves a tree holding no atom of its habit is judged as the habit's
//!   removal, by 4 and not 8 (§5, "Removing a habit"), whether the atom left in the same revision
//!   or in an earlier one (whose file was then refused under 1).
//!
//! D1 is split as §5 splits it: refusals 3, 4, 6 and 8 compare with the last declaration that
//! loaded, and refusal 10 judges the first revision at which the file loads (a file created
//! unable to load is judged at its repair, against the plans of the repair's parent tree), while
//! 9 reads whether a file or atom is there in the actual trees.
//!
//! Paths are read NUL-delimited (`-z`), records are framed by token shape and never by a byte a
//! path may hold, and blobs are read by object ID, so a path holding a tab, a newline or any
//! other byte is read as it is. Git's output is read as bytes and never decoded lossily where
//! identity is compared, and a revision is chosen for reading by the bytes of its paths. One
//! blanket rule covers a path that is not UTF-8 (the coordinator's ruling on the review's third
//! confirmation, 2026-12-11; §5 at 718acb53f5): a revision the check reads refuses under
//! refusal 1 when any path it changes (any path, of any status, both sides of a move) is not UTF-8,
//! and when refusal 10 reads the parent tree's plans, every path under a plan root that is not
//! UTF-8 refuses it under 1, matched on its bytes. Each such path is named in an escaped form
//! (`\xfe`) so that two such paths never print alike (the coordinator's ruling on the review's
//! confirmation, 2026-12-11).

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fmt;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use serde::Serialize;

use super::habit_census::keep_named;
use super::registry::Registry;
use super::stations::{declared_captured, station_patterns};
use super::stations_file::{self, ParseError, Rule, StationsFile, FILE_SUFFIX};
use super::{FlowError, FlowResult};

/// The exit code of a check that refused something (2 is an argument or read error).
pub const EXIT_REFUSED: u8 = 3;

const HABIT_SUFFIX: &str = ".habit.md";
/// Refusal 1's line for a path the check must read that is not UTF-8.
const NOT_UTF8: &str = "the path is not UTF-8, so the check cannot know which habit it belongs to";

/// The parent tree's plan reading for refusal 10: the plan-declared stations of each habit, and
/// the escaped paths of plans the check would read that are not UTF-8 (each refused under 1).
type PlanReading = Result<(BTreeMap<String, BTreeSet<String>>, Vec<String>), String>;
const RECIPES: &str = ".claude/epr-meta/recipes.yaml";
const PATHSPECS: [&str; 4] = [
    ":(glob)**/.epr-meta/*.stations.md",
    ":(glob).epr-meta/*.stations.md",
    ":(glob)**/.epr-meta/*.habit.md",
    ":(glob).epr-meta/*.habit.md",
];

/// One refusal: the revision, the file, the line where there is one, the refusal's number in §5,
/// what holds and what to do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Refusal {
    pub revision: String,
    pub path: String,
    pub line: Option<usize>,
    pub refusal: u8,
    pub message: String,
    pub cure: String,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", short(&self.revision), self.path)?;
        if let Some(line) = self.line {
            write!(f, ":{line}")?;
        }
        write!(
            f,
            ": refusal {}: {} — {}",
            self.refusal, self.message, self.cure
        )
    }
}

/// What the check found for a range.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Report {
    pub range: String,
    /// The first-parent revisions of the range it judged, oldest first.
    pub judged: Vec<String>,
    pub refusals: Vec<Refusal>,
    /// Why the history is cut short, when it is: refusals 2, 5 and 7 cannot be judged.
    pub cut_short: Option<String>,
}

impl Report {
    /// Whether the range is refused.
    pub fn refused(&self) -> bool {
        self.cut_short.is_some() || !self.refusals.is_empty()
    }

    /// The lines the verb prints.
    pub fn render(&self) -> String {
        let mut out = String::new();
        if let Some(why) = &self.cut_short {
            out.push_str(&format!(
                "station check {}: refused: history cut short ({why}); refusals 2, 5 and 7 read \
                 every earlier revision, so the range cannot be judged — fetch the full history \
                 (`git fetch --unshallow`) and run the check again\n",
                self.range
            ));
        }
        for refusal in &self.refusals {
            out.push_str(&format!("{refusal}\n"));
        }
        if !self.refused() {
            out.push_str(&format!(
                "station check {}: {} revision(s) judged, nothing refused\n",
                self.range,
                self.judged.len()
            ));
        }
        out
    }
}

/// One first-parent revision that touched a stations file or a habit atom.
pub(crate) struct Revision {
    pub(crate) sha: String,
    pub(crate) parent: Option<String>,
    pub(crate) changes: Vec<Change>,
    /// Paths the check must read that are not UTF-8, escaped: each refuses the revision under 1.
    pub(crate) unreadable: Vec<String>,
}

/// One path a revision changed: its status letter, its path and the object ID of its blob after
/// the change (all zeros for a delete). Blobs are read by object ID, so no path text crosses
/// `git cat-file --batch`'s newline framing.
pub(crate) struct Change {
    pub(crate) kind: char,
    pub(crate) path: String,
    pub(crate) blob: String,
}

/// A habit's stations file in one tree.
struct Reading {
    path: String,
    text: Option<String>,
    parsed: Result<StationsFile, Vec<ParseError>>,
}

/// What earlier revisions said of one habit.
#[derive(Default)]
struct Past {
    /// The highest `version` any earlier revision gave it (refusal 2).
    max_version: Option<u32>,
    /// Names some earlier revision declared live (refusal 7).
    ever_live: BTreeSet<String>,
    /// Names that appeared in some earlier revision, live or retired: a station is born where its
    /// name first appears.
    ever_named: BTreeSet<String>,
    /// Names an earlier revision had and then removed or retired (refusal 5, D4).
    gone: BTreeSet<String>,
    /// The last revision of the file that parsed, while the habit has a file (D1).
    last: Option<StationsFile>,
}

/// One tree as the walk knows it: stations files by path (`None` when the blob was unreadable)
/// and habit atom paths.
#[derive(Clone, Default)]
struct Tree {
    files: BTreeMap<String, Option<String>>,
    atoms: BTreeSet<String>,
}

impl Tree {
    fn has_file(&self, habit: &str) -> Option<&String> {
        self.files.keys().find(|p| habit_of(p) == habit)
    }

    fn has_atom(&self, habit: &str) -> bool {
        let name = format!("{habit}{HABIT_SUFFIX}");
        self.atoms.iter().any(|a| file_name(a) == name)
    }
}

/// Check the first-parent revisions of `<base>..<tip>`.
pub fn check(root: &Path, range: &str) -> FlowResult<Report> {
    let (base, tip) = parse_range(range)?;
    let base = resolve(root, base)?;
    let tip = resolve(root, tip)?;
    let mut report = Report {
        range: range.to_string(),
        ..Report::default()
    };

    let judged: BTreeSet<String> = log(root, &format!("{base}..{tip}"))?
        .into_iter()
        .filter(|r| {
            r.changes
                .iter()
                .any(|c| is_stations(&c.path) || (c.kind == 'D' && is_atom(&c.path)))
                || !r.unreadable.is_empty()
        })
        .map(|r| r.sha)
        .collect();
    if judged.is_empty() {
        return Ok(report);
    }
    if let Some(why) = cut_short(root)? {
        report.cut_short = Some(why);
        return Ok(report);
    }

    let history = log(root, &tip)?;
    let wanted: Vec<String> = history
        .iter()
        .flat_map(|r| {
            r.changes
                .iter()
                .filter(|c| c.kind != 'D' && is_stations(&c.path))
                .map(|c| c.blob.clone())
        })
        .collect();
    let mut blobs = super::habits::cat_file_batch(root, &wanted)?.into_iter();

    let mut tree = Tree::default();
    let mut past: BTreeMap<String, Past> = BTreeMap::new();
    for revision in &history {
        let parent_tree = tree.clone();
        let mut touched: BTreeSet<String> = BTreeSet::new();
        for Change { kind, path, .. } in &revision.changes {
            let habit = habit_of(path).to_string();
            if is_stations(path) {
                if *kind == 'D' {
                    tree.files.remove(path);
                } else {
                    tree.files.insert(path.clone(), blobs.next().flatten());
                }
                touched.insert(habit);
            } else if *kind == 'D' {
                tree.atoms.remove(path);
                // An atom removed or moved away: the file it may leave behind is read again.
                if parent_tree.has_file(&habit).is_some() {
                    touched.insert(habit);
                }
            } else {
                tree.atoms.insert(path.clone());
                // An atom added or moved in: a stations file of its habit is read again, so the
                // history follows it (a revision that only adds an atom is not judged).
                if *kind == 'A' && tree.has_file(&habit).is_some() {
                    touched.insert(habit);
                }
            }
        }
        let judging = judged.contains(&revision.sha);
        // Every judged revision refuses under 1 for every path it changes that is not UTF-8,
        // whatever the path and whatever `touched` holds: §5's one rule (commit 718acb53f5). A
        // revision selected only by an atom deleted where no stations file stands is scanned too
        // (Codex's fourth confirmation).
        if judging {
            let mut unreadable: BTreeSet<String> = revision.unreadable.iter().cloned().collect();
            unreadable.extend(changed_not_utf8(
                root,
                &revision.sha,
                revision.parent.as_deref(),
            )?);
            for path in unreadable {
                report.refusals.push(Refusal {
                    revision: revision.sha.clone(),
                    path,
                    line: None,
                    refusal: 1,
                    message: NOT_UTF8.into(),
                    cure: "rename it".into(),
                });
            }
        }
        if touched.is_empty() {
            if judging {
                report.judged.push(revision.sha.clone());
            }
            continue;
        }
        let now: BTreeMap<String, Option<Reading>> = touched
            .iter()
            .map(|habit| (habit.clone(), read_habit(habit, &tree)))
            .collect();
        if judging {
            report.judged.push(revision.sha.clone());
            let step = Step {
                root,
                sha: &revision.sha,
                parent_sha: revision.parent.as_deref(),
                parent: &parent_tree,
                tree: &tree,
                past: &past,
            };
            step.judge(&now, &mut report.refusals);
        }
        for (habit, reading) in now {
            advance(past.entry(habit).or_default(), reading.map(|r| r.parsed));
        }
    }
    Ok(report)
}

/// Fold one revision's reading of a habit into its history.
fn advance(past: &mut Past, parsed: Option<Result<StationsFile, Vec<ParseError>>>) {
    match parsed {
        None => {
            if let Some(last) = past.last.take() {
                past.gone
                    .extend(last.stations.iter().map(|s| s.name.clone()));
            }
        }
        Some(Err(_)) => {} // D1: passed over
        Some(Ok(file)) => {
            let live: BTreeSet<String> = file.stations.iter().map(|s| s.name.clone()).collect();
            if let Some(last) = &past.last {
                past.gone.extend(
                    last.stations
                        .iter()
                        .filter(|s| !live.contains(&s.name))
                        .map(|s| s.name.clone()),
                );
            }
            let retired = file.retired.iter().map(|r| r.name.clone());
            past.gone.extend(retired.clone());
            past.ever_named.extend(retired);
            past.ever_live.extend(live.iter().cloned());
            past.ever_named.extend(live);
            past.max_version = Some(
                past.max_version
                    .map_or(file.version, |v| v.max(file.version)),
            );
            past.last = Some(file);
        }
    }
}

/// The habit's stations file in a tree, read as `load` reads one (D2, D3).
fn read_habit(habit: &str, tree: &Tree) -> Option<Reading> {
    let paths: Vec<&String> = tree.files.keys().filter(|p| habit_of(p) == habit).collect();
    let (first, rest) = paths.split_first()?;
    let text = tree.files.get(*first).cloned().flatten();
    if !rest.is_empty() {
        let all = paths
            .iter()
            .map(|p| p.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return Some(Reading {
            path: (*first).clone(),
            text,
            parsed: Err(vec![ParseError {
                line: 1,
                rule: Rule::NameDuplicate,
                message: format!("two stations files declare habit `{habit}`: {all}"),
            }]),
        });
    }
    let read = text
        .clone()
        .ok_or_else(|| format!("{first}: blob not readable"));
    let atom_present = tree
        .atoms
        .contains(&sibling(first, &format!("{habit}{HABIT_SUFFIX}")));
    Some(Reading {
        path: (*first).clone(),
        text,
        parsed: stations_file::load_from(Path::new(first.as_str()), read, atom_present),
    })
}

/// One judged revision and what it is judged against.
struct Step<'a> {
    root: &'a Path,
    sha: &'a str,
    parent_sha: Option<&'a str>,
    parent: &'a Tree,
    tree: &'a Tree,
    past: &'a BTreeMap<String, Past>,
}

impl Step<'_> {
    fn history(&self, habit: &str) -> Option<&Past> {
        self.past.get(habit)
    }

    fn refusal(
        &self,
        path: &str,
        line: Option<usize>,
        refusal: u8,
        message: String,
        cure: String,
    ) -> Refusal {
        Refusal {
            revision: self.sha.to_string(),
            path: path.to_string(),
            line,
            refusal,
            message,
            cure,
        }
    }

    /// Judge every habit the revision touched.
    fn judge(&self, now: &BTreeMap<String, Option<Reading>>, refusals: &mut Vec<Refusal>) {
        // Stations born in this revision, in any habit's file, and what their `Was:` names.
        let mut carried: BTreeSet<(String, String)> = BTreeSet::new();
        for (habit, reading) in now {
            let Some(Reading {
                parsed: Ok(file), ..
            }) = reading
            else {
                continue;
            };
            for station in &file.stations {
                if self.born(habit, &station.name) {
                    carried.extend(station.was.iter().map(|e| resolve_was(habit, e)));
                }
            }
        }
        let mut plans = None;
        for (habit, reading) in now {
            match reading {
                None => self.removed(habit, &carried, refusals),
                Some(reading) => self.present(habit, reading, &carried, &mut plans, refusals),
            }
        }
    }

    fn born(&self, habit: &str, name: &str) -> bool {
        !self
            .history(habit)
            .is_some_and(|p| p.ever_named.contains(name))
    }

    /// The habit's file is gone from this revision's tree: 4, 8 and 9. With its atom gone too,
    /// the habit is removed, and that is judged by 4 alone (§5, "Removing a habit"; D8).
    fn removed(
        &self,
        habit: &str,
        carried: &BTreeSet<(String, String)>,
        refusals: &mut Vec<Refusal>,
    ) {
        let path = self.parent.has_file(habit).cloned().unwrap_or_default();
        let atom_remains = self.tree.has_atom(habit);
        if let Some(last) = self.history(habit).and_then(|p| p.last.as_ref()) {
            self.dropped_live(&path, habit, last, None, carried, refusals);
            if atom_remains {
                self.dropped_retired(&path, last, None, refusals);
            }
        }
        if atom_remains {
            refusals.push(self.refusal(
                &path,
                None,
                9,
                format!("habit `{habit}`'s stations file is removed while its habit's atom remains"),
                "keep the file (a habit whose stations are all retired keeps a file with only the \
                 `## Retired` list), or move it with its atom"
                    .into(),
            ));
        }
    }

    /// The habit has a file in this revision's tree: 1 to 8 and 10.
    fn present(
        &self,
        habit: &str,
        reading: &Reading,
        carried: &BTreeSet<(String, String)>,
        plans: &mut Option<PlanReading>,
        refusals: &mut Vec<Refusal>,
    ) {
        let path = reading.path.as_str();
        let file = match &reading.parsed {
            Ok(file) => file,
            Err(errors) => {
                for error in errors {
                    refusals.push(self.refusal(
                        path,
                        Some(error.line),
                        1,
                        format!("the file does not load: {}: {}", error.rule, error.message),
                        "correct the file so that it loads (it parses, and its habit's atom sits \
                         beside it)"
                            .into(),
                    ));
                }
                return;
            }
        };
        let version_line = reading.text.as_deref().and_then(version_line);
        let past = self.history(habit);

        // 2
        if let Some(max) = past.and_then(|p| p.max_version) {
            if file.version < max {
                refusals.push(self.refusal(
                    path,
                    version_line,
                    2,
                    format!(
                        "`version` {} is lower than {max}, the highest `version` an earlier \
                         revision gave habit `{habit}`",
                        file.version
                    ),
                    format!("raise `version` above {max}"),
                ));
            }
        }
        if let Some(last) = past.and_then(|p| p.last.as_ref()) {
            // 3
            let (was, is) = (
                stations_file::process_spec(last),
                stations_file::process_spec(file),
            );
            let structure = was.stages != is.stages || was.edges != is.edges;
            let format = last.format_version != file.format_version;
            if (structure || format) && file.version <= last.version {
                let what = match (structure, format) {
                    (true, true) => "the structure and `epr-stations-version` differ",
                    (true, false) => "the structure differs",
                    _ => "`epr-stations-version` differs",
                };
                refusals.push(self.refusal(
                    path,
                    version_line,
                    3,
                    format!(
                        "{what} from the parent's and `version` {} is not higher than the \
                         parent's {}",
                        file.version, last.version
                    ),
                    format!(
                        "raise `version` to {} or higher",
                        last.version.saturating_add(1)
                    ),
                ));
            }
            // 4 and 8
            self.dropped_live(path, habit, last, Some(file), carried, refusals);
            self.dropped_retired(path, last, Some(file), refusals);
            // 6
            for station in &file.stations {
                let Some(before) = last.station(&station.name) else {
                    continue;
                };
                let a: BTreeSet<&String> = before.was.iter().collect();
                let b: BTreeSet<&String> = station.was.iter().collect();
                if a != b {
                    refusals.push(self.refusal(
                        path,
                        Some(station.line),
                        6,
                        format!(
                            "station `{}` is live in the parent and in this revision and its \
                             `Was:` differs (parent: {}; now: {})",
                            station.name,
                            list(&before.was),
                            list(&station.was)
                        ),
                        "restore `Was:` as it was; ancestry is fixed at birth, so to correct it \
                         retire the station and declare it again under a new name"
                            .into(),
                    ));
                }
            }
        }
        // 5 and 7
        for station in &file.stations {
            if past.is_some_and(|p| p.gone.contains(&station.name)) {
                refusals.push(self.refusal(
                    path,
                    Some(station.line),
                    5,
                    format!(
                        "name `{}` appears in the live list, and an earlier revision had it and \
                         then removed or retired it",
                        station.name
                    ),
                    format!(
                        "declare the station under a new name with `Was: {}`",
                        station.name
                    ),
                ));
            }
            if !self.born(habit, &station.name) {
                continue;
            }
            for entry in &station.was {
                let (of, name) = resolve_was(habit, entry);
                if !self
                    .history(&of)
                    .is_some_and(|p| p.ever_live.contains(&name))
                {
                    refusals.push(self.refusal(
                        path,
                        Some(station.line),
                        7,
                        format!(
                            "station `{}` is born in this revision and its `Was:` entry \
                             `{entry}` names no station which the parent or an earlier revision \
                             declared live",
                            station.name
                        ),
                        "name a station some revision declared live, or remove the entry".into(),
                    ));
                }
            }
        }
        // 10: "creates" is the first revision at which the habit's file loads, so a file created
        // unable to load is judged at its repair, against the plans of the repair's parent tree.
        if past.and_then(|p| p.last.as_ref()).is_none() {
            let first = plans.is_none();
            let declared = plans.get_or_insert_with(|| self.plan_declared());
            if let (true, Ok((_, unreadable))) = (first, &*declared) {
                // Once per revision: a plan the check would read whose path is not UTF-8.
                for plan in unreadable {
                    refusals.push(self.refusal(plan, None, 1, NOT_UTF8.into(), "rename it".into()));
                }
            }
            match declared {
                Err(why) => refusals.push(self.refusal(
                    path,
                    None,
                    10,
                    format!(
                        "this revision is the first at which habit `{habit}`'s stations file \
                         loads, and the plan declarations of the parent's tree could not be \
                         read: {why}"
                    ),
                    "make the parent's recipe registry and plans readable".into(),
                )),
                Ok((map, _)) => {
                    for name in map.get(habit).into_iter().flatten() {
                        if file.station(name).is_some()
                            || file.retired.iter().any(|r| &r.name == name)
                        {
                            continue;
                        }
                        refusals.push(self.refusal(
                            path,
                            None,
                            10,
                            format!(
                                "this revision is the first at which habit `{habit}`'s stations \
                                 file loads, and it leaves out `{name}`, a plan-declared station \
                                 of that habit in the parent's tree"
                            ),
                            format!(
                                "declare `{name}` in the file, live or under `## Retired` with a \
                                 reason"
                            ),
                        ));
                    }
                }
            }
        }
    }

    /// Refusal 4 for one habit: a live station of the last declaration that loaded which `now`
    /// does not account for. `now` is `None` when the file is gone from the tree.
    fn dropped_live(
        &self,
        path: &str,
        habit: &str,
        last: &StationsFile,
        now: Option<&StationsFile>,
        carried: &BTreeSet<(String, String)>,
        refusals: &mut Vec<Refusal>,
    ) {
        let live = |name: &str| now.is_some_and(|f| f.station(name).is_some());
        let retired = |name: &str| now.is_some_and(|f| f.retired.iter().any(|r| r.name == name));
        for station in &last.stations {
            let name = &station.name;
            if live(name) || retired(name) || carried.contains(&(habit.to_string(), name.clone())) {
                continue;
            }
            refusals.push(self.refusal(
                path,
                None,
                4,
                format!(
                    "name `{name}` was live in the parent and is gone, neither under \
                     `## Retired` nor named in `Was:` by a station born in this revision"
                ),
                format!(
                    "list `- **{name}** — <reason>` under `## Retired`, or name `{name}` in \
                     `Was:` of the stations born in this revision that carry its work"
                ),
            ));
        }
    }

    /// Refusal 8 for one habit: an entry under `## Retired` in the last declaration that loaded
    /// which `now` no longer lists.
    fn dropped_retired(
        &self,
        path: &str,
        last: &StationsFile,
        now: Option<&StationsFile>,
        refusals: &mut Vec<Refusal>,
    ) {
        let retired = |name: &str| now.is_some_and(|f| f.retired.iter().any(|r| r.name == name));
        for gone in &last.retired {
            if retired(&gone.name) {
                continue;
            }
            refusals.push(self.refusal(
                path,
                None,
                8,
                format!("the entry `{}` under `## Retired` is removed", gone.name),
                format!(
                    "restore `- **{}** — {}` under `## Retired`; its reason may be edited",
                    gone.name, gone.reason
                ),
            ));
        }
    }

    /// The plan-declared stations of each habit in the parent's tree (refusal 10), read with
    /// [`declared_captured`] from the tree's blobs. A station under `held/` counts: it is
    /// declared, only off the plate.
    fn plan_declared(&self) -> PlanReading {
        let Some(sha) = self.parent_sha else {
            return Ok((BTreeMap::new(), Vec::new()));
        };
        let root = self.root;
        let recipes = super::habits::cat_file_batch(root, &[format!("{sha}:{RECIPES}")])
            .map_err(|e| e.to_string())?
            .into_iter()
            .next()
            .flatten();
        let Some(recipes) = recipes else {
            return Ok((BTreeMap::new(), Vec::new())); // D6
        };
        let registry: Registry = serde_yaml::from_str(&recipes)
            .map_err(|e| format!("{RECIPES} at {} does not parse: {e}", short(sha)))?;
        let options = glob::MatchOptions {
            case_sensitive: true,
            require_literal_separator: true,
            require_literal_leading_dot: false,
        };
        let patterns = station_patterns(&registry);
        let roots: Vec<&[u8]> = patterns.iter().map(|p| plan_root(p)).collect();
        let patterns = patterns
            .iter()
            .map(|p| glob::Pattern::new(p).map_err(|e| format!("station pattern `{p}`: {e}")))
            .collect::<Result<Vec<_>, _>>()?;
        // `<mode> <type> <oid>\t<path>` per entry: the blob is read by its object ID, so no path
        // text crosses `cat-file --batch`'s newline framing.
        // A path that is not UTF-8 is never decoded lossily, nor matched in its escaped form (an
        // escape is four characters where a pattern's `?` stands for one): any such path under a
        // plan root, matched on its bytes, is set aside to refuse the revision under 1, and is
        // not read.
        let listing = git_bytes(root, &["ls-tree", "-r", "-z", "--full-tree", sha])
            .map_err(|e| e.to_string())?;
        let mut documents: Vec<String> = Vec::new();
        let mut blobs: Vec<String> = Vec::new();
        let mut unreadable: Vec<String> = Vec::new();
        for entry in listing.split(|b| *b == 0) {
            let Some(tab) = entry.iter().position(|b| *b == b'\t') else {
                continue;
            };
            let Ok(meta) = std::str::from_utf8(&entry[..tab]) else {
                continue;
            };
            let bytes = &entry[tab + 1..];
            let Ok(path) = std::str::from_utf8(bytes) else {
                if roots.iter().any(|root| bytes.starts_with(root)) {
                    unreadable.push(escape(bytes));
                }
                continue;
            };
            let mut meta = meta.split(' ');
            let (Some(kind), Some(oid)) = (meta.nth(1), meta.next()) else {
                continue;
            };
            if kind != "blob" || !is_oid(oid) {
                continue;
            }
            if patterns.iter().any(|pat| pat.matches_with(path, options)) {
                documents.push(path.to_string());
                blobs.push(oid.to_string());
            }
        }
        let texts = super::habits::cat_file_batch(root, &blobs).map_err(|e| e.to_string())?;
        let mut captured = Vec::with_capacity(documents.len());
        for (path, text) in documents.into_iter().zip(texts) {
            let text = text.ok_or_else(|| format!("{path} at {} is not readable", short(sha)))?;
            captured.push((path, text));
        }
        let habits: BTreeSet<&str> = self
            .parent
            .atoms
            .iter()
            .filter_map(|a| file_name(a).strip_suffix(HABIT_SUFFIX))
            .collect();
        let mut resolve = |habit: &str| -> Result<(), String> {
            if habit.contains('#') || habits.contains(habit) {
                Ok(())
            } else {
                Err("this repository declares no such habit".into())
            }
        };
        let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for station in declared_captured(&captured, &mut resolve).stations {
            out.entry(station.habit).or_default().insert(station.name);
        }
        Ok((out, unreadable))
    }
}

/// A `Was:` entry as `(habit, name)`: a bare name is of the file's own habit.
fn resolve_was(habit: &str, entry: &str) -> (String, String) {
    match entry.split_once('/') {
        Some((other, name)) => (other.to_string(), name.to_string()),
        None => (habit.to_string(), entry.to_string()),
    }
}

/// The 1-based line of the frontmatter's last `version:` key (the last one written counts) (D7).
fn version_line(text: &str) -> Option<usize> {
    let mut lines = text.split('\n').enumerate();
    if lines
        .next()
        .map(|(_, l)| l.trim_end_matches('\r').trim_end())
        != Some("---")
    {
        return None;
    }
    let mut found = None;
    for (index, line) in lines {
        let line = line.trim_end_matches('\r');
        if line.trim_end() == "---" {
            break;
        }
        if line
            .strip_prefix("version")
            .is_some_and(|rest| rest.trim_start().starts_with(':'))
        {
            found = Some(index + 1);
        }
    }
    found
}

fn list(entries: &[String]) -> String {
    if entries.is_empty() {
        "none".into()
    } else {
        entries.join(", ")
    }
}

fn short(sha: &str) -> &str {
    &sha[..sha.len().min(12)]
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

pub(crate) fn sibling(path: &str, name: &str) -> String {
    match path.rsplit_once('/') {
        Some((dir, _)) => format!("{dir}/{name}"),
        None => name.to_string(),
    }
}

pub(crate) fn habit_of(path: &str) -> &str {
    let name = file_name(path);
    name.strip_suffix(FILE_SUFFIX)
        .or_else(|| name.strip_suffix(HABIT_SUFFIX))
        .unwrap_or(name)
}

pub(crate) fn is_stations(path: &str) -> bool {
    keep_named(Path::new(path), FILE_SUFFIX)
}

fn is_atom(path: &str) -> bool {
    keep_named(Path::new(path), HABIT_SUFFIX)
}

pub(super) fn parse_range(range: &str) -> FlowResult<(&str, &str)> {
    match range.split_once("..") {
        Some((base, tip)) if !base.is_empty() && !tip.is_empty() && !tip.starts_with('.') => {
            Ok((base, tip))
        }
        _ => Err(FlowError::InvalidArguments(format!(
            "`{range}` is not a range `<base>..<tip>`"
        ))),
    }
}

/// Git's stdout as bytes: paths in it are compared as they are, never decoded lossily.
fn git_bytes(root: &Path, args: &[&str]) -> FlowResult<Vec<u8>> {
    let output = crate::process::build_command("git", args, root, &[]).output()?;
    if !output.status.success() {
        return Err(FlowError::Unavailable(format!(
            "git {} failed: {}",
            args.first().copied().unwrap_or(""),
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(output.stdout)
}

/// Git's stdout as text, for output that holds no path (object IDs, `true` or `false`).
fn git(root: &Path, args: &[&str]) -> FlowResult<String> {
    git_bytes(root, args).map(|out| String::from_utf8_lossy(&out).into_owned())
}

pub(super) fn resolve(root: &Path, rev: &str) -> FlowResult<String> {
    let spec = format!("{rev}^{{commit}}");
    git(
        root,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &spec,
        ],
    )
    .map(|s| s.trim().to_string())
    .map_err(|_| FlowError::InvalidArguments(format!("`{rev}` names no commit here")))
}

/// Why the history is cut short, when it is.
pub(crate) fn cut_short(root: &Path) -> FlowResult<Option<String>> {
    let shallow = git(root, &["rev-parse", "--is-shallow-repository"])?;
    Ok((shallow.trim() == "true")
        .then(|| "the clone is shallow: its oldest commits are not here".to_string()))
}

/// The first-parent revisions of `spec` that touch a stations file or a habit atom, oldest
/// first, each with its first parent.
///
/// The output is read as git's `-z` tokens, and a record is never framed by a byte a path may
/// hold. Each revision is a header token, `<oid> <parent oids>`, and each change a raw token,
/// `:<mode> <mode> <oid> <oid> <status>`, followed by its path token. A header and a raw token are
/// recognised by their fixed shape where one may stand; a path token is taken whole, whatever
/// bytes it holds.
fn log(root: &Path, spec: &str) -> FlowResult<Vec<Revision>> {
    log_paths(root, spec, &PATHSPECS)
}

/// [`log`] over the given pathspecs: the station history reader (`flow/station_history.rs`) asks
/// for the stations files alone. A change is kept only when its path is a stations file or a
/// habit atom, whatever the pathspecs matched.
pub(crate) fn log_paths(root: &Path, spec: &str, pathspecs: &[&str]) -> FlowResult<Vec<Revision>> {
    let mut args = vec![
        "log",
        "--first-parent",
        "--diff-merges=first-parent",
        "--reverse",
        "--no-renames",
        "--no-abbrev",
        "--format=%H %P",
        "--raw",
        "-z",
        spec,
        "--",
    ];
    args.extend(pathspecs);
    let out = git_bytes(root, &args)?;
    let mut revisions: Vec<Revision> = Vec::new();
    let mut tokens = out.split(|b| *b == 0);
    while let Some(token) = tokens.next() {
        let start = token
            .iter()
            .position(|b| *b != b'\n')
            .unwrap_or(token.len());
        let Ok(token) = std::str::from_utf8(&token[start..]) else {
            continue;
        };
        if let Some(raw) = token.strip_prefix(':') {
            let Some(path) = tokens.next() else {
                break;
            };
            let fields: Vec<&str> = raw.split(' ').collect();
            let (Some(blob), Some(kind)) = (
                fields.get(3).filter(|o| is_oid(o)),
                fields.get(4).and_then(|s| s.chars().next()),
            ) else {
                continue;
            };
            let Some(revision) = revisions.last_mut() else {
                continue;
            };
            match std::str::from_utf8(path) {
                Ok(path) => {
                    if is_stations(path) || is_atom(path) {
                        revision.changes.push(Change {
                            kind,
                            path: path.to_string(),
                            blob: (*blob).to_string(),
                        });
                    }
                }
                // Not UTF-8: whatever its status, a stations file or an atom at such a path makes
                // the revision one the check reads, and refuses it under 1 (the check cannot pair
                // it by name, and a move into such a path would hide an atom from refusal 9).
                Err(_) => {
                    let raw = Path::new(OsStr::from_bytes(path));
                    if keep_named(raw, FILE_SUFFIX) || keep_named(raw, HABIT_SUFFIX) {
                        revision.unreadable.push(escape(path));
                    }
                }
            }
        } else if let Some((sha, parent)) = header(token) {
            revisions.push(Revision {
                sha,
                parent,
                changes: Vec::new(),
                unreadable: Vec::new(),
            });
        }
    }
    revisions.retain(|r| !r.changes.is_empty() || !r.unreadable.is_empty());
    Ok(revisions)
}

/// Every path `sha` changes against its first parent (both sides of a move, since renames are
/// off) that is not UTF-8, escaped. Read only for a revision the check reads and judges.
fn changed_not_utf8(root: &Path, sha: &str, parent: Option<&str>) -> FlowResult<Vec<String>> {
    let mut args = vec!["diff-tree", "-r", "-z", "--no-renames", "--name-only"];
    match parent {
        Some(parent) => args.extend([parent, sha]),
        None => args.extend(["--root", sha]),
    }
    let out = git_bytes(root, &args)?;
    Ok(out
        .split(|b| *b == 0)
        .filter(|path| !path.is_empty() && std::str::from_utf8(path).is_err())
        .map(escape)
        .collect())
}

/// A `%H %P` header token: the revision and its first parent.
fn header(token: &str) -> Option<(String, Option<String>)> {
    let mut parts = token.split(' ');
    let sha = parts.next().filter(|s| is_oid(s))?;
    let parents: Vec<&str> = parts.filter(|p| !p.is_empty()).collect();
    if !parents.iter().all(|p| is_oid(p)) {
        return None;
    }
    Some((sha.to_string(), parents.first().map(|p| (*p).to_string())))
}

/// A plan pattern's root: its directories before the first glob character (`*`, `?` or `[`), so
/// every path the pattern could select starts with these bytes. A pattern whose first directory
/// already holds a glob character has the whole tree as its root.
fn plan_root(pattern: &str) -> &[u8] {
    let literal = pattern.find(['*', '?', '[']).unwrap_or(pattern.len());
    let root = pattern[..literal].rfind('/').map_or(0, |slash| slash + 1);
    &pattern.as_bytes()[..root]
}

/// A path's bytes with every byte outside printable ASCII, and the backslash, written as
/// `\xNN`, so two distinct paths never print alike.
fn escape(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        if (b.is_ascii_graphic() && b != b'\\') || b == b' ' {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("\\x{b:02x}"));
        }
    }
    out
}

/// A full object ID, SHA-1 or SHA-256, as git prints it.
fn is_oid(s: &str) -> bool {
    matches!(s.len(), 40 | 64) && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}
