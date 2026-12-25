use std::cell::RefCell;

use elohim_epr_rea::{atom_cid, AgentRef, Magnitude, ReaVerb};
use serde_json::json;

use super::*;
use crate::peer::verdict_derivation::VerifiedDerivation;

/// What is changed, in words, and the change.
type SlotChange = (&'static str, fn(&mut Vec<String>));

const ME: &str = "did:key:me";
const SIBLING: &str = "did:key:sibling";
const STRANGER: &str = "did:key:stranger";
const CANDIDATE: &str = "0123456789abcdef0123456789abcdef01234567";
const EARLIER: &str = "89abcdef0123456789abcdef0123456789abcdef";

fn gate(project: &str) -> Gate {
    Gate {
        project: project.into(),
        closure: format!("closure of {project}"),
        method: format!("method of {project}"),
        input: format!("input of {project}"),
    }
}

/// A gate verdict for `gate` at the candidate, after `edit` has changed its slots.
fn verdict(
    gate: &Gate,
    via: Option<&str>,
    edit: impl FnOnce(&mut Vec<String>),
) -> (Cid, FlowRecord) {
    let mut slots = vec![
        "reason:verdict".to_string(),
        format!("measure:{GATE_VERDICT_MEASURE}"),
        format!("env:project={}", gate.project),
        format!("env:closure={}", gate.closure),
        format!("env:commit={CANDIDATE}"),
        "env:success=true".to_string(),
        format!("fixture:method={}", gate.method),
        format!("fixture:input={}", gate.input),
    ];
    edit(&mut slots);
    slots.extend(via.map(|via| format!("via:{via}")));
    let mut classified_as = vec!["gate-verdict:fixture".to_string(), String::new()];
    classified_as.extend(slots);
    let record = FlowRecord::Event(FlowEvent {
        action: ReaVerb::Produce,
        provider: AgentRef("agent:fixture".into()),
        receiver: AgentRef("repo:fixture".into()),
        resource: atom_cid(&"result".to_string()).unwrap(),
        quantity: Magnitude::Count {
            value: 1.0,
            unit: "wall-s".into(),
        },
        process: None,
        in_scope_of: atom_cid(&"scope".to_string()).unwrap(),
        fulfills: Vec::new(),
        satisfies: Vec::new(),
        occurred_at: "2026-01-01T00:00:00Z".into(),
        classified_as,
    });
    (record.cid().unwrap(), record)
}

fn set(slots: &mut Vec<String>, prefix: &str, value: &str) {
    slots.retain(|slot| !slot.starts_with(prefix));
    slots.push(format!("{prefix}{value}"));
}

fn pass(gate: &Gate, via: Option<&str>) -> (Cid, FlowRecord) {
    verdict(gate, via, |_| {})
}

fn red(gate: &Gate, via: Option<&str>) -> (Cid, FlowRecord) {
    verdict(gate, via, |slots| set(slots, "env:success=", "false"))
}

/// The name of the red `gate` left on `device`, as that device wrote it.
fn name(gate: &Gate, device: &str) -> String {
    format!("{device}/{}", red(gate, None).0)
}

/// A pass run knowing these reds.
fn answering(gate: &Gate, via: Option<&str>, reds: &[String]) -> (Cid, FlowRecord) {
    verdict(gate, via, |slots| {
        slots.push("env:run=fresh".into());
        slots.extend(reds.iter().map(|red| format!("env:answers={red}")));
    })
}

/// Stands in for the signature check, which has tests of its own: what the record's `fixture:` slots
/// name is what its signature covers, and a record without them is an untyped green.
fn signed(event: &FlowEvent, via: &str) -> DerivationClaim {
    let field = |prefix: &str| {
        event
            .classified_as
            .iter()
            .find_map(|slot| slot.strip_prefix(prefix))
            .map(str::to_string)
    };
    assert_eq!(field("via:").as_deref(), Some(via), "shown as folded");
    let (Some(method), Some(input)) = (field("fixture:method="), field("fixture:input=")) else {
        return DerivationClaim::None;
    };
    if let Some(cause) = field("fixture:refused=") {
        return DerivationClaim::Refused(cause);
    }
    DerivationClaim::Verified(Box::new(VerifiedDerivation {
        produce: "produce".into(),
        corpus_verified: None,
        output: "output".into(),
        method,
        input,
        input_form: "projected".into(),
        note: "note".into(),
        signer: "signer".into(),
        signer_binding: "channel-claim".into(),
        basis: "computed".into(),
        deterministic: true,
        result: json!({
            "v": 1,
            "verdict": "pass",
            "full": field("fixture:partial=").is_none(),
            "bytes": "key",
            "commit": field("fixture:commit=").or_else(|| field("env:commit=")),
        }),
    }))
}

fn asked(records: &[(Cid, FlowRecord)], gates: &[Gate]) -> Result<Vec<Proof>, NoPass> {
    every_gate_passes(
        records,
        CANDIDATE,
        gates,
        &Heard {
            me: ME,
            admits: &|device| device == SIBLING,
            judge: &signed,
        },
    )
}

fn unproven(project: &str) -> Result<Vec<Proof>, NoPass> {
    Err(NoPass::Unproven(vec![project.into()]))
}

fn unanswered(names: &[String]) -> Result<Vec<Proof>, NoPass> {
    Err(NoPass::RedUnanswered(names.to_vec()))
}

#[test]
fn a_signed_pass_proves_its_gate_from_here_or_from_an_admitted_device() {
    let gate = gate("orchestrator");
    for (via, device) in [(None, ME), (Some(SIBLING), SIBLING)] {
        let proofs = asked(&[pass(&gate, via)], std::slice::from_ref(&gate)).unwrap();
        // Named as its own device wrote it, whatever the fold added here.
        let written = pass(&gate, None).0;
        assert_eq!(
            proofs,
            [Proof {
                answered: Vec::new(),
                project: "orchestrator".into(),
                pass: format!("{device}/{written}"),
            }]
        );
    }
    assert_eq!(
        asked(&[pass(&gate, Some(STRANGER))], std::slice::from_ref(&gate)),
        unproven("orchestrator")
    );
}

/// The closure is what was tested, so an earlier commit's pass of the same closure counts.
#[test]
fn a_pass_of_the_same_closure_at_another_commit_proves_the_gate() {
    let gate = gate("orchestrator");
    let earlier = verdict(&gate, Some(SIBLING), |slots| {
        set(slots, "env:commit=", EARLIER);
    });
    assert!(asked(&[earlier], std::slice::from_ref(&gate)).is_ok());
}

#[test]
fn every_gate_needs_a_pass_of_its_own() {
    let gates = [gate("genesis"), gate("orchestrator")];
    assert_eq!(asked(&[], &[]), Ok(Vec::new()), "a landing without gates");
    assert_eq!(asked(&[pass(&gates[1], None)], &gates), unproven("genesis"));
    let both = [pass(&gates[1], None), pass(&gates[0], Some(SIBLING))];
    let proofs = asked(&both, &gates).unwrap();
    assert_eq!(proofs.len(), 2);
    assert_eq!(proofs[0].project, "genesis");
}

#[test]
fn what_is_no_signed_pass_of_this_derivation_proves_nothing() {
    let gate = gate("orchestrator");
    let changed: [SlotChange; 13] = [
        ("another method", |s| set(s, "fixture:method=", "other")),
        ("another input", |s| set(s, "fixture:input=", "other")),
        ("untyped", |s| {
            s.retain(|slot| !slot.starts_with("fixture:"))
        }),
        ("refused", |s| s.push("fixture:refused=forged".into())),
        ("partial", |s| s.push("fixture:partial=".into())),
        ("a result for another commit", |s| {
            s.push(format!("fixture:commit={EARLIER}"));
        }),
        ("under a grant", |s| s.push("env:grant=bafy".into())),
        ("carried", |s| s.push("env:carry=bafy".into())),
        ("another project", |s| set(s, "env:project=", "genesis")),
        ("another closure", |s| set(s, "env:closure=", "other")),
        ("two closures", |s| s.push("env:closure=other".into())),
        ("no commit", |s| {
            s.retain(|slot| !slot.starts_with("env:commit="));
        }),
        ("another reason", |s| set(s, "reason:", "enrichment")),
    ];
    for (name, change) in changed {
        assert_eq!(
            asked(&[verdict(&gate, None, change)], std::slice::from_ref(&gate)),
            unproven("orchestrator"),
            "{name}"
        );
    }
}

#[test]
fn a_red_stands_beside_any_pass_until_a_pass_answers_it_by_name() {
    let gate = gate("orchestrator");
    let gates = std::slice::from_ref(&gate);
    let name = name(&gate, SIBLING);
    let folded = red(&gate, Some(SIBLING));
    assert_eq!(
        asked(&[folded.clone(), pass(&gate, None)], gates),
        unanswered(std::slice::from_ref(&name))
    );
    let answer = answering(&gate, None, std::slice::from_ref(&name));
    for log in [
        [folded.clone(), answer.clone()],
        [answer.clone(), folded.clone()],
    ] {
        assert!(asked(&log, gates).is_ok());
    }
    // Known here by another CID than its name says, since the fold added `via:`.
    assert!(!name.ends_with(&folded.0.to_string()));
    let by_folded = answering(&gate, None, &[format!("{SIBLING}/{}", folded.0)]);
    let by_other_device = answering(&gate, None, &[name.replace(SIBLING, ME)]);
    for wrong in [by_folded, by_other_device] {
        assert_eq!(
            asked(&[folded.clone(), wrong], gates),
            unanswered(std::slice::from_ref(&name))
        );
    }
    // The device that saw the red may answer it itself, and a stranger may not.
    let own = answering(&gate, Some(SIBLING), std::slice::from_ref(&name));
    assert!(asked(&[folded.clone(), own], gates).is_ok());
    let strange = answering(&gate, Some(STRANGER), std::slice::from_ref(&name));
    assert_eq!(
        asked(&[folded, strange, pass(&gate, None)], gates),
        unanswered(&[name])
    );
}

#[test]
fn each_red_is_answered_for_itself() {
    let gate = gate("orchestrator");
    let gates = std::slice::from_ref(&gate);
    let names = [name(&gate, SIBLING), name(&gate, ME)];
    let reds = [red(&gate, Some(SIBLING)), red(&gate, None)];
    let log = |answers: &[&[String]]| {
        let mut log = reds.to_vec();
        log.extend(answers.iter().map(|reds| answering(&gate, None, reds)));
        log
    };
    assert_eq!(asked(&log(&[&names[..1]]), gates), unanswered(&names[1..]));
    assert!(asked(&log(&[&names]), gates).is_ok());
    assert!(asked(&log(&[&names[..1], &names[1..]]), gates).is_ok());
}

#[test]
fn the_proof_names_each_answered_red_with_the_pass_that_answered_it() {
    let gates = [gate("orchestrator"), gate("genesis")];
    let names = [name(&gates[0], SIBLING), name(&gates[0], ME)];
    let first = answering(&gates[0], None, &names[..1]);
    let second = answering(&gates[0], Some(SIBLING), &names[1..]);
    // The older pass of the same gate is the first one in the log, and it answered nothing.
    let log = [
        pass(&gates[0], None),
        pass(&gates[1], None),
        red(&gates[0], Some(SIBLING)),
        red(&gates[0], None),
        first.clone(),
        second.clone(),
    ];
    let by = [
        format!("{ME}/{}", first.0),
        format!("{SIBLING}/{}", answering(&gates[0], None, &names[1..]).0),
    ];
    let proofs = asked(&log, &gates).unwrap();
    let answered: Vec<_> = names
        .iter()
        .zip(&by)
        .map(|(red, by)| Answered {
            red: red.clone(),
            by: by.clone(),
        })
        .collect();
    assert_eq!(proofs[0].answered, answered);
    assert!(by.contains(&proofs[0].pass), "{}", proofs[0].pass);
    assert_eq!(proofs[1].answered, []);
    let shown = serde_json::to_value(&proofs).unwrap();
    assert_eq!(shown[0]["answered"][0]["red"], names[0]);
    assert!(shown[1].get("answered").is_none(), "{shown}");
}

#[test]
fn only_a_fresh_signed_pass_of_the_same_gate_answers() {
    let gates = [gate("orchestrator"), gate("genesis")];
    let name = name(&gates[0], SIBLING);
    let answer = |edit: fn(&mut Vec<String>)| {
        let name = name.clone();
        verdict(&gates[0], None, move |slots| {
            slots.push("env:run=fresh".into());
            slots.push(format!("env:answers={name}"));
            edit(slots);
        })
    };
    let changed: [SlotChange; 5] = [
        ("reused", |s| set(s, "env:run=", "reused")),
        ("not said to be fresh", |s| {
            s.retain(|slot| !slot.starts_with("env:run="));
        }),
        ("untyped", |s| {
            s.retain(|slot| !slot.starts_with("fixture:"))
        }),
        ("another method", |s| set(s, "fixture:method=", "other")),
        ("itself red", |s| set(s, "env:success=", "false")),
    ];
    let around = [
        red(&gates[0], Some(SIBLING)),
        pass(&gates[0], None),
        pass(&gates[1], None),
    ];
    let with = |record: (Cid, FlowRecord)| {
        let mut log = around.to_vec();
        log.push(record);
        asked(&log, &gates)
    };
    assert!(with(answer(|_| {})).is_ok());
    for (what, change) in changed {
        let Err(NoPass::RedUnanswered(left)) = with(answer(change)) else {
            panic!("{what}");
        };
        assert!(left.contains(&name), "{what}");
    }
    let other_gate = answering(&gates[1], None, std::slice::from_ref(&name));
    assert_eq!(with(other_gate), unanswered(&[name]));
}

#[test]
fn whatever_does_not_state_one_success_is_a_red() {
    let gate = gate("orchestrator");
    let changed: [SlotChange; 5] = [
        ("false", |s| set(s, "env:success=", "false")),
        ("another word", |s| set(s, "env:success=", "True")),
        ("nothing", |s| {
            s.retain(|slot| !slot.starts_with("env:success="));
        }),
        ("both", |s| s.push("env:success=false".into())),
        ("twice", |s| s.push("env:success=true".into())),
    ];
    for (name, change) in changed {
        let log = [verdict(&gate, None, change), pass(&gate, None)];
        assert!(
            matches!(
                asked(&log, std::slice::from_ref(&gate)),
                Err(NoPass::RedUnanswered(_))
            ),
            "{name}"
        );
    }
}

#[test]
fn a_red_counts_by_the_candidate_or_by_the_closure() {
    let asked_of = gate("orchestrator");
    let gates = std::slice::from_ref(&asked_of);
    let with = |record: (Cid, FlowRecord)| asked(&[record, pass(&asked_of, None)], gates);
    let stands = |record| matches!(with(record), Err(NoPass::RedUnanswered(_)));
    let failed = |edit: fn(&mut Vec<String>)| {
        verdict(&asked_of, None, move |slots| {
            set(slots, "env:success=", "false");
            edit(slots);
        })
    };
    assert!(stands(failed(|s| set(s, "env:commit=", EARLIER))));
    assert!(stands(failed(|s| {
        set(s, "env:closure=", "a closure of another run");
    })));
    assert!(stands(red(&gate("a project not selected"), None)));
    assert!(stands(failed(|s| {
        s.retain(|slot| !slot.starts_with("env:project=") && !slot.starts_with("env:closure="));
    })));
    // Another commit and another closure is another candidate's red.
    assert!(with(failed(|s| {
        set(s, "env:commit=", EARLIER);
        set(s, "env:closure=", "a closure of another run");
    }))
    .is_ok());
    // A device that is admitted no longer cannot take its red back by leaving.
    assert_eq!(
        with(red(&asked_of, Some(STRANGER))),
        unanswered(&[name(&asked_of, STRANGER)])
    );
}

/// A red that names no gate asked about cannot be answered, whatever a pass says of it.
#[test]
fn a_red_on_a_gate_not_selected_has_no_answer() {
    let (selected, other) = (gate("orchestrator"), gate("genesis"));
    let name = name(&other, ME);
    let log = [
        red(&other, None),
        answering(&selected, None, std::slice::from_ref(&name)),
        answering(&other, None, std::slice::from_ref(&name)),
    ];
    assert_eq!(
        asked(&log, std::slice::from_ref(&selected)),
        unanswered(&[name])
    );
}

#[test]
fn a_red_measurement_is_no_gates_red_unless_it_names_a_gates_closure() {
    let selected = gate("orchestrator");
    let gates = std::slice::from_ref(&selected);
    let measure = "measure-build-forecast";
    let measured = |closure: &str| {
        let closure = closure.to_string();
        verdict(&selected, None, move |slots| {
            set(slots, "env:project=", measure);
            set(slots, "env:closure=", &closure);
            set(slots, "env:success=", "false");
        })
    };
    assert!(asked(&[measured("of its own"), pass(&selected, None)], gates).is_ok());
    assert!(matches!(
        asked(&[measured(&selected.closure), pass(&selected, None)], gates),
        Err(NoPass::RedUnanswered(_))
    ));
}

/// The signature check is the costly part, so it is asked only of rows that could prove a gate.
#[test]
fn only_greens_of_the_gate_are_checked() {
    let selected = gate("orchestrator");
    let checked = RefCell::new(0);
    let log = [
        red(&selected, None),
        pass(&gate("genesis"), None),
        pass(&selected, Some(STRANGER)),
        pass(&selected, None),
    ];
    let judge = |event: &FlowEvent, via: &str| {
        *checked.borrow_mut() += 1;
        signed(event, via)
    };
    let answer = every_gate_passes(
        &log,
        CANDIDATE,
        std::slice::from_ref(&selected),
        &Heard {
            me: ME,
            admits: &|device| device == SIBLING,
            judge: &judge,
        },
    );
    assert!(matches!(answer, Err(NoPass::RedUnanswered(_))));
    assert_eq!(*checked.borrow(), 1);
}

/// A landing accepted here names its passes, and they say again which gates it needed.
#[test]
fn the_named_passes_give_back_their_gates() {
    let gates = [gate("genesis"), gate("orchestrator")];
    let heard = Heard {
        me: ME,
        admits: &|device| device == SIBLING,
        judge: &signed,
    };
    let records = [
        pass(&gates[0], None),
        pass(&gates[1], Some(SIBLING)),
        pass(&gate("other"), None),
        red(&gates[0], None),
    ];
    let named = |gate: &Gate, device: &str| format!("{device}/{}", pass(gate, None).0);
    let (first, second) = (named(&gates[0], ME), named(&gates[1], SIBLING));
    let again = |names: &[&str]| gates_proven_by(&records, names, &heard);
    assert_eq!(again(&[]), Ok(Vec::new()));
    let found = again(&[&first, &second]).unwrap();
    assert_eq!(found.len(), 2);
    assert!(gates.iter().all(|gate| found.contains(gate)));
    // Every red of such a gate then counts, as when it was accepted.
    assert_eq!(asked(&records, &found), unanswered(&[name(&gates[0], ME)]));
    // A pass that is not that device's and a red prove nothing.
    let stranger = named(&gates[0], STRANGER);
    let red = name(&gates[0], ME);
    assert_eq!(
        again(&[&first, &stranger, &red]),
        Err(vec![stranger.clone(), red.clone()])
    );
}
