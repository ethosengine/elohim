//! The advisory rules digest includes only the crossing kinds and steward resource names.

use eprfs_peer::{Rules, GATE_SEMANTICS};
use serde_json::json;
use sha2::{Digest, Sha256};

#[test]
fn a_comment_only_edit_keeps_the_digest() {
    let first = json!({
        "berth": {
            "channel": {
                "crosses": {
                    "dev-berth-events@1": ["release", "claim"]
                },
                "confirm_wait_s": 10
            },
            "resources": {
                "dev-integration": {"capacity": 1, "scope": "steward"},
                "lane:": {"capacity": 1, "scope": "steward"},
                "cargo": 2
            }
        }
    });
    let second = json!({
        "unrelated": {"anything": true},
        "berth": {
            "_comment": "different prose",
            "resources": {
                "cargo": 99,
                "lane:": {"_comment": "prefix", "scope": "steward", "capacity": 7},
                "dev-integration": {"scope": "steward", "capacity": 4},
                "_future": {"scope": "steward", "capacity": 1}
            },
            "channel": {
                "max_skew_s": 300,
                "confirm_wait_s": 42,
                "crosses": {
                    "dev-berth-events@1": ["claim", "release"]
                }
            }
        }
    });

    assert_eq!(
        Rules::from_policy(&first, &eprfs_peer::ShapeRegistry::none())
            .expect("first policy")
            .digest(),
        Rules::from_policy(&second, &eprfs_peer::ShapeRegistry::none())
            .expect("second policy")
            .digest()
    );
}

#[test]
fn a_new_kind_or_steward_resource_moves_the_digest() {
    let base = json!({
        "berth": {
            "channel": {"crosses": {"dev-berth-events@1": ["claim"]}},
            "resources": {"dev-integration": {"capacity": 1, "scope": "steward"}}
        }
    });
    let new_kind = json!({
        "berth": {
            "channel": {"crosses": {"dev-berth-events@1": ["claim", "release"]}},
            "resources": {"dev-integration": {"capacity": 1, "scope": "steward"}}
        }
    });
    let new_resource = json!({
        "berth": {
            "channel": {"crosses": {"dev-berth-events@1": ["claim"]}},
            "resources": {
                "dev-integration": {"capacity": 1, "scope": "steward"},
                "lane:": {"capacity": 1, "scope": "steward"}
            }
        }
    });
    let digest = Rules::from_policy(&base, &eprfs_peer::ShapeRegistry::none())
        .expect("base policy")
        .digest();

    assert_ne!(
        digest,
        Rules::from_policy(&new_kind, &eprfs_peer::ShapeRegistry::none())
            .expect("kind policy")
            .digest()
    );
    assert_ne!(
        digest,
        Rules::from_policy(&new_resource, &eprfs_peer::ShapeRegistry::none())
            .expect("resource policy")
            .digest()
    );
}

#[test]
fn two_checkouts_on_different_bases_produce_one_digest() {
    let first = tempfile::NamedTempFile::new().expect("first checkout policy");
    let second = tempfile::NamedTempFile::new().expect("second checkout policy");
    std::fs::write(
        first.path(),
        r#"{"berth":{"channel":{"crosses":{"dev-berth-events@1":["claim"]}},"resources":{"dev-integration":{"capacity":1,"scope":"steward"}}},"branch":"old"}"#,
    )
    .expect("write first policy");
    std::fs::write(
        second.path(),
        r#"{"branch":"new","berth":{"resources":{"dev-integration":{"scope":"steward","capacity":9}},"channel":{"fence_margin_s":90,"crosses":{"dev-berth-events@1":["claim"]}}}}"#,
    )
    .expect("write second policy");

    assert_eq!(
        Rules::from_policy_file(first.path(), &eprfs_peer::ShapeRegistry::none())
            .expect("first policy")
            .digest(),
        Rules::from_policy_file(second.path(), &eprfs_peer::ShapeRegistry::none())
            .expect("second policy")
            .digest()
    );
}

