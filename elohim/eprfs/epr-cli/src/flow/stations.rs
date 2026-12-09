//! A station is seated in its habit's scope (spec
//! `genesis/docs/superpowers/specs/2026-12-08-station-seated-in-habit-scope-design.md`, §4–§8).
//!
//! A station is a NAMED checkbox line, `- [ ] **<Name>** — <title> (serves <habit>)`. Its Intent is
//! a pure function of `(habit, name)`:
//!
//! ```text
//! Intent { action: Produce,
//!          resource_spec: { classified_as: ["station", "<habit>/<name>"], quantity: None },
//!          in_scope_of: habit_resource(<habit>),
//!          raised_by: "tool:decompose" }
//! ```
//!
//! Nothing else enters the bytes — no document, path, position or state — so appending to a plan,
//! ticking a box, inserting a station, rewording another station or moving the file mints the same
//! CID. State is computed from the ledger, never stored in the intent.
//!
//! [`declared`] is the one declaration lookup every reader asks "which stations exist": it walks the
//! projector's own `spec`, `plan` and `architecture-seed` stages, plus each held directory the scope
//! mover pairs with a live one. A name declared twice under one habit is minted for neither line;
//! both lines are named.
//!
//! **Legacy is decided by links** (§7.3): a `gap:*` intent raised by `tool:decompose` is the old
//! positional shape, and every record whose chain reaches one is history, never a station.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

use cid::Cid;
use elohim_epr_rea::{atom_cid, AgentRef, FlowRecord, Governor, Intent, ReaVerb, ResourceSpec};
use eprfs_core::BlobCid;
use serde::Serialize;

use super::edges::{derive_verdict, EdgePlane, IndexedEdge, SealForm, Verdict};
use super::registry::Registry;
use super::{canonical_body, gaps, habits, parse_frontmatter, registers, FlowResult};

/// Slot 0 of a station intent.
pub const STATION_TAG: &str = "station";
/// The one provider that raises a station intent (§4). A tool may mint an intent; it never mints a
/// commitment or a fulfilment (D7).
pub const RAISED_BY: &str = "tool:decompose";
/// The commitment slot naming the path a claim's station was declared in when it was claimed.
pub const DECLARED_IN_SLOT: &str = "declared-in:";
/// The commitment slot carrying the station's wording digest at claim time.
pub const WORDING_SLOT: &str = "wording:";

/// The stages whose documents declare stations — the projector's own (`project.rs`).
const STATION_STAGES: [&str; 3] = ["spec", "plan", "architecture-seed"];

/// One declared station.
#[derive(Debug, Clone, Serialize)]
pub struct Station {
    /// The habit as `registers::claim_habit` spells it: a bare id, or `<gitlink-path>#<id>`.
    pub habit: String,
    pub name: String,
    /// `<habit>/<name>` — the address in the intent's slot 1.
    pub address: String,
    /// The repository-relative path it is declared in now.
    pub path: String,
    pub line: usize,
    /// The box as typed. Display and the tick guard only; never state.
    pub ticked: bool,
    pub title: String,
    pub requires_env: Vec<String>,
    /// The short digest of the station's declaration and check (§6).
    pub wording: String,
    /// The station intent's CID, computed from `(habit, name)`.
    pub intent: String,
    #[serde(skip)]
    pub span: String,
}

impl Station {
    /// The intent this declaration stands for.
    pub fn intent(&self) -> FlowResult<(Cid, Intent)> {
        intent_for(&self.habit, &self.name)
    }

    /// Judge a claim's sealed `wording:` digest against this declaration's current span, by the
    /// cite seal's own verdict rule. `Stale` means re-verify; it never orphans the claim.
    pub fn wording_verdict(&self, sealed: &str) -> Verdict {
        wording_verdict(sealed, &self.span)
    }
}

/// A checkbox line that could not become a station, by path and line.
#[derive(Debug, Clone, Serialize)]
pub struct Unplaced {
    pub path: String,
    pub line: usize,
    pub reason: String,
}

/// One name declared more than once under one habit: neither line is minted (§4, Q1).
#[derive(Debug, Clone, Serialize)]
pub struct Collision {
    pub address: String,
    /// `path:line` for every declaring line.
    pub at: Vec<String>,
}

/// The repository's station declarations.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Declared {
    pub stations: Vec<Station>,
    pub unplaced: Vec<Unplaced>,
    pub collisions: Vec<Collision>,
    /// Why the walk could not read its inputs, when it could not. An unread register is never
    /// "no stations".
    pub read_issue: Option<String>,
}

