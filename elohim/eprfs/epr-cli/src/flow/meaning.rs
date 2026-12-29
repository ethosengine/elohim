//! Local reading and explicit proposal preparation. No authority is inferred
//! from filenames, device signatures, the proposed text or a planning tick.
use super::{FlowError, FlowResult};
use elohim_epr::meaning::{Definition, Reconciliation};
use elohim_epr_rea::atom_cid;
use serde_json::{json, Value};
use std::{path::Path, process::ExitCode};

fn bad(e: impl std::fmt::Display) -> FlowError {
    FlowError::InvalidArguments(e.to_string())
}

fn read(path: &Path) -> FlowResult<Reconciliation> {
    let bytes = std::fs::read(path)?;
    if bytes.len() > 65536 {
        return Err(bad("comparison exceeds 64 KiB"));
    }
    serde_json::from_slice(&bytes).map_err(bad)
}

fn report(input: &Reconciliation) -> FlowResult<Value> {
    let comparison = input.compare().map_err(bad)?;
    Ok(
        json!({"version":"meaning-reading@1","proposalCid":atom_cid(input).map_err(bad)?.to_string(),
        "proposal":input,"comparison":comparison,"authority":"unverified","evidence":"references-only"}),
    )
}

pub(super) fn run(args: &[String]) -> FlowResult<ExitCode> {
    let (opts, args) = super::parse_global(args)?;
    let usage="meaning define <definition.json> <source> | compare <proposal.json> | explain <proposal.json> [source ...] | share <proposal.json> <proposalCid> <proposal|qualification> | inbox | reading <proposal.json> <action> | propose <proposal.json> <closes-at> | respond <proposal.json> <action> <reject|abstain> <reason> | ratify <proposal.json> <action> <collective> | withdraw <attestation> <reason> [--json]";
    let (verb, rest) = args.split_first().ok_or_else(|| bad(usage))?;
    let call = |function: &str, input: Value| json!({"zome":"content_store","function":function,"input":input,"submitted":false});
    let result = match (verb.as_str(), rest) {
        #[cfg(feature = "peer")]
        ("inbox", []) => crossing::exchange(&opts.root, None)?,
        #[cfg(feature = "peer")]
        ("share", [file, expected, kind]) => {
            let proposal = read(&opts.root.join(file))?;
            if atom_cid(&proposal).map_err(bad)?.to_string() != *expected {
                return Err(bad("review the exact proposal CID before sharing"));
            }
            crossing::exchange(
                &opts.root,
                Some(crossing::event(
                    &proposal,
                    kind,
                    &chrono::Utc::now().to_rfc3339(),
                )?),
            )?
        }
        ("define", [file, source]) => {
            let d: Definition =
                serde_json::from_slice(&std::fs::read(opts.root.join(file))?).map_err(bad)?;
            d.validate().map_err(bad)?;
            if !matches_source(&d, &std::fs::read_to_string(opts.root.join(source))?) {
                return Err(bad("source bytes or passage differ"));
            }
            json!({"definitionCid":atom_cid(&d).map_err(bad)?.to_string(),"definition":d})
        }
        ("withdraw", [id, reason]) if !reason.trim().is_empty() => call(
            "revoke_attestation",
            json!({"attestation_cid":id,"reason":reason}),
        ),
        (_, [file, more @ ..]) => {
            let input = read(&opts.root.join(file))?;
            let mut reading = report(&input)?;
            let cid = &reading["proposalCid"];
            match (verb.as_str(), more) {
                ("compare", []) => reading,
                ("explain", sources) => {
                    let texts = sources
                        .iter()
                        .map(|path| std::fs::read_to_string(opts.root.join(path)))
                        .collect::<Result<Vec<_>, _>>()?;
                    reading["sourcesLocated"] = json!([&input.left, &input.right]
                        .map(|d| texts.iter().any(|t| matches_source(d, t))));
                    reading
                }
                ("reading", [action]) => {
                    reviewable(&input)?;
                    call(
                        "meaning_reading",
                        json!({"action":action,"proposal":cid,"collectives":input.collectives}),
                    )
                }
                ("propose", [until]) => {
                    reviewable(&input)?;
                    let end = chrono::DateTime::parse_from_rfc3339(until).map_err(bad)?;
                    if end <= chrono::Utc::now() {
                        return Err(bad("proposal must close in the future"));
                    }
                    call(
                        "propose_governance_action",
                        json!({"governance_kind":"governance-action:proposal","subject_cid":cid,
                        "title":input.purpose,"reach":"community","threshold":{"type":"m-of-n","m":2,"n":2},
                        "eligibility_predicate":{"collectives":input.collectives},"ballot_format":"consent","closes_at":until,
                        "parameters":{"schema":"meaning@1","proposalCid":cid}}),
                    )
                }
                ("ratify", [action, party]) if input.collectives.contains(party) => {
                    reviewable(&input)?;
                    call(
                        "vote_on_governance_action",
                        json!({"parent_governance_action_cid":action,"vote_value":"approve","evidence":{"proposalCid":cid,"collective":party}}),
                    )
                }
                ("respond", [action, choice, reason])
                    if matches!(choice.as_str(), "reject" | "abstain")
                        && !reason.trim().is_empty() =>
                {
                    call(
                        "vote_on_governance_action",
                        json!({"parent_governance_action_cid":action,"vote_value":choice,"evidence":{"proposalCid":cid,"reason":reason}}),
                    )
                }
                _ => return Err(bad(usage)),
            }
        }
        _ => return Err(bad(usage)),
    };
    if !opts.json && result.get("comparison").is_some() {
        render(&result);
    } else {
        println!(
            "{}",
            if opts.json {
                result.to_string()
            } else {
                serde_json::to_string_pretty(&result).map_err(bad)?
            }
        );
    }
    Ok(ExitCode::SUCCESS)
}

