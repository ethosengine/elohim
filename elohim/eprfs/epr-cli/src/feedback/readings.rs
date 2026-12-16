//! FB-2c: one device's arrival-ordered records, projected into the FC4 judge's stock.
//! This reader opens only local files and the store's shared read path; it persists nothing.
use super::{claim, judge, Result};
use chrono::{DateTime, FixedOffset};
use elohim_epr_rea::{
    feedback::{Entry, Feedback, Occurrence, Outcome},
    feedback_store::FeedbackStore,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::Path};

/// "An unknown emitter is ordered as the earliest release" (lifecycle spec, section 6).
/// R-e uses this sentinel even when the unit's `known` flag is false.
const UNKNOWN_EMITTER_RELEASE: &str = "0.0.0-0";
const DECLARATION_SCHEMA: &str =
    include_str!("../../../../sdk/schemas/v1/manifest/producer-declaration.schema.json");

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ProducerView {
    producer: String,
    declaration: Value,
    head: String,
    landed_at: String,
    known_releases: BTreeMap<String, String>,
}

struct Declaration {
    value: Value,
    source: String,
    refusal: Option<Value>,
}

impl Declaration {
    fn checked(value: Value, source: String, validator: &jsonschema::Validator) -> Self {
        // Validate the entire declaration BEFORE reading any release from it.
        let refusal = validator.iter_errors(&value).next().map(|error| {
            let schema_path = error.schema_path.to_string();
            json!({"keyword": schema_path.rsplit('/').next().unwrap_or("schema"),
                "place": error.instance_path.to_string(), "schemaPath": schema_path,
                "message": error.to_string()})
        });
        Self {
            value,
            source,
            refusal,
        }
    }

    fn report(producer: &str, declaration: Option<&Self>) -> Value {
        match declaration {
            Some(d) => {
                let mut row = json!({"producer":producer,"source":d.source,
                    "state":if d.refusal.is_some() { "refused" } else { "read" }});
                if let Some(refusal) = &d.refusal {
                    row["refusal"] = refusal.clone();
                }
                row
            }
            None => json!({"producer":producer,"source":"none","state":"absent"}),
        }
    }
}

fn emitter(o: &Occurrence) -> Option<&str> {
    o.detail.get("emitter").and_then(Value::as_str)
}

fn release(emitter: Option<&str>, view: Option<&ProducerView>) -> Result<judge::Release> {
    let version = emitter
        .and_then(|e| view.and_then(|v| v.known_releases.get(e)))
        .map_or(UNKNOWN_EMITTER_RELEASE, String::as_str);
    Ok(judge::Release::parse(version)?)
}

/// R-a: the subject is the claim, including passes before the first failure. "Output that no
/// declaration covers is one claim per producer, `<producer>/unclassified`" (lifecycle spec,
/// section 5.1): a subject that is not a claim id reads as its own producer's unclassified claim.
fn claim_id(o: &Occurrence) -> String {
    if claim::valid_claim(&o.subject) {
        o.subject.clone()
    } else {
        format!("{}/unclassified", o.source.producer)
    }
}

/// How a stored outcome meets the model, which has two events: `pass`, and `fail` for an
/// observation that did not pass.
#[derive(PartialEq)]
enum Met {
    Passed,
    NotPassed,
    NotObserved,
}

fn met(outcome: Outcome) -> Met {
    match outcome {
        Outcome::Passed => Met::Passed,
        // "A warning, a refusal or a failure is one observation of a claim" (lifecycle spec,
        // section 1). A report and the two declared detours are warnings in that sense.
        Outcome::Failed
        | Outcome::Refused
        | Outcome::Reported
        | Outcome::BridgeDeclared
        | Outcome::FallbackDeclared => Met::NotPassed,
        // A check that did not run observed nothing. The model has no event for it, and this
        // reader invents none: such a record is listed as not judged.
        Outcome::Skipped | Outcome::Unmeasured | Outcome::Unsupported => Met::NotObserved,
    }
}

fn word(outcome: Outcome) -> Result<String> {
    Ok(serde_json::to_value(outcome)?
        .as_str()
        .ok_or("an outcome is a word")?
        .to_owned())
}

fn time(value: &str) -> Result<DateTime<FixedOffset>> {
    Ok(DateTime::parse_from_rfc3339(value)?)
}

