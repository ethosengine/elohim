//! The judge over the real typed record that crossed from the sibling device (fbac5e8a8), a
//! re-signed copy of it, and one tamper per check. Every tamper starts from a record that verifies,
//! so each assertion fails if its check is missing (the record would verify instead).
use super::*;
use elohim_epr::AgentKeypair;
use elohim_epr_rea::atom_cid;

const TYPED: &str = include_str!("../../../tests/fixtures/produce-fbac5e8a8.folded.json");
const LEGACY: &str = include_str!("../../../tests/fixtures/legacy-cite-fbac5e8a8.folded.json");

/// The record as the sibling wrote it on its own device (the producer's figure).
const ORIGINAL: &str = "bafyreibixmazygouqpmcn3fkn7khrfwctcsughr55htaunuecc7j4c22ye";
const OUTPUT: &str = "bafyreiepmk3ibsexkx5fwmbtw5usa2y76olpeddovcdzs742qghc4spy4y";
const NOTE: &str = "bafyreigmbxcszrebjxy6ndkpks5qbf4oobezoj5mqqgo2jb2hua4ox6elq";
const METHOD: &str = "bafyreig5h5zjdp7iy7yha6qqpw5y4v33p4mw42rmw5kmqx2b4y5nxgfham";
const INPUT: &str = "bafyreieqm2oq3fkdejljrj2e3ksknwdy5tmjdn23dqyn7pdwcveskw6mrq";
const VIA: &str = "did:key:z6MkpZRhMwWJpv7HeZyArTUkbnG6DUyukQp18MxUs2fHVMZB";
const SIGNER: &str = "1fc315045b0ca83bc916e6d2881838df4d86852607cf6d9ede4f65e778f69077";

/// A fixture's event, checked against the folded CID it was saved with.
fn fixture(text: &str) -> FlowEvent {
    let value: serde_json::Value = serde_json::from_str(text).expect("fixture JSON");
    let record: FlowRecord = serde_json::from_value(value["record"].clone()).expect("record");
    assert_eq!(
        record.cid().expect("cid").to_string(),
        value["cid"].as_str().expect("cid field")
    );
    match record {
        FlowRecord::Event(event) => event,
        other => panic!("not an event: {other:?}"),
    }
}

fn slot<'a>(event: &'a FlowEvent, prefix: &str) -> &'a str {
    slots(event)
        .find_map(|slot| slot.strip_prefix(prefix))
        .expect("slot")
}

/// Replace the value of the one slot starting with `prefix`.
fn set_slot(event: &mut FlowEvent, prefix: &str, value: &str) {
    let position = event
        .classified_as
        .iter()
        .position(|slot| slot.starts_with(prefix))
        .expect("slot to set");
    event.classified_as[position] = format!("{prefix}{value}");
}

fn set_via(event: &mut FlowEvent, via: &str) {
    let last = event.classified_as.last_mut().expect("via slot");
    assert!(last.starts_with(VIA_SLOT));
    *last = format!("{VIA_SLOT}{via}");
}

fn b64() -> base64::engine::GeneralPurpose {
    base64::engine::general_purpose::STANDARD
}

fn note_of(event: &FlowEvent) -> SignedNote {
    let bytes = b64().decode(slot(event, BYTES_SLOT)).expect("note base64");
    SignedNote::deserialize(elohim_epr::cbor::decode_strict(&bytes).expect("note")).expect("note")
}

/// CBOR header of `major` with argument `len`, shortest form.
fn header(major: u8, len: usize, out: &mut Vec<u8>) {
    match len {
        0..=23 => out.push((major << 5) | len as u8),
        24..=0xff => out.extend([(major << 5) | 24, len as u8]),
        _ => {
            out.push((major << 5) | 25);
            out.extend(u16::try_from(len).expect("short").to_be_bytes());
        }
    }
}

/// The note in canonical DAG-CBOR (keys ordered by length, then bytes), with `extra` as one more
/// `name: 1` entry when given.
fn encode_note(
    epoch: u16,
    scheme: u16,
    key: &[u8],
    sig: &[u8],
    body: &[u8],
    extra: Option<&str>,
) -> Vec<u8> {
    encode_note_with(
        epoch,
        scheme,
        key,
        sig,
        body,
        extra.map(|name| (name, &[0x01][..])),
    )
}

