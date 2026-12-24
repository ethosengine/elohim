//! Graduations (`attestation:derivation`): how one is projected, and which reaches have arrived.
//!
//! Contract: `genesis/docs/superpowers/specs/2026-12-23-graduation-verb-and-derivation-kind-contract.md`,
//! §6 (the entry and its projection) and §8 (nobody acts on one yet).
//!
//! Source of truth: Holochain DHT. A graduation widens the reach of one result. Only the revocation
//! of its decision ends it, in every entry that carries that decision and in whatever order the
//! entries arrive. A row is named by its entry's own hash, so two reaches of one output are two rows
//! and a signal that comes again changes nothing.
//!
//! The kind itself waits for the content DNA. Until then no such signal arrives.

use std::collections::HashSet;

use base64::Engine;
use diesel::prelude::*;
use holochain_client::CellInfo;
use holochain_types::prelude::{ActionHash, AgentPubKey, EntryHash};
use serde::Deserialize;
use serde_json::Value;

use crate::db::diesel_schema::attestations::dsl as t;
use crate::db::models::AttestationRow;
use crate::error::StorageError;
use crate::signals::ElohimContentSignal;
use crate::trust::stage::NetworkStage;

pub const KIND: &str = "attestation:derivation";

/// The contract's one switch (§8). It stays off until the steward turns it on.
const ACTIVATED: bool = false;

/// The reaches that a graduation gives.
const TARGETS: [&str; 5] = ["trusted", "familiar", "community", "public", "commons"];

const MAX_DECISION_TEXT: usize = 8192;
const MAX_SIGNATURES: usize = 64;

/// A signed decision: every field of epoch 1 (§6), and no other.
///
/// The native verb and the coordinator read the same table in their own crates. One file of
/// vectors holds the three to one form.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Decision {
    epoch: u16,
    author_agent: String,
    method_cid: String,
    input_form: String,
    input_cid: String,
    output_cid: String,
    bundle_cid: String,
    result_action: String,
    declaration_action: String,
    graduation_policy_action: String,
    witness_policy_action: String,
    space_action: String,
    target_reach: String,
    required_k: u32,
    #[expect(
        dead_code,
        reason = "read for its type; the integrity zome compares the times"
    )]
    read_at: u64,
    #[expect(
        dead_code,
        reason = "read for its type; the integrity zome compares the times"
    )]
    mint_by: u64,
}

impl Decision {
    /// Read a decision from the bytes that were signed.
    fn decode(bytes: &[u8]) -> Result<Self, &'static str> {
        let read = elohim_epr::cbor::decode_strict(bytes);
        let read = read.map_err(|_| "its decision is not canonical DAG-CBOR")?;
        let decision =
            Self::deserialize(read).map_err(|_| "its decision has not the fields of epoch 1")?;
        let cids = [
            &decision.method_cid,
            &decision.input_cid,
            &decision.output_cid,
            &decision.bundle_cid,
        ];
        let actions = [
            &decision.result_action,
            &decision.declaration_action,
            &decision.graduation_policy_action,
            &decision.witness_policy_action,
            &decision.space_action,
        ];
        if decision.epoch != 1 {
            Err("its decision is of an epoch this program does not know")
        } else if decision.required_k == 0 || !cids.into_iter().all(|text| is_cid(text)) {
            Err("its decision asks for nobody or names what is no CID")
        } else if public_key(&decision.author_agent).is_none()
            || !actions.into_iter().all(|text| is_action(text))
        {
            Err("its decision names what is no hash of its kind")
        } else if !["projected", "raw"].contains(&decision.input_form.as_str())
            || !TARGETS.contains(&decision.target_reach.as_str())
        {
            Err("its decision has another input form, or a reach that no graduation gives")
        } else {
            Ok(decision)
        }
    }
}

/// A decision as an entry carries it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Carried {
    decision: String,
    signatures: Vec<SignerSignature>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SignerSignature {
    signer: String,
    signature: String,
}

/// A decision as its witnesses signed it.
struct Signed {
    bytes: Vec<u8>,
    decision: Decision,
}