/// The dating rule, written once: a record was made after the head landed when its own time is
/// strictly later than the landing. With no head, no record was.
fn made_after(at: u64, o: &Occurrence, landed_at: Option<&DateTime<FixedOffset>>) -> Result<bool> {
    let Some(landing) = landed_at else {
        return Ok(false);
    };
    // The store refuses such a record at append; one that is here anyway is named.
    let made = time(&o.observed_at).map_err(|error| {
        format!(
            "record {at} (claim {}) has an observed_at that is not a time: {error}",
            claim_id(o)
        )
    })?;
    Ok(made > *landing)
}

/// Validate the entire closing act against earlier reports, across claim boundaries.
/// A broader store admission is not evidence of the author's right to close every target.
// position: closure-admission
// position: closure-marker
// position: unknown-author
// The closing act is an interpretation whose objective is `close`, and it is admitted only when
// its author is the named participant of every report it names.
fn closing_admitted(earlier: &[Entry], entry: &Entry) -> bool {
    let Feedback::Interpretation {
        occurrences,
        author,
        objective,
        ..
    } = &entry.record
    else {
        return false;
    };
    objective.as_deref() == Some("close")
        && !author.is_empty()
        && !occurrences.is_empty()
        && occurrences.iter().all(|id| {
            let mut matches = earlier.iter().filter(|e| e.cid == *id);
            let Some(report) = matches.next() else { return false; };
            matches.next().is_none()
                && report.automatic != Some(true)
                && matches!(&report.record, Feedback::Occurrence(o)
                    if met(o.outcome) == Met::NotPassed && o.participant.as_deref() == Some(author.as_str()))
        })
}

