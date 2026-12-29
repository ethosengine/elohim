//! A reading is derived from a frozen scope. It never writes a verdict or credits delivery.
use super::{stations, FlowError, FlowResult, Query, View};
use crate::flow::{self, gaps, measures};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

const LENS: &str = "planning-convergence@1";
const PINS: [&str; 3] = [
    "planning-structural-coverage@1",
    "planning-scope-fidelity@1",
    "planning-progress-legibility@1",
];

fn cid(bytes: &[u8]) -> String {
    eprfs_core::BlobCid::compute_raw(bytes).as_cid().to_string()
}

pub(super) fn method(root: &Path) -> FlowResult<Value> {
    let file = measures::default_measures(root);
    let registry = measures::Registry::open(&file)?;
    let lens = registry.pinned_row("lenses", LENS)?;
    let mut rows = Vec::new();
    for pin in PINS {
        let row = registry.pinned_row("measures", pin)?;
        if row["default-authority"].as_str() != Some("observation")
            || row["status"].as_str() != Some("active")
        {
            return Err(FlowError::InvalidArguments(format!(
                "missing active observation {pin}"
            )));
        }
        rows.push(row);
    }
    if lens["binding"].as_str() != Some("observation")
        || lens["status"].as_str() != Some("active")
        || serde_json::to_value(&lens["consumes"])? != json!(PINS)
    {
        return Err(FlowError::InvalidArguments(
            "planning lens unavailable or incompatible".into(),
        ));
    }
    Ok(
        json!({"id":LENS,"measures":PINS,"cid":cid(&serde_json::to_vec(&(lens,rows))?),"registryCid":registry.bytes_cid}),
    )
}

// Only the published comparison in a planning report can be read here. No private
// reader logs, journals, shift directories or arbitrary paths from document text.
fn governed(root: &Path, path: &str, report: bool) -> Option<String> {
    let permitted = if report {
        path.starts_with("genesis/docs/superpowers/sprints/") && path.ends_with(".json")
    } else {
        path.ends_with(".md")
            && (path.starts_with("genesis/docs/")
                || path.starts_with("genesis/data/timeline/")
                || (path.contains("/.epr-meta/") && path.ends_with(".habit.md")))
    };
    if !permitted {
        return None;
    }
    confined_text(root, path)
}

fn confined_text(root: &Path, path: &str) -> Option<String> {
    let rel = Path::new(path);
    if !rel
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_)))
    {
        return None;
    }
    let root = root.canonicalize().ok()?;
    let target = root.join(rel);
    let file = flow::confine_under(&root, &target).ok()?;
    if file != target || target.canonicalize().ok()? != target {
        return None;
    }
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > 2_097_152 {
        return None;
    }
    std::fs::read_to_string(file).ok()
}

