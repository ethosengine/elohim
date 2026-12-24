//! The coordinator's rows on the bytes that the native verb's fixture people signed.
//!
//! The fixture is one file for three programs. `signed` is made by the verb's own test; this one
//! mints from it and holds `minted`; the projector's test in elohim-storage projects that.

use crate::attestation::ProvenAttestation;

use super::*;

mod doors;

const FIXTURE: &str =
    include_str!("../../../../../../../eprfs/epr-cli/tests/fixtures/graduation-passing-case.json");

/// Decisions in every form that is read and that is not. The verb's and the projector's tests run
/// the same file.
const VECTORS: &str = include_str!(
    "../../../../../../../eprfs/epr-cli/tests/fixtures/graduation-decision-vectors.json"
);

/// Dov's proposal, signed: what the coordinator is handed, and what it would read beside it.
struct Case {
    input: GraduateDerivationInput,
    /// The same decision with other witnesses' signatures.
    again: GraduateDerivationInput,
    author: AgentPubKey,
    policy: WitnessPolicy,
    read_at: u64,
    minted: serde_json::Value,
    decision_cid: String,
}

impl Case {
    fn passing() -> Self {
        let file: serde_json::Value = serde_json::from_str(FIXTURE).expect("the fixture is JSON");
        let signed = &file["signed"];
        let input =
            |name: &str| serde_json::from_value(signed[name].clone()).expect("a coordinator input");
        let policy = &signed["policy"];
        let seats = policy["seats"].as_array().expect("seats");
        let keys = |seat: &serde_json::Value| -> Vec<AgentPubKey> {
            let keys = seat.as_array().expect("keys").iter();
            keys.map(|key| key_of(key.as_str().expect("a key")))
                .collect()
        };
        Self {
            input: input("input"),
            again: input("again"),
            author: key_of(signed["author"].as_str().expect("an author")),
            policy: WitnessPolicy {
                space: ActionHash::try_from(policy["space"].as_str().expect("a space"))
                    .expect("an action hash"),
                seats: seats.iter().map(keys).collect(),
                quorum: u32::try_from(policy["quorum"].as_u64().expect("a quorum"))
                    .expect("a small one"),
                max_age_secs: policy["maxAgeSecs"].as_u64().expect("an age"),
            },
            read_at: signed["readAt"].as_u64().expect("a time"),
            minted: file["minted"].clone(),
            decision_cid: signed["decisionCid"].as_str().expect("a CID").to_string(),
        }
    }

    fn signed(&self) -> Signed {
        Signed::read(&self.input).expect("the fixture reads")
    }

    /// What the coordinator says when the result has `reach` and it is `later` seconds after the
    /// reading.
    fn check(&self, reach: &str, later: u64) -> Result<(), &'static str> {
        self.check_with(Ok(place(reach)), later, &verifies)
    }

    fn check_with(
        &self,
        reach: Result<usize, Refusal>,
        later: u64,
        verifies: &Verifies,
    ) -> Result<(), &'static str> {
        let signed = Signed::read(&self.input).map_err(|refusal| refusal.code)?;
        let now = self.read_at + later;
        let (author, policy) = (&self.author, &self.policy);
        check(&signed, author, policy, || reach, now, verifies).map_err(|refusal| refusal.code)
    }

    /// What the attestations `about` the output give this result.
    fn given(&self, about: &ProvenAttestations) -> Result<&'static str, &'static str> {
        let given = given_reach(about, &self.signed().decision, &verifies);
        given
            .map(|reach| REACHES[reach])
            .map_err(|refusal| refusal.code)
    }

    /// The decision's bytes with one change.
    fn rewrite(&mut self, change: impl Fn(&mut Vec<u8>)) {
        let mut bytes = from_base64(&self.input.decision).expect("base64");
        change(&mut bytes);
        self.input.decision = to_base64(&bytes);
    }

    /// The decision's target is `reach`, in canonical form.
    fn retarget(&mut self, reach: &str) {
        let written = |reach: &str| {
            let mut text = vec![0x60 + u8::try_from(reach.len()).expect("a short name")];
            text.extend(reach.as_bytes());
            text
        };
        self.rewrite(|bytes| splice(bytes, &written("community"), &written(reach)));
    }

    /// The number of the seat that `key` holds.
    fn seat_of(&self, key: &AgentPubKey) -> usize {
        let mut seats = self.policy.seats.iter();
        seats.position(|keys| keys.contains(key)).expect("a seat")
    }
}