impl Signed {
    /// Read the decision in a graduation's `summary_metric`: first the signatures over the bytes as
    /// they are carried, then what the bytes say. Who the signers are is the integrity zome's check.
    fn read(metric: &Value) -> Result<Self, &'static str> {
        let base64 = |text: &str| base64::engine::general_purpose::STANDARD.decode(text).ok();
        let carried = Carried::deserialize(metric).map_err(|_| "it carries no signed decision")?;
        let bytes = Some(&carried.decision)
            .filter(|text| text.len() <= MAX_DECISION_TEXT)
            .and_then(|text| base64(text))
            .ok_or("its decision is not base64 of at most 8192")?;
        let signatures = &carried.signatures;
        if !(1..=MAX_SIGNATURES).contains(&signatures.len())
            || !signatures.is_sorted_by(|a, b| a.signer < b.signer)
        {
            return Err("its signatures are not 1 to 64, sorted by signer, each signer once");
        }
        let verifies = |one: &SignerSignature| {
            let signed = public_key(&one.signer).zip(base64(&one.signature));
            signed.is_some_and(|(signer, signature)| {
                elohim_epr::proof::verify(&signer, &bytes, &signature)
            })
        };
        if !signatures.iter().all(verifies) {
            return Err("a signature is not over its decision");
        }
        let decision = Decision::decode(&bytes)?;
        Ok(Self { bytes, decision })
    }
}

/// Whether `text` is the one spelling of a CIDv1. The parser takes several, and an older version;
/// version 1 prints in base32, which begins with `b`.
fn is_cid(text: &str) -> bool {
    let parsed = eprfs_core::BlobCid::parse(text);
    text.starts_with('b') && parsed.is_ok_and(|cid| cid.to_string() == text)
}

/// The hash parser panics on text that begins with a character of several bytes.
fn is_printed_hash(text: &str) -> bool {
    text.is_ascii() && text.len() == 53
}

fn is_action(text: &str) -> bool {
    is_printed_hash(text) && ActionHash::try_from(text).is_ok()
}

fn is_entry(text: &str) -> bool {
    is_printed_hash(text) && EntryHash::try_from(text).is_ok()
}

/// The Ed25519 key in the printed form of an agent key.
fn public_key(text: &str) -> Option<[u8; 32]> {
    let key = is_printed_hash(text)
        .then(|| AgentPubKey::try_from(text).ok())
        .flatten()?;
    key.get_raw_32().try_into().ok()
}

/// `row`, the common projection of `signal`, as a graduation's or as the revocation of one. An
/// entry that is neither gets no row; `Err` says why.
pub(super) fn graduation_row(
    signal: &ElohimContentSignal,
    row: AttestationRow,
) -> Result<AttestationRow, &'static str> {
    let entry = signal
        .entry_hash
        .clone()
        .ok_or("the signal has no entry hash")?;
    if row.parent_governance_action_cid.is_some() || row.vote_value.is_some() {
        return Err("a graduation is no vote");
    }
    let metadata: Value =
        serde_json::from_str(&signal.metadata_json).map_err(|_| "its metadata is not JSON")?;
    let metric = &metadata["evidence_json"]["summary_metric"];
    let revocation = &metadata["revocation"];
    let (decision, supersedes) = if revocation.is_null() {
        let Signed { bytes, decision } = Signed::read(metric)?;
        if decision.output_cid != row.subject_cid || decision.author_agent != row.issuer_cid {
            return Err("its decision is about another output or by another author");
        }
        (decision_cid(&bytes), None)
    } else {
        let (decision, superseded) = named_by(revocation)
            .ok_or("it revokes and does not name an entry, its action and its decision")?;
        (decision, Some(superseded))
    };
    Ok(AttestationRow {
        id: entry,
        // For looking rows up. Whoever acts on a graduation computes this from its bytes again.
        decision_cid: Some(decision),
        // A revocation is told from a graduation by this column.
        supersedes_cid: supersedes,
        ..row
    })
}

/// The address of a decision's bytes, which names the decision in a revocation.
fn decision_cid(bytes: &[u8]) -> String {
    eprfs_core::BlobCid::compute(bytes).to_string()
}

