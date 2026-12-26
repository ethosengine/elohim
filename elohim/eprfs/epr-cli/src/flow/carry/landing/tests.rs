use elohim_epr_rea::{atom_cid, AgentRef, FlowEvent, Magnitude, ReaVerb};
use serde_json::json;

use super::landing_grant::Terms;
use super::*;

/// What is changed, in words, and the change.
type SlotChange = (&'static str, fn(&mut Vec<String>));

const ME: &str = "did:key:me";
const LANDER: &str = "did:key:lander";
const ISSUER: &str = "did:key:issuer";
const STEWARD: &str = "human:fixture";
const DEV: &str = "refs/heads/dev";
const BEFORE: &str = "89abcdef0123456789abcdef0123456789abcdef";
const CANDIDATE: &str = "0123456789abcdef0123456789abcdef01234567";
/// In milliseconds, inside the grant's window.
const FOLDED_AT: u64 = 1_768_435_200_000;

fn at(raw: &str) -> DateTime<Utc> {
    raw.parse().unwrap()
}

fn repository() -> Cid {
    atom_cid(&"repository".to_string()).unwrap()
}

fn terms() -> Terms {
    Terms {
        steward: STEWARD.into(),
        repository: repository(),
        issuer: ISSUER.into(),
        lander: LANDER.into(),
        git_ref: DEV.into(),
        valid_from: at("2026-01-15T00:00:00Z"),
        valid_until: at("2026-01-16T00:00:00Z"),
    }
}

fn event(resource: Cid, slots: Vec<String>) -> (Cid, FlowRecord) {
    let mut classified_as = vec!["fixture".to_string(), String::new()];
    classified_as.extend(slots);
    let record = FlowRecord::Event(FlowEvent {
        action: ReaVerb::Cite,
        provider: AgentRef(STEWARD.into()),
        receiver: AgentRef("repo:fixture".into()),
        resource,
        quantity: Magnitude::Count {
            value: 1.0,
            unit: "dev-landing".into(),
        },
        process: None,
        in_scope_of: repository(),
        fulfills: Vec::new(),
        satisfies: Vec::new(),
        occurred_at: "2026-01-01T00:00:00Z".into(),
        classified_as,
    });
    (record.cid().unwrap(), record)
}

fn grant() -> Cid {
    terms().commitment().cid().unwrap()
}

fn issued() -> (Cid, FlowRecord) {
    let mut slots = vec![
        "reason:landing-grant".to_string(),
        "measure:dev-landing@1".into(),
    ];
    slots.extend(
        terms()
            .env()
            .into_iter()
            .map(|(key, value)| format!("env:{key}={value}")),
    );
    slots.push(format!("via:{ISSUER}"));
    event(grant(), slots)
}

/// The offer of the landing the tests ask about, as folded from `via`, after `edit`.
fn offered(via: &str, edit: impl FnOnce(&mut Vec<String>)) -> (Cid, FlowRecord) {
    let mut slots = vec![
        "reason:landing-offer".to_string(),
        "measure:dev-landing@1".into(),
        format!("env:ref={DEV}"),
        format!("env:predecessor={BEFORE}"),
        format!("env:candidate={CANDIDATE}"),
    ];
    edit(&mut slots);
    slots.push(format!("via:{via}"));
    event(grant(), slots)
}

fn answer(checks: serde_json::Value, gates: serde_json::Value) -> serde_json::Value {
    json!({
        "answer": "landing-checks@1",
        "predecessor": BEFORE,
        "candidate": CANDIDATE,
        "mayLand": true,
        "why": [],
        "checks": checks,
        "gates": gates,
    })
}

fn passed() -> serde_json::Value {
    json!([{"name": "doc-cut", "status": "pass", "detail": ""}])
}

fn clear() -> ChecksAnswer {
    serde_json::from_value(answer(passed(), json!([]))).unwrap()
}

fn admits_all(_: &str) -> bool {
    true
}

/// The facts beside the log that a test may replace whole.
struct Facts {
    halts: Vec<halt::Halt>,
    view: halt::View,
    checks: ChecksAnswer,
}

impl Default for Facts {
    fn default() -> Self {
        Self {
            halts: Vec::new(),
            view: halt::View::default(),
            checks: clear(),
        }
    }
}

/// The landing the tests ask about, with what `facts` give.
fn request<'a>(facts: &'a Facts, grant: &'a Cid, repository: &'a Cid) -> LandingRequest<'a> {
    LandingRequest {
        lander: LANDER,
        grant,
        git_ref: DEV,
        predecessor: BEFORE,
        candidate: CANDIDATE,
        me: Some(ME),
        admits: &admits_all,
        admitted_before: Ok(&admits_all),
        steward: STEWARD,
        repository,
        lander_folded_at: Some(FOLDED_AT),
        halts: &facts.halts,
        halt_view: &facts.view,
        evidence: Evidence::Checks(Ok(&facts.checks)),
        now: at("2026-01-15T00:00:01Z"),
    }
}

