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
//! **A checkbox with no name keeps today's behaviour** (§5): it is a positional working item
//! (`<slug>#n`), minted and read exactly as before, and so is every document known only through
//! the gap-items store. Context labels such an item `unnamed`, with the naming hint.
//!
//! **Legacy is decided by links** (§7.3), and only for a line that is now a station: a positional
//! `gap:*` intent raised by `tool:decompose`, on a document's current body, whose line is now a
//! placed station, is history, and so is every record whose chain reaches it. An unnamed line's
//! current positional intent is never history.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

use cid::Cid;
use elohim_epr_rea::{atom_cid, AgentRef, FlowRecord, Governor, Intent, ReaVerb, ResourceSpec};
use eprfs_core::BlobCid;
use serde::Serialize;

use super::edges::{derive_verdict, EdgePlane, IndexedEdge, SealForm, Verdict};
use super::registry::Registry;
pub use super::station_files::{DeclaringFile, FileStation, LineClass, PlanLine};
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
    /// For a station declared in its habit's stations file (design 2026-12-10 §3): what the file
    /// says of it beyond the first slice's fields. `None` for a plan-declared station, whose
    /// reading is unchanged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub declaration: Option<Box<FileStation>>,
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
    /// `(document body CID, <slug>#n)` for every positional working item, on a declaring
    /// document's current body, whose line is now a placed station: the only positional ids the
    /// §7.3 fold turns into history.
    #[serde(skip)]
    pub superseded: HashSet<(Cid, String)>,
    /// `(document body CID, <slug>#n)` → why, for every positional item whose line is NAMED but is
    /// not a station (unplaced, or a refused collision). It keeps its positional item; context
    /// says why it is not a station rather than calling it unnamed.
    #[serde(skip)]
    pub named_not_station: HashMap<(Cid, String), String>,
    /// The current body CID of every document the walk read. A positional record scoped to any
    /// other body belongs to an earlier version of some document.
    #[serde(skip)]
    pub current_bodies: HashSet<Cid>,
    /// Legacy intents a followed mapping joins to a station (§7.2), set by
    /// [`super::mapping::attach`]; history by links like any superseded positional intent.
    #[serde(skip)]
    pub mapped: HashSet<Cid>,
    /// Every mapping as it reads now, followed or shown, set by [`super::mapping::attach`].
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub mappings: Vec<super::mapping::MappingReading>,
    /// Every habit's stations file in the tree being read (design 2026-12-10 §3), whether or not
    /// it parses. Empty in a tree with none, which then reads exactly as the first slice built it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<DeclaringFile>,
    /// Each named plan line of a habit that has a stations file, by its §8 reading.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<PlanLine>,
    /// The stations files' history, the lineage reader's input (§7).
    #[serde(skip)]
    pub history: super::station_history::History,
}

impl Declared {
    /// Whether a positional intent is history because its line, on the very body it is scoped
    /// to, is now a placed station (§8: an old-shape record written after the cut-over). Only the
    /// exact `(current body, <slug>#n)` pair counts, because the one numbering over that exact body
    /// names that exact line.
    ///
    /// A record on any other body is never matched (ruled 2026-12-09, P1d): `<slug>#n` cannot
    /// tell lines apart once a line is inserted, and a live plan and its held copy share a slug.
    /// Such a record reads exactly as it read before the design (live on its unnamed line, or an
    /// orphan in historical candidates), and becomes a station's history only through an explicit
    /// mapping (§7.2).
    pub fn supersedes(&self, intent: &Intent) -> bool {
        if !is_positional_intent(intent) || !self.current_bodies.contains(&intent.in_scope_of) {
            return false;
        }
        intent
            .resource_spec
            .classified_as
            .get(1)
            .is_some_and(|id| self.superseded.contains(&(intent.in_scope_of, id.clone())))
    }

