//! The carry claim's contract, proven over hand-built fold records so no daemon or clock runs.
//!
//! Devices are named `did:key:a` (this device in most cases), `did:key:b`, `did:key:l` (the lander
//! that posted the misses) and `did:key:c` (admitted nowhere). A record a device wrote itself
//! carries no `via:` slot; one folded from a sibling carries `via:<did>`. A carry is live only
//! while the miss it answers is open, so every fixture folds the lander's misses event too.

use cid::Cid;
use elohim_epr_rea::{
    atom_cid, AgentRef, FlowEvent, FlowRecord, FlowStore, Intent, Magnitude, ReaVerb, ResourceSpec,
};

use super::{
    append_carry_records, carried_by, decide, live_carries, own_declines, CarryDecision,
    CarryQuery, CarryRole, LanderBounds,
};
use crate::flow::intend::INTENT_TAG;
use crate::flow::misses::{self, Landing, OpenMiss, SettledBy};

const A: &str = "did:key:a";
const B: &str = "did:key:b";
const C: &str = "did:key:c";
const L: &str = "did:key:l";
const PROJECT: &str = "eprfs";
const CLOSURE: &str = "abcdef01";
const CHANGE: &str = "I0123456789abcdef0123456789abcdef01234567";
const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
const OTHER_CHANGE: &str = "Ifedcba9876543210fedcba9876543210fedcba98";

fn cid(label: &str) -> Cid {
    atom_cid(&label).expect("a string always encodes")
}

fn intent() -> Cid {
    cid("intent-1")
}

/// Admits A, B and L; C is a device of no roster here.
fn admits(device: &str) -> bool {
    matches!(device, A | B | L)
}

fn event(resource: Cid, slots: Vec<String>) -> (Cid, FlowRecord) {
    let record = FlowRecord::Event(FlowEvent {
        action: ReaVerb::Cite,
        provider: AgentRef("human:test".to_string()),
        receiver: AgentRef("repo:test/landing".to_string()),
        resource,
        quantity: Magnitude::Count {
            value: 1.0,
            unit: "dev-landing".to_string(),
        },
        process: None,
        in_scope_of: cid("scope"),
        fulfills: Vec::new(),
        satisfies: Vec::new(),
        occurred_at: "2026-11-23T00:00:00Z".to_string(),
        classified_as: slots,
    });
    (record.cid().expect("an event always encodes"), record)
}

fn landing_slots(kind: &str, env: &[(&str, String)], via: Option<&str>) -> Vec<String> {
    let mut slots = vec![
        format!("dev-landing:{kind}"),
        CHANGE.to_string(),
        format!("reason:{kind}"),
        "measure:dev-landing@1".to_string(),
        "value:1".to_string(),
    ];
    for (key, value) in env {
        slots.push(format!("env:{key}={value}"));
    }
    if let Some(device) = via {
        slots.push(format!("via:{device}"));
    }
    slots
}

struct Carry<'a> {
    via: Option<&'a str>,
    intent: Cid,
    closure: &'a str,
    commitment: &'a str,
    at_s: u64,
    valid_until: u64,
    dseq: u64,
}

impl Carry<'_> {
    fn record(&self) -> (Cid, FlowRecord) {
        event(
            self.intent,
            landing_slots(
                "carry",
                &[
                    ("at", format!("{}.000", self.at_s)),
                    ("change", CHANGE.to_string()),
                    ("closure", self.closure.to_string()),
                    ("commitment", cid(self.commitment).to_string()),
                    ("dseq", self.dseq.to_string()),
                    ("miss", cid("misses-event").to_string()),
                    ("project", PROJECT.to_string()),
                    ("valid_until", self.valid_until.to_string()),
                ],
                self.via,
            ),
        )
    }
}

fn carry(via: Option<&str>, commitment: &str, at_s: u64, valid_until: u64) -> (Cid, FlowRecord) {
    Carry {
        via,
        intent: intent(),
        closure: CLOSURE,
        commitment,
        at_s,
        valid_until,
        dseq: 1,
    }
    .record()
}

fn release(
    via: Option<&str>,
    intent: Cid,
    commitment: &str,
    at_s: u64,
    dseq: u64,
) -> (Cid, FlowRecord) {
    event(
        intent,
        landing_slots(
            "carry",
            &[
                ("at", format!("{at_s}.000")),
                ("change", CHANGE.to_string()),
                ("closure", CLOSURE.to_string()),
                ("commitment", cid(commitment).to_string()),
                ("dseq", dseq.to_string()),
                ("project", PROJECT.to_string()),
                ("release", "1".to_string()),
            ],
            via,
        ),
    )
}

fn verdict(via: Option<&str>, closure: &str, success: bool) -> (Cid, FlowRecord) {
    let mut slots = vec![
        "observation".to_string(),
        ".".to_string(),
        "reason:verdict".to_string(),
        "measure:gate-verdict@1".to_string(),
        format!("env:project={PROJECT}"),
        format!("env:closure={closure}"),
        format!("env:success={success}"),
    ];
    if let Some(device) = via {
        slots.push(format!("via:{device}"));
    }
    event(cid("subject"), slots)
}

/// The lander's crossing misses event on `intent`, naming `closure` for the project.
fn misses_on(via: Option<&str>, intent: Cid, closure: &str) -> (Cid, FlowRecord) {
    misses_for(via, intent, closure, CHANGE)
}