impl Declared {
    /// The stations declared in one document, in line order.
    pub fn in_path<'a>(&'a self, rel: &'a str) -> impl Iterator<Item = &'a Station> + 'a {
        self.stations.iter().filter(move |s| s.path == rel)
    }

    pub fn unplaced_in<'a>(&'a self, rel: &'a str) -> impl Iterator<Item = &'a Unplaced> + 'a {
        self.unplaced.iter().filter(move |u| u.path == rel)
    }

    pub fn collisions_in<'a>(&'a self, rel: &'a str) -> impl Iterator<Item = &'a Collision> + 'a {
        let prefix = format!("{rel}:");
        self.collisions
            .iter()
            .filter(move |c| c.at.iter().any(|at| at.starts_with(&prefix)))
    }

    /// The station declared at an address, when exactly one line declares it.
    pub fn find(&self, address: &str) -> Option<&Station> {
        self.stations.iter().find(|s| s.address == address)
    }

    /// Whether an address is declared anywhere now (a colliding address counts as declared: its
    /// lines exist, they are only refused).
    pub fn declares(&self, address: &str) -> bool {
        self.find(address).is_some() || self.collisions.iter().any(|c| c.address == address)
    }
}

/// `<habit>/<name>`.
pub fn address(habit: &str, name: &str) -> String {
    format!("{habit}/{name}")
}

/// The station intent for `(habit, name)` and its CID — deterministic, stored nowhere.
pub fn intent_for(habit: &str, name: &str) -> FlowResult<(Cid, Intent)> {
    let intent = Intent {
        action: ReaVerb::Produce,
        resource_spec: ResourceSpec {
            classified_as: vec![STATION_TAG.to_string(), address(habit, name)],
            quantity: None,
        },
        in_scope_of: habits::habit_resource(habit)?,
        raised_by: AgentRef(RAISED_BY.to_string()),
    };
    Ok((atom_cid(&intent)?, intent))
}

/// Whether an intent is a station intent.
pub fn is_station_intent(intent: &Intent) -> bool {
    intent.raised_by.0 == RAISED_BY
        && intent
            .resource_spec
            .classified_as
            .first()
            .map(String::as_str)
            == Some(STATION_TAG)
}

/// Whether an intent is the old positional shape: raised by `tool:decompose` with a `gap:*`
/// slot 0 (§7.2–7.3).
pub fn is_legacy_intent(intent: &Intent) -> bool {
    intent.raised_by.0 == RAISED_BY
        && intent
            .resource_spec
            .classified_as
            .first()
            .is_some_and(|tag| tag.starts_with("gap:"))
}

/// Every record whose chain reaches a legacy intent, decided by links and never by slot 0: a
/// commitment that satisfies a legacy intent, a fulfilment of such a commitment, and a note on any
/// record already in the set.
pub fn legacy_records(records: &[(Cid, FlowRecord)]) -> HashSet<Cid> {
    let mut legacy: HashSet<Cid> = records
        .iter()
        .filter_map(|(cid, record)| match record {
            FlowRecord::Intent(intent) if is_legacy_intent(intent) => Some(*cid),
            _ => None,
        })
        .collect();
    for (cid, record) in records {
        if let FlowRecord::Commitment(c) = record {
            if c.satisfies.iter().any(|i| legacy.contains(i)) {
                legacy.insert(*cid);
            }
        }
    }
    // Events link to commitments (fulfils) and to any record (a note's resource); a note may sit on
    // a fulfilment, so the walk runs until nothing joins. Bounded by the event count.
    loop {
        let mut grew = false;
        for (cid, record) in records {
            if let FlowRecord::Event(e) = record {
                if !legacy.contains(cid)
                    && (e.fulfills.iter().any(|c| legacy.contains(c))
                        || legacy.contains(&e.resource))
                {
                    legacy.insert(*cid);
                    grew = true;
                }
            }
        }
        if !grew {
            break;
        }
    }
    legacy
}

/// A slot value on a classification list.
pub fn slot<'a>(classified_as: &'a [String], prefix: &str) -> Option<&'a str> {
    classified_as.iter().find_map(|s| s.strip_prefix(prefix))
}

/// The cite seal's verdict over a sealed short digest and the current span.
pub fn wording_verdict(sealed: &str, span: &str) -> Verdict {
    let edge = IndexedEdge {
        from: String::new(),
        to: String::new(),
        desc: None,
        governor: Governor::CiteSeal,
        seal: SealForm::Short(sealed.to_string()),
        held: None,
        plane: EdgePlane::Doc,
        target_exists: true,
    };
    let current = BlobCid::compute_raw(canonical_body(span).as_bytes());
    derive_verdict(&edge, Some(&current))
}

