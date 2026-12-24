//! Gathering what this device holds about one directory, one source at a time.
//!
//! Every function here is a read of records that already have an owner: habit atoms, offers, the
//! flow ledger, the device's own manifest. Where a record has a reader, this asks the reader
//! that owns the record. Two small formats are matched here because their owners offer no reader: the
//! classification slots of a gate run, and a build manifest's gate projects. A source that cannot be read says so ([`SourceReading::Unread`]) and never
//! turns into "nothing there".

use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use cid::Cid;
use elohim_epr_rea::way::{Evidence, Line, Observed, Source, SourceReading, Standing, Steward};
use elohim_epr_rea::{FlowEvent, FlowRecord};
use eprfs_agent::memory::AffiliationStanding;
use eprfs_core::BlobCid;

use crate::flow::memory::offer::{self, OfferState};
use crate::flow::registers::{self, HabitEntry};
use crate::flow::{closures, ledger_view, measures, plane, stations};
use crate::process;

type Gathered = Result<SourceReading, String>;

const LEDGER: &str = ".eprfs/status/flows.jsonl";
const AFFILIATIONS: &str = ".eprfs/status/affiliations.jsonl";
const DOMAINS: &str = "elohim/sdk/domains";
/// One channel carries every app bundle of a doorway; none is named for a single app.
pub const APP_CHANNEL: &str = "runtime:app-bundle:";

/// One directory being read, and the checkouts its records come from.
pub struct Scope {
    pub root: PathBuf,
    /// The checkout whose flow ledger is read. A linked worktree usually has none of its own.
    pub ledger: PathBuf,
    /// Repository-relative, `/`-separated; empty for the root.
    pub rel: String,
}

/// Something a scope makes that a device can follow.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Made {
    Bin(String),
    App(String),
}

impl Made {
    pub fn name(&self) -> String {
        match self {
            Made::Bin(tool) => format!("bin:{tool}"),
            Made::App(slug) => format!("app:{slug}"),
        }
    }

    fn carried_by(&self, channel: &str) -> bool {
        match self {
            Made::Bin(_) => channel == self.name(),
            Made::App(_) => channel.starts_with(APP_CHANNEL),
        }
    }
}

/// What this device follows and runs, read from its own manifest.
pub struct DeviceView {
    pub manifest: Cid,
    follows: Vec<Followed>,
    sources: Vec<(String, String)>,
}

impl DeviceView {
    pub fn follow_of(&self, made: &Made) -> Option<&Followed> {
        self.follows.iter().find(|f| made.carried_by(&f.channel))
    }
}

pub struct Followed {
    pub channel: String,
    pub mode: &'static str,
    pub observed: Observed,
}

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn raw_cid(bytes: &[u8]) -> Cid {
    *BlobCid::compute_raw(bytes).as_cid()
}

/// `inner` is `outer` or lies beneath it. Both repository-relative; the root holds everything.
fn within(inner: &str, outer: &str) -> bool {
    outer.is_empty()
        || inner
            .strip_prefix(outer)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The device's tools that are built in this scope. A device runs them whatever it is reading, so
/// they count as made here only when the directory they are built from is here.
fn built_here(sources: &[(String, String)], root: &Path, rel: &str) -> BTreeSet<Made> {
    sources
        .iter()
        .filter(|(_, dir)| within(dir, rel) && root.join(dir).is_dir())
        .map(|(tool, _)| Made::Bin(tool.clone()))
        .collect()
}

/// `line` names the directory `rel` itself or something in it, and not a longer sibling name.
fn names(line: &str, rel: &str) -> bool {
    let part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    !rel.is_empty()
        && line.match_indices(rel).any(|(at, _)| {
            let before = line[..at].chars().next_back();
            let after = line[at + rel.len()..].chars().next();
            !before.is_some_and(|c| part(c) || c == '/') && !after.is_some_and(part)
        })
}

fn file_line(
    root: &Path,
    standing: Standing,
    says: impl Into<String>,
    path: &str,
) -> Result<Line, String> {
    let bytes = std::fs::read(root.join(path)).map_err(|e| format!("{path}: {e}"))?;
    Ok(Line::new(standing, says, raw_cid(&bytes)).at(path))
}

/// The directory an `.epr-meta` record speaks for.
fn speaks_for(path: &str) -> String {
    match path.split_once(".epr-meta") {
        Some((dir, _)) => dir.trim_end_matches('/').to_string(),
        None => path.rsplit_once('/').map_or("", |(dir, _)| dir).into(),
    }
}

fn place(rel: &str) -> &str {
    if rel.is_empty() {
        "the whole repository"
    } else {
        rel
    }
}

/// The first sentence, marked when there is more: a condition left out must not look absent.
fn first_sentence(prose: &str) -> String {
    let flat = prose.split_whitespace().collect::<Vec<_>>().join(" ");
    match flat.find(". ") {
        Some(end) => format!("{} …", &flat[..=end]),
        None => flat,
    }
}

fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

fn slot<'a>(event: &'a FlowEvent, prefix: &str) -> Option<&'a str> {
    let mut found = event
        .classified_as
        .iter()
        .filter_map(|s| s.strip_prefix(prefix));
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

/// One recorded gate run.
struct Verdict<'a> {
    cid: &'a Cid,
    /// When it was observed. Some runs were recorded without that.
    at: Option<&'a str>,
    /// What the record itself is dated: for an undated run, not the moment it ran.
    recorded: &'a str,
    commit: &'a str,
    passed: bool,
    elsewhere: bool,
}

/// What the recorded runs of one gate say about the files that are here.
#[derive(Clone)]
struct Run {
    standing: Standing,
    says: String,
    record: Cid,
    at: Option<String>,
}

/// A promise's checks, seen to pass or to fail, and the runs that show it.
struct Seen {
    standing: Standing,
    runs: Vec<Run>,
}

impl Seen {
    fn told(&self) -> String {
        let says: Vec<&str> = self.runs.iter().map(|run| run.says.as_str()).collect();
        says.join("; ")
    }
}

impl Run {
    fn line(&self, standing: Standing, says: String) -> Line {
        let mut line = Line::new(standing, says, self.record).at(LEDGER);
        line.as_of.clone_from(&self.at);
        line
    }
}

/// When a gate was last timed and how it ended. A run on uncommitted files is timed and earns no
/// verdict.
fn last_timed<'a>(records: &'a [(Cid, FlowRecord)], project: &str) -> Option<(&'a str, &'a str)> {
    let timed = records.iter().filter_map(|(_, record)| match record {
        FlowRecord::Event(event)
            if slot(event, "measure:") == Some("gate-cycle-seconds@1")
                && slot(event, "env:project=") == Some(project) =>
        {
            Some((event.occurred_at.as_str(), slot(event, "env:exit=")?))
        }
        _ => None,
    });
    timed.max_by_key(|(at, _)| *at)
}

/// How many of a gate's newest runs are compared with what is here.
const VERDICTS_COMPARED: usize = 8;