/// The host's answer about the fixture's signatures, which the verb's test verified. They are over
/// the one decision; every other signature is wrong.
fn verifies(key: &AgentPubKey, raw: &[u8; 64], bytes: &[u8]) -> ExternResult<bool> {
    let case = Case::passing();
    let made = [&case.input, &case.again].map(|input| Signed::read(input).expect("it reads"));
    Ok(made.iter().any(|genuine| {
        let mut made = genuine.signatures.iter();
        genuine.bytes == bytes && made.any(|(signer, one)| signer == key && one == raw)
    }))
}

/// The host does not answer.
fn no_answer(_: &AgentPubKey, _: &[u8; 64], _: &[u8]) -> ExternResult<bool> {
    Err(wasm_error!(WasmErrorInner::Guest("no answer".to_string())))
}

fn place(reach: &str) -> usize {
    let mut reaches = REACHES.iter();
    reaches.position(|one| *one == reach).expect("a reach")
}

fn key_of(text: &str) -> AgentPubKey {
    agent_key(text).expect("an agent key")
}

/// An agent key that is nobody's in the fixture.
fn stranger(n: u8) -> AgentPubKey {
    AgentPubKey::from_raw_32(vec![n; 32])
}

fn some_action(n: u8) -> ActionHash {
    ActionHash::from_raw_32(vec![n; 32])
}

fn splice(bytes: &mut Vec<u8>, old: &[u8], new: &[u8]) {
    let at = bytes.windows(old.len()).position(|part| part == old);
    let at = at.expect("it is there");
    bytes.splice(at..at + old.len(), new.iter().copied());
}

fn to_base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for group in bytes.chunks(3) {
        let mut padded = [0u8; 4];
        padded[1..=group.len()].copy_from_slice(group);
        let bits = u32::from_be_bytes(padded);
        for place in 0..4 {
            let digit = DIGITS[(bits >> (18 - 6 * place)) as usize & 63];
            text.push(if place > group.len() {
                '='
            } else {
                digit.into()
            });
        }
    }
    text
}

/// The record of `content`, as `author` creates it at `time`, in seconds since 1970.
fn issued(content: &Content, author: &AgentPubKey, time: u64) -> Record {
    let bytes = SerializedBytes::try_from(content.clone()).expect("it encodes");
    let entry = Entry::App(AppEntryBytes::try_from(bytes).expect("it is small"));
    let time = i64::try_from(time).expect("a time");
    let public = AppEntryDef::new(EntryDefIndex(0), ZomeIndex(0), EntryVisibility::Public);
    let action = Action {
        header: ActionHeader {
            author: author.clone(),
            timestamp: Timestamp::from_micros(time * 1_000_000),
            action_seq: 7,
            prev_action: Some(some_action(6)),
        },
        data: ActionData::Create(CreateData {
            entry_type: EntryType::App(public),
            entry_hash: EntryHash::with_data_sync(&entry),
        }),
    };
    let hash = ActionHash::with_data_sync(&action);
    let action = ActionHashed::with_pre_hashed(action, hash);
    let signed = SignedActionHashed::with_presigned(action, Signature([0; 64]));
    Record::new(signed, RecordEntry::Present(entry))
}

