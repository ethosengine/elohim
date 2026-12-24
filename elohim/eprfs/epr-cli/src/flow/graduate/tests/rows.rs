//! §4, rows 1 to 14 and 16, and `unmeasured`.

use elohim_epr::Reach;
use eprfs_core::{BlobCid, DerivationBasis, EprRef, KeyInput};
use serde_json::json;

use super::super::evidence::{CheckState, ClosureObject, Contest, KeyTies, Sought};
use super::super::frame::{InputForm, MAX_BUNDLE_BYTES};
use super::super::propose::Moment;
use super::super::refusal::{Code, Halt};
use super::super::request::{AgentKey, Request, FIELDS};
use super::super::{propose_and_keep, NoReader, NoStore};
use super::people::collective;
use super::world::{
    action, adopted, agent, bound, brit_hex, holochain, output, signed, ties, World, CHANNEL, NOON,
    READS,
};
use crate::derivation_note::DERIVATION_EPOCH;

/// The passing request, as the caller's fields.
fn fields(request: &Request) -> Vec<(&'static str, String)> {
    let [result_action, method, input_form, input, made, target_reach] = FIELDS;
    vec![
        (result_action, request.result_action.to_string()),
        (method, request.derivation.method.to_string()),
        (input_form, "raw".to_string()),
        (input, request.derivation.input.cid().to_string()),
        (made, request.output.to_string()),
        (target_reach, "community".to_string()),
    ]
}