/// The answer to a landing that `facts` admit, after `change`.
fn judged_by(
    facts: &Facts,
    records: &[(Cid, FlowRecord)],
    change: impl for<'a> FnOnce(&mut LandingRequest<'a>),
) -> LandingDecision {
    judged_on(
        facts,
        &[records, &[offered(LANDER, |_| {})]].concat(),
        change,
    )
}

/// [`judged_by`] on exactly `records`, with no offer beside them.
fn judged_on(
    facts: &Facts,
    records: &[(Cid, FlowRecord)],
    change: impl for<'a> FnOnce(&mut LandingRequest<'a>),
) -> LandingDecision {
    let (grant, repository) = (grant(), repository());
    let mut request = request(facts, &grant, &repository);
    change(&mut request);
    let decision = judge_landing(records, &request);
    assert_eq!(decision.admit, decision.reason == LandingReason::Admitted);
    assert_eq!(decision.admit, decision.checks.is_empty(), "{decision:?}");
    assert_eq!(decision.admit, decision.relied_on.is_some());
    decision
}

fn judged(
    records: &[(Cid, FlowRecord)],
    change: impl for<'a> FnOnce(&mut LandingRequest<'a>),
) -> LandingDecision {
    judged_by(&Facts::default(), records, change)
}

fn reason_of(change: impl for<'a> FnOnce(&mut LandingRequest<'a>)) -> LandingReason {
    judged(&[issued()], change).reason
}

fn reason_with(checks: &serde_json::Value) -> LandingReason {
    let facts = Facts {
        checks: serde_json::from_value(checks.clone()).unwrap(),
        ..Facts::default()
    };
    judged_by(&facts, &[issued()], |_| {}).reason
}

#[test]
fn a_landing_with_everything_in_place_is_admitted_and_says_on_what() {
    let decision = judged(&[issued()], |_| {});
    assert_eq!(decision.reason, LandingReason::Admitted, "{decision:?}");
    // The offer goes by the name it has on the lander, before the fold here added `via:`.
    let FlowRecord::Event(mut offer) = offered(LANDER, |_| {}).1 else {
        unreachable!("an offer is an event")
    };
    offer.classified_as.pop();
    let offer = FlowRecord::Event(offer).cid().unwrap().to_string();
    assert_eq!(
        decision.relied_on,
        Some(ReliedOn {
            halts: "clear",
            accepted_doubts: Vec::new(),
            issuer: ISSUER.into(),
            offer,
            checks: vec!["doc-cut".into()],
            gates: Vec::new(),
        })
    );
    let printed = serde_json::to_value(&decision).unwrap();
    assert_eq!(printed["ref"], DEV);
    assert_eq!(printed["candidate"], CANDIDATE);
    assert_eq!(printed["reliedOn"]["halts"], "clear");
}

#[test]
fn a_stop_or_a_doubt_about_one_refuses_whatever_else_holds() {
    let halts = [halt::Halt {
        cid: "bafy".into(),
        device: None,
        why: "wait".into(),
        at: None,
        lift_not_counted: None,
    }];
    let mut unsure = halt::View::default();
    unsure.moved();
    let ask = |halts: &[halt::Halt], view: &halt::View| {
        let facts = Facts {
            halts: halts.to_vec(),
            view: view.clone(),
            ..Facts::default()
        };
        judged_by(&facts, &[issued()], |_| {}).reason
    };
    assert_eq!(ask(&halts, &unsure), LandingReason::LandingHalted);
    assert_eq!(ask(&[], &unsure), LandingReason::HaltViewUnknown);
    let silent = |device: &str| halt::View {
        not_heard: vec![halt::NotHeard {
            device: device.into(),
            since: None,
        }],
        ..halt::View::default()
    };
    // A silent device is named and blocks nothing, unless it is the one that lands.
    assert_eq!(ask(&[], &silent(ISSUER)), LandingReason::Admitted);
    assert_eq!(
        ask(&[], &silent(LANDER)),
        LandingReason::LanderViewIncomplete
    );
}