/// The newest `declared-in:` path among the claims on a station intent (append order).
pub fn last_declared_in(records: &[(Cid, FlowRecord)], intent: &Cid) -> Option<String> {
    records.iter().rev().find_map(|(_, record)| match record {
        FlowRecord::Commitment(c) if c.satisfies.contains(intent) => {
            slot(&c.resource_spec.classified_as, DECLARED_IN_SLOT).map(str::to_string)
        }
        _ => None,
    })
}

/// The one declaration lookup, over the default recipe registry.
pub fn declared(root: &Path) -> Declared {
    declared_including(root, None)
}

/// [`declared`], also reading `extra` when the stage walk does not reach it, so a document named
/// directly is never silently read as declaring nothing.
fn declared_including(root: &Path, extra: Option<&str>) -> Declared {
    match Registry::load(&super::default_recipes(root)) {
        Ok(registry) => declared_from(root, station_documents(root, &registry), extra),
        Err(error) => {
            let mut declared = declared_from(root, Vec::new(), extra);
            declared.read_issue = Some(format!("recipe registry unreadable: {error}"));
            declared
        }
    }
}

/// The repository-relative documents the walk reads: each recipe's station stages, plus the held
/// directory the scope mover pairs with each live one. A path two recipes reach is read once.
pub fn station_documents(root: &Path, registry: &Registry) -> Vec<String> {
    let mut patterns: BTreeSet<String> = BTreeSet::new();
    for recipe in &registry.recipes {
        for stage in STATION_STAGES {
            let Some(stage) = recipe.stage(stage) else {
                continue;
            };
            for pattern in &stage.paths {
                patterns.insert(pattern.clone());
                for (live, held) in super::scope::ZONES {
                    if let Some(rest) = pattern.strip_prefix(&format!("{live}/")) {
                        patterns.insert(format!("{held}/{rest}"));
                    }
                }
            }
        }
    }
    let mut out: BTreeSet<String> = BTreeSet::new();
    for pattern in patterns {
        let full = root.join(&pattern);
        let Some(pat) = full.to_str() else { continue };
        let Ok(paths) = glob::glob(pat) else { continue };
        for entry in paths.flatten() {
            if entry.is_file() {
                out.insert(super::rel_to_root(root, &entry));
            }
        }
    }
    out.into_iter().collect()
}

/// [`declared`] over an explicit registry (the projector passes the one it was given).
pub fn declared_with(root: &Path, registry: &Registry) -> Declared {
    declared_from(root, station_documents(root, registry), None)
}

fn declared_from(root: &Path, mut documents: Vec<String>, extra: Option<&str>) -> Declared {
    if let Some(extra) = extra {
        if !documents.iter().any(|d| d == extra) {
            documents.push(extra.to_string());
        }
    }
    let mut resolver = HabitResolver::new(root);
    let mut found: Vec<Station> = Vec::new();
    let mut unplaced: Vec<Unplaced> = Vec::new();
    for rel in documents {
        let Ok(text) = std::fs::read_to_string(root.join(&rel)) else {
            continue;
        };
        read_document(&rel, &text, &mut resolver, &mut found, &mut unplaced);
    }
    let (stations, collisions) = refuse_collisions(found);
    Declared {
        stations,
        unplaced,
        collisions,
        read_issue: resolver.issue,
    }
}

/// The uniqueness rule (§4, Q1): a name declared more than once under one habit mints for neither
/// line, and every declaring line is named.
fn refuse_collisions(found: Vec<Station>) -> (Vec<Station>, Vec<Collision>) {
    let mut by_address: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (index, station) in found.iter().enumerate() {
        by_address
            .entry(station.address.clone())
            .or_default()
            .push(index);
    }
    let mut collisions = Vec::new();
    let mut refused: HashSet<usize> = HashSet::new();
    for (address, indices) in &by_address {
        if indices.len() > 1 {
            refused.extend(indices.iter().copied());
            collisions.push(Collision {
                address: address.clone(),
                at: indices
                    .iter()
                    .map(|i| format!("{}:{}", found[*i].path, found[*i].line))
                    .collect(),
            });
        }
    }
    let stations = found
        .into_iter()
        .enumerate()
        .filter(|(i, _)| !refused.contains(i))
        .map(|(_, s)| s)
        .collect();
    (stations, collisions)
}

/// A declared line as a station, once its intent is addressed.
fn station_from(rel: &str, line: gaps::StationLine, intent: Cid) -> Station {
    Station {
        address: address(&line.habit, &line.name),
        habit: line.habit,
        name: line.name,
        path: rel.to_string(),
        line: line.line,
        ticked: line.ticked,
        title: line.title,
        requires_env: line.requires_env,
        wording: line.wording,
        span: line.span,
        intent: intent.to_string(),
    }
}