    /// The label context gives a positional working item (§5): why its line is not a station.
    pub fn naming_of(&self, scope: &Cid, id: &str) -> String {
        match self.named_not_station.get(&(*scope, id.to_string())) {
            Some(reason) => format!("{NAMED_NOT_STATION}{reason}"),
            None => UNNAMED_HINT.to_string(),
        }
    }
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

/// A station of a habit's stations file that is no longer live: retired, or dropped with no live
/// successor. Shown on its habit with its records, so none of them reads as an orphan (§7).
#[derive(Debug, Clone)]
pub struct Gone {
    pub address: String,
    pub intent: String,
    pub reading: String,
    pub retired: bool,
}

impl Declared {
    /// The stations a reading of `rel` shows: those declared in it (a plan, or a stations file),
    /// those of the habit whose atom `rel` is, and those a reference line of `rel` refers to.
    pub fn shown_at(&self, rel: &str) -> Vec<&Station> {
        let mut out: Vec<&Station> = self
            .stations
            .iter()
            .filter(|s| s.path == rel || s.declaration.as_ref().is_some_and(|d| d.atom == rel))
            .collect();
        for line in self
            .lines
            .iter()
            .filter(|l| l.path == rel && l.class == LineClass::Reference)
        {
            if let Some(station) = self.find(&line.address) {
                if !out.iter().any(|o| o.address == station.address) {
                    out.push(station);
                }
            }
        }
        out
    }

    /// The stations files a reading of `rel` names: the file itself, the file beside the atom
    /// `rel` is, or each file a reference or other classified line of `rel` points into.
    pub fn files_at(&self, rel: &str) -> Vec<DeclaringFile> {
        let habits: BTreeSet<&str> = self
            .lines
            .iter()
            .filter(|l| l.path == rel)
            .map(|l| l.habit.as_str())
            .collect();
        self.files
            .iter()
            .filter(|f| f.path == rel || f.atom == rel || habits.contains(f.habit.as_str()))
            .cloned()
            .collect()
    }

    /// The retired and dropped stations of the habit whose atom or stations file `rel` is.
    pub fn gone_at(&self, rel: &str) -> Vec<Gone> {
        let mut out = Vec::new();
        for file in self.files.iter().filter(|f| f.path == rel || f.atom == rel) {
            for retired in &file.retired {
                out.push(Gone {
                    address: retired.address.clone(),
                    intent: retired.intent.clone(),
                    reading: format!("retired: {}", retired.reason),
                    retired: true,
                });
            }
            for removed in &file.removed {
                if removed.reading.contains(", now ") {
                    continue; // shown under its successors
                }
                out.push(Gone {
                    address: removed.address.clone(),
                    intent: removed.intent.clone(),
                    reading: format!("removed in {}: {}", removed.removed_in, removed.reading),
                    retired: false,
                });
            }
        }
        out
    }
}

/// Where an address that a record names reads now (design 2026-12-10 §7, "A mapping follows its
/// station"): the live station of that name or the one that continues it, else the stations that
/// descend from it, else the retired or dropped name itself on its habit.
#[derive(Debug, Clone, Default)]
pub struct Resolved<'a> {
    /// The live station that is the address or continues it.
    pub now: Option<&'a Station>,
    /// The addresses a reader shows it under.
    pub under: Vec<String>,
    /// The path a covenant clause is judged against: the station's, or its habit's file.
    pub path: Option<String>,
}

impl Declared {
    /// Resolve `address` through the stations files' lineage (§7).
    pub fn resolve(&self, address: &str) -> Resolved<'_> {
        if let Some(station) = self.find(address) {
            return Resolved {
                now: Some(station),
                under: vec![station.address.clone()],
                path: Some(station.path.clone()),
            };
        }
        let related = |relation: super::station_history::Relation| {
            self.stations.iter().filter(move |s| {
                s.declaration.as_ref().is_some_and(|d| {
                    d.lineage
                        .iter()
                        .any(|l| l.relation == relation && l.station == address)
                })
            })
        };
        if let Some(station) = related(super::station_history::Relation::Formerly).next() {
            return Resolved {
                now: Some(station),
                under: vec![station.address.clone()],
                path: Some(station.path.clone()),
            };
        }
        let descendants: Vec<&Station> =
            related(super::station_history::Relation::DescendsFrom).collect();
        if let Some(first) = descendants.first() {
            return Resolved {
                now: None,
                under: descendants.iter().map(|s| s.address.clone()).collect(),
                path: Some(first.path.clone()),
            };
        }
        for file in &self.files {
            let gone = file.retired.iter().any(|r| r.address == address)
                || file.removed.iter().any(|r| r.address == address);
            if gone {
                return Resolved {
                    now: None,
                    under: vec![address.to_string()],
                    path: Some(file.path.clone()),
                };
            }
        }
        Resolved::default()
    }
}

/// Station intents with the label their records carry under the station that reads them.
pub type FoldedIntents = Vec<(Cid, Option<String>)>;

