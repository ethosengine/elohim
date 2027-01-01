//! Each rule of the record, broken one at a time. Keys are throwaway files; no store is read.

use super::*;
use serde_json::{json, Value};

const NOW: u64 = 1_800_000_000_000;

fn key(dir: &tempfile::TempDir, name: &str) -> DeviceKey {
    DeviceKey::load_or_generate(&dir.path().join(name).join("ed25519.seed")).expect("test key")
}

fn row(project: &str) -> Row {
    Row {
        event: "bafy-event".into(),
        project: project.into(),
        commit: "a".repeat(40),
        git_ref: "refs/heads/self/x".into(),
        closure: "c".repeat(64),
    }
}

/// A device's key, and a record it signed of two rows that holds from `NOW` for a second.
fn signed() -> (tempfile::TempDir, DeviceKey, Value) {
    let dir = tempfile::tempdir().expect("temp dir");
    let key = key(&dir, "device");
    let rows = vec![row("eprfs"), row("doorway")];
    let record = sign(&key, rows, NOW, NOW + 1000).expect("signs");
    let value = serde_json::to_value(record).expect("JSON");
    (dir, key, value)
}

fn read_at(value: &Value, key: &DeviceKey, now: u64) -> Result<Record, Refusal> {
    let expected = Multikey::ed25519(&key.public_key_bytes());
    verify(value.to_string().as_bytes(), &key.did_key(), &expected, now)
}

fn refusal(value: &Value, key: &DeviceKey) -> Refusal {
    read_at(value, key, NOW).expect_err("refused")
}

fn names(value: &Value) -> Vec<&str> {
    let object = value.as_object().expect("an object");
    let mut names: Vec<_> = object.keys().map(String::as_str).collect();
    names.sort_unstable();
    names
}

#[test]
fn a_signed_record_verifies_and_holds_only_the_agreed_fields() {
    let (_dir, key, value) = signed();
    let record = read_at(&value, &key, NOW).expect("verifies");
    assert_eq!(record.misses, [row("eprfs"), row("doorway")]);
    assert_eq!(
        names(&value),
        ["device", "epoch", "head", "misses", "sig", "type"]
    );
    assert_eq!(
        names(&value["head"]),
        ["count", "expiresAtMs", "issuedAtMs", "rows"]
    );
    assert_eq!(
        names(&value["misses"][0]),
        ["closure", "commit", "event", "project", "ref"]
    );
}

#[test]
fn an_empty_list_is_signed_as_empty() {
    let dir = tempfile::tempdir().expect("temp dir");
    let key = key(&dir, "device");
    let record = sign(&key, Vec::new(), NOW, NOW + 1000).expect("signs");
    let value = serde_json::to_value(record).expect("JSON");
    let read = read_at(&value, &key, NOW).expect("verifies");
    assert!(read.misses.is_empty());
}

#[test]
fn a_changed_row_is_refused_in_every_field() {
    let (_dir, key, value) = signed();
    for field in ["event", "project", "commit", "ref", "closure"] {
        let mut changed = value.clone();
        changed["misses"][1][field] = json!("other");
        assert_eq!(refusal(&changed, &key), Refusal::RowChanged, "{field}");
    }
}

#[test]
fn an_added_or_a_removed_row_is_refused() {
    let (_dir, key, value) = signed();
    let mut added = value.clone();
    let extra = added["misses"][0].clone();
    added["misses"].as_array_mut().expect("rows").push(extra);
    assert_eq!(
        refusal(&added, &key),
        Refusal::RowsAddedOrRemoved { signed: 2, held: 3 }
    );
    let mut removed = value;
    removed["misses"].as_array_mut().expect("rows").pop();
    assert_eq!(
        refusal(&removed, &key),
        Refusal::RowsAddedOrRemoved { signed: 2, held: 1 }
    );
}