// Only explicit scenario links participate in locating a meaning. They never
// broaden the Markdown sources accepted in a published planning review.
fn linked_scenarios<'a>(
    root: &'a Path,
    fm: &'a flow::Frontmatter,
) -> impl Iterator<Item = String> + 'a {
    let key = "relatedNodeIds";
    fm.list(key)
        .iter()
        .map(String::as_str)
        .chain(fm.get(key))
        .filter(|p| p.starts_with("genesis/a2o/features/") && p.ends_with(".feature"))
        .take(32)
        .filter_map(|path| confined_text(root, path))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Comparison {
    method_cid: String,
    scope_cid: String,
    sources: BTreeMap<String, String>,
    forward: Vec<Assertion>,
    reverse: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    counterexamples: Vec<String>,
    #[serde(default)]
    missing_dependencies: Vec<String>,
    #[serde(default)]
    decisions: Vec<String>,
    #[serde(default)]
    meaning_cid: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Assertion {
    id: String,
    source: String,
    passage: String,
    disposition: String,
    home: String,
    reason: String,
    #[serde(default)]
    decision: Option<String>,
    #[serde(default)]
    residual: Option<String>,
    #[serde(default)]
    survivor: Option<String>,
    #[serde(default)]
    next: Option<String>,
    #[serde(default)]
    lines: Vec<usize>,
    #[serde(default)]
    predicates: Vec<String>,
}

#[derive(Default)]
struct Assessment {
    homes: BTreeSet<String>,
    obligations: BTreeSet<String>,
    stations: BTreeSet<String>,
    reconciled: usize,
    outcomes: BTreeMap<String, bool>,
    work: BTreeMap<String, Option<String>>,
    assertions: Option<usize>,
    problems: BTreeSet<String>,
    decisions: BTreeSet<String>,
    missing: BTreeSet<String>,
    review: Option<String>,
    review_linked: bool,
    scope: String,
    meaning: Option<Value>,
    candidate_lines: BTreeSet<usize>,
    candidates: usize,
    marked: usize,
}
impl Assessment {
    fn status(&self) -> &'static str {
        if !self.review_linked && self.review.is_none() {
            "unreviewed"
        } else if self.assertions.is_none() {
            "unknown"
        } else if self.problems.is_empty() && self.missing.is_empty() && self.decisions.is_empty() {
            "reviewed"
        } else {
            "partial"
        }
    }
    fn advice(&self) -> Vec<&'static str> {
        let mut result = vec![];
        if !self.problems.is_empty() {
            result.push("reconciliation needed");
        }
        if !self.decisions.is_empty() {
            result.push("decision needed");
        }
        if !self.missing.is_empty() || self.assertions.is_none() {
            result.push("insufficient evidence");
        }
        if result.is_empty() {
            result.push("ready for review");
        }
        result
    }
    fn compare(&mut self, root: &Path, comparison: Comparison, original: Option<(&str, &str)>) {
        let c = comparison;
        let mut sources = BTreeMap::<String, String>::new();
        if c.sources.is_empty() || c.sources.len() > 64 || c.forward.is_empty() {
            self.missing
                .insert("Require 1–64 pinned sources and the original assertions".into());
            return;
        }
        for (path, pin) in &c.sources {
            let source = if let Some((_, rev)) = original.filter(|(plan, _)| *plan == path.as_str())
            {
                // The plan may have changed in place. Read its pinned historical bytes,
                // never replace them with the current checklist.
                flow::project::git_show(root, &format!("{rev}:{path}"))
            } else {
                governed(root, path, false)
            };
            let Some(text) = source.filter(|t| t.len() <= 2_097_152 && cid(t.as_bytes()) == *pin)
            else {
                self.missing
                    .insert(format!("Recheck missing or changed source {path}"));
                return;
            };
            sources.insert(path.clone(), text);
        }
        let mut ids = BTreeMap::new();
        for a in &c.forward {
            if a.id.trim().is_empty()
                || ids.insert(&a.id, a).is_some()
                || a.passage.trim().is_empty()
                || !sources
                    .get(&a.source)
                    .is_some_and(|t| t.contains(&a.passage))
            {
                self.missing.insert(format!(
                    "Resolve original assertion {} against the pinned passage",
                    a.id
                ));
                return;
            }
        }
        if let Some((plan, _)) = original {
            if let Some(text) = sources.get(plan) {
                for item in gaps::decompose(&gaps::slug_for(Path::new(plan)), text, vec![]).items {
                    let line = text.lines().nth(item.line - 1).unwrap_or_default().trim();
                    if !c.forward.iter().any(|a| {
                        a.source == plan
                            && a.passage
                                .lines()
                                .any(|p| p.trim() == line || p.trim() == item.text)
                    }) {
                        self.problems.insert(format!(
                            "Missing original candidate at {plan}:{}",
                            item.line
                        ));
                    }
                }
            }
        }
        let trace_lines: BTreeSet<_> = c
            .forward
            .iter()
            .flat_map(|a| a.lines.iter().copied())
            .collect();
        for line in self.candidate_lines.symmetric_difference(&trace_lines) {
            self.problems
                .insert(format!("Check candidate correspondence at line {line}"));
        }
        self.assertions = Some(ids.len());
        self.problems.extend(
            c.counterexamples
                .iter()
                .map(|e| format!("Counterexample: {e}")),
        );
        self.problems.extend(
            c.missing_dependencies
                .iter()
                .map(|e| format!("Missing prerequisite: {e}")),
        );
        self.decisions.extend(c.decisions);
        let mut homes = self.stations.clone();
        if c.forward.iter().any(|a| a.home.starts_with("backlog:")) {
            match flow::backlog::files(root) {
                Ok(files) => {
                    for a in &c.forward {
                        if super::relations::placement(&files, "plan", &a.home)
                            .is_ok_and(|e| e["health"] == "verified")
                        {
                            homes.insert(a.home.clone());
                        }
                    }
                }
                Err(_) => {
                    self.missing.insert("Backlog could not be read".into());
                }
            }
        }
        let mut reverse = BTreeMap::<&str, BTreeSet<&str>>::new();
        for a in &c.forward {
            let authorized = a
                .decision
                .as_ref()
                .is_some_and(|d| !d.trim().is_empty() && sources.values().any(|t| t.contains(d)));
            let placed = match a.disposition.as_str() {
                "mapped" | "duplicate" | "subsumed" | "partial" => homes.contains(&a.home),
                "deferred" => a.home.starts_with("backlog:") && homes.contains(&a.home),
                "reference" | "retired" | "superseded" => {
                    if !authorized {
                        self.decisions
                            .insert(format!("{} needs an evidenced disposition", a.id));
                    }
                    authorized && (sources.contains_key(&a.home) || homes.contains(&a.home))
                }
                "contested" | "abandoned" => {
                    self.decisions
                        .insert(format!("Review {} with its owner", a.id));
                    false
                }
                _ => false,
            };
            // A shared station does not collapse distinct promises. Only an explicit
            // duplicate may reuse the surviving assertion's source identity.
            let survivor = a
                .survivor
                .as_ref()
                .and_then(|s| ids.get(s).copied())
                .filter(|s| s.disposition != "duplicate" && s.home == a.home && s.id != a.id);
            let placed = placed && (a.disposition != "duplicate" || survivor.is_some());
            let identity = |x: &Assertion| {
                cid(json!([c.sources[&x.source], x.passage])
                    .to_string()
                    .as_bytes())
            };
            let key = identity(if a.disposition == "duplicate" {
                survivor.unwrap_or(a)
            } else {
                a
            });
            self.obligations.insert(key.clone());
            if !matches!(
                a.disposition.as_str(),
                "duplicate" | "reference" | "retired" | "superseded"
            ) {
                let next = a.next.as_deref().is_some_and(|s| !s.trim().is_empty());
                let target = if placed && (!a.home.starts_with("backlog:") || next) {
                    Some(a.home.clone())
                } else {
                    self.missing
                        .insert(format!("Locate a next action for {}", a.id));
                    None
                };
                self.work.insert(key.clone(), target);
            }
            if placed {
                self.homes.insert(key);
            }
            let residual = a.disposition != "partial"
                || a.residual.as_ref().is_some_and(|r| {
                    r != &a.id
                        && ids.get(r).is_some_and(|other| {
                            // A residual needs its own accountable destination. Neither
                            // another partial nor an alias can discharge the remainder.
                            other.home != a.home
                                && homes.contains(&other.home)
                                && matches!(
                                    other.disposition.as_str(),
                                    "mapped" | "subsumed" | "deferred"
                                )
                                && (other.disposition != "deferred"
                                    || other.home.starts_with("backlog:"))
                                && !other.reason.trim().is_empty()
                                && c.reverse.get(&other.home).is_some_and(|v| v.contains(r))
                        })
                });
            reverse.entry(&a.home).or_default().insert(&a.id);
            let accounted = placed
                && residual
                && !a.reason.trim().is_empty()
                && c.reverse.get(&a.home).is_some_and(|v| v.contains(&a.id));
            let identity = identity(a);
            if self.outcomes.insert(identity, accounted).is_some() {
                self.problems
                    .insert(format!("Repeated source passage for {}", a.id));
            }
            if !accounted {
                self.problems.insert(format!(
                    "{} needs a surviving home, rationale, reverse trace or residual",
                    a.id
                ));
            } else {
                self.reconciled += 1;
            }
        }
        for (home, origins) in &c.reverse {
            let actual: BTreeSet<_> = origins.iter().map(String::as_str).collect();
            if reverse.get(home.as_str()) != Some(&actual) || actual.len() != origins.len() {
                self.problems
                    .insert(format!("Unsupported reverse trace for {home}"));
            }
        }
        for station in &self.stations {
            if !reverse.contains_key(station.as_str()) {
                self.problems
                    .insert(format!("No source or ruling for {station}"));
            }
        }
        if let Some(m) = &self.meaning {
            let mut outstanding = false;
            for k in ["leftOnly", "rightOnly"] {
                for term in m[k].as_object().into_iter().flat_map(|d| d.keys()) {
                    if !c
                        .forward
                        .iter()
                        .any(|a| a.predicates.contains(term) && homes.contains(&a.home))
                    {
                        outstanding = true;
                        self.problems
                            .insert(format!("Preserve unmatched condition {term}"));
                    }
                }
            }
            if !outstanding
                && matches!(
                    m["relation"].as_str(),
                    Some("narrower" | "broader" | "overlapping")
                )
            {
                self.problems
                    .remove("Keep unmatched conditions open. Compare the dated definitions");
            }
            if c.meaning_cid.as_deref() != m["proposalCid"].as_str()
                || m["sourcesLocated"] != json!([true, true])
            {
                self.missing
                    .insert("Review the current meaning comparison and both dated sources".into());
            }
        } else if c.meaning_cid.is_some() {
            self.missing
                .insert("Referenced meaning comparison is unavailable".into());
        }
    }
}