/// A misses event for a named change. Two intents of one change from one announcer are one ask
/// re-raised, and the newer settles the older (`misses::miss_settled`); two changes are two asks.
fn misses_for(via: Option<&str>, intent: Cid, closure: &str, change: &str) -> (Cid, FlowRecord) {
    misses_with_wait(via, intent, closure, change, None)
}

fn misses_with_wait(
    via: Option<&str>,
    intent: Cid,
    closure: &str,
    change: &str,
    wait_until: Option<u64>,
) -> (Cid, FlowRecord) {
    let mut env = vec![
        ("change", change.to_string()),
        (
            "commit",
            "0123456789abcdef0123456789abcdef01234567".to_string(),
        ),
        ("ref", "refs/heads/self/carry-test".to_string()),
        ("miss", format!("{PROJECT}={closure}")),
    ];
    if let Some(wait_until) = wait_until {
        env.push(("wait_until", wait_until.to_string()));
    }
    event(intent, landing_slots("misses", &env, via))
}

/// The lander L's misses event for the default intent and closure.
fn misses() -> (Cid, FlowRecord) {
    misses_on(Some(L), intent(), CLOSURE)
}

fn query<'a>(
    me: Option<&'a str>,
    now: u64,
    role: CarryRole<'a>,
    intent: &'a Cid,
) -> CarryQuery<'a> {
    CarryQuery {
        intent,
        project: PROJECT,
        closure: CLOSURE,
        admits: &admits,
        me,
        now_unix_s: now,
        role,
        landing: &unknown_landing,
    }
}

fn unknown_landing(_: &OpenMiss) -> Landing {
    Landing::Unknown
}

fn carrier(records: &[(Cid, FlowRecord)], me: &str, now: u64) -> CarryDecision {
    let intent = intent();
    decide(records, &query(Some(me), now, CarryRole::Carrier, &intent))
}

/// A lander on device A that folded every sibling's head at `seen_s` and may wait `max_wait_s`.
fn lander(
    records: &[(Cid, FlowRecord)],
    now: u64,
    seen_s: Option<u64>,
    wait_until: Option<u64>,
    max_wait_s: u64,
) -> CarryDecision {
    let intent = intent();
    let last_seen = move |_: &str| seen_s.map(|s| s * 1000);
    decide(
        records,
        &query(
            Some(A),
            now,
            CarryRole::Lander(LanderBounds {
                freshness_s: Some(90),
                max_skew_s: Some(30),
                last_seen_ms: &last_seen,
                wait_until,
                max_wait_s,
            }),
            &intent,
        ),
    )
}

fn is_run_here(decision: &CarryDecision) -> bool {
    matches!(decision, CarryDecision::RunHere { .. })
}

#[derive(Default)]
struct BatchSpy {
    batches: Vec<Vec<FlowRecord>>,
}

impl FlowStore for BatchSpy {
    fn append(&mut self, _: FlowRecord) -> elohim_epr_rea::Result<Cid> {
        panic!("a carry must use append_batch")
    }

    fn append_batch(&mut self, records: Vec<FlowRecord>) -> elohim_epr_rea::Result<Vec<Cid>> {
        let cids = records
            .iter()
            .map(FlowRecord::cid)
            .collect::<elohim_epr_rea::Result<Vec<_>>>()?;
        self.batches.push(records);
        Ok(cids)
    }

    fn records(&self) -> elohim_epr_rea::Result<Vec<(Cid, FlowRecord)>> {
        Ok(Vec::new())
    }
}

#[test]
fn a_carry_appends_its_commitment_and_event_as_one_reader_visible_batch() {
    let (_, commitment) = event(cid("commitment"), vec!["commitment".into()]);
    let commitment_cid = commitment.cid().unwrap();
    let (_, carry) = carry(None, "commitment", 1_000, 1_600);
    let mut store = BatchSpy::default();

    append_carry_records(&mut store, &[], commitment_cid, commitment, carry).unwrap();

    assert_eq!(store.batches.len(), 1);
    assert_eq!(store.batches[0].len(), 2);
}

#[test]
fn a_grant_cite_is_inert_to_the_carry_and_misses_folds() {
    let mut records = vec![misses(), carry(Some(B), "c-b", 1_000, 1_600)];
    let carry_without_grant = carrier(&records, A, 1_010);
    let misses_without_grant = misses::open_misses(&records, &admits, Some(A));
    let grant_commitment = cid("grant-commitment");
    records.push(event(
        grant_commitment,
        landing_slots(
            "grant",
            &[
                ("grant", grant_commitment.to_string()),
                ("runner", B.to_string()),
                ("project", PROJECT.to_string()),
                ("ref", "self/*".to_string()),
            ],
            Some(B),
        ),
    ));

    assert_eq!(carrier(&records, A, 1_010), carry_without_grant);
    assert_eq!(
        misses::open_misses(&records, &admits, Some(A)),
        misses_without_grant
    );
}

