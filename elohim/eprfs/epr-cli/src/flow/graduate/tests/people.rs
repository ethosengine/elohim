//! Row 14 and the contract's cases about whose a key is (§3.3, §3.4).

use std::collections::BTreeSet;

use elohim_epr::signature::{SignatureCheck, SignatureEnvelope};
use elohim_epr_rea::participants::SignerReading;
use eprfs_core::DerivationBasis;
use serde::Deserialize;

use super::super::evidence::{KeyHolder, KeyTies, MemberStanding, Members, RosterTie, Sought};
use super::super::frame::{encode, Bundle, Raw};
use super::super::people::MAX_IDENTITY_READS;
use super::super::refusal::Code;
use super::world::{
    action, agent, bound, brit, brit_hex, holochain, keypair, note, output, rostered, signed, ties,
    World,
};
use crate::derivation_note::{DERIVATION_DOMAIN, DERIVATION_EPOCH};

/// The world with the named people's records and nobody else's.
pub(super) fn reproduced_by(names: &[&str]) -> World {
    let mut world = World::passing();
    world.evidence.records.clear();
    for name in names {
        world.reproduces(name);
    }
    world
}

/// Assert that `world` counts exactly `k`: one more is refused, and `k` itself passes.
fn assert_counts(mut world: World, k: u32) {
    world.graduation_mut().required_k = k + 1;
    let (code, at) = world.refused();
    assert_eq!(code, Code::TooFewPrincipals);
    assert!(at.starts_with(&format!("{k} ")), "{at}");
    if k > 0 {
        world.graduation_mut().required_k = k;
        assert_eq!(world.proposal().bundle.observed_k, k);
    }
}

fn reasons(bundle: &Bundle) -> Vec<&str> {
    let mut reasons: Vec<&str> = bundle
        .uncounted
        .iter()
        .map(|entry| entry.reason.as_str())
        .collect();
    reasons.sort_unstable();
    reasons
}

/// The roster's answer when two rows name one signer.
fn two_rows() -> RosterTie {
    let reading = SignerReading::Contested {
        devices: BTreeSet::from(["did:key:one".to_string(), "did:key:two".to_string()]),
        row_cids: BTreeSet::from(["row-one".to_string(), "row-two".to_string()]),
    };
    RosterTie::from_reading(&reading, Some(action("ana")))
}

/// Row 14, the contract's first test: Ben signs with two devices and an agent of his.
#[test]
fn row_14_one_person_with_three_keys_is_one_voice() {
    let mut world = reproduced_by(&["ben", "ben-phone", "ben-agent"]);
    world.tie(brit("ben-phone"), rostered("ben"));
    world.tie(
        brit("ben-agent"),
        KeyTies {
            holder: KeyHolder::ElohimAgent,
            ..bound(&["ben"])
        },
    );
    let (code, at) = world.refused();
    assert_eq!(code, Code::TooFewPrincipals);
    assert!(at.starts_with("1 "), "{at}");

    world.reproduces("cleo");
    let bundle = world.proposal().bundle;
    assert_eq!(bundle.observed_k, 2);
    assert_eq!(bundle.counted.len(), 3);
    assert_eq!(reasons(&bundle), ["agent-kind"]);
}

/// Ana's node created her `Human` and is also bound as a device of Ben.
pub(super) fn with_two_identities(mut world: World) -> World {
    world.tie(holochain("ana"), rostered("ana"));
    world.tie(
        brit("ana-node"),
        KeyTies {
            created: BTreeSet::from([action("ana")]),
            ..bound(&["ben"])
        },
    );
    world
}

#[test]
fn two_identities_a_shared_node_counts_as_nobody_and_joins_both_people() {
    let both = with_two_identities(reproduced_by(&["ana-node", "ben"]));
    assert_counts(both, 0);
    // Also in a build the node did not sign.
    let laptop = with_two_identities(reproduced_by(&["ben"]));
    assert_counts(laptop, 0);
    // Without the shared node Ben is a voice of his own.
    assert_counts(reproduced_by(&["ben"]), 1);
}

