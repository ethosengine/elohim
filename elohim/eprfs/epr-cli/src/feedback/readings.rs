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

/// R-a: the subject is the claim, including passes before the first failure.
fn claim_id(o: &Occurrence) -> &str {
    if claim::valid_claim(&o.subject) {
        &o.subject
    } else {
        "brit/unclassified"
    }
}

fn time(value: &str) -> Result<DateTime<FixedOffset>> {
    Ok(DateTime::parse_from_rfc3339(value)?)
}

/// The dating rule, written once: a record was made after the head landed when its own time is
/// strictly later than the landing. With no head, no record was.
fn made_after(o: &Occurrence, landed_at: Option<&DateTime<FixedOffset>>) -> Result<bool> {
    Ok(match landed_at {
        Some(landing) => time(&o.observed_at)? > *landing,
        None => false,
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
                if made_after(o, landed_at.as_ref())? {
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
        let passed = o.outcome == Outcome::Passed;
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
            after_head: made_after(o, landed_at.as_ref())?,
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
    // record to kept must not permit a second covered record in the same session.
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
                    });
                }
            }
        }
        if let Feedback::CommitmentLink { occurrence, .. } = &entry.record {
            if let Some(session) = occurrence_sessions.get(occurrence) {
                let index = s
                    .records
                    .iter()
                    .position(|r| r.session == *session && r.kind == "covered")
                    .or_else(|| s.records.iter().position(|r| r.session == *session))
                    .ok_or("A commitment without a session record is not modelled.")?;
                s.records[index].kind = "kept".into();
            }
        }
    }
    if let Some(d) = declaration {
        // These fields are safe to interpret only after Declaration::checked accepted them.
        let claim = claim_id(rows[0].2);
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
    let mut groups = BTreeMap::<&str, Vec<(u64, &Entry, &Occurrence)>>::new();
    for (i, entry) in entries.iter().enumerate() {
        if let Feedback::Occurrence(o) = &entry.record {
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
    for (claim, rows) in groups {
        let Some((_, _, first)) = rows.iter().find(|(_, _, o)| o.outcome != Outcome::Passed) else {
            continue; // R-a: passing claims do not have a unit.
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
            let listed = |e: Option<&str>| {
                e.is_some_and(|e| served_view.is_some_and(|v| v.known_releases.contains_key(e)))
            };
            if !refused && rows.iter().any(|(_, _, o)| !listed(emitter(o))) {
                notes.push(format!(
                    "an emitter no producer view lists is ordered as the earliest release ({UNKNOWN_EMITTER_RELEASE})"
                ));
            }
            if let Some(v) = served_view.filter(|_| !refused && facts.pin_lag) {
                notes.push(format!(
                    "behind the head rests on the record's own time being later than the head's landing ({})",
                    v.landed_at
                ));
            }
            Ok(
                json!({"term":{"claim":claim,"emitter":unit_emitter,"reading":reading},
                "facts":true_facts,"notes":notes}),
            )
        })();
        match result {
            Ok(unit) => units.push(unit),
            Err(e) => {
                not_judged.push(json!({"claim":claim,"records":rows.len(),"reason":e.to_string()}))
            }
        }
    }
    Ok(json!({"units":units,"notJudged":not_judged,
        "declarations":declarations.into_values().collect::<Vec<_>>()}))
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