#[test]
fn a_record_holds_from_its_issue_until_its_expiry() {
    let (_dir, key, value) = signed();
    assert_eq!(
        read_at(&value, &key, NOW - 1),
        Err(Refusal::NotYetValid(NOW))
    );
    assert!(read_at(&value, &key, NOW + 999).is_ok());
    assert_eq!(
        read_at(&value, &key, NOW + 1000),
        Err(Refusal::Expired(NOW + 1000))
    );
}

#[test]
fn the_signed_times_and_row_count_cannot_be_edited() {
    let (_dir, key, value) = signed();
    for (field, edited) in [
        ("issuedAtMs", json!(NOW - 1)),
        ("expiresAtMs", json!(NOW + 9_000)),
        ("count", json!(3)),
        ("rows", json!("bafy-other")),
    ] {
        let mut changed = value.clone();
        changed["head"][field] = edited;
        assert_eq!(
            refusal(&changed, &key),
            Refusal::SignatureInvalid,
            "{field}"
        );
    }
}

#[test]
fn another_devices_record_is_refused_also_under_the_expected_name() {
    let (dir, _, mut value) = signed();
    let expected = key(&dir, "expected");
    let named = value["device"].as_str().expect("a did").to_string();
    assert_eq!(refusal(&value, &expected), Refusal::OtherDevice(named));
    value["device"] = json!(expected.did_key());
    assert_eq!(refusal(&value, &expected), Refusal::SignatureInvalid);
}

#[test]
fn an_unknown_version_is_refused_as_that_whatever_else_it_carries() {
    let (_dir, key, mut value) = signed();
    value["epoch"] = json!(2);
    value["later"] = json!("a field of version 2");
    assert_eq!(refusal(&value, &key), Refusal::UnknownVersion(2));
}

#[test]
fn a_signature_for_another_purpose_is_refused_also_under_this_type() {
    let (_dir, key, mut value) = signed();
    let head: Head = serde_json::from_value(value["head"].clone()).expect("head");
    let domain = crate::derivation_note::DERIVATION_DOMAIN;
    value["sig"] = json!(signature(&key, domain, &head).expect("signs"));
    assert_eq!(refusal(&value, &key), Refusal::SignatureInvalid);
    value["type"] = json!("carry-grant");
    assert_eq!(
        refusal(&value, &key),
        Refusal::OtherPurpose("carry-grant".into())
    );
}

#[test]
fn a_field_the_signature_does_not_cover_is_refused() {
    let (_dir, key, value) = signed();
    let mut top = value.clone();
    top["grant"] = json!("bafy-grant");
    let mut in_row = value;
    in_row["misses"][0]["carriedBy"] = json!("someone");
    for record in [top, in_row] {
        assert!(matches!(refusal(&record, &key), Refusal::NotARecord(_)));
    }
}

fn miss(project: &str, announcer: Option<&str>, wait_until: Option<u64>) -> OpenMiss {
    let row = row(project);
    OpenMiss {
        intent: "bafy-intent".into(),
        event: row.event,
        announcer: announcer.map(str::to_string),
        change: format!("I{}", "b".repeat(40)),
        commit: row.commit,
        git_ref: row.git_ref,
        project: row.project,
        closure: row.closure,
        p90_s: Some(42),
        wait_until,
        at: None,
    }
}

#[test]
fn only_this_devices_offered_misses_are_exported() {
    let open = vec![
        miss("eprfs", None, None),
        miss("doorway", Some("did:key:sibling"), None),
        miss("steward-node", None, Some(NOW / 1000)),
    ];
    let (rows, expires) = own_rows(open, &|_| Landing::NotLanded, NOW);
    assert_eq!(rows, [row("eprfs")]);
    assert_eq!(expires, NOW + LIFE_MS);
}

#[test]
fn a_record_ends_no_later_than_the_wait_of_any_of_its_rows() {
    let soon = NOW / 1000 + 60;
    let open = vec![
        miss("eprfs", None, Some(soon)),
        miss("doorway", None, Some(soon + 86_400)),
    ];
    let (rows, expires) = own_rows(open, &|_| Landing::NotLanded, NOW);
    assert_eq!(rows.len(), 2);
    assert_eq!(expires, soon * 1000);
}
