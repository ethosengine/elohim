//! One graduation of the passing case that crosses between devices. One device proposes, others judge
//! what they were handed by their own reading and sign it, and the first puts it together. The people
//! and their keys are made up, so nothing here counts on any network.
//!
//! Three tests are for a person to run, each on the device whose part it is, with the files carried
//! between them: `F6_DIR=<dir> [F6_WITNESS=eli|fay|gus] cargo test --lib between_peers::<part> --
//! --ignored`. `F6_DIVERGES=1` gives the witness a reading in which the build came out differently.

use std::fs;
use std::path::{Path, PathBuf};

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use eprfs_core::BlobCid;
use rand_core::{OsRng, RngCore};
use serde_json::{json, Value};

use super::super::evidence::{Actor, Sought};
use super::super::frame::{encode, Bundle, Decision};
use super::super::mint::Graduation;
use super::super::refusal::{Code, Halt};
use super::super::request::AgentKey;
use super::super::witness::{witness, HeldBundle, Statement};
use super::witness::pen;
use super::world::{action, agent, World, NOON};

const WITNESSES: [&str; 3] = ["eli", "fay", "gus"];

fn write(dir: &Path, name: &str, value: &Value) {
    let text = serde_json::to_string_pretty(value).expect("JSON");
    fs::write(dir.join(name), text + "\n").expect("the file is written");
}

fn read(dir: &Path, name: &str) -> Value {
    let text = fs::read_to_string(dir.join(name)).expect("the file is there");
    serde_json::from_str(&text).expect("JSON")
}

fn bytes(value: &Value, field: &str) -> Vec<u8> {
    let text = value[field].as_str().expect("a text");
    STANDARD.decode(text).expect("base64")
}

/// The device of the actor. The salt is new each time, so nobody arrives at this proposal alone.
fn propose(dir: &Path) {
    let mut world = World::passing();
    OsRng.fill_bytes(&mut world.salt);
    let made = world.proposal();
    let handed = json!({
        "decisionCid": made.decision_cid.to_string(),
        "decision": STANDARD.encode(&made.decision_bytes),
        "bundleCid": made.bundle_cid.to_string(),
        "bundle": STANDARD.encode(&made.bundle_bytes),
    });
    write(dir, "proposal.json", &handed);
}

/// The decision that was handed over, with its address and bytes. The address is computed here.
fn decision(handed: &Value) -> (BlobCid, Vec<u8>) {
    let bytes = bytes(handed, "decision");
    let read = Decision::decode(&bytes).expect("a decision");
    let (cid, _) = encode(&read).expect("it encodes");
    assert_eq!(handed["decisionCid"], cid.to_string());
    (cid, bytes)
}

/// The device of the witness `name`, whose own reading is `world`.
fn judge(dir: &Path, name: &str, mut world: World) -> Result<Statement, Halt> {
    let handed = read(dir, "proposal.json");
    let (cid, decision) = decision(&handed);
    let bundle = bytes(&handed, "bundle");
    let (address, _) = encode(&Bundle::decode(&bundle).expect("a bundle")).expect("it encodes");
    assert_eq!(handed["bundleCid"], address.to_string());
    world.decisions.insert(cid.clone(), decision);
    let sources = ["store-a", "store-b"].map(str::to_string).into();
    let held = HeldBundle {
        bytes: bundle,
        sources,
    };
    world.bundles.insert(address, held);
    let own = Actor {
        agent: agent(name),
        steward: Some(action(name)),
    };
    let author = std::mem::replace(&mut world.actor, own);
    world.claims.insert(author.agent.clone(), author);

    let answer = witness(&cid, &world, &world, &pen(name), NOON + 60);
    let said = match &answer {
        Ok(made) => json!({
            "decisionCid": made.decision.to_string(),
            "signer": made.signer,
            "signature": STANDARD.encode(made.signature),
        }),
        Err(halt) => json!({ "decisionCid": cid.to_string(), "refused": format!("{halt:?}") }),
    };
    write(dir, &format!("answer-{name}.json"), &said);
    answer
}

/// The device of the actor again: the graduation, once enough witnesses have signed these very bytes.
fn put_together(dir: &Path) -> Result<Graduation, String> {
    let (cid, decision) = decision(&read(dir, "proposal.json"));
    let mut statements = Vec::new();
    for name in WITNESSES {
        let file = format!("answer-{name}.json");
        if !dir.join(&file).exists() {
            continue;
        }
        let said = read(dir, &file);
        if said.get("refused").is_some() {
            return Err(format!("{name} refused: {}", said["refused"]));
        }
        let signer: AgentKey = agent(name);
        let signature: [u8; 64] = bytes(&said, "signature").try_into().expect("64 bytes");
        if said["signer"] != json!(signer) || !signer.signed(&decision, &signature) {
            return Err(format!("{name} did not sign this decision"));
        }
        statements.push(Statement {
            decision: cid.clone(),
            signer,
            signature,
        });
    }
    let Sought::Found(policy) = World::passing().witness else {
        panic!("the fixture has a witness policy");
    };
    let (have, asked) = (statements.len(), policy.quorum);
    if u64::try_from(have).expect("a few") < u64::from(asked) {
        return Err(format!("{have} have signed, {asked} are asked"));
    }
    let made = Graduation::new(&decision, &statements);
    write(dir, "graduation.json", &json!(made));
    Ok(made)
}

/// A reading in which another builder got another output.
fn diverging() -> World {
    let mut world = World::passing();
    world.records("gus", "another", eprfs_core::DerivationBasis::Computed);
    world
}

#[test]
fn a_graduation_crosses_between_devices_and_counts_only_what_was_signed() {
    let temp = tempfile::tempdir().expect("a directory");
    let dir = temp.path();
    propose(dir);
    judge(dir, "eli", World::passing()).expect("nothing refuses");
    let few = put_together(dir).expect_err("one is not enough");
    assert!(few.starts_with("1 have signed"), "{few}");
    judge(dir, "fay", World::passing()).expect("nothing refuses");
    assert_eq!(put_together(dir).expect("two signed").signatures.len(), 2);

    // Another proposal of the same case is not the one they signed.
    propose(dir);
    let other = put_together(dir).expect_err("the signatures are for the first");
    assert!(other.contains("did not sign"), "{other}");

    // A witness whose own reading differs does not sign, and that is told.
    let answer = judge(dir, "eli", diverging());
    let Err(Halt::Refused(refused)) = answer else {
        panic!("expected a refusal, got {answer:?}");
    };
    assert_eq!(refused.first.code, Code::OutputDiverges);
    let told = put_together(dir).expect_err("a witness refused");
    assert!(told.starts_with("eli refused"), "{told}");
}

fn dir() -> PathBuf {
    PathBuf::from(std::env::var("F6_DIR").expect("F6_DIR names the directory"))
}

#[test]
#[ignore = "run by hand on the device that proposes"]
fn part_propose() {
    propose(&dir());
}

#[test]
#[ignore = "run by hand on the device that witnesses"]
fn part_witness() {
    let name = std::env::var("F6_WITNESS").expect("F6_WITNESS names the witness");
    assert!(WITNESSES.contains(&name.as_str()), "{name} has no seat");
    let differs = std::env::var_os("F6_DIVERGES").is_some();
    let world = if differs {
        diverging()
    } else {
        World::passing()
    };
    let answer = judge(&dir(), &name, world);
    assert_eq!(answer.is_err(), differs, "{answer:?}");
}

#[test]
#[ignore = "run by hand on the device that proposed"]
fn part_put_together() {
    let made = put_together(&dir());
    println!("{made:?}");
    assert!(made.is_ok(), "{made:?}");
}