#[test]
fn a_settled_miss_tells_the_lander_to_run_here_with_the_settlement_reason() {
    let intent = intent();
    let records = vec![misses()];
    let last_seen = |_: &str| None;
    let landed = |_: &OpenMiss| Landing::Landed;
    let decision = decide(
        &records,
        &CarryQuery {
            intent: &intent,
            project: PROJECT,
            closure: CLOSURE,
            admits: &admits,
            me: Some(A),
            now_unix_s: 1_010,
            role: CarryRole::Lander(LanderBounds {
                freshness_s: Some(90),
                max_skew_s: Some(30),
                last_seen_ms: &last_seen,
                wait_until: None,
                max_wait_s: 600,
            }),
            landing: &landed,
        },
    );
    assert_eq!(
        decision,
        CarryDecision::RunHere {
            reason: "the miss is settled: its commit is on the fetched origin/dev or origin/main"
                .to_string(),
        }
    );

    let records = vec![misses_with_wait(
        Some(L),
        intent,
        CLOSURE,
        CHANGE,
        Some(1_000),
    )];
    let decision = decide(
        &records,
        &CarryQuery {
            intent: &intent,
            project: PROJECT,
            closure: CLOSURE,
            admits: &admits,
            me: Some(A),
            now_unix_s: 1_010,
            role: CarryRole::Lander(LanderBounds {
                freshness_s: Some(90),
                max_skew_s: Some(30),
                last_seen_ms: &last_seen,
                wait_until: Some(1_000),
                max_wait_s: 600,
            }),
            landing: &unknown_landing,
        },
    );
    assert_eq!(
        decision,
        CarryDecision::RunHere {
            reason: "the miss is settled: its wait-until 1000 has passed".to_string(),
        }
    );
}

#[test]
fn a_settled_miss_tells_a_carrier_nothing_needs_to_run() {
    let intent = intent();
    let records = vec![misses()];
    let landed = |_: &OpenMiss| Landing::Landed;
    let decision = decide(
        &records,
        &CarryQuery {
            intent: &intent,
            project: PROJECT,
            closure: CLOSURE,
            admits: &admits,
            me: Some(A),
            now_unix_s: 1_010,
            role: CarryRole::Carrier,
            landing: &landed,
        },
    );
    assert_eq!(
        decision,
        CarryDecision::Settled {
            by: SettledBy::Landing,
            reason: "the miss is settled: its commit is on the fetched origin/dev or origin/main"
                .to_string(),
        }
    );
    assert_eq!(
        serde_json::to_value(&decision).unwrap(),
        serde_json::json!({
            "decision": "settled",
            "by": "landing",
            "reason": "the miss is settled: its commit is on the fetched origin/dev or origin/main"
        })
    );
}

#[test]
fn unknown_landing_and_a_future_wait_keep_the_carrier_decision_unchanged() {
    let intent = intent();
    let mut records = vec![misses_with_wait(
        Some(L),
        intent,
        CLOSURE,
        CHANGE,
        Some(2_000),
    )];
    assert_eq!(carrier(&records, A, 1_010), CarryDecision::Run);

    records.push(carry(Some(B), "c-b", 1_000, 1_600));
    assert!(matches!(
        carrier(&records, A, 1_010),
        CarryDecision::AlreadyCarried { by, .. } if by == B
    ));
}

#[test]
fn a_replay_written_while_the_claim_holds_never_extends_it() {
    let first = Carry {
        via: Some(B),
        intent: intent(),
        closure: CLOSURE,
        commitment: "c-first",
        at_s: 1_000,
        valid_until: 1_100,
        dseq: 1,
    };
    let replay = Carry {
        commitment: "c-replay",
        at_s: 1_050,
        valid_until: 5_000,
        dseq: 2,
        ..first
    };
    let records = vec![misses(), first.record(), replay.record()];
    let live = live_carries(&records, &admits, Some(A), 1_099);
    assert_eq!(live.len(), 1);
    assert_eq!(live[0].valid_until, 1_100);
    assert_eq!(live[0].commitment, cid("c-first").to_string());
    assert!(
        live_carries(&records, &admits, Some(A), 1_100).is_empty(),
        "the replay must not hold the miss past the first claim's own valid_until"
    );

    // Folding the same event twice is the same claim.
    let doubled = vec![misses(), first.record(), first.record()];
    assert_eq!(live_carries(&doubled, &admits, Some(A), 1_050).len(), 1);

    // A claim written after the first lapsed is a renewal: a new claim with its own bound.
    let renewal = Carry {
        commitment: "c-renewal",
        at_s: 1_100,
        valid_until: 1_300,
        dseq: 3,
        ..first
    };
    let records = vec![misses(), first.record(), replay.record(), renewal.record()];
    let live = live_carries(&records, &admits, Some(A), 1_200);
    assert_eq!(live.len(), 1);
    assert_eq!(live[0].valid_until, 1_300);
}

#[test]
fn a_carry_lapses_exactly_at_its_own_valid_until() {
    let records = vec![misses(), carry(Some(B), "c-b", 1_000, 1_100)];
    assert_eq!(live_carries(&records, &admits, Some(A), 1_099).len(), 1);
    assert!(live_carries(&records, &admits, Some(A), 1_100).is_empty());
    assert!(matches!(
        carrier(&records, A, 1_099),
        CarryDecision::AlreadyCarried { .. }
    ));
    assert_eq!(carrier(&records, A, 1_100), CarryDecision::Run);
    assert!(matches!(
        lander(&records, 1_099, Some(1_090), None, 600),
        CarryDecision::Wait {
            until: 1_100,
            wait_s: 1,
            ..
        }
    ));
    assert!(is_run_here(&lander(
        &records,
        1_100,
        Some(1_090),
        None,
        600
    )));
}

