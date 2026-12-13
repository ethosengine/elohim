//! Arrival names the session's stations (station-identity design, "Arrival names the session's
//! stations"; brief T7).
//!
//! The SessionStart headline pass is shared and runs before the arriving session exists, so it
//! cannot name "this session". It is keyed instead. [`pass`] runs where `epr flow report
//! --headline` runs and [`write`] leaves one small file, [`ARRIVAL_REL`], with:
//!
//! - for each claimant session label (a claim's `session:` slot), its claimed and unfulfilled
//!   stations: the address, the document and line it is declared at, and the commitment CID;
//! - the count of unclaimed (`open`) stations under the habits flagged `active: true` in the
//!   register, and the next one: a station whose predecessors are all done before one still
//!   waiting (design 2026-12-10 §15 item 6), then in the order `epr flow context` ranks (covenant
//!   priority, then source order, then the address);
//! - the time of the pass.
//!
//! It reads this checkout's own flow ledger, its declarations and its habit register: no other
//! store, and nothing that crosses devices. Its work is one declaration walk and one state
//! computation per declared station, the same lookups `context` makes for one document.
//!
//! [`arrival`] is the reader an arriving session runs (`epr flow stations --arrival --session
//! <id>`): it reads that file once and selects, by the session envelope's own comparison
//! ([`crate::session_envelope::same_session`]), the session's own row and the rows of its
//! earlier generations. It prints a few lines, and says in one line when the file is absent or
//! unreadable; it is never an error.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use cid::Cid;
use elohim_epr_rea::{FlowRecord, FlowStore};
use serde::{Deserialize, Serialize};

use super::{reconciliation, registers, station_order, stations, FlowResult};
use std::process::ExitCode;

/// Where the pass leaves its rows, under the checkout root.
pub const ARRIVAL_REL: &str = ".eprfs/status/stations-arrival.json";
/// The file's schema tag.
/// `@2` (review of 592cddbc25): crossed claims annotate only. A file of an earlier version is
/// recomputed by [`arrival`], never trusted.
pub const VERSION: &str = "stations-arrival@2";
/// The slot a claim names its session in (`claim.rs`).
const SESSION_SLOT: &str = "session:";
/// The most stations listed on one line before the rest are counted.
const LISTED: usize = 3;
/// The words of a station's title the `next:` line carries.
const TITLE_WORDS: usize = 10;

/// One claimed, unfulfilled station as the pass found it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Held {
    /// `<habit>/<name>`.
    pub address: String,
    /// The repository-relative document that declares it now.
    pub path: String,
    pub line: usize,
    /// The CID of the standing claim (the station's newest commitment).
    pub commitment: String,
}

/// The next unclaimed station under an active habit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Next {
    pub address: String,
    pub path: String,
    pub line: usize,
    pub title: String,
    /// The predecessors it waits on, as `<address> (<state>)`. Empty unless every open station
    /// under the active habits waits on one: a waiting station is next only then.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waiting_on: Vec<String>,
}

/// The unclaimed stations under the active habits.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Unclaimed {
    /// The habits flagged `active: true` in the register, in register order.
    pub active_habits: Vec<String>,
    pub count: usize,
    /// Open stations under the active habits left out of `count` and `next`: those in a `held/`
    /// plan or whose `requires_env` the substrate does not satisfy.
    #[serde(default)]
    pub excluded: usize,
    pub next: Option<Next>,
}

/// A bound crossed standing claim on a local candidate, as the pass found it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrossedClaim {
    pub address: String,
    /// The sending device's did:key.
    pub device: String,
    /// The sending store's incarnation.
    pub store: String,
}

/// The pass's file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pass {
    pub version: String,
    /// Unix seconds when the pass ran.
    pub at: u64,
    /// Claimant session label → its claimed, unfulfilled stations, in declaration order.
    pub sessions: BTreeMap<String, Vec<Held>>,
    pub unclaimed: Unclaimed,
    /// Why the pass could not read its inputs, when it could not. No row is written then: a
    /// partial reading is never presented as the whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable: Option<String>,
    /// The candidates a bound crossed standing claim stood on when the pass ran (design §8). A
    /// crossed claim annotates and never suppresses: the station stays counted and can be `next`
    /// whatever the claim says. The reader shows the annotation only while the claim still holds
    /// (the device admitted, its statement binding, the chain still claimed). Suppression is a
    /// later station that waits on repair inside each verb, historical declarations and binding
    /// persistence (review of 592cddbc25, items 6, 7 and 9).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub crossed_claims: Vec<CrossedClaim>,
    /// The flow log's length in bytes when the pass ran: a reader that finds it longer re-reads
    /// the crossed chains before applying a claim.
    #[serde(default)]
    pub ledger_end: u64,
    /// The devices station records have folded from, as their short did:key.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folded_from: Vec<String>,
}

impl Pass {
    fn empty(at: u64) -> Self {
        Self {
            version: VERSION.to_string(),
            at,
            sessions: BTreeMap::new(),
            unclaimed: Unclaimed::default(),
            unavailable: None,
            crossed_claims: Vec::new(),
            ledger_end: 0,
            folded_from: Vec::new(),
        }
    }