#[test]
fn two_identities_joined_people_are_one_voice_in_a_strangers_build() {
    let mut world = with_two_identities(reproduced_by(&["ana", "ben"]));
    world.built_by("cleo");
    assert_counts(world, 1);
}

#[test]
fn a_shared_key_that_created_one_identity_builds_as_that_person() {
    // Row 8's exception: tied to several, and the creator of exactly one.
    let mut world = reproduced_by(&["ben", "cleo"]);
    world.tie(
        holochain("ana"),
        KeyTies {
            created: BTreeSet::from([action("ana")]),
            ..bound(&["ben"])
        },
    );
    assert_counts(world, 1);
}

#[test]
fn representation_the_exclusion_is_written_in_the_groups_name() {
    let joined = |names: &[&str]| {
        let mut world = reproduced_by(names);
        world.tie(brit("shared"), bound(&["ben", "cleo"]));
        world
    };
    assert!(action("cleo") < action("ben"), "Cleo's root sorts first");
    let mut world = joined(&["ben"]);
    world.grant("g1", holochain("ana"), "ben", true);
    assert_counts(world, 0);

    // The same the other way round: Ben acts for Ana.
    let mut world = joined(&["ben"]);
    world.grant("g1", brit("ben"), "ana", true);
    assert_counts(world, 0);

    // A grant that does not stand excludes nobody.
    let mut world = joined(&["ben"]);
    world.grant("g1", holochain("ana"), "ben", false);
    assert_counts(world, 1);
}

#[test]
fn a_binding_beyond_the_read_is_unmeasured_and_never_two() {
    let mut world = reproduced_by(&["ben", "cleo"]);
    world.tie(brit("shared"), bound(&["ben", "cleo"]));
    assert_counts(world, 1);

    // The shared key signed nothing. Ben's key set names it, and its own ties lie past the read.
    world_with_a_shared_key_unread().unmeasured();

    let mut world = reproduced_by(&["ben", "cleo"]);
    world.unread.insert(action("ben"));
    world.unmeasured();
}

fn world_with_a_shared_key_unread() -> World {
    let mut world = reproduced_by(&["ben", "cleo"]);
    world.tie(brit("shared"), bound(&["ben", "cleo"]));
    let cleos = world.roots.get_mut(&action("cleo")).expect("Cleo's keys");
    cleos.keys.remove(&brit("shared"));
    world.unread_keys.insert(brit("shared"));
    world
}

#[test]
fn row_08_two_roster_rows_for_the_builders_signer_leave_it_unresolved() {
    let mut world = World::passing();
    world.tie(
        holochain("ana"),
        KeyTies {
            created: BTreeSet::from([action("ana")]),
            roster: two_rows(),
            ..ties()
        },
    );
    let (code, at) = world.refused();
    assert_eq!(code, Code::BuilderUnresolved);
    assert!(at.ends_with("contested"), "{at}");
}

#[test]
fn two_roster_rows_for_a_reproducers_signer_count_as_nobody() {
    let mut world = World::passing();
    world.tie(
        brit("ben"),
        KeyTies {
            roster: two_rows(),
            ..ties()
        },
    );
    world.graduation_mut().required_k = 1;
    let bundle = world.proposal().bundle;
    assert_eq!(bundle.observed_k, 1);
    assert_eq!(reasons(&bundle), ["contested"]);
}

#[test]
fn a_right_to_act_or_a_withdrawn_membership_is_no_voice() {
    let mut world = reproduced_by(&["cleo", "node", "ben", "stranger"]);
    world.tie(brit("node"), bound(&["hal"]));
    world
        .memberships
        .insert(action("ben"), MemberStanding::Withdrawn);
    world.graduation_mut().required_k = 1;
    let bundle = world.proposal().bundle;
    assert_eq!(bundle.observed_k, 1);
    assert_eq!(
        reasons(&bundle),
        ["no-agent-binding", "unbound-signer", "withdrawn"]
    );
}

