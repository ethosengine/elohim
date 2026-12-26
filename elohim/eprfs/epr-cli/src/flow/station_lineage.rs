//! The lineage verbs: `epr flow station rename | split | merge | retire` (design
//! `genesis/docs/superpowers/specs/2026-12-10-station-is-a-stage-of-its-habits-process-design.md`,
//! §7 "Verbs do the bookkeeping", the table of author's edits, and §15 landing 5).
//!
//! Each verb edits stations files in the checkout it runs in, writes the edit only as the
//! revision §5's check would pass, and prints the lineage it declared. It reads the file through
//! [`stations_file::parse_layout`], edits the exact lines the parser placed, and copies every
//! other byte. It writes through [`station_verbs::write_all`], whole or nothing across every file
//! it edits, and raises each edited file's `version` by one.
//!
//! Decisions where the design or the brief is silent, each fixed by a test in
//! `tests/flow_station_lineage.rs` (corrections are the coordinator's rulings of 2026-12-12):
//!
//! - L1 (correction 3). A source is a live station of a stations file, committed at HEAD. A new
//!   name is one its habit's file never held in any revision, live or retired, nor the working
//!   tree (refusal 5). A history that is cut short or cannot be read refuses, since it cannot say
//!   which names were used.
//! - L2 (correction 4, widened by review fix 1). Every stations file in the tree must equal HEAD,
//!   not only the files the verb edits. That keeps each verb's edit the whole of one revision on
//!   top of a committed one: the predecessor is live in the parent (refusal 7), and no station
//!   born in another file in the same revision, naming the source, turns a rename into a descent
//!   (§7: X continues P only when no other station born in r names P). The reading each verb
//!   prints is then taken from the lineage reader itself, over the tree as written (`read_back`),
//!   and not from what the verb meant to declare.
//! - L3 (correction 2). `rename` copies the source's declaration bytes (station line, continuation
//!   lines, typed and prose paragraphs) and changes only the name after `- **`. Its `Was:`
//!   paragraph is the one paragraph replaced: by `Was: <source>`, at the old paragraph's place and
//!   indentation, or inserted after the declaring paragraph, indented two spaces, when it had
//!   none. A move with the same name changes no word, so its wording digest is the source's.
//! - L4 (correction 5). A move to another habit is `rename <habit>/<P> <other>/<X>`. The other
//!   habit must already have a stations file: creating one here would owe refusal 10 every name its
//!   plans declare, which is `adopt`'s work. The moved block goes before that file's `## Retired`.
//! - L5 (correction 6, and its amendment for an in-file rename). A station that leaves its file's
//!   live list while a live station that stays has it in `After:` is refused, naming them. An
//!   in-file rename instead rewrites each such entry to the new name, the entry's bytes alone,
//!   because `After:` is outside the wording digest (§5, "`After:` and `Was:` are outside the
//!   wording digest"), so no dependent's claim goes stale. A move also refuses a source that has
//!   `After:` entries of its own, which the other habit's file cannot name. No existing station's
//!   `Was:` is touched.
//! - L6 (correction 7, review fix 2). `retire` writes `- **<P>** — <reason>` under `## Retired`,
//!   appended after the last line of the file, opening the heading when the parser read none.
//!   The heading, and every insertion point before it, is taken from the parser's layout and never
//!   by searching the raw lines, so a `## Retired` inside a fence is prose here as it is to the
//!   parser. The block's typed and
//!   prose paragraphs are not carried: a retired item takes none. `--into <X>` names a live station
//!   that stays, written into the reason as `folded into <X>: <reason>`; X is not edited.
//! - L7. `split` takes two or more new names; one would be a rename. `merge` takes two or more
//!   sources and a new `--into` name; a live `--into` station is folding, refused with the
//!   `retire --into` form. A bare `--into` name is of the first source's habit. The new stations
//!   are written as `add` writes one, with `Was:` after `After:`, in the place of the first source
//!   that sits in their file, else before that file's `## Retired`.
//! - L8. `split` takes `--title` once per new name, in order. `--after`, `--checks` and `--verify`
//!   are given once, for every new station, or once per new name, in order; `--requires` is
//!   repeated for the capabilities every new station carries.
//! - L9 (made exact by review fix 3). Before anything is written, each edited file is parsed again
//!   and compared with what the verb declared: the version one higher; the live stations exactly
//!   those before, less the sources, with the destinations, and the retired list exactly the one
//!   before with this run's retirements, so any declaration the verb did not make refuses; each
//!   new station's `Was:`; a rename's words the source's with the name changed; and every other
//!   live station's words, `Was:` and `After:` as they were (`After:` changed only by L5's
//!   rewrite). A difference refuses with nothing written.
//! - L10 (review fix 4). The writer installs each file by its own rename, with no journal, so a
//!   process killed between two renames leaves a half-written run. The file that gains a station
//!   (a move's or a merge's destination) is installed first: interrupted there, the station
//!   stands in both files and is never in neither. Every edited file equalled HEAD before the run
//!   (L2), so the recovery is to restore those files from HEAD and run the verb again. The verbs'
//!   help says so.
//! - L11 (review fix 3). Every text option (`--title`, `--verify`, `--reason`, `--requires`,
//!   `--checks`, `--after`, `--into`) is refused when it holds a newline or another control
//!   character, before any trimming: each is written as one line of the file. `add` refuses the
//!   same.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::Serialize;

use super::station_history::{self, History};
use super::station_verbs::{self, refuse, NewStation};
use super::stations_file::{self, Layout, StationsFile, Typed};
use super::{FlowError, FlowResult};

