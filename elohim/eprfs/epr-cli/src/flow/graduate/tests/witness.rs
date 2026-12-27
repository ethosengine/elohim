//! The witness's half (the contract's §5): what they judge again, what they compare, and what they
//! sign. Then the passing case, as bytes that the coordinator's and the projector's tests read.

use std::collections::BTreeSet;

use base64::Engine;
use elohim_epr::AgentKeypair;
use elohim_epr::Reach;
use serde::Deserialize;
use serde_json::{json, Value};

use super::super::evidence::{Actor, Contest, Sought};
use super::super::frame::{encode, Decision};
use super::super::mint::{not_activated, Graduation};
use super::super::propose::Proposal;
use super::super::refusal::{Code, Halt, Short};
use super::super::request::{decision_from_args, AgentKey};
use super::super::witness::{witness, HeldBundle, Statement, WitnessKey};
use super::super::{as_json, as_text, exit_code, run_mint, run_witness};
use super::world::{
    action, agent, brit, brit_hex, holochain, keypair, output, rostered, World, NOON, WITNESS_READS,
};

/// The agent key called `name`, able to sign.
pub(super) struct Pen {
    agent: AgentKey,
    keypair: AgentKeypair,
}

pub(super) fn pen(name: &str) -> Pen {
    Pen {
        agent: agent(name),
        keypair: keypair(name),
    }
}

impl WitnessKey for Pen {
    fn agent(&self) -> &AgentKey {
        &self.agent
    }

    fn sign(&self, bytes: &[u8]) -> Result<[u8; 64], String> {
        let signature = elohim_epr::proof::sign(&self.keypair, bytes);
        signature.try_into().map_err(|_| "not 64 bytes".to_string())
    }
}

impl World {
    /// This world as a witness reads it, with `proposal` handed over by the actor.
    fn handed(mut self, proposal: &Proposal) -> Self {
        let decision = (
            proposal.decision_cid.clone(),
            proposal.decision_bytes.clone(),
        );
        self.decisions.extend([decision]);
        let bundle = HeldBundle {
            bytes: proposal.bundle_bytes.clone(),
            sources: ["store-a", "store-b"].map(str::to_string).into(),
        };
        self.bundles.insert(proposal.bundle_cid.clone(), bundle);
        // Whoever runs the witness is not the actor, and is no steward.
        let own = Actor {
            agent: agent("eli"),
            steward: Some(action("eli")),
        };
        let author = std::mem::replace(&mut self.actor, own);
        self.claims.insert(author.agent.clone(), author);
        self
    }

    fn signs(&self, name: &str, proposal: &Proposal) -> Result<Statement, Halt> {
        witness(&proposal.decision_cid, self, self, &pen(name), NOON + 60)
    }
}

/// The first code with which `name` refuses `proposal`, reading `world`.
fn refused(world: World, name: &str, proposal: &Proposal) -> (Code, String) {
    refusal(world.handed(proposal).signs(name, proposal))
}