    fn unavailable(at: u64, reason: String) -> Self {
        Self {
            unavailable: Some(reason),
            ..Self::empty(at)
        }
    }
}

/// Unix seconds now. The pass's age is wall-clock by nature: it answers how long ago the shared
/// pass ran, which no commit date can.
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Compute the arrival rows for this checkout at `at`.
pub fn pass(root: &Path, at: u64) -> Pass {
    pass_with(root, at, &|records, declared| {
        super::station_crossing::readings(root, records, declared)
    })
}

/// How a pass reads the crossed stations of a ledger against this checkout's declarations.
pub type CrossedReader<'a> = dyn Fn(&[(Cid, FlowRecord)], &stations::Declared) -> Vec<super::station_crossing::CrossedReading>
    + 'a;

/// [`pass`], with the crossed readings named. They only annotate: the count and `next` are the
/// local candidates' whatever they say.
pub fn pass_with(root: &Path, at: u64, crossed: &CrossedReader<'_>) -> Pass {
    let declared = stations::declared(root);
    if let Some(issue) = &declared.read_issue {
        return Pass::unavailable(at, format!("station declarations unavailable: {issue}"));
    }
    let register = match registers::read_habits(root) {
        Ok(register) => register,
        Err(error) => return Pass::unavailable(at, format!("habit register unreadable: {error}")),
    };
    let ledger_end = super::station_crossing::ledger_len(root);
    let all_records =
        match super::ledger_view::open_raw_for_crossing(root).and_then(|store| store.records()) {
            Ok(records) => records,
            Err(error) => return Pass::unavailable(at, format!("flow ledger unreadable: {error}")),
        };
    // Crossed records only inform: a bound crossed standing claim is recorded beside its
    // candidate as an annotation, and never leaves it out of the count or `next` (design §8).
    let crossed = crossed(&all_records, &declared);
    let claimed_elsewhere: BTreeMap<&str, (&str, &str)> = crossed
        .iter()
        .filter(|r| r.bound && r.claimed)
        .map(|r| (r.address.as_str(), (r.device.as_str(), r.store.as_str())))
        .collect();
    let records = super::station_crossing::local_records(all_records.clone());
    let mut out = Pass::empty(at);
    out.ledger_end = ledger_end;
    out.folded_from = folded_from(&all_records);
    let active: Vec<&registers::HabitEntry> = register.iter().filter(|h| h.active).collect();
    out.unclaimed.active_habits = active.iter().map(|h| h.id.clone()).collect();
    let active_ids: BTreeSet<&str> = active.iter().map(|h| h.id.as_str()).collect();
    let priority = |habit: &str| {
        register
            .iter()
            .find(|h| h.id == habit)
            .and_then(|h| h.priority)
            .unwrap_or(usize::MAX)
    };
    let plate = super::scope::Plate::load(root);
    let mut doc_requires: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut candidates: Vec<&stations::Station> = Vec::new();
    // Each station's state as this pass reads it, so a candidate's predecessors read the same.
    let mut states: HashMap<&str, &'static str> = HashMap::new();
    for station in &declared.stations {
        let Ok(intent) = station.intent.parse::<Cid>() else {
            continue;
        };
        // A station of a stations file reads its lineage folded in, as `context` does, and one
        // only the working tree declares is not claimable yet (design 2026-12-10 §7, §8).
        let state = match &station.declaration {
            Some(d) if d.uncommitted => continue,
            Some(_) => reconciliation::station_state_folded(root, &records, station),
            None => reconciliation::station_state(root, &records, &intent),
        };
        states.insert(station.address.as_str(), state);
        match state {
            "claimed" => {
                let Some((commitment, session)) =
                    standing_session(&records, &stations::folded_intents(station))
                else {
                    continue;
                };
                out.sessions.entry(session).or_default().push(Held {
                    address: station.address.clone(),
                    path: station.path.clone(),
                    line: station.line,
                    commitment: commitment.to_string(),
                });
            }
            "open" if active_ids.contains(station.habit.as_str()) => {
                // A declared station's requirement is its parsed file's (design 2026-12-10 §8),
                // never a second reading of the file's text.
                let doc: &[String] = match &station.declaration {
                    Some(d) => &d.file_requires_env,
                    None => doc_requires
                        .entry(station.path.as_str())
                        .or_insert_with(|| plate.doc_requires(&root.join(&station.path))),
                };
                if plate.excludes(&station.path, &station.requires_env, doc) {
                    out.unclaimed.excluded += 1;
                } else {
                    if let Some((device, store)) = claimed_elsewhere.get(station.address.as_str()) {
                        out.crossed_claims.push(CrossedClaim {
                            address: station.address.clone(),
                            device: (*device).to_string(),
                            store: (*store).to_string(),
                        });
                    }
                    candidates.push(station);
                }
            }
            _ => {}
        }
    }
    out.unclaimed.count = candidates.len();
    // A station whose predecessors are all done comes before one still waiting; the order within
    // each group is unchanged. Waiting is shown, never a reason to leave a station out (§6).
    let waiting_on = |station: &stations::Station| -> Vec<String> {
        station_order::waiting_on(&declared, station, |p| {
            states.get(p.address.as_str()).map_or_else(
                || reconciliation::station_state_folded(root, &records, p).to_string(),
                |state| state.to_string(),
            )
        })
        .map(|w| w.on())
        .unwrap_or_default()
    };
    let mut ranked: Vec<(&stations::Station, Vec<String>)> =
        candidates.into_iter().map(|s| (s, waiting_on(s))).collect();
    ranked.sort_by(|(a, wa), (b, wb)| {
        (
            !wa.is_empty(),
            priority(&a.habit),
            &a.path,
            a.line,
            &a.address,
        )
            .cmp(&(
                !wb.is_empty(),
                priority(&b.habit),
                &b.path,
                b.line,
                &b.address,
            ))
    });
    out.unclaimed.next = ranked.into_iter().next().map(|(s, waiting_on)| Next {
        address: s.address.clone(),
        path: s.path.clone(),
        line: s.line,
        title: s.title.clone(),
        waiting_on,
    });
    out
}