/// The note in canonical DAG-CBOR, with `extra` as one more entry whose value is the given CBOR
/// bytes, placed where canonical key order puts it (so a refusal is never for the order alone).
fn encode_note_with(
    epoch: u16,
    scheme: u16,
    key: &[u8],
    sig: &[u8],
    body: &[u8],
    extra: Option<(&str, &[u8])>,
) -> Vec<u8> {
    let mut entries: Vec<(&str, Vec<u8>)> = Vec::new();
    for (name, bytes) in [("key", key), ("sig", sig), ("body", body)] {
        let mut value = Vec::new();
        header(2, bytes.len(), &mut value);
        value.extend(bytes);
        entries.push((name, value));
    }
    for (name, number) in [("epoch", epoch), ("scheme", scheme)] {
        let mut value = Vec::new();
        header(0, usize::from(number), &mut value);
        entries.push((name, value));
    }
    if let Some((name, value)) = extra {
        entries.push((name, value.to_vec()));
    }
    entries.sort_by(|(a, _), (b, _)| a.len().cmp(&b.len()).then(a.cmp(b)));
    let mut out = Vec::new();
    header(5, entries.len(), &mut out);
    for (name, value) in entries {
        header(3, name.len(), &mut out);
        out.extend(name.as_bytes());
        out.extend(value);
    }
    out
}

/// Put `note` on the record, and its CID in `env:derivationNote`, so a check past the CID check is
/// the one reached.
fn with_note(event: &mut FlowEvent, note: &[u8]) {
    set_slot(event, BYTES_SLOT, &b64().encode(note));
    set_slot(
        event,
        NOTE_SLOT,
        &elohim_epr::cid::compute_cid(note).to_string(),
    );
}

fn keypair(seed: u8) -> AgentKeypair {
    AgentKeypair::from_secret(&[seed; 32]).expect("keypair")
}

fn did_key(kp: &AgentKeypair) -> String {
    format!("did:key:{}", Multikey::ed25519(&kp.public_key_bytes()))
}

/// Replace the first occurrence of `from` in `bytes` with `to` (same length).
fn splice(bytes: &mut [u8], from: &[u8], to: &[u8]) {
    assert_eq!(from.len(), to.len());
    let at = bytes
        .windows(from.len())
        .position(|window| window == from)
        .expect("bytes to splice");
    bytes[at..at + to.len()].copy_from_slice(to);
}

/// The real record's body with `computedBy` and `env:agentId` naming `kp`, `edit` applied to the
/// body, signed by `kp` and folded from `via`.
fn resigned_with(
    kp: &AgentKeypair,
    via: &str,
    edit: impl FnOnce(&mut Vec<u8>, &mut FlowEvent),
) -> FlowEvent {
    let mut event = fixture(TYPED);
    let note = note_of(&event);
    let mut body = note.body.0;
    let agent = hex(&kp.public_key_bytes());
    splice(&mut body, SIGNER.as_bytes(), agent.as_bytes());
    edit(&mut body, &mut event);
    let envelope = SignatureEnvelope::sign_ed25519(kp, DERIVATION_DOMAIN, 2, &body);
    let bytes = encode_note(2, 0, &envelope.key, &envelope.sig, &body, None);
    with_note(&mut event, &bytes);
    set_slot(&mut event, AGENT_SLOT, &agent);
    set_via(&mut event, via);
    event
}

fn resigned(kp: &AgentKeypair, via: &str) -> FlowEvent {
    resigned_with(kp, via, |_, _| {})
}