/// The intents whose commitments a station's state is folded from: its own, then each it
/// continues (`formerly <P>`, design 2026-12-10 §7), each with the label its records carry.
pub fn folded_intents(station: &Station) -> FoldedIntents {
    let mut out = Vec::new();
    if let Ok(own) = station.intent.parse::<Cid>() {
        out.push((own, None));
    }
    if let Some(declaration) = &station.declaration {
        for link in &declaration.lineage {
            if link.relation != super::station_history::Relation::Formerly {
                continue;
            }
            if let Some((cid, _)) = link
                .station
                .rsplit_once('/')
                .and_then(|(h, n)| intent_for(h, n).ok())
            {
                out.push((cid, Some(format!("as made when named {}", link.station))));
            }
        }
    }
    out
}

/// The intents a station descends from (§7): their records are history under it, never state.
pub fn descended_intents(station: &Station) -> Vec<(Cid, String)> {
    let Some(declaration) = &station.declaration else {
        return Vec::new();
    };
    declaration
        .lineage
        .iter()
        .filter(|l| l.relation == super::station_history::Relation::DescendsFrom)
        .filter_map(|link| {
            let (h, n) = link.station.rsplit_once('/')?;
            let (cid, _) = intent_for(h, n).ok()?;
            let label = match &link.via {
                Some(via) => format!("descends from {} (through {via})", link.station),
                None => format!("descends from {}", link.station),
            };
            Some((cid, label))
        })
        .collect()
}

/// The slot a clearing ruling carries: the station's wording digest it was checked against.
pub const CLEARED_WORDING_SLOT: &str = "wording:";