// ---------------------------------------------------------------------------
// what a run did
// ---------------------------------------------------------------------------

/// One file a verb edited.
#[derive(Debug, Serialize)]
pub struct EditedFile {
    pub file: String,
    pub version: u32,
}

/// One station a verb declared, and how §7 reads it.
#[derive(Debug, Serialize)]
pub struct DeclaredLink {
    pub station: String,
    /// The `Was:` entries written, as written.
    pub was: Vec<String>,
    /// How the lineage reader of §7 reads it once written, from the working tree as the next
    /// revision: each direct link as `formerly <address>` or `descends from <address>`.
    pub reads: String,
}

/// One station a verb retired.
#[derive(Debug, Serialize)]
pub struct RetiredLink {
    pub station: String,
    pub reason: String,
}

/// What `epr flow station rename | split | merge | retire` did.
#[derive(Debug, Serialize)]
pub struct LineageOutcome {
    pub verb: &'static str,
    pub files: Vec<EditedFile>,
    pub declared: Vec<DeclaredLink>,
    /// Sources gone from every list, carried by a station declared in this run.
    pub removed: Vec<String>,
    pub retired: Vec<RetiredLink>,
    /// `After:` entries an in-file rename rewrote: `<address>: After: <P> → <X>`.
    pub after_rewritten: Vec<String>,
}

impl LineageOutcome {
    pub fn render(&self) -> String {
        let mut out = String::new();
        for link in &self.declared {
            out.push_str(&format!(
                "declared {} (Was: {}): reads {}\n",
                link.station,
                link.was.join(", "),
                link.reads
            ));
        }
        for gone in &self.removed {
            out.push_str(&format!("removed {gone} from every list\n"));
        }
        for retired in &self.retired {
            out.push_str(&format!(
                "retired {}: its records read under `retired: {}`\n",
                retired.station, retired.reason
            ));
        }
        for edge in &self.after_rewritten {
            out.push_str(&format!("rewrote {edge}\n"));
        }
        for file in &self.files {
            out.push_str(&format!("wrote {} (version {})\n", file.file, file.version));
        }
        out.push_str("commit the files; the lineage reads as above from that revision\n");
        out
    }
}

/// The options `split` and `merge` take for the stations they create (L8).
#[derive(Debug, Clone, Default)]
pub struct NewOptions {
    pub titles: Vec<String>,
    pub requires: Vec<String>,
    pub after: Vec<Vec<String>>,
    pub checks: Vec<Vec<String>>,
    pub verify: Vec<String>,
}

// ---------------------------------------------------------------------------
// reading the files a run edits
// ---------------------------------------------------------------------------

/// One stations file being edited: its lines as the parser counts them, without the empty piece a
/// final newline leaves, and the edits to apply.
struct Edit {
    rel: String,
    lines: Vec<String>,
    newline: bool,
    file: StationsFile,
    layout: Layout,
    /// `(first, end, replacement)`, 0-based line indexes, applied from the bottom up.
    ops: Vec<(usize, usize, Vec<String>)>,
    /// Lines to place before `## Retired`, else at the end.
    appended: Vec<Vec<String>>,
    /// Retired items to append at the end of the file.
    retiring: Vec<String>,
}

impl Edit {
    /// The 0-based range `[first, end)` of a 1-based layout range, clamped to the lines held.
    fn range(&self, first: usize, end: usize) -> (usize, usize) {
        let len = self.lines.len();
        ((first - 1).min(len), (end - 1).min(len))
    }

    /// The lines of `name`'s block, 0-based.
    fn block(&self, name: &str) -> (usize, usize) {
        let at = self
            .layout
            .station(name)
            .expect("a live station has a layout");
        self.range(at.line, at.end)
    }

    /// The edited text, with `version` raised by one; the new version.
    fn finish(mut self) -> FlowResult<(String, String, u32)> {
        let mut ops = std::mem::take(&mut self.ops);
        // `## Retired` where the parser read it (never a line that only looks like it, such as one
        // inside a fence), moved by the edits above it: every live block lies above it.
        let mut heading = self.layout.retired_heading.map(|line| {
            let at = line - 1;
            let shift: isize = ops
                .iter()
                .filter(|(_, end, _)| *end <= at)
                .map(|(first, end, lines)| lines.len() as isize - (end - first) as isize)
                .sum();
            at.saturating_add_signed(shift)
        });
        ops.sort_by_key(|op| std::cmp::Reverse(op.0));
        for (first, end, replacement) in ops {
            self.lines.splice(first..end, replacement);
        }
        if !self.appended.is_empty() {
            let at = heading.unwrap_or(self.lines.len());
            let mut insert: Vec<String> = Vec::new();
            if at > 0 && !self.lines[at - 1].trim().is_empty() {
                insert.push(String::new());
            }
            for block in std::mem::take(&mut self.appended) {
                insert.extend(block);
                insert.push(String::new());
            }
            if at == self.lines.len() {
                insert.pop();
            }
            if let Some(h) = heading.as_mut() {
                *h += insert.len();
            }
            self.lines.splice(at..at, insert);
        }
        let retiring = !self.retiring.is_empty();
        if retiring {
            // The retired list runs from its heading to the end of the file, so an item is
            // appended at the end; the heading is opened there when the parser read none.
            if heading.is_none() {
                if self.lines.last().is_some_and(|l| !l.trim().is_empty()) {
                    self.lines.push(String::new());
                }
                self.lines.push(stations_file::RETIRED_HEADING.to_string());
                self.lines.push(String::new());
            }
            self.lines.extend(std::mem::take(&mut self.retiring));
        }
        let version = station_verbs::raise_version(&mut self.lines, &self.rel, self.file.version)?;
        let mut text = self.lines.join("\n");
        if self.newline || retiring {
            text.push('\n');
        }
        Ok((self.rel, text, version))
    }
}

