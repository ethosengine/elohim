//! Gathering what this device holds about one directory, one source at a time.
//!
//! Every function here is a read of records that already have an owner: habit atoms, offers, the
//! flow ledger, the device's own manifest. None is a second parser of them; each asks the reader
//! that owns the record. A source that cannot be read says so ([`SourceReading::Unread`]) and never
//! turns into "nothing there".

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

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
    at: &'a str,
    commit: &'a str,
    passed: bool,
    elsewhere: bool,
}

/// What the recorded runs of one gate say about the files that are here.
struct Run {
    standing: Standing,
    says: String,
    record: Cid,
    at: String,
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
        Some(Self {
            cid,
            at: slot(event, "env:observedAt=")?,
            commit: slot(event, "env:commit=")?,
            passed: slot(event, "env:success=") == Some("true"),
            elsewhere: event.classified_as.iter().any(|s| s.starts_with("via:")),
        })
    }
}

/// The records a reading needs more than once, each read at most once.
#[derive(Default)]
struct Held {
    habits: Option<Result<Vec<HabitEntry>, String>>,
    records: Option<Result<Vec<(Cid, FlowRecord)>, String>>,
    device: Option<Result<DeviceView, String>>,
    offers: Option<Result<Vec<Offer>, String>>,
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
    approved_by: Option<(String, &'static str)>,
    withdrawn_by: Option<String>,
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

    /// Look at each source once. A failure is that source's answer, never the reading's.
    pub fn gather(&mut self, sources: &BTreeSet<Source>) -> Evidence {
        sources
            .iter()
            .map(|&s| (s, self.source(s).unwrap_or_else(SourceReading::Unread)))
            .collect()
    }

    fn source(&mut self, source: Source) -> Gathered {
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

    fn tracked(&self, tail: &str) -> Result<Vec<String>, String> {
        let spec = if self.scope.rel.is_empty() {
            format!(":(glob)**/{tail}")
        } else {
            format!(":(glob){}/**/{tail}", self.scope.rel)
        };
        let args = ["ls-files", "-co", "--exclude-standard", "--", &spec];
        let out = process::run("git", &args, &self.scope.root).map_err(text)?;
        if !out.success {
            return Err(format!("git could not list files: {}", out.stderr.trim()));
        }
        let mut found: Vec<String> = out.stdout.lines().map(str::to_string).collect();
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
        // The sponsorship chain is read beside the declaration it stands on, so both come from
        // the checkout that holds the affiliations.
        let home = &self.scope.ledger;
        if source == Source::Steward && !home.join(AFFILIATIONS).is_file() {
            return Err(format!("{} holds no affiliations", home.display()));
        }
        let found = offer::tending_collective(home, &self.scope.rel).map_err(text)?;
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
                    line.author = Some(steward.member.clone());
                    line.vouched_by = steward.sponsor.iter().filter_map(vouch).collect();
                    line.as_of = Some(steward.since.clone());
                    line.inherited_from = self.wider(&owner);
                    lines.push(line);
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
        Ok(said.join("; "))
    }

    fn promises(&mut self, source: Source) -> Gathered {
        let habits = self.own_habits()?;
        if habits.is_empty() {
            return Ok(SourceReading::nothing(self.others_promises()?));
        }
        // An unreadable ledger leaves every check unseen, which is what each line then says.
        let records = self.records().unwrap_or_default();
        let gates = self.covering_gates().map(|(p, _)| p).unwrap_or_default();
        let mut lines = Vec::new();
        for habit in habits {
            let path = habit
                .source
                .clone()
                .ok_or_else(|| format!("habit {} names no atom", habit.id))?;
            let atom = std::fs::read_to_string(self.scope.root.join(&path))
                .map_err(|e| format!("{path}: {e}"))?;
            let seen = self.checks_seen(&habit.checks, &gates, &records);
            let (standing, mut says) = if source == Source::Habits {
                kept(&habit, &invariant(&atom), seen)
            } else {
                checked(&habit, seen)
            };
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
    /// ledger keeps gate runs, so only a check that is exactly one gate covering this scope can be
    /// seen; a status word in the promise's own file is not a sighting.
    fn checks_seen(
        &self,
        checks: &[String],
        gates: &[String],
        records: &[(Cid, FlowRecord)],
    ) -> Option<Standing> {
        let mut all_passed = !checks.is_empty();
        for check in checks {
            let run = command(check)
                .strip_prefix("just gate ")
                .filter(|project| gates.iter().any(|g| g == project))
                .and_then(|project| self.run_of(records, project));
            match run.map(|r| r.standing) {
                Some(Standing::Contrary) => return Some(Standing::Contrary),
                Some(Standing::Shown) => {}
                Some(Standing::Said) | None => all_passed = false,
            }
        }
        all_passed.then_some(Standing::Shown)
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

    fn records(&mut self) -> Result<Vec<(Cid, FlowRecord)>, String> {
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
                ledger_view::read_records(ledger).map_err(text)
            })
            .clone()
    }

    /// The gate projects that cover this scope, and the manifest that declares them.
    fn covering_gates(&self) -> Option<(Vec<String>, String)> {
        let probe = format!("{}/x", self.scope.rel);
        let view = registers::gate_for_path(&self.scope.root, probe.trim_start_matches('/'))?;
        let projects = match view.project {
            Some(project) => vec![project],
            None => view.ambiguous,
        };
        Some((projects, view.manifest))
    }

    fn gate(&mut self) -> Gathered {
        let Some((projects, manifest)) = self.covering_gates() else {
            return Ok(SourceReading::nothing("no gate covers it"));
        };
        let records = self.records()?;
        let mut lines = Vec::new();
        for project in projects {
            let Some(run) = self.run_of(&records, &project) else {
                let says = format!("gate {project}: no run on record");
                lines.push(self.file_line(Standing::Said, says, &manifest)?);
                continue;
            };
            let mut line = Line::new(run.standing, run.says, run.record);
            line.as_of = Some(run.at);
            lines.push(line);
        }
        Ok(SourceReading::lines(lines))
    }

    fn run_of(&self, records: &[(Cid, FlowRecord)], project: &str) -> Option<Run> {
        let mut verdicts: Vec<Verdict> = records
            .iter()
            .filter_map(|(cid, record)| match record {
                FlowRecord::Event(e) => Verdict::of(cid, e, project),
                _ => None,
            })
            .collect();
        verdicts.sort_by(|a, b| b.at.cmp(a.at));
        verdicts.truncate(VERDICTS_COMPARED);
        // The newest run speaks, unless an earlier one judged exactly what is here now.
        let compared: Vec<Option<usize>> = verdicts
            .iter()
            .map(|v| self.changed_since(v.commit))
            .collect();
        let pick = compared.iter().position(|n| *n == Some(0)).unwrap_or(0);
        let verdict = verdicts.get(pick)?;
        let here = place(&self.scope.rel);
        let (standing, since) = match (compared[pick], verdict.passed) {
            (Some(0), passed) => (
                if passed {
                    Standing::Shown
                } else {
                    Standing::Contrary
                },
                format!("no file of {here} differs from that version"),
            ),
            (Some(n), _) => (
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
        if compared[pick].is_some() && !self.built_on(verdict.commit) {
            says.push_str(", a version this checkout is not built on");
        }
        if verdict.elsewhere {
            says.push_str(", run on another device");
        }
        Some(Run {
            standing,
            says: format!("{says}; {since}"),
            record: *verdict.cid,
            at: verdict.at.to_string(),
        })
    }

    /// Whether `commit`, already known to this checkout, is in its history.
    fn built_on(&self, commit: &str) -> bool {
        let args = ["merge-base", "--is-ancestor", commit, "HEAD"];
        process::run("git", &args, &self.scope.root).is_ok_and(|out| out.success)
    }

    /// Tracked files under the scope that differ from `commit`. `None` when it cannot be compared.
    fn changed_since(&self, commit: &str) -> Option<usize> {
        if commit.is_empty() || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let here = if self.scope.rel.is_empty() {
            "."
        } else {
            &self.scope.rel
        };
        let args = ["diff", "--name-only", commit, "--", here];
        let out = process::run("git", &args, &self.scope.root).ok()?;
        out.success
            .then(|| out.stdout.lines().filter(|l| !l.is_empty()).count())
    }

    // ---- what it needs, gives and withdraws

    fn needs(&self) -> Gathered {
        let path = join(&self.scope.rel, "build-manifest.json");
        if !self.scope.root.join(&path).is_file() {
            return Ok(SourceReading::nothing("it declares nothing it needs"));
        }
        let needs = strings(&self.json(&path)?["dependsOn"]);
        if needs.is_empty() {
            return Ok(SourceReading::nothing("it declares nothing it needs"));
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
        for path in self.tracked(".epr-meta/offers/*.offer.md")? {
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
                withdrawn_by: standing.as_ref().and_then(|s| s.withdrawn_by.clone()),
                approved_by: standing
                    .and_then(|s| s.approval)
                    .map(|a| (a.approver, a.validated_at)),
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
                    Some(verdict) => (
                        Cid::try_from(verdict.as_str()).map_err(text)?,
                        format!("offer {} was withdrawn", o.id),
                    ),
                    None => continue,
                },
                Source::OfferTerms => (o.cid, format!("offer {}: {}", o.id, o.terms)),
                _ => (o.cid, format!("offers {} to {}", o.id, o.receiver)),
            };
            let (standing, tail) = match (&o.state, &o.approved_by) {
                _ if source == Source::Revocation => (Standing::Shown, String::new()),
                (Ok(OfferState::Active), Some((who, at))) => {
                    (Standing::Shown, format!(" (approved by {who}, {at})"))
                }
                (Ok(OfferState::Withdrawn), _) => (Standing::Contrary, " (withdrawn)".into()),
                (Err(why), _) => (Standing::Said, format!(" ({why})")),
                _ => (Standing::Said, " (proposed)".into()),
            };
            let mut line = Line::new(standing, says + &tail, record).at(&o.path);
            line.author = Some(o.author.clone());
            line.vouched_by = o
                .approved_by
                .iter()
                .filter_map(|(who, _)| vouch(who))
                .collect();
            lines.push(line);
        }
        if lines.is_empty() {
            return Ok(SourceReading::nothing("nothing it offered was withdrawn"));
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
            return Ok(SourceReading::nothing("it makes nothing a device follows"));
        }
        let device = self.device()?;
        let mut lines = Vec::new();
        for made in &makes {
            let name = made.name();
            let Some(found) = device.follow_of(made) else {
                continue;
            };
            let channel = &found.channel;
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
                match &found.observed.running {
                    Some(release) => (
                        Standing::Shown,
                        format!("this device runs {name} at {release}"),
                    ),
                    None => (
                        Standing::Said,
                        format!(
                            "this device follows {channel}; which {name} it runs is not observed"
                        ),
                    ),
                }
            };
            lines.push(Line::new(standing, says, device.manifest));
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
                let says = format!(
                    "{concern}: {} has {limit} ({unit}); nobody is named to hear it",
                    bound.bare_id
                );
                lines.push(self.file_line(Standing::Said, says, &path)?);
            }
        }
        Ok(if lines.is_empty() {
            SourceReading::nothing("no declared limit names one of its promises")
        } else {
            SourceReading::lines(lines)
        })
    }

    fn corrections(&mut self) -> Gathered {
        let habits = self.own_habits()?;
        let index = closures::index(&self.records()?);
        let rel = &self.scope.rel;
        let mut lines = Vec::new();
        for open in index.open() {
            let on_work = habits.iter().any(|h| within(&open.target, &h.id));
            if !(on_work || within(&open.target, rel)) {
                continue;
            }
            let says = format!("open correction on {}: {}", open.target, open.reason);
            let record = Cid::try_from(open.cid.as_str()).map_err(text)?;
            let mut line = Line::new(Standing::Contrary, says, record);
            line.as_of = Some(open.occurred_at.clone());
            lines.push(line);
        }
        Ok(if lines.is_empty() {
            SourceReading::nothing("no correction is waiting on it")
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
fn kept(habit: &HabitEntry, invariant: &str, seen: Option<Standing>) -> (Standing, String) {
    let (standing, why) = match (habit.status.as_str(), seen) {
        ("red", _) => (
            Standing::Contrary,
            " (its file marks it red: broken, or not proven yet)",
        ),
        (_, Some(Standing::Contrary)) => (
            Standing::Contrary,
            " (one of its checks failed on these files)",
        ),
        ("green", Some(Standing::Shown)) => (
            Standing::Shown,
            " (its file marks it green, and its checks passed on these files)",
        ),
        ("green", _) => (
            Standing::Said,
            " (its file marks it green; that is its author's word)",
        ),
        _ => (Standing::Said, ""),
    };
    (standing, format!("{}: {invariant}{why}", habit.id))
}

/// What is known of a promise's checks: seen to pass, seen to fail, or not seen.
fn checked(habit: &HabitEntry, seen: Option<Standing>) -> (Standing, String) {
    let Some(first) = habit.checks.first() else {
        return (Standing::Said, format!("{}: nothing checks it", habit.id));
    };
    let (standing, how) = match seen {
        Some(Standing::Shown) => (Standing::Shown, "passed on these files"),
        Some(Standing::Contrary) => (Standing::Contrary, "at least one failed on these files"),
        Some(Standing::Said) | None => (
            Standing::Said,
            "this device's records do not show them all passing on these files",
        ),
    };
    let checks = count(habit.checks.len(), "check");
    let says = format!("{}: {checks}, first `{}`; {how}", habit.id, command(first));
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
    let running: BTreeMap<String, String> = observation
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
                running: running.get(&f.channel).cloned(),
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