#[test]
fn a_collective_is_not_a_second_voice_beside_its_member() {
    let coop = |members: &[&str]| {
        let mut world = reproduced_by(&["ben", "coop"]);
        world.admit("coop");
        world.collectives.insert(
            action("coop"),
            Members {
                members: members.iter().map(|name| action(name)).collect(),
                certificate: Some(b"the complete member list".to_vec()),
            },
        );
        world
    };
    let mut world = coop(&["ben"]);
    world.graduation_mut().required_k = 1;
    assert_eq!(reasons(&world.proposal().bundle), ["member-counted"]);
    // With the builder inside it, it is on the builder's side.
    let mut world = coop(&["ana"]);
    world.graduation_mut().required_k = 1;
    assert_eq!(reasons(&world.proposal().bundle), ["builders-side"]);
    // With neither inside, it is a voice. Its members have to be shown to be all of them.
    let mut world = coop(&["cleo"]);
    assert_eq!(world.proposal().bundle.observed_k, 2);
    let held = world.collectives.get_mut(&action("coop")).expect("coop");
    held.certificate = None;
    assert_eq!(world.refused().0, Code::ClosureUncertified);
}

/// Make `name` a collective of `members`, with or without the certificate that those are all.
pub(super) fn collective(world: &mut World, name: &str, members: &[&str], certified: bool) {
    world.admit(name);
    let certificate = certified.then(|| b"the complete member list".to_vec());
    world.collectives.insert(
        action(name),
        Members {
            members: members.iter().map(|name| action(name)).collect(),
            certificate,
        },
    );
}

#[test]
fn a_collective_inside_a_counted_one_has_to_show_its_members_too() {
    for certified in [true, false] {
        let mut world = reproduced_by(&["cleo", "coop"]);
        collective(&mut world, "coop", &["circle"], true);
        collective(&mut world, "circle", &["ben"], certified);
        if certified {
            assert_eq!(world.proposal().bundle.observed_k, 2);
        } else {
            let (code, at) = world.refused();
            assert_eq!(code, Code::ClosureUncertified);
            assert!(at.contains(action("circle").as_str()), "{at}");
        }
    }
}

#[test]
fn a_collective_may_build_and_everyone_inside_it_is_on_its_side() {
    // Ben is in Coop, and Hal is in a circle inside it. Cleo is outside.
    let mut world = reproduced_by(&["ben", "hal", "cleo"]);
    world.admit("hal");
    collective(&mut world, "circle", &["hal"], true);
    collective(&mut world, "coop", &["ben", "circle"], true);
    world.built_by("coop");
    world.graduation_mut().required_k = 1;
    let bundle = world.proposal().bundle;
    assert_eq!(bundle.observed_k, 1);
    assert_eq!(reasons(&bundle), ["builders-side", "builders-side"]);
    // Nor does one of its members propose what it built.
    collective(&mut world, "coop", &["ben", "circle", "dov"], true);
    assert_eq!(world.codes(), [Code::BuilderIsActor]);
}

#[test]
fn a_collectives_members_have_to_show_their_key_sets_too() {
    // Ben's former key, a second identity now, reproduces what Coop built. Only his complete key
    // set could say that it is his.
    let mut built = reproduced_by(&["ben-former", "cleo"]);
    built.admit("ben-former");
    collective(&mut built, "coop", &["ben"], true);
    built.built_by("coop");
    built.graduation_mut().required_k = 1;
    // The same key beside a counted Coop.
    let mut counted = reproduced_by(&["ben-former", "coop"]);
    counted.admit("ben-former");
    collective(&mut counted, "coop", &["ben"], true);
    for mut world in [built, counted] {
        world.proposal();
        let bens = world.roots.get_mut(&action("ben")).expect("Ben's keys");
        bens.certificate = None;
        let (code, at) = world.refused();
        assert_eq!(code, Code::ClosureUncertified);
        assert!(at.contains(action("ben").as_str()), "{at}");
    }
}