#[test]
fn a_malformed_policy_is_refused() {
    let policy = tempfile::NamedTempFile::new().expect("policy");
    std::fs::write(policy.path(), "{not JSON").expect("write malformed policy");

    assert!(Rules::from_policy_file(policy.path(), &eprfs_peer::ShapeRegistry::none()).is_err());
}

#[test]
fn serves_enters_the_rules_digest_and_relays_still_do_not() {
    let base = json!({
        "berth": {
            "channel": {"crosses": {"dev-berth-events@1": ["claim"]}},
            "resources": {"dev-integration": {"capacity": 1, "scope": "steward"}}
        }
    });
    let mut serving = base.clone();
    serving["berth"]["artifacts"] = json!({
        "_comment": "prose never moves the digest",
        "serves": {"mesh-build": ["steward"]}
    });
    let mut other_method = base.clone();
    other_method["berth"]["artifacts"] = json!({"serves": {"other-build": ["steward"]}});
    let mut serving_with_relays = serving.clone();
    serving_with_relays["berth"]["channel"]["relays"] = json!([
        "https://relay.alpha.elohim.host",
        "https://relay.elohim.host"
    ]);
    serving_with_relays["berth"]["channel"]["relay_mode"] = json!("single");
    serving_with_relays["berth"]["artifacts"]["_comment"] = json!("different prose");
    let mut serving_nothing = base.clone();
    serving_nothing["berth"]["artifacts"] = json!({"serves": {}});

    let digest = |policy: &serde_json::Value| {
        Rules::from_policy(policy, &eprfs_peer::ShapeRegistry::none())
            .expect("policy")
            .digest()
    };
    // A grant is enforced, so a sibling with another grant shows as skew.
    assert_ne!(digest(&base), digest(&serving));
    assert_ne!(digest(&serving), digest(&other_method));
    // Relays and prose stay outside the digest, grant or no grant.
    assert_eq!(digest(&serving), digest(&serving_with_relays));
    // A policy with no `berth.artifacts` section loads no serve policy and refuses every
    // artifact; a loaded empty grant serves `self` records by reach. They decide differently, so
    // they never share a digest (K12 review: T5 through a lost section, and T17).
    assert_ne!(digest(&base), digest(&serving_nothing));
    let mut empty_section = base.clone();
    empty_section["berth"]["artifacts"] = json!({});
    assert_eq!(digest(&empty_section), digest(&serving_nothing));
    // The serve grant is loaded with the rest.
    assert!(
        !Rules::from_policy(&serving, &eprfs_peer::ShapeRegistry::none())
            .expect("serving")
            .serves()
            .is_empty()
    );
}

#[test]
fn descriptor_permission_is_default_deny_digest_covered_and_not_an_audience_grant() {
    let base = json!({"berth":{"artifacts":{"serves":{"mesh-build":["steward"]}}}});
    let original = Rules::from_policy(&base, &eprfs_peer::ShapeRegistry::none()).unwrap();
    assert!(!original.serves().discloses_method("mesh-build"));
    let mut explicit = base.clone();
    explicit["berth"]["artifacts"]["discloseMethod"] = json!(["mesh-build"]);
    let granted = Rules::from_policy(&explicit, &eprfs_peer::ShapeRegistry::none()).unwrap();
    assert_ne!(original.digest(), granted.digest());
    assert!(granted.serves().discloses_method("mesh-build"));
    assert!(!granted.serves().discloses_method("sysroot-pack"));
    let disclosure_only = Rules::from_policy(
        &json!({"berth":{"artifacts":{"discloseMethod":["sysroot-pack"]}}}),
        &eprfs_peer::ShapeRegistry::none(),
    )
    .unwrap();
    assert!(disclosure_only.serves().is_empty());
    assert_ne!(
        disclosure_only.digest(),
        Rules::from_policy(&json!({}), &eprfs_peer::ShapeRegistry::none())
            .unwrap()
            .digest()
    );
    explicit["berth"]["artifacts"]["discloseMethod"] = json!([]);
    assert_eq!(
        original.digest(),
        Rules::from_policy(&explicit, &eprfs_peer::ShapeRegistry::none())
            .unwrap()
            .digest()
    );
    for malformed in [
        json!(true),
        json!({"mesh-build":true}),
        json!([""]),
        json!([1]),
    ] {
        explicit["berth"]["artifacts"]["discloseMethod"] = malformed;
        assert!(Rules::from_policy(&explicit, &eprfs_peer::ShapeRegistry::none()).is_err());
    }
}