/// R-f: session records and observations are separate, as in apply(fail/commit).
fn stock(
    entries: &[Entry],
    rows: &[(u64, &Entry, &Occurrence)],
    unit_emitter: &str,
    declaration: Option<&Declaration>,
    view: Option<&ProducerView>,
) -> Result<judge::Stock> {
    let head = view.map(|v| judge::Release::parse(&v.head)).transpose()?;
    let landed_at = view.map(|v| time(&v.landed_at)).transpose()?;
    let mut s = judge::Stock {
        kept_report_holds_open: judge::KEPT_REPORT_HOLDS_A_CLAIM_OPEN,
        // position: closed-precedence
        closed_precedence: judge::ClosedPrecedence::CounterEvidenceFirst,
        tick: entries.len() as u64,
        session: 0,
        emitter: Some(release(Some(unit_emitter), view)?),
        head,
        landed: 0,
        known: declaration.is_some()
            && view.is_some_and(|v| v.known_releases.contains_key(unit_emitter)),
        records: vec![],
        observations: vec![],
        aggregates: vec![],
        cures: vec![],
        declaration: vec![],
        notes: vec![],
        current: None,
        current_at: 0,
        current_session: 0,
        condition: None,
        holding: false,
        watch: 0,
        superseded: false,
        horizon: false,
    };
    if landed_at.is_some() {
        s.landed = s.tick;
        // The threshold is in the WHOLE store, including other claims and links.
        for (i, entry) in entries.iter().enumerate() {
            if let Feedback::Occurrence(o) = &entry.record {
                if made_after(i as u64 + 1, o, landed_at.as_ref())? {
                    s.landed = i as u64;
                    break;
                }
            }
        }
    }
    let mut sessions = BTreeMap::new();
    let mut occurrence_sessions = BTreeMap::new();
    for (at, entry, o) in rows {
        if matches!(o.source.run.as_str(), "compacted" | "retired") {
            return Err("Compacted or retired source runs require a later station.".into());
        }
        let next_session = sessions.len() as u64 + 1;
        let session = *sessions
            .entry(o.source.run.as_str())
            .or_insert(next_session);
        occurrence_sessions.insert(entry.cid, session);
        let passed = met(o.outcome) == Met::Passed;
        let observation = judge::StockObservation {
            at: *at,
            session,
            release: Some(release(emitter(o), view)?),
            participant: o.participant.clone(),
            record: (!passed).then(|| {
                if entry.automatic == Some(true) {
                    "covered".into()
                } else {
                    "kept".into()
                }
            }),
            passed,
            after_head: made_after(*at, o, landed_at.as_ref())?,
        };
        // R-b/R-e: Some(earliest) is used even for a missing/unknown emitter.
        // Thus the model's null-release comparison throw (which Rust's facts skips)
        // cannot be reached. Assert this as a refusal, not a panic or silent skip.
        let Some(observed_release) = observation.release.as_ref() else {
            return Err("A null observation release is not modelled.".into());
        };
        if !passed
            && s.emitter
                .as_ref()
                .is_some_and(|r| observed_release.compare(r).is_lt())
        {
            return Err(
                "A later failing record has an older emitter; its unit is not designed.".into(),
            );
        }
        s.observations.push(observation);
    }
    s.session = sessions.len() as u64;
    // Replay record creation and links in arrival order. In particular, converting a covered
    // record to tied must not permit a second covered record in the same session.
    let mut covered_sessions = std::collections::BTreeSet::new();
    for (i, entry) in entries.iter().enumerate() {
        if let Some(o) = s.observations.iter().find(|o| o.at == i as u64 + 1) {
            if !o.passed {
                let kind = o
                    .record
                    .as_deref()
                    .ok_or("Failure without record kind is not modelled.")?;
                if kind == "kept" || covered_sessions.insert(o.session) {
                    s.records.push(judge::StockRecord {
                        session: o.session,
                        kind: kind.into(),
                        participant: o.participant.clone(),
                        at: (kind == "kept").then_some(o.at),
                        id: Some(entry.cid.to_string()),
                        measurement: None,
                        commitment: None,
                        closed: false,
                        authored: false,
                        fulfilled: false, // No fulfilment reader exists at this boundary.
                        automatic: entry.automatic,
                    });
                }
            }
        }
        if let Feedback::CommitmentLink {
            occurrence,
            commitment,
        } = &entry.record
        {
            if let Some(session) = occurrence_sessions.get(occurrence) {
                let id = occurrence.to_string();
                // Exact occurrence first. A pass or a coalesced covered observation still
                // names its session record, preserving the original session projection.
                let index = s
                    .records
                    .iter()
                    .position(|r| r.id.as_deref() == Some(id.as_str()))
                    .or_else(|| {
                        s.records
                            .iter()
                            .position(|r| r.session == *session && r.kind == "covered")
                    })
                    .or_else(|| s.records.iter().position(|r| r.session == *session))
                    .ok_or("A commitment without a session record is not modelled.")?;
                let record = &mut s.records[index];
                if record.kind != "tied" {
                    record.authored = record.is_authored();
                    record.kind = "tied".into();
                    record.commitment = Some(commitment.to_string());
                }
            }
        }
        if closing_admitted(&entries[..i], entry) {
            if let Feedback::Interpretation { occurrences, .. } = &entry.record {
                for record in &mut s.records {
                    if occurrences
                        .iter()
                        .any(|id| record.id.as_deref() == Some(id.to_string().as_str()))
                    {
                        record.closed = true;
                    }
                }
            }
        }
    }
    if let Some(d) = declaration {
        // These fields are safe to interpret only after Declaration::checked accepted them.
        let claim = claim_id(rows[0].2);
        let claim = claim.as_str();
        for cure in d.value["cures"]
            .as_array()
            .ok_or("validated cures array missing")?
        {
            if cure["claim"] != claim {
                continue;
            }
            let version = cure["release"]
                .as_str()
                .ok_or("validated cure release missing")?;
            let release = judge::Release::parse(version)?;
            if s.head.as_ref().is_some_and(|h| release.compare(h).is_gt()) {
                continue;
            }
            s.declaration.push(judge::StockDeclaration {
                id: format!("release:{version}"),
                kind: "release".into(),
                release,
                state: cure["state"]
                    .as_str()
                    .ok_or("validated cure state missing")?
                    .into(),
            });
        }
        s.superseded = d.value["claims"]
            .as_array()
            .ok_or("validated claims array missing")?
            .iter()
            .any(|c| {
                c["supersedes"]
                    .as_array()
                    .is_some_and(|ids| ids.iter().any(|id| id == claim))
            });
    }
    Ok(s)
}