/// The devices crossed station records have folded from, as short did:keys.
fn folded_from(records: &[(Cid, FlowRecord)]) -> Vec<String> {
    let devices: std::collections::BTreeSet<String> = records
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
    devices.into_iter().collect()
}

/// The station's newest commitment and the session label it names, when it names one.
fn standing_session(
    records: &[(Cid, FlowRecord)],
    intents: &[(Cid, Option<String>)],
) -> Option<(Cid, String)> {
    let newest = reconciliation::newest_commitment_among(records, intents)?;
    records.iter().find_map(|(cid, record)| match record {
        FlowRecord::Commitment(c) if *cid == newest => {
            stations::slot(&c.resource_spec.classified_as, SESSION_SLOT)
                .map(|session| (newest, session.to_string()))
        }
        _ => None,
    })
}

/// Write the pass's file atomically (a sibling temporary file, then a rename).
pub fn write(root: &Path, pass: &Pass) -> std::io::Result<()> {
    let path = root.join(ARRIVAL_REL);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let partial = path.with_extension(format!("json.{}.partial", std::process::id()));
    let bytes = serde_json::to_vec_pretty(pass).map_err(std::io::Error::other)?;
    std::fs::write(&partial, bytes)?;
    std::fs::rename(&partial, &path).inspect_err(|_| {
        let _ = std::fs::remove_file(&partial);
    })
}

/// The versions of the pass file this reader knows to be earlier than [`VERSION`]. Such a file is
/// never trusted (an `@1` pass could carry a count that crossed claims had lowered): the reader
/// says the headline pass is recomputing it, and that pass replaces it. Any other version is a
/// later binary's: it reads as unreadable and no pass of this binary overwrites it (final review of
/// 92d865561d).
const EARLIER: [&str; 1] = ["stations-arrival@1"];

/// The headline writers' lock beside the pass file. A pass holds it from before it reads its inputs
/// until its file is published, so passes serialize (last review of da1a5b0766).
const ARRIVAL_LOCK_REL: &str = ".eprfs/status/stations-arrival.lock";

/// How long a headline pass waits for another pass to finish before it skips publishing: the
/// headline runs inside a SessionStart hook's budget. The pass holding the lock publishes, and a
/// later headline pass recomputes.
pub const ARRIVAL_LOCK_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// The `version` a pass file's bytes declare, when they parse as JSON and carry one.
fn file_version(bytes: &[u8]) -> Option<String> {
    serde_json::from_slice::<serde_json::Value>(bytes)
        .ok()?
        .get("version")?
        .as_str()
        .map(str::to_string)
}