fn parsed(fields: &[(&'static str, String)]) -> Result<Request, (Code, String)> {
    Request::from_fields(fields.iter().map(|(name, value)| (*name, value.as_str())))
        .map_err(|refusal| (refusal.code, refusal.at.to_string()))
}

#[test]
fn row_01_a_field_the_caller_may_not_supply_is_refused_and_not_ignored() {
    let request = World::passing().request;
    let whole = fields(&request);
    assert_eq!(parsed(&whole), Ok(request));

    let mut with_space = whole.clone();
    with_space.push(("space", action("space").to_string()));
    let (code, at) = parsed(&with_space).expect_err("`space` is the declaration's to name");
    assert_eq!(code, Code::MalformedInput);
    assert!(at.contains("space"), "{at}");

    let mut twice = whole.clone();
    twice.push(whole[0].clone());
    assert_eq!(
        parsed(&twice).expect_err("given twice").0,
        Code::MalformedInput
    );
    for index in 0..whole.len() {
        let mut missing = whole.clone();
        let (name, _) = missing.remove(index);
        let (code, at) = parsed(&missing).expect_err(name);
        assert_eq!(code, Code::MalformedInput);
        assert!(at.contains(name), "{at}");

        let mut unread = whole.clone();
        unread[index].1 = "nothing of the kind".to_string();
        assert_eq!(parsed(&unread).expect_err(name).0, Code::MalformedInput);
    }
}

#[test]
fn row_01_a_hash_has_one_spelling() {
    // A key of this repository's own network fixtures, and the same key with another location.
    let real = "uhCAkTlfAatal8yJHFgPfUTtAVZD68x8ORRHweLHuumG1QQ8RAwd3";
    assert!(AgentKey::parse(real).is_some());
    for other in ["RAwd2", "AAAAA"] {
        let changed = format!("{}{other}", &real[..real.len() - 5]);
        assert_eq!(AgentKey::parse(&changed), None);
    }

    let mut altered = fields(&World::passing().request);
    altered[0].1.replace_range(48.., "AAAAA");
    assert_eq!(
        parsed(&altered).expect_err("another location").0,
        Code::MalformedInput
    );
}

#[test]
fn row_01_the_command_line_is_read_by_the_same_rule() {
    let request = World::passing().request;
    let mut args: Vec<String> = fields(&request)
        .into_iter()
        .flat_map(|(name, value)| [format!("--{name}"), value])
        .collect();
    assert_eq!(Request::from_args(&args), Ok(request));
    args.push("--space".to_string());
    let refusal = Request::from_args(&args).expect_err("a flag without a value");
    assert_eq!(refusal.code, Code::MalformedInput);
}

#[test]
fn row_02_a_result_that_does_not_contain_the_output_does_not_name_it() {
    // Release 2's action, offered for release 1's output.
    let mut world = World::passing();
    world.result_mut().artifacts[0].output = output("release 2");
    assert_eq!(world.refused().0, Code::ResultUnnamed);

    // The input's form is part of the derivation.
    let mut world = World::passing();
    let projected = serde_json::from_value(json!({
        "form": "projected",
        "cid": world.request.derivation.input.cid(),
    }));
    world.request.derivation.input = projected.expect("a projected root");
    assert!(matches!(
        world.request.derivation.input,
        KeyInput::Projected(_)
    ));
    assert_eq!(world.refused().0, Code::ResultUnnamed);

    for result in [
        Sought::Absent,
        Sought::Unauthentic("its signature does not hold".to_string()),
    ] {
        let mut world = World::passing();
        world.result = result;
        assert_eq!(world.refused().0, Code::ResultUnnamed);
    }
}

#[test]
fn row_03_a_result_that_names_no_declaration_cannot_graduate() {
    // Signed before either field existed: the missing declaration answers before the artifact.
    let mut world = World::passing();
    world.result_mut().declaration = None;
    world.result_mut().artifacts[0].derivation = None;
    assert_eq!(world.refused().0, Code::NoDeclaration);

    let mut world = World::passing();
    world.declaration = Sought::Absent;
    assert_eq!(world.refused().0, Code::NoDeclaration);

    let mut world = World::passing();
    world.declaration_mut().authorized = false;
    assert_eq!(world.refused().0, Code::NoDeclaration);

    let mut world = World::passing();
    world.request.target_reach = Reach::Public;
    assert_eq!(world.refused().0, Code::NoDeclaration);

    let mut world = World::passing();
    world.result_mut().artifact_class = "another-class".to_string();
    assert_eq!(world.refused().0, Code::NoDeclaration);
}

#[test]
fn row_04_a_policy_that_is_not_the_spaces_own_or_can_never_be_met_is_invalid() {
    type Change = (&'static str, fn(&mut World));
    let changes: [Change; 9] = [
        ("a real witness policy of another space", |world| {
            world.witness_mut().space = action("another-space");
        }),
        ("a witness policy nobody of the space signed", |world| {
            world.witness_mut().authorized = false;
        }),
        ("an absent graduation policy", |world| {
            world.graduation = Sought::Absent;
        }),
        ("a graduation policy of another space", |world| {
            world.graduation_mut().space = action("another-space");
        }),
        ("one source under two entries", |world| {
            world.graduation_mut().sources = vec!["store-a".to_string(); 2];
        }),
        ("no reproduction asked", |world| {
            world.graduation_mut().required_k = 0;
        }),
        ("more seats asked than exist", |world| {
            world.witness_mut().quorum = 4;
        }),
        ("a quorum above 64", |world| {
            let policy = world.witness_mut();
            policy.seats = (0..100)
                .map(|n| vec![agent(&format!("seat-{n}"))])
                .collect();
            policy.quorum = 65;
        }),
        ("an age limit without an end", |world| {
            world.witness_mut().max_age_secs = u64::MAX;
        }),
    ];
    for (what, change) in changes {
        let mut world = World::passing();
        change(&mut world);
        assert_eq!(world.refused().0, Code::PolicyInvalid, "{what}");
    }
}

#[test]
fn row_05_a_reach_that_is_narrow_or_already_given_is_not_wider() {
    // From `private`, each of these would be wider, and none is a reach a graduation gives.
    for narrow in [Reach::Private, Reach::SelfScope, Reach::Intimate] {
        let mut world = World::passing();
        world.result_mut().reach = Some(Reach::Private);
        world.declaration_mut().covers[0].reach = narrow;
        world.request.target_reach = narrow;
        let (code, at) = world.refused();
        assert_eq!(code, Code::NoWiderReach);
        assert!(at.contains("not a reach a graduation gives"), "{at}");
    }

    // Twice to `community`.
    let mut world = World::passing();
    world.live = vec![Reach::Trusted, Reach::Community];
    let (code, at) = world.refused();
    assert_eq!(code, Code::NoWiderReach);
    assert!(at.contains("community"), "{at}");

    // A record without a reach starts at `self`.
    let mut world = World::passing();
    world.result_mut().reach = None;
    world.proposal();
}

#[test]
fn row_06_a_session_with_no_steward_of_the_space_behind_it_cannot_act() {
    let mut world = World::passing();
    world.actor.steward = None;
    assert_eq!(world.refused().0, Code::NotASteward);

    let mut world = World::passing();
    world.stewards.clear();
    assert_eq!(world.refused().0, Code::NotASteward);

    // The claim names a steward, and the key is not shown to act for them.
    let mut world = World::passing();
    world.actor.agent = agent("eli");
    assert_eq!(world.refused().0, Code::NotASteward);
}

#[test]
fn row_07_a_builder_agent_that_is_not_the_signer_conflicts_and_a_label_does_not() {
    let mut world = World::passing();
    world.result_mut().builder_label = agent("ben").to_string();
    assert_eq!(world.refused().0, Code::BuilderConflict);

    let mut world = World::passing();
    // A text that only begins like an agent key is a label too.
    for label in ["builder@host", "uhCAk is how it starts"] {
        world.result_mut().builder_label = label.to_string();
        world.proposal();
    }
}

#[test]
fn row_08_a_builder_who_is_not_shown_to_be_one_person_is_unresolved() {
    // No `Human` and no binding.
    let mut world = World::passing();
    world.built_by("nobody");
    let (code, at) = world.refused();
    assert_eq!(code, Code::BuilderUnresolved);
    assert!(at.ends_with("no-agent-binding"), "{at}");

    // One with a binding alone: a right to act for Ana, and not Ana.
    let mut world = World::passing();
    world.tie(holochain("node"), bound(&["ana"]));
    world.built_by("node");
    assert_eq!(world.refused().0, Code::BuilderUnresolved);
}

#[test]
fn row_09_a_counted_persons_key_set_has_to_be_shown_complete() {
    // Ben is counted and his second agent is known; that there is no third is not shown.
    let mut world = World::passing();
    world.tie(holochain("ben-second"), bound(&["ben"]));
    let held = world.roots.get_mut(&action("ben")).expect("Ben's keys");
    held.certificate = None;
    let (code, at) = world.refused();
    assert_eq!(code, Code::ClosureUncertified);
    assert!(at.contains(action("ben").as_str()), "{at}");

    let mut world = World::passing();
    let held = world.roots.get_mut(&action("ana")).expect("Ana's keys");
    held.certificate = None;
    assert_eq!(world.refused().0, Code::ClosureUncertified);
}

#[test]
fn row_09_the_actors_and_each_seats_key_set_has_to_be_shown_complete() {
    for name in ["dov", "eli", "fay", "gus"] {
        let mut world = World::passing();
        let held = world.roots.get_mut(&action(name)).expect("the keys");
        held.certificate = None;
        let (code, at) = world.refused();
        assert_eq!(code, Code::ClosureUncertified);
        assert!(at.contains(action(name).as_str()), "{at}");
    }
}

#[test]
fn row_10_the_builder_does_not_propose_their_own_result() {
    // Dov is a steward, builds, and has two honest outside reproductions.
    let mut world = World::passing();
    world.built_by("dov");
    assert_eq!(world.codes(), [Code::BuilderIsActor]);

    // Nor does a steward who acts for the builder.
    let mut world = World::passing();
    world.grant("g1", holochain("dov"), "ana", true);
    assert_eq!(world.codes(), [Code::BuilderIsActor]);
}

#[test]
fn row_11_an_unsettled_or_red_pin_in_the_input_is_inherited() {
    for state in [CheckState::Claimed, CheckState::Red] {
        let mut world = World::passing();
        world.check("a pin", state);
        let (code, at) = world.refused();
        assert_eq!(code, Code::InheritedDebt);
        assert!(at.contains(state.as_str()), "{at}");
    }
}

#[test]
fn row_12_one_other_output_diverges_and_all_three_are_shown() {
    let mut world = World::passing();
    world.admit("hal");
    world.records("hal", "another output", DerivationBasis::Computed);
    let (code, at) = world.refused();
    assert_eq!(code, Code::OutputDiverges);
    for (signer, made) in [
        ("ben", "output"),
        ("cleo", "output"),
        ("hal", "another output"),
    ] {
        let shown = format!("{} by {}", output(made), brit_hex(signer));
        assert!(at.contains(&shown), "{at}");
    }
}

#[test]
fn row_12_of_many_outputs_the_first_few_are_shown_with_a_count() {
    let mut world = World::passing();
    for n in 0..9 {
        world.records(
            &format!("signer-{n}"),
            &format!("output {n}"),
            DerivationBasis::Computed,
        );
    }
    let (code, at) = world.refused();
    assert_eq!(code, Code::OutputDiverges);
    // Ben, Cleo and nine others; ten different outputs, the requested one first.
    let first = format!("10 outputs were made: {} by ", output("output"));
    assert!(at.starts_with(&first), "{at}");
    assert_eq!(at.matches(" by ").count(), 6, "{at}");
    assert!(at.ends_with(", and 5 more"), "{at}");
}

#[test]
fn row_13_one_failed_recomputation_blocks_an_otherwise_full_count() {
    let mut world = World::passing();
    world.admit("hal");
    let failed = DerivationBasis::Recomputed {
        checked: output("another output"),
        against: brit_hex("ben"),
        matched: false,
    };
    world.records("hal", "output", failed);
    assert_eq!(world.codes(), [Code::Contested]);
}

#[test]
fn row_13_a_standing_contest_and_a_signer_with_two_outputs_contest_the_result() {
    let mut world = World::passing();
    world.evidence.contests.push(Contest {
        signed: b"a contest".to_vec(),
        standing: false,
        reason: "withdrawn".to_string(),
    });
    world.proposal();
    world.evidence.contests[0].standing = true;
    assert_eq!(world.codes(), [Code::Contested]);

    let mut world = World::passing();
    world.records("ben", "another output", DerivationBasis::Computed);
    let codes = world.codes();
    assert_eq!(codes.first(), Some(&Code::OutputDiverges));
    assert!(codes.contains(&Code::Contested), "{codes:?}");
}

#[test]
fn row_16_seats_without_a_majority_or_a_person_each_are_weak() {
    // Two of four.
    let mut world = World::passing();
    world.admit("hal");
    world.witness_mut().seats.push(vec![agent("hal")]);
    assert_eq!(world.codes(), [Code::WitnessPolicyWeak]);

    // Two seats, one person.
    let mut world = World::passing();
    world.tie(
        holochain("eli-second"),
        KeyTies {
            created: [action("eli")].into(),
            ..ties()
        },
    );
    world.witness_mut().seats[1] = vec![agent("eli-second")];
    assert_eq!(world.codes(), [Code::WitnessPolicyWeak]);

    // A seat that nobody is shown to hold cannot be shown to be a different person's.
    let mut world = World::passing();
    world.witness_mut().seats[1] = vec![agent("nobody")];
    assert_eq!(world.codes(), [Code::WitnessPolicyWeak]);
    // That is a finding of a whole read only. A read cut short does not weaken the policy.
    world.cut.insert("roots of a key");
    world.unmeasured();
}

#[test]
fn refusals_come_in_the_contracts_order_with_the_others_already_established() {
    let mut world = World::passing();
    world.live = vec![Reach::Community];
    world.actor.steward = None;
    world.evidence.checks[0].state = CheckState::Red;
    world.witness_mut().quorum = 1;
    assert_eq!(
        world.codes(),
        [
            Code::NoWiderReach,
            Code::NotASteward,
            Code::InheritedDebt,
            Code::WitnessPolicyWeak
        ]
    );
    let mut sorted = Code::ALL;
    sorted.sort_unstable();
    assert_eq!(sorted, Code::ALL);
}

#[test]
fn a_read_that_is_not_whole_is_unmeasured_and_never_a_count() {
    for read in READS {
        let mut world = World::passing();
        world.cut.insert(read);
        assert_eq!(world.unmeasured().source, read.into());
    }
}

#[test]
fn a_refusal_stands_over_every_later_read_that_comes_up_short() {
    type Case = (&'static str, Code, fn(&mut World));
    // Each finding, and the first read after it.
    let cases: [Case; 14] = [
        ("result", Code::NoWiderReach, |world| {
            world.request.target_reach = Reach::Intimate;
        }),
        ("witness policy", Code::PolicyInvalid, |world| {
            world.graduation_mut().required_k = 0;
        }),
        ("live graduations", Code::WitnessPolicyWeak, |world| {
            world.witness_mut().quorum = 1;
        }),
        ("declaration", Code::BuilderConflict, |world| {
            world.result_mut().builder_label = agent("ben").to_string();
        }),
        ("declaration", Code::NoWiderReach, |world| {
            world.result_mut().reach = Some(Reach::Community);
        }),
        ("actor", Code::NoWiderReach, |world| {
            world.live = vec![Reach::Community];
        }),
        ("stewards", Code::NotASteward, |world| {
            world.actor.steward = None;
        }),
        ("evidence", Code::NotASteward, |world| {
            world.stewards.clear();
        }),
        ("method", Code::InheritedDebt, |world| {
            world.evidence.checks[0].state = CheckState::Red;
        }),
        ("method", Code::Contested, |world| {
            world.evidence.contests.push(Contest {
                signed: b"a contest".to_vec(),
                standing: true,
                reason: "a contest".to_string(),
            });
        }),
        ("adopted head", Code::OutputDiverges, |world| {
            world.records("hal", "another output", DerivationBasis::Computed);
        }),
        ("membership", Code::BuilderUnresolved, |world| {
            world.built_by("nobody");
        }),
        ("membership", Code::ClosureUncertified, |world| {
            let held = world.roots.get_mut(&action("ana")).expect("Ana's keys");
            held.certificate = None;
        }),
        ("membership", Code::BuilderIsActor, |world| {
            world.built_by("dov");
        }),
    ];
    for (read, code, change) in cases {
        let mut world = World::passing();
        change(&mut world);
        world.cut.insert(read);
        let refused = world.refusal();
        assert_eq!(refused.first.code, code, "before {read}");
        assert_eq!(refused.also, [], "before {read}");
        let short = refused.short.expect("the read that came up short");
        assert_eq!(short.source, read.into());
    }
}

#[test]
fn what_was_not_read_to_every_source_is_unmeasured() {
    let mut world = World::passing();
    world.evidence.heads.pop();
    assert_eq!(world.unmeasured().source, "store-b".into());

    let mut world = World::passing();
    world.heads.clear();
    world.unmeasured();

    let mut world = World::passing();
    world.evidence.closure[0].bytes = b"other bytes".to_vec();
    world.unmeasured();
}

#[test]
fn a_closure_without_the_requested_input_is_unmeasured() {
    // Nothing at all, and another input's own whole object.
    let another = ClosureObject {
        cid: output("another input"),
        bytes: b"another input".to_vec(),
    };
    for closure in [Vec::new(), vec![another]] {
        let mut world = World::passing();
        world.evidence.closure = closure;
        world.evidence.checks.clear();
        world.evidence.dependency_records.clear();
        assert_eq!(world.unmeasured().source, "the input closure".into());
    }
}

#[test]
fn everything_the_evidence_says_has_its_record_whether_it_stands_or_not() {
    for standing in [true, false] {
        // A void grant and a withdrawn contest take a refusal away, so they are shown too.
        let mut world = World::passing();
        world.grant("g1", holochain("ana"), "ben", standing);
        world.evidence.grants[0].signed.clear();
        assert_eq!(world.unmeasured().source, "a grant".into());

        let mut world = World::passing();
        world.evidence.contests.push(Contest {
            signed: Vec::new(),
            standing,
            reason: "a contest".to_string(),
        });
        assert_eq!(world.unmeasured().source, "a contest".into());
    }
    for state in [CheckState::Green, CheckState::Red] {
        let mut world = World::passing();
        world.check("a pin", state);
        world.evidence.checks[1].settled_by = None;
        assert_eq!(world.unmeasured().source, "the check `a pin`".into());
        world.evidence.checks[1].settled_by = Some(output("another record"));
        assert_eq!(world.unmeasured().source, "the check `a pin`".into());
    }
    let mut world = World::passing();
    world.evidence.records.push(Vec::new());
    assert_eq!(world.unmeasured().source, "a record".into());
    let mut world = World::passing();
    world.evidence.dependency_records.push(Vec::new());
    assert_eq!(world.unmeasured().source, "a dependency's record".into());
}

#[test]
fn the_records_read_are_the_ones_the_result_and_the_request_name() {
    // The reader holds the fixture's records at their own addresses and nothing at any other.
    let mut world = World::passing();
    world.request.result_action = action("another-result");
    assert_eq!(world.refused().0, Code::ResultUnnamed);

    let mut world = World::passing();
    world.result_mut().declaration = Some(action("another-declaration"));
    assert_eq!(world.refused().0, Code::NoDeclaration);

    type Change = fn(&mut World);
    let changes: [Change; 2] = [
        |world| world.declaration_mut().covers[1].graduation_policy = action("another-policy"),
        |world| world.declaration_mut().covers[1].witness_policy = action("another-policy"),
    ];
    for change in changes {
        let mut world = World::passing();
        change(&mut world);
        let (code, at) = world.refused();
        assert_eq!(code, Code::PolicyInvalid);
        assert!(at.contains("absent"), "{at}");
    }
}

#[test]
fn the_adopted_head_is_the_results_own_channels() {
    let mut world = World::passing();
    world
        .heads
        .insert("another".to_string(), adopted("another"));
    let subject = |world: &World| world.proposal().bundle.draft.subject;
    assert_eq!(subject(&world), EprRef::new(CHANNEL));
    world.result_mut().channel = "another".to_string();
    assert_eq!(subject(&world), EprRef::new("another"));
}

#[test]
fn a_bundle_above_its_limit_is_unmeasured_and_not_cut() {
    let mut world = World::passing();
    let bytes = vec![0; MAX_BUNDLE_BYTES];
    let ties = world.keys.get_mut(&holochain("ana")).expect("Ana's key");
    ties.proofs = vec![bytes];
    assert_eq!(world.unmeasured().source, "the bundle".into());
}

#[test]
fn evidence_above_the_bundles_limit_is_unmeasured_before_a_record_is_opened() {
    let mut world = World::passing();
    // The method is read after the size is known, and here it cannot be.
    world.cut.insert("method");
    world.evidence.records.push(vec![0; MAX_BUNDLE_BYTES]);
    assert_eq!(world.unmeasured().source, "the evidence".into());
}

#[test]
fn equal_evidence_weighs_once_as_the_bundle_carries_it() {
    let third = vec![7; MAX_BUNDLE_BYTES / 3];
    let mut world = World::passing();
    world.evidence.records.extend(vec![third.clone(); 4]);
    world.proposal();
    // What the bundle does not carry weighs nothing.
    world.evidence.contests.push(Contest {
        signed: b"a contest".to_vec(),
        standing: false,
        reason: "x".repeat(MAX_BUNDLE_BYTES),
    });
    world.proposal();
}

#[test]
fn a_record_that_is_named_and_empty_was_not_read() {
    let mut world = World::passing();
    world.result_mut().signed.clear();
    assert_eq!(world.unmeasured().source, action("result").as_str().into());

    let mut world = World::passing();
    world.empty.insert(action("cleo"));
    world.unmeasured();

    let mut world = World::passing();
    let ties = world.keys.get_mut(&holochain("ana")).expect("Ana's key");
    ties.proofs.push(Vec::new());
    world.unmeasured();

    let mut world = World::passing();
    let held = world.roots.get_mut(&action("ben")).expect("Ben's keys");
    held.certificate = Some(Vec::new());
    assert_eq!(world.unmeasured().source, action("ben").as_str().into());

    let mut world = World::passing();
    collective(&mut world, "coop", &["cleo"], true);
    world.reproduces("coop");
    let coop = world.collectives.get_mut(&action("coop")).expect("Coop");
    coop.certificate = Some(Vec::new());
    assert_eq!(world.unmeasured().source, action("coop").as_str().into());
}

#[test]
fn the_passing_case_proposes_what_was_asked_and_found() {
    let world = World::passing();
    let proposal = world.proposal();
    let decision = &proposal.decision;
    assert_eq!(decision.author_agent, agent("dov"));
    assert_eq!(decision.output_cid, output("output"));
    assert_eq!(decision.input_form, InputForm::Raw);
    assert_eq!(decision.space_action, action("space"));
    assert_eq!(decision.target_reach, Reach::Community);
    assert_eq!((decision.read_at, decision.mint_by), (NOON, NOON + 600));
    assert_eq!(decision.bundle_cid, proposal.bundle_cid);

    let bundle = &proposal.bundle;
    assert_eq!(bundle.observed_k, 2);
    assert!(bundle.uncounted.is_empty());
    assert_eq!(bundle.draft.blob, Some(output("output")));
}

#[test]
fn the_draft_is_of_the_first_counted_record() {
    // Strangers' records lie around the counted two, the first of all among them.
    let mut world = World::passing();
    let counted_first = world.evidence.records.iter().min().cloned();
    for n in 0.. {
        world.reproduces(&format!("stranger-{n}"));
        if world.evidence.records.last() < counted_first.as_ref() {
            break;
        }
    }
    let bundle = world.proposal().bundle;
    let record = |bytes: &[u8]| BlobCid::compute(bytes);
    let counted = |id: &BlobCid| bundle.counted.iter().any(|entry| entry.record == *id);
    assert!(!counted(&record(&bundle.candidate_records[0].0)));
    let first = bundle
        .candidate_records
        .iter()
        .map(|raw| record(&raw.0))
        .find(counted)
        .expect("a counted record");
    let made = |name: &&str| {
        let body = world.body(name, "output", DerivationBasis::Computed);
        record(&signed(name, DERIVATION_EPOCH, &body)) == first
    };
    let signer = ["ben", "cleo"].into_iter().find(made).expect("its signer");
    assert_eq!(bundle.draft.agent_id, brit_hex(signer));
    assert_eq!(bundle.draft.subject, EprRef::new(CHANNEL));
}

#[test]
fn the_command_answers_unmeasured_and_keeps_nothing() {
    let moment = Moment {
        read_at: NOON,
        salt: [0; 32],
    };
    let request = World::passing().request;
    let answer = propose_and_keep(&request, &NoReader, &NoReader, &moment, &mut NoStore);
    assert!(matches!(answer, Err(Halt::Unmeasured(_))), "{answer:?}");
}