#[test]
fn a_release_from_the_claiming_device_ends_the_landers_wait_immediately() {
    let records = vec![
        misses(),
        carry(Some(B), "c-b", 1_000, 1_600),
        release(Some(B), intent(), "c-b", 1_010, 2),
    ];
    assert!(live_carries(&records, &admits, Some(A), 1_011).is_empty());
    assert_eq!(
        lander(&records, 1_011, Some(1_010), None, 600),
        CarryDecision::RunHere {
            reason: "no admitted device carries this miss".to_string(),
        }
    );

    let forged = vec![
        misses(),
        carry(Some(B), "c-b", 1_000, 1_600),
        release(Some(A), intent(), "c-b", 1_010, 2),
    ];
    assert_eq!(live_carries(&forged, &admits, Some(A), 1_011).len(), 1);
}

#[test]
fn a_second_idle_device_observes_the_incumbent_and_declines() {
    let records = vec![misses(), carry(Some(B), "c-b", 1_000, 1_600)];
    assert_eq!(
        carrier(&records, A, 1_010),
        CarryDecision::AlreadyCarried {
            by: B.to_string(),
            until: 1_600,
            commitment: cid("c-b").to_string(),
        }
    );
}

#[test]
fn simultaneous_claims_may_both_run_then_converge_on_the_lowest_commitment() {
    // Each device claims before the exchange carries the other's claim.
    let own_a = carry(None, "c-a", 1_000, 1_600);
    let own_b = carry(None, "c-b", 1_000, 1_600);
    let store_a = vec![misses(), own_a.clone()];
    let store_b = vec![misses(), own_b.clone()];
    // Before convergence both run: a duplicate execution is possible, and harmless below.
    assert_eq!(carrier(&store_a, A, 1_001), CarryDecision::Run);
    assert_eq!(carrier(&store_b, B, 1_001), CarryDecision::Run);

    // After the exchange each store holds its own claim and the sibling's.
    let store_a = vec![misses(), own_a, carry(Some(B), "c-b", 1_000, 1_600)];
    let store_b = vec![misses(), own_b, carry(Some(A), "c-a", 1_000, 1_600)];
    let a = carrier(&store_a, A, 1_002);
    let b = carrier(&store_b, B, 1_002);
    let a_keeps = cid("c-a").to_bytes() < cid("c-b").to_bytes();
    let (keeper, yielder) = if a_keeps { (&a, &b) } else { (&b, &a) };
    assert_eq!(*keeper, CarryDecision::Run);
    let lower = if a_keeps { cid("c-a") } else { cid("c-b") };
    assert!(
        matches!(yielder, CarryDecision::AlreadyCarried { commitment, .. } if *commitment == lower.to_string()),
        "the other carrier yields to the lowest commitment CID: {yielder:?}"
    );

    // Harmless: whichever run finishes first settles the miss on both devices.
    let mut settled_a = store_a.clone();
    settled_a.push(verdict(Some(B), CLOSURE, true));
    let mut settled_b = store_b.clone();
    settled_b.push(verdict(None, CLOSURE, true));
    assert!(live_carries(&settled_a, &admits, Some(A), 1_003).is_empty());
    assert!(live_carries(&settled_b, &admits, Some(B), 1_003).is_empty());
}

#[test]
fn a_silent_or_unreachable_carrier_means_run_here_and_a_fresh_one_a_wait_that_ends() {
    let records = vec![misses(), carry(Some(B), "c-b", 1_000, 1_600)];
    // No head ever folded from the carrier: it is unreachable from here.
    assert!(is_run_here(&lander(&records, 1_010, None, None, 600)));
    // Its last head is older than freshness_s: silent.
    assert!(is_run_here(&lander(
        &records,
        1_200,
        Some(1_100),
        None,
        600
    )));
    // Fresh: a bounded wait, the earliest of the carry's bound, the lander's own and the deadline.
    let fresh = lander(&records, 1_010, Some(1_000), None, 60);
    assert!(matches!(
        &fresh,
        CarryDecision::Wait { by, until: 1_070, wait_s: 60, commitment, .. }
            if by == B && *commitment == cid("c-b").to_string()
    ));
    // The wire shape the gate runner reads: decision, until, by, reason, and nothing else.
    let wire = serde_json::to_value(&fresh).expect("a decision serializes");
    let keys: Vec<&str> = wire
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(keys.len(), 4, "{wire}");
    assert_eq!(wire["decision"], "wait");
    assert_eq!(wire["until"], 1_070);
    assert_eq!(wire["by"], B);
    assert!(wire["reason"].is_string());
    let run_here = serde_json::to_value(lander(&records, 1_010, None, None, 60)).unwrap();
    assert_eq!(run_here.as_object().unwrap().len(), 2, "{run_here}");
    assert_eq!(run_here["decision"], "run-here");
    assert!(run_here["reason"].is_string());
    assert!(matches!(
        lander(&records, 1_010, Some(1_000), Some(1_040), 600),
        CarryDecision::Wait {
            until: 1_040,
            wait_s: 30,
            ..
        }
    ));
    assert!(matches!(
        lander(&records, 1_010, Some(1_000), None, 6_000),
        CarryDecision::Wait {
            until: 1_600,
            wait_s: 590,
            ..
        }
    ));
    // The wait ends: past the lander's own time, or with no deadline left, it runs here.
    assert!(is_run_here(&lander(
        &records,
        1_040,
        Some(1_000),
        Some(1_040),
        600
    )));
    assert!(is_run_here(&lander(&records, 1_010, Some(1_000), None, 0)));
    // A carrier that never writes a verdict cannot hold the lander past its bound.
    assert!(is_run_here(&lander(
        &records,
        1_600,
        Some(1_590),
        None,
        600
    )));
    // Unknown budgets are doubt.
    let intent = intent();
    let seen = |_: &str| Some(1_000_000);
    let unknown = decide(
        &records,
        &query(
            Some(A),
            1_010,
            CarryRole::Lander(LanderBounds {
                freshness_s: None,
                max_skew_s: Some(30),
                last_seen_ms: &seen,
                wait_until: None,
                max_wait_s: 600,
            }),
            &intent,
        ),
    );
    assert!(is_run_here(&unknown));
}

