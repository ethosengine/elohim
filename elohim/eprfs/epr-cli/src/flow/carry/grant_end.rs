//! When a carry grant was taken back.
//!
//! A `grant-end` takes one back from any admitted device: it crosses whatever a policy lists
//! (`eprfs_peer::LANDING_STOP_KINDS`), and the covenant clause that revokes a grant does not cross.
//! It ends the leave to act at once. A run that had exited before it still counts; one that exits at
//! that time or later does not. (A landing grant is ended for good, by its own reader, `landing_grant`.)
//!
//! Limits. A device that is off or cut off learns of an end when it next exchanges. The end's time is
//! its own device's clock and the exit is the carrier's, so a run that exits within their difference
//! can fall on either side. A record that this device stamped before it wrote it can put another
//! device's end that much earlier, which only refuses. An `epr` from before this module ignores an end of a carry grant.

use chrono::{DateTime, Utc};
use cid::Cid;
use elohim_epr_rea::{FlowEvent, FlowRecord};

use super::admit::env_values;
use super::grant::GRANT_KIND;
use crate::flow::intend::{self, LANDING_MEASURE};
use crate::flow::note::{MEASURE_SLOT_PREFIX, REASON_SLOT_PREFIX};
use crate::flow::via_device;

/// The `dev-landing@1` kind that ends a grant.
pub(super) const GRANT_END_KIND: &str = "grant-end";

/// Whatever names the measure and the kind, as a halt is read. The log reader that the carry side uses
/// has already left out what is shaped like a station's record; no writer makes such an end.
pub(super) fn ends_a_grant(event: &FlowEvent) -> bool {
    let named = |prefix: &str, value| {
        let slots = event.classified_as.iter().skip(2);
        slots
            .filter_map(|slot| slot.strip_prefix(prefix))
            .any(|named| named == value)
    };
    named(MEASURE_SLOT_PREFIX, LANDING_MEASURE) && named(REASON_SLOT_PREFIX, GRANT_END_KIND)
}

/// The CID the event had on its own device, before a fold here added `via:`.
pub(super) fn original_cid(cid: &Cid, event: &FlowEvent) -> Cid {
    if via_device(event).is_none() {
        return *cid;
    }
    let mut written = event.clone();
    let mut index = 0;
    written.classified_as.retain(|slot| {
        index += 1;
        // The tag and the subject are no slots.
        index <= 2 || !slot.starts_with("via:")
    });
    FlowRecord::Event(written).cid().unwrap_or(*cid)
}

/// When the carry grant `commitment` was taken back: the earliest time of the `grant-end`s in
/// `records`, a whole log in its order, that name it or a record of it. `None` when none does. An end
/// that states no one time counts from the start, because an end only narrows.
pub(super) fn ended_at(records: &[(Cid, FlowRecord)], commitment: &Cid) -> Option<DateTime<Utc>> {
    let mut names = vec![*commitment];
    for (cid, event) in records.iter().filter_map(event) {
        if event.resource == *commitment && states_a_carry_grant(event) {
            names.extend([*cid, original_cid(cid, event)]);
        }
    }
    let ends = records.iter().enumerate().filter_map(|(index, record)| {
        let (_, end) = event(record)?;
        (ends_a_grant(end) && names.contains(&end.resource)).then(|| {
            let from_here = via_device(end).is_none();
            stated_at(end).map_or(DateTime::<Utc>::MIN_UTC, |stated| {
                if from_here {
                    // This device's clock may have been set back since.
                    stated.min(Utc::now())
                } else {
                    stated.min(here_by(records, index))
                }
            })
        })
    });
    ends.min()
}

/// The latest time at which the record at `index` can have come into this log, by this device's clock:
/// that of the first record the device itself wrote after it, or else now. It keeps a device whose
/// clock runs ahead from putting its end into the future. The log keeps no time of arrival. A record
/// that states a time before one that already stood here was not stamped when it was written, and
/// tells nothing.
fn here_by(records: &[(Cid, FlowRecord)], index: usize) -> DateTime<Utc> {
    let own = |record| {
        let (_, event) = event(record)?;
        via_device(event).is_none().then(|| stated_at(event))?
    };
    let (before, after) = records.split_at(index);
    let stood = before.iter().filter_map(own).max();
    after
        .iter()
        .skip(1)
        .filter_map(own)
        .find(|at| stood.is_none_or(|stood| *at >= stood))
        .unwrap_or_else(Utc::now)
}

fn event((cid, record): &(Cid, FlowRecord)) -> Option<(&Cid, &FlowEvent)> {
    match record {
        FlowRecord::Event(event) => Some((cid, event)),
        _ => None,
    }
}

/// The one `env:at` of a record. `occurredAt` is not when it was written.
fn stated_at(event: &FlowEvent) -> Option<DateTime<Utc>> {
    let [raw] = env_values(event, "at")[..] else {
        return None;
    };
    let ms = i64::try_from(intend::unix_slot_ms(raw)?).ok()?;
    DateTime::from_timestamp_millis(ms)
}

/// Whether `event` is a record of a carry grant: its statement, or a void or revocation of it.
pub(super) fn states_a_carry_grant(event: &FlowEvent) -> bool {
    let kind = format!("{REASON_SLOT_PREFIX}{GRANT_KIND}");
    event.classified_as.contains(&kind)
}

#[cfg(test)]
mod tests;