fn matches_source(d: &Definition, text: &str) -> bool {
    elohim_epr::cid::compute_raw_cid(text.as_bytes()).to_string() == d.source_cid
        && text.contains(&d.passage)
}

fn reviewable(input: &Reconciliation) -> FlowResult<()> {
    let c = input.compare().map_err(bad)?;
    if c.shared.is_empty()
        || !c.conflicts.is_empty()
        || input.evidence.is_empty()
        || !input.counterexamples.is_empty()
    {
        return Err(bad(
            "resolve conflicting or missing evidence before approval",
        ));
    }
    Ok(())
}

pub(super) fn render(report: &Value) {
    if let Some(issue) = report.get("unavailable") {
        println!("Meaning unavailable · {issue}");
        return;
    }
    let p = &report["proposal"];
    let c = &report["comparison"];
    println!(
        "{} · {} · {} (references only, no verified approval)",
        p["purpose"], report["proposalCid"], c["leftToRight"]
    );
    for group in ["shared", "leftOnly", "rightOnly"] {
        if let Some(items) = c[group].as_object() {
            for (key, value) in items {
                println!("  {group} · {} = {value}", p["predicates"][key]);
            }
        }
    }
    for side in ["left", "right"] {
        println!(
            "  {side} · {} · {} · {}",
            p[side]["scope"], p[side]["sourceCid"], p[side]["passage"]
        );
    }
    println!("  review · {}", c["review"]);
    if let Some(v) = report.get("sourcesLocated") {
        println!("  sources located (left, right) · {v}");
    }
}

/// An adjacent comparison is a reading lead only, never a record in the ledger.
pub(super) fn adjacent(root: &Path, path: &str) -> Option<Value> {
    let file = root.join(format!("{path}.meaning.json"));
    if !file.is_file() {
        return None;
    }
    Some(
        read(&file)
            .and_then(|r| {
                let text = std::fs::read_to_string(root.join(path))?;
                if !matches_source(&r.left, &text) && !matches_source(&r.right, &text) {
                    return Err(bad("comparison no longer matches this source"));
                }
                report(&r)
            })
            .unwrap_or_else(|e| json!({"unavailable":e.to_string()})),
    )
}

#[cfg(feature = "peer")]
pub(super) mod crossing {
    use super::*;
    use crate::flow::{carry::DeviceFold, ledger_view, station_crossing};
    use elohim_epr_rea::{AgentRef, FlowEvent, FlowRecord, FlowStore, Magnitude, ReaVerb};

    pub(super) fn event(p: &Reconciliation, kind: &str, at: &str) -> FlowResult<FlowEvent> {
        p.compare().map_err(bad)?;
        let body = serde_json::to_string(p)?;
        if !matches!(kind, "proposal" | "qualification")
            || body.len() > 65536
            || chrono::DateTime::parse_from_rfc3339(at)
                .map_err(bad)?
                .to_rfc3339()
                != at
        {
            return Err(bad("invalid meaning crossing"));
        }
        let cid = atom_cid(p).map_err(bad)?;
        Ok(FlowEvent {
            action: ReaVerb::Cite,
            provider: AgentRef("agent:meaning".into()),
            receiver: AgentRef("agent:meaning".into()),
            resource: cid,
            in_scope_of: cid,
            quantity: Magnitude::Count {
                value: 1.,
                unit: "comparison".into(),
            },
            process: None,
            fulfills: vec![],
            satisfies: vec![],
            occurred_at: at.into(),
            classified_as: vec![
                "meaning:reading".into(),
                cid.to_string(),
                "measure:meaning@1".into(),
                format!("reason:{kind}"),
                format!("proposal:{body}"),
            ],
        })
    }

    fn decode(e: &FlowEvent) -> Option<Reconciliation> {
        let [_, _, _, kind, body] = e.classified_as.as_slice() else {
            return None;
        };
        let body = body.strip_prefix("proposal:")?;
        if body.len() > 65536 {
            return None;
        }
        let p = serde_json::from_str(body).ok()?;
        (event(&p, kind.strip_prefix("reason:")?, &e.occurred_at).ok()? == *e).then_some(p)
    }
    pub(crate) fn validate(e: &FlowEvent) -> Result<(), String> {
        decode(e)
            .map(|_| ())
            .ok_or_else(|| "invalid meaning@1".into())
    }