fn definition_summary(d: &Value) -> Value {
    json!({"term":d["term"],"scope":d["scope"],"sourceCid":d["sourceCid"]})
}

fn assess(
    root: &Path,
    path: &str,
    text: &str,
    declared: &stations::Declared,
    method: &Value,
    issues: usize,
    meaning: Option<&Value>,
) -> Assessment {
    let mut a = Assessment::default();
    let mut declarations = BTreeMap::new();
    let mut atoms = BTreeSet::new();
    for s in declared.shown_at(path) {
        if let Some(d) = &s.declaration {
            a.stations.insert(s.address.clone());
            declarations.insert(
                &s.address,
                (&s.intent, &s.wording, &d.spec_cid, &d.after, &d.satisfies),
            );
            atoms.insert(&d.atom);
            if d.uncommitted || d.verify.as_deref().is_none_or(|v| v.trim().is_empty()) {
                a.problems.insert(format!(
                    "{} needs a committed declaration and check",
                    s.address
                ));
            }
        }
    }
    a.scope = cid(json!([path, cid(text.as_bytes()), declarations])
        .to_string()
        .as_bytes());
    let references: BTreeSet<_> = declared
        .lines
        .iter()
        .filter(|l| l.path == path && l.class == stations::LineClass::Reference)
        .map(|l| l.line)
        .collect();
    let gaps = gaps::decompose(&gaps::slug_for(Path::new(path)), text, vec![]);
    for g in gaps.items.iter().filter(|g| !references.contains(&g.line)) {
        a.candidate_lines.insert(g.line);
        a.candidates += 1;
        a.marked += usize::from(g.state == gaps::GapState::Claimed);
    }
    if issues > 0 {
        a.problems
            .insert(format!("Inspect {issues} declaration or scope issues"));
    }
    let fm = flow::parse_frontmatter(text);
    if let Some(m) = meaning {
        let proposal = &m["proposal"];
        let mut located = [false; 2];
        let mut locate = |t: &str| {
            let pin = cid(t.as_bytes());
            for (i, side) in ["left", "right"].iter().enumerate() {
                let d = &proposal[*side];
                located[i] |=
                    d["sourceCid"] == pin && d["passage"].as_str().is_some_and(|p| t.contains(p));
            }
            located == [true, true]
        };
        if !locate(text) {
            atoms
                .into_iter()
                .filter_map(|atom| governed(root, atom, false))
                .chain(linked_scenarios(root, &fm))
                .any(|source| locate(&source));
        }
        if located != [true, true] {
            a.missing
                .insert("Locate both dated definitions before relying on this comparison".into());
        }
        let diff = &m["comparison"];
        if !proposal["evidence"]
            .as_array()
            .is_some_and(|v| !v.is_empty())
        {
            a.missing
                .insert("Check the supporting evidence for the meaning comparison".into());
        }
        if diff["leftToRight"] == "unresolved" {
            a.missing
                .insert("Identify a shared condition before comparing these promises".into());
        } else if diff["leftToRight"].is_string() && diff["leftToRight"] != "equivalent" {
            a.problems
                .insert("Keep unmatched conditions open. Compare the dated definitions".into());
        }
        if proposal["counterexamples"]
            .as_array()
            .is_some_and(|v| !v.is_empty())
            || diff["conflicts"].as_array().is_some_and(|v| !v.is_empty())
        {
            a.decisions
                .insert("Resolve the contested meaning with its stewards".into());
        }
        a.meaning = Some(
            json!({"proposalCid":m["proposalCid"],"sourcesLocated":located,"relation":diff["leftToRight"],
            "authority":"unverified","purpose":proposal["purpose"],"review":diff["review"],
            "left":definition_summary(&proposal["left"]),"right":definition_summary(&proposal["right"]),
            "unavailable":m["unavailable"],"peerHistory":m["peerHistory"],
            "shared":diff["shared"],"leftOnly":diff["leftOnly"],"rightOnly":diff["rightOnly"]}),
        );
    }
    let Some(report) = fm.get("planningReview") else {
        a.missing
            .insert("Obtain an independent two-way comparison of the original scope".into());
        if a.candidates > 0 {
            a.problems.insert(format!(
                "Inspect {} extracted candidates outside station references",
                a.candidates
            ));
        }
        return a;
    };
    a.review_linked = true;
    let Some(raw) = governed(root, report, true) else {
        a.missing
            .insert("Locate the published planning report".into());
        return a;
    };
    a.review = Some(cid(raw.as_bytes()));
    let value: Value = serde_json::from_str(&raw).unwrap_or_default();
    let p = &value["planning"];
    let Some(comparison) = serde_json::from_value::<Comparison>(p["comparison"].clone()).ok()
    else {
        a.missing
            .insert("The report has no readable structured comparison".into());
        return a;
    };
    let seat = |name: &str| {
        p["sessions"][name]
            .as_str()
            .unwrap_or("")
            .split("/generations/")
            .next()
            .unwrap_or("")
            .trim()
    };
    if !comparison.sources.contains_key(path)
        || !comparison.forward.iter().any(|a| a.source == path)
        || p["plan"] != path
        || comparison.scope_cid != a.scope
        || method["cid"] != comparison.method_cid
        || !p["sourceRevision"]
            .as_str()
            .is_some_and(|r| matches!(r.len(), 40 | 64) && r.bytes().all(|b| b.is_ascii_hexdigit()))
        || seat("reader").is_empty()
        || seat("implementer").is_empty()
        || seat("reader") == seat("implementer")
    {
        a.missing.insert(
            "Revalidate the scope, method, original revision and independent reader".into(),
        );
        return a;
    }
    a.compare(
        root,
        comparison,
        Some((path, p["sourceRevision"].as_str().unwrap_or_default())),
    );
    a
}