#[test]
fn the_passing_case_is_accepted_and_minted_as_the_fixture_says() {
    let case = Case::passing();
    assert_eq!(case.check("intimate", 300), Ok(()));
    let signed = case.signed();
    assert_eq!(decision_cid(&signed.bytes), case.decision_cid);

    let author = case.author.to_string();
    let mint = |input: &GraduateDerivationInput, at: &str| {
        let issued = entry(input, &signed.decision).expect("an entry");
        attestation::content_of(&issued, None, &author, at).expect("content")
    };
    let graduation = mint(&case.input, "12:05");
    let again = mint(&case.again, "12:07");
    let record =
        |content: &Content, later: u64| issued(content, &case.author, case.read_at + later);
    let entry_of = |record: &Record| record.action().entry_hash().expect("an entry").to_string();

    let minted = record(&graduation, 300);
    let metadata = serde_json::from_str(&graduation.metadata_json).expect("JSON");
    let named = revoked(&metadata, Some(minted.action_address()));
    let (action, decision) = named.expect("a graduation");
    let block = serde_json::json!({
        "reason": "withdrawn",
        "revoked_at": "12:06",
        "supersedes_cid": entry_of(&minted),
        "supersedes_action": action,
        "decision_cid": decision,
    });
    let ending = IssueAttestationInput {
        metadata: serde_json::json!({}),
        ..entry(&case.input, &signed.decision).expect("an entry")
    };
    let ended = attestation::content_of(&ending, Some(block), &author, "12:06").expect("content");

    let held = |content: &Content, later: u64| {
        let record = record(content, later);
        serde_json::json!({
            "entryHash": entry_of(&record),
            "actionHash": record.action_address().to_string(),
            "id": content.id,
            "contentType": content.content_type,
            "authorId": content.author_id,
            "reach": content.reach,
            "metadataJson": content.metadata_json,
        })
    };
    let made = serde_json::json!({
        "graduation": held(&graduation, 300),
        "again": held(&again, 420),
        "revocation": held(&ended, 360),
    });
    assert_eq!(made, case.minted, "{made:#}");
}

/// The common fields of the contract's §6.
#[test]
fn the_envelope_is_the_one_of_the_contract() {
    let case = Case::passing();
    let decision = case.signed().decision;
    let issued = entry(&case.input, &decision).expect("an entry");
    let author = case.author.to_string();
    let content = attestation::content_of(&issued, None, &author, "now").expect("content");
    let metadata: serde_json::Value = serde_json::from_str(&content.metadata_json).expect("JSON");
    assert_eq!(content.content_type, KIND);
    assert_eq!(content.reach, "community");
    assert_eq!(content.author_id.as_deref(), Some(author.as_str()));
    // Nothing else: no parent, no vote, no time at which it lapses.
    let expected = serde_json::json!({
        "attestation_kind": KIND,
        "subject_kind": "computation",
        "subject_cid": decision.output_cid,
        "validation_method": "M-of-N-vote",
        "proof_evidence": { "class": "witness" },
        "evidence_json": { "summary_metric": serde_json::to_value(&case.input).expect("JSON") },
    });
    assert_eq!(metadata, expected);
}

#[test]
fn row_1_an_input_in_another_form_is_malformed() {
    type Change = fn(&mut Case);
    let changes: [(&str, Change); 14] = [
        ("no base64", |case| case.input.decision.insert(0, '!')),
        ("no signature", |case| case.input.signatures.clear()),
        ("one signer twice", |case| {
            let first = case.input.signatures[0].clone();
            case.input.signatures.insert(0, first);
        }),
        ("another order", |case| case.input.signatures.reverse()),
        ("another spelling of a key", |case| {
            let signer = &mut case.input.signatures[0].signer;
            let last = signer.pop().expect("a character");
            signer.push(if last == 'A' { 'B' } else { 'A' });
        }),
        ("a key that is not ASCII", |case| {
            case.input.signatures[0].signer = format!("{}u", "é".repeat(26));
        }),
        ("a short signature", |case| {
            case.input.signatures[0].signature = to_base64(&[1; 63]);
        }),
        ("something after it", |case| {
            case.rewrite(|bytes| bytes.push(0))
        }),
        ("an end too early", |case| {
            case.rewrite(|bytes| bytes.truncate(bytes.len() - 1));
        }),
        ("another epoch", |case| {
            case.rewrite(|bytes| splice(bytes, b"epoch\x01", b"epoch\x02"));
        }),
        ("a longer form of a number", |case| {
            case.rewrite(|bytes| splice(bytes, b"epoch\x01", b"epoch\x18\x01"));
        }),
        ("an input form that is none", |case| {
            case.rewrite(|bytes| splice(bytes, b"form\x63raw", b"form\x63row"));
        }),
        ("another spelling of an action", |case| {
            let result = case.signed().decision.result_action.to_string();
            let last = if result.ends_with('A') { "B" } else { "A" };
            let other = format!("{}{last}", &result[..result.len() - 1]);
            case.rewrite(|bytes| splice(bytes, result.as_bytes(), other.as_bytes()));
        }),
        ("a field with another name", |case| {
            case.rewrite(|bytes| splice(bytes, b"required_k", b"required_x"));
        }),
    ];
    for (what, change) in changes {
        let mut case = Case::passing();
        change(&mut case);
        assert_eq!(case.check("intimate", 0), Err("malformed-input"), "{what}");
    }
    let field = serde_json::json!({ "decision": "", "signatures": [], "space": "mine" });
    assert!(serde_json::from_value::<GraduateDerivationInput>(field).is_err());
}