impl<'a> Verdict<'a> {
    fn of(cid: &'a Cid, event: &'a FlowEvent, project: &str) -> Option<Self> {
        if slot(event, "measure:") != Some("gate-verdict@1")
            || slot(event, "env:project=") != Some(project)
        {
            return None;
        }
        if !event.classified_as.iter().any(|s| s == "reason:verdict") {
            return None;
        }
        Some(Self {
            cid,
            at: slot(event, "env:observedAt="),
            recorded: &event.occurred_at,
            commit: slot(event, "env:commit=")?,
            passed: match slot(event, "env:success=")? {
                "true" => true,
                "false" => false,
                _ => return None,
            },
            elsewhere: event.classified_as.iter().any(|s| s.starts_with("via:")),
        })
    }
}

/// One declared gate, and what it runs on.
#[derive(Clone)]
struct Gate {
    project: String,
    manifest: String,
    /// The directory it gates; empty for the whole repository.
    dir: String,
    /// The directories its steps name whole as inputs.
    reads: Vec<String>,
    /// Everything it declares as an input, those directories included.
    inputs: Vec<glob::Pattern>,
}

impl Gate {
    /// Where it is kept: its directory, or its manifest's when it names the whole repository.
    fn home(&self) -> &str {
        if self.dir.is_empty() {
            self.manifest.rsplit_once('/').map_or("", |(dir, _)| dir)
        } else {
            &self.dir
        }
    }

    /// The part of `rel` this gate's runs speak for.
    fn over<'a>(&'a self, rel: &'a str) -> &'a str {
        if within(self.home(), rel) {
            self.home()
        } else {
            rel
        }
    }

    fn takes(&self, path: &str) -> bool {
        // `*` stays inside one directory, as it does where these inputs are read.
        let options = glob::MatchOptions {
            require_literal_separator: true,
            ..glob::MatchOptions::new()
        };
        self.inputs.iter().any(|i| i.matches_with(path, options))
    }
}

type Records = Rc<Vec<(Cid, FlowRecord)>>;

/// The records a reading needs more than once, each read at most once.
#[derive(Default)]
struct Held {
    habits: Option<Result<Vec<HabitEntry>, String>>,
    records: Option<Result<Records, String>>,
    device: Option<Result<DeviceView, String>>,
    offers: Option<Result<Vec<Offer>, String>>,
    gates: Option<Result<Vec<Gate>, String>>,
    /// Files that differ from the last commit, those not added yet included.
    uncommitted: OnceCell<Option<Vec<String>>>,
    /// Files that differ between a commit and the last one, by commit.
    committed: RefCell<BTreeMap<String, Option<Vec<String>>>>,
}

#[derive(Clone)]
struct Offer {
    path: String,
    cid: Cid,
    id: String,
    receiver: String,
    author: String,
    terms: String,
    /// `Err` says in words why this device cannot tell.
    state: Result<OfferState, String>,
    approved_by: Option<offer::OfferApproval>,
    /// The verdict that withdrew it, and whose verdict that was.
    withdrawn_by: Option<(Cid, Option<String>)>,
}

pub struct Gatherer {
    scope: Scope,
    held: Held,
}

impl Gatherer {
    pub fn new(scope: Scope) -> Self {
        Self {
            scope,
            held: Held::default(),
        }
    }

    /// What was looked at, so that two readings can be told apart.
    pub fn looked_at(&mut self) -> serde_json::Value {
        let head = process::run("git", &["rev-parse", "HEAD"], &self.scope.root);
        let commit = head
            .ok()
            .filter(|out| out.success)
            .map(|out| out.stdout.trim().to_string());
        let changed = commit
            .as_ref()
            .and_then(|commit| self.changed_since(commit, &self.scope.rel));
        serde_json::json!({
            "commit": commit,
            "filesNotCommitted": changed,
            "ledgerRecords": self.records().ok().map(|records| records.len()),
        })
    }

    /// Look at each source once. A failure is that source's answer, never the reading's.
    pub fn gather(&mut self, sources: &BTreeSet<Source>) -> Evidence {
        sources
            .iter()
            .map(|&s| (s, self.source(s).unwrap_or_else(SourceReading::Unread)))
            .collect()
    }

    fn source(&mut self, source: Source) -> Gathered {
        if let Some(home) = self.separate(source) {
            return Err(format!(
                "{home} is a repository of its own, and this reader does not look at the promises, \
                 gates and offers it keeps"
            ));
        }
        match source {
            Source::Purpose => self.purpose(),
            Source::Charter | Source::Collective | Source::Steward => self.tending(source),
            Source::Offers | Source::OfferTerms | Source::Revocation => self.offered(source),
            Source::Needs => self.needs(),
            Source::Bundles => self.bundles(),
            Source::Habits | Source::Checks => self.promises(source),
            Source::Gate => self.gate(),
            Source::Adoption | Source::Follow => self.followed(source),
            Source::Bounds => self.bounds(),
            Source::Corrections => self.corrections(),
            Source::Governance => self.rules(),
            Source::Stations => self.work(),
            Source::LocalFirst => Ok(SourceReading::nothing(
                "no kind of record says yet what works with nobody else present",
            )),
        }
    }

    /// A line about a file, addressed by the file's exact bytes.
    fn file_line(
        &self,
        standing: Standing,
        says: impl Into<String>,
        path: &str,
    ) -> Result<Line, String> {
        file_line(&self.scope.root, standing, says, path)
    }

    /// `None` when `owner` is this scope or lies inside it, else the wider scope's name.
    fn wider(&self, owner: &str) -> Option<String> {
        (!within(owner, &self.scope.rel)).then(|| place(owner).to_string())
    }

    /// The repository this scope belongs to, when it is another one kept inside this one and the
    /// source is read from files this repository's own listing does not reach.
    fn separate(&self, source: Source) -> Option<String> {
        let unreached = matches!(
            source,
            Source::Habits
                | Source::Checks
                | Source::Gate
                | Source::Stations
                | Source::Bounds
                | Source::Offers
                | Source::OfferTerms
                | Source::Revocation
        );
        let rel = &self.scope.rel;
        unreached
            .then(|| self.nested().into_iter().find(|home| within(rel, home)))
            .flatten()
    }