/// The run's view of the checkout: its history, and the files it edits, by habit.
struct Run<'a> {
    root: &'a Path,
    history: History,
    edits: BTreeMap<String, Edit>,
    /// The habit whose file gains a station, written before any other (L10).
    first: Option<String>,
}

impl<'a> Run<'a> {
    fn open(root: &'a Path) -> FlowResult<Self> {
        let history = History::read(root, &station_history::discover(root));
        if let Some(issue) = &history.issue {
            return Err(refuse(format!(
                "the stations files' history could not be read ({issue}), so whether a name was \
                 ever used cannot be told; nothing was written"
            )));
        }
        if let Some(why) = &history.cut_short {
            return Err(refuse(format!(
                "this checkout's history is cut short ({why}), so whether a name was ever used \
                 cannot be told; nothing was written"
            )));
        }
        // L2: every stations file in the tree equals HEAD, not only the ones this run edits. A
        // station born in another file in the same revision, naming the source, would turn the
        // continuation this verb declares into a descent (§7).
        let dirty: Vec<String> = history
            .habits
            .iter()
            .filter_map(|(habit, steps)| {
                let last = steps.last()?;
                history.is_uncommitted(last.index).then(|| {
                    last.path
                        .clone()
                        .unwrap_or_else(|| format!("{habit}'s stations file (removed)"))
                })
            })
            .collect();
        if !dirty.is_empty() {
            return Err(refuse(format!(
                "{} {} from HEAD; commit or restore {} first, so that this edit is the whole of one \
                 revision on top of a committed declaration; nothing was written",
                dirty.join(", "),
                if dirty.len() == 1 { "differs" } else { "differ" },
                if dirty.len() == 1 { "it" } else { "them" },
            )));
        }
        Ok(Self {
            root,
            history,
            edits: BTreeMap::new(),
            first: None,
        })
    }

    /// The file of `habit`, read for editing (L1, L2): it exists, equals HEAD and parses.
    fn edit(&mut self, habit: &str) -> FlowResult<&mut Edit> {
        if !self.edits.contains_key(habit) {
            let edit = self.load(habit)?;
            self.edits.insert(habit.to_string(), edit);
        }
        Ok(self.edits.get_mut(habit).expect("inserted above"))
    }

    fn load(&self, habit: &str) -> FlowResult<Edit> {
        let step = self
            .history
            .current(habit)
            .filter(|step| step.path.is_some())
            .ok_or_else(|| self.no_file(habit))?;
        let rel = step.path.clone().expect("filtered above");
        if self.history.is_uncommitted(step.index) {
            return Err(refuse(format!(
                "{rel} differs from HEAD; commit it first, so that this edit is one revision on \
                 top of a committed declaration; nothing was written"
            )));
        }
        let text =
            std::fs::read_to_string(self.root.join(&rel)).map_err(|source| FlowError::Read {
                path: self.root.join(&rel),
                source,
            })?;
        let (file, layout) = stations_file::parse_layout(habit, &text).map_err(|errors| {
            refuse(format!(
                "{rel} does not parse, so nothing was written: {}",
                errors
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("; ")
            ))
        })?;
        let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
        let newline = text.ends_with('\n');
        if newline {
            lines.pop();
        }
        Ok(Edit {
            rel,
            lines,
            newline,
            file,
            layout,
            ops: Vec::new(),
            appended: Vec::new(),
            retiring: Vec::new(),
        })
    }

    /// The refusal for a habit with no stations file: there is nothing to edit; its stations are
    /// read from plans, which `adopt` moves into a file.
    fn no_file(&self, habit: &str) -> FlowError {
        if station_verbs::paths_of(self.root, habit).is_err() {
            return refuse(format!("habit `{habit}` has no atom in this tree"));
        }
        let declared = super::stations::declared(self.root);
        let plan = declared
            .stations
            .iter()
            .find(|s| s.habit == habit && s.declaration.is_none())
            .map(|s| s.path.clone());
        refuse(match plan {
            Some(plan) => format!(
                "habit `{habit}` has no stations file: its stations are read from plans, so there \
                 is no file to edit; adopt them first with `epr flow station adopt {plan}`"
            ),
            None => format!(
                "habit `{habit}` has no stations file, so there is no file to edit; declare its \
                 stations with `epr flow station add` or `epr flow station adopt <plan>`"
            ),
        })
    }

    /// `<habit>/<name>`, a live station of its habit's committed file (L1).
    fn source(&mut self, address: &str) -> FlowResult<(String, String)> {
        let (habit, name) = split_address(address)?;
        let edit = self.edit(&habit)?;
        if edit.file.station(&name).is_none() {
            let rel = edit.rel.clone();
            return Err(refuse(
                if edit.file.retired.iter().any(|r| r.name == name) {
                    format!("`{address}` is retired in {rel}; a retired station is not edited")
                } else {
                    format!("`{address}` is not a live station of {rel}")
                },
            ));
        }
        Ok((habit, name))
    }

    /// `<habit>/<name>` as a new name (L1, refusal 5): never held by the habit's file.
    fn fresh(&mut self, habit: &str, name: &str) -> FlowResult<()> {
        if !stations_file::is_station_name(name) {
            return Err(refuse(format!("`{name}` is not a station name")));
        }
        self.edit(habit)?;
        if self.history.ever_named(habit, name) {
            let rel = &self.edits[habit].rel;
            let now = &self.edits[habit].file;
            let how = if now.station(name).is_some() {
                "declares it live"
            } else if now.retired.iter().any(|r| r.name == name) {
                "lists it as retired"
            } else {
                "declared it in an earlier revision"
            };
            return Err(refuse(format!(
                "`{habit}/{name}` is not a new name: {rel} {how}, and a name is never reused \
                 (refusal 5); choose another name"
            )));
        }
        Ok(())
    }