/// Whether a registered session cleared a commitment's stale reading against the station's
/// current words: a `run:ruling` note on the commitment carrying `wording:<current digest>` and
/// an `actor-claim:` that is a registered actor claim in `root`'s register naming the note's own
/// provider (the first slice's §6; design 2026-12-10 §8, `adopt --seal`). A claim that does not
/// resolve, or names another actor, clears nothing.
pub fn wording_cleared(
    root: &(impl super::acceptance::EvidenceResources + ?Sized),
    records: &[(Cid, FlowRecord)],
    commitment: &Cid,
    station: &Station,
) -> bool {
    records.iter().any(|(_, record)| match record {
        FlowRecord::Event(e) => {
            e.resource == *commitment
                && e.classified_as.first().map(String::as_str) == Some("run:ruling")
                && slot(&e.classified_as, CLEARED_WORDING_SLOT) == Some(station.wording.as_str())
                && slot(&e.classified_as, "actor-claim:")
                    .and_then(|claim| claim.parse::<Cid>().ok())
                    .and_then(|claim| root.actor_identity(&claim).ok())
                    .is_some_and(|identity| identity == e.provider.0)
        }
        _ => false,
    })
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
pub fn is_positional_intent(intent: &Intent) -> bool {
    intent.raised_by.0 == RAISED_BY
        && intent
            .resource_spec
            .classified_as
            .first()
            .is_some_and(|tag| tag.starts_with("gap:"))
}

/// The prefix of the label a positional item whose line is NAMED but not a station carries.
pub const NAMED_NOT_STATION: &str = "named but not a station: ";

/// The label context gives a positional working item whose line has no name (§5).
pub const UNNAMED_HINT: &str =
    "unnamed — name its line (`- [ ] **<Name>** — <title>`) to make it a \
     station whose records survive edits to the document";

/// Every record whose chain reaches a superseded positional intent, decided by links and never by slot 0: a
/// commitment that satisfies a legacy intent, a fulfilment of such a commitment, and a note on any
/// record already in the set.
pub fn legacy_records(records: &[(Cid, FlowRecord)], declared: &Declared) -> HashSet<Cid> {
    let mut legacy: HashSet<Cid> = records
        .iter()
        .filter_map(|(cid, record)| match record {
            FlowRecord::Intent(intent) if declared.supersedes(intent) => Some(*cid),
            _ => None,
        })
        .collect();
    // A followed mapping makes its legacy intent history too, wherever that intent is stored.
    legacy.extend(declared.mapped.iter().copied());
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

/// How a commitment joins the station ledger: one function for every reader and every verb
/// (P2c ruling 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StationJoin {
    /// The commitment satisfies no station intent.
    None,
    /// It satisfies station `address`'s intent, and its slot 1 says so.
    Station { address: String, intent: Cid },
    /// It satisfies station `address`'s intent, but its slot 1 says `label`: malformed, and read
    /// `not established: station label disagrees`, never as a commitment on no station.
    Disagrees {
        address: String,
        intent: Cid,
        label: Option<String>,
    },
}

/// Where a station's state comes from, said once wherever the station group is shown (P2c item
/// 10), followed by the devices records have folded from (station-records-cross design §8).
pub const LEDGER_SCOPE: &str = "station state is this device's ledger and what has folded from";

/// [`LEDGER_SCOPE`] with the devices named: each sibling a station record has folded from, or
/// `no other device yet`.
pub fn ledger_scope(records: &[(Cid, FlowRecord)]) -> String {
    let devices: BTreeSet<String> = records
        .iter()
        .filter_map(|(_, record)| match record {
            FlowRecord::Event(e)
                if e.classified_as.first().map(String::as_str)
                    == Some(super::station_crossing::TAG) =>
            {
                super::station_crossing::via(e).map(super::station_crossing::short_device)
            }
            _ => None,
        })
        .collect();
    if devices.is_empty() {
        format!("{LEDGER_SCOPE} no other device yet")
    } else {
        format!(
            "{LEDGER_SCOPE} {}",
            devices.into_iter().collect::<Vec<_>>().join(", ")
        )
    }
}

/// The refusal every writing verb gives over an incomplete declaration set (P2c ruling 5).
pub fn require_complete(declared: &Declared) -> FlowResult<()> {
    match &declared.read_issue {
        Some(issue) => Err(super::FlowError::InvalidArguments(format!(
            "declarations incomplete: {issue}"
        ))),
        None => Ok(()),
    }
}

/// Whether `on` is shaped like a station address (`<habit>/<name>`) rather than a path in this
/// checkout: the incomplete-set refusal applies to the station form only, so a path or a gap id
/// still resolves as before.
pub fn address_shaped(root: &Path, on: &str) -> bool {
    on.parse::<Cid>().is_err()
        && on
            .rsplit_once('/')
            .is_some_and(|(habit, name)| !habit.is_empty() && intent_for(habit, name).is_ok())
        && !root.join(on).exists()
}

impl StationJoin {
    /// The station's address and intent, when the commitment joins one by its label too.
    pub fn station(&self) -> Option<(&str, &Cid)> {
        match self {
            Self::Station { address, intent } => Some((address, intent)),
            _ => None,
        }
    }
    /// Whether the commitment's `satisfies` names a station at all.
    pub fn is_station(&self) -> bool {
        !matches!(self, Self::None)
    }
}

/// The address of the station whose intent `cid` is: one of the `known` addresses that
/// `intent_for` maps to `cid`, or a stored station Intent with that CID. `None` when neither
/// shows `cid` to be a station intent.
pub fn station_address_of(
    records: &[(Cid, FlowRecord)],
    cid: &Cid,
    known: &[&str],
) -> Option<String> {
    if let Some(address) = known.iter().find(|address| address_maps_to(address, cid)) {
        return Some((*address).to_string());
    }
    records.iter().find_map(|(id, record)| match record {
        FlowRecord::Intent(intent) if id == cid && is_station_intent(intent) => {
            intent.resource_spec.classified_as.get(1).cloned()
        }
        _ => None,
    })
}

fn address_maps_to(address: &str, cid: &Cid) -> bool {
    address.rsplit_once('/').is_some_and(|(habit, name)| {
        intent_for(habit, name).is_ok_and(|(intent, _)| intent == *cid)
    })
}

/// [`station_address_of`], widened to every record that names an address: a commitment's slot 1
/// or an event's label (an observation filed on a station before projection). The verdict guard
/// uses it, so a station intent is refused whether or not its Intent row is stored (P2c ruling 6).
pub fn station_address_anywhere(
    records: &[(Cid, FlowRecord)],
    cid: &Cid,
    known: &[&str],
) -> Option<String> {
    station_address_of(records, cid, known).or_else(|| {
        records.iter().find_map(|(_, record)| {
            let slots = match record {
                FlowRecord::Commitment(c) => &c.resource_spec.classified_as,
                FlowRecord::Event(e) => &e.classified_as,
                _ => return None,
            };
            slots
                .iter()
                .find(|s| s.contains('/') && !s.contains(':') && address_maps_to(s, cid))
                .cloned()
        })
    })
}

/// [`station_address_anywhere`] in a checkout: a station declared here counts too.
pub fn station_address_at(root: &Path, records: &[(Cid, FlowRecord)], cid: &Cid) -> Option<String> {
    let declared = declared(root);
    let known: Vec<&str> = declared
        .stations
        .iter()
        .map(|s| s.address.as_str())
        .collect();
    station_address_anywhere(records, cid, &known)
}

/// The one station join (P2c ruling 1): a commitment belongs to the station its `satisfies`
/// names, exactly as reconciliation joins it, and its slot 1 must agree. Evidence that a satisfied
/// CID is a station intent is the commitment's own slot 1, the stored station Intent, or any
/// record naming that address, so a ledger without the intent record still joins (P2b ruling 3).
pub fn station_join(
    records: &[(Cid, FlowRecord)],
    commitment: &elohim_epr_rea::Commitment,
) -> StationJoin {
    let label = commitment.resource_spec.classified_as.get(1);
    let known: Vec<&str> = label.map(String::as_str).into_iter().collect();
    for intent in &commitment.satisfies {
        let address = station_address_of(records, intent, &known)
            .or_else(|| station_address_anywhere(records, intent, &[]));
        if let Some(address) = address {
            return if label == Some(&address) {
                StationJoin::Station {
                    address,
                    intent: *intent,
                }
            } else {
                StationJoin::Disagrees {
                    address,
                    intent: *intent,
                    label: label.cloned(),
                }
            };
        }
    }
    StationJoin::None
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
    let _leg = super::timing::leg("declared");
    match Registry::load(&super::default_recipes(root)) {
        Ok(registry) => declared_with(root, &registry),
        Err(error) => {
            let mut declared = declared_from(root, Vec::new());
            declared.read_issue = Some(format!("recipe registry unreadable: {error}"));
            declared
        }
    }
}

/// The repository-relative documents the walk reads: each recipe's station stages, plus the held
/// directory the scope mover pairs with each live one. A path two recipes reach is read once.
///
/// A directory the walk cannot traverse makes the set incomplete, and an incomplete set is never
/// read as complete (P2b ruling 1): a document it hid could collide with a line it did read. The
/// error names the path that could not be read.
pub fn station_documents(root: &Path, registry: &Registry) -> Result<Vec<String>, String> {
    let mut found = Vec::new();
    for pattern in station_patterns(registry) {
        let full = root.join(&pattern);
        let Some(pat) = full.to_str() else {
            return Err(format!("station pattern `{pattern}` is not valid UTF-8"));
        };
        let paths = glob::glob(pat)
            .map_err(|error| format!("station pattern `{pattern}` does not parse: {error}"))?;
        found.extend(paths.map(|entry| {
            entry.map_err(|error| (error.path().to_path_buf(), error.error().to_string()))
        }));
    }
    documents_from(root, found)
}

/// The repository-relative globs [`station_documents`] expands: each recipe's station stages,
/// plus the held directory the scope mover pairs with each live one. The station check of §5
/// matches them against a revision's tree, where there is no working tree to expand them in.
pub(crate) fn station_patterns(registry: &Registry) -> BTreeSet<String> {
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
    patterns
}

/// The walk's documents from its traversal, refusing the whole set on the first path it could
/// not traverse (the seam the tests drive, since a traversal error cannot be staged on a
/// filesystem the test runner may read regardless of permissions).
pub(crate) fn documents_from(
    root: &Path,
    traversal: impl IntoIterator<Item = Result<std::path::PathBuf, (std::path::PathBuf, String)>>,
) -> Result<Vec<String>, String> {
    let mut out: BTreeSet<String> = BTreeSet::new();
    for entry in traversal {
        match entry {
            // A matched path whose metadata cannot be read may be a declaring document: the set
            // is incomplete, never silently smaller (P2c ruling 5).
            Ok(path) => match std::fs::metadata(&path) {
                Ok(meta) if meta.is_file() => {
                    out.insert(super::rel_to_root(root, &path));
                }
                Ok(_) => {}
                Err(error) => {
                    return Err(format!(
                        "{} could not be read ({error}), so the station declaration set is \
                         incomplete",
                        super::rel_to_root(root, &path)
                    ))
                }
            },
            Err((path, error)) => {
                return Err(format!(
                    "{} could not be traversed ({error}), so the station declaration set is \
                     incomplete",
                    super::rel_to_root(root, &path)
                ))
            }
        }
    }
    Ok(out.into_iter().collect())
}

/// [`declared`] over an explicit registry (the projector passes the one it was given).
pub fn declared_with(root: &Path, registry: &Registry) -> Declared {
    let documents = super::timing::time("declared.documents", || station_documents(root, registry));
    match documents {
        Ok(documents) => declared_from(root, documents),
        Err(issue) => Declared {
            read_issue: Some(issue),
            ..Declared::default()
        },
    }
}

fn declared_from(root: &Path, documents: Vec<String>) -> Declared {
    let history = super::timing::time("declared.history", || {
        let working = super::station_history::discover(root);
        super::station_history::History::read(root, &working)
    });
    with_history(root, documents, history)
}

/// Advisory presence needs all current declarations (including plan-only stations
/// and collisions), but it never folds historical names or chooses work.
pub(super) fn for_brief(root: &Path) -> Declared {
    let documents = Registry::load(&super::default_recipes(root))
        .map_err(|error| format!("recipe registry unreadable: {error}"))
        .and_then(|registry| station_documents(root, &registry));
    match documents {
        Ok(paths) => with_history(
            root,
            paths,
            super::station_history::History::working_only(root),
        ),
        Err(issue) => Declared {
            read_issue: Some(issue),
            ..Declared::default()
        },
    }
}

fn with_history(
    root: &Path,
    documents: Vec<String>,
    history: super::station_history::History,
) -> Declared {
    let mut resolver = HabitResolver::new(root);
    let files = super::timing::time("declared.files", || {
        super::station_files::read_files(&history)
    });
    let read = super::timing::leg("declared.read");
    let with_file: BTreeSet<String> = files.iter().map(|f| f.habit.clone()).collect();
    let mut found: Vec<Station> = Vec::new();
    let mut unplaced: Vec<Unplaced> = Vec::new();
    let mut named: Vec<(String, gaps::StationLine)> = Vec::new();
    let mut texts: Vec<(String, String)> = Vec::new();
    let mut unread: Option<String> = None;
    for rel in documents {
        let text = match std::fs::read_to_string(root.join(&rel)) {
            Ok(text) => text,
            // A document that is not text declares nothing; one that cannot be read may declare
            // anything, so the set is incomplete.
            Err(error) if error.kind() == std::io::ErrorKind::InvalidData => continue,
            Err(error) => {
                unread.get_or_insert_with(|| {
                    format!(
                        "{rel} could not be read ({error}), so the station declaration set is \
                         incomplete"
                    )
                });
                continue;
            }
        };
        read_document(
            &rel,
            &text,
            &mut |habit| resolver.resolve(habit),
            &with_file,
            &mut found,
            &mut unplaced,
            &mut named,
        );
        texts.push((rel, text));
    }
    drop(read);
    let _classify = super::timing::leg("declared.classify");
    let (mut stations, mut collisions) = refuse_collisions(found);
    let lines = super::station_files::classify(&files, &history, named);
    stations.extend(super::station_files::stations_of(
        Some(root),
        &files,
        &history,
        &lines,
    ));
    let (superseded, named_not_station) =
        positions(&texts, &stations, &unplaced, &collisions, &lines);
    let read_issue = unread.or(resolver.issue);
    // Partial declarations are never used (P2c ruling 5): an incomplete set carries its reason
    // and no station, so no reader or verb can act on a line a hidden document may collide with.
    if read_issue.is_some() {
        stations.clear();
        collisions.clear();
        unplaced.clear();
    }
    Declared {
        stations,
        unplaced,
        collisions,
        read_issue,
        superseded,
        named_not_station,
        current_bodies: texts
            .iter()
            .map(|(_, text)| super::body_cid(text))
            .collect(),
        mapped: HashSet::new(),
        mappings: Vec::new(),
        files,
        lines,
        history,
    }
}

/// The positional ids of each document's NAMED lines, on its current body: those whose line is
/// now a placed station (superseded, §7.3), and those whose named line is not a station, with why.
/// Ids come from [`gaps::decompose`], the one positional numbering, so they are the ids the
/// projector minted before the line was named. A line that is unplaced or colliding is not a
/// station, and keeps its positional item.
type Positions = (HashSet<(Cid, String)>, HashMap<(Cid, String), String>);

fn positions(
    texts: &[(String, String)],
    stations: &[Station],
    unplaced: &[Unplaced],
    collisions: &[Collision],
    lines: &[PlanLine],
) -> Positions {
    let mut superseded = HashSet::new();
    let mut named = HashMap::new();
    for (rel, text) in texts {
        // A reference line stands for its declared station, so it mints no positional item and
        // its old positional records are history, as a placed station's are (§8).
        let placed: HashSet<usize> = stations
            .iter()
            .filter(|s| &s.path == rel)
            .map(|s| s.line)
            .chain(
                lines
                    .iter()
                    .filter(|l| &l.path == rel && l.class == LineClass::Reference)
                    .map(|l| l.line),
            )
            .collect();
        let mut why: HashMap<usize, String> = unplaced
            .iter()
            .filter(|u| &u.path == rel)
            .map(|u| (u.line, u.reason.clone()))
            .chain(
                lines
                    .iter()
                    .filter(|l| &l.path == rel && l.class != LineClass::Reference)
                    .map(|l| (l.line, l.reading.clone())),
            )
            .collect();
        for collision in collisions {
            for at in &collision.at {
                if let Some((path, line)) = at.rsplit_once(':') {
                    if path == rel {
                        if let Ok(line) = line.parse::<usize>() {
                            why.insert(
                                line,
                                format!(
                                    "`{}` is declared more than once under one habit",
                                    collision.address
                                ),
                            );
                        }
                    }
                }
            }
        }
        if placed.is_empty() && why.is_empty() {
            continue;
        }
        let body = super::body_cid(text);
        let decomposition = gaps::decompose(&gaps::slug_for(Path::new(rel)), text, Vec::new());
        for item in decomposition.items {
            if placed.contains(&item.line) {
                superseded.insert((body, item.id));
            } else if let Some(reason) = why.get(&item.line) {
                named.insert((body, item.id), reason.clone());
            }
        }
    }
    (superseded, named)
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
        declaration: None,
    }
}

