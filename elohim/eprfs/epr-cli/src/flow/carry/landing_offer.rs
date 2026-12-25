//! The lander's own word that it proposes one landing: one `landing-offer` event on the grant, stating the
//! ref and both commits.
//!
//! Without it a landing would be recorded under the name of a device that proposed nothing, and a change
//! that selects no gate would carry nobody's signature. It gives no leave: the grant does, and one that has
//! ended ends every offer made on it. It counts only from the lander itself, whole and for exactly this
//! landing.

use cid::Cid;
use elohim_epr_rea::{FlowEvent, FlowRecord, ReaVerb};
use eprfs_peer::LANDING_MEASURE;

use super::admit::env_values;
use super::grant_end::original_cid;
use super::update::folding_devices;
use crate::flow::note::{MEASURE_SLOT_PREFIX, REASON_SLOT_PREFIX};
use crate::flow::station_crossing::is_crossing_envelope;

/// The `dev-landing@1` kind that offers one landing.
pub(crate) const LANDING_OFFER_KIND: &str = "landing-offer";

/// What one offer states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Offer<'a> {
    /// The Commitment of the permission it is made on.
    pub grant: &'a Cid,
    pub git_ref: &'a str,
    pub predecessor: &'a str,
    pub candidate: &'a str,
}

impl Offer<'_> {
    fn fields(&self) -> [(&'static str, &str); 3] {
        [
            ("ref", self.git_ref),
            ("predecessor", self.predecessor),
            ("candidate", self.candidate),
        ]
    }

    /// The `env:` fields of the event that carries it.
    pub(crate) fn env(&self) -> Vec<(String, String)> {
        self.fields()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .into()
    }

    fn is_stated_by(&self, event: &FlowEvent) -> bool {
        event.action == ReaVerb::Cite
            && !is_crossing_envelope(event)
            && event.resource == *self.grant
            && values(event, MEASURE_SLOT_PREFIX) == [LANDING_MEASURE]
            && values(event, REASON_SLOT_PREFIX) == [LANDING_OFFER_KIND]
            && self
                .fields()
                .iter()
                .all(|(name, value)| env_values(event, name) == [*value])
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NoOffer {
    /// Nothing heard here offers this landing yet.
    NotSeen,
    /// It is offered, and not by the lander.
    NotTheLanders,
}

/// The offer of this landing by `lander`, by the CID the lander gave it. `me` is this device.
pub(crate) fn read(
    records: &[(Cid, FlowRecord)],
    offer: &Offer<'_>,
    lander: &str,
    me: &str,
) -> Result<Cid, NoOffer> {
    let mut from_others = false;
    for (cid, record) in records {
        let FlowRecord::Event(event) = record else {
            continue;
        };
        if !offer.is_stated_by(event) {
            continue;
        }
        let recorded_by = match folding_devices(event).as_slice() {
            [] => Some(me),
            [device] => Some(*device),
            _ => None,
        };
        if recorded_by == Some(lander) {
            return Ok(original_cid(cid, event));
        }
        from_others = true;
    }
    Err(if from_others {
        NoOffer::NotTheLanders
    } else {
        NoOffer::NotSeen
    })
}

fn values<'a>(event: &'a FlowEvent, prefix: &str) -> Vec<&'a str> {
    event
        .classified_as
        .iter()
        .filter_map(|slot| slot.strip_prefix(prefix))
        .collect()
}