/// The metadata of an entry that carries `metric`, without the vector's own name.
fn carrying(metric: &serde_json::Value) -> serde_json::Value {
    let mut metric = metric.clone();
    metric.as_object_mut().expect("a vector").remove("what");
    serde_json::json!({ "evidence_json": { "summary_metric": metric } })
}

#[test]
fn a_decision_is_read_in_the_one_form_that_every_program_reads() {
    let vectors: serde_json::Value = serde_json::from_str(VECTORS).expect("the vectors are JSON");
    let decisions = &vectors["decisions"];
    let carried = &vectors["carried"];
    let of = |list: &serde_json::Value| list.as_array().expect("vectors").clone();
    for vector in of(&decisions["accepted"]) {
        assert!(
            signed_in(&carrying(&vector)).is_some(),
            "{}",
            vector["what"]
        );
    }
    for list in [&decisions["refused"], &carried["refused"]] {
        for vector in of(list) {
            assert!(
                signed_in(&carrying(&vector)).is_none(),
                "{}",
                vector["what"]
            );
        }
    }
    // One to a narrow reach reads, so that the refusal can say `no-wider-reach`; it is no graduation.
    for vector in of(&decisions["narrow"]) {
        let bytes = from_base64(vector["decision"].as_str().expect("a text")).expect("base64");
        assert!(Decision::decode(&bytes).is_ok(), "{}", vector["what"]);
        assert!(
            signed_in(&carrying(&vector)).is_none(),
            "{}",
            vector["what"]
        );
    }
    let many = of(&carried["signatures"]);
    for (count, reads) in [(0, false), (1, true), (64, true), (65, false)] {
        let metric = serde_json::json!({
            "decision": carried["decision"],
            "signatures": many[..count],
        });
        assert_eq!(signed_in(&carrying(&metric)).is_some(), reads, "{count}");
    }
}

#[test]
fn rows_4_and_16_a_policy_of_another_space_or_without_a_majority_is_refused() {
    type Change = fn(&mut WitnessPolicy);
    let changes: [(&str, Change); 5] = [
        ("policy-invalid", |policy| policy.space = some_action(9)),
        ("policy-invalid", |policy| policy.quorum = 4),
        ("policy-invalid", |policy| {
            policy.seats.extend((100..200).map(|n| vec![stranger(n)]));
            policy.quorum = 65;
        }),
        // Two of four.
        ("witness-policy-weak", |policy| {
            policy.seats.push(vec![stranger(9)])
        }),
        // Two seats, one key.
        ("witness-policy-weak", |policy| {
            policy.seats[2] = policy.seats[0].clone();
        }),
    ];
    for (code, change) in changes {
        let mut case = Case::passing();
        change(&mut case.policy);
        assert_eq!(case.check("intimate", 0), Err(code));
    }
}