// Scheduled obligations follow the actual station fold. Unscheduled asks
// remain legible at the backlog rung only with an explicit next action.
fn work_progress(
    work: &BTreeMap<String, Option<String>>,
    observations: &BTreeMap<String, Value>,
    measured: bool,
) -> Value {
    if !measured {
        return Value::Null;
    }
    let count = work
        .values()
        .flatten()
        .filter(|home| {
            home.starts_with("backlog:")
                || observations.get(*home).is_some_and(|r| r["here"] == true)
        })
        .count();
    json!({"legibleHere":count,"total":work.len()})
}

fn legible(row: &Value, state: &str) -> bool {
    if row["unsupportedTick"] == true
        || row["regressed"] == true
        || !row["action"].is_string()
        || matches!(
            row["action"].as_str(),
            Some("revalidate" | "uncommitted" | "inspect")
        )
    {
        return false;
    }
    match row[state].as_str() {
        Some("no claim") => true,
        Some("claimed" | "fulfilled" | "accepted") => {
            row["commitment"].is_string() && row["device"] == row[state]
        }
        _ => false,
    }
}

pub(super) fn feature(
    root: &Path,
    path: &str,
    text: &str,
    declared: &stations::Declared,
    view: &View,
    q: &Query,
    report: &Value,
) -> FlowResult<Value> {
    let method = method(root)?;
    let issues = view
        .issues
        .iter()
        .filter(|s| !s.starts_with("No station references found."))
        .count();
    let mut a = assess(
        root,
        path,
        text,
        declared,
        &method,
        issues,
        view.meaning.as_ref(),
    );
    let review_status = a.status();
    let fidelity_challenges = a.problems.len();
    if let (Some(m), Some(native)) = (a.meaning.as_mut(), view.meaning.as_ref()) {
        let proposal = &native["proposal"];
        for key in ["shared", "leftOnly", "rightOnly"] {
            let terms = m[key]
                .as_object()
                .into_iter()
                .flat_map(|d| d.iter())
                .map(|(k, v)| json!({"predicate":k,"label":proposal["predicates"][k],"required":v}))
                .collect::<Vec<_>>();
            m[key] = q.page.slice(&terms);
        }
        let conflicts = native["comparison"]["conflicts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|k| {
                json!({"predicate":k, "label":proposal["predicates"][k],
                "left":proposal["left"]["requires"][k],"right":proposal["right"]["requires"][k]})
            })
            .collect::<Vec<_>>();
        m["conflicts"] = q.page.slice(&conflicts);
        for key in ["evidence", "counterexamples"] {
            m[key] = q.page.slice(
                proposal[key]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default(),
            );
        }
    }
    let mut local = 0;
    let mut household = 0;
    let mut basis = BTreeMap::new();
    let mut evidence = Vec::new();
    let complete =
        report["peerEvidence"] == "fresh disclosures only" && view.peer_warnings.is_empty();
    for row in &view.rows {
        let address = super::string(&row["address"]);
        if !a.stations.contains(&address) {
            continue;
        }
        let here = legible(row, "device");
        let shared = complete && legible(row, "household");
        local += usize::from(here);
        household += usize::from(shared);
        if !here {
            a.missing
                .insert(format!("Recheck state or missing evidence on {address}"));
        }
        if row["unsupportedTick"] == true || row["regressed"] == true {
            a.problems
                .insert(format!("Challenge unsupported progress on {address}"));
        }
        let e = json!({"address":address,"device":row["device"],"household":row["household"],"commitment":row["commitment"],
            "state":row["state"],"action":row["action"],"waiting":row["waiting"],"here":here,"shared":complete.then_some(shared)});
        basis.insert(address, e.clone());
        evidence.push(e);
    }
    if basis.len() != a.stations.len() || report["truncated"] == true {
        a.missing
            .insert("Station or dependency evidence is incomplete".into());
    }
    let obligations = work_progress(&a.work, &basis, a.assertions.is_some());
    let findings: Vec<_> = a
        .decisions
        .iter()
        .chain(&a.problems)
        .chain(&a.missing)
        .collect();
    Ok(
        json!({"version":LENS,"method":method,"scopeCid":a.scope,"authority":"advisory",
        "reviewCid":a.review,"reviewStatus":review_status,"reviewBasis":"reported independent comparison, not acceptance",
        "advice":a.advice(),"findings":q.page.slice(&findings),"meaning":a.meaning,
        "candidates":{"lines":q.explain.then(||q.page.slice(&a.candidate_lines.iter().collect::<Vec<_>>())),"extracted":a.candidates,"marked":a.marked,"declaredStations":a.stations.len()},
        "structural":{"covered":a.assertions.map(|_|a.homes.len()),"total":a.assertions.map(|_|a.obligations.len())},
        "fidelity":{"covered":a.assertions.map(|_|a.reconciled),"total":a.assertions,"challenges":fidelity_challenges,"decisions":a.decisions.len()},
        "progress":{"obligations":obligations,"total":a.stations.len(),"device":{"legible":local,"counts":view.summary["device"]},
            "household":{"legible":complete.then_some(household),"counts":view.summary["household"],"basis":if complete{"fresh disclosures only"}else{"inaccessible or incomplete"}},
            "evidenceCid":cid(&serde_json::to_vec(&(&basis,&view.summary))?),"peerBasisCid":view.summary["peerBasisCid"],
            "evidence":q.explain.then(||q.page.slice(&evidence))}}),
    )
}

