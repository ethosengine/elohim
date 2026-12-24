//! What the command says: its exit codes, its two forms, and the account it gives people.

use eprfs_core::DerivationBasis;
use serde_json::json;

use super::super::evidence::{CheckState, Sought};
use super::super::refusal::{Halt, Short};
use super::super::request::Request;
use super::super::shown::{printed_json, Shown};
use super::super::{as_json, as_text, exit_code};
use super::people::{reproduced_by, with_two_identities};
use super::world::{action, brit, brit_hex, World};

#[test]
fn each_answer_has_its_exit_code_and_its_name() {
    let mut refused = World::passing();
    refused.stewards.clear();
    let mut unmeasured = World::passing();
    unmeasured.cut.insert("actor");
    for (answer, code, name) in [
        (World::passing().ask(), 0, "proposed"),
        (refused.ask(), 3, "refused"),
        (unmeasured.ask(), 4, "unmeasured"),
        (Err(Halt::fault("it did not encode")), 1, "fault"),
    ] {
        assert_eq!(exit_code(&answer), code);
        assert_eq!(as_json(&answer)["answer"], name);
        assert!(as_text(&answer).starts_with(name), "{answer:?}");
    }
}

#[test]
fn a_refusal_says_its_code_its_cure_and_the_read_that_ended_it() {
    let mut world = World::passing();
    world.actor.steward = None;
    world.cut.insert("stewards");
    let answer = world.ask();
    let text = as_text(&answer);
    assert!(text.starts_with("refused: not-a-steward: "), "{text}");
    let cure = "act from a session whose claim names a steward of the space";
    assert!(text.contains(&format!("(cure: {cure})")), "{text}");
    assert!(
        text.contains("not read whole after that: stewards: "),
        "{text}"
    );
    let json = as_json(&answer);
    assert_eq!(json["first"]["code"], "not-a-steward");
    assert_eq!(json["first"]["cure"], cure);
    assert_eq!(json["short"]["source"], "stewards");
}

#[test]
fn a_text_from_outside_stays_on_its_line_and_reads_in_its_order() {
    let shown = Shown::from("a\nb\u{1b}c\u{202e}d\u{2028}e");
    assert_eq!(shown.to_string(), r"a\u{a}b\u{1b}c\u{202e}d\u{2028}e");
    let long = Shown::from("x".repeat(1003));
    assert_eq!(
        long.to_string(),
        format!("{}… (3 more characters)", "x".repeat(1000))
    );

    let foreign = "why\nproposed: \u{2066}";
    let mut unauthentic = World::passing();
    unauthentic.result = Sought::Unauthentic(foreign.to_string());
    let mut check = World::passing();
    check.check(foreign, CheckState::Red);
    let flag = Request::from_args(&[foreign.to_string(), String::new()]).expect_err("no field");
    for answer in [
        unauthentic.ask(),
        check.ask(),
        Err(Halt::from(flag)),
        Err(Halt::Unmeasured(Short::new(foreign, foreign))),
        Err(Halt::fault(foreign)),
    ] {
        let text = as_text(&answer);
        assert!(!text.contains("\nproposed"), "{text}");
        assert!(text.contains(r"why\u{a}proposed: \u{2066}"), "{text}");
        // The JSON carries the text as it was, in characters that are safe to print.
        let json = printed_json(&as_json(&answer));
        assert!(!json.contains('\u{2066}'), "{json}");
        assert!(json.contains(r"why\nproposed: \u2066"), "{json}");
        let read: serde_json::Value = serde_json::from_str(&json).expect("JSON");
        assert_eq!(read, as_json(&answer));
    }
}

#[test]
fn a_long_list_is_cut_with_a_count_in_text_and_whole_in_json() {
    let mut world = World::passing();
    for n in 0..9 {
        world.check(format!("pin {n}"), CheckState::Red);
    }
    let answer = world.ask();
    let text = as_text(&answer);
    assert_eq!(text.matches("also inherited-debt").count(), 6, "{text}");
    assert!(text.contains("and 2 more"), "{text}");
    let json = as_json(&answer);
    assert_eq!(json["also"].as_array().expect("a list").len(), 8);

    // The outputs of row 12, and one long text.
    let mut world = World::passing();
    for n in 0..9 {
        let made = format!("output {n}");
        world.records(&format!("signer-{n}"), &made, DerivationBasis::Computed);
    }
    world.check("x".repeat(2000), CheckState::Red);
    let answer = world.ask();
    assert!(as_text(&answer).contains("and 5 more"));
    assert!(as_text(&answer).contains("more characters"));
    let json = as_json(&answer);
    assert!(json["first"]["at"]
        .as_str()
        .is_some_and(|at| at.len() > 2000));
    let outputs = json["also"][0]["at"].as_str().expect("the outputs");
    assert_eq!(outputs.matches(" by ").count(), 11, "{outputs}");
}

#[test]
fn people_are_told_whose_record_did_not_count_and_which_key_joined_them() {
    // Ana's node is also bound to Ben. In Cleo's build it counts as nobody, and Ana and Ben have
    // one voice between them.
    let mut world = with_two_identities(reproduced_by(&["ana-node", "ben"]));
    world.built_by("cleo");
    world.graduation_mut().required_k = 1;
    let proposed = world.ask();
    assert_eq!(exit_code(&proposed), 0);
    world.graduation_mut().required_k = 2;
    let refused = world.ask();
    assert_eq!(exit_code(&refused), 3);

    for answer in [proposed, refused] {
        let text = as_text(&answer);
        let uncounted = format!("by {} is not counted: contested", brit_hex("ana-node"));
        assert!(text.contains(&uncounted), "{text}");
        let mut both = [action("ana"), action("ben")];
        both.sort();
        let [one, other] = &both;
        let key = format!("brit:{}", brit("ana-node").parts().1);
        let joined = format!("{one}, {other} are read as one person, joined by the key {key}");
        assert!(text.contains(&joined), "{text}");

        let account = &as_json(&answer)["account"];
        let record = &account["uncounted"][0];
        assert_eq!(record["signer"], brit_hex("ana-node"));
        assert_eq!(record["reason"], "contested");
        assert_eq!(
            account["joined"],
            json!([{ "identities": both, "keys": [key], "sameAs": false }])
        );
    }

    // Two identities that a rotation joined have no key to name.
    let mut world = World::passing();
    let bens = world.roots.get_mut(&action("ben")).expect("Ben's keys");
    bens.same_as.insert(action("cleo"));
    let text = as_text(&world.ask());
    assert!(
        text.contains("joined by a rotation or a shared chain root"),
        "{text}"
    );

    // Nobody is joined in the plain case, and nothing is said.
    assert_eq!(as_text(&World::passing().ask()).lines().count(), 1);
}