#[test]
fn a_seat_is_judged_by_what_stands_now_and_its_group_by_everything() {
    // Eli's own key was once listed as Hal's. He holds his seat, as himself.
    let mut world = World::passing();
    world.admit("hal");
    let hals = world.roots.get_mut(&action("hal")).expect("Hal's keys");
    hals.keys.insert(holochain("eli"));
    let proposal = world.proposal();
    // Whoever reads the bundle finds that the seat's holder is a member.
    let bundle = Bundle::decode(&proposal.bundle_bytes).expect("a bundle");
    let mut identities = bundle.identities.iter();
    let elis = identities.find(|one| one.root == action("eli"));
    let shown = elis.expect("Eli's identity").membership.as_ref();
    let record = format!("membership of {}", action("eli")).into_bytes();
    assert_eq!(shown, Some(&Raw(record)));
    // The former tie still makes the two one group, so Hal holds no other seat.
    world.witness_mut().seats[1] = vec![agent("hal")];
    let (code, at) = world.refused();
    assert_eq!(code, Code::WitnessPolicyWeak);
    assert!(at.ends_with("seats 1 and 2 are one person's"), "{at}");
}

#[test]
fn a_collective_holds_no_witness_seat() {
    let mut world = World::passing();
    collective(&mut world, "coop", &["hal"], true);
    world.witness_mut().seats[1] = vec![agent("coop")];
    let (code, at) = world.refused();
    assert_eq!(code, Code::WitnessPolicyWeak);
    assert!(at.contains("seat 2"), "{at}");
}

#[test]
fn a_former_key_joins_people_and_acts_for_nobody() {
    // Dov's key set still lists the key; the key's own records no longer tie it to him.
    let mut world = World::passing();
    let dovs = world.roots.get_mut(&action("dov")).expect("Dov's keys");
    dovs.keys.insert(holochain("dov-former"));
    world.proposal();
    world.actor.agent = agent("dov-former");
    assert_eq!(world.codes(), [Code::NotASteward]);

    // A closed key that once created the identity is a former one too.
    for (name, code) in [("dov", Code::NotASteward), ("eli", Code::WitnessPolicyWeak)] {
        let mut world = World::passing();
        let ties = world.keys.get_mut(&holochain(name)).expect("the key");
        ties.current = false;
        assert_eq!(world.codes(), [code]);
    }
}

