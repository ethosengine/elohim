//! §5: the exact bytes of the bundle and the decision.

use base64::Engine;
use elohim_epr::signature::{SignatureCheck, SignatureEnvelope};
use elohim_epr::{AgentKeypair, Reach};
use eprfs_core::{AttestationDraft, AttestationKind, BlobCid, EprRef};
use serde_json::{json, Value};

use super::super::evidence::{CheckState, SourceHead};
use super::super::frame::{
    encode, Bundle, CheckEntry, CountedEntry, Decision, InputForm, KeyEntry, MaterialEntry, Raw,
    RootEntry, UncountedEntry, EPOCH,
};
use super::world::{action, agent, output, World, NOON};
use crate::derivation_note::hex;

/// The test vector of each frame. A separate encoder wrote them from the same values.
const VECTORS: &str = include_str!("../../../../tests/fixtures/graduation-frames.json");

fn vector(frame: &str) -> (String, String) {
    let vectors: Value = serde_json::from_str(VECTORS).expect("the vectors are JSON");
    let field = |name: &str| {
        vectors[frame][name]
            .as_str()
            .expect("a field of the vector")
            .to_string()
    };
    (field("cid"), field("hex"))
}

fn raw(bytes: &[u8]) -> Raw {
    Raw(bytes.to_vec())
}

/// Its lists are out of order and one record is there twice.
fn bundle() -> Bundle {
    let agent_key = format!("agent:{}", agent("ben"));
    let head = |source: &str, head: &str| SourceHead {
        source: source.to_string(),
        head: head.to_string(),
    };
    let check = |name: &str| CheckEntry {
        name: name.to_string(),
        state: CheckState::Green,
    };
    Bundle {
        epoch: EPOCH,
        salt: Raw((0..32).collect()),
        content_record: raw(b"content record"),
        closure: vec![MaterialEntry {
            cid: output("input"),
            bytes: raw(b"input"),
        }],
        checks: vec![check("pin-b"), check("pin-a")],
        candidate_records: vec![raw(b"record two"), raw(b"record 1"), raw(b"record 1")],
        dependency_records: vec![raw(b"settlement")],
        contests: Vec::new(),
        grants: vec![raw(b"grant")],
        keys: vec![KeyEntry {
            key: agent_key.clone(),
            roots: vec![action("ben")],
            proofs: vec![raw(b"proof")],
        }],
        identities: vec![RootEntry {
            root: action("ben"),
            group: action("ben"),
            keys: vec![agent_key, "brit:ed01".to_string()],
            key_set: Some(raw(b"complete")),
            same_as: Vec::new(),
            members: Vec::new(),
            member_set: None,
            membership: Some(raw(b"member")),
        }],
        sources: vec![head("store-b", "9"), head("store-a", "7")],
        observed_k: 1,
        counted: vec![CountedEntry {
            record: BlobCid::compute(b"record 1"),
            principal: action("ben").to_string(),
        }],
        uncounted: vec![UncountedEntry {
            record: BlobCid::compute(b"record two"),
            reason: "contested".to_string(),
        }],
        draft: AttestationDraft {
            kind: AttestationKind::Derivation,
            subject: EprRef::new("fixture-channel"),
            blob: Some(output("output")),
            agent_id: "ed01".to_string(),
            payload: json!({ "adoptedRoot": output("adopted") }),
        },
    }
}

fn decision() -> Decision {
    Decision {
        epoch: EPOCH,
        author_agent: agent("dov"),
        method_cid: output("method"),
        input_form: InputForm::Raw,
        input_cid: output("input"),
        output_cid: output("output"),
        bundle_cid: BlobCid::parse(&vector("bundle").0).expect("the bundle's CID"),
        result_action: action("result"),
        declaration_action: action("declaration"),
        graduation_policy_action: action("graduation-policy"),
        witness_policy_action: action("witness-policy"),
        space_action: action("space"),
        target_reach: Reach::Community,
        required_k: 1,
        read_at: NOON,
        mint_by: NOON + 600,
    }
}

#[test]
fn the_bundle_is_the_vectors_bytes() {
    let (cid, bytes) = encode(&bundle().canonical().expect("canonical")).expect("encodes");
    assert_eq!((cid.to_string(), hex(&bytes)), vector("bundle"));
}

#[test]
fn the_decision_is_the_vectors_bytes() {
    let (cid, bytes) = encode(&decision()).expect("encodes");
    assert_eq!((cid.to_string(), hex(&bytes)), vector("decision"));
}

/// The coordinator's and the projector's tests run the same file.
#[test]
fn a_decision_is_read_in_the_one_form_that_every_program_reads() {
    let file = include_str!("../../../../tests/fixtures/graduation-decision-vectors.json");
    let vectors: Value = serde_json::from_str(file).expect("the vectors are JSON");
    for (list, reads) in [("accepted", true), ("narrow", true), ("refused", false)] {
        let vectors = vectors["decisions"][list].as_array().expect("vectors");
        assert!(!vectors.is_empty());
        for vector in vectors {
            let text = vector["decision"].as_str().expect("a text");
            let base64 = base64::engine::general_purpose::STANDARD;
            let bytes = base64.decode(text).expect("base64");
            let read = Decision::decode(&bytes);
            assert_eq!(read.is_ok(), reads, "{}: {read:?}", vector["what"]);
        }
    }
}

/// One variant for each changed author, reach, deadline and bundle: none is what was signed.
#[test]
fn a_decision_with_one_public_choice_changed_is_not_the_signed_one() {
    // The witness's signature domain is a later part's; any domain shows the binding.
    let domain = b"fixture:graduation-decision:";
    let witness = AgentKeypair::from_secret(&[9; 32]).expect("a keypair");
    let (signed_cid, bytes) = encode(&decision()).expect("encodes");
    let signature = SignatureEnvelope::sign_ed25519(&witness, domain, EPOCH, &bytes);
    assert_eq!(
        signature.check(domain, EPOCH, &bytes),
        SignatureCheck::Verified
    );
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
        let (cid, bytes) = encode(&changed).expect("encodes");
        assert_ne!(cid, signed_cid, "{what}");
        assert_eq!(
            signature.check(domain, EPOCH, &bytes),
            SignatureCheck::Invalid,
            "{what}"
        );
    }
}

#[test]
fn equal_evidence_in_another_order_is_the_same_bundle_and_another_salt_is_not() {
    let world = World::passing();
    let first = world.proposal();

    let mut reordered = World::passing();
    reordered.evidence.records.reverse();
    let again = reordered.evidence.records[0].clone();
    reordered.evidence.records.push(again);
    reordered.evidence.heads.reverse();
    let second = reordered.proposal();
    assert_eq!(second.bundle_bytes, first.bundle_bytes);
    assert_eq!(second.decision_bytes, first.decision_bytes);

    let mut salted = World::passing();
    salted.salt = [8; 32];
    assert_ne!(salted.proposal().bundle_cid, first.bundle_cid);
}

#[test]
fn a_proposals_addresses_are_of_its_canonical_bytes() {
    let proposal = World::passing().proposal();
    for (cid, bytes) in [
        (&proposal.bundle_cid, &proposal.bundle_bytes),
        (&proposal.decision_cid, &proposal.decision_bytes),
    ] {
        assert_eq!(*cid, BlobCid::compute(bytes));
        let read = elohim_epr::cbor::decode_strict(bytes).expect("canonical");
        assert_eq!(elohim_epr::cbor::encode(&read).expect("encodes"), *bytes);
    }
}