#[test]
fn clock_skew_or_a_clock_jump_never_extends_the_wait() {
    // A claim far into the future: only the lander's monotonic deadline bounds the wait.
    let records = vec![misses(), carry(Some(B), "c-b", 1_000, 1_000_000)];
    assert!(matches!(
        lander(&records, 1_010, Some(1_005), None, 30),
        CarryDecision::Wait { wait_s: 30, .. }
    ));
    // The wall clock jumps back 500 s: the head folded at 1_005 now reads as the future, which is
    // doubt, so the lander runs here rather than wait longer.
    assert!(is_run_here(&lander(&records, 510, Some(1_005), None, 30)));
    // Even where the head and the claim look sane after the jump, so that the claim's own bound
    // reads ~1e6 s away, the remaining monotonic deadline still caps the wait.
    let jumped = vec![misses(), carry(Some(B), "c-b", 500, 1_000_000)];
    assert!(matches!(
        lander(&jumped, 510, Some(505), None, 20),
        CarryDecision::Wait { wait_s: 20, .. }
    ));
    // A carry written further ahead of this clock than max_skew_s is doubt.
    let ahead = vec![misses(), carry(Some(B), "c-b", 2_000, 3_000)];
    assert!(is_run_here(&lander(&ahead, 1_010, Some(1_005), None, 600)));
    // Within the skew budget it still counts.
    let near = vec![misses(), carry(Some(B), "c-b", 1_030, 3_000)];
    assert!(matches!(
        lander(&near, 1_010, Some(1_005), None, 600),
        CarryDecision::Wait { .. }
    ));
}

#[test]
fn a_green_or_red_verdict_closes_a_carry() {
    for success in [true, false] {
        for via in [None, Some(B)] {
            let records = vec![
                misses(),
                carry(Some(B), "c-b", 1_000, 1_600),
                verdict(via, CLOSURE, success),
            ];
            assert!(
                live_carries(&records, &admits, Some(A), 1_010).is_empty(),
                "a verdict success={success} via={via:?} settles the carry"
            );
            assert_eq!(carrier(&records, A, 1_010), CarryDecision::Run);
        }
    }
    // A verdict for another closure, or from an unadmitted device, does not.
    let records = vec![
        misses(),
        carry(Some(B), "c-b", 1_000, 1_600),
        verdict(Some(B), "ffff", true),
        verdict(Some(C), CLOSURE, true),
    ];
    assert_eq!(live_carries(&records, &admits, Some(A), 1_010).len(), 1);
}

#[test]
fn the_announcers_settlement_of_the_intent_closes_a_carry() {
    let carried = carry(Some(A), "c-a", 1_000, 1_600);
    let announce = misses_on(Some(B), intent(), CLOSURE);
    for kind in ["landed", "withdraw", "dismiss"] {
        let settle = event(intent(), landing_slots(kind, &[], Some(B)));
        let records = vec![announce.clone(), carried.clone(), settle];
        assert!(
            live_carries(&records, &admits, Some(C), 1_010).is_empty(),
            "the announcer's {kind} settles the carry"
        );
    }
    // Superseded: the announcer's crossing intent event names this one as its predecessor.
    let successor = event(
        cid("intent-2"),
        landing_slots("intent", &[("supersedes", intent().to_string())], Some(B)),
    );
    let records = vec![announce.clone(), carried.clone(), successor];
    assert!(live_carries(&records, &admits, Some(C), 1_010).is_empty());
    // Settlement by a device that did not announce the intent does not count.
    let stranger = event(intent(), landing_slots("withdraw", &[], Some(A)));
    let records = vec![announce, carried.clone(), stranger];
    assert_eq!(live_carries(&records, &admits, Some(C), 1_010).len(), 1);

    // An intent this device raised settles by its own fold.
    let atom = FlowRecord::Intent(Intent {
        action: ReaVerb::Produce,
        resource_spec: ResourceSpec {
            quantity: None,
            classified_as: vec![INTENT_TAG.to_string(), CHANGE.to_string()],
        },
        in_scope_of: cid("scope"),
        raised_by: AgentRef("human:test".to_string()),
    });
    let own_intent = atom.cid().expect("an intent always encodes");
    let own_carry = Carry {
        via: Some(B),
        intent: own_intent,
        closure: CLOSURE,
        commitment: "c-b",
        at_s: 1_000,
        valid_until: 1_600,
        dseq: 1,
    }
    .record();
    let withdraw = event(own_intent, landing_slots("withdraw", &[], None));
    let own_misses = misses_on(None, own_intent, CLOSURE);
    let live_before = vec![
        (own_intent, atom.clone()),
        own_misses.clone(),
        own_carry.clone(),
    ];
    assert_eq!(live_carries(&live_before, &admits, Some(A), 1_010).len(), 1);
    let records = vec![(own_intent, atom), own_misses, own_carry, withdraw];
    assert!(live_carries(&records, &admits, Some(A), 1_010).is_empty());
}