/// The decision and the entry that `revocation` names, if it names all three: the entry, the action
/// that created it and its decision. That the three belong to one issuance by this author is the
/// integrity rule's check (§6), which can fetch the action; this projection cannot.
fn named_by(revocation: &Value) -> Option<(String, String)> {
    let name = |field: &str, is_one: fn(&str) -> bool| {
        let text = revocation[field].as_str();
        text.filter(|text| is_one(text)).map(str::to_string)
    };
    name("supersedes_action", is_action)?;
    name("decision_cid", is_cid).zip(name("supersedes_cid", is_entry))
}

/// What a content DNA's properties say of its network. They are part of the DNA hash, so no other
/// network can say it. Other properties are read past: they are not this program's.
#[derive(Deserialize)]
struct NetworkProperties {
    #[serde(default)]
    graduation_fixture: bool,
}

/// Row 22: that graduations may be read here at all. While the switch is off, that is on a fixture
/// network only, so that nobody acts on one.
#[derive(Debug)]
pub struct MayRead(());

impl MayRead {
    /// Ask the network and this node. `content_cells` are the cells of the content role as the
    /// conductor reports them.
    ///
    /// The network's own mark has the authority. This node's declared stage can only narrow it: an
    /// operator can declare any stage, and cannot make a network a fixture. A mark that cannot be
    /// read is none.
    pub fn on(content_cells: &[CellInfo], stage: NetworkStage) -> Result<Self, StorageError> {
        let running = content_cells.iter().find_map(|cell| match cell {
            CellInfo::Provisioned(cell) => Some(cell.dna_modifiers.properties.bytes()),
            _ => None,
        });
        let is_fixture = running
            .and_then(|bytes| rmp_serde::from_slice::<NetworkProperties>(bytes).ok())
            .is_some_and(|properties| properties.graduation_fixture);
        if ACTIVATED || (is_fixture && stage == NetworkStage::Simulacra) {
            Ok(Self(()))
        } else {
            Err(StorageError::Internal(
                "not-activated: no graduation counts on this network yet".to_string(),
            ))
        }
    }
}

/// The reaches of the graduations that have arrived here, each once, without those whose revocation
/// has arrived too.
///
/// This is not the result's live reach. A projection cannot know that it is whole: a revocation may
/// exist that this node has not received. Whoever would act on a reach first reads the network
/// (contract, §8).
#[derive(Debug, PartialEq, Eq)]
pub struct ProjectedReaches {
    pub seen_so_far: Vec<String>,
}

/// What this projection has so far about the output `output_cid` of the result `result_action`.
pub fn projected_reaches(
    conn: &mut SqliteConnection,
    _: &MayRead,
    output_cid: &str,
    result_action: &str,
) -> Result<ProjectedReaches, StorageError> {
    let rows: Vec<AttestationRow> = t::attestations
        .filter(t::attestation_kind.eq(KIND))
        .filter(t::subject_cid.eq(output_cid))
        .order_by(t::id.asc())
        .select(AttestationRow::as_select())
        .load(conn)
        .map_err(|error| StorageError::Internal(format!("Failed to read graduations: {error}")))?;
    let (ending, given): (Vec<_>, Vec<_>) =
        rows.iter().partition(|row| row.supersedes_cid.is_some());
    let named = |row: &&AttestationRow| Some((row.issuer_cid.clone(), row.decision_cid.clone()?));
    let ended: HashSet<_> = ending.iter().filter_map(named).collect();
    let mut reaches = Vec::new();
    for row in given {
        let evidence: Value = serde_json::from_str(&row.evidence_json)?;
        let Ok(Signed { bytes, decision }) = Signed::read(&evidence["summary_metric"]) else {
            continue;
        };
        // By the bytes that were signed, whatever the row's columns say.
        let is_ended = ended.contains(&(decision.author_agent, decision_cid(&bytes)));
        let is_asked = decision.output_cid == output_cid && decision.result_action == result_action;
        if is_asked && !is_ended && !reaches.contains(&decision.target_reach) {
            reaches.push(decision.target_reach);
        }
    }
    Ok(ProjectedReaches {
        seen_so_far: reaches,
    })
}

