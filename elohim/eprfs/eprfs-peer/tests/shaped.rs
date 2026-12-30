//! Shaped crossing measures (station-records-cross design §4): a measure of `SHAPED_ONLY` never
//! crosses under the legacy `crosses` key, and under `shaped` it crosses only when its validator
//! is registered and the event holds the shape. The registered shape joins the rules digest, and
//! the channel carries the serve statement it is given at `channel/binding`.

mod support;

use std::collections::BTreeMap;

use elohim_epr_rea::{FlowEvent, FlowRecord, FlowStore};
use eprfs_peer::{
    project_channel, project_channel_with, CrossingAllowList, Rules, ShapeRegistry,
    MAX_BINDING_BYTES, SHAPED_ONLY,
};
use support::{event_with, Checkout};

const STATION: &str = "station-record@1";

/// A validator standing in for epr-cli's: the event must carry `shape:ok`.
fn registry() -> ShapeRegistry {
    ShapeRegistry::none().with(STATION, |event: &FlowEvent| {
        if event.classified_as.iter().any(|slot| slot == "shape:ok") {
            Ok(())
        } else {
            Err("no shape:ok slot".into())
        }
    })
}

fn shaped_policy() -> serde_json::Value {
    serde_json::json!({"berth": {"channel": {"shaped": {
        STATION: {"kinds": ["claim", "fulfil"], "shape": STATION}
    }}}})
}

fn station_event(kind: &str, shaped: bool) -> FlowEvent {
    let mut event = event_with(STATION, kind, Vec::new());
    if shaped {
        event.classified_as.push("shape:ok".into());
    }
    event
}

#[test]
fn the_station_measure_is_shaped_only() {
    assert_eq!(
        SHAPED_ONLY,
        [
            "meaning@1",
            "station-record@1",
            "station-record@2",
            "feedback-claim@1"
        ]
    );
}

#[test]
fn a_shaped_only_measure_under_crosses_is_refused_whatever_the_registry_holds() {
    let legacy = serde_json::json!({"berth": {"channel": {"crosses": {
        STATION: ["claim"],
        "dev-berth-events@1": ["claim"]
    }}}});
    for shapes in [ShapeRegistry::none(), registry()] {
        let allow = CrossingAllowList::from_policy(&legacy, &shapes).expect("policy");
        assert!(!allow.admits(&station_event("claim", true)), "{shapes:?}");
        assert!(allow.legacy_refused().contains(STATION));
        // The other measure under the same key still crosses.
        assert!(allow.admits(&event_with("dev-berth-events@1", "claim", Vec::new())));
        let built = CrossingAllowList::new([(STATION, ["claim"])], &shapes);
        assert!(!built.admits(&station_event("claim", true)));
    }
}

#[test]
fn a_shaped_measure_crosses_only_with_its_validator_registered_and_held() {
    let missing =
        CrossingAllowList::from_policy(&shaped_policy(), &ShapeRegistry::none()).expect("policy");
    assert!(!missing.admits(&station_event("claim", true)));
    assert!(missing.is_empty());
    assert_eq!(
        missing.missing_shapes(),
        vec![(STATION.to_string(), STATION.to_string())]
    );

    let allow = CrossingAllowList::from_policy(&shaped_policy(), &registry()).expect("policy");
    assert!(allow.missing_shapes().is_empty());
    assert!(allow.admits(&station_event("claim", true)));
    assert!(allow.admits(&station_event("fulfil", true)));
    // Off the shape, or a kind off the list, refuses.
    assert!(!allow.admits(&station_event("claim", false)));
    assert!(!allow.admits(&station_event("accept", true)));
    // A folded event never re-crosses, shaped or not.
    let mut folded = station_event("claim", true);
    folded.classified_as.push("via:did:key:z6Mkother".into());
    assert!(!allow.admits(&folded));
}