#[test]
fn a_carry_for_another_closure_intent_or_from_an_unadmitted_device_is_ignored() {
    let other_closure = Carry {
        via: Some(B),
        intent: intent(),
        closure: "ffff",
        commitment: "c-b",
        at_s: 1_000,
        valid_until: 1_600,
        dseq: 1,
    };
    let other_intent = Carry {
        intent: cid("intent-other"),
        closure: CLOSURE,
        ..other_closure
    };
    let records = vec![
        misses_on(Some(L), intent(), "ffff"),
        misses_for(Some(L), cid("intent-other"), CLOSURE, OTHER_CHANGE),
        other_closure.record(),
        other_intent.record(),
        carry(Some(C), "c-c", 1_000, 1_600),
    ];
    assert_eq!(carrier(&records, A, 1_010), CarryDecision::Run);
    assert!(is_run_here(&lander(
        &records,
        1_010,
        Some(1_005),
        None,
        600
    )));
    // The unadmitted device's carry is not live at all; the other two are live for their own miss.
    let live = live_carries(&records, &admits, Some(A), 1_010);
    assert_eq!(live.len(), 2);
    assert!(live.iter().all(|carry| carry.carrier.as_deref() == Some(B)));

    // A record that names two writers names none, and this device's own record folded back to it
    // is not a second carrier.
    let (_, FlowRecord::Event(mut doubled)) = carry(Some(B), "c-b", 1_000, 1_600) else {
        unreachable!("carry() builds an event")
    };
    doubled.classified_as.push(format!("via:{A}"));
    let doubled = FlowRecord::Event(doubled);
    let records = vec![
        misses(),
        (doubled.cid().expect("encodes"), doubled),
        carry(Some(A), "c-a", 1_000, 1_600),
    ];
    assert!(live_carries(&records, &admits, Some(A), 1_010).is_empty());
}

#[test]
fn a_lapsed_carry_cannot_suppress_execution() {
    let records = vec![misses(), carry(Some(B), "c-b", 1_000, 1_100)];
    assert_eq!(carrier(&records, A, 1_500), CarryDecision::Run);
    assert!(is_run_here(&lander(
        &records,
        1_500,
        Some(1_495),
        None,
        600
    )));
}

#[test]
fn a_lander_never_waits_on_its_own_devices_carry() {
    let records = vec![misses(), carry(None, "c-a", 1_000, 1_600)];
    assert!(is_run_here(&lander(
        &records,
        1_010,
        Some(1_005),
        None,
        600
    )));
    assert_eq!(carrier(&records, A, 1_010), CarryDecision::Run);
}

/// A declined claim (C1 cut, N2) as the decline verb writes it: the claim's own shape, with
/// `valid_until` equal to its own time and `env:declined` and `env:grant` beside it.
fn declined(via: Option<&str>, at_s: u64, with_reason: bool) -> (Cid, FlowRecord) {
    let (_, record) = carry(via, "c-declined", at_s, at_s);
    let FlowRecord::Event(mut event) = record else {
        unreachable!("carry() builds an event");
    };
    let miss = format!("env:miss={}", misses().0);
    for slot in &mut event.classified_as {
        if slot.starts_with("env:miss=") {
            slot.clone_from(&miss);
        }
    }
    event
        .classified_as
        .push(format!("env:grant={}", cid("grant")));
    if with_reason {
        event
            .classified_as
            .push("env:declined=unanswered".to_string());
    }
    let record = FlowRecord::Event(event);
    (record.cid().expect("an event always encodes"), record)
}