fn refused(event: &FlowEvent, via: &str) -> String {
    match judge(event, via) {
        DerivationClaim::Refused(cause) => cause,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn verified(event: &FlowEvent, via: &str) -> VerifiedDerivation {
    match judge(event, via) {
        DerivationClaim::Verified(verified) => *verified,
        other => panic!("expected a verified derivation, got {other:?}"),
    }
}

fn assert_cause(event: &FlowEvent, via: &str, cause: &str) {
    let got = refused(event, via);
    assert!(got.starts_with(cause), "expected {cause}, got {got}");
}

#[test]
fn the_real_record_verifies_as_a_channel_claim() {
    let event = fixture(TYPED);
    let got = verified(&event, VIA);
    assert_eq!(got.corpus_verified, None);
    assert_eq!(got.produce, ORIGINAL);
    assert_eq!(got.output, OUTPUT);
    assert_eq!(got.note, NOTE);
    assert_eq!(got.method, METHOD);
    assert_eq!(got.input, INPUT);
    assert_eq!(got.input_form, "projected");
    assert_eq!(got.signer, format!("ed01{SIGNER}"));
    assert_eq!(got.signer_binding, SIGNER_IS_CHANNEL_CLAIM);
    assert_eq!(got.basis, "computed");
    assert!(got.deterministic);
    assert_eq!(
        got.result["commit"],
        "fbac5e8a8a0f47e61abee09f35d0693c9621cc80"
    );
}

#[test]
fn the_original_cid_is_the_folded_record_without_its_via() {
    let event = fixture(TYPED);
    assert_eq!(original_cid(&event, VIA).unwrap(), ORIGINAL);
    // The same rule the fold uses to know what it folded (eprfs-peer `folded_from`).
    let mut without = event.clone();
    without.classified_as.pop();
    assert_eq!(atom_cid(&without).unwrap().to_string(), ORIGINAL);
    // A record whose via is not the fold's last slot, or that carries two, is not the fold's.
    let mut early = event.clone();
    let via = early.classified_as.pop().unwrap();
    early.classified_as.insert(2, via);
    assert_cause(&early, VIA, "via-not-fold-added");
    let mut twice = event;
    twice.classified_as.insert(2, format!("{VIA_SLOT}{VIA}"));
    assert_cause(&twice, VIA, "via-not-fold-added");
}

#[test]
fn the_encoder_reproduces_the_real_note_byte_for_byte() {
    // The tampers below re-encode notes with this test encoder; it must be the stored form.
    let event = fixture(TYPED);
    let stored = b64().decode(slot(&event, BYTES_SLOT)).unwrap();
    let note = note_of(&event);
    assert_eq!(
        encode_note(
            note.epoch,
            note.scheme,
            &note.key.0,
            &note.sig.0,
            &note.body.0,
            None
        ),
        stored
    );
}

#[test]
fn a_legacy_verdict_claims_nothing() {
    assert_eq!(judge(&fixture(LEGACY), VIA), DerivationClaim::None);
}

#[test]
fn a_signer_that_is_the_device_key_is_bound_as_such() {
    let kp = keypair(7);
    let device = did_key(&kp);
    let got = verified(&resigned(&kp, &device), &device);
    assert_eq!(got.signer_binding, SIGNER_IS_DEVICE_KEY);
    assert_eq!(
        got.signer,
        hex(Multikey::ed25519(&kp.public_key_bytes()).as_bytes())
    );
    // The same signature folded from another device is a channel claim, not a refusal.
    let got = verified(&resigned(&kp, VIA), VIA);
    assert_eq!(got.signer_binding, SIGNER_IS_CHANNEL_CLAIM);
}

#[test]
fn the_agent_id_must_name_the_signer_exactly_once() {
    let mut other = fixture(TYPED);
    set_slot(&mut other, AGENT_SLOT, &hex(&keypair(9).public_key_bytes()));
    assert_cause(&other, VIA, "agent-id-not-signer");
    let mut upper = fixture(TYPED);
    set_slot(&mut upper, AGENT_SLOT, &SIGNER.to_ascii_uppercase());
    assert_cause(&upper, VIA, "agent-id-not-signer");
    let mut short = fixture(TYPED);
    set_slot(&mut short, AGENT_SLOT, "1fc3");
    assert_cause(&short, VIA, "agent-id-not-signer");
    let mut missing = fixture(TYPED);
    missing
        .classified_as
        .retain(|slot| !slot.starts_with(AGENT_SLOT));
    assert_cause(&missing, VIA, "agent-id-missing");
    let mut twice = fixture(TYPED);
    twice
        .classified_as
        .insert(2, format!("{AGENT_SLOT}{SIGNER}"));
    assert_cause(&twice, VIA, "agent-id-duplicated");
}

#[test]
fn a_cause_is_cut_to_a_bound_on_a_character() {
    let mut event = fixture(TYPED);
    set_slot(&mut event, AGENT_SLOT, &"\u{e9}".repeat(20_000));
    let cause = refused(&event, VIA);
    assert!(
        cause.starts_with("agent-id-not-signer: agentId \u{e9}"),
        "{cause}"
    );
    assert!(cause.ends_with("\u{e9}..."), "{cause}");
    assert_eq!(cause.chars().count(), 240);
}

#[test]
fn one_changed_result_byte_is_not_the_signed_output() {
    let mut event = fixture(TYPED);
    let mut result = b64().decode(slot(&event, RESULT_SLOT)).unwrap();
    // Still JSON: the commit's first hex digit `f` becomes `e`.
    splice(&mut result, b"\"fbac5e8a8", b"\"ebac5e8a8");
    serde_json::from_slice::<serde_json::Value>(&result).expect("still JSON");
    set_slot(&mut event, RESULT_SLOT, &b64().encode(&result));
    assert_cause(&event, VIA, "output-not-result");
}

#[test]
fn a_changed_body_or_signature_is_an_invalid_signature() {
    let event = fixture(TYPED);
    let note = note_of(&event);
    let mut body = note.body.0.clone();
    splice(&mut body, b"deterministic\xf5", b"deterministic\xf4");
    let mut changed = event.clone();
    with_note(
        &mut changed,
        &encode_note(2, 0, &note.key.0, &note.sig.0, &body, None),
    );
    assert_cause(&changed, VIA, "signature-invalid");
    let mut sig = note.sig.0.clone();
    sig[0] ^= 1;
    let mut forged = event;
    with_note(
        &mut forged,
        &encode_note(2, 0, &note.key.0, &sig, &note.body.0, None),
    );
    assert_cause(&forged, VIA, "signature-invalid");
}

#[test]
fn computed_by_must_name_the_signer() {
    let kp = keypair(7);
    let other = hex(&keypair(8).public_key_bytes());
    let event = resigned_with(&kp, VIA, |body, _| {
        let agent = hex(&kp.public_key_bytes());
        splice(body, agent.as_bytes(), other.as_bytes());
    });
    assert_cause(&event, VIA, "computed-by-not-signer");
}

#[test]
fn a_basis_other_than_computed_is_refused() {
    let kp = keypair(7);
    // `computed` (a text of 8) becomes an unknown basis of the same length.
    let event = resigned_with(&kp, VIA, |body, _| {
        splice(body, b"\x68computed", b"\x68assigned");
    });
    assert_cause(&event, VIA, "basis-not-computed");
}

#[test]
fn a_changed_note_method_or_input_slot_is_refused() {
    let mut note = fixture(TYPED);
    set_slot(&mut note, NOTE_SLOT, OUTPUT);
    assert_cause(&note, VIA, "note-cid-mismatch");
    let mut method = fixture(TYPED);
    set_slot(&mut method, METHOD_SLOT, INPUT);
    assert_cause(&method, VIA, "method-mismatch");
    let mut input = fixture(TYPED);
    set_slot(&mut input, INPUT_SLOT, METHOD);
    assert_cause(&input, VIA, "input-mismatch");
}

#[test]
fn a_changed_resource_is_not_the_signed_output() {
    let mut event = fixture(TYPED);
    event.resource = *BlobCid::compute(b"another output").as_cid();
    assert_cause(&event, VIA, "output-not-resource");
}

#[test]
fn a_result_that_is_not_json_is_refused_even_when_signed() {
    let kp = keypair(7);
    let bytes = b"not json".to_vec();
    let tree = result_tree(&bytes).unwrap();
    let event = resigned_with(&kp, VIA, |body, event| {
        // The body names CIDs as text (BlobCid's serde form), both the same length here.
        let signed = event.resource.to_string();
        splice(body, signed.as_bytes(), tree.to_string().as_bytes());
        event.resource = *tree.as_cid();
        set_slot(event, RESULT_SLOT, &b64().encode(&bytes));
    });
    assert_cause(&event, VIA, "result-not-json");
}

#[test]
fn every_typed_slot_is_required_exactly_once() {
    for prefix in TYPED_SLOTS {
        let mut missing = fixture(TYPED);
        missing
            .classified_as
            .retain(|slot| !slot.starts_with(prefix));
        let cause = refused(&missing, VIA);
        assert_eq!(
            cause,
            format!("slot-missing: {}", prefix.trim_end_matches('=')),
        );
        let mut twice = fixture(TYPED);
        let value = slot(&twice, prefix).to_string();
        twice.classified_as.insert(2, format!("{prefix}{value}"));
        let cause = refused(&twice, VIA);
        assert_eq!(
            cause,
            format!("slot-duplicated: {}", prefix.trim_end_matches('=')),
        );
    }
    // A record carrying any one slot is typed, whatever its verb: a Cite with all five is refused.
    let mut cite = fixture(TYPED);
    cite.action = ReaVerb::Cite;
    assert_cause(&cite, VIA, "not-produce");
    let mut legacy = fixture(LEGACY);
    let at = legacy.classified_as.len() - 1;
    legacy
        .classified_as
        .insert(at, format!("{METHOD_SLOT}{METHOD}"));
    assert!(refused(&legacy, VIA).starts_with("slot-missing: env:derivationInput"));
}

#[test]
fn an_unknown_epoch_or_scheme_is_held() {
    let event = fixture(TYPED);
    let note = note_of(&event);
    let mut epoch = event.clone();
    with_note(
        &mut epoch,
        &encode_note(3, 0, &note.key.0, &note.sig.0, &note.body.0, None),
    );
    assert_cause(&epoch, VIA, "held: note epoch 3");
    let mut scheme = event;
    with_note(
        &mut scheme,
        &encode_note(2, 1, &note.key.0, &note.sig.0, &note.body.0, None),
    );
    assert_cause(&scheme, VIA, "held: signature scheme 1");
}

/// The epoch is read before anything else: a frame of any other epoch is held whatever keys it
/// carries, since a newer writer's frame may legitimately carry fields this reader does not know.
#[test]
fn a_frame_of_another_epoch_is_held_whatever_keys_it_carries() {
    let event = fixture(TYPED);
    let note = note_of(&event);
    let mut newer = event;
    with_note(
        &mut newer,
        &encode_note(9, 0, &note.key.0, &note.sig.0, &note.body.0, Some("extra")),
    );
    assert_cause(&newer, VIA, "held: note epoch 9");
}

/// The frame sits outside the signature, so at the current epoch it has no `ext` namespace: a
/// frame-level `ext` is refused, never carried.
#[test]
fn a_frame_level_ext_at_the_current_epoch_is_refused() {
    let event = fixture(TYPED);
    let note = note_of(&event);
    let mut ext = event;
    with_note(
        &mut ext,
        &encode_note_with(
            DERIVATION_EPOCH,
            0,
            &note.key.0,
            &note.sig.0,
            &note.body.0,
            Some(("ext", &[0xa0])),
        ),
    );
    assert_cause(&ext, VIA, "note-undecodable");
}

/// A signed body that repeats a field is refused, even with a valid signature over it.
#[test]
fn a_signed_body_with_a_duplicated_field_is_refused() {
    let kp = keypair(7);
    let event = resigned_with(&kp, VIA, |body, _| {
        let name = b"computedBy";
        let at = body
            .windows(name.len())
            .position(|window| window == name)
            .expect("computedBy key")
            - 1;
        // The entry is the key's text header and bytes, then its text value.
        let value_at = at + 1 + name.len();
        let (value_len, value_header) = match body[value_at] {
            byte @ 0x60..=0x77 => (usize::from(byte - 0x60), 1),
            0x78 => (usize::from(body[value_at + 1]), 2),
            0x79 => (
                usize::from(u16::from_be_bytes([body[value_at + 1], body[value_at + 2]])),
                3,
            ),
            other => panic!("computedBy is not text: {other:#x}"),
        };
        let entry = body[at..value_at + value_header + value_len].to_vec();
        let end = value_at + value_header + value_len;
        body.splice(end..end, entry);
        match body[0] {
            byte @ 0xa0..=0xb6 => body[0] = byte + 1,
            other => panic!("body map header {other:#x} needs a wider count"),
        }
    });
    assert_cause(&event, VIA, "body-undecodable");
}

#[test]
fn an_unknown_note_field_or_bad_base64_is_refused() {
    let event = fixture(TYPED);
    let note = note_of(&event);
    let mut extra = event.clone();
    with_note(
        &mut extra,
        &encode_note(2, 0, &note.key.0, &note.sig.0, &note.body.0, Some("zzzzzz")),
    );
    assert_cause(&extra, VIA, "note-undecodable");
    let mut bad = event.clone();
    set_slot(&mut bad, BYTES_SLOT, "not base64!");
    assert_cause(&bad, VIA, "note-not-base64");
    let mut result = event;
    set_slot(&mut result, RESULT_SLOT, "not base64!");
    assert_cause(&result, VIA, "result-not-base64");
}

#[test]
fn corpus_binds_the_five_runs_to_the_verified_claim_and_exact_produce() {
    let kp = keypair(71);
    let via = did_key(&kp);
    let event = resigned_with(&kp, &via, |body, event| {
        set_slot(event, "env:project=", "eprfs-live-corpus");
        for link in [format!("env:carry={ORIGINAL}"), format!("env:grant={NOTE}")] {
            event.classified_as.insert(7, link);
        }
        let mut result = serde_json::json!({
            "v":1,"bytes":"key","full":true,"verdict":"pass","driver":"ab".repeat(32),
            "targets":{"flow_cites":1,"flow_scope":2,"live_manifest_integrity":1,"feedback_judge":1,"feedback_readings":2}
        });
        for field in [
            "project",
            "closure",
            "commit",
            "observedAt",
            "attestationId",
            "carry",
            "grant",
        ] {
            result[field] = slot(event, &format!("env:{field}=")).into();
        }
        let key = carried_key(carried_project("eprfs-live-corpus").unwrap(), &result).unwrap();
        let bytes = serde_json::to_vec(&result).unwrap();
        let output = result_tree(&bytes).unwrap();
        event.resource = *output.as_cid();
        set_slot(event, RESULT_SLOT, &b64().encode(bytes));
        set_slot(event, METHOD_SLOT, &key.method.to_string());
        set_slot(event, INPUT_SLOT, &key.input.cid().to_string());
        let record = DerivationRecord {
            key,
            output,
            computed_by: hex(&kp.public_key_bytes()),
            basis: DerivationBasis::Computed,
            deterministic: true,
            witness: Witness::Attestation {
                epr: EprRef::new("fixture"),
            },
        };
        *body = record.canonical_body().unwrap().to_vec();
    });
    let got = verified(&event, &via);
    assert_eq!(got.result["targets"]["flow_scope"], 2);
    assert_eq!(got.corpus_verified, Some(1));
    assert_ne!(got.produce, ORIGINAL);
    for name in [
        "project",
        "commit",
        "closure",
        "grant",
        "carry",
        "attestationId",
        "observedAt",
    ] {
        let mut changed = event.clone();
        set_slot(&mut changed, &format!("env:{name}="), "different");
        assert_cause(&changed, &via, "signed eprfs-live-corpus");
    }
    let mut changed = event;
    let mut result = got.result;
    result["targets"]["flow_scope"] = 3.into();
    set_slot(
        &mut changed,
        RESULT_SLOT,
        &b64().encode(serde_json::to_vec(&result).unwrap()),
    );
    assert_cause(&changed, &via, "output-not-result");
}

const MEASURE: &str = "measure-build-forecast";

/// A measure's row whose body, signed by `kp`, rests on `basis`; the row names grant [`NOTE`] and
/// carry [`ORIGINAL`], and its result names no view.
fn measured(kp: &AgentKeypair, via: &str, basis: DerivationBasis) -> FlowEvent {
    measured_in(kp, via, basis, MEASURE, &[])
}

/// [`measured`] for `project`, with each of `more` in the signed result.
fn measured_in(
    kp: &AgentKeypair,
    via: &str,
    basis: DerivationBasis,
    project: &str,
    more: &[(&str, serde_json::Value)],
) -> FlowEvent {
    resigned_with(kp, via, |body, event| {
        set_slot(event, "env:project=", project);
        for link in [format!("env:carry={ORIGINAL}"), format!("env:grant={NOTE}")] {
            event.classified_as.insert(7, link);
        }
        let mut result = serde_json::json!({
            "v":1,"bytes":"key","full":true,"verdict":"pass","driver":"ab".repeat(32),
            "targets":{"scenarios":1}
        });
        for field in [
            "project",
            "closure",
            "commit",
            "observedAt",
            "attestationId",
            "carry",
            "grant",
        ] {
            result[field] = slot(event, &format!("env:{field}=")).into();
        }
        for (name, value) in more {
            result[*name] = value.clone();
        }
        let key = carried_key(carried_project(project).unwrap(), &result).unwrap();
        let bytes = serde_json::to_vec(&result).unwrap();
        let output = result_tree(&bytes).unwrap();
        event.resource = *output.as_cid();
        set_slot(event, RESULT_SLOT, &b64().encode(bytes));
        set_slot(event, METHOD_SLOT, &key.method.to_string());
        set_slot(event, INPUT_SLOT, &key.input.cid().to_string());
        let record = DerivationRecord {
            key,
            output,
            computed_by: hex(&kp.public_key_bytes()),
            basis,
            deterministic: true,
            witness: Witness::Attestation {
                epr: EprRef::new("fixture"),
            },
        };
        *body = record.canonical_body().unwrap().to_vec();
    })
}

fn under(grant: &str) -> DerivationBasis {
    DerivationBasis::UnderGrant {
        grant: grant.into(),
    }
}

fn assert_no_grant(event: &FlowEvent, via: &str, cause: &str) {
    let got = judge_under_grant(event, via).unwrap().unwrap_err();
    assert!(got.starts_with(cause), "expected {cause}, got {got}");
}

#[test]
fn a_signed_grant_shows_only_when_it_is_the_rows_own() {
    let kp = keypair(71);
    let via = did_key(&kp);
    let event = measured(&kp, &via, under(NOTE));
    let got = judge_under_grant(&event, &via).unwrap().unwrap();
    assert_eq!(got.grant, NOTE);
    assert_eq!(got.carry, ORIGINAL);
    assert_eq!(got.signer, format!("ed01{}", hex(&kp.public_key_bytes())));
    // Whose key signed is said as for a derivation: the device's own, or one its channel names.
    assert_eq!(got.signer_binding, SIGNER_IS_DEVICE_KEY);
    let relayed = judge_under_grant(&measured(&kp, VIA, under(NOTE)), VIA);
    assert_eq!(
        relayed.unwrap().unwrap().signer_binding,
        SIGNER_IS_CHANNEL_CLAIM
    );
    // The one judge every reuse reader asks refuses it.
    assert_cause(&event, &via, "basis-not-computed");

    // The signed body names another grant than the row and its result do.
    let other = measured(&kp, &via, under(OUTPUT));
    assert_no_grant(&other, &via, "grant-mismatch");
    // The row's grant is changed after signing.
    let mut tampered = event.clone();
    set_slot(&mut tampered, "env:grant=", OUTPUT);
    assert_no_grant(&tampered, &via, "grant-mismatch");
    // Both are changed alike: the signed result still names the first grant.
    let mut both = other;
    set_slot(&mut both, "env:grant=", OUTPUT);
    assert_no_grant(&both, &via, "signed measure-build-forecast grant");
    for field in ["carry", "commit", "closure"] {
        let mut changed = event.clone();
        set_slot(&mut changed, &format!("env:{field}="), "different");
        assert!(
            judge_under_grant(&changed, &via).unwrap().is_err(),
            "{field}"
        );
    }
    let mut twice = event.clone();
    twice.classified_as.insert(7, format!("env:grant={NOTE}"));
    assert_no_grant(&twice, &via, "grant-missing");

    let note = note_of(&event);
    let mut sig = note.sig.0.clone();
    sig[0] ^= 1;
    let mut forged = event.clone();
    with_note(
        &mut forged,
        &encode_note(2, 0, &note.key.0, &sig, &note.body.0, None),
    );
    assert_no_grant(&forged, &via, "signature-invalid");
}

/// The key of [`measured`]'s run, as readers that predate `view` rebuild it.
const MEASURE_METHOD: &str = "bafyreicdqqvurvzu5l7bkua6atkywkf7cbq7kjf4wotp3yglcqszzfuxta";
const MEASURE_INPUT: &str = "bafyreid5c6p27ydpdbs27tmq5uetln7qgsx5fjbgqcmw4lhlrc6syy6ige";

#[test]
fn a_signed_view_is_shown_and_never_moves_the_key() {
    let kp = keypair(71);
    let via = did_key(&kp);
    let digest = "0f".repeat(32);
    for view in [None, Some(digest.clone())] {
        let named: Vec<_> = view
            .iter()
            .map(|view| ("view", view.clone().into()))
            .collect();
        let event = measured_in(&kp, &via, under(NOTE), MEASURE, &named);
        let got = judge_under_grant(&event, &via).unwrap().unwrap();
        assert_eq!(got.view, view);
        let printed = serde_json::to_value(&got).unwrap();
        assert_eq!(printed.get("view").is_some(), view.is_some());
        assert_eq!(slot(&event, METHOD_SLOT), MEASURE_METHOD);
        assert_eq!(slot(&event, INPUT_SLOT), MEASURE_INPUT);
    }
    for wrong in [digest.to_uppercase().into(), serde_json::Value::Null] {
        let event = measured_in(&kp, &via, under(NOTE), MEASURE, &[("view", wrong)]);
        assert_no_grant(&event, &via, "invalid measure-build-forecast view");
    }
    // Another view put in the result after signing is not the signed output.
    let named = [("view", digest.clone().into())];
    let mut changed = measured_in(&kp, &via, under(NOTE), MEASURE, &named);
    let result = b64().decode(slot(&changed, RESULT_SLOT)).unwrap();
    let result = String::from_utf8(result).unwrap();
    let result = result.replace(&digest, &"1f".repeat(32));
    set_slot(&mut changed, RESULT_SLOT, &b64().encode(result));
    assert_no_grant(&changed, &via, "output-not-result");
}

#[test]
fn a_household_is_shown_as_signed_and_a_later_one_is_refused() {
    const HOUSEHOLD: &str = "measure-household-peers";
    let kp = keypair(71);
    let via = did_key(&kp);
    let id = |letter: &str| format!("12D3KooW{}", letter.repeat(44));
    let peers = serde_json::json!({"peers":{"james":id("A"), "jessica":id("B")}});
    let view = ("view", serde_json::Value::from("0f".repeat(32)));
    let named = [("household", peers.clone()), view.clone()];
    let event = measured_in(&kp, &via, under(NOTE), HOUSEHOLD, &named);
    let got = judge_under_grant(&event, &via).unwrap().unwrap();
    assert_eq!(got.household, Some(peers));
    assert_cause(&event, &via, "basis-not-computed");

    // A record that names no household shows no grant for this project, and for another it is as before.
    let unnamed = measured_in(&kp, &via, under(NOTE), HOUSEHOLD, &[view]);
    assert_no_grant(&unnamed, &via, "invalid measure-household-peers household");
    let unseen = measured_in(&kp, &via, under(NOTE), HOUSEHOLD, &named[..1]);
    assert_no_grant(&unseen, &via, "invalid measure-household-peers view");
    let older = measured_in(&kp, &via, under(NOTE), MEASURE, &named);
    let got = judge_under_grant(&older, &via).unwrap().unwrap();
    assert_eq!(got.household, None);
    let printed = serde_json::to_value(&got).unwrap();
    assert!(printed.get("household").is_none());

    // Another peer put in the result after signing is not the signed output.
    let mut changed = event;
    let result = b64().decode(slot(&changed, RESULT_SLOT)).unwrap();
    let result = String::from_utf8(result).unwrap();
    let result = result.replace(&id("A"), &id("C"));
    set_slot(&mut changed, RESULT_SLOT, &b64().encode(result));
    assert_no_grant(&changed, &via, "output-not-result");
}

#[test]
fn a_measure_row_without_a_signed_grant_says_so() {
    let kp = keypair(71);
    let via = did_key(&kp);
    // Signed as computed, it shows no grant, and it is still no derivation to reuse.
    let computed = measured(&kp, &via, DerivationBasis::Computed);
    assert_no_grant(&computed, &via, "basis-not-under-grant");
    assert_cause(&computed, &via, "measure-not-reusable");

    let event = measured(&kp, &via, under(NOTE));
    let mut red = event.clone();
    set_slot(&mut red, "env:success=", "false");
    assert_no_grant(&red, &via, "success-mismatch");
    let mut untyped = event.clone();
    untyped.action = ReaVerb::Cite;
    untyped
        .classified_as
        .retain(|slot| !TYPED_SLOTS.iter().any(|prefix| slot.starts_with(prefix)));
    assert_no_grant(&untyped, &via, "slot-missing");
    // An untyped red claims no signature, so there is nothing to refuse.
    set_slot(&mut untyped, "env:success=", "false");
    assert_eq!(judge_under_grant(&untyped, &via), None);

    // Under a gate's name the field is absent, and the other judge still refuses the basis or name.
    let mut gate = event;
    set_slot(&mut gate, "env:project=", "eprfs");
    assert_eq!(judge_under_grant(&gate, &via), None);
    assert_cause(&gate, &via, "basis-not-computed");
}