/// One document's lines, resolved: stations whose habit resolves, the rest unplaced.
fn read_document(
    rel: &str,
    text: &str,
    resolve: &mut dyn FnMut(&str) -> Result<(), String>,
    with_file: &BTreeSet<String>,
    found: &mut Vec<Station>,
    unplaced: &mut Vec<Unplaced>,
    named: &mut Vec<(String, gaps::StationLine)>,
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
        if let Err(reason) = resolve(&line.habit) {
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
        // A habit with a stations file declares its stations there; the line is read by §8.
        if with_file.contains(&line.habit) {
            named.push((rel.to_string(), line));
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

/// The repository's declarations, read for a document that can be read, else `None`.
///
/// This is [`declared`] itself, the one lookup: a document outside the recipe stages declares no
/// station, however its lines are spelled, and its checkboxes stay positional (§5). Every readable
/// document gets the walk, even one with no named line: its positional items are labelled against
/// it, and a station once declared there reads `undeclared` (§5, Q2).
pub fn declared_for(root: &Path, rel: &str) -> Option<Declared> {
    std::fs::metadata(root.join(rel)).ok()?;
    Some(declared(root))
}

/// The stations of a set of captured documents, read from their bytes alone (the immutable view,
/// which cannot consult the working tree). The same rules as [`declared`]: every document's lines
/// are read before collisions are checked, so a live copy and its `held/` copy refuse each other,
/// and each habit is validated by `resolve` (the view passes the captured habit declarations).
pub fn declared_captured(
    documents: &[(String, String)],
    resolve: &mut dyn FnMut(&str) -> Result<(), String>,
) -> Declared {
    declared_captured_with_history(documents, resolve, super::station_history::History::none())
}

/// A view can capture the habit's stations file along with the documents referring to it.
pub(crate) fn declared_captured_with_history(
    documents: &[(String, String)],
    resolve: &mut dyn FnMut(&str) -> Result<(), String>,
    history: super::station_history::History,
) -> Declared {
    let mut found = Vec::new();
    let mut unplaced = Vec::new();
    let mut named = Vec::new();
    let files = super::station_files::read_files(&history);
    let with_file = files.iter().map(|f| f.habit.clone()).collect();
    for (rel, text) in documents {
        read_document(
            rel,
            text,
            resolve,
            &with_file,
            &mut found,
            &mut unplaced,
            &mut named,
        );
    }
    let (mut stations, collisions) = refuse_collisions(found);
    let lines = super::station_files::classify(&files, &history, named);
    stations.extend(super::station_files::stations_of(
        None, &files, &history, &lines,
    ));
    let (superseded, named_not_station) =
        positions(documents, &stations, &unplaced, &collisions, &lines);
    Declared {
        stations,
        unplaced,
        collisions,
        read_issue: None,
        superseded,
        named_not_station,
        current_bodies: documents
            .iter()
            .map(|(_, text)| super::body_cid(text))
            .collect(),
        mapped: HashSet::new(),
        mappings: Vec::new(),
        files,
        lines,
        history,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// P2b ruling 1: one path the walk could not traverse makes the whole set incomplete, and the
    /// error names that path; a partial set is never returned as the set.
    #[test]
    fn a_traversal_error_makes_the_declaration_set_incomplete() {
        let dir = tempfile::TempDir::new().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("plans")).unwrap();
        std::fs::write(root.join("plans/a.md"), "# A\n").unwrap();
        let read = documents_from(root, [Ok(root.join("plans/a.md"))]).unwrap();
        assert_eq!(read, vec!["plans/a.md".to_string()]);
        let issue = documents_from(
            root,
            [
                Ok(root.join("plans/a.md")),
                Err((root.join("plans/hidden"), "permission denied".to_string())),
            ],
        )
        .unwrap_err();
        assert!(
            issue.contains("plans/hidden could not be traversed"),
            "{issue}"
        );
        assert!(issue.contains("incomplete"), "{issue}");
    }

    /// P2c ruling 5: a matched path whose metadata cannot be read (a dangling link, say) makes
    /// the set incomplete; it is never silently skipped as a non-file.
    #[test]
    fn unreadable_metadata_on_a_matched_path_makes_the_set_incomplete() {
        let dir = tempfile::TempDir::new().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("plans")).unwrap();
        std::os::unix::fs::symlink(root.join("plans/missing.md"), root.join("plans/ghost.md"))
            .unwrap();
        let issue = documents_from(root, [Ok(root.join("plans/ghost.md"))]).unwrap_err();
        assert!(
            issue.contains("plans/ghost.md could not be read"),
            "{issue}"
        );
        assert!(issue.contains("incomplete"), "{issue}");
    }

    /// P2c ruling 5: when one document cannot be read, the set carries its reason and no station
    /// from the documents that could: partial declarations are never used.
    #[test]
    fn a_document_read_failure_keeps_no_partial_declarations() {
        let dir = tempfile::TempDir::new().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join(".epr-meta")).unwrap();
        std::fs::write(
            root.join(".epr-meta/h.habit.md"),
            "---\nepr-habit-version: 1\nid: h\nstatus: red\nactive: false\ninvariant: I\n\
             retire-when: R\nchecks: [echo fixture]\n---\n",
        )
        .unwrap();
        std::fs::write(root.join("plan.md"), "- [ ] **S — a station** (serves h)\n").unwrap();
        let whole = declared_from(root, vec!["plan.md".into()]);
        assert_eq!(whole.read_issue, None);
        assert_eq!(whole.stations.len(), 1, "the fixture declares S");
        let partial = declared_from(root, vec!["plan.md".into(), "gone.md".into()]);
        assert!(
            partial
                .read_issue
                .as_deref()
                .is_some_and(|i| i.contains("gone.md")),
            "{:?}",
            partial.read_issue
        );
        assert!(partial.stations.is_empty(), "no station from a partial set");
        assert!(require_complete(&partial)
            .unwrap_err()
            .to_string()
            .contains("declarations incomplete: gone.md"));
    }

    /// P2c ruling 1: the one join. A commitment satisfying a station's intent joins that station;
    /// with a slot 1 that says otherwise it is malformed, never a commitment on no station.
    #[test]
    fn a_label_disagreeing_with_satisfies_joins_as_malformed() {
        let (intent, _) = intent_for("h", "S").unwrap();
        let commitment = |label: &str| elohim_epr_rea::Commitment {
            action: ReaVerb::Produce,
            provider: AgentRef("agent:x@y".into()),
            receiver: AgentRef("repo:fixture/stations".into()),
            resource_spec: ResourceSpec {
                classified_as: vec!["gap:claimed".into(), label.into()],
                quantity: None,
            },
            in_scope_of: intent,
            valid_from: None,
            valid_until: None,
            state: elohim_epr_rea::CommitmentState::Active,
            satisfies: vec![intent],
            bound: None,
        };
        assert_eq!(
            station_join(&[], &commitment("h/S")),
            StationJoin::Station {
                address: "h/S".into(),
                intent
            }
        );
        // The intent's own record, or any record naming the address, shows `satisfies` to be a
        // station's intent whatever the label says.
        let (_, record) = intent_for("h", "S").unwrap();
        let records = vec![(intent, FlowRecord::Intent(record))];
        assert!(matches!(
            station_join(&records, &commitment("h/Z")),
            StationJoin::Disagrees { .. }
        ));
        let named = vec![(
            atom_cid(&"another claim".to_string()).unwrap(),
            FlowRecord::Commitment(commitment("h/S")),
        )];
        assert!(matches!(
            station_join(&named, &commitment("h/Z")),
            StationJoin::Disagrees { .. }
        ));
        assert_eq!(
            station_join(&records, &commitment("gap#3")),
            StationJoin::Disagrees {
                address: "h/S".into(),
                intent,
                label: Some("gap#3".into())
            }
        );
    }
}