#[derive(Default)]
pub(super) struct Population {
    reviews: BTreeMap<&'static str, usize>,
    obligations: BTreeSet<String>,
    homes: BTreeSet<String>,
    stations: BTreeSet<String>,
    candidates: usize,
    marked: usize,
    outcomes: BTreeMap<String, bool>,
    work: BTreeMap<String, Option<String>>,
    scopes: BTreeSet<String>,
    reviews_by_scope: BTreeMap<String, Option<String>>,
    by_kind: BTreeMap<String, BTreeMap<String, usize>>,
    unlinked: usize,
    mixed: usize,
    support: usize,
    plans: usize,
    specs: usize,
}
impl Population {
    pub(super) fn observe(
        &mut self,
        root: &Path,
        path: &str,
        text: &str,
        declared: &stations::Declared,
        method: &Value,
        issues: usize,
    ) -> Value {
        if super::support_file(path) {
            self.support += 1;
            return json!({"status":"support"});
        }
        if path.contains("/specs/") {
            self.specs += 1;
        } else {
            self.plans += 1;
        }
        let a = assess(
            root,
            path,
            text,
            declared,
            method,
            issues,
            flow::meaning::adjacent(root, path).as_ref(),
        );
        self.scopes.insert(a.scope.clone());
        self.reviews_by_scope
            .insert(a.scope.clone(), a.review.clone());
        let kind = if path.contains("/specs/") {
            "specs"
        } else {
            "plans"
        };
        let mapping = if a.stations.is_empty() {
            "noDirectStation"
        } else if a.candidates > 0 || issues > 0 {
            "mixed"
        } else {
            "referencesOnly"
        };
        *self
            .by_kind
            .entry(kind.into())
            .or_default()
            .entry(mapping.into())
            .or_default() += 1;
        *self.reviews.entry(a.status()).or_default() += 1;
        self.candidates += a.candidates;
        self.marked += a.marked;
        if a.stations.is_empty() {
            self.unlinked += 1;
        } else if a.candidates != 0 || issues > 0 {
            self.mixed += 1;
        }
        for (id, home) in &a.work {
            self.work
                .entry(id.clone())
                .and_modify(|v| {
                    if v != home {
                        *v = None;
                    }
                })
                .or_insert_with(|| home.clone());
        }
        for (key, covered) in &a.outcomes {
            self.outcomes
                .entry(key.clone())
                .and_modify(|v| *v &= *covered)
                .or_insert(*covered);
        }
        self.stations.extend(a.stations.iter().cloned());
        for o in &a.obligations {
            if self.obligations.insert(o.clone()) && a.homes.contains(o) {
                self.homes.insert(o.clone());
            }
            if !a.homes.contains(o) {
                self.homes.remove(o);
            }
        }
        json!({"status":a.status(),"scopeCid":a.scope,"reviewCid":a.review,"candidates":a.candidates,
            "marked":a.marked,"assertions":a.assertions,"declared":a.stations.len(),"concerns":a.problems.len(),"decisions":a.decisions.len()})
    }
    pub(super) fn finish(self, method: Value, view: Option<&View>) -> Value {
        let progress = view.map(|v|{
            let mut device=BTreeMap::new();
            let mut household=BTreeMap::new();
            let mut evidence=BTreeMap::new();
            let mut observations=BTreeMap::new();
            let mut here=0;
            let mut shared=0;
            let complete=v.summary["peerHeads"].as_u64().is_some_and(|n|n>0) && v.summary["peerHeads"]==v.summary["freshCompleteHeads"] && v.peer_warnings.is_empty();
            for row in &v.rows {
                let address=super::string(&row["address"]);
                if !self.stations.contains(&address) {continue;}
                *device.entry(super::string(&row["device"])).or_insert(0usize)+=1;
                *household.entry(super::string(&row["household"])).or_insert(0usize)+=1;
                here+=usize::from(legible(row,"device"));
                shared+=usize::from(legible(row,"household"));
                observations.insert(address.clone(),json!({"here":legible(row,"device")}));
                evidence.insert(address,row);
            }
            json!({"obligations":work_progress(&self.work,&observations,!self.outcomes.is_empty()),"device":{"counts":device,"legible":here},"household":{"counts":household,"legible":complete.then_some(shared),"complete":complete},
                "observer":v.summary["observer"],"total":self.stations.len(),"unseen":self.stations.len().saturating_sub(evidence.len()),
                "basis":"Distinct stations across the selected documents, including challenged ticks and regressed checks.",
                "evidenceCid":cid(json!([evidence,complete,v.summary["peerBasisCid"]]).to_string().as_bytes()),"peerBasisCid":v.summary["peerBasisCid"]})
        });
        let measured = !self.outcomes.is_empty();
        json!({"version":LENS,"method":method,"authority":"advisory","scopeCid":cid(self.scopes.into_iter().collect::<Vec<_>>().join("\n").as_bytes()),
            "reviewBasisCid":cid(json!(self.reviews_by_scope).to_string().as_bytes()),
            "population":{"mapping":self.by_kind,"plans":self.plans,"specs":self.specs,"supportExcluded":self.support,"noDirectStation":self.unlinked,"mixed":self.mixed},
            "reviews":{"reviewed":self.reviews.get("reviewed").copied().unwrap_or(0),"partial":self.reviews.get("partial").copied().unwrap_or(0),
                "unknown":self.reviews.get("unknown").copied().unwrap_or(0),"unreviewed":self.reviews.get("unreviewed").copied().unwrap_or(0)},
            "candidates":{"extracted":self.candidates,"marked":self.marked,"distinctStations":self.stations.len()},
            "structural":{"covered":measured.then_some(self.homes.len()),"total":measured.then_some(self.obligations.len())},
            "fidelity":{"covered":measured.then(||self.outcomes.values().filter(|v|**v).count()),"total":measured.then_some(self.outcomes.len())},
            "progress":progress,"basis":"Active plan and spec homes only. Counts of reviewed scope exclude unknown assertions. Inspect each feature for observer evidence."})
    }
}
fn fraction(r: &Value, k: &str) -> String {
    if r[k]["total"].is_number() {
        format!("{}/{}", r[k]["covered"], r[k]["total"])
    } else {
        "unmeasured".into()
    }
}