fn refusal<T: std::fmt::Debug>(answer: Result<T, Halt>) -> (Code, String) {
    match answer {
        Err(Halt::Refused(refused)) => (refused.first.code, refused.first.at.to_string()),
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn unmeasured<T: std::fmt::Debug>(answer: Result<T, Halt>) -> Short {
    match answer {
        Err(Halt::Unmeasured(short)) => short,
        other => panic!("expected unmeasured, got {other:?}"),
    }
}

#[test]
fn a_witness_who_finds_the_same_evidence_signs_the_decisions_bytes() {
    let proposal = World::passing().proposal();
    let mut world = World::passing();
    // Their sources have gone on since the actor read them, with nothing about this result.
    for head in &mut world.evidence.heads {
        head.head = format!("{}@9", head.source);
    }
    let world = world.handed(&proposal);
    for name in ["eli", "fay"] {
        let statement = world.signs(name, &proposal).expect("nothing refuses");
        assert_eq!(statement.decision, proposal.decision_cid);
        assert_eq!(statement.signer, agent(name));
        let signature = &statement.signature;
        assert!(agent(name).signed(&proposal.decision_bytes, signature));
        assert!(!agent(name).signed(&proposal.bundle_bytes, signature));
        assert!(!agent("gus").signed(&proposal.decision_bytes, signature));
        let answer = Ok(statement);
        assert_eq!(
            (exit_code(&answer), as_json(&answer)["answer"].clone()),
            (0, json!("witnessed"))
        );
        assert!(as_text(&answer).contains("it confers nothing"));
    }
}

/// One variant for each changed author, reach, deadline and bundle: none is what was signed.
#[test]
fn a_decision_with_one_public_choice_changed_is_not_the_one_a_witness_signed() {
    let (proposal, statements) = signed_by(&["eli"]);
    let signature = &statements[0].signature;
    let decision = || Decision::decode(&proposal.decision_bytes).expect("a decision");
    let (cid, bytes) = encode(&decision()).expect("it encodes");
    assert_eq!(cid, proposal.decision_cid);
    assert!(agent("eli").signed(&bytes, signature));
    type Change = (&'static str, fn(&mut Decision));
    let changes: [Change; 4] = [
        ("author", |decision| decision.author_agent = agent("eli")),
        ("reach", |decision| decision.target_reach = Reach::Public),
        ("deadline", |decision| decision.mint_by += 1),
        ("bundle", |decision| decision.bundle_cid = output("bundle")),
    ];
    for (what, change) in changes {
        let mut changed = decision();
        change(&mut changed);
        let (cid, bytes) = encode(&changed).expect("it encodes");
        assert_ne!(cid, proposal.decision_cid, "{what}");
        assert!(!agent("eli").signed(&bytes, signature), "{what}");
    }
}

#[test]
fn a_witness_judges_every_row_again_with_their_own_reading() {
    let proposal = World::passing().proposal();
    type Change = fn(&mut World);
    let changes: [(Code, Change); 14] = [
        (Code::ResultUnnamed, |world| world.result = Sought::Absent),
        (Code::NoDeclaration, |world| {
            world.declaration_mut().authorized = false
        }),
        (Code::PolicyInvalid, |world| {
            world.graduation_mut().authorized = false
        }),
        (Code::NoWiderReach, |world| {
            world.live.push(Reach::Community)
        }),
        (Code::NotASteward, |world| world.stewards.clear()),
        (Code::BuilderConflict, |world| {
            world.result_mut().builder_label = agent("ben").to_string();
        }),
        (Code::BuilderUnresolved, |world| {
            world.keys.remove(&holochain("ana"));
            world.roots.remove(&action("ana"));
        }),
        (Code::ClosureUncertified, |world| {
            world
                .roots
                .get_mut(&action("ben"))
                .expect("ben")
                .certificate = None;
        }),
        (Code::BuilderIsActor, |world| {
            world.grant("deputy", holochain("dov"), "ana", true);
        }),
        (Code::InheritedDebt, |world| {
            world.check("a pin", super::super::evidence::CheckState::Claimed);
        }),
        (Code::OutputDiverges, |world| {
            world.records("gus", "another", eprfs_core::DerivationBasis::Computed);
        }),
        (Code::Contested, |world| {
            world.evidence.contests.push(contest(true));
        }),
        (Code::TooFewPrincipals, |world| {
            world.memberships.remove(&action("cleo"));
        }),
        (Code::WitnessPolicyWeak, |world| {
            world.witness_mut().seats.push(vec![agent("ben")]);
        }),
    ];
    for (code, change) in changes {
        let mut world = World::passing();
        change(&mut world);
        assert_eq!(refused(world, "eli", &proposal).0, code);
    }
}

fn contest(standing: bool) -> Contest {
    Contest {
        signed: b"a signed contest".to_vec(),
        standing,
        reason: "it did not reproduce".to_string(),
    }
}

#[test]
fn row_15_evidence_the_bundle_lacks_is_refused_although_the_count_stays_the_same() {
    let proposal = World::passing().proposal();
    let mut world = World::passing();
    world.tie(brit("ben-laptop"), rostered("ben"));
    world.reproduces("ben-laptop");
    assert_eq!(
        world.proposal().bundle.observed_k,
        proposal.bundle.observed_k
    );
    let (code, at) = refused(world, "eli", &proposal);
    assert_eq!(code, Code::EvidenceOmitted);
    assert!(at.contains("1 of its records"), "{at}");

    // A contest that no longer stands bears on it too.
    let mut world = World::passing();
    world.evidence.contests.push(contest(false));
    let (code, at) = refused(world, "eli", &proposal);
    assert_eq!(code, Code::EvidenceOmitted);
    assert!(at.contains("1 of its contests"), "{at}");
}

#[test]
fn a_bundle_or_a_decision_that_the_witness_does_not_arrive_at_is_not_signed() {
    // The bundle holds a contest that the witness's whole reading does not.
    let mut actor = World::passing();
    actor.evidence.contests.push(contest(false));
    let (code, at) = refused(World::passing(), "eli", &actor.proposal());
    assert_eq!(code, Code::DecisionMismatch);
    assert!(at.contains("did not find"), "{at}");

    // The bundle is right and the decision says something else.
    type Change = (&'static str, fn(&mut Decision));
    let changes: [Change; 3] = [
        ("required_k", |decision| decision.required_k = 1),
        ("mint_by", |decision| decision.mint_by += 60),
        ("space_action", |decision| {
            decision.space_action = action("another")
        }),
    ];
    for (field, change) in changes {
        let mut proposal = World::passing().proposal();
        change(&mut proposal.decision);
        let (cid, bytes) = encode(&proposal.decision).expect("encodes");
        (proposal.decision_cid, proposal.decision_bytes) = (cid, bytes);
        let (code, at) = refused(World::passing(), "eli", &proposal);
        assert_eq!(code, Code::DecisionMismatch, "{field}");
        assert!(at.ends_with(field), "{at}");
    }
}

#[test]
fn row_20_the_reading_is_not_ahead_of_the_witnesss_clock_and_the_time_has_not_run_out() {
    let proposal = World::passing().proposal();
    let mint_by = proposal.decision.mint_by;
    let world = World::passing().handed(&proposal);
    let at = |now| witness(&proposal.decision_cid, &world, &world, &pen("eli"), now);
    for now in [NOON - 120, mint_by] {
        assert!(at(now).is_ok(), "{now}");
    }
    for now in [NOON - 121, mint_by + 1] {
        assert_eq!(refusal(at(now)).0, Code::DecisionStale, "{now}");
    }
}

#[test]
fn row_17_who_signs_has_a_seat_and_no_seat_is_on_the_actors_or_the_builders_side() {
    let proposal = World::passing().proposal();
    let (code, at) = refused(World::passing(), "ben", &proposal);
    assert_eq!(code, Code::WitnessIneligible);
    assert!(at.contains("holds no seat"), "{at}");

    // Dov holds a seat and is the author.
    let seated = |name: &'static str| {
        let mut world = World::passing();
        world.witness_mut().seats[2] = vec![agent(name)];
        world
    };
    let proposal = seated("dov").proposal();
    let (code, at) = refused(seated("dov"), "dov", &proposal);
    assert_eq!(code, Code::WitnessIneligible);
    assert!(at.contains("own author"), "{at}");

    // Another seat is the actor's, or on the builder's side. Eli's own seat does not help.
    let represented = || {
        let mut world = World::passing();
        world.grant("for-ana", holochain("gus"), "ana", true);
        world
    };
    let worlds: [&dyn Fn() -> World; 3] = [&|| seated("dov"), &|| seated("ana"), &represented];
    for world in worlds {
        let proposal = world().proposal();
        let (code, at) = refused(world(), "eli", &proposal);
        assert_eq!(code, Code::WitnessIneligible);
        assert!(at.starts_with("seat 3 "), "{at}");
    }
}

#[test]
fn the_bundle_is_held_by_two_of_the_spaces_sources_before_anyone_signs() {
    let proposal = World::passing().proposal();
    for sources in [&["store-a"][..], &["store-a", "elsewhere"], &[]] {
        let mut world = World::passing().handed(&proposal);
        let held = world.bundles.get_mut(&proposal.bundle_cid).expect("held");
        held.sources = sources.iter().map(|one| one.to_string()).collect();
        let short = unmeasured(world.signs("eli", &proposal));
        assert_eq!(short.source, "the bundle".into());
    }
}

#[test]
fn what_is_handed_over_is_what_its_address_says_and_decodes() {
    let proposal = World::passing().proposal();
    // Both are well formed, and neither is what lives at the address.
    let mut bundle = proposal.bundle.clone();
    bundle.observed_k += 1;
    let mut world = World::passing().handed(&proposal);
    let held = world.bundles.get_mut(&proposal.bundle_cid).expect("held");
    held.bytes = encode(&bundle).expect("encodes").1;
    let short = unmeasured(world.signs("eli", &proposal));
    assert_eq!(short.source, "the bundle".into());

    let mut decision = proposal.decision.clone();
    decision.read_at -= 1;
    let other = encode(&decision).expect("encodes").1;
    let mut world = World::passing().handed(&proposal);
    world.decisions.insert(proposal.decision_cid.clone(), other);
    let short = unmeasured(world.signs("eli", &proposal));
    assert_eq!(short.source, "the decision".into());

    // A decision with a field that epoch 1 does not know.
    let mut fields = serde_json::to_value(&proposal.decision).expect("an object");
    fields["note"] = json!("trust me");
    let (cid, bytes) = encode(&fields).expect("encodes");
    let mut world = World::passing().handed(&proposal);
    world.decisions.insert(cid.clone(), bytes);
    let short = unmeasured(witness(&cid, &world, &world, &pen("eli"), NOON));
    assert_eq!(short.source, "the decision".into());
    assert!(short.why.to_string().contains("note"), "{short:?}");
}

#[test]
fn a_witness_who_read_less_than_the_actor_signs_nothing() {
    let proposal = World::passing().proposal();
    let mut world = World::passing();
    world.evidence.heads[1].head = "store-b@6".to_string();
    let short = unmeasured(world.handed(&proposal).signs("eli", &proposal));
    assert_eq!(short.source, "store-b".into());

    for read in WITNESS_READS.iter().chain(&["evidence", "roots of a key"]) {
        let mut world = World::passing().handed(&proposal);
        world.cut.insert(read);
        let short = unmeasured(world.signs("eli", &proposal));
        assert_eq!(short.source, (*read).into());
    }
}

#[test]
fn a_signature_that_does_not_verify_is_handed_to_nobody() {
    let proposal = World::passing().proposal();
    let world = World::passing().handed(&proposal);
    let forged = Pen {
        agent: agent("eli"),
        keypair: keypair("fay"),
    };
    let answer = witness(&proposal.decision_cid, &world, &world, &forged, NOON);
    assert!(matches!(answer, Err(Halt::Fault(_))), "{answer:?}");
}

#[test]
fn the_commands_read_one_address_and_say_what_is_missing() {
    let args = |args: &[&str]| args.iter().map(|one| one.to_string()).collect::<Vec<_>>();
    let cid = World::passing().proposal().decision_cid.to_string();
    let given = args(&["--decision", &cid]);

    let answer = run_witness(&given);
    assert_eq!(exit_code(&answer), 4);
    let answer = run_mint(&given);
    assert_eq!(exit_code(&answer), 3);
    assert_eq!(as_json(&answer)["first"]["code"], "not-activated");
    let text = as_text(&answer);
    assert!(
        text.contains("part 1c") && text.contains("part 1b"),
        "{text}"
    );
    assert_eq!(not_activated().code, Code::NotActivated);

    for wrong in [
        &["--decision"][..],
        &["--decision", "nonsense"],
        &["--decision", &cid, "--decision", &cid],
        &["--decision", &cid, "--reach", "commons"],
        &["--bundle", &cid],
        &[],
    ] {
        let refused = decision_from_args(&args(wrong)).expect_err("not one address");
        assert_eq!(refused.code, Code::MalformedInput, "{wrong:?}");
    }
}

/// The passing case's proposal and the signatures of `names`, in the order they were given.
fn signed_by(names: &[&str]) -> (Proposal, Vec<Statement>) {
    let proposal = World::passing().proposal();
    let world = World::passing().handed(&proposal);
    let sign = |name: &&str| world.signs(name, &proposal).expect("nothing refuses");
    let statements = names.iter().map(sign).collect();
    (proposal, statements)
}

#[test]
fn signatures_are_handed_on_sorted_by_signer_and_each_once() {
    let (proposal, statements) = signed_by(&["fay", "eli", "gus", "fay"]);
    let made = Graduation::new(&proposal.decision_bytes, &statements);
    let signers: Vec<&String> = made.signatures.iter().map(|one| &one.signer).collect();
    assert!(signers.is_sorted_by(|one, next| one < next), "{signers:?}");
    let named: BTreeSet<&str> = signers.iter().map(|one| one.as_str()).collect();
    let expected = ["eli", "fay", "gus"].map(agent);
    assert_eq!(named, expected.iter().map(AgentKey::as_str).collect());

    let base64 = base64::engine::general_purpose::STANDARD;
    let decision = base64.decode(&made.decision).expect("base64");
    assert_eq!(decision, proposal.decision_bytes);
}

/// Dov proposes at 12:00; Eli and Fay sign. The other two entries of the same decision are what
/// the coordinator's and the projector's tests need to show that one revocation ends them all.
#[test]
fn the_passing_case_is_the_bytes_the_other_two_sides_read() {
    let file = include_str!("../../../../tests/fixtures/graduation-passing-case.json");
    let held: Value = serde_json::from_str(file).expect("the fixture is JSON");
    let handed = |names: &[&str]| {
        let (proposal, statements) = signed_by(names);
        json!(Graduation::new(&proposal.decision_bytes, &statements))
    };
    let world = World::passing();
    let Sought::Found(policy) = &world.witness else {
        panic!("the fixture has a witness policy");
    };
    let proposal = world.proposal();
    let made = json!({
        "input": handed(&["eli", "fay"]),
        "again": handed(&["gus", "eli"]),
        "author": agent("dov"),
        "decisionCid": proposal.decision_cid,
        "outputCid": output("output"),
        "resultAction": action("result"),
        "readAt": NOON,
        "policy": {
            "space": policy.space,
            "seats": policy.seats,
            "quorum": policy.quorum,
            "maxAgeSecs": policy.max_age_secs,
        },
    });
    assert_eq!(made, held["signed"], "{made:#}");
}

/// What is published has the contract's sixteen fields and no other, and names nobody who
/// reproduced the result, not in the entries and not in the bytes they carry.
#[test]
fn nothing_public_names_who_reproduced_the_result() {
    let file = include_str!("../../../../tests/fixtures/graduation-passing-case.json");
    let held: Value = serde_json::from_str(file).expect("the fixture is JSON");
    let mut public = Vec::new();
    for name in ["graduation", "again"] {
        let entry = &held["minted"][name];
        let metadata = entry["metadataJson"].as_str().expect("a text");
        let metadata: Value = serde_json::from_str(metadata).expect("JSON");
        let decision = &metadata["evidence_json"]["summary_metric"]["decision"];
        let base64 = base64::engine::general_purpose::STANDARD;
        let decision = base64.decode(decision.as_str().expect("a text"));
        let decision = decision.expect("base64");
        let read = elohim_epr::cbor::decode_strict(&decision).expect("canonical");
        let read = Value::deserialize(read).expect("a map with texts and numbers");
        let fields: BTreeSet<&str> = read
            .as_object()
            .expect("a map")
            .keys()
            .map(String::as_str)
            .collect();
        let expected = [
            "epoch",
            "author_agent",
            "method_cid",
            "input_form",
            "input_cid",
            "output_cid",
            "bundle_cid",
            "result_action",
            "declaration_action",
            "graduation_policy_action",
            "witness_policy_action",
            "space_action",
            "target_reach",
            "required_k",
            "read_at",
            "mint_by",
        ];
        assert_eq!(fields, BTreeSet::from(expected));
        public.push(String::from_utf8_lossy(&decision).into_owned());
    }
    public.push(held["minted"].to_string());
    for text in public {
        for name in ["ben", "cleo"] {
            assert!(!text.contains(agent(name).as_str()), "{name}");
            assert!(!text.contains(action(name).as_str()), "{name}");
            assert!(!text.contains(&brit_hex(name)), "{name}");
        }
    }
}