#[cfg(test)]
mod tests {
    use diesel_migrations::{embed_migrations, EmbeddedMigrations, MigrationHarness};
    use holochain_types::prelude::{CellId, DnaHash, DnaModifiers, SerializedBytes, UnsafeBytes};

    use super::*;
    use crate::services::elohim_content_dispatcher::dispatch;

    const MIGRATIONS: EmbeddedMigrations = embed_migrations!("migrations");

    /// Made by the native verb's test and the coordinator's test, which hold it on their sides.
    const FIXTURE: &str =
        include_str!("../../../eprfs/epr-cli/tests/fixtures/graduation-passing-case.json");

    /// Decisions in every form that is read and that is not. The verb's and the coordinator's tests
    /// run the same file.
    const VECTORS: &str =
        include_str!("../../../eprfs/epr-cli/tests/fixtures/graduation-decision-vectors.json");

    fn setup() -> SqliteConnection {
        let mut conn = SqliteConnection::establish(":memory:").expect("in-memory DB");
        conn.run_pending_migrations(MIGRATIONS).expect("migrations");
        conn
    }

    fn fixture() -> Value {
        serde_json::from_str(FIXTURE).expect("the fixture is JSON")
    }

    fn text(value: &Value) -> String {
        value.as_str().expect("a text").to_string()
    }

    /// The signal of the minted entry called `name`.
    fn signal(name: &str) -> ElohimContentSignal {
        let minted = &fixture()["minted"][name];
        ElohimContentSignal {
            id: text(&minted["id"]),
            content_type: text(&minted["contentType"]),
            action_hash: text(&minted["actionHash"]),
            entry_hash: Some(text(&minted["entryHash"])),
            metadata_json: text(&minted["metadataJson"]),
            author_id: Some(text(&minted["authorId"])),
            action_author: Some(text(&minted["authorId"])),
            title: "Graduation".to_string(),
            description: String::new(),
            created_at: "2026-12-23T12:05:00Z".to_string(),
        }
    }

    /// The same signal with its metadata changed.
    fn changed(name: &str, change: impl Fn(&mut Value)) -> ElohimContentSignal {
        let mut signal = signal(name);
        let mut metadata = serde_json::from_str(&signal.metadata_json).expect("JSON");
        change(&mut metadata);
        signal.metadata_json = metadata.to_string();
        signal
    }

    fn live(conn: &mut SqliteConnection) -> Vec<String> {
        let signed = &fixture()["signed"];
        let (output, result) = (text(&signed["outputCid"]), text(&signed["resultAction"]));
        let given = projected_reaches(conn, &fixture_network(), &output, &result);
        given.expect("a query").seen_so_far
    }

    /// The content role's cells on a network whose DNA has `properties`.
    fn cells(properties: &Value) -> [CellInfo; 1] {
        let bytes = rmp_serde::to_vec_named(properties).expect("they encode");
        let id = CellId::new(
            DnaHash::from_raw_32(vec![1; 32]),
            AgentPubKey::from_raw_32(vec![2; 32]),
        );
        let modifiers = DnaModifiers {
            network_seed: String::new(),
            properties: SerializedBytes::from(UnsafeBytes::from(bytes)),
        };
        [CellInfo::new_provisioned(id, modifiers, "lamad".into())]
    }

    fn fixture_network() -> MayRead {
        let cells = cells(&serde_json::json!({ "graduation_fixture": true }));
        MayRead::on(&cells, NetworkStage::Simulacra).expect("a fixture network")
    }

    fn rows(conn: &mut SqliteConnection) -> Vec<AttestationRow> {
        let rows = t::attestations.order_by(t::id.asc());
        rows.select(AttestationRow::as_select())
            .load(conn)
            .expect("rows")
    }