/// A person's word that a doubt may be passed over does not stop a landing, and the answer names whose
/// records may be missing under it.
#[test]
fn an_admission_names_the_devices_whose_doubt_was_accepted_here() {
    let facts = Facts {
        view: halt::View {
            accepted: vec![ISSUER.into()],
            ..halt::View::default()
        },
        ..Facts::default()
    };
    let decision = judged_by(&facts, &[issued()], |_| {});
    let printed = serde_json::to_value(&decision).unwrap();
    assert_eq!(
        printed["reliedOn"]["acceptedDoubts"],
        serde_json::json!([ISSUER])
    );
    assert!(decision.text().contains(ISSUER), "{}", decision.text());
    assert!(!judged(&[issued()], |_| {}).text().contains(ISSUER));
}

#[test]
fn the_lander_is_another_admitted_device_seen_whole() {
    assert_eq!(reason_of(|r| r.me = None), LandingReason::NotADevice);
    assert_eq!(
        reason_of(|r| r.admits = &|device| device != LANDER),
        LandingReason::LanderNotAdmitted
    );
    assert_eq!(
        reason_of(|r| r.me = Some(LANDER)),
        LandingReason::LanderNotAdmitted
    );
    assert_eq!(
        reason_of(|r| r.lander_folded_at = None),
        LandingReason::LanderViewIncomplete
    );
    assert_eq!(
        reason_of(|r| r.now = at("2026-01-14T00:00:00Z")),
        LandingReason::ClockBehindFold
    );
}

#[test]
fn the_permission_must_hold() {
    assert_eq!(judged(&[], |_| {}).reason, LandingReason::GrantAbsent);
    assert_eq!(
        reason_of(|r| r.git_ref = "refs/heads/main"),
        LandingReason::GrantNotVerified
    );
    assert_eq!(
        reason_of(|r| r.steward = "human:other"),
        LandingReason::GrantNotVerified
    );
    assert_eq!(
        reason_of(|r| r.now = at("2026-02-01T00:00:00Z")),
        LandingReason::GrantOutsideWindow
    );
    let end = event(
        grant(),
        vec![
            "reason:grant-end".into(),
            "measure:dev-landing@1".into(),
            "via:did:key:any".into(),
        ],
    );
    assert_eq!(
        judged(&[issued(), end], |_| {}).reason,
        LandingReason::GrantEnded
    );
}

#[test]
fn issuer_and_lander_stood_before_the_landing_and_the_issuer_stands_now() {
    assert_eq!(
        reason_of(|r| r.admitted_before = Err("no roster there")),
        LandingReason::StandingUnknown
    );
    assert_eq!(
        reason_of(|r| r.admitted_before = Ok(&|device| device != ISSUER)),
        LandingReason::NotStanding
    );
    assert_eq!(
        reason_of(|r| r.admitted_before = Ok(&|device| device != LANDER)),
        LandingReason::NotStanding
    );
    assert_eq!(
        reason_of(|r| r.admits = &|device| device != ISSUER),
        LandingReason::NotStanding
    );
}

#[test]
fn only_a_whole_yes_of_the_checks_for_these_commits_counts() {
    assert_eq!(
        reason_of(|r| r.evidence = Evidence::Checks(Err("exit 2"))),
        LandingReason::ChecksUnavailable
    );
    let good = answer(passed(), json!([]));
    assert_eq!(reason_with(&good), LandingReason::Admitted);
    let with = |field: &str, value: serde_json::Value| {
        let mut changed = good.clone();
        changed[field] = value;
        reason_with(&changed)
    };
    for (field, value) in [
        ("answer", json!("landing-checks@2")),
        ("predecessor", json!(CANDIDATE)),
        ("candidate", json!(BEFORE)),
    ] {
        assert_eq!(
            with(field, value),
            LandingReason::ChecksUnavailable,
            "{field}"
        );
    }
    assert_eq!(
        with("mayLand", json!(false)),
        LandingReason::PathsNotListed,
        "with no cause given"
    );
    assert_eq!(with("checks", json!([])), LandingReason::CheckFailed);
    for status in ["refuse", "cannot-run"] {
        let rows = json!([
            {"name": "doc-cut", "status": "pass"},
            {"name": "fleet-roll", "status": status, "detail": "why"},
        ]);
        assert_eq!(with("checks", rows), LandingReason::CheckFailed, "{status}");
    }
}