#[test]
fn an_older_reader_sees_a_declined_claim_lapsed() {
    // A reader that does not know `env:declined` reads the decline as a claim whose bound is its
    // own time: lapsed at that instant and every instant after, so it never holds the miss.
    let older = vec![misses(), declined(Some(B), 1_000, false)];
    assert!(live_carries(&older, &admits, Some(A), 1_000).is_empty());
    // An older admission reader counts every claim, lapsed or not, so it reads the decline as a
    // carry and refuses an ordinary verdict of the same commit: the fail-closed direction.
    assert!(carried_by(
        &older,
        &admits,
        Some(A),
        Some(B),
        PROJECT,
        CLOSURE,
        COMMIT
    ));
    assert!(live_carries(&older, &admits, Some(A), 5_000).is_empty());
    assert_eq!(carrier(&older, A, 1_000), CarryDecision::Run);

    // This reader never counts it live, even on a clock that runs behind the writer's, and by
    // ruling R1 never counts it as a carry for admission.
    let current = vec![misses(), declined(Some(B), 1_000, true)];
    assert!(live_carries(&current, &admits, Some(A), 999).is_empty());
    assert_eq!(carrier(&current, A, 999), CarryDecision::Run);
    assert!(!carried_by(
        &current,
        &admits,
        Some(A),
        Some(B),
        PROJECT,
        CLOSURE,
        COMMIT
    ));
    let mine = vec![misses(), declined(None, 1_000, true)];
    assert!(!carried_by(
        &mine,
        &admits,
        Some(A),
        None,
        PROJECT,
        CLOSURE,
        COMMIT
    ));

    // Only this device's own declines are listed for the miss it declined.
    let miss = misses().0.to_string();
    let listed = own_declines(&mine, &miss, PROJECT, CLOSURE);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].reason, "unanswered");
    assert_eq!(listed[0].grant, cid("grant").to_string());
    assert_eq!(listed[0].at, 1_000);
    assert!(own_declines(&current, &miss, PROJECT, CLOSURE).is_empty());
}

// C3 review findings 1 and 2: how `carry watch` passes signals on to its watcher, tested on the
// record itself, with a recording stand-in for kill(2).
#[cfg(target_os = "linux")]
mod forwarding {
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    use std::sync::Barrier;

    use super::super::watcher::{forwarded, verb_end, Forwarding, Stop, VerbEnd};

    const TERM: libc::c_int = libc::SIGTERM;
    const INT: libc::c_int = libc::SIGINT;

    fn stop(signal: libc::c_int, answerable: bool) -> Stop {
        Stop { signal, answerable }
    }

    /// Finding 2: TERM and then INT before the watcher's pid is published are both passed on when
    /// it is. The single slot this replaced kept only the second.
    #[test]
    fn two_signals_before_the_watcher_exists_are_both_passed_on() {
        let forwarding = Forwarding::new();
        let sent = RefCell::new(Vec::new());
        let kill = |pid, signal| {
            sent.borrow_mut().push((pid, signal));
            true
        };
        forwarding.on_signal(TERM, kill);
        forwarding.on_signal(INT, kill);
        assert!(sent.borrow().is_empty(), "no pid to send to yet");
        forwarding.publish(42, kill);
        assert_eq!(
            *sent.borrow(),
            [(42, INT), (42, TERM)],
            "each recorded signal once, in signal-number order"
        );
        forwarding.on_signal(TERM, kill);
        assert_eq!(sent.borrow().last(), Some(&(42, TERM)), "then at once");
        assert_eq!(sent.borrow().len(), 3, "a drained record is not sent again");
        assert_eq!(
            forwarding.stops(),
            [stop(TERM, true), stop(INT, true)],
            "kept in the order they first arrived"
        );
    }

    /// Finding 1: once retired (the verb retires before it reaps), a signal reaches no pid.
    #[test]
    fn no_signal_is_passed_on_after_the_watcher_is_retired() {
        let forwarding = Forwarding::new();
        let sent = RefCell::new(Vec::new());
        let kill = |pid, signal| {
            sent.borrow_mut().push((pid, signal));
            true
        };
        forwarding.publish(42, kill);
        forwarding.retire();
        for signal in [TERM, INT, libc::SIGHUP] {
            forwarding.on_signal(signal, kill);
        }
        assert!(sent.borrow().is_empty(), "{:?}", sent.borrow());
    }