    #[test]
    fn a_graduation_is_named_by_its_entry_and_anchored_by_its_action() {
        let mut conn = setup();
        for name in ["graduation", "again", "graduation"] {
            dispatch(&mut conn, &signal(name)).expect("projected");
        }
        // One decision in two entries is two rows, although `Content.id` is the same.
        assert_eq!(signal("again").id, signal("graduation").id);
        let rows = rows(&mut conn);
        assert_eq!(rows.len(), 2);
        let minted = |name: &str, hash: &str| text(&fixture()["minted"][name][hash]);
        for name in ["graduation", "again"] {
            let entry = minted(name, "entryHash");
            let row = rows.iter().find(|row| row.id == entry).expect("a row");
            assert_eq!(row.dht_anchor_hash, minted(name, "actionHash").as_bytes());
        }
        let row = &rows[0];
        assert_eq!(row.manifest_ref, "infrastructure");
        assert_eq!(row.subject_cid, text(&fixture()["signed"]["outputCid"]));
        assert_eq!(
            row.decision_cid,
            Some(text(&fixture()["signed"]["decisionCid"]))
        );
        assert_eq!(live(&mut conn), ["community"]);
    }

    #[test]
    fn one_revocation_ends_the_decision_in_every_order_and_for_good() {
        let orders: [&[&str]; 5] = [
            &["graduation", "revocation"],
            &["revocation", "graduation"],
            &["graduation", "revocation", "again"],
            &["again", "revocation", "graduation", "again"],
            &["revocation", "again"],
        ];
        for order in orders {
            let mut conn = setup();
            for _replayed in 0..2 {
                for name in order {
                    dispatch(&mut conn, &signal(name)).expect("projected");
                }
                assert!(live(&mut conn).is_empty(), "{order:?}");
            }
        }
    }

    #[test]
    fn a_revocation_by_someone_else_or_of_another_decision_ends_nothing() {
        let mut foreign = signal("revocation");
        foreign.author_id = Some("someone-else".to_string());
        foreign.action_author.clone_from(&foreign.author_id);
        let other = changed("revocation", |metadata| {
            let another = decision_cid(b"another decision");
            metadata["revocation"]["decision_cid"] = another.into();
        });
        for ending in [foreign, other] {
            let mut conn = setup();
            dispatch(&mut conn, &signal("graduation")).expect("projected");
            dispatch(&mut conn, &ending).expect("projected");
            assert_eq!(rows(&mut conn).len(), 2);
            assert_eq!(live(&mut conn), ["community"]);
        }
    }

    #[test]
    fn a_revocation_names_an_entry_an_action_and_a_decision_each_in_its_own_form() {
        let revocation = signal("revocation").metadata_json;
        let revocation: Value = serde_json::from_str(&revocation).expect("JSON");
        let revocation = &revocation["revocation"];
        assert!(named_by(revocation).is_some());
        for (name, another) in [
            ("supersedes_cid", "supersedes_action"),
            ("supersedes_action", "supersedes_cid"),
            ("decision_cid", "supersedes_cid"),
        ] {
            let mut wrong = revocation.clone();
            wrong[name] = revocation[another].clone();
            assert_eq!(named_by(&wrong), None, "{name}");
        }
    }

    #[test]
    fn a_revocation_ends_the_decision_that_was_signed_whatever_the_column_says() {
        let mut conn = setup();
        dispatch(&mut conn, &signal("graduation")).expect("projected");
        diesel::update(t::attestations)
            .set(t::decision_cid.eq(decision_cid(b"another decision")))
            .execute(&mut conn)
            .expect("changed");
        assert_eq!(live(&mut conn), ["community"]);
        dispatch(&mut conn, &signal("revocation")).expect("projected");
        assert!(live(&mut conn).is_empty());
    }