pub(super) fn print_population(r: &Value) {
    println!(
        "Planning convergence · advisory · {} plans · {} specs · {} supporting files excluded",
        r["population"]["plans"], r["population"]["specs"], r["population"]["supportExcluded"]
    );
    println!(
        "Reviews {} · {} distinct stations · {} without direct station · {} mixed",
        r["reviews"],
        r["candidates"]["distinctStations"],
        r["population"]["noDirectStation"],
        r["population"]["mixed"]
    );
    let progress = &r["progress"];
    let legibility = |observer: &str| match (
        progress[observer]["legible"].as_u64(),
        progress["total"].as_u64(),
    ) {
        (Some(count), Some(total)) if total > 0 => format!("{count}/{total}"),
        _ => "unmeasured".into(),
    };
    println!(
        "Legible stations · device {} · household {}",
        legibility("device"),
        legibility("household")
    );
    println!(
        "Visible station records · device {} · household {} · complete disclosures {}",
        progress["device"]["counts"],
        progress["household"]["counts"],
        progress["household"]["complete"]
    );
    println!(
        "Reviewed subset · structural coverage {} · scope fidelity {}",
        fraction(r, "structural"),
        fraction(r, "fidelity")
    );
    println!("{}", super::string(&r["basis"]));
}
fn print_meaning(m: &Value) {
    // Source labels are data. Keep one result per line, with full values in JSON.
    let label = |v: &Value| {
        let mut chars = v
            .as_str()
            .unwrap_or_default()
            .chars()
            .filter(|c| !c.is_control());
        let mut text: String = chars.by_ref().take(160).collect();
        if chars.next().is_some() {
            text.push('…');
        }
        text
    };
    if m["unavailable"].is_string() {
        println!("Meaning unavailable · {}", label(&m["unavailable"]));
        return;
    }
    println!(
        "Meaning · {} · {} → {} · {} · approval unverified",
        label(&m["purpose"]),
        label(&m["left"]["scope"]),
        label(&m["right"]["scope"]),
        label(&m["relation"])
    );
    if m["sourcesLocated"] != json!([true, true]) {
        println!("Source evidence incomplete · recheck both dated definitions");
    }
    for (key, title) in [
        ("shared", "Shared"),
        ("leftOnly", "Left only"),
        ("rightOnly", "Right only"),
        ("conflicts", "Conflicting"),
    ] {
        if m[key]["total"] == 0 {
            continue;
        }
        super::print_page(title, &m[key], |t| {
            let condition = label(&t["label"]);
            match t["required"].as_bool() {
                Some(true) => condition,
                Some(false) => format!("Excluded · {condition}"),
                None => format!("{condition} · left {} · right {}", t["left"], t["right"]),
            }
        });
    }
    if let Some(history) = m["peerHistory"].as_object() {
        println!(
            "Historical reports · {} proposing devices · {} qualifying devices",
            history["proposalDevices"], history["qualificationDevices"]
        );
        if let Some(count) = history
            .get("directQualificationDevices")
            .and_then(Value::as_u64)
        {
            println!("Direct revisions · {count} qualifying devices");
        }
    } else {
        println!("Peer meaning history unavailable");
    }
}

pub(super) fn print_feature(r: &Value, explain: bool) {
    println!("Planning convergence · advisory · {}", r["advice"]);
    println!(
        "Structural coverage {} · scope fidelity {} · {} extracted candidates",
        fraction(r, "structural"),
        fraction(r, "fidelity"),
        r["candidates"]["extracted"]
    );
    let progress = &r["progress"];
    if progress["total"] == 0 {
        println!("Station progress unmeasured · no direct station");
    } else {
        println!(
            "Progress · {}/{} stations legible here · household {}",
            progress["device"]["legible"], progress["total"], progress["household"]["basis"]
        );
    }
    if r["meaning"].is_object() {
        print_meaning(&r["meaning"]);
    }
    super::print_page("Findings", &r["findings"], super::string);
    if explain {
        super::print_page("Evidence", &r["progress"]["evidence"], |e| {
            format!(
                "{} · here {} · household {} · {}",
                e["address"], e["device"], e["household"], e["action"]
            )
        });
    }
}

#[cfg(test)]
mod tests;