    /// Refuse removing `name` from its file while a live station that stays has it in `After:`
    /// (L5). `leaving` are the names of that file this run removes.
    fn refuse_dependents(&self, habit: &str, name: &str, leaving: &[String]) -> FlowResult<()> {
        let edit = &self.edits[habit];
        let dependents: Vec<String> = edit
            .file
            .stations
            .iter()
            .filter(|s| !leaving.contains(&s.name) && s.after.iter().any(|a| a == name))
            .map(|s| format!("{habit}/{}", s.name))
            .collect();
        if dependents.is_empty() {
            return Ok(());
        }
        Err(refuse(format!(
            "`{habit}/{name}` is named in `After:` by {}, which stay; edit those `After:` \
             paragraphs first and commit, then run this again; nothing was written",
            dependents.join(", ")
        )))
    }

    /// Write every edit, after checking each as L9 says.
    fn write(mut self, expect: &Expect) -> FlowResult<Vec<EditedFile>> {
        let mut writes: Vec<(String, String)> = Vec::new();
        let mut files: Vec<EditedFile> = Vec::new();
        let mut edits: Vec<(String, Edit)> = std::mem::take(&mut self.edits).into_iter().collect();
        // L10: the file that gains a station is installed first.
        edits.sort_by_key(|(habit, _)| Some(habit) != self.first.as_ref());
        for (habit, edit) in edits {
            let before = edit.file.clone();
            let (rel, text, version) = edit.finish()?;
            station_verbs::checked(&habit, &rel, &text)?;
            let after = stations_file::parse(&habit, &text).expect("checked above");
            verify(&habit, &rel, &before, &after, version, expect)?;
            writes.push((rel.clone(), text));
            files.push(EditedFile { file: rel, version });
        }
        station_verbs::write_all(self.root, &writes)?;
        Ok(files)
    }
}

/// Each declared station's reading, by the lineage reader of §7 over the tree as written: the
/// verb prints what the reader shows, not what it meant to declare.
fn read_back(root: &Path, declared: &mut [DeclaredLink]) {
    if declared.is_empty() {
        return;
    }
    let history = History::read(root, &station_history::discover(root));
    for link in declared {
        let Some((habit, name)) = link.station.split_once('/') else {
            continue;
        };
        link.reads = history
            .lineage(habit, name)
            .iter()
            .filter(|l| l.via.is_none())
            .map(|l| format!("{} {}", l.relation.label(), l.station))
            .collect::<Vec<_>>()
            .join(", ");
    }
}

/// Refuse a control character (a newline, a tab, a carriage return) in a text option: every
/// option is one line of the file, and a newline would declare what the verb did not (L11).
pub(crate) fn one_line(option: &str, value: &str) -> FlowResult<()> {
    if value.chars().any(char::is_control) {
        return Err(refuse(format!(
            "{option} holds a newline or another control character; every option is written as \
             one line of the stations file, so nothing was written"
        )));
    }
    Ok(())
}

impl NewStation {
    /// [`one_line`] over every text this station is written from.
    pub(crate) fn refuse_control(&self) -> FlowResult<()> {
        one_line("--title", &self.title)?;
        for (option, values) in [
            ("--requires", &self.requires),
            ("--after", &self.after),
            ("--checks", &self.checks),
            ("Was:", &self.was),
            ("--verify", &self.verify),
        ] {
            for value in values {
                one_line(option, value)?;
            }
        }
        Ok(())
    }
}

fn split_address(address: &str) -> FlowResult<(String, String)> {
    match address.split_once('/') {
        Some((habit, name))
            if stations_file::is_habit_id(habit) && stations_file::is_station_name(name) =>
        {
            Ok((habit.to_string(), name.to_string()))
        }
        _ => Err(refuse(format!("`{address}` is not <habit>/<name>"))),
    }
}

/// A `<name>` or `<habit>/<name>` argument, a bare name being of `habit`.
fn qualified(habit: &str, arg: &str) -> FlowResult<(String, String)> {
    if arg.contains('/') {
        split_address(arg)
    } else if stations_file::is_station_name(arg) {
        Ok((habit.to_string(), arg.to_string()))
    } else {
        Err(refuse(format!("`{arg}` is not a station name")))
    }
}

/// A `Was:` entry for `(habit, name)` written in `in_habit`'s file.
fn was_entry(in_habit: &str, habit: &str, name: &str) -> String {
    if habit == in_habit {
        name.to_string()
    } else {
        format!("{habit}/{name}")
    }
}

// ---------------------------------------------------------------------------
// what the edited files must declare (L9)
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Expect {
    /// `(habit, name)` → its `Was:` entries, normalized as the parser reads them.
    declared: BTreeMap<(String, String), Vec<String>>,
    /// `(habit, name)` → the exact wording span it must have.
    span: BTreeMap<(String, String), String>,
    /// Rename and move carry bindings. New descendants start unbound.
    satisfies: BTreeMap<(String, String), Vec<String>>,
    /// Sources gone from their file's live list.
    gone: BTreeSet<(String, String)>,
    /// `(habit, name)` → its retired reason.
    retired: BTreeMap<(String, String), String>,
    /// `(habit, station)` → `(old, new)`: an `After:` entry rewritten.
    after: BTreeMap<(String, String), (String, String)>,
}