    pub(super) fn exchange(root: &Path, publish: Option<FlowEvent>) -> FlowResult<Value> {
        let fold = DeviceFold::read(root);
        let table = fold
            .heads
            .as_ref()
            .ok_or_else(|| bad("peer view unavailable"))?;
        let policy = table
            .rules
            .as_ref()
            .ok_or_else(|| bad("no serving policy"))?;
        let rules = eprfs_peer::Rules::from_policy_file(
            &policy.policy,
            &station_crossing::shape_registry(),
        )
        .map_err(bad)?;
        if policy.pending.is_some()
            || rules.digest() != policy.digest
            || !rules.allow().shape_enabled("meaning@1")
        {
            return Err(bad("meaning@1 unavailable in active peer policy"));
        }
        if !table.store.as_ref().is_some_and(|s| s.log.is_file()) {
            return Err(bad("served log unavailable"));
        }
        let mut store = ledger_view::open_raw_for_crossing(&fold.root).map_err(bad)?;
        if let Some(e) = publish {
            station_crossing::served_store_authority(&fold.root)?;
            if !rules.allow().admits(&e) {
                return Err(bad("comparison withheld by channel policy"));
            }
            let cid = e.resource;
            let prior = store
                .events()
                .map_err(bad)?
                .into_iter()
                .any(|(_, row)| row.classified_as == e.classified_as);
            if !prior {
                store
                    .append_batch(vec![FlowRecord::Event(e)])
                    .map_err(bad)?;
            }
            return Ok(
                json!({"queued":true,"alreadyRecorded":prior,"proposalCid":cid.to_string(),"delivery":"unconfirmed"}),
            );
        }
        let mut inbox = vec![];
        for (_, mut e) in store.events().map_err(bad)? {
            if e.classified_as.first().map(String::as_str) != Some("meaning:reading") {
                continue;
            }
            let Some(device) = station_crossing::via(&e).map(str::to_owned) else {
                continue;
            };
            e.classified_as.pop();
            if !fold.admits(&device) || !rules.allow().admits(&e) {
                continue;
            }
            if let Some(p) = decode(&e) {
                inbox.push(json!({"device":device,"recordedAt":e.occurred_at,"kind":e.classified_as[3],"reading":report(&p)?}));
            }
        }
        Ok(json!({"historical":inbox}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn delivery() -> Reconciliation {
        serde_json::from_str(include_str!("../../../fixtures/meaning-delivery.json")).unwrap()
    }

    #[test]
    fn adjacent_reading_expires_when_source_changes() {
        let dir = tempfile::tempdir().unwrap();
        let p = delivery();
        std::fs::write(
            dir.path().join("plan.meaning.json"),
            serde_json::to_vec(&p).unwrap(),
        )
        .unwrap();
        std::fs::write(dir.path().join("plan"), &p.left.passage).unwrap();
        assert_eq!(
            adjacent(dir.path(), "plan").unwrap()["authority"],
            "unverified"
        );
        std::fs::write(
            dir.path().join("plan"),
            format!("{} revised", p.left.passage),
        )
        .unwrap();
        assert!(adjacent(dir.path(), "plan").unwrap()["unavailable"].is_string());
    }

    #[test]
    fn disputed_or_unsupported_readings_cannot_prepare_an_approval() {
        let mut p = delivery();
        assert!(reviewable(&p).is_ok());
        p.counterexamples.insert(p.right.source_cid.clone());
        assert!(reviewable(&p).is_err());
        p.counterexamples.clear();
        p.evidence.clear();
        assert!(reviewable(&p).is_err());
    }

    #[cfg(feature = "peer")]
    #[test]
    fn crossing_is_a_bounded_citation_and_never_a_station_record() {
        use crate::flow::station_crossing::{is_crossing_envelope, shape_registry};
        use eprfs_peer::CrossingAllowList;
        let policy = json!({"berth":{"channel":{"shaped":{"meaning@1":{"shape":"meaning@1","kinds":["proposal","qualification"]}}}}});
        let allow = CrossingAllowList::from_policy(&policy, &shape_registry()).unwrap();
        let p = delivery();
        let at = "2026-12-29T00:00:00+00:00";
        for kind in ["proposal", "qualification"] {
            let mut e = crossing::event(&p, kind, at).unwrap();
            assert!(is_crossing_envelope(&e));
            assert!(allow.admits(&e));
            e.classified_as.push("private:extra".into());
            assert!(!allow.admits(&e));
            e.classified_as.pop();
            e.resource = atom_cid(&p.left).unwrap();
            assert!(!allow.admits(&e));
        }
        assert!(crossing::event(&p, "accept", at).is_err());
    }
}