    /// The repositories kept inside this one.
    fn nested(&self) -> Vec<String> {
        std::fs::read_to_string(self.scope.root.join(".gitmodules"))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| {
                let (key, path) = line.split_once('=')?;
                (key.trim() == "path").then(|| path.trim().to_string())
            })
            .collect()
    }

    /// The files under `rel` whose path ends in `tail`, those not added yet included.
    fn files(&self, rel: &str, tail: &str) -> Result<Vec<String>, String> {
        let spec = if rel.is_empty() {
            format!(":(glob)**/{tail}")
        } else {
            format!(":(glob){}/**/{tail}", literal(rel))
        };
        let args = ["ls-files", "-coz", "--exclude-standard", "--", &spec];
        let out = process::run("git", &args, &self.scope.root).map_err(text)?;
        if !out.success {
            return Err(format!("git could not list files: {}", out.stderr.trim()));
        }
        let mut found: Vec<String> = out
            .stdout
            .split('\0')
            .filter(|path| !path.is_empty() && self.scope.root.join(path).is_file())
            .map(str::to_string)
            .collect();
        found.sort();
        found.dedup();
        Ok(found)
    }

    // ---- what it is for, and who tends it

    fn cascade(&self) -> Result<Vec<eprfs_core::EprMetaRecord>, String> {
        let probe = self.scope.root.join(&self.scope.rel).join("way-reads-here");
        let resolved = eprfs_meta::resolve_path(&self.scope.root, probe).map_err(text)?;
        Ok(resolved.records)
    }

    fn purpose(&self) -> Gathered {
        let mut wider = None;
        for record in self.cascade()? {
            let (Some(purpose), Some(path)) = (&record.purpose, &record.source.path) else {
                continue;
            };
            let path = path.as_path().to_string_lossy().into_owned();
            let owner = speaks_for(&path);
            if owner == self.scope.rel {
                let line = self.file_line(Standing::Said, first_sentence(purpose), &path)?;
                return Ok(SourceReading::lines(vec![line]));
            }
            wider = Some(owner);
        }
        Ok(match wider {
            Some(owner) => SourceReading::nothing(format!(
                "it states no purpose of its own; {} does",
                place(&owner)
            )),
            None => SourceReading::lines(vec![]),
        })
    }

    fn tending(&self, source: Source) -> Gathered {
        // A declaration is a file of the checkout being read. The sponsorship chain is read beside
        // the declaration it stands on, in the checkout that holds the affiliations.
        let home = if source == Source::Steward {
            &self.scope.ledger
        } else {
            &self.scope.root
        };
        if source == Source::Steward && !home.join(AFFILIATIONS).is_file() {
            return Err(format!("{} holds no affiliations", home.display()));
        }
        let found = offer::tending_collective(home, &self.scope.rel).map_err(text)?;
        if source == Source::Steward && *home != self.scope.root {
            let here =
                offer::tending_collective(&self.scope.root, &self.scope.rel).map_err(text)?;
            if here.reference != found.reference {
                return Err(format!(
                    "the stewards on record in {} tend another version of this collective",
                    home.display()
                ));
            }
        }
        let path = found.reference.path.clone();
        let owner = speaks_for(&path);
        let mut lines = Vec::new();
        match source {
            Source::Charter if owner != self.scope.rel => {
                return Ok(SourceReading::nothing(format!(
                    "it has no charter of its own; {} has one",
                    found.declaration.id
                )))
            }
            Source::Charter => lines.push(file_line(
                home,
                Standing::Said,
                first_sentence(&found.declaration.charter),
                &path,
            )?),
            Source::Collective => {
                let says = format!(
                    "{} ({})",
                    found.declaration.display_name, found.declaration.id
                );
                let mut line = file_line(home, Standing::Said, says, &path)?;
                line.inherited_from = self.wider(&owner);
                lines.push(line);
            }
            _ => {
                for (cid, steward) in found.stewards() {
                    let signed = found.signature_report(cid)["status"] == "signed";
                    let sponsor = match &steward.sponsor {
                        Some(name) => format!("brought in by {name}"),
                        None => "founding steward".into(),
                    };
                    let kind = match steward.standing {
                        AffiliationStanding::Fixture => ", a stand-in and not a person",
                        AffiliationStanding::Standing => "",
                    };
                    let says = format!(
                        "{} holds the trust ({sponsor}{kind}; record {})",
                        steward.member,
                        if signed { "signed" } else { "unsigned" }
                    );
                    let standing = if signed {
                        Standing::Shown
                    } else {
                        Standing::Said
                    };
                    let record = Cid::try_from(cid.as_str()).map_err(text)?;
                    let mut line = Line::new(standing, says, record).at(AFFILIATIONS);
                    // The sponsor writes the row, so it is one participant's word and not two. A
                    // founding row does not say who wrote it.
                    line.author.clone_from(&steward.sponsor);
                    line.as_of = Some(steward.since.clone());
                    line.inherited_from = self.wider(&owner);
                    lines.push(line);
                }
                if !found.refused.is_empty() {
                    let says = format!(
                        "{} of this record did not verify and count for nothing",
                        count(found.refused.len(), "line")
                    );
                    lines.push(file_line(home, Standing::Contrary, says, AFFILIATIONS)?);
                }
                if lines.is_empty() {
                    return Ok(SourceReading::nothing(format!(
                        "{} has no steward on record",
                        found.declaration.id
                    )));
                }
            }
        }
        Ok(SourceReading::lines(lines))
    }

    // ---- what it promises

    fn habits(&mut self) -> Result<Vec<HabitEntry>, String> {
        let root = &self.scope.root;
        self.held
            .habits
            .get_or_insert_with(|| registers::read_habits(root).map_err(text))
            .clone()
    }

    /// The promises made in this scope. One made elsewhere is somebody else's word, even when it
    /// names this directory.
    fn own_habits(&mut self) -> Result<Vec<HabitEntry>, String> {
        let rel = self.scope.rel.clone();
        let mut habits = self.habits()?;
        habits.retain(|h| within(&speaks_for(h.source.as_deref().unwrap_or_default()), &rel));
        Ok(habits)
    }

    /// Why this scope has no promise of its own: whose there are instead.
    fn others_promises(&mut self) -> Result<String, String> {
        let rel = self.scope.rel.clone();
        let (mut naming, mut wider) = (Vec::new(), 0);
        for habit in self.habits()? {
            let mut lines = habit.checks.iter().chain(&habit.refs);
            if lines.any(|line| names(line, &rel)) {
                naming.push(habit.id);
            } else if within(
                &rel,
                &speaks_for(habit.source.as_deref().unwrap_or_default()),
            ) {
                wider += 1;
            }
        }
        let mut said = vec!["it makes no promise of its own".to_string()];
        if !naming.is_empty() {
            said.push(format!(
                "promises made elsewhere name it: {}",
                naming.join(", ")
            ));
        }
        if wider > 0 {
            said.push(format!(
                "{} of a wider scope apply",
                count(wider, "promise")
            ));
        }
        let mut nested = self.nested();
        nested.retain(|home| within(home, &rel));
        if !nested.is_empty() {
            said.push(format!(
                "not looked at, being repositories of their own: {}",
                nested.join(", ")
            ));
        }
        Ok(said.join("; "))
    }

    fn promises(&mut self, source: Source) -> Gathered {
        let habits = self.own_habits()?;
        if habits.is_empty() {
            return Ok(SourceReading::nothing(self.others_promises()?));
        }
        // `None` when the runs could not be read, which each line then says.
        let runs = self.records().and_then(|r| Ok((r, self.gates()?))).ok();
        let mut lines = Vec::new();
        for habit in habits {
            let path = habit
                .source
                .clone()
                .ok_or_else(|| format!("habit {} names no atom", habit.id))?;
            let atom = std::fs::read_to_string(self.scope.root.join(&path))
                .map_err(|e| format!("{path}: {e}"))?;
            let seen = runs.as_ref().map(|(records, gates)| {
                // A promise is kept or broken where it was made, however widely one reads.
                let home = path.split(".epr-meta").next().unwrap_or_default();
                self.checks_seen(home.trim_end_matches('/'), &habit.checks, gates, records)
            });
            let seen = seen.as_ref().map(Option::as_ref);
            if source == Source::Checks {
                let (standing, says) = checked(&habit, seen);
                // What was seen rests on the run, not on the promise's own file.
                let line = match seen.flatten().and_then(|seen| seen.runs.first()) {
                    Some(run) => run.line(standing, says),
                    None => Line::new(standing, says, raw_cid(atom.as_bytes())).at(&path),
                };
                lines.push(line);
                continue;
            }
            let (standing, mut says) = kept(&habit, &invariant(&atom), seen);
            let as_of = last_delta(&atom);
            if as_of.is_none() {
                says.push_str("; it has no `DELTA <date>` entry");
            }
            let mut line = Line::new(standing, says, raw_cid(atom.as_bytes())).at(&path);
            line.as_of = as_of;
            lines.push(line);
        }
        Ok(SourceReading::lines(lines))
    }

    /// Whether this device saw a promise's checks pass or fail on the files that are here. The
    /// ledger keeps gate runs, so only a check that is exactly one gate running on `home`, the
    /// directory that made the promise, can be seen; a status word in its file is not a sighting.
    fn checks_seen(
        &self,
        home: &str,
        checks: &[String],
        gates: &[Gate],
        records: &[(Cid, FlowRecord)],
    ) -> Option<Seen> {
        // A gate of one part says nothing about the rest, so all of `home` must be its business.
        let runs_here = |gate: &&Gate| {
            within(home, &gate.dir) || gate.reads.iter().any(|dir| within(home, dir))
        };
        let mut runs = Vec::new();
        for check in checks {
            let run = command(check)
                .strip_prefix("just gate ")
                .and_then(|project| {
                    gates
                        .iter()
                        .filter(runs_here)
                        .find(|g| g.project == project)
                })
                .and_then(|gate| self.run_of(records, gate, home));
            match run {
                Some(run) if run.standing == Standing::Contrary => {
                    return Some(Seen {
                        standing: Standing::Contrary,
                        runs: vec![run],
                    })
                }
                Some(run) if run.standing == Standing::Shown => runs.push(run),
                _ => {}
            }
        }
        (!checks.is_empty() && runs.len() == checks.len()).then_some(Seen {
            standing: Standing::Shown,
            runs,
        })
    }

    fn work(&mut self) -> Gathered {
        let habits = self.own_habits()?;
        let ids: BTreeSet<String> = habits.into_iter().map(|h| h.id).collect();
        if ids.is_empty() {
            return Ok(SourceReading::nothing(
                "no promise of its own for work to answer to",
            ));
        }
        if !crate::flow::default_recipes(&self.scope.root).exists() {
            return Ok(SourceReading::nothing("no named work is kept here"));
        }
        let declared = stations::declared(&self.scope.root);
        if let Some(issue) = declared.read_issue {
            return Err(issue);
        }
        let mut by_place: BTreeMap<(String, String), usize> = BTreeMap::new();
        for station in declared.stations {
            if ids.contains(&station.habit) {
                *by_place.entry((station.habit, station.path)).or_default() += 1;
            }
        }
        let lines = by_place
            .into_iter()
            .map(|((habit, path), n)| {
                let says = format!(
                    "{habit}: {} of named work; `epr flow stations --sprint --on {habit}` says how \
                     far each has come",
                    count(n, "piece")
                );
                self.file_line(Standing::Said, says, &path)
            })
            .collect::<Result<_, _>>()?;
        Ok(SourceReading::lines(lines))
    }

    // ---- how we know

    fn records(&mut self) -> Result<Records, String> {
        let ledger = &self.scope.ledger;
        self.held
            .records
            .get_or_insert_with(|| {
                // An absent log reads as empty below, which would be "nobody answered".
                if !plane::flows_present(ledger) {
                    return Err(format!(
                        "{} has no flow ledger; name the checkout that has one with --ledger",
                        ledger.display()
                    ));
                }
                ledger_view::read_records(ledger).map(Rc::new).map_err(text)
            })
            .clone()
    }

    /// Every gate this repository declares.
    fn gates(&mut self) -> Result<Vec<Gate>, String> {
        if self.held.gates.is_none() {
            self.held.gates = Some(self.read_gates());
        }
        self.held.gates.clone().unwrap_or_else(|| Ok(Vec::new()))
    }

    fn read_gates(&self) -> Result<Vec<Gate>, String> {
        let rel = &self.scope.rel;
        let mut gates = Vec::new();
        for path in self.files("", "build-manifest.json")? {
            let home = path.rsplit_once('/').map_or("", |(dir, _)| dir);
            let manifest = match self.json(&path) {
                Ok(manifest) => manifest,
                Err(why) if within(home, rel) || within(rel, home) => return Err(why),
                // Somebody else's broken file is not this scope's answer.
                Err(_) => continue,
            };
            let projects = manifest["gate"]["projects"].as_object();
            for (project, declared) in projects.into_iter().flatten() {
                let steps = strings(&declared["steps"]);
                let inputs = |kind: &str| -> Vec<String> {
                    steps
                        .iter()
                        .map(|step| &manifest["steps"][step]["inputs"][kind])
                        .chain([&declared["inputs"][kind]])
                        .flat_map(strings)
                        .collect()
                };
                let sources = inputs("sources");
                let dir = declared["dir"].as_str().unwrap_or_default();
                gates.push(Gate {
                    project: project.clone(),
                    manifest: path.clone(),
                    dir: dir.trim_start_matches("./").trim_matches(['/', '.']).into(),
                    reads: sources
                        .iter()
                        .filter_map(|glob| glob.strip_suffix("/**").map(str::to_string))
                        .collect(),
                    inputs: sources
                        .iter()
                        .chain(&inputs("buildProcess"))
                        .filter_map(|glob| glob::Pattern::new(glob).ok())
                        .collect(),
                });
            }
        }
        Ok(gates)
    }

    /// The gate declared for this directory or the nearest one above it, and every gate inside it.
    fn gate(&mut self) -> Gathered {
        let rel = self.scope.rel.clone();
        let gates = self.gates()?;
        let probe = join(&rel, "x");
        let nearest: Vec<String> = registers::gate_for_path(&self.scope.root, &probe)
            .map(|view| match view.project {
                Some(project) => vec![project],
                None => view.ambiguous,
            })
            .unwrap_or_default();
        let is_own = |g: &&Gate| nearest.contains(&g.project) || within(g.home(), &rel);
        let own: Vec<&Gate> = gates.iter().filter(is_own).collect();
        if own.is_empty() {
            let readers: Vec<&str> = gates
                .iter()
                .filter(|g| g.reads.iter().any(|dir| within(&rel, dir)))
                .map(|g| g.project.as_str())
                .collect();
            return Ok(SourceReading::nothing(if readers.is_empty() {
                "no gate is declared for it".to_string()
            } else {
                format!(
                    "no gate is declared for it; gates declared elsewhere take it as an input: {}",
                    readers.join(", ")
                )
            }));
        }
        let records = self.records()?;
        let mut lines = Vec::new();
        for gate in own {
            let Some(run) = self.run_of(&records, gate, &rel) else {
                let mut says = format!("gate {}: no verdict on record", gate.project);
                if let Some((at, ended)) = last_timed(&records, &gate.project) {
                    let _ = write!(says, "; a run timed at {at} ended `{ended}`");
                }
                lines.push(self.file_line(Standing::Said, says, &gate.manifest)?);
                continue;
            };
            lines.push(run.line(run.standing, run.says.clone()));
        }
        Ok(SourceReading::lines(lines))
    }

    fn run_of(&self, records: &[(Cid, FlowRecord)], gate: &Gate, rel: &str) -> Option<Run> {
        let project = gate.project.as_str();
        let over = gate.over(rel);
        // A run recorded without its time came after the ones the ledger already held.
        let mut latest = "";
        let mut verdicts: Vec<(&str, usize, Verdict)> = records
            .iter()
            .enumerate()
            .filter_map(|(nth, (cid, record))| {
                let FlowRecord::Event(event) = record else {
                    return None;
                };
                let verdict = Verdict::of(cid, event, project)?;
                latest = latest.max(verdict.at.unwrap_or(verdict.recorded));
                Some((verdict.at.unwrap_or(latest), nth, verdict))
            })
            .collect();
        verdicts.sort_by_key(|(at, nth, _)| std::cmp::Reverse((*at, *nth)));
        verdicts.truncate(VERDICTS_COMPARED);
        let verdicts: Vec<Verdict> = verdicts.into_iter().map(|(_, _, v)| v).collect();
        // The newest run speaks, unless an earlier one judged exactly what is here now.
        let exact = verdicts
            .iter()
            .find(|v| self.compared(v.commit, over, gate) == Some((0, 0)));
        let verdict = exact.or(verdicts.first())?;
        let compared = self.compared(verdict.commit, over, gate);
        let here = place(over);
        let (standing, since) = match (compared, verdict.passed) {
            (Some((0, 0)), passed) => (
                if passed {
                    Standing::Shown
                } else {
                    Standing::Contrary
                },
                format!(
                    "no tracked or new file of {here}, or other input it declares, differs from \
                     that version"
                ),
            ),
            (Some((0, n)), _) => (
                Standing::Said,
                format!(
                    "nothing in {here} changed since, but {} it takes as input did",
                    count(n, "other file")
                ),
            ),
            (Some((n, _)), _) => (
                Standing::Said,
                format!("{} of {here} changed since", count(n, "file")),
            ),
            (None, _) => (
                Standing::Said,
                "this checkout does not have that version to compare".into(),
            ),
        };
        let mut says = format!(
            "gate {project} {} at {}",
            if verdict.passed { "passed" } else { "failed" },
            verdict.commit.get(..9).unwrap_or(verdict.commit),
        );
        if compared.is_some() && !self.built_on(verdict.commit) {
            says.push_str(", a version this checkout is not built on");
        }
        if verdict.elsewhere {
            says.push_str(", run on another device");
        }
        if verdict.at.is_none() {
            says.push_str(", at a time not recorded");
        }
        let mut says = format!("{says}; {since}");
        // An older run may be the one that judged these files. A newer one that said otherwise is
        // still told.
        let newer = verdicts
            .iter()
            .take_while(|v| v.cid != verdict.cid)
            .find(|v| v.passed != verdict.passed);
        if let Some(newer) = newer {
            let _ = write!(
                says,
                "; a newer run {} at {}, on other files or a version not held here",
                if newer.passed { "passed" } else { "failed" },
                newer.commit.get(..9).unwrap_or(newer.commit),
            );
        }
        Some(Run {
            standing,
            says,
            record: *verdict.cid,
            at: verdict.at.map(str::to_string),
        })
    }

    /// How many files of `over` changed since `commit`, and how many of the gate's other inputs.
    fn compared(&self, commit: &str, over: &str, gate: &Gate) -> Option<(usize, usize)> {
        let here = self.changed_since(commit, over)?;
        let elsewhere = if here == 0 {
            let taken = |path: &String| gate.takes(path);
            self.changed_where(commit, taken)?
        } else {
            0
        };
        Some((here, elsewhere))
    }

    /// Whether `commit`, already known to this checkout, is in its history.
    fn built_on(&self, commit: &str) -> bool {
        let args = ["merge-base", "--is-ancestor", commit, "HEAD"];
        process::run("git", &args, &self.scope.root).is_ok_and(|out| out.success)
    }

    /// How many files of `over` differ from `commit`, those not added yet included and those git
    /// is told to ignore left out. `None` when it cannot be compared.
    fn changed_since(&self, commit: &str, over: &str) -> Option<usize> {
        // A repository kept inside this one is listed by its own path, which may lie above `over`.
        self.changed_where(commit, |path| within(path, over) || within(over, path))
    }

    fn changed_where(&self, commit: &str, wanted: impl Fn(&String) -> bool) -> Option<usize> {
        let uncommitted = self.held.uncommitted.get_or_init(|| self.uncommitted());
        let mut committed = self.held.committed.borrow_mut();
        let committed = committed
            .entry(commit.to_string())
            .or_insert_with(|| self.committed_since(commit));
        let differ: BTreeSet<&String> = uncommitted
            .iter()
            .flatten()
            .chain(committed.iter().flatten())
            .filter(|path| wanted(path))
            .collect();
        (uncommitted.is_some() && committed.is_some()).then_some(differ.len())
    }

    fn committed_since(&self, commit: &str) -> Option<Vec<String>> {
        if commit.is_empty() || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let args = ["diff", "--name-only", "--no-renames", "-z", commit, "HEAD"];
        let out = process::run("git", &args, &self.scope.root).ok()?;
        out.success.then(|| listed(&out.stdout))
    }

    fn uncommitted(&self) -> Option<Vec<String>> {
        let args = [
            // Without this, looking rewrites the index.
            "--no-optional-locks",
            "status",
            "--porcelain=v1",
            // Output arrives trimmed, and an entry may start with a space. The branch comes first
            // and has none.
            "--branch",
            "-z",
            "--no-renames",
            "--untracked-files=all",
            "--ignore-submodules=none",
        ];
        let out = process::run("git", &args, &self.scope.root).ok()?;
        // After the branch, each entry is two letters and a space before the path.
        let entries = listed(&out.stdout);
        out.success.then(|| {
            entries
                .iter()
                .skip(1)
                .filter_map(|entry| entry.get(3..).map(str::to_string))
                .collect()
        })
    }

    // ---- what it needs, gives and withdraws

    fn needs(&self) -> Gathered {
        let path = join(&self.scope.rel, "build-manifest.json");
        if !self.scope.root.join(&path).is_file() {
            return Ok(SourceReading::nothing(
                "it has no build manifest to say what it needs",
            ));
        }
        let declared = &self.json(&path)?["dependsOn"];
        let needs = strings(declared);
        if !declared.is_null() && declared.as_array().map(Vec::len) != Some(needs.len()) {
            return Err(format!("{path}: `dependsOn` is not a list of names"));
        }
        if needs.is_empty() {
            return Ok(SourceReading::nothing(
                "its build manifest names nothing it depends on",
            ));
        }
        let line = self.file_line(Standing::Said, format!("needs {}", needs.join(", ")), &path)?;
        Ok(SourceReading::lines(vec![line]))
    }

    fn json(&self, path: &str) -> Result<serde_json::Value, String> {
        let bytes =
            std::fs::read(self.scope.root.join(path)).map_err(|e| format!("{path}: {e}"))?;
        serde_json::from_slice(&bytes).map_err(|e| format!("{path}: {e}"))
    }

    /// `(slug, mount, manifest path)` for each app bundle built from this scope.
    fn apps(&self) -> Result<Vec<(String, String, String)>, String> {
        let dir = self.scope.root.join(DOMAINS);
        if !dir.is_dir() {
            return Ok(Vec::new());
        }
        let mut manifests: Vec<String> = std::fs::read_dir(&dir)
            .map_err(text)?
            .filter_map(|entry| Some(entry.ok()?.file_name().to_string_lossy().into_owned()))
            .map(|name| format!("{DOMAINS}/{name}/manifest.json"))
            .filter(|path| self.scope.root.join(path).is_file())
            .collect();
        manifests.sort();
        let mut found = Vec::new();
        for path in manifests {
            for bundle in self.json(&path)?["bundles"]
                .as_array()
                .into_iter()
                .flatten()
            {
                let field = |key: &str| {
                    bundle[key]
                        .as_str()
                        .map(str::to_string)
                        .ok_or_else(|| format!("{path}: a bundle has no `{key}`"))
                };
                if within(&field("source")?, &self.scope.rel) {
                    found.push((field("slug")?, field("mount")?, path.clone()));
                }
            }
        }
        Ok(found)
    }

    fn bundles(&self) -> Gathered {
        let lines = self
            .apps()?
            .into_iter()
            .map(|(slug, mount, path)| {
                let says = format!("gives the app {slug}, opened at {mount}");
                self.file_line(Standing::Said, says, &path)
            })
            .collect::<Result<_, _>>()?;
        Ok(SourceReading::lines(lines))
    }

    fn offers(&mut self) -> Result<Vec<Offer>, String> {
        if self.held.offers.is_none() {
            let read = self.read_offers();
            self.held.offers = Some(read);
        }
        self.held.offers.clone().unwrap_or_else(|| Ok(Vec::new()))
    }

    fn read_offers(&mut self) -> Result<Vec<Offer>, String> {
        let mut offers = Vec::new();
        for path in self.files(&self.scope.rel, ".epr-meta/offers/*.offer.md")? {
            let doc = offer::load_offer(&self.scope.root, &path).map_err(text)?;
            let declared = doc.declaration();
            let cid = offer::offer_cid(&doc).map_err(text)?;
            let read = offer::offer_standing(&self.scope.ledger, declared, &cid);
            // An offer nobody recorded here is an ordinary absence. Anything else is a fault, and
            // is said as one.
            let state = match &read {
                Ok(standing) => Ok(standing.state),
                Err(_)
                    if !self
                        .records()?
                        .iter()
                        .any(|(on_record, _)| *on_record == cid) =>
                {
                    Err("whether it stands is not on record here".to_string())
                }
                Err(why) => Err(format!("whether it stands could not be read: {why}")),
            };
            let standing = read.ok();
            let terms = [
                (declared.terms.optional, "may be refused"),
                (declared.terms.withdrawable, "may be withdrawn"),
                (!declared.terms.exclusive, "binds nobody to it alone"),
            ];
            offers.push(Offer {
                cid,
                id: declared.id.clone(),
                receiver: declared.receiver.clone(),
                author: declared.author.clone(),
                terms: terms
                    .iter()
                    .filter_map(|(holds, words)| holds.then_some(*words))
                    .collect::<Vec<_>>()
                    .join(", "),
                state,
                withdrawn_by: match standing.as_ref().and_then(|s| s.withdrawn_by.as_ref()) {
                    Some(verdict) => {
                        let verdict = Cid::try_from(verdict.as_str()).map_err(text)?;
                        let whose = self
                            .records()?
                            .iter()
                            .find_map(|(cid, record)| match record {
                                FlowRecord::Event(e) if *cid == verdict => {
                                    Some(e.provider.0.clone())
                                }
                                _ => None,
                            });
                        Some((verdict, whose))
                    }
                    None => None,
                },
                approved_by: standing.and_then(|s| s.approval),
                path,
            });
        }
        Ok(offers)
    }

    fn offered(&mut self, source: Source) -> Gathered {
        let offers = self.offers()?;
        if offers.is_empty() {
            return Ok(SourceReading::nothing("it makes no offer"));
        }
        let mut lines = Vec::new();
        for o in &offers {
            let (record, says) = match source {
                Source::Revocation => match &o.withdrawn_by {
                    // The withdrawal is the word of whoever withdrew, not of whoever drafted.
                    Some((verdict, whose)) => {
                        let says = format!("offer {} was withdrawn", o.id);
                        let mut line = Line::new(Standing::Shown, says, *verdict);
                        line.author.clone_from(whose);
                        line.at = Some(LEDGER.into());
                        lines.push(line);
                        continue;
                    }
                    None => continue,
                },
                Source::OfferTerms => (o.cid, format!("offer {}: {}", o.id, o.terms)),
                _ => (o.cid, format!("offers {} to {}", o.id, o.receiver)),
            };
            let (standing, tail) = match (&o.state, &o.approved_by) {
                // A flow record carries no signature, so the approval is a name on this device's
                // record, and its address is where a reader can look.
                (Ok(OfferState::Active), Some(a)) => (
                    Standing::Shown,
                    format!(
                        " (approved by {}, {}; unsigned record {})",
                        a.approver, a.validated_at, a.verdict
                    ),
                ),
                (Ok(OfferState::Withdrawn), _) => (Standing::Contrary, " (withdrawn)".into()),
                (Err(why), _) => (Standing::Said, format!(" ({why})")),
                _ => (Standing::Said, " (proposed)".into()),
            };
            let mut line = Line::new(standing, says + &tail, record).at(&o.path);
            line.author = Some(o.author.clone());
            line.vouched_by = o
                .approved_by
                .iter()
                .filter_map(|a| vouch(&a.approver))
                .collect();
            lines.push(line);
        }
        if lines.is_empty() {
            return Ok(SourceReading::nothing(
                "none of its offers stands withdrawn",
            ));
        }
        Ok(SourceReading::lines(lines))
    }

    // ---- what this device does with it

    pub fn device(&mut self) -> Result<&DeviceView, String> {
        self.held
            .device
            .get_or_insert_with(device_view)
            .as_ref()
            .map_err(Clone::clone)
    }

    /// What this scope makes that a device can follow.
    pub fn makes(&mut self) -> Result<BTreeSet<Made>, String> {
        let (root, rel) = (self.scope.root.clone(), self.scope.rel.clone());
        let mut made: BTreeSet<Made> = self
            .apps()?
            .into_iter()
            .map(|(slug, _, _)| Made::App(slug))
            .collect();
        made.extend(built_here(&self.device()?.sources, &root, &rel));
        Ok(made)
    }

    fn followed(&mut self, source: Source) -> Gathered {
        let makes = self.makes()?;
        if makes.is_empty() {
            return Ok(SourceReading::nothing(
                "no record names anything it makes for a device to follow",
            ));
        }
        let device = self.device()?;
        let mut lines = Vec::new();
        for made in &makes {
            let name = made.name();
            let Some(found) = device.follow_of(made) else {
                continue;
            };
            let channel = &found.channel;
            let mut record = device.manifest;
            let (standing, says) = if source == Source::Follow {
                (
                    Standing::Shown,
                    format!(
                        "this device follows {channel} ({}); `epr device follow {channel} \
                         --unfollow` stops it",
                        found.mode
                    ),
                )
            } else {
                match &found.observed.applied {
                    Some(release) => {
                        // The device's manifest names the channel; the release is its own record.
                        record = Cid::try_from(release.as_str()).unwrap_or(record);
                        (
                            Standing::Shown,
                            format!(
                                "this device's current {name} is release {release}; a program \
                                 started earlier may still be an older one"
                            ),
                        )
                    }
                    None => (
                        Standing::Said,
                        format!(
                            "this device follows {channel}; which {name} it has is not observed"
                        ),
                    ),
                }
            };
            lines.push(Line::new(standing, says, record));
        }
        if lines.is_empty() {
            let names: Vec<String> = makes.iter().map(Made::name).collect();
            return Ok(SourceReading::nothing(format!(
                "this device does not follow {}",
                names.join(", ")
            )));
        }
        Ok(SourceReading::lines(lines))
    }

    // ---- who hears when it hurts, and who may change it

    fn bounds(&mut self) -> Gathered {
        let habits = self.own_habits()?;
        let ids: BTreeSet<String> = habits.into_iter().map(|h| h.id).collect();
        let mut lines = Vec::new();
        let mut any_heard = false;
        for (file, ceiling) in [
            (measures::default_measures(&self.scope.root), false),
            (measures::default_policies(&self.scope.root), true),
        ] {
            let Some(registry) = measures::Registry::open_optional(&file).map_err(text)? else {
                continue;
            };
            let path = file
                .strip_prefix(&self.scope.root)
                .unwrap_or(&file)
                .to_string_lossy()
                .into_owned();
            let bounds = if ceiling {
                registry.ceiling_bounds()
            } else {
                registry.lens_bounds()
            };
            for bound in bounds.into_iter().filter(|b| !b.retired()) {
                let Some(concern) = bound.concern.as_ref().filter(|c| ids.contains(*c)) else {
                    continue;
                };
                let limit = match (bound.hard, bound.soft) {
                    (Some(hard), _) => format!("limit {hard}"),
                    (None, Some(soft)) => format!("nudge at {soft}"),
                    (None, None) => "no limit".into(),
                };
                let unit = bound.unit.as_deref().unwrap_or("unit not declared");
                any_heard |= bound.dispatch_agent.is_some();
                let heard = match &bound.dispatch_agent {
                    Some(agent) => format!("a breach is handed to {agent}"),
                    None => "its row names nobody to hand a breach to".into(),
                };
                let says = format!("{concern}: {} has {limit} ({unit}); {heard}", bound.bare_id);
                lines.push(self.file_line(Standing::Said, says, &path)?);
            }
        }
        Ok(if lines.is_empty() {
            SourceReading::nothing("no declared limit names one of its promises")
        } else if !any_heard {
            // A limit nobody hears is not an answer to who hears.
            SourceReading::nothing(format!(
                "{} for its promises, and none names who a breach is handed to",
                match lines.len() {
                    1 => "1 limit is declared".to_string(),
                    n => format!("{n} limits are declared"),
                }
            ))
        } else {
            SourceReading::lines(lines)
        })
    }

    fn corrections(&mut self) -> Gathered {
        let habits = self.own_habits()?;
        let index = closures::index(&self.records()?);
        let offers = self.offers();
        let rel = &self.scope.rel;
        let mut lines = Vec::new();
        for open in index.open() {
            let target = in_checkout(&open.target);
            let on_work = habits.iter().any(|h| within(target, &h.id));
            let on_offer = offers.iter().flatten().any(|o| o.cid.to_string() == target);
            if !(on_work || on_offer || within(target, rel)) {
                continue;
            }
            // Its words can describe a weakness nobody has mended, and a reading gets copied.
            let says = format!(
                "open correction on {}; `epr flow concerns --corrections` shows its words",
                open.target
            );
            let record = Cid::try_from(open.cid.as_str()).map_err(text)?;
            let mut line = Line::new(Standing::Contrary, says, record).at(LEDGER);
            line.as_of = Some(open.occurred_at.clone());
            lines.push(line);
        }
        if lines.is_empty() {
            offers?;
        }
        Ok(if lines.is_empty() {
            SourceReading::nothing("no open correction names its files, promises or offers")
        } else {
            SourceReading::lines(lines)
        })
    }

    fn rules(&self) -> Gathered {
        let mut lines = Vec::new();
        for record in self.cascade()? {
            let (Some(governance), Some(path)) = (&record.governance, &record.source.path) else {
                continue;
            };
            if governance.bindings.is_empty() {
                continue;
            }
            let path = path.as_path().to_string_lossy().into_owned();
            let owner = speaks_for(&path);
            let says = format!(
                "{} on changes, set for {}",
                count(governance.bindings.len(), "rule"),
                place(&owner)
            );
            let mut line = self.file_line(Standing::Said, says, &path)?;
            line.inherited_from = self.wider(&owner);
            lines.push(line);
        }
        Ok(SourceReading::lines(lines))
    }
}