#[test]
fn row_5_a_second_mint_and_a_narrow_target_widen_nothing() {
    let mut case = Case::passing();
    for reach in ["community", "public", "commons"] {
        assert_eq!(case.check(reach, 0), Err("no-wider-reach"), "{reach}");
    }
    // Wider than `private`, and still below every reach that a graduation gives.
    case.retarget("intimate");
    assert_eq!(case.check("private", 0), Err("no-wider-reach"));
    // That needs no reading. Whether another target is wider does.
    let unread = || Err(Refusal::new("unmeasured", ""));
    let answer = case.check_with(unread(), 0, &verifies);
    assert_eq!(answer, Err("no-wider-reach"));
    let answer = Case::passing().check_with(unread(), 0, &verifies);
    assert_eq!(answer, Err("unmeasured"));
}

/// The result's own record gives a reach also after a delete; one that cannot be read gives none.
#[test]
fn row_5_the_results_own_record_is_read_or_nothing_is_measured() {
    let case = Case::passing();
    let decision = case.signed().decision;
    let envelope = entry(&case.input, &decision).expect("an entry");
    let author = case.author.to_string();
    let content = attestation::content_of(&envelope, None, &author, "now").expect("content");
    let details = |reach: &str| {
        let content = Content {
            reach: reach.to_string(),
            ..content.clone()
        };
        RecordDetails {
            record: issued(&content, &case.author, case.read_at),
            validation_status: ValidationStatus::Valid,
            deletes: Vec::new(),
            updates: Vec::new(),
        }
    };
    let read = |details| reach_of(Some(Details::Record(details)));
    assert_eq!(read(details("trusted")), Some(place("trusted")));
    assert_eq!(read(details("")), Some(place("self")));

    let mut deleted = details("trusted");
    let delete = issued(&content, &stranger(9), case.read_at);
    deleted.deletes.push(delete.signed_action().clone());
    assert_eq!(read(deleted), Some(place("trusted")));

    let mut rejected = details("trusted");
    rejected.validation_status = ValidationStatus::Rejected;
    let mut bodiless = details("trusted");
    bodiless.record.entry = RecordEntry::NotStored;
    for unread in [rejected, bodiless, details("everyone")] {
        assert_eq!(read(unread), None);
    }
    assert_eq!(reach_of(None), None);
}

#[test]
fn row_17_a_signer_without_a_seat_and_the_author_are_refused() {
    let mut case = Case::passing();
    let second = case.signed().signatures[1].0.clone();
    let seat = case.seat_of(&second);
    case.policy.seats[seat] = vec![stranger(9)];
    assert_eq!(case.check("intimate", 0), Err("witness-ineligible"));

    // The first signer has a seat, and is the author too.
    let mut case = Case::passing();
    let first = case.signed().signatures[0].0.to_string();
    let author = case.author.to_string();
    case.rewrite(|bytes| splice(bytes, author.as_bytes(), first.as_bytes()));
    assert_eq!(case.check("intimate", 0), Err("witness-ineligible"));
}

#[test]
fn row_18_seats_are_counted_and_not_signatures() {
    let mut case = Case::passing();
    case.input.signatures.pop();
    assert_eq!(case.check("intimate", 0), Err("witness-quorum-unmet"));

    let mut case = Case::passing();
    let signers = case.signed().signatures.into_iter().map(|(key, _)| key);
    case.policy.seats = vec![signers.collect(), vec![stranger(8)], vec![stranger(9)]];
    assert_eq!(case.check("intimate", 0), Err("witness-quorum-unmet"));
}

#[test]
fn row_19_what_was_signed_is_what_is_minted_and_by_its_author() {
    // The target is widened after signing.
    let mut case = Case::passing();
    case.retarget("commons");
    assert_eq!(case.check("intimate", 0), Err("decision-mismatch"));

    // Whether it was signed cannot be checked, which is no answer about the signature.
    let answer = Case::passing().check_with(Ok(place("intimate")), 0, &no_answer);
    assert_eq!(answer, Err("unmeasured"));

    // Another steward mints it.
    let mut case = Case::passing();
    case.author = stranger(9);
    assert_eq!(case.check("intimate", 0), Err("decision-mismatch"));

    // Its time to mint is not the one the policy allows.
    let mut case = Case::passing();
    case.policy.max_age_secs += 60;
    assert_eq!(case.check("intimate", 0), Err("decision-mismatch"));
}