/// R-c/d/g: local declarations, judged units and explicit residuals; no retained output.
pub(super) fn gather(root: &Path, store: &FeedbackStore, view_path: Option<&str>) -> Result<Value> {
    let entries = store.read()?; // Both legacy and reclaimed generations retain arrival order.
    let validator = jsonschema::validator_for(&serde_json::from_str(DECLARATION_SCHEMA)?)?;
    let view: Option<ProducerView> = view_path
        .map(|path| -> Result<_> { Ok(serde_json::from_slice(&std::fs::read(path)?)?) })
        .transpose()?;
    let declared = view.as_ref().map(|v| {
        Declaration::checked(
            v.declaration.clone(),
            view_path.unwrap_or_default().into(),
            &validator,
        )
    });
    let claims_path = root.join(".epr-meta/feedback-claims.json");
    let fallback = match std::fs::read(&claims_path) {
        Ok(bytes) => Some(Declaration::checked(
            serde_json::from_slice(&bytes)?,
            claims_path.display().to_string(),
            &validator,
        )),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    let mut groups = BTreeMap::<String, Vec<(u64, &Entry, &Occurrence)>>::new();
    let mut occurrences = 0u64;
    for (i, entry) in entries.iter().enumerate() {
        if let Feedback::Occurrence(o) = &entry.record {
            occurrences += 1;
            groups
                .entry(claim_id(o))
                .or_default()
                .push((i as u64 + 1, entry, o));
        }
    }
    let mut units = vec![];
    let mut not_judged = vec![];
    let mut declarations = BTreeMap::new();
    if let Some(v) = &view {
        declarations.insert(
            v.producer.clone(),
            Declaration::report(&v.producer, declared.as_ref()),
        );
    }
    // Every occurrence ends in exactly one of three places, and the command says how many in
    // each: a judged unit, the not-judged list, or a claim in which nothing failed to pass.
    let (mut in_units, mut unjudged, mut no_unit) = (0u64, 0u64, 0u64);
    for (claim, all) in &groups {
        let claim = claim.as_str();
        let mut unobserved = BTreeMap::<String, u64>::new();
        let mut rows = vec![];
        let mut delayed = 0u64;
        for row in all {
            if row.2.source.run.starts_with("deferred-") {
                delayed += 1;
            } else if met(row.2.outcome) == Met::NotObserved {
                *unobserved.entry(word(row.2.outcome)?).or_default() += 1;
            } else {
                rows.push(*row);
            }
        }
        if delayed > 0 {
            unjudged += delayed;
            not_judged.push(json!({"claim":claim,"records":delayed,
                "reason":"deferred capture has no original session"}));
        }
        for (outcome, count) in &unobserved {
            unjudged += count;
            not_judged.push(json!({"claim":claim,"records":count,"reason":format!(
                "outcome {outcome}: a check that did not run is not an observation of the claim, and the model has no event for it"
            )}));
        }
        let Some((_, _, first)) = rows
            .iter()
            .find(|(_, _, o)| met(o.outcome) == Met::NotPassed)
        else {
            no_unit += rows.len() as u64;
            continue; // R-a: a claim in which nothing failed to pass has no unit.
        };
        let producer = claim.split('/').next().unwrap_or("brit");
        let served_view = view
            .as_ref()
            .filter(|v| claim.starts_with(&format!("{}/", v.producer)));
        let declaration = if served_view.is_some() {
            declared.as_ref()
        } else {
            fallback.as_ref()
        };
        declarations.insert(producer.into(), Declaration::report(producer, declaration));
        let refused = declaration.is_some_and(|d| d.refusal.is_some());
        let accepted = declaration.filter(|d| d.refusal.is_none());
        let result = (|| -> Result<Value> {
            if !claim::valid_claim(claim) {
                return Err("The subject is not a claim id and its producer is not a producer word, so it has no unclassified claim.".into());
            }
            let unit_emitter =
                emitter(first).ok_or("The first failing record names no emitter.")?;
            if claim::valid_emitter(Some(unit_emitter)).is_none() {
                return Err("The first failing emitter is not a modelled release identity.".into());
            }
            let stock = stock(
                &entries,
                &rows,
                unit_emitter,
                accepted,
                served_view.filter(|_| !refused),
            )?;
            let facts = judge::facts(&stock);
            let mut true_facts: Vec<String> = serde_json::to_value(&facts)?
                .as_object()
                .ok_or("facts are not an object")?
                .iter()
                .filter(|(_, value)| **value == Value::Bool(true))
                .map(|(name, _)| name.clone())
                .collect();
            if refused {
                true_facts.push("declaration refused".into());
            }
            let reading = if refused {
                judge::Reading::Unrecorded
            } else {
                judge::read(&facts).ok_or("Failed unit has no reading.")?
            };
            // Where a reading rests on one of this command's own rules, its line says so: a
            // steward who reads `stale-emitter` can then tell a release that is behind from an
            // emitter no view lists, or from a record whose own clock put it after the landing.
            let mut notes: Vec<String> = Vec::new();
            if stock.records.iter().any(|r| r.kind == "tied") {
                notes.push("commitment ties are read as unreleased: no fulfilment reader exists at this boundary".into());
            }
            for (i, entry) in entries.iter().enumerate() {
                if let Feedback::Interpretation {
                    occurrences,
                    objective,
                    ..
                } = &entry.record
                {
                    if objective.as_deref() == Some("close")
                        && occurrences
                            .iter()
                            .any(|id| rows.iter().any(|(_, e, _)| e.cid == *id))
                        && !closing_admitted(&entries[..i], entry)
                    {
                        notes.push(format!("closing interpretation {} ignored: every target must be an existing nonautomatic report named by its own participant", entry.cid));
                    }
                }
            }
            let listed = |e: Option<&str>| {
                e.is_some_and(|e| served_view.is_some_and(|v| v.known_releases.contains_key(e)))
            };
            if !refused && rows.iter().any(|(_, _, o)| !listed(emitter(o))) {
                notes.push(format!(
                    "an emitter no producer view lists is ordered as the earliest release ({UNKNOWN_EMITTER_RELEASE})"
                ));
            }
            let mut other = BTreeMap::<String, u64>::new();
            for (_, _, o) in &rows {
                if met(o.outcome) == Met::NotPassed && o.outcome != Outcome::Failed {
                    *other.entry(word(o.outcome)?).or_default() += 1;
                }
            }
            if !other.is_empty() {
                notes.push(format!(
                    "read as not passing, though the outcome is not `failed`: {}",
                    other
                        .iter()
                        .map(|(outcome, count)| format!("{outcome} {count}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            // A record that did not pass and carries no provenance is read as kept, like a
            // person's record, whatever its outcome; under the default of decision 10 a kept
            // record holds its unit open. The line says how many such records it rests on.
            let unknown_origin = rows
                .iter()
                .filter(|(_, entry, o)| {
                    met(o.outcome) == Met::NotPassed && entry.automatic.is_none()
                })
                .count();
            if unknown_origin > 0 {
                notes.push(format!(
                    "{unknown_origin} occurrence(s) that did not pass do not say whether a tool or a person wrote them, and are read as kept"
                ));
            }
            let set_aside: u64 = unobserved.values().sum();
            if set_aside > 0 {
                notes.push(format!(
                    "{set_aside} more occurrence(s) of this claim are listed under Not judged"
                ));
            }
            // The dating rule decides in both directions, so it is said in both: a clock that
            // ran ahead makes a failure read as made after the landing, and one that ran behind
            // makes it read as made before.
            if let (Some(v), Some(head)) = (served_view.filter(|_| !refused), stock.head.as_ref()) {
                let newest = stock.observations.iter().rev().find(|o| !o.passed);
                if let Some(last) = newest.filter(|o| {
                    o.release
                        .as_ref()
                        .is_some_and(|release| release.compare(head).is_lt())
                }) {
                    let observed_at = rows
                        .iter()
                        .find(|(at, _, _)| *at == last.at)
                        .map_or("", |(_, _, o)| o.observed_at.as_str());
                    notes.push(format!(
                        "the newest record that did not pass is from a release behind the head, and is read as made {} the head landed by the record's own time ({observed_at}) against the landing ({})",
                        if last.after_head { "after" } else { "before" },
                        v.landed_at
                    ));
                }
            }
            Ok(
                json!({"term":{"claim":claim,"emitter":unit_emitter,"reading":reading},
                "facts":true_facts,"notes":notes}),
            )
        })();
        match result {
            Ok(unit) => {
                in_units += rows.len() as u64;
                units.push(unit);
            }
            Err(e) => {
                unjudged += rows.len() as u64;
                not_judged.push(json!({"claim":claim,"records":rows.len(),"reason":e.to_string()}));
            }
        }
    }
    if in_units + unjudged + no_unit != occurrences {
        return Err("The reading lost count of the store's records; nothing is reported.".into());
    }
    Ok(json!({"units":units,"notJudged":not_judged,
        "declarations":declarations.into_values().collect::<Vec<_>>(),
        "tally":{"occurrences":occurrences,"inUnits":in_units,"notJudged":unjudged,"noUnit":no_unit}}))
}

pub(super) fn print(value: &Value) {
    if let Some(units) = value["units"].as_array() {
        for unit in units {
            let term = &unit["term"];
            let facts = unit["facts"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            println!(
                "{}  {}  {}  {facts}",
                term["claim"].as_str().unwrap_or_default(),
                term["emitter"].as_str().unwrap_or_default(),
                term["reading"].as_str().unwrap_or_default()
            );
            for note in unit["notes"].as_array().into_iter().flatten() {
                println!("  note: {}", note.as_str().unwrap_or_default());
            }
        }
    }
    if let Some(rows) = value["notJudged"].as_array().filter(|a| !a.is_empty()) {
        println!("Not judged ({})", rows.len());
        for row in rows {
            println!(
                "{}  {}",
                row["claim"].as_str().unwrap_or_default(),
                row["reason"].as_str().unwrap_or_default()
            );
        }
    }
    let tally = &value["tally"];
    if tally["occurrences"].as_u64().is_some_and(|n| n > 0) {
        println!(
            "Occurrences: {} (in units {}, not judged {}, in claims where nothing failed to pass {})",
            tally["occurrences"], tally["inUnits"], tally["notJudged"], tally["noUnit"]
        );
    }
    if let Some(rows) = value["declarations"].as_array().filter(|a| !a.is_empty()) {
        println!("Declarations");
        for row in rows {
            println!(
                "{}  {}  {}",
                row["producer"].as_str().unwrap_or_default(),
                row["source"].as_str().unwrap_or_default(),
                row["state"].as_str().unwrap_or_default()
            );
            if let Some(refusal) = row.get("refusal") {
                println!(
                    "  {} at {}",
                    refusal["keyword"].as_str().unwrap_or_default(),
                    refusal["place"]
                );
            }
        }
    }
}

/// FB-4a reads the same stock and precedence as triage. An undrained note is
/// projected in memory only. Its eventual retained occurrence has the same run.
#[cfg(feature = "peer")]
pub(super) fn summaries(
    entries: &[Entry],
    release_id: &str,
    head: &str,
    landed: &str,
) -> Result<Vec<super::summary::Summary>> {
    use super::summary::{declaration, Summary};
    use std::collections::BTreeSet;
    let view = ProducerView {
        producer: "brit".into(),
        declaration: Value::Null,
        head: head.into(),
        landed_at: landed.into(),
        known_releases: BTreeMap::from([(release_id.to_string(), head.to_string())]),
    };
    let mut groups = BTreeMap::<&str, Vec<_>>::new();
    for (index, entry) in entries.iter().enumerate() {
        let Feedback::Occurrence(o) = &entry.record else {
            continue;
        };
        if o.source.producer == "brit"
            && emitter(o) == Some(release_id)
            && declaration(&o.subject).is_some()
            && met(o.outcome) != Met::NotObserved
        {
            groups
                .entry(&o.subject)
                .or_default()
                .push((index as u64 + 1, entry, o));
        }
    }
    let mut out = vec![];
    for (claim, rows) in groups {
        let mut runs = BTreeSet::new();
        let mut days = BTreeSet::new();
        for (_, _, o) in &rows {
            if met(o.outcome) == Met::NotPassed {
                runs.insert(&o.source.run);
                days.insert(time(&o.observed_at)?.to_utc().date_naive());
            }
        }
        let (Some(first), Some(last)) = (days.first(), days.last()) else {
            continue;
        };
        let d = declaration(claim).ok_or("missing declaration")?;
        let decl = Declaration {
            value: json!({"claims":[{"id":claim,"supersedes":[]}],"cures":[]}),
            source: "recorder".into(),
            refusal: None,
        };
        let stock = stock(entries, &rows, release_id, Some(&decl), Some(&view))?;
        let facts = judge::facts(&stock);
        if let Some(state) = judge::summary_state(judge::read(&facts), &facts) {
            out.push(Summary {
                claim: claim.to_owned(),
                emitter: release_id.to_owned(),
                state: state.into(),
                polarity: d.0.into(),
                severity: d.1.into(),
                class: "real".into(),
                sessions: runs.len() as u64,
                // FB-5 owns retirement. Never invent a dropped count.
                dropped: None,
                bytes: None,
                first_day: *first,
                last_day: *last,
            });
        }
    }
    Ok(out)
}
