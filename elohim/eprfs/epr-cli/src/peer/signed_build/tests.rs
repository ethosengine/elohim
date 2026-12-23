//! The judge over brit's own frozen epoch-3 vector, and over a gate note signed here with one
//! tamper per check. Every tamper starts from a row that verifies, so each assertion fails if its
//! check is missing.
use super::*;
use elohim_epr::{signature::signing_transcript, AgentKeypair};
use elohim_epr_rea::{atom_cid, AgentRef, Magnitude, ReaVerb};
use serde_json::{json, Value};

/// brit's `brit-epr/tests/fixtures/frozen-v3` (c92bcf0e), byte for byte: the stored note, the exact
/// bytes it signed and the note's CID.
const FROZEN: &str = include_str!("../../../tests/fixtures/build-note-v3.json");
const FROZEN_PREIMAGE: &[u8] = include_bytes!("../../../tests/fixtures/build-note-v3.preimage.bin");
const FROZEN_CID: &str = include_str!("../../../tests/fixtures/build-note-v3.cid");

const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
const OTHER: &str = "76543210fedcba9876543210fedcba9876543210";

fn text(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn keypair(seed: u8) -> AgentKeypair {
    AgentKeypair::from_secret(&[seed; 32]).expect("keypair")
}

fn device() -> AgentKeypair {
    keypair(3)
}

fn via() -> String {
    format!(
        "did:key:{}",
        Multikey::ed25519(&device().public_key_bytes())
    )
}

/// A gate's note body, signed by `signer`, as `build put` stores it.
fn signed(signer: &AgentKeypair, change: impl FnOnce(&mut BuildBody)) -> Value {
    let frozen: BuildNote = serde_json::from_str(FROZEN).expect("frozen note");
    let mut body = BuildBody {
        step_name: "gate:eprfs".into(),
        built_at: "2026-12-23T05:00:01.987654321+00:00".into(),
        agent_id: hex(&signer.public_key_bytes()),
        ..frozen.body
    };
    change(&mut body);
    let (_, bytes) = BlobCid::encode_manifest(&body).expect("body");
    let envelope = SignatureEnvelope::sign_ed25519(signer, BUILD_DOMAIN, BUILD_EPOCH, &bytes);
    json!({
        "epoch": BUILD_EPOCH, "scheme": envelope.scheme, "key": envelope.key, "sig": envelope.sig,
        "body": body,
    })
}

fn cid_of(note: &Value) -> String {
    let note: BuildNote = serde_json::from_value(note.clone()).expect("note");
    BlobCid::encode_manifest(&note).expect("cid").0.to_string()
}

/// The row `emitGateVerdict` writes for that note: green, and with no `agentId`, as every row has
/// been since `build put` prints a bare CID.
fn row(note: &Value) -> FlowEvent {
    let slots = [
        "reason:verdict".to_string(),
        "measure:gate-verdict@1".into(),
        "env:project=eprfs".into(),
        "env:closure=closure-1".into(),
        format!("env:commit={COMMIT}"),
        "env:success=true".into(),
        "env:seconds=99".into(),
        format!("env:attestationId={}", cid_of(note)),
        format!("env:buildNote={}", text(note.to_string().as_bytes())),
        "env:observedAt=2026-12-23T05:00:01Z".into(),
        format!("via:{}", via()),
    ];
    FlowEvent {
        action: ReaVerb::Cite,
        provider: AgentRef("runner".into()),
        receiver: AgentRef("runner".into()),
        resource: atom_cid(&"verdict").expect("resource"),
        quantity: Magnitude::Count {
            value: 1.0,
            unit: "verdicts".into(),
        },
        process: None,
        in_scope_of: atom_cid(&"scope").expect("scope"),
        fulfills: vec![],
        satisfies: vec![],
        occurred_at: "2026-12-23T04:00:00Z".into(),
        classified_as: slots.into(),
    }
}

fn set(mut event: FlowEvent, name: &str, value: &str) -> FlowEvent {
    let prefix = format!("env:{name}=");
    let slot = event
        .classified_as
        .iter_mut()
        .find(|slot| slot.starts_with(&prefix))
        .expect("slot to set");
    *slot = format!("{prefix}{value}");
    event
}

fn without(mut event: FlowEvent, name: &str) -> FlowEvent {
    let prefix = format!("env:{name}=");
    event
        .classified_as
        .retain(|slot| !slot.starts_with(&prefix));
    event
}

fn with(mut event: FlowEvent, slot: &str) -> FlowEvent {
    let last = event.classified_as.len() - 1;
    event.classified_as.insert(last, slot.into());
    event
}

/// The row with its note replaced and nothing else, so the check under test is the one reached.
fn carrying(note: &Value) -> FlowEvent {
    let good = signed(&runner(), |_| {});
    set(row(&good), "buildNote", &text(note.to_string().as_bytes()))
}

fn runner() -> AgentKeypair {
    keypair(7)
}

fn verified(event: &FlowEvent) -> SignedBuild {
    match judge(event, &via()) {
        SignedBuildClaim::Verified(signed) => *signed,
        other => panic!("not verified: {other:?}"),
    }
}

#[track_caller]
fn refused(event: &FlowEvent, cause: &str) {
    match judge(event, &via()) {
        SignedBuildClaim::Refused(why) => assert!(why.starts_with(cause), "{cause}: {why}"),
        other => panic!("{cause}: not refused: {other:?}"),
    }
}

#[test]
fn brits_frozen_note_re_encodes_to_the_exact_bytes_it_signed() {
    let (note, signer, cid) = authentic(FROZEN.as_bytes()).expect("the frozen note verifies");
    let (_, body) = BlobCid::encode_manifest(&note.body).expect("body");
    assert_eq!(
        signing_transcript(BUILD_DOMAIN, 3, 0, signer.as_bytes(), &body).expect("transcript"),
        FROZEN_PREIMAGE
    );
    assert_eq!(cid, FROZEN_CID.trim());
}

#[test]
fn a_flipped_bit_anywhere_signed_is_refused() {
    let frozen: Value = serde_json::from_str(FROZEN).expect("frozen");
    let refuses = |change: &dyn Fn(&mut Value), cause: &str| {
        let mut note = frozen.clone();
        change(&mut note);
        let why = authentic(note.to_string().as_bytes()).err().expect(cause);
        assert!(why.starts_with(cause), "{cause}: {why}");
    };
    let flip = |value: &mut Value| *value = json!(value.as_u64().expect("byte") ^ 1);
    refuses(&|n| flip(&mut n["sig"][9]), "signature-invalid");
    refuses(
        &|n| flip(&mut n["body"]["outputCid"][20]),
        "signature-invalid",
    );
    refuses(
        &|n| flip(&mut n["body"]["buildDurationMs"]),
        "signature-invalid",
    );
    refuses(
        &|n| n["body"]["success"] = json!(false),
        "signature-invalid",
    );
    refuses(
        &|n| n["body"]["hardwareProfile"]["arch"] = json!("x86_65"),
        "signature-invalid",
    );
    refuses(&|n| flip(&mut n["key"][9]), "agent-id-not-signer");
    refuses(
        &|n| n["body"]["agentId"] = json!("ab"),
        "agent-id-not-signer",
    );
    // An unauthenticated name that is no key is not quoted at all.
    for name in ["x\nz6MkFake  green\u{1b}[2K".to_string(), "AB".repeat(32)] {
        let mut note = frozen.clone();
        note["body"]["agentId"] = json!(name);
        assert_eq!(
            authentic(note.to_string().as_bytes()).err().as_deref(),
            Some("agent-id-not-signer: the note's body names no Ed25519 key")
        );
    }
    // Bytes after a CID are not dropped in silence.
    for cid in ["outputCid", "manifestCid"] {
        refuses(
            &|n| n["body"][cid].as_array_mut().expect("bytes").push(json!(0)),
            "note-undecodable: bytes that are not the CID's own",
        );
    }
    refuses(&|n| n["ext"] = json!(1), "note-undecodable");
    refuses(&|n| n["body"]["ext"] = json!(1), "note-undecodable");
}

#[test]
fn a_gate_row_verifies_and_reports_the_signed_time_duration_and_signer() {
    let note = signed(&runner(), |_| {});
    let event = row(&note);
    let expected = SignedBuild {
        note: cid_of(&note),
        signer: format!("ed01{}", hex(&runner().public_key_bytes())),
        signer_binding: "self-named".into(),
        built_at: "2026-12-23T05:00:01.987654321+00:00".into(),
        // The signed duration, not the row's unsigned `env:seconds=99`.
        duration_ms: 1200,
        // Only a roster can say, and the judge has none.
        signer_read: None,
    };
    assert_eq!(verified(&event), expected);
    // A row that names its signer verifies too, when it names the right one.
    let agent = hex(&runner().public_key_bytes());
    assert_eq!(
        verified(&with(event, &format!("env:agentId={agent}"))),
        expected
    );
    assert_eq!(
        verified(&row(&signed(&device(), |_| {}))).signer_binding,
        SIGNER_IS_DEVICE_KEY
    );
}

#[test]
fn a_red_row_with_its_own_red_note_verifies() {
    let note = signed(&runner(), |body| body.success = false);
    verified(&set(row(&note), "success", "false"));
}

#[test]
fn a_signed_red_under_a_green_row_has_its_own_cause_whatever_else_differs() {
    let red = signed(&runner(), |body| body.success = false);
    refused(&row(&red), SIGNED_RED);
    for (name, value) in [
        ("commit", OTHER),
        ("observedAt", "2026-12-23T06:00:00Z"),
        ("attestationId", "bafyother"),
    ] {
        refused(&set(row(&red), name, value), SIGNED_RED);
    }
    // Anyone can sign a red with a fresh key, so the cause names the key that did.
    let SignedBuildClaim::Refused(cause) = judge(&row(&red), &via()) else {
        panic!("a signed red under a green row is refused");
    };
    let signer = red["body"]["agentId"].as_str().unwrap();
    assert!(
        cause.contains(&format!("signed by ed01{signer}")),
        "{cause}"
    );
    // It needs a signature that holds: an edited note is only an invalid one.
    let mut forged = signed(&runner(), |_| {});
    forged["body"]["success"] = json!(false);
    refused(&carrying(&forged), "signature-invalid");
    // The other way round, a stored green can never stand under a red row (a kept green).
    refused(
        &set(row(&signed(&runner(), |_| {})), "success", "false"),
        "success-mismatch",
    );
}

#[test]
fn a_note_for_another_run_is_refused_by_name() {
    let good = row(&signed(&runner(), |_| {}));
    verified(&good);
    refused(&set(good.clone(), "project", "doorway"), "step-mismatch");
    refused(
        &set(good.clone(), "closure", "closure-2"),
        "closure-mismatch",
    );
    refused(&set(good.clone(), "commit", OTHER), "commit-mismatch");
    refused(
        &set(good.clone(), "attestationId", "bafyother"),
        "note-cid-mismatch",
    );
    refused(
        &set(good.clone(), "observedAt", "2026-12-23T05:00:02Z"),
        "observed-at-mismatch",
    );
    refused(&set(good.clone(), "observedAt", "soon"), "time-unreadable");
    for name in ["attestationId", "observedAt"] {
        refused(
            &without(good.clone(), name),
            &format!("slot-missing: env:{name}"),
        );
    }
    refused(
        &with(good, &format!("env:agentId={}", "ab".repeat(32))),
        "agent-id-mismatch",
    );
}

#[test]
fn a_note_by_another_signer_verifies_as_that_signer_and_never_as_the_named_one() {
    let other = keypair(9);
    let event = row(&signed(&other, |_| {}));
    assert!(verified(&event)
        .signer
        .ends_with(&hex(&other.public_key_bytes())));
    refused(
        &with(
            event,
            &format!("env:agentId={}", hex(&runner().public_key_bytes())),
        ),
        "agent-id-mismatch",
    );
    // A body that names one key and is signed by another is nobody's.
    let named = signed(&other, |body| {
        body.agent_id = hex(&runner().public_key_bytes())
    });
    refused(&carrying(&named), "agent-id-not-signer");
}

#[test]
fn a_fresh_key_can_sign_a_flipped_row_so_only_the_device_key_names_the_device() {
    // The limit the module doc states: the sibling signed a red, and whoever relayed the row
    // replaced the note with a green of their own.
    let relay = keypair(11);
    let got = verified(&row(&signed(&relay, |_| {})));
    assert_eq!(got.signer_binding, "self-named");
    assert_ne!(
        got.signer,
        format!("ed01{}", hex(&device().public_key_bytes()))
    );
}

#[test]
fn a_cause_that_quotes_the_note_stays_on_one_printable_line() {
    let forged = "x\nz6MkFake  green  signed build note verified (device-key)\u{1b}[2K\u{202e}";
    let commit = |body: &mut BuildBody| body.commit = forged.into();
    let red = |body: &mut BuildBody| {
        body.commit = forged.into();
        body.success = false;
    };
    let mut unknown = signed(&runner(), |_| {});
    unknown[forged] = json!(1);
    for (event, cause) in [
        (row(&signed(&runner(), commit)), "commit-mismatch"),
        (row(&signed(&runner(), red)), SIGNED_RED),
        (carrying(&unknown), "note-undecodable"),
    ] {
        refused(&event, cause);
        let SignedBuildClaim::Refused(why) = judge(&event, &via()) else {
            unreachable!("refused above")
        };
        assert!(
            why.chars().all(|c| c == ' ' || c.is_ascii_graphic()),
            "{why:?}"
        );
        assert!(why.contains("z6MkFake"), "the cause still shows it: {why}");
    }
}

#[test]
fn a_cause_is_cut_to_a_bound_however_much_the_note_says() {
    let mut unknown = signed(&runner(), |_| {});
    unknown["\u{e9}".repeat(20_000)] = json!(1);
    let SignedBuildClaim::Refused(why) = judge(&carrying(&unknown), &via()) else {
        panic!("an unknown field is refused");
    };
    assert!(why.starts_with("note-undecodable: "), "{why}");
    assert!(why.len() <= 240 && why.ends_with("..."), "{}", why.len());
    // A cause that names a key, a commit and both words is not cut.
    let SignedBuildClaim::Refused(why) = judge(
        &row(&signed(&runner(), |body| body.success = false)),
        &via(),
    ) else {
        panic!("a signed red under a green row is refused");
    };
    assert!(why.ends_with("says it passed"), "{why}");
    // A time is short: a verified note cannot carry digits without end in its fraction.
    let built = format!("2026-12-23T05:00:01.{}+00:00", "9".repeat(20_000));
    let endless = signed(&runner(), |body| body.built_at = built);
    refused(&row(&endless), "time-unreadable");
}

#[test]
fn a_repeated_key_inside_the_hardware_profile_counts_by_its_last_value() {
    let good = signed(&runner(), |_| {});
    let with_profile = |first: &str, last: &str| {
        let profile = format!(r#"{{"arch":"{first}","arch":"{last}"}}"#);
        let text_of = good.to_string();
        let changed = text_of.replacen(r#"{"arch":"x86_64"}"#, &profile, 1);
        assert_ne!(changed, text_of);
        set(row(&good), "buildNote", &text(changed.as_bytes()))
    };
    verified(&with_profile("other", "x86_64"));
    refused(&with_profile("x86_64", "other"), "signature-invalid");
}

#[test]
fn another_epoch_or_scheme_is_held_and_never_refused_as_forged() {
    let with_field = |name: &str, value: Value| {
        let mut note = signed(&runner(), |_| {});
        note[name] = value;
        carrying(&note)
    };
    refused(&with_field("epoch", json!(2)), "held: note epoch 2");
    refused(&with_field("epoch", json!(4)), "held: note epoch 4");
    refused(&with_field("scheme", json!(1)), "held: signature scheme 1");
    // brit's first format has no epoch at all, and a newer frame may carry unknown fields.
    refused(&carrying(&json!({ "agentId": "ab" })), "held: note epoch 1");
    refused(
        &carrying(&json!({ "epoch": 9, "new": true })),
        "held: note epoch 9",
    );
}

#[test]
fn a_malformed_or_repeated_slot_is_refused_and_an_absent_one_is_no_claim() {
    let note = signed(&runner(), |_| {});
    let good = row(&note);
    assert_eq!(
        judge(&without(good.clone(), "buildNote"), &via()),
        SignedBuildClaim::None
    );
    let again = text(note.to_string().as_bytes());
    refused(
        &with(good.clone(), &format!("env:buildNote={again}")),
        "slot-duplicated: env:buildNote",
    );
    refused(
        &with(good.clone(), "env:commit=x"),
        "slot-duplicated: env:commit",
    );
    refused(
        &set(good.clone(), "buildNote", "a+b="),
        "note-not-base64url",
    );
    refused(
        &set(good.clone(), "buildNote", &text(b"not json")),
        "note-undecodable",
    );
    // A repeated key inside the note is refused, never "the last one stands".
    let twice = note.to_string().replacen('{', "{\"scheme\":0,", 1);
    refused(
        &set(good.clone(), "buildNote", &text(twice.as_bytes())),
        "note-undecodable",
    );
    assert_eq!(
        judge(&good, "device-b"),
        SignedBuildClaim::Refused("via-not-did-key: device-b".into())
    );
}