/// The pass file's bytes, `None` when it is absent.
fn current_file(root: &Path) -> std::io::Result<Option<Vec<u8>>> {
    match std::fs::read(root.join(ARRIVAL_REL)) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// What [`publish`] did.
#[derive(Debug, PartialEq, Eq)]
pub enum Published {
    /// The pass is the file now.
    Written,
    /// The file was left as it is, for the reason given.
    Kept(String),
    /// Another pass held the writers' lock past the wait: this pass computed and published nothing,
    /// and that pass publishes.
    Busy,
}

/// Compute a pass with `compute` and publish it, holding the headline writers' lock across both
/// (last review of da1a5b0766). Passes therefore serialize: a pass that began after another
/// published reads the newer ledger, and the published file is never older than a pass that
/// finished after it. A pass that cannot take the lock within `wait` publishes nothing
/// ([`Published::Busy`]). A file of a version this binary does not know (a later binary's) is never
/// overwritten. A writer outside the lock (a binary from before it) that changes the file while
/// this pass computes is answered by computing once more, under the lock, and publishing that.
///
/// # Errors
///
/// When the lock, the file or the replacement cannot be read or written.
pub fn publish(
    root: &Path,
    compute: &dyn Fn() -> Pass,
    wait: std::time::Duration,
) -> std::io::Result<Published> {
    let lock_path = root.join(ARRIVAL_LOCK_REL);
    if let Some(parent) = lock_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&lock_path)?;
    let deadline = std::time::Instant::now() + wait;
    loop {
        match lock.try_lock() {
            Ok(()) => break,
            Err(std::fs::TryLockError::WouldBlock) => {
                if std::time::Instant::now() >= deadline {
                    return Ok(Published::Busy);
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            Err(std::fs::TryLockError::Error(error)) => return Err(error),
        }
    }
    let published = (|| {
        let later = |bytes: Option<&[u8]>| {
            bytes
                .and_then(file_version)
                .filter(|version| version != VERSION && !EARLIER.contains(&version.as_str()))
        };
        let before = current_file(root)?;
        if let Some(version) = later(before.as_deref()) {
            return Ok(Published::Kept(format!(
                "it is `{version}`, a version this binary does not know; a later binary's pass is \
                 never overwritten"
            )));
        }
        let mut pass = compute();
        let current = current_file(root)?;
        if current != before {
            if let Some(version) = later(current.as_deref()) {
                return Ok(Published::Kept(format!(
                    "it is `{version}`, a version this binary does not know; a later binary's \
                     pass is never overwritten"
                )));
            }
            pass = compute();
        }
        write(root, &pass).map(|()| Published::Written)
    })();
    lock.unlock()?;
    published
}

/// Run the pass and publish its file ([`publish`]). A failure, or a skip because another pass held
/// the lock, is said on stderr and never fails the headline.
pub fn pass_and_write(root: &Path) {
    match publish(root, &|| pass(root, now()), ARRIVAL_LOCK_WAIT) {
        Ok(Published::Written) => {}
        Ok(Published::Kept(reason)) => {
            eprintln!("stations: arrival pass not written ({ARRIVAL_REL}): {reason}");
        }
        Ok(Published::Busy) => eprintln!(
            "stations: arrival pass not written ({ARRIVAL_REL}): another headline pass holds the \
             writers' lock and publishes; the next headline pass recomputes"
        ),
        Err(error) => eprintln!("stations: arrival pass not written ({ARRIVAL_REL}): {error}"),
    }
}

/// How the arriving session relates to its envelope on this device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Generation {
    /// The label this session's live generation records its claims under.
    Live(String),
    /// The newest generation of this session is closed and its successor has not opened yet
    /// (arrival can run before `epr session open`): every row of this session is an earlier
    /// generation's.
    SuccessorPending,
}

/// The lines an arriving session `session` is shown, from the pass file's bytes (`None` when
/// the file is absent), `now` and the session's [`Generation`].
pub fn render(
    file: Option<Result<Vec<u8>, String>>,
    session: &str,
    generation: &Generation,
    now: u64,
) -> Vec<String> {
    render_with(file, session, generation, now, &|_| false)
}

/// [`render`], with the check the reader re-makes for every crossed claim the pass recorded
/// (design §6, §8): a claim whose device is no longer admitted, whose statement no longer binds or
/// whose chain no longer stands loses its annotation. The count and `next` never depend on it.
pub fn render_with(
    file: Option<Result<Vec<u8>, String>>,
    session: &str,
    generation: &Generation,
    now: u64,
    holds: &dyn Fn(&CrossedClaim) -> bool,
) -> Vec<String> {
    let bytes = match file {
        None => {
            return vec![format!(
                "stations: no arrival pass on this device yet ({ARRIVAL_REL} is written by the \
                 SessionStart headline pass, `epr flow report --headline`)"
            )]
        }
        Some(Err(error)) => return vec![format!("stations: arrival pass unreadable: {error}")],
        Some(Ok(bytes)) => bytes,
    };
    let pass: Pass = match serde_json::from_slice(&bytes) {
        Ok(pass) => pass,
        Err(error) => return vec![format!("stations: arrival pass unreadable: {error}")],
    };
    if pass.version != VERSION {
        return vec![format!(
            "stations: arrival pass unreadable: it is `{}`, and this reader reads `{VERSION}`",
            pass.version
        )];
    }
    let from = if pass.folded_from.is_empty() {
        "no other device yet".to_string()
    } else {
        pass.folded_from.join(", ")
    };
    let head = format!(
        "stations as of {} s ago, from this device's ledger and what has folded from {from}",
        now.saturating_sub(pass.at)
    );
    if let Some(reason) = &pass.unavailable {
        return vec![format!("{head}: {reason}")];
    }
    let mut lines = vec![format!("{head}:")];
    let own = match generation {
        Generation::Live(label) => pass.sessions.get(label),
        Generation::SuccessorPending => None,
    };
    let earlier: Vec<(&String, &Vec<Held>)> = pass
        .sessions
        .iter()
        .filter(|(label, _)| crate::session_envelope::same_session(label, session))
        .filter(|(label, _)| !matches!(generation, Generation::Live(own) if own == *label))
        .collect();
    if let Some(held) = own {
        lines.push(format!("  yours: {}", listed(held)));
    }
    for (label, held) in &earlier {
        lines.push(format!(
            "  your predecessor's ({label}), not inherited: {}",
            listed(held)
        ));
        for station in held.iter().take(LISTED) {
            lines.push(format!(
                "    claim it as your own: epr flow claim --on {} --session {session} --supersede",
                station.address
            ));
        }
        if held.len() > LISTED {
            lines.push(format!("    +{} more", held.len() - LISTED));
        }
    }
    if own.is_none() && earlier.is_empty() {
        lines.push("  this session holds no station claim here".to_string());
    }
    let mut elsewhere: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for claim in pass.crossed_claims.iter().filter(|claim| holds(claim)) {
        elsewhere
            .entry(claim.device.as_str())
            .or_default()
            .insert(claim.address.as_str());
    }
    lines.push(unclaimed_line(&pass.unclaimed));
    for (device, addresses) in &elsewhere {
        lines.push(format!(
            "  also claimed on {}: {} (crossed records; information only, still counted here)",
            super::station_crossing::short_device(device),
            addresses.iter().copied().collect::<Vec<_>>().join(", ")
        ));
    }
    lines
}

fn listed(held: &[Held]) -> String {
    let mut parts: Vec<String> = held
        .iter()
        .take(LISTED)
        .map(|h| format!("{} ({}:{})", h.address, h.path, h.line))
        .collect();
    if held.len() > LISTED {
        parts.push(format!("and {} more", held.len() - LISTED));
    }
    parts.join(", ")
}

fn unclaimed_line(unclaimed: &Unclaimed) -> String {
    if unclaimed.active_habits.is_empty() {
        return "  unclaimed under active habits: none flagged active in the register".to_string();
    }
    let next = match &unclaimed.next {
        Some(next) if next.waiting_on.is_empty() => format!(
            "; next: {} — {}",
            next.address,
            first_words(&next.title, TITLE_WORDS)
        ),
        Some(next) => format!(
            "; next: {} — {}; waiting on {} (every open station waits)",
            next.address,
            first_words(&next.title, TITLE_WORDS),
            next.waiting_on.join(", ")
        ),
        None => String::new(),
    };
    let left_out = match unclaimed.excluded {
        0 => "held and out-of-scope stations not counted".to_string(),
        n => format!("{n} held or out of scope, not counted"),
    };
    format!(
        "  unclaimed under active habits ({}): {} ({left_out}){next}",
        unclaimed.active_habits.join(", "),
        unclaimed.count
    )
}

fn first_words(text: &str, n: usize) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.len() <= n {
        words.join(" ")
    } else {
        format!("{} …", words[..n].join(" "))
    }
}