fn verify(
    habit: &str,
    rel: &str,
    before: &StationsFile,
    after: &StationsFile,
    version: u32,
    expect: &Expect,
) -> FlowResult<()> {
    let wrong = |what: String| {
        refuse(format!(
            "the edited {rel} would not declare what this verb declared ({what}); nothing was \
             written"
        ))
    };
    if after.version != version {
        return Err(wrong(format!(
            "version {} and not {version}",
            after.version
        )));
    }
    let key = |name: &str| (habit.to_string(), name.to_string());
    for ((h, name), was) in &expect.declared {
        if h != habit {
            continue;
        }
        let Some(station) = after.station(name) else {
            return Err(wrong(format!("`{name}` is not live")));
        };
        if &station.was != was {
            return Err(wrong(format!("`{name}` has Was: {:?}", station.was)));
        }
        let targets = expect
            .satisfies
            .get(&key(name))
            .map_or(&[][..], Vec::as_slice);
        if station.satisfies != targets {
            return Err(wrong(format!("`{name}` has unexpected backlog bindings")));
        }
        if let Some(span) = expect.span.get(&key(name)) {
            if &station.span != span {
                return Err(wrong(format!("`{name}`'s words are not the source's")));
            }
        }
    }
    for (h, name) in &expect.gone {
        if h == habit && after.station(name).is_some() {
            return Err(wrong(format!("`{name}` is still live")));
        }
    }
    for ((h, name), reason) in &expect.retired {
        if h == habit
            && !after
                .retired
                .iter()
                .any(|r| &r.name == name && &r.reason == reason)
        {
            return Err(wrong(format!("`{name}` is not retired with its reason")));
        }
    }
    for old in &before.stations {
        let k = key(&old.name);
        if expect.gone.contains(&k) || expect.retired.contains_key(&k) {
            continue;
        }
        let Some(new) = after.station(&old.name) else {
            return Err(wrong(format!("`{}` is gone", old.name)));
        };
        let mut want_after = old.after.clone();
        if let Some((from, to)) = expect.after.get(&k) {
            for entry in want_after.iter_mut().filter(|e| *e == from) {
                *entry = to.clone();
            }
        }
        if new.span != old.span
            || new.was != old.was
            || new.after != want_after
            || new.satisfies != old.satisfies
        {
            return Err(wrong(format!("`{}` changed", old.name)));
        }
    }
    // Exactly the stations declared: those before, less the sources, with the destinations; and
    // the retired list as before with this run's retirements (L9).
    let mine = |set: &BTreeSet<(String, String)>| -> BTreeSet<String> {
        set.iter()
            .filter(|(h, _)| h == habit)
            .map(|(_, n)| n.clone())
            .collect()
    };
    let retiring: BTreeSet<(String, String)> = expect.retired.keys().cloned().collect();
    let declaring: BTreeSet<(String, String)> = expect.declared.keys().cloned().collect();
    let mut want: BTreeSet<String> = before.stations.iter().map(|s| s.name.clone()).collect();
    for name in mine(&expect.gone).union(&mine(&retiring)) {
        want.remove(name);
    }
    want.extend(mine(&declaring));
    let got: BTreeSet<String> = after.stations.iter().map(|s| s.name.clone()).collect();
    if got != want || got.len() != after.stations.len() {
        return Err(wrong(format!(
            "it would declare {:?} and not exactly {:?}",
            after.stations.iter().map(|s| &s.name).collect::<Vec<_>>(),
            want
        )));
    }
    let mut want_retired: Vec<String> = before.retired.iter().map(|r| r.name.clone()).collect();
    want_retired.extend(mine(&retiring));
    want_retired.sort();
    let mut got_retired: Vec<String> = after.retired.iter().map(|r| r.name.clone()).collect();
    got_retired.sort();
    if got_retired != want_retired {
        return Err(wrong(format!(
            "it would list as retired {got_retired:?} and not exactly {want_retired:?}"
        )));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// rename (and a move to another habit)
// ---------------------------------------------------------------------------

/// `epr flow station rename <habit>/<P> <X | other/X>` (§7 "Renamed P to X", "Moved P to another
/// habit as X"; L3, L4, L5).
pub fn rename(root: &Path, source: &str, target: &str) -> FlowResult<LineageOutcome> {
    let mut run = Run::open(root)?;
    let (habit, name) = run.source(source)?;
    let (to_habit, to_name) = qualified(&habit, target)?;
    let moving = to_habit != habit;
    if moving {
        run.edit(&to_habit).map_err(|e| match e {
            FlowError::InvalidArguments(why) if why.contains("has no stations file") => refuse(
                format!(
                    "{why}. A move needs the other habit's file to exist; this verb does not create \
                     one (refusals 4 and 10)"
                ),
            ),
            other => other,
        })?;
    }
    run.fresh(&to_habit, &to_name)?;
    run.first = Some(to_habit.clone());
    let mut expect = Expect::default();
    let mut rewritten: Vec<String> = Vec::new();
    let entry = was_entry(&to_habit, &habit, &name);
    let (block, span, satisfies) = {
        let edit = &run.edits[&habit];
        let layout = edit.layout.station(&name).expect("a live station");
        let old = edit.file.station(&name).expect("a live station");
        if moving && !old.after.is_empty() {
            return Err(refuse(format!(
                "`{habit}/{name}` has `After: {}`, stations of {habit} that {to_habit}'s file \
                 cannot name; remove that paragraph first and commit, then move it",
                old.after.join(", ")
            )));
        }
        let span = format!("**{to_name}**{}", &old.span[format!("**{name}**").len()..]);
        (
            renamed_block(edit, layout, &to_name, &entry),
            span,
            old.satisfies.clone(),
        )
    };
    if moving {
        run.refuse_dependents(&habit, &name, &[])?;
        let (first, end) = run.edits[&habit].block(&name);
        run.edits
            .get_mut(&habit)
            .expect("loaded")
            .ops
            .push((first, end, Vec::new()));
        if !satisfies.is_empty() {
            let destination = run.edits.get_mut(&to_habit).expect("loaded");
            if destination.file.format_version == stations_file::FORMAT_VERSION {
                station_verbs::upgrade_for_links(&mut destination.lines)?;
            }
        }
        let mut moved = block;
        while moved.last().is_some_and(|l| l.trim().is_empty()) {
            moved.pop();
        }
        run.edits
            .get_mut(&to_habit)
            .expect("loaded")
            .appended
            .push(moved);
    } else {
        let edit = run.edits.get_mut(&habit).expect("loaded");
        let (first, end) = edit.block(&name);
        edit.ops.push((first, end, block));
        // L5: each live station's `After: P` entry becomes `X`, its bytes alone.
        let dependents: Vec<String> = edit
            .file
            .stations
            .iter()
            .filter(|s| s.after.iter().any(|a| a == &name))
            .map(|s| s.name.clone())
            .collect();
        for dependent in dependents {
            let at = edit.layout.station(&dependent).expect("a live station");
            let (first, end) = at.typed[&Typed::After];
            let (first, end) = edit.range(first, end);
            let lines: Vec<String> = edit.lines[first..end]
                .iter()
                .enumerate()
                .map(|(i, line)| rewrite_entry(line, i == 0, &name, &to_name))
                .collect();
            edit.ops.push((first, end, lines));
            rewritten.push(format!("{habit}/{dependent}: After: {name} → {to_name}"));
            expect
                .after
                .insert((habit.clone(), dependent), (name.clone(), to_name.clone()));
        }
    }
    let key = (to_habit.clone(), to_name.clone());
    expect.declared.insert(
        key.clone(),
        vec![if moving { entry.clone() } else { name.clone() }],
    );
    expect.satisfies.insert(key.clone(), satisfies);
    expect.span.insert(key, span);
    expect.gone.insert((habit.clone(), name.clone()));
    let files = run.write(&expect)?;
    let mut outcome = LineageOutcome {
        verb: "rename",
        files,
        declared: vec![DeclaredLink {
            station: format!("{to_habit}/{to_name}"),
            was: vec![entry],
            reads: format!("continues {habit}/{name}"),
        }],
        removed: vec![format!("{habit}/{name}")],
        retired: Vec::new(),
        after_rewritten: rewritten,
    };
    read_back(root, &mut outcome.declared);
    Ok(outcome)
}

/// The lines of `layout`'s block with the name after `- **` changed to `to` and its `Was:`
/// paragraph replaced by `Was: <entry>` (L3); every other byte copied.
fn renamed_block(
    edit: &Edit,
    layout: &stations_file::StationLayout,
    to: &str,
    entry: &str,
) -> Vec<String> {
    let (first, end) = edit.range(layout.line, layout.end);
    let mut lines: Vec<String> = edit.lines[first..end].to_vec();
    let prefix = format!("- **{}**", layout.name);
    lines[0] = format!("- **{to}**{}", &lines[0][prefix.len()..]);
    match layout.typed.get(&Typed::Was) {
        Some(&(was_first, was_end)) => {
            let (was_first, was_end) = edit.range(was_first, was_end);
            let indent: String = lines[was_first - first]
                .chars()
                .take_while(|c| c.is_whitespace())
                .collect();
            lines.splice(
                was_first - first..was_end - first,
                [format!("{indent}Was: {entry}")],
            );
        }
        None => {
            let (_, declaring_end) = edit.range(layout.line, layout.declaring_end);
            let at = declaring_end - first;
            lines.splice(at..at, [String::new(), format!("  Was: {entry}")]);
        }
    }
    lines
}

/// `line` of an `After:` paragraph with each entry that is exactly `from` (trimmed) replaced by
/// `to`, every other byte copied. On the paragraph's first line only the text after the keyword
/// is read, as the parser reads it.
fn rewrite_entry(line: &str, first: bool, from: &str, to: &str) -> String {
    let start = if first {
        line.len() - stations_file::typed_rest(line, Typed::After).len()
    } else {
        0
    };
    let mut out = line[..start].to_string();
    let pieces: Vec<&str> = line[start..].split(',').collect();
    for (i, piece) in pieces.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        if piece.trim() == from {
            let lead = piece.len() - piece.trim_start().len();
            let tail = piece.trim_end().len();
            out.push_str(&piece[..lead]);
            out.push_str(to);
            out.push_str(&piece[tail..]);
        } else {
            out.push_str(piece);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// split and merge
// ---------------------------------------------------------------------------

/// The stations `split` or `merge` creates, each with its `Was:` (L7, L8).
fn new_stations(
    names: &[String],
    was: &[String],
    options: &NewOptions,
) -> FlowResult<Vec<NewStation>> {
    let n = names.len();
    if options.titles.len() != n {
        return Err(refuse(format!(
            "give one --title for each new station: {n} names, {} titles",
            options.titles.len()
        )));
    }
    let pick = |what: &str, len: usize| -> FlowResult<()> {
        if len > 1 && len != n {
            Err(refuse(format!(
                "give --{what} once, for every new station, or once per new station ({n})"
            )))
        } else {
            Ok(())
        }
    };
    for (option, values) in [
        ("--title", &options.titles),
        ("--requires", &options.requires),
        ("--verify", &options.verify),
    ] {
        for value in values {
            one_line(option, value)?;
        }
    }
    for (option, lists) in [("--after", &options.after), ("--checks", &options.checks)] {
        for value in lists.iter().flatten() {
            one_line(option, value)?;
        }
    }
    pick("after", options.after.len())?;
    pick("checks", options.checks.len())?;
    pick("verify", options.verify.len())?;
    let nth = |values: &[Vec<String>], i: usize| -> Vec<String> {
        values
            .get(i)
            .or(values.first())
            .cloned()
            .unwrap_or_default()
    };
    names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let title = options.titles[i].trim().to_string();
            if title.is_empty() {
                return Err(refuse(format!("`{name}` needs a --title of one line")));
            }
            let station = NewStation {
                name: name.clone(),
                title,
                requires: options.requires.clone(),
                after: nth(&options.after, i),
                was: was.to_vec(),
                checks: nth(&options.checks, i),
                verify: options
                    .verify
                    .get(i)
                    .or(options.verify.first())
                    .map(|v| vec![format!("Verify: {v}")])
                    .unwrap_or_default(),
                ..NewStation::default()
            };
            station.refuse_control()?;
            Ok(station)
        })
        .collect()
}

/// The lines of the new stations, one blank line between, then the trailing blank lines of the
/// block they replace.
fn blocks_in_place(edit: &Edit, replaced: (usize, usize), stations: &[NewStation]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (i, station) in stations.iter().enumerate() {
        if i > 0 {
            out.push(String::new());
        }
        out.extend(station.block().lines().map(str::to_string));
    }
    let trailing = edit.lines[replaced.0..replaced.1]
        .iter()
        .rev()
        .take_while(|l| l.trim().is_empty())
        .count();
    out.extend(std::iter::repeat_n(String::new(), trailing));
    out
}

/// `epr flow station split <habit>/<P> <X> <Y>… --title …` (§7 "Split P into X and Y, P gone").
pub fn split(
    root: &Path,
    source: &str,
    names: &[String],
    options: &NewOptions,
) -> FlowResult<LineageOutcome> {
    if names.len() < 2 {
        return Err(refuse(
            "a split names two or more new stations; one is a rename (`epr flow station rename`)",
        ));
    }
    let mut run = Run::open(root)?;
    let (habit, name) = run.source(source)?;
    let mut seen = BTreeSet::new();
    for new in names {
        if !seen.insert(new) {
            return Err(refuse(format!("`{new}` is named twice")));
        }
        run.fresh(&habit, new)?;
    }
    run.refuse_dependents(&habit, &name, &[])?;
    let stations = new_stations(names, std::slice::from_ref(&name), options)?;
    let edit = run.edits.get_mut(&habit).expect("loaded");
    let replaced = edit.block(&name);
    let lines = blocks_in_place(edit, replaced, &stations);
    edit.ops.push((replaced.0, replaced.1, lines));
    let mut expect = Expect::default();
    for new in names {
        expect
            .declared
            .insert((habit.clone(), new.clone()), vec![name.clone()]);
    }
    expect.gone.insert((habit.clone(), name.clone()));
    let files = run.write(&expect)?;
    let mut outcome = LineageOutcome {
        verb: "split",
        files,
        declared: names
            .iter()
            .map(|new| DeclaredLink {
                station: format!("{habit}/{new}"),
                was: vec![name.clone()],
                reads: format!("descends from {habit}/{name}"),
            })
            .collect(),
        removed: vec![format!("{habit}/{name}")],
        retired: Vec::new(),
        after_rewritten: Vec::new(),
    };
    read_back(root, &mut outcome.declared);
    Ok(outcome)
}

/// `epr flow station merge <habit>/<P> <habit>/<Q>… --into <X> --title …` (§7 "Merged P and Q
/// into a new X"; L7).
pub fn merge(
    root: &Path,
    sources: &[String],
    into: &str,
    options: &NewOptions,
) -> FlowResult<LineageOutcome> {
    if sources.len() < 2 {
        return Err(refuse(
            "a merge names two or more stations; one into a new name is a rename",
        ));
    }
    let mut run = Run::open(root)?;
    let mut named: Vec<(String, String)> = Vec::new();
    for source in sources {
        let pair = run.source(source)?;
        if named.contains(&pair) {
            return Err(refuse(format!("`{source}` is named twice")));
        }
        named.push(pair);
    }
    let (to_habit, to_name) = qualified(&named[0].0, into)?;
    let target_edit = run.edit(&to_habit)?;
    if target_edit.file.station(&to_name).is_some() {
        return Err(refuse(format!(
            "`{to_habit}/{to_name}` is a live station; folding into a station that stays is not a \
             merge: retire each source with `epr flow station retire <habit>/<name> --into \
             {to_habit}/{to_name} --reason <text>`"
        )));
    }
    run.fresh(&to_habit, &to_name)?;
    run.first = Some(to_habit.clone());
    let by_habit = |habit: &str| -> Vec<String> {
        named
            .iter()
            .filter(|(h, _)| h == habit)
            .map(|(_, n)| n.clone())
            .collect()
    };
    for (habit, name) in &named {
        run.refuse_dependents(habit, name, &by_habit(habit))?;
    }
    let was: Vec<String> = named
        .iter()
        .map(|(h, n)| was_entry(&to_habit, h, n))
        .collect();
    let stations = new_stations(std::slice::from_ref(&to_name), &was, options)?;
    let mut placed = false;
    for (habit, name) in &named {
        let edit = run.edits.get_mut(habit).expect("loaded");
        let replaced = edit.block(name);
        let lines = if !placed && *habit == to_habit {
            placed = true;
            blocks_in_place(edit, replaced, &stations)
        } else {
            Vec::new()
        };
        edit.ops.push((replaced.0, replaced.1, lines));
    }
    if !placed {
        let block: Vec<String> = stations[0].block().lines().map(str::to_string).collect();
        run.edits
            .get_mut(&to_habit)
            .expect("loaded")
            .appended
            .push(block);
    }
    let mut expect = Expect::default();
    let normalized: Vec<String> = named
        .iter()
        .map(|(h, n)| {
            if *h == to_habit {
                n.clone()
            } else {
                format!("{h}/{n}")
            }
        })
        .collect();
    expect
        .declared
        .insert((to_habit.clone(), to_name.clone()), normalized);
    for pair in &named {
        expect.gone.insert(pair.clone());
    }
    let files = run.write(&expect)?;
    let addresses: Vec<String> = named.iter().map(|(h, n)| format!("{h}/{n}")).collect();
    let mut outcome = LineageOutcome {
        verb: "merge",
        files,
        declared: vec![DeclaredLink {
            station: format!("{to_habit}/{to_name}"),
            was,
            reads: format!("descends from {}", addresses.join(", ")),
        }],
        removed: addresses,
        retired: Vec::new(),
        after_rewritten: Vec::new(),
    };
    read_back(root, &mut outcome.declared);
    Ok(outcome)
}

// ---------------------------------------------------------------------------
// retire
// ---------------------------------------------------------------------------

/// `epr flow station retire <habit>/<P> --reason <text> [--into <X>]` (§7 "Retiring", "Folded Q
/// into an existing X"; L6).
pub fn retire(
    root: &Path,
    source: &str,
    reason: &str,
    into: Option<&str>,
) -> FlowResult<LineageOutcome> {
    one_line("--reason", reason)?;
    if let Some(into) = into {
        one_line("--into", into)?;
    }
    let reason = reason.trim();
    if reason.is_empty() || reason.contains('\n') {
        return Err(refuse(
            "retiring a station needs a --reason of one line: what became of its work",
        ));
    }
    let mut run = Run::open(root)?;
    let (habit, name) = run.source(source)?;
    let written = match into {
        None => reason.to_string(),
        Some(into) => {
            let (h, n) = qualified(&habit, into)?;
            if (h.as_str(), n.as_str()) == (habit.as_str(), name.as_str()) {
                return Err(refuse("a station is not folded into itself"));
            }
            let edit = run.edit(&h)?;
            if edit.file.station(&n).is_none() {
                return Err(refuse(format!(
                    "`{h}/{n}` is not a live station of {}; --into names a station that stays",
                    edit.rel
                )));
            }
            format!("folded into {}: {reason}", was_entry(&habit, &h, &n))
        }
    };
    run.refuse_dependents(&habit, &name, &[])?;
    let edit = run.edits.get_mut(&habit).expect("loaded");
    let (first, end) = edit.block(&name);
    edit.ops.push((first, end, Vec::new()));
    edit.retiring.push(format!("- **{name}** — {written}"));
    // An `--into` station's file, when another habit's, is read and not edited.
    let target = into.and_then(|i| qualified(&habit, i).ok()).map(|(h, _)| h);
    if let Some(h) = target.filter(|h| *h != habit) {
        run.edits.remove(&h);
    }
    let mut expect = Expect::default();
    expect
        .retired
        .insert((habit.clone(), name.clone()), written.clone());
    expect.gone.insert((habit.clone(), name.clone()));
    let files = run.write(&expect)?;
    let mut outcome = LineageOutcome {
        verb: "retire",
        files,
        declared: Vec::new(),
        removed: Vec::new(),
        retired: vec![RetiredLink {
            station: format!("{habit}/{name}"),
            reason: written,
        }],
        after_rewritten: Vec::new(),
    };
    read_back(root, &mut outcome.declared);
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(version: u32, body: &str) -> StationsFile {
        stations_file::parse(
            "alpha",
            &format!(
                "---\nepr-stations-version: 1\nhabit: alpha\nversion: {version}\n---\n\n{body}"
            ),
        )
        .unwrap()
    }

    /// L9 is exact: a station the verb did not declare refuses, whatever else is right.
    #[test]
    fn verify_refuses_a_declaration_the_verb_did_not_make() {
        let before = parsed(1, "- **P** — p\n\n- **Q** — q\n");
        let mut expect = Expect::default();
        let key = |n: &str| ("alpha".to_string(), n.to_string());
        expect
            .declared
            .insert(key("X"), vec!["P".to_string(), "Q".to_string()]);
        expect.gone.insert(key("P"));
        expect.gone.insert(key("Q"));
        let right = parsed(2, "- **X** — x\n\n  Was: P, Q\n");
        assert!(verify("alpha", "f", &before, &right, 2, &expect).is_ok());
        let injected = parsed(
            2,
            "- **X** — x\n\n  Was: P, Q\n\n- **Z** — extra\n\n  Was: Missing\n",
        );
        let refused = verify("alpha", "f", &before, &injected, 2, &expect).unwrap_err();
        assert!(refused.to_string().contains("not exactly"), "{refused}");
        let retired = parsed(
            2,
            "- **X** — x\n\n  Was: P, Q\n\n## Retired\n\n- **R** — never declared\n",
        );
        let refused = verify("alpha", "f", &before, &retired, 2, &expect).unwrap_err();
        assert!(refused.to_string().contains("retired"), "{refused}");
    }
}