/// One document's lines, resolved: stations whose habit resolves, the rest unplaced.
fn read_document(
    rel: &str,
    text: &str,
    resolver: &mut HabitResolver<'_>,
    found: &mut Vec<Station>,
    unplaced: &mut Vec<Unplaced>,
) {
    let fm = parse_frontmatter(text);
    let lines = gaps::stations(text, &fm);
    for u in lines.unplaced {
        unplaced.push(Unplaced {
            path: rel.to_string(),
            line: u.line,
            reason: u.reason,
        });
    }
    for line in lines.stations {
        if let Err(reason) = resolver.resolve(&line.habit) {
            unplaced.push(Unplaced {
                path: rel.to_string(),
                line: line.line,
                reason: format!(
                    "station `{}` serves `{}`, which does not resolve: {reason}",
                    line.name, line.habit
                ),
            });
            continue;
        }
        match intent_for(&line.habit, &line.name) {
            Ok((cid, _)) => found.push(station_from(rel, line, cid)),
            Err(error) => unplaced.push(Unplaced {
                path: rel.to_string(),
                line: line.line,
                reason: format!("station intent cannot be addressed: {error}"),
            }),
        }
    }
}

/// Resolves a habit spelling the way `registers::claim_habit` does, once per spelling: a bare id
/// against the repository's declarations, `<gitlink-path>#<id>` against the committed gitlink.
struct HabitResolver<'a> {
    root: &'a Path,
    bare: Option<Result<HashSet<String>, String>>,
    qualified: HashMap<String, Result<(), String>>,
    issue: Option<String>,
}

impl<'a> HabitResolver<'a> {
    fn new(root: &'a Path) -> Self {
        Self {
            root,
            bare: None,
            qualified: HashMap::new(),
            issue: None,
        }
    }

    fn resolve(&mut self, habit: &str) -> Result<(), String> {
        if habit.contains('#') {
            let root = self.root;
            return self
                .qualified
                .entry(habit.to_string())
                .or_insert_with(|| {
                    registers::claim_habit(root, habit)
                        .map(|_| ())
                        .map_err(|e| e.to_string())
                })
                .clone();
        }
        let root = self.root;
        let bare = self.bare.get_or_insert_with(|| {
            registers::read_habits(root)
                .map(|rows| rows.into_iter().map(|h| h.id).collect())
                .map_err(|e| e.to_string())
        });
        match bare {
            Ok(ids) if ids.contains(habit) => Ok(()),
            Ok(_) => Err("this repository declares no such habit".into()),
            Err(error) => {
                if self.issue.is_none() {
                    self.issue = Some(format!("habit declarations unreadable: {error}"));
                }
                Err(format!("habit declarations unreadable: {error}"))
            }
        }
    }
}

/// The repository's declarations when `rel` declares any checkbox line, else `None`.
///
/// The collision rule is repository-wide, so a document's stations can only be read against the
/// whole walk; a document with no checkbox at all spares readers that walk.
pub fn declared_for(root: &Path, rel: &str) -> Option<Declared> {
    let text = std::fs::read_to_string(root.join(rel)).ok()?;
    let lines = gaps::stations(&text, &parse_frontmatter(&text));
    if lines.stations.is_empty() && lines.unplaced.is_empty() {
        return None;
    }
    Some(declared_including(root, Some(rel)))
}

/// One document's stations read from bytes alone, with no habit resolution and no repository-wide
/// collision check: for readers over captured bytes (the immutable view), which cannot consult the
/// working tree. Within the one document a repeated name is still refused.
pub fn declared_unresolved(rel: &str, text: &str) -> Declared {
    let lines = gaps::stations(text, &parse_frontmatter(text));
    let mut found = Vec::new();
    let mut unplaced: Vec<Unplaced> = lines
        .unplaced
        .into_iter()
        .map(|u| Unplaced {
            path: rel.to_string(),
            line: u.line,
            reason: u.reason,
        })
        .collect();
    for line in lines.stations {
        match intent_for(&line.habit, &line.name) {
            Ok((cid, _)) => found.push(station_from(rel, line, cid)),
            Err(error) => unplaced.push(Unplaced {
                path: rel.to_string(),
                line: line.line,
                reason: format!("station intent cannot be addressed: {error}"),
            }),
        }
    }
    let (stations, collisions) = refuse_collisions(found);
    Declared {
        stations,
        unplaced,
        collisions,
        read_issue: None,
    }
}