/// Two devices whose gates decide differently never show the same digest (K12 threat T17): the
/// canonical form names the gate's semantics version, so a K12 daemon's digest differs from a
/// pre-K12 daemon's for the same policy.
#[test]
fn the_rules_digest_names_the_gate_semantics() {
    let hex = |bytes: &[u8]| format!("{:x}", Sha256::digest(bytes));
    let digest = Rules::from_policy(
        &json!({ "berth": { "artifacts": {} } }),
        &eprfs_peer::ShapeRegistry::none(),
    )
    .unwrap()
    .digest();
    assert_eq!(GATE_SEMANTICS, 2);
    assert_eq!(
        digest.as_str(),
        hex(br#"{"crosses":{},"floor":{"dev-landing@1":["grant-end","halt","unhalt"]},"steward":{"names":[],"prefixes":[]},"gate_semantics":2}"#)
    );
    // A binary from before the compiled floor shows another digest for the same policy.
    assert_ne!(
        digest.as_str(),
        hex(br#"{"crosses":{},"steward":{"names":[],"prefixes":[]},"gate_semantics":2}"#)
    );
    // The pre-K12 canonical form of the same policy had no such field.
    assert_ne!(
        digest.as_str(),
        hex(br#"{"crosses":{},"floor":{"dev-landing@1":["grant-end","halt","unhalt"]},"steward":{"names":[],"prefixes":[]}}"#)
    );
    // A policy with no `berth.artifacts` section loads no serve policy: the gate refuses every
    // artifact, unlike a loaded empty list, which serves `self` records. They differ in the digest.
    let absent = Rules::from_policy(&json!({}), &eprfs_peer::ShapeRegistry::none()).unwrap();
    assert!(absent.serve_policy().is_none());
    assert_eq!(
        absent.digest().as_str(),
        hex(br#"{"crosses":{},"floor":{"dev-landing@1":["grant-end","halt","unhalt"]},"steward":{"names":[],"prefixes":[]},"no_serve_policy":true,"gate_semantics":2}"#)
    );
    assert_ne!(absent.digest(), digest);
    // The field is present whether or not anything is served.
    let serving = Rules::from_policy(
        &json!({
            "berth": { "artifacts": { "serves": { "mesh-build": ["steward"] } } }
        }),
        &eprfs_peer::ShapeRegistry::none(),
    )
    .unwrap()
    .digest();
    assert_eq!(
        serving.as_str(),
        hex(br#"{"crosses":{},"floor":{"dev-landing@1":["grant-end","halt","unhalt"]},"steward":{"names":[],"prefixes":[]},"serves":{"mesh-build":["steward"]},"gate_semantics":2}"#)
    );
}

/// The switch is off unless the policy says `"on"`, and any other value is refused rather than read
/// as one of the two. It says how a device writes, so two devices that differ in it show equal rules.
#[test]
fn a_device_splits_its_event_list_only_when_its_policy_says_on() {
    let read = |value: Option<serde_json::Value>| {
        let mut policy = serde_json::json!({"berth": {"channel": {}}});
        if let Some(value) = value {
            policy["berth"]["channel"]["event_parts"] = value;
        }
        Rules::from_policy(&policy, &eprfs_peer::ShapeRegistry::none())
    };
    let absent = read(None).expect("absent");
    let on = read(Some("on".into())).expect("on");
    assert!(!absent.event_parts() && on.event_parts());
    assert!(!read(Some("off".into())).expect("off").event_parts());
    assert_eq!(absent.digest(), on.digest());
    for odd in [true.into(), "On".into(), "".into(), serde_json::Value::Null] {
        let refused = read(Some(odd)).expect_err("not on or off").to_string();
        assert!(refused.contains("event_parts"), "{refused}");
    }
}