#[test]
fn identities_above_the_walks_limit_are_unmeasured() {
    let mut world = World::passing();
    let many: Vec<String> = (0..MAX_IDENTITY_READS).map(|n| format!("p{n}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    collective(&mut world, "coop", &many, true);
    world.reproduces("coop");
    assert_eq!(world.unmeasured().source, "the identities".into());
}

#[test]
fn a_tie_without_its_record_is_unmeasured() {
    // Each is a key the act needs: one that counts, builds, acts and holds a seat.
    for key in [
        brit("ben"),
        holochain("ana"),
        holochain("dov"),
        holochain("eli"),
    ] {
        let mut world = World::passing();
        let ties = world.keys.get_mut(&key).expect("the key's ties");
        ties.proofs.clear();
        let short = world.unmeasured();
        assert!(
            short.source.to_string().contains(key.parts().1),
            "{short:?}"
        );
    }
    // A key tied to nobody has nothing to show.
    let mut world = World::passing();
    world.tie(
        brit("stranger"),
        KeyTies {
            proofs: Vec::new(),
            ..ties()
        },
    );
    world.reproduces("stranger");
    assert_eq!(world.proposal().bundle.observed_k, 2);
}

#[test]
fn a_membership_without_its_record_is_unmeasured() {
    let mut world = World::passing();
    world.unshown.insert(action("cleo"));
    let short = world.unmeasured();
    assert!(
        short.source.to_string().contains(action("cleo").as_str()),
        "{short:?}"
    );
}

#[test]
fn a_signer_whose_record_is_set_aside_is_still_asked_about() {
    // The node's record names another output's signer, so it cannot count. Its signature holds.
    let mut world = World::passing();
    let body = world.body("hal", "output", DerivationBasis::Computed);
    let note = signed("node", DERIVATION_EPOCH, &body);
    world.evidence.records.push(note);
    assert_eq!(reasons(&world.proposal().bundle), ["signer-differs"]);
    // It joins Ben and Cleo, and nothing else says so.
    world.keys.insert(brit("node"), bound(&["ben", "cleo"]));
    assert!(matches!(world.refused(), (Code::TooFewPrincipals, _)));
    world.unread_keys.insert(brit("node"));
    world.unmeasured();
}

#[test]
fn every_standing_that_is_not_a_member_has_its_own_reason() {
    for (standing, reason) in [
        (
            MemberStanding::Unauthenticated,
            "unauthenticated-membership",
        ),
        (MemberStanding::OtherSpace, "space-mismatch"),
        (MemberStanding::NotAMember, "not-a-member"),
    ] {
        let mut world = World::passing();
        world.memberships.insert(action("ben"), standing);
        world.graduation_mut().required_k = 1;
        assert_eq!(reasons(&world.proposal().bundle), [reason]);
    }
}

#[test]
fn a_runner_and_a_roster_row_without_an_identity_are_no_voice() {
    let runner = KeyTies {
        holder: KeyHolder::SponsoredRunner,
        ..rostered("ben")
    };
    let unidentified = KeyTies {
        roster: RosterTie::Named { identity: None },
        ..ties()
    };
    for (ties, reason) in [
        (runner, "sponsored-runner"),
        (unidentified, "no-agent-binding"),
    ] {
        let mut world = World::passing();
        // The person's key set lists only what is shown to be theirs.
        let bens = world.roots.get_mut(&action("ben")).expect("Ben's keys");
        bens.keys.remove(&brit("ben"));
        world.tie(brit("ben"), ties);
        world.graduation_mut().required_k = 1;
        assert_eq!(reasons(&world.proposal().bundle), [reason]);
    }
}

#[test]
fn identities_that_are_one_by_a_rotation_are_one_voice() {
    let mut world = reproduced_by(&["ben", "cleo"]);
    let bens = world.roots.get_mut(&action("ben")).expect("Ben's keys");
    bens.same_as.insert(action("cleo"));
    assert_counts(world, 1);
}

#[test]
fn a_record_under_a_grant_is_never_a_voice() {
    let mut world = World::passing();
    world.admit("hal");
    world.grant("g1", brit("hal"), "gus", true);
    let under = |grant: &str| DerivationBasis::UnderGrant {
        grant: grant.to_string(),
    };
    world.records("hal", "output", under("g1"));
    world.records("hal", "output", under("g2"));
    let bundle = world.proposal().bundle;
    assert_eq!(bundle.observed_k, 2);
    assert_eq!(reasons(&bundle), ["grant-invalid", "under-grant"]);
}

#[test]
fn a_recomputation_supports_only_against_another_signers_record() {
    let against = |signer: &str| DerivationBasis::Recomputed {
        checked: output("output"),
        against: brit_hex(signer),
        matched: true,
    };
    let mut world = reproduced_by(&["ben"]);
    world.records("cleo", "output", against("ben"));
    assert_counts(world, 2);
    for nobody in ["cleo", "hal"] {
        let mut world = reproduced_by(&["ben"]);
        world.records("cleo", "output", against(nobody));
        assert_counts(world, 1);
    }
}

#[test]
fn agreement_over_a_method_that_is_not_deterministic_means_nothing() {
    assert_counts(World::over(false), 0);
}

#[test]
fn a_record_that_cannot_be_admitted_is_set_aside_and_stops_nothing() {
    let mut world = World::passing();
    let body = world.body("hal", "another output", DerivationBasis::Computed);

    let mut tampered = signed("hal", DERIVATION_EPOCH, &body);
    let made = output("another output").to_string();
    let at = tampered
        .windows(made.len())
        .position(|window| window == made.as_bytes())
        .expect("the output in the body");
    tampered[at + made.len() - 1] ^= 1;
    // A field outside `ext` that an older reader cannot see may narrow what the record means.
    let read = elohim_epr::cbor::decode(&body).expect("a body");
    let mut widened = serde_json::Value::deserialize(read).expect("a body is text and flags");
    widened["scope"] = "household-only".into();
    let (_, widened) = encode(&widened).expect("a body");

    world.evidence.records.extend([
        b"not a note".to_vec(),
        tampered,
        signed("hal", DERIVATION_EPOCH, &widened),
        // Another signer's name in `computedBy`.
        signed("gus", DERIVATION_EPOCH, &body),
        // An epoch from later, twice: named once.
        signed("hal", DERIVATION_EPOCH + 1, &body),
        signed("gus", DERIVATION_EPOCH + 1, &body),
    ]);
    let bundle = world.proposal().bundle;
    assert_eq!(bundle.observed_k, 2);
    assert_eq!(
        reasons(&bundle),
        [
            "signature-invalid",
            "signer-differs",
            "undecodable",
            "undecodable",
            "unknown-epoch:3"
        ]
    );
}

/// Ben's key signed the body of his passing record a second time, with another nonce. Signing here
/// is deterministic, so a separate program made this signature.
const SECOND_SIGNATURE: &str = "7aed5196069f3f29a1df99509f5dd9934f74da010fae9c30e5cb2978a92ac8644d5752eeda9926f274fef1c13b5efa90864f2223586ff86e259111c3bfbdb705";

#[test]
fn one_body_signed_twice_by_one_key_is_repeated_and_counts_once() {
    let mut world = World::passing();
    let body = world.body("ben", "output", DerivationBasis::Computed);
    let sig = crate::device_key::hex_decode_lower(SECOND_SIGNATURE).expect("hex");
    let sig = sig.try_into().expect("64 bytes");
    let envelope = SignatureEnvelope::ed25519(&keypair("ben").public_key_bytes(), sig);
    assert_eq!(
        envelope.check(DERIVATION_DOMAIN, DERIVATION_EPOCH, &body),
        SignatureCheck::Verified
    );
    let again = note(DERIVATION_EPOCH, envelope, &body);
    assert!(!world.evidence.records.contains(&again));
    world.evidence.records.push(again);
    let bundle = world.proposal().bundle;
    assert_eq!(bundle.counted.len(), 2);
    assert_eq!(reasons(&bundle), ["repeated"]);
}

#[test]
fn a_record_of_something_else_or_of_an_undescribed_method_is_no_voice() {
    // The record is of another input, and says otherwise than its method about determinism.
    let mut world = World::passing();
    let mut other = world.record("hal", "output", DerivationBasis::Computed);
    other.key.input = eprfs_core::KeyInput::Raw(output("another input"));
    let mut differs = world.record("hal", "output", DerivationBasis::Computed);
    differs.deterministic = false;
    for record in [other, differs] {
        let body = record.canonical_body().expect("a record body");
        let note = signed("hal", DERIVATION_EPOCH, &body);
        world.evidence.records.push(note);
    }
    assert_eq!(
        reasons(&world.proposal().bundle),
        ["determinism-differs", "other-derivation"]
    );

    for method in [
        Sought::Absent,
        Sought::Unauthentic("its bytes are another method's".to_string()),
    ] {
        let mut world = World::passing();
        world.method = method;
        assert!(matches!(world.refused(), (Code::TooFewPrincipals, _)));
    }
}