#[test]
fn row_20_it_is_minted_between_its_reading_and_its_end() {
    let mut case = Case::passing();
    let end = case.policy.max_age_secs;
    assert_eq!(case.check("intimate", 0), Ok(()));
    assert_eq!(case.check("intimate", end), Ok(()));
    assert_eq!(case.check("intimate", end + 1), Err("decision-stale"));
    case.read_at -= 1;
    assert_eq!(case.check("intimate", 0), Err("decision-stale"));
}

#[test]
fn row_21_there_is_one_door_for_this_kind() {
    let case = Case::passing();
    let offered = entry(&case.input, &case.signed().decision).expect("an entry");
    let refused = attestation::issue_attestation(offered).expect_err("another door");
    assert!(refused.to_string().contains("wrong-door"), "{refused}");
    assert!(not_issued_here("attestation:device-health").is_ok());

    for (kind, into) in [
        (KIND, None),
        (KIND, Some("concept")),
        ("concept", Some(KIND)),
    ] {
        let refused = not_updated(kind, into).expect_err("an update");
        assert_eq!(refused.code, "wrong-door");
    }
    assert!(not_updated("concept", None).is_ok());
}

#[test]
fn row_22_no_network_writes_one_while_the_switch_is_off() {
    let fixture = |graduation_fixture| {
        SerializedBytes::try_from(FixtureProperties { graduation_fixture }).expect("they encode")
    };
    let none = SerializedBytes::try_from(()).expect("they encode");
    for properties in [none, fixture(false)] {
        let refused = may_graduate(ACTIVATED, &properties).expect_err("the switch is off");
        assert_eq!(refused.code, "not-activated");
        assert!(refused.at.contains("whose a key is"), "{}", refused.at);
    }
    // A fixture network gets past the switch, and to whether its DNA knows the kind.
    let answer = may_graduate(ACTIVATED, &fixture(true));
    assert_eq!(
        answer.is_ok(),
        ATTESTATION_KINDS.contains(&KIND),
        "{answer:?}"
    );
}

/// One attestation about the output, as this conductor proves it.
fn row(minted: &serde_json::Value) -> ProvenAttestation {
    let text = |field: &str| minted[field].as_str().expect("a text").to_string();
    ProvenAttestation {
        cid: String::new(),
        content_id: text("id"),
        attestation_kind: text("contentType"),
        issuer_cid: text("authorId"),
        title: String::new(),
        description: String::new(),
        metadata_json: text("metadataJson"),
        issued_seq: 0,
        withdrawn: false,
        newer_unread: false,
    }
}

/// Whole: every entry about the output was proven.
fn whole<const N: usize>(attestations: [ProvenAttestation; N]) -> ProvenAttestations {
    ProvenAttestations {
        attestations: attestations.into(),
        unproven: 0,
    }
}

/// `row` with one change to what it says.
fn changed(
    row: ProvenAttestation,
    change: impl FnOnce(&mut serde_json::Value),
) -> ProvenAttestation {
    let mut metadata = serde_json::from_str(&row.metadata_json).expect("JSON");
    change(&mut metadata);
    ProvenAttestation {
        metadata_json: metadata.to_string(),
        ..row
    }
}