    #[test]
    fn an_entry_that_is_not_what_its_witnesses_signed_gets_no_row() {
        const METRIC: &str = "/evidence_json/summary_metric";
        let metric = |change: fn(&mut Value)| {
            changed("graduation", |metadata| {
                change(metadata.pointer_mut(METRIC).expect("a metric"));
            })
        };
        let mut no_entry = signal("graduation");
        no_entry.entry_hash = None;
        let mut another_author = signal("graduation");
        another_author.author_id = Some("someone-else".to_string());
        another_author
            .action_author
            .clone_from(&another_author.author_id);
        let nameless = |name: &str| {
            changed("revocation", |metadata| {
                metadata["revocation"][name] = Value::Null;
            })
        };
        let refused = [
            ("no entry hash", no_entry),
            ("another author", another_author),
            (
                "another output",
                changed("graduation", |metadata| {
                    metadata["subject_cid"] = "another".into();
                }),
            ),
            (
                "a vote",
                changed("graduation", |metadata| {
                    metadata["parent_governance_action_cid"] = "a proposal".into();
                }),
            ),
            (
                "no decision",
                metric(|metric| metric["decision"] = Value::Null),
            ),
            (
                "no signature",
                metric(|metric| metric["signatures"] = Value::Array(Vec::new())),
            ),
            (
                "another's signature",
                metric(|metric| {
                    metric["signatures"][0]["signature"] =
                        metric["signatures"][1]["signature"].clone();
                }),
            ),
            (
                "a signer that is no key",
                metric(|metric| {
                    metric["signatures"][0]["signer"] = "\u{e9}".into();
                }),
            ),
            ("a revocation without an entry", nameless("supersedes_cid")),
            (
                "a revocation without an action",
                nameless("supersedes_action"),
            ),
            ("a revocation without a decision", nameless("decision_cid")),
        ];
        for (what, signal) in refused {
            let mut conn = setup();
            dispatch(&mut conn, &signal).expect("left out, not an error");
            assert!(rows(&mut conn).is_empty(), "{what}");
        }
    }

    #[test]
    fn a_decision_is_read_in_the_one_form_that_every_program_reads() {
        let vectors: Value = serde_json::from_str(VECTORS).expect("the vectors are JSON");
        let (decisions, carried) = (&vectors["decisions"], &vectors["carried"]);
        let lists = [
            (&decisions["accepted"], true),
            // The other two read one to a narrow reach, to refuse it by its code. No row is one.
            (&decisions["narrow"], false),
            (&decisions["refused"], false),
            (&carried["refused"], false),
        ];
        for (list, reads) in lists {
            for vector in list.as_array().expect("vectors") {
                let mut metric = vector.clone();
                metric.as_object_mut().expect("a vector").remove("what");
                let read = Signed::read(&metric).map(|signed| signed.decision);
                assert_eq!(read.is_ok(), reads, "{}: {read:?}", vector["what"]);
            }
        }
        let many = carried["signatures"].as_array().expect("signatures");
        for (count, reads) in [(0, false), (1, true), (64, true), (65, false)] {
            let metric = serde_json::json!({
                "decision": carried["decision"],
                "signatures": many[..count],
            });
            assert_eq!(Signed::read(&metric).is_ok(), reads, "{count}");
        }
    }

    #[test]
    fn row_22_the_network_and_this_node_both_say_that_it_is_a_fixture() {
        let marked = serde_json::json!({ "graduation_fixture": true, "progenitor_pubkey": "a" });
        for stage in NetworkStage::ALL {
            let answer = MayRead::on(&cells(&marked), stage);
            assert_eq!(
                answer.is_ok(),
                stage == NetworkStage::Simulacra,
                "{stage:?}"
            );
        }
        // Without a mark that can be read, a stage alone opens nothing.
        let unmarked = [
            serde_json::json!({ "graduation_fixture": false }),
            serde_json::json!({ "progenitor_pubkey": "a" }),
            serde_json::json!({ "graduation_fixture": "true" }),
            serde_json::json!({ "graduation_fixture": 1 }),
            Value::Null,
        ];
        for properties in unmarked {
            for stage in NetworkStage::ALL {
                let answer = MayRead::on(&cells(&properties), stage);
                assert!(answer.is_err(), "{properties} {stage:?}");
            }
        }
        assert!(MayRead::on(&[], NetworkStage::Simulacra).is_err());
    }

    #[test]
    fn a_graduation_of_another_result_gives_this_one_nothing() {
        let mut conn = setup();
        dispatch(&mut conn, &signal("graduation")).expect("projected");
        let output = text(&fixture()["signed"]["outputCid"]);
        let given = projected_reaches(&mut conn, &fixture_network(), &output, "another");
        assert!(given.expect("a query").seen_so_far.is_empty());
    }
}