/// A participant who vouched. A name the fold refuses (a role without its build, a key) vouches
/// for nothing, and the line's own words still say who it was.
fn vouch(name: impl AsRef<str>) -> Option<Steward> {
    Steward::named(name.as_ref()).ok()
}

/// A path as a glob that matches only itself.
fn literal(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for c in path.chars() {
        if matches!(c, '*' | '?' | '[' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// A note written from a linked worktree names the same file as one written from the main checkout.
fn in_checkout(target: &str) -> &str {
    target
        .strip_prefix(".worktrees/")
        .and_then(|rest| rest.split_once('/'))
        .map_or(target, |(_, path)| path)
}

/// The entries of a NUL-separated listing.
fn listed(out: &str) -> Vec<String> {
    out.split('\0')
        .filter(|entry| !entry.is_empty())
        .map(str::to_string)
        .collect()
}

fn join(rel: &str, name: &str) -> String {
    if rel.is_empty() {
        name.into()
    } else {
        format!("{rel}/{name}")
    }
}

fn strings(value: &serde_json::Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect()
}

fn invariant(atom: &str) -> String {
    let read = || {
        let (front, _) = atom.strip_prefix("---\n")?.split_once("\n---\n")?;
        let front: serde_yaml::Value = serde_yaml::from_str(front).ok()?;
        Some(first_sentence(front.get("invariant")?.as_str()?))
    };
    read().unwrap_or_else(|| "its invariant could not be read".into())
}

/// A check's command, without the note in brackets after it.
fn command(check: &str) -> &str {
    let bare = check.split(" (").next().unwrap_or(check).trim();
    bare.trim_matches('`')
}

/// A promise as its own file words it, and whose word its status is.
fn kept(habit: &HabitEntry, invariant: &str, seen: Option<Option<&Seen>>) -> (Standing, String) {
    let run = |seen: &Seen| {
        let records: Vec<String> = seen
            .runs
            .iter()
            .map(|r| match &r.at {
                Some(at) => format!("{} on {at}", r.record),
                None => r.record.to_string(),
            })
            .collect();
        format!("{} (recorded as {})", seen.told(), records.join(", "))
    };
    let (standing, why) = match (habit.status.as_str(), seen.flatten()) {
        ("red", _) => (
            Standing::Contrary,
            "; its file marks it red: broken, or not proven yet".into(),
        ),
        (_, Some(seen)) if seen.standing == Standing::Contrary => {
            (Standing::Contrary, format!("; {}", run(seen)))
        }
        ("green", Some(seen)) => (
            Standing::Shown,
            format!("; its file marks it green, and {}", run(seen)),
        ),
        ("green", None) => (
            Standing::Said,
            format!(
                "; its file marks it green, which is its author's word{}",
                if seen.is_none() {
                    ", and the runs this device holds could not be read"
                } else {
                    ""
                }
            ),
        ),
        ("unwired", _) => (
            Standing::Said,
            "; its file marks it unwired: nothing shows yet whether it is kept".into(),
        ),
        _ => (Standing::Said, String::new()),
    };
    (standing, format!("{}: {invariant}{why}", habit.id))
}

/// What is known of a promise's checks: seen to pass, seen to fail, not seen, or (`None`) not
/// looked for because the runs could not be read.
fn checked(habit: &HabitEntry, seen: Option<Option<&Seen>>) -> (Standing, String) {
    let Some(first) = habit.checks.first() else {
        return (Standing::Said, format!("{}: nothing checks it", habit.id));
    };
    let (standing, how) = match seen {
        Some(Some(seen)) => (seen.standing, seen.told()),
        Some(None) => (
            Standing::Said,
            "this device's records do not show them all passing on these files".into(),
        ),
        None => (
            Standing::Said,
            "the runs this device holds could not be read".into(),
        ),
    };
    let checks = count(habit.checks.len(), "check");
    let bare = command(first);
    let cut = if first.trim().trim_matches('`') == bare {
        ""
    } else {
        " …"
    };
    let says = format!("{}: {checks}, first `{bare}`{cut}; {how}", habit.id);
    (standing, says)
}

/// The date of the newest `DELTA <date>` entry in a habit's evidence ledger.
fn last_delta(atom: &str) -> Option<String> {
    atom.lines()
        .filter_map(|line| {
            line.trim_start_matches(['-', '*', ' '])
                .strip_prefix("DELTA ")
        })
        .filter_map(|rest| rest.get(..10))
        .filter(|date| {
            date.bytes().enumerate().all(|(i, b)| match i {
                4 | 7 => b == b'-',
                _ => b.is_ascii_digit(),
            })
        })
        .max()
        .map(str::to_string)
}

fn device_view() -> Result<DeviceView, String> {
    let manifest = crate::device::declaration::store(None, None, None)?
        .read()
        .map_err(text)?;
    let observation =
        elohim_device_runtime::manifest_store::observe_local(&manifest).map_err(text)?;
    let applied: BTreeMap<String, String> = observation
        .follows
        .into_iter()
        .filter_map(|f| Some((f.channel, f.applied_release?)))
        .collect();
    let follows = manifest
        .follows
        .iter()
        .map(|f| {
            let observed = Observed {
                chosen: f.pin.clone(),
                applied: applied.get(&f.channel).cloned(),
            };
            Followed {
                channel: f.channel.clone(),
                mode: f.mode.label(),
                observed,
            }
        })
        .collect();
    let mut sources = Vec::new();
    for (tool, spec) in &manifest.tools {
        let source = serde_json::to_value(&spec.source).map_err(text)?;
        let dir = source["path"].as_str().map(str::to_string).or_else(|| {
            let manifest = source["manifest"].as_str()?;
            Path::new(manifest)
                .parent()
                .map(|dir| dir.to_string_lossy().into_owned())
        });
        if let Some(dir) = dir {
            sources.push((tool.clone(), dir));
        }
    }
    let manifest_cid = manifest.cid().map_err(text)?;
    Ok(DeviceView {
        manifest: Cid::try_from(manifest_cid.as_str()).map_err(text)?,
        follows,
        sources,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scope_ends_at_a_path_boundary() {
        assert!(within("app/lamad", "app/lamad"));
        assert!(within("app/lamad/src", "app/lamad"));
        assert!(within("anything", ""));
        assert!(!within("app/lamad-v1", "app/lamad"));
        assert!(!within("app", "app/lamad"));
    }

    #[test]
    fn a_devices_tools_are_not_taken_for_what_it_reads_about() {
        let here = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(here.path().join("tools/epr")).unwrap();
        let sources = [
            ("epr".to_string(), "tools/epr".to_string()),
            ("brit".to_string(), "elsewhere/brit".to_string()),
        ];
        let made = |rel| built_here(&sources, here.path(), rel);
        assert_eq!(made(""), BTreeSet::from([Made::Bin("epr".into())]));
        assert!(made("apps").is_empty());
    }

    #[test]
    fn a_check_names_a_directory_only_whole() {
        assert!(names(
            "cargo test --manifest-path elohim/ark/Cargo.toml",
            "elohim/ark"
        ));
        assert!(names("elohim/ark", "elohim/ark"));
        assert!(!names("elohim/ark-tools/x", "elohim/ark"));
        assert!(!names("old/elohim/ark/x", "elohim/ark"));
        assert!(!names("anything", ""));
    }

    #[test]
    fn an_epr_meta_record_speaks_for_its_directory() {
        assert_eq!(speaks_for("app/lamad/.epr-meta"), "app/lamad");
        assert_eq!(speaks_for("a/b/.epr-meta/x.habit.md"), "a/b");
        assert_eq!(speaks_for(".epr-meta/manifest.md"), "");
    }

    #[test]
    fn the_newest_dated_delta_wins_and_prose_is_not_a_date() {
        let atom = "DELTA 2026-01-02 (born)\n- DELTA 2026-03-04: x\nDELTA soonish it\n";
        assert_eq!(last_delta(atom).as_deref(), Some("2026-03-04"));
        assert_eq!(last_delta("no ledger"), None);
    }
}