/// Review of 592cddbc25: a reserved measure is checked only by its designated validator. A policy
/// naming another registered shape for it admits none of it, even an event that shape accepts.
#[test]
fn a_reserved_measure_takes_only_its_designated_validator() {
    let shapes = registry().with("lenient@1", |_: &FlowEvent| Ok(()));
    let policy = serde_json::json!({"berth": {"channel": {"shaped": {
        STATION: {"kinds": ["claim"], "shape": "lenient@1"}
    }}}});
    let allow = CrossingAllowList::from_policy(&policy, &shapes).expect("policy");
    assert!(!allow.admits(&station_event("claim", true)));
    assert!(!allow.admits(&station_event("claim", false)));
    assert_eq!(
        allow.missing_shapes(),
        vec![(STATION.to_string(), "lenient@1".to_string())]
    );
    assert_eq!(eprfs_peer::designated_shape(STATION), Some(STATION));
    assert_eq!(eprfs_peer::designated_shape("dev-berth-events@1"), None);
}

#[test]
fn a_malformed_shaped_section_is_a_policy_error() {
    for bad in [
        serde_json::json!({"berth": {"channel": {"shaped": []}}}),
        serde_json::json!({"berth": {"channel": {"shaped": {STATION: {"kinds": ["claim"]}}}}}),
        serde_json::json!({"berth": {"channel": {"shaped": {STATION: {"kinds": "claim", "shape": STATION}}}}}),
    ] {
        assert!(
            CrossingAllowList::from_policy(&bad, &registry()).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn the_registered_shape_joins_the_rules_digest_and_an_absent_section_changes_nothing() {
    let base =
        serde_json::json!({"berth": {"channel": {"crosses": {"dev-berth-events@1": ["claim"]}}}});
    let mut with_shaped = base.clone();
    with_shaped["berth"]["channel"]["shaped"] =
        shaped_policy()["berth"]["channel"]["shaped"].clone();
    let plain = Rules::from_policy(&base, &registry())
        .expect("base")
        .digest();
    let unregistered = Rules::from_policy(&with_shaped, &ShapeRegistry::none())
        .expect("unregistered")
        .digest();
    let registered = Rules::from_policy(&with_shaped, &registry())
        .expect("registered")
        .digest();
    assert_ne!(plain, registered);
    assert_ne!(unregistered, registered);
    assert_eq!(
        plain,
        Rules::from_policy(&base, &ShapeRegistry::none())
            .expect("base again")
            .digest(),
        "a registry alone, with no shaped section, leaves the digest as it was"
    );
}

#[test]
fn projection_places_only_shaped_events_that_hold_their_shape() {
    let checkout = Checkout::new();
    let good = checkout.append(station_event("claim", true));
    let bad = checkout.append(station_event("claim", false));
    let allow = CrossingAllowList::from_policy(&shaped_policy(), &registry()).expect("policy");
    let tree = project_channel(&checkout.store(), &allow).expect("projection");
    assert_eq!(tree.events(), 1);
    let none =
        CrossingAllowList::from_policy(&shaped_policy(), &ShapeRegistry::none()).expect("policy");
    assert_eq!(
        project_channel(&checkout.store(), &none)
            .expect("projection")
            .events(),
        0
    );
    assert_ne!(good, bad);
}

#[test]
fn the_serve_statement_is_a_leaf_of_the_channel_and_is_bounded() {
    let checkout = Checkout::new();
    checkout
        .store()
        .append(FlowRecord::Event(event_with(
            "dev-berth-events@1",
            "claim",
            Vec::new(),
        )))
        .expect("append");
    let allow = CrossingAllowList::new([("dev-berth-events@1", ["claim"])], &registry());
    let store = checkout.store();
    let without = project_channel_with(&store, &allow, &BTreeMap::new(), None).expect("tree");
    let with =
        project_channel_with(&store, &allow, &BTreeMap::new(), Some(b"statement")).expect("tree");
    assert_ne!(without.root(), with.root());
    assert_eq!(without.events(), with.events());
    let over = vec![b'x'; MAX_BINDING_BYTES + 1];
    assert!(project_channel_with(&store, &allow, &BTreeMap::new(), Some(&over)).is_err());
    let _ = store.events().expect("events");
}
