//! Local reading and explicit proposal preparation. No authority is inferred
//! from filenames, device signatures, the proposed text or a planning tick.
use super::{FlowError, FlowResult};
use elohim_epr::meaning::{Definition, Reconciliation};
use elohim_epr_rea::atom_cid;
use serde_json::{json, Value};
use std::{path::Path, process::ExitCode};

mod workbench;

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
    if args.first().is_some_and(|s| {
        matches!(
            s.as_str(),
            "discover" | "propose-mapping" | "challenge" | "revise" | "lineage"
        )
    }) {
        let output = workbench::run(&opts.root, &args)?;
        if opts.json {
            println!("{output}");
        } else {
            workbench::render(&output);
        }
        return Ok(ExitCode::SUCCESS);
    }
    let usage="meaning discover|propose-mapping|challenge|revise|lineage (see eprfs README) | define <definition.json> <source> | compare <proposal.json> | explain <proposal.json> [source ...] | share <proposal.json> <proposalCid> <proposal|qualification> | inbox | reading <proposal.json> <action> | propose <proposal.json> <closes-at> | respond <proposal.json> <action> <reject|abstain> <reason> | ratify <proposal.json> <action> <collective> | withdraw <attestation> <reason> [--json]";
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

/// Attach only counts from the same ledger snapshot used for this feature.
/// Absence of an accessible channel says nothing about other peers.
pub(super) fn for_planning(
    root: &Path,
    path: &str,
    _ledger: &Path,
    _raw: &[(cid::Cid, elohim_epr_rea::FlowRecord)],
) -> Option<Value> {
    let mut reading = adjacent(root, path)?;
    #[cfg(feature = "peer")]
    let history = reading["proposalCid"]
        .as_str()
        .and_then(|cid| crossing::history(_ledger, _raw, cid));
    #[cfg(not(feature = "peer"))]
    let history: Option<Value> = None;
    reading["peerHistory"] = json!(history);
    Some(reading)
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

    fn active_rules(fold: &DeviceFold) -> FlowResult<eprfs_peer::Rules> {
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
        Ok(rules)
    }

    // Use the same admission, channel and payload checks for both the inbox
    // and the bounded planning read. A local citation has no via slot.
    fn admitted(
        row: &FlowEvent,
        admits: impl FnOnce(&str) -> bool,
        allow: &eprfs_peer::CrossingAllowList,
    ) -> Option<(String, Reconciliation)> {
        if row.classified_as.first()?.as_str() != "meaning:reading" {
            return None;
        }
        let device = station_crossing::via(row)?;
        if !admits(device) {
            return None;
        }
        let mut local = row.clone();
        local.classified_as.pop();
        if !allow.admits(&local) {
            return None;
        }
        Some((device.to_owned(), decode(&local)?))
    }

    pub(super) fn history(
        root: &Path,
        raw: &[(cid::Cid, FlowRecord)],
        proposal: &str,
    ) -> Option<Value> {
        let fold = DeviceFold::read(root);
        let rules = active_rules(&fold).ok()?;
        let log = &fold.heads.as_ref()?.store.as_ref()?.log;
        // Do not attach the workspace's inbox to an isolated or different checkout.
        if log.canonicalize().ok()?
            != crate::flow::plane::flows_path(root)
                .ok()?
                .canonicalize()
                .ok()?
        {
            return None;
        }
        fold.admission.as_ref()?;
        let history = count_history(raw, proposal, |device| fold.admits(device), rules.allow());
        (!history.is_null()).then_some(history)
    }

    pub(super) fn count_history(
        raw: &[(cid::Cid, FlowRecord)],
        proposal: &str,
        admits: impl Fn(&str) -> bool,
        allow: &eprfs_peer::CrossingAllowList,
    ) -> Value {
        // History compares both kinds. Keep a partial channel usable for
        // exchange without reporting a withheld category as zero.
        if !["proposal", "qualification"]
            .iter()
            .all(|kind| allow.shaped_kind_enabled("meaning@1", kind))
        {
            return Value::Null;
        }
        let mut proposals = std::collections::BTreeSet::new();
        let mut qualifications = std::collections::BTreeSet::new();
        let mut direct = std::collections::BTreeSet::new();
        for (_, record) in raw {
            let FlowRecord::Event(row) = record else {
                continue;
            };
            // A qualification can revise the reading. Its own CID then differs
            // from the parent's. Count only a validated, explicit one-hop edge.
            let Some((device, reading)) = admitted(row, &admits, allow) else {
                continue;
            };
            if row.classified_as[1] != proposal {
                if row.classified_as[3] == "reason:qualification"
                    && reading.supersedes.as_deref() == Some(proposal)
                {
                    direct.insert(device);
                }
                continue;
            }
            match row.classified_as[3].as_str() {
                "reason:proposal" => {
                    proposals.insert(device);
                }
                "reason:qualification" => {
                    qualifications.insert(device);
                }
                _ => {}
            }
        }
        json!({"proposalDevices":proposals.len(),"qualificationDevices":qualifications.len(),"directQualificationDevices":direct.len()})
    }

    pub(super) fn lineage_rows(root: &Path) -> FlowResult<Vec<Reconciliation>> {
        let fold = DeviceFold::read(root);
        let rules = active_rules(&fold)?;
        let served = fold
            .heads
            .as_ref()
            .and_then(|h| h.store.as_ref())
            .ok_or_else(|| bad("served log unavailable"))?;
        if served.log.canonicalize()? != crate::flow::plane::flows_path(root)?.canonicalize()?
            || fold.admission.is_none()
            || !["proposal", "qualification"]
                .iter()
                .all(|k| rules.allow().shaped_kind_enabled("meaning@1", k))
        {
            return Err(bad("incomplete peer view"));
        }
        let store = ledger_view::open_raw_for_crossing(&fold.root).map_err(bad)?;
        let events = store.events().map_err(bad)?;
        let mut rows = Vec::new();
        for (_, e) in events {
            if let Some((_, p)) = admitted(&e, |device| fold.admits(device), rules.allow()) {
                rows.push(p);
            } else if e
                .classified_as
                .first()
                .is_some_and(|s| s == "meaning:reading")
                && station_crossing::via(&e).is_none()
                && rules.allow().admits(&e)
            {
                if let Some(p) = decode(&e) {
                    rows.push(p);
                }
            }
        }

        Ok(rows)
    }

    pub(super) fn exchange(root: &Path, publish: Option<FlowEvent>) -> FlowResult<Value> {
        let fold = DeviceFold::read(root);
        let rules = active_rules(&fold)?;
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
        for (_, e) in store.events().map_err(bad)? {
            if let Some((device, p)) = admitted(&e, |device| fold.admits(device), rules.allow()) {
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
    fn planning_counts_only_admitted_reports_for_the_exact_proposal() {
        use crate::flow::station_crossing::shape_registry;
        use elohim_epr_rea::FlowRecord;
        use eprfs_peer::CrossingAllowList;
        let policy = json!({"berth":{"channel":{"shaped":{"meaning@1":{"shape":"meaning@1","kinds":["proposal","qualification"]}}}}});
        let allow = CrossingAllowList::from_policy(&policy, &shape_registry()).unwrap();
        let p = delivery();
        let mut different = p.clone();
        different.purpose = "Another use".into();
        let proposal = atom_cid(&p).unwrap().to_string();
        let row = |input: &Reconciliation, device: &str, kind: &str| {
            let mut e = crossing::event(input, kind, "2026-12-29T00:00:00+00:00").unwrap();
            if !device.is_empty() {
                e.classified_as.push(format!("via:{device}"));
            }
            (atom_cid(&e).unwrap(), FlowRecord::Event(e))
        };
        let mut tampered = row(&different, "third", "proposal");
        if let FlowRecord::Event(e) = &mut tampered.1 {
            e.classified_as[1].clone_from(&proposal);
        }
        let mut child = p.clone();
        child.supersedes = Some(proposal.clone());
        let mut grandchild = child.clone();
        grandchild.supersedes = Some(atom_cid(&child).unwrap().to_string());
        let rows = vec![
            row(&child, "one", "qualification"),
            row(&child, "one", "qualification"),
            row(&child, "two", "qualification"),
            row(&child, "third", "proposal"),
            row(&grandchild, "fourth", "qualification"),
            row(&p, "one", "proposal"),
            row(&p, "one", "qualification"),
            row(&p, "one", "qualification"),
            row(&p, "two", "qualification"),
            row(&p, "", "proposal"),
            row(&different, "third", "proposal"),
            tampered,
        ];
        for kinds in [vec!["proposal"], vec!["qualification"], vec![]] {
            let partial = allow
                .clone()
                .with_shaped("meaning@1", kinds.clone(), "meaning@1");
            assert!(crossing::count_history(&rows, &proposal, |_| true, &partial).is_null());
            for kind in ["proposal", "qualification"] {
                let event = crossing::event(&p, kind, "2026-12-29T00:00:00+00:00").unwrap();
                assert_eq!(partial.admits(&event), kinds.contains(&kind));
            }
        }
        let unrelated = atom_cid(&different).unwrap().to_string();
        assert_eq!(
            crossing::count_history(&rows, &unrelated, |_| true, &allow)
                ["directQualificationDevices"],
            0
        );
        let counts = crossing::count_history(&rows, &proposal, |d| d != "two", &allow);
        assert_eq!(
            counts,
            json!({"proposalDevices":1,"qualificationDevices":1,"directQualificationDevices":1})
        );
        assert_eq!(
            crossing::count_history(&rows, &proposal, |_| false, &allow),
            json!({"proposalDevices":0,"qualificationDevices":0,"directQualificationDevices":0})
        );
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