    /// Releases the handler held inside its kill(2) when dropped, so every way out of the test,
    /// a failed assertion too, lets the scoped threads finish and the scope join.
    struct Release<'a>(&'a Barrier);

    impl Drop for Release<'_> {
        fn drop(&mut self) {
            self.0.wait();
        }
    }

    /// Finding 1, the race: a handler that read the pid before it was retired finishes its kill(2)
    /// before `retire` returns, so the reap that follows can never precede it. The test waits,
    /// bounded, until the retiring thread has stored the retired value, so it cannot pass without
    /// `retire` having run up to its wait.
    #[test]
    fn retire_waits_for_a_handler_already_passing_a_signal_on() {
        let forwarding = Forwarding::new();
        forwarding.publish(42, |_, _| true);
        let entered = Barrier::new(2);
        let release = Barrier::new(2);
        let retired = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                forwarding.on_signal(TERM, |_, _| {
                    entered.wait();
                    release.wait();
                    true
                });
            });
            entered.wait();
            let held = Release(&release);
            let retiring = scope.spawn(|| {
                forwarding.retire();
                retired.store(true, SeqCst);
            });
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
            while !forwarding.retired() {
                assert!(std::time::Instant::now() < deadline, "retire never ran");
                std::thread::yield_now();
            }
            assert!(!retired.load(SeqCst), "retired while a kill was in flight");
            drop(held);
            retiring.join().unwrap();
        });
        assert!(retired.load(SeqCst));
    }

    /// Recheck of finding 2: a stop that reaches the verb after retirement is still kept, and the
    /// verb ends by it, not by the watcher's exit 0.
    #[test]
    fn a_stop_pending_at_retirement_ends_the_verb_by_that_signal() {
        let forwarding = Forwarding::new();
        let sent = RefCell::new(Vec::new());
        let kill = |pid, signal| {
            sent.borrow_mut().push((pid, signal));
            true
        };
        forwarding.publish(42, kill);
        forwarding.retire();
        forwarding.on_signal(TERM, kill);
        assert!(sent.borrow().is_empty());
        let stops = forwarding.stops();
        assert_eq!(stops, [stop(TERM, false)]);
        assert_eq!(verb_end(Some(0), None, &stops), VerbEnd::Signal(TERM));
    }

    /// Second recheck: TERM reaches the live watcher, which answers it with 143; INT then reaches
    /// only its zombie. The 143 answers TERM alone, so the verb ends by INT (at a6ec2572 it
    /// returned 143 and INT was swallowed).
    #[test]
    fn a_second_stop_that_reached_only_a_zombie_ends_the_verb() {
        let forwarding = Forwarding::new();
        forwarding.publish(42, |_, _| true);
        forwarding.on_signal(TERM, |_, _| true);
        forwarding.on_signal(INT, |_, _| false);
        let stops = forwarding.stops();
        assert_eq!(stops, [stop(TERM, true), stop(INT, false)]);
        assert_eq!(verb_end(Some(143), None, &stops), VerbEnd::Signal(INT));
    }

    /// Second recheck: among unanswered stops the verb ends by the first to arrive, not the
    /// lowest-numbered; a repeat keeps its first place.
    #[test]
    fn the_first_unanswered_stop_to_arrive_ends_the_verb() {
        let forwarding = Forwarding::new();
        forwarding.publish(42, |_, _| true);
        forwarding.on_signal(TERM, |_, _| true);
        forwarding.on_signal(INT, |_, _| true);
        forwarding.on_signal(TERM, |_, _| true);
        let stops = forwarding.stops();
        assert_eq!(stops, [stop(TERM, true), stop(INT, true)]);
        assert_eq!(verb_end(Some(0), None, &stops), VerbEnd::Signal(TERM));
    }

    /// Each stop is answered alone: passed on while the watcher was alive and named by the
    /// watcher's end (died by it, or exited 128 + its number). The watcher's end passes through
    /// only when every stop is answered or none arrived.
    #[test]
    fn the_verb_ends_as_the_watcher_did_only_when_every_stop_is_answered() {
        assert_eq!(verb_end(Some(0), None, &[]), VerbEnd::Code(0));
        assert_eq!(verb_end(Some(4), None, &[]), VerbEnd::Code(4));
        assert_eq!(verb_end(None, Some(TERM), &[]), VerbEnd::Signal(TERM));
        let live_term = [stop(TERM, true)];
        assert_eq!(
            verb_end(None, Some(TERM), &live_term),
            VerbEnd::Signal(TERM)
        );
        assert_eq!(verb_end(Some(143), None, &live_term), VerbEnd::Code(143));
        assert_eq!(verb_end(Some(1), None, &live_term), VerbEnd::Signal(TERM));
        assert_eq!(
            verb_end(None, Some(libc::SIGKILL), &live_term),
            VerbEnd::Signal(TERM)
        );
        assert_eq!(
            verb_end(Some(143), None, &[stop(TERM, false)]),
            VerbEnd::Signal(TERM),
            "a 143 from a watcher the stop never reached alive answers nothing"
        );
        assert_eq!(
            verb_end(Some(130), None, &[stop(INT, true), stop(TERM, true)]),
            VerbEnd::Signal(TERM),
            "130 answers INT only"
        );
        assert_eq!(
            verb_end(Some(0), None, &[stop(INT, true), stop(TERM, true)]),
            VerbEnd::Signal(INT)
        );
    }

    /// The forwarded set follows what ark can declare as a stop: every catchable signal whose
    /// default action ends a process, less the verb's own faults and SIGPIPE.
    #[test]
    fn every_catchable_ending_signal_is_forwarded_and_the_rest_are_not() {
        for signal in [
            libc::SIGHUP,
            libc::SIGINT,
            libc::SIGQUIT,
            libc::SIGABRT,
            libc::SIGUSR1,
            libc::SIGUSR2,
            libc::SIGALRM,
            libc::SIGTERM,
            libc::SIGSTKFLT,
            libc::SIGXCPU,
            libc::SIGXFSZ,
            libc::SIGVTALRM,
            libc::SIGPROF,
            libc::SIGIO,
            libc::SIGPWR,
            libc::SIGRTMIN(),
            libc::SIGRTMAX(),
        ] {
            assert!(forwarded(signal), "{signal} is forwarded");
        }
        for signal in [
            0,
            libc::SIGKILL,
            libc::SIGSTOP,
            libc::SIGSEGV,
            libc::SIGBUS,
            libc::SIGILL,
            libc::SIGFPE,
            libc::SIGTRAP,
            libc::SIGSYS,
            libc::SIGPIPE,
            libc::SIGCHLD,
            libc::SIGCONT,
            libc::SIGURG,
            libc::SIGWINCH,
            libc::SIGTSTP,
            libc::SIGTTIN,
            libc::SIGTTOU,
            32,
            33,
            libc::SIGRTMAX() + 1,
        ] {
            assert!(!forwarded(signal), "{signal} is not forwarded");
        }
    }
}