#[test]
fn a_revocation_ends_its_decision_in_every_entry_and_a_delete_ends_nothing() {
    let case = Case::passing();
    let named = |name: &'static str| move || row(&Case::passing().minted[name]);
    let [graduation, again, revocation] = ["graduation", "again", "revocation"].map(named);

    assert_eq!(case.given(&whole([])), Ok("private"));
    assert_eq!(case.given(&whole([graduation()])), Ok("community"));
    let withdrawn = ProvenAttestation {
        withdrawn: true,
        ..graduation()
    };
    assert_eq!(case.given(&whole([withdrawn])), Ok("community"));
    for rows in [
        [graduation(), revocation(), again()],
        [revocation(), again(), graduation()],
    ] {
        assert_eq!(case.given(&whole(rows)), Ok("private"));
    }

    // A revocation by someone else ends nothing, and neither does one that does not name all three.
    let foreign = ProvenAttestation {
        issuer_cid: stranger(9).to_string(),
        ..revocation()
    };
    assert_eq!(case.given(&whole([graduation(), foreign])), Ok("community"));
    for name in ["supersedes_cid", "supersedes_action", "decision_cid"] {
        let nameless = changed(revocation(), |metadata| {
            metadata["revocation"][name] = serde_json::Value::Null;
        });
        let given = case.given(&whole([graduation(), nameless]));
        assert_eq!(given, Ok("community"), "{name}");
    }
}

#[test]
fn only_a_decision_that_its_witnesses_signed_for_this_result_gives_a_reach() {
    let case = Case::passing();
    let graduation = || row(&case.minted["graduation"]);
    let mut decision = case.signed().decision;
    decision.result_action = some_action(9);
    let about = whole([graduation()]);
    assert_eq!(given_reach(&about, &decision, &verifies), Ok(0));

    let another_kind = ProvenAttestation {
        attestation_kind: "attestation:device-health".to_string(),
        ..graduation()
    };
    let another_issuer = ProvenAttestation {
        issuer_cid: stranger(9).to_string(),
        ..graduation()
    };
    // The first signature stands beside the second signer's name.
    let wrong = changed(graduation(), |metadata| {
        let signatures = &mut metadata["evidence_json"]["summary_metric"]["signatures"];
        signatures[1]["signature"] = signatures[0]["signature"].clone();
    });
    for (what, row) in [
        ("another kind", another_kind),
        ("another issuer", another_issuer),
        ("a wrong signature", wrong),
    ] {
        assert_eq!(case.given(&whole([row])), Ok("private"), "{what}");
    }
    // A check that failed is no answer about the signature.
    let answer = given_reach(&whole([graduation()]), &case.signed().decision, &no_answer);
    assert_eq!(answer.expect_err("no answer").code, "unmeasured");
}

#[test]
fn an_answer_in_doubt_is_not_measured() {
    let case = Case::passing();
    let graduation = || row(&case.minted["graduation"]);
    // The graduation itself did not arrive, or its revocation did not: the walk says that something
    // is missing, and not what.
    let missing = |about: ProvenAttestations| ProvenAttestations {
        unproven: 1,
        ..about
    };
    assert_eq!(case.given(&missing(whole([]))), Err("unmeasured"));
    let known = missing(whole([graduation()]));
    assert_eq!(case.given(&known), Err("unmeasured"));

    // Its issuer has a later act that was not read, known here by a graduation or by another kind.
    let mut later = graduation();
    later.newer_unread = true;
    let another_kind = ProvenAttestation {
        attestation_kind: "attestation:device-health".to_string(),
        newer_unread: true,
        ..graduation()
    };
    for row in [later, another_kind] {
        assert_eq!(case.given(&whole([row])), Err("unmeasured"));
    }
}

#[test]
fn only_a_graduation_that_its_issuer_created_is_revoked_as_one() {
    let case = Case::passing();
    let metadata = |name: &str| -> serde_json::Value {
        let text = case.minted[name]["metadataJson"].as_str().expect("a text");
        serde_json::from_str(text).expect("JSON")
    };
    let action = some_action(5);
    assert!(revoked(&metadata("graduation"), Some(&action)).is_ok());
    assert!(revoked(&metadata("graduation"), None).is_err());
    assert!(revoked(&metadata("revocation"), Some(&action)).is_err());
}

#[test]
fn base64_has_one_spelling() {
    for bytes in [&b""[..], b"a", b"ab", b"abc", &[0xff; 64]] {
        assert_eq!(from_base64(&to_base64(bytes)).as_deref(), Some(bytes));
    }
    for wrong in ["YQ", "YR==", "YQ=", "Y===", "YQ==YQ==", "Y Q=", "_w=="] {
        assert_eq!(from_base64(wrong), None, "{wrong}");
    }
}
