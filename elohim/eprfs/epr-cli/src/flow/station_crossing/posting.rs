//! A landing miss can name a station fulfilment only after this store has emitted its
//! crossing. No station prose, addresses or session metadata are added to the request.

use super::{
    cid_slot, incarnation_of, is_folded, marker_is_sound, slot, validate, Cid, FlowRecord, TAG,
};
use std::collections::BTreeSet;

pub(in crate::flow) fn fulfillments(raw: &[(Cid, FlowRecord)], commit: &str) -> Vec<String> {
    let Some((at, store, _)) = incarnation_of(raw) else {
        return Vec::new();
    };
    if !marker_is_sound(&raw[at].1) {
        return Vec::new();
    }
    let Some(links) = crate::flow::misses::station_evidence(raw).remove(commit) else {
        return Vec::new();
    };
    let mut refs = BTreeSet::new();
    for (_, record) in &raw[at + 1..] {
        let FlowRecord::Event(event) = record else {
            continue;
        };
        let slots = &event.classified_as;
        if slots.first().map(String::as_str) != Some(TAG)
            || is_folded(event)
            || slot(slots, "reason:") != Some("fulfil")
            || cid_slot(slots, "store:") != Some(store)
        {
            continue;
        }
        let id = event.resource.to_string();
        if links.iter().any(|link| {
            link.fulfillment == id
                && slot(slots, "commitment:") == Some(link.commitment.as_str())
                && slot(slots, "address:") == Some(link.address.as_str())
        }) && validate(event).is_ok()
        {
            refs.insert(id);
        }
    }
    refs.into_iter().collect()
}