#[test]
fn an_answer_of_another_shape_is_no_answer() {
    let good = answer(passed(), json!([]));
    let parses =
        |value: &serde_json::Value| serde_json::from_value::<ChecksAnswer>(value.clone()).is_ok();
    assert!(parses(&good));
    let fields: Vec<String> = good.as_object().unwrap().keys().cloned().collect();
    for field in fields {
        let mut without = good.clone();
        without.as_object_mut().unwrap().remove(&field);
        assert!(!parses(&without), "without {field}");
    }
    for (field, value) in [
        ("another", json!(1)),
        ("mayLand", json!("true")),
        ("checks", json!([{"name": "x", "status": "passed"}])),
        (
            "checks",
            json!([{"name": "x", "status": "pass", "more": 1}]),
        ),
        ("gates", json!([{"project": "x"}])),
        (
            "gates",
            json!([{"project": "x", "closure": "c", "method": "m"}]),
        ),
        (
            "gates",
            json!([{
                "project": "x", "closure": "c", "method": "m", "input": "i", "unavailable": "why",
            }]),
        ),
    ] {
        let mut changed = good.clone();
        changed[field] = value.clone();
        assert!(!parses(&changed), "{field} {value}");
    }
}

#[test]
fn a_selected_gate_needs_a_derivation_and_a_pass() {
    let keyed = json!({"project": "genesis", "closure": "c", "method": "m", "input": "i"});
    let without = json!({"project": "orchestrator", "unavailable": "no closure"});
    assert_eq!(
        reason_with(&answer(passed(), json!([keyed, without]))),
        LandingReason::GateUnavailable
    );
    assert_eq!(
        reason_with(&answer(passed(), json!([keyed]))),
        LandingReason::GateUnproven
    );
}

#[test]
fn a_red_for_the_candidate_refuses_a_landing_that_needs_no_gate() {
    let red = event(
        repository(),
        vec![
            "reason:verdict".into(),
            "measure:gate-verdict@1".into(),
            "env:project=genesis".into(),
            "env:closure=c".into(),
            format!("env:commit={CANDIDATE}"),
            "env:success=false".into(),
        ],
    );
    let decision = judged(&[issued(), red.clone()], |_| {});
    assert_eq!(decision.reason, LandingReason::RedUnanswered);
    assert!(decision.checks[0].contains(&format!("{ME}/{}", red.0)));
    // One written in the shape of a station record is a red all the same.
    let FlowRecord::Event(mut shaped) = red.1 else {
        unreachable!("the red is an event")
    };
    shaped.classified_as[0] = crate::flow::station_crossing::TAG.into();
    let shaped = FlowRecord::Event(shaped);
    let decision = judged(&[issued(), (shaped.cid().unwrap(), shaped)], |_| {});
    assert_eq!(decision.reason, LandingReason::RedUnanswered);
}

#[test]
fn only_the_lander_itself_offers_exactly_this_landing() {
    let reason =
        |offer: (Cid, FlowRecord)| judged_on(&Facts::default(), &[issued(), offer], |_| {}).reason;
    assert_eq!(reason(offered(LANDER, |_| {})), LandingReason::Admitted);
    assert_eq!(
        judged_on(&Facts::default(), &[issued()], |_| {}).reason,
        LandingReason::OfferNotSeen
    );
    for other in [ISSUER, "did:key:stranger"] {
        assert_eq!(
            reason(offered(other, |_| {})),
            LandingReason::OfferNotTheLanders
        );
    }
    let changes: [SlotChange; 8] = [
        ("another ref", |s| s[2] = "env:ref=refs/trial/dev".into()),
        ("another base", |s| {
            s[3] = format!("env:predecessor={CANDIDATE}");
        }),
        ("another change", |s| {
            s[4] = format!("env:candidate={BEFORE}");
        }),
        ("no base", |s| {
            s.remove(3);
        }),
        ("two changes", |s| {
            s.push(format!("env:candidate={BEFORE}"));
        }),
        ("a second kind", |s| s.push("reason:unhalt".into())),
        ("a second measure", |s| {
            s.push("measure:gate-verdict@1".into());
        }),
        ("a grant", |s| s[0] = "reason:landing-grant".into()),
    ];
    for (what, change) in changes {
        assert_eq!(
            reason(offered(LANDER, change)),
            LandingReason::OfferNotSeen,
            "{what}"
        );
    }
    // A subject is text about something, and no statement.
    for (at, what) in [(0, "the kind"), (1, "the measure"), (4, "the change")] {
        let (_, mut record) = offered(LANDER, |_| {});
        if let FlowRecord::Event(event) = &mut record {
            event.classified_as[1] = event.classified_as.remove(2 + at);
        }
        let offer = (record.cid().unwrap(), record);
        assert_eq!(reason(offer), LandingReason::OfferNotSeen, "{what}");
    }
    // Folded over two devices it is nobody's own word.
    let relayed = offered(LANDER, |s| s.push(format!("via:{ISSUER}")));
    assert_eq!(reason(relayed), LandingReason::OfferNotTheLanders);
    // An offer gives no leave of its own.
    let alone = judged_on(&Facts::default(), &[offered(LANDER, |_| {})], |_| {});
    assert_eq!(alone.reason, LandingReason::GrantAbsent);
}