/// `epr flow stations --arrival --session <id>`: read the pass file once and print this
/// session's lines.
pub fn arrival(root: &Path, session: &str) -> Vec<String> {
    let file = match std::fs::read(root.join(ARRIVAL_REL)) {
        Ok(bytes) => Some(Ok(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => Some(Err(error.to_string())),
    };
    // A file of a known earlier version is never trusted, and this reader runs no pass of its own:
    // it sits inside the two-second arrival hook, so the headline pass recomputes the file (final
    // review of 92d865561d). A later version falls through and reads as unreadable.
    if let Some(Ok(bytes)) = &file {
        if let Some(version) = file_version(bytes).filter(|v| EARLIER.contains(&v.as_str())) {
            return vec![format!(
                "stations: arrival pass is `{version}`, an earlier version this reader never \
                 trusts; recomputing: the SessionStart headline pass (`epr flow report \
                 --headline`) rewrites it at `{VERSION}`"
            )];
        }
    }
    let generation = match crate::session_envelope::arrival_generation(session) {
        Some(label) => Generation::Live(label),
        None => Generation::SuccessorPending,
    };
    let at_pass = file
        .as_ref()
        .and_then(|file| file.as_ref().ok())
        .and_then(|bytes| serde_json::from_slice::<Pass>(bytes).ok())
        .map_or(0, |pass| pass.ledger_end);
    // The crossed chains as they read now, re-read only when the log has grown since the pass.
    let current: std::cell::OnceCell<Vec<super::station_crossing::CrossedReading>> =
        std::cell::OnceCell::new();
    let holds = |claim: &CrossedClaim| {
        if !super::station_crossing::bound_now(root, &claim.device, &claim.store) {
            return false;
        }
        if super::station_crossing::ledger_len(root) == at_pass {
            return true;
        }
        current
            .get_or_init(|| {
                super::ledger_view::open_raw_for_crossing(root)
                    .and_then(|store| store.records())
                    .map(|records| {
                        super::station_crossing::readings(root, &records, &stations::declared(root))
                    })
                    .unwrap_or_default()
            })
            .iter()
            .any(|r| {
                r.bound
                    && r.claimed
                    && r.address == claim.address
                    && r.device == claim.device
                    && r.store == claim.store
            })
    };
    render_with(file, session, &generation, now(), &holds)
}

/// `epr flow stations --arrival [--session <id>] [--root DIR]`: the arriving session's stations,
/// selected from the rows the SessionStart headline pass wrote ([`arrival`]). A few lines and exit
/// 0 once a session is named: an absent or unreadable pass is said in one line, never an error.
pub(super) fn run(args: &[String]) -> FlowResult<ExitCode> {
    let (opts, rest) = super::parse_global(args)?;
    if super::wants_help(&rest) || !rest.iter().any(|a| a == "--arrival") {
        println!(
            "usage: epr flow stations --arrival [--session <id>] [--root DIR]\n  \
             The stations this session holds, its predecessor's (not inherited), and the next \
             unclaimed station under an active habit, as of the last SessionStart headline pass \
             on this device."
        );
        return Ok(ExitCode::SUCCESS);
    }
    let mut words = rest.iter();
    while let Some(word) = words.next() {
        match word.as_str() {
            "--arrival" => {}
            "--session" => {
                words.next();
            }
            other => {
                return Err(super::FlowError::InvalidArguments(format!(
                    "unknown stations argument `{other}`{}",
                    super::flag_hint(other, &["--arrival", "--session"])
                )))
            }
        }
    }
    let session = match super::take_opt(&rest, "--session")? {
        Some(session) => session,
        None => {
            crate::session_envelope::current_id().map_err(super::FlowError::InvalidArguments)?
        }
    };
    for line in arrival(&opts.root, &session) {
        println!("{line}");
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(address: &str) -> Held {
        Held {
            address: address.into(),
            path: "plans/p.md".into(),
            line: 7,
            commitment: "bafy-commitment".into(),
        }
    }

    fn file(pass: &Pass) -> Option<Result<Vec<u8>, String>> {
        Some(Ok(serde_json::to_vec(pass).unwrap()))
    }

    fn fixture() -> Pass {
        let mut pass = Pass::empty(1_000);
        pass.sessions.insert("s1".into(), vec![held("h/A")]);
        pass.sessions
            .insert("s1/generations/2".into(), vec![held("h/B")]);
        pass.sessions.insert("other".into(), vec![held("h/C")]);
        pass.unclaimed = Unclaimed {
            active_habits: vec!["h".into()],
            count: 2,
            next: Some(Next {
                address: "h/D".into(),
                path: "plans/p.md".into(),
                line: 12,
                title: "one two three four five six seven eight nine ten eleven".into(),
                waiting_on: Vec::new(),
            }),
            ..Unclaimed::default()
        };
        pass
    }

    /// Review of 592cddbc25 and its confirmation (integrator decision A): a crossed claim
    /// annotates and never suppresses. Whether it holds or not when the file is read, the count
    /// and `next` are the local candidates'; only the annotation follows it.
    #[test]
    fn a_crossed_claim_annotates_and_never_moves_the_count_or_next() {
        let root = tempfile::tempdir().unwrap();
        let next = |address: &str, line: usize| Next {
            address: address.into(),
            path: "plans/p.md".into(),
            line,
            title: "the station".into(),
            waiting_on: Vec::new(),
        };
        let mut pass = fixture();
        pass.unclaimed.count = 2;
        pass.unclaimed.next = Some(next("h/A", 3));
        pass.crossed_claims = vec![CrossedClaim {
            address: "h/A".into(),
            device: "did:key:z6MkSibling".into(),
            store: "bafy-store".into(),
        }];
        write(root.path(), &pass).unwrap();
        let read = || Some(Ok(std::fs::read(root.path().join(ARRIVAL_REL)).unwrap()));
        let live = Generation::Live("s1".into());

        let bound = render_with(read(), "s1", &live, 1_000, &|_| true).join("\n");
        assert!(bound.contains("(h): 2 ("), "{bound}");
        assert!(bound.contains("next: h/A"), "{bound}");
        assert!(bound.contains("also claimed on "), "{bound}");

        let revoked = render_with(read(), "s1", &live, 1_000, &|_| false).join("\n");
        assert!(revoked.contains("(h): 2 ("), "{revoked}");
        assert!(revoked.contains("next: h/A"), "{revoked}");
        assert!(!revoked.contains("claimed on "), "{revoked}");

        // Without the crossing reader at all, the complete local candidates read.
        let plain = render(read(), "s1", &live, 1_000).join("\n");
        assert!(
            plain.contains("(h): 2 (") && plain.contains("next: h/A"),
            "{plain}"
        );
    }

    /// Final review of 92d865561d: an `@1` file is never trusted and the reader runs no pass (it
    /// sits in the two-second arrival hook); it says the headline pass is recomputing, and the
    /// headline pass replaces it.
    #[test]
    fn an_earlier_version_file_is_recomputed_by_the_headline_pass_never_trusted() {
        let root = tempfile::tempdir().unwrap();
        let mut old = fixture();
        old.version = "stations-arrival@1".into();
        old.unclaimed.count = 0;
        old.unclaimed.next = None;
        write(root.path(), &old).unwrap();
        let before = std::fs::read(root.path().join(ARRIVAL_REL)).unwrap();
        let lines = arrival(root.path(), "s1");
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].contains("recomputing"), "{lines:?}");
        assert!(!lines[0].contains("(h): 0 ("), "{lines:?}");
        assert_eq!(
            std::fs::read(root.path().join(ARRIVAL_REL)).unwrap(),
            before,
            "the reader never writes"
        );
        assert_eq!(
            publish(root.path(), &fixture, ARRIVAL_LOCK_WAIT).unwrap(),
            Published::Written
        );
        let now: Pass =
            serde_json::from_slice(&std::fs::read(root.path().join(ARRIVAL_REL)).unwrap()).unwrap();
        assert_eq!(now.version, VERSION);
    }

    /// Final review of 92d865561d: a later binary's version reads as unreadable and is never
    /// overwritten, by the reader or by a headline pass.
    #[test]
    fn a_later_version_file_is_unreadable_and_never_overwritten() {
        let root = tempfile::tempdir().unwrap();
        let mut later = fixture();
        later.version = "stations-arrival@3".into();
        write(root.path(), &later).unwrap();
        let before = std::fs::read(root.path().join(ARRIVAL_REL)).unwrap();
        let lines = arrival(root.path(), "s1");
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].contains("unreadable"), "{lines:?}");
        assert!(matches!(
            publish(root.path(), &fixture, ARRIVAL_LOCK_WAIT).unwrap(),
            Published::Kept(reason) if reason.contains("stations-arrival@3")
        ));
        assert_eq!(
            std::fs::read(root.path().join(ARRIVAL_REL)).unwrap(),
            before
        );
    }

    /// The pass a test publishes, with `count` unclaimed and `next` named by `next`.
    fn reading(count: usize, next: &str) -> Pass {
        let mut pass = fixture();
        pass.unclaimed.count = count;
        pass.unclaimed.next = pass.unclaimed.next.take().map(|mut station| {
            station.address = next.to_string();
            station
        });
        pass
    }

    /// Last review of da1a5b0766, the exact interleaving: two headline passes start from the same
    /// file. Pass A reads `h/A` open; a local claim follows; pass B reads it claimed. A publishes
    /// first. B must not lose its fresher reading: the passes serialize on the writers' lock, B
    /// computes after A published, and the file ends as B's.
    #[test]
    fn a_pass_that_finishes_later_is_never_overwritten_by_an_older_reading() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), &fixture()).unwrap();
        let (started, a_started) = std::sync::mpsc::channel::<()>();
        let (release, a_released) = std::sync::mpsc::channel::<()>();
        let claimed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let path = root.path().to_path_buf();
        let a = std::thread::spawn(move || {
            publish(
                &path,
                &|| {
                    started.send(()).unwrap();
                    a_released.recv().unwrap();
                    reading(2, "h/A")
                },
                ARRIVAL_LOCK_WAIT,
            )
            .unwrap()
        });
        a_started.recv().unwrap();
        // The local claim lands while A is still computing; B starts after it.
        claimed.store(true, std::sync::atomic::Ordering::SeqCst);
        let path = root.path().to_path_buf();
        let seen = std::sync::Arc::clone(&claimed);
        let b = std::thread::spawn(move || {
            publish(
                &path,
                &|| {
                    assert!(seen.load(std::sync::atomic::Ordering::SeqCst));
                    reading(1, "h/B")
                },
                std::time::Duration::from_secs(30),
            )
            .unwrap()
        });
        std::thread::sleep(std::time::Duration::from_millis(200));
        release.send(()).unwrap();
        assert_eq!(a.join().unwrap(), Published::Written);
        assert_eq!(b.join().unwrap(), Published::Written);
        let file: Pass =
            serde_json::from_slice(&std::fs::read(root.path().join(ARRIVAL_REL)).unwrap()).unwrap();
        assert_eq!(file.unclaimed.count, 1, "the file is B's reading, not A's");
        assert_eq!(
            file.unclaimed.next.map(|next| next.address),
            Some("h/B".to_string()),
            "the claimed station is never `next`"
        );
    }

    /// A pass that cannot take the writers' lock within its wait publishes nothing; the pass holding
    /// it publishes.
    #[test]
    fn a_pass_that_cannot_wait_skips_publishing() {
        let root = tempfile::tempdir().unwrap();
        let lock_path = root.path().join(ARRIVAL_LOCK_REL);
        std::fs::create_dir_all(lock_path.parent().unwrap()).unwrap();
        let held = std::fs::File::create(&lock_path).unwrap();
        held.lock().unwrap();
        assert_eq!(
            publish(
                root.path(),
                &|| panic!("a skipped pass computes nothing"),
                std::time::Duration::ZERO
            )
            .unwrap(),
            Published::Busy
        );
        assert!(!root.path().join(ARRIVAL_REL).exists());
        held.unlock().unwrap();
    }

    /// A writer outside the lock (a binary from before it) changes the file while a pass computes:
    /// the pass computes once more, under the lock, and publishes that.
    #[test]
    fn a_change_from_outside_the_lock_is_answered_by_recomputing() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), &fixture()).unwrap();
        let calls = std::cell::Cell::new(0);
        let path = root.path().to_path_buf();
        let published = publish(
            root.path(),
            &|| {
                calls.set(calls.get() + 1);
                if calls.get() == 1 {
                    write(&path, &reading(5, "h/Z")).unwrap();
                    reading(2, "h/A")
                } else {
                    reading(1, "h/B")
                }
            },
            ARRIVAL_LOCK_WAIT,
        )
        .unwrap();
        assert_eq!(published, Published::Written);
        assert_eq!(calls.get(), 2);
        let file: Pass =
            serde_json::from_slice(&std::fs::read(root.path().join(ARRIVAL_REL)).unwrap()).unwrap();
        assert_eq!(file.unclaimed.count, 1);
    }

    /// T7b: a predecessor holding several stations is given one claim command per station, up to
    /// the listed few, and told how many more there are.
    #[test]
    fn each_of_a_predecessors_stations_gets_its_own_claim_command() {
        let mut pass = fixture();
        pass.sessions.insert(
            "s1".into(),
            ["h/A", "h/E", "h/F", "h/G", "h/H"].map(held).to_vec(),
        );
        let text = render(
            file(&pass),
            "s1",
            &Generation::Live("s1/generations/2".into()),
            1_000,
        )
        .join("\n");
        for address in ["h/A", "h/E", "h/F"] {
            assert!(
                text.contains(&format!(
                    "epr flow claim --on {address} --session s1 --supersede"
                )),
                "{text}"
            );
        }
        assert!(!text.contains("--on h/G"), "{text}");
        assert!(text.contains("    +2 more"), "{text}");
    }

    /// A successor generation sees its own row as its own, its predecessor's as not inherited
    /// with the claim command, and never another session's row.
    #[test]
    fn a_live_successor_sees_its_own_row_and_its_predecessors_apart() {
        let lines = render(
            file(&fixture()),
            "s1",
            &Generation::Live("s1/generations/2".into()),
            1_412,
        );
        let text = lines.join("\n");
        assert!(
            text.starts_with(
                "stations as of 412 s ago, from this device's ledger and what has folded from \
                 no other device yet:"
            ),
            "{text}"
        );
        assert!(text.contains("  yours: h/B (plans/p.md:7)"), "{text}");
        assert!(
            text.contains("your predecessor's (s1), not inherited: h/A (plans/p.md:7)"),
            "{text}"
        );
        assert!(
            text.contains("epr flow claim --on h/A --session s1 --supersede"),
            "{text}"
        );
        assert!(!text.contains("h/C"), "{text}");
        assert!(
            text.ends_with(
                "unclaimed under active habits (h): 2 (held and out-of-scope stations not \
                 counted); next: h/D — one two three four five six seven eight nine ten …"
            ),
            "{text}"
        );
    }

    /// Before the successor opens, every row of the session is an earlier generation's.
    #[test]
    fn a_pending_successor_reads_every_row_of_its_session_as_a_predecessors() {
        let text = render(file(&fixture()), "s1", &Generation::SuccessorPending, 1_000).join("\n");
        assert!(!text.contains("yours:"), "{text}");
        assert!(
            text.contains("your predecessor's (s1), not inherited"),
            "{text}"
        );
        assert!(
            text.contains("your predecessor's (s1/generations/2), not inherited"),
            "{text}"
        );
    }

    /// Absent, unreadable and foreign files are one line each, never an error.
    #[test]
    fn an_absent_or_unreadable_pass_is_one_line() {
        let live = Generation::Live("s".into());
        for (input, expect) in [
            (None, "no arrival pass on this device yet"),
            (
                Some(Err("permission denied".to_string())),
                "unreadable: permission denied",
            ),
            (Some(Ok(b"{".to_vec())), "arrival pass unreadable"),
        ] {
            let lines = render(input, "s", &live, 0);
            assert_eq!(lines.len(), 1, "{lines:?}");
            assert!(lines[0].contains(expect), "{lines:?}");
        }
        let mut foreign = fixture();
        foreign.version = "stations-arrival@9".into();
        let lines = render(file(&foreign), "s", &live, 0);
        assert_eq!(lines.len(), 1, "{lines:?}");
        let unavailable = Pass::unavailable(5, "flow ledger unreadable: x".into());
        let lines = render(file(&unavailable), "s", &live, 10);
        assert_eq!(
            lines,
            vec![
                "stations as of 5 s ago, from this device's ledger and what has folded from no \
                 other device yet: flow ledger unreadable: x"
                    .to_string()
            ]
        );
    }

    /// A session with no row is told so, and the unclaimed line still follows.
    #[test]
    fn a_session_with_no_claim_is_told_so() {
        let lines = render(
            file(&fixture()),
            "new",
            &Generation::Live("new".into()),
            1_000,
        );
        assert_eq!(lines[1], "  this session holds no station claim here");
        assert!(lines[2].starts_with("  unclaimed under active habits (h): 2"));
    }
}