/// The answer to whether a landing accepted on `passes` still stands.
fn standing_on(
    facts: &Facts,
    records: &[(Cid, FlowRecord)],
    passes: Option<&[&str]>,
    change: impl for<'a> FnOnce(&mut LandingRequest<'a>),
) -> LandingDecision {
    let (grant, repository) = (grant(), repository());
    let mut request = LandingRequest {
        evidence: Evidence::Accepted(passes),
        ..request(facts, &grant, &repository)
    };
    change(&mut request);
    judge_landing(&[records, &[offered(LANDER, |_| {})]].concat(), &request)
}

/// It is judged as when it was accepted, by what has come since, and without the checks.
#[test]
fn a_landing_accepted_before_stands_until_something_says_otherwise() {
    let ok = Facts::default();
    let reason = |records: &[(Cid, FlowRecord)], passes: Option<&[&str]>| {
        standing_on(&ok, records, passes, |_| {}).reason
    };
    assert_eq!(reason(&[issued()], Some(&[])), LandingReason::Admitted);
    assert_eq!(reason(&[issued()], None), LandingReason::NotRecorded);
    assert_eq!(reason(&[], Some(&[])), LandingReason::GrantAbsent);

    // A stop pulled after the move, and a doubt about one.
    let stopped = Facts {
        halts: vec![halt::Halt {
            cid: "bafystop".into(),
            device: Some(LANDER.into()),
            why: "a red ref moved".into(),
            at: None,
            lift_not_counted: None,
        }],
        ..Facts::default()
    };
    let decision = standing_on(&stopped, &[issued()], Some(&[]), |_| {});
    assert_eq!(decision.reason, LandingReason::LandingHalted);
    assert_eq!(
        decision.checks,
        [format!(
            "a stop on peer landing stands: bafystop on {LANDER}: a red ref moved"
        )]
    );
    let mut unsure = Facts::default();
    unsure.view.moved();
    let decision = standing_on(&unsure, &[issued()], Some(&[]), |_| {});
    assert_eq!(decision.reason, LandingReason::HaltViewUnknown);
    assert!(decision.checks[0].starts_with("it is not known whether a stop"));

    // The grant.
    let end = event(
        grant(),
        vec![
            "reason:grant-end".into(),
            "measure:dev-landing@1".into(),
            "via:did:key:any".into(),
        ],
    );
    assert_eq!(
        reason(&[issued(), end], Some(&[])),
        LandingReason::GrantEnded
    );
    let late = standing_on(&ok, &[issued()], Some(&[]), |request| {
        request.now = at("2026-01-16T00:00:00Z");
    });
    assert_eq!(late.reason, LandingReason::GrantOutsideWindow);

    // The lander.
    let gone = standing_on(&ok, &[issued()], Some(&[]), |request| {
        request.admits = &|device| device != LANDER;
    });
    assert_eq!(gone.reason, LandingReason::LanderNotAdmitted);
    let another = standing_on(&ok, &[issued()], Some(&[]), |request| {
        request.candidate = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    });
    assert_eq!(another.reason, LandingReason::OfferNotSeen);

    // A red heard since, and a pass that is not here any more.
    let red = event(
        repository(),
        vec![
            "reason:verdict".into(),
            "measure:gate-verdict@1".into(),
            "env:project=genesis".into(),
            "env:closure=c".into(),
            format!("env:commit={CANDIDATE}"),
            "env:success=false".into(),
        ],
    );
    assert_eq!(
        reason(&[issued(), red], Some(&[])),
        LandingReason::RedUnanswered
    );
    assert_eq!(
        reason(&[issued()], Some(&["did:key:lander/bafypass"])),
        LandingReason::GateUnproven
    );
}
