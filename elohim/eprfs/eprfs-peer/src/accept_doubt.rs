//! A person takes the doubt about one device upon themselves: what `epr flow accept-doubt` asks of
//! the running daemon, and what the daemon answers.
//!
//! Only the daemon writes the head table. So the command first records in this device's own flow log
//! who asks for what ([`DOUBT_ASKED`]). Then it leaves one request in a private directory of the
//! state dir, as `epr artifact fetch` does, and the daemon takes it at its next tick. Whoever removes
//! the request file has it: the daemon to apply it, or the command to take it back.
//!
//! The daemon applies a request only when its own log holds that record. Then it records that it did
//! ([`DOUBT_ACCEPTED`]). So a record of the first kind that no record of the second names was not
//! applied. A program of the same user can write the log and the request, as it can for an unhalt.
//! It cannot do that without leaving a record.

use std::path::{Path, PathBuf};

use cid::Cid;
use elohim_epr_rea::FlowEvent;
use serde::{Deserialize, Serialize};

use crate::allow::{single_slot, slots, via_device, KIND_SLOT};
use crate::head_table::ShownDoubt;

/// How long after its record was written a request is still applied, in milliseconds.
pub const ACCEPT_WITHIN_MS: u64 = 60_000;

/// The kind of the record that someone asked to accept a doubt. Its [`ShownDoubt::slots`] say what.
pub const DOUBT_ASKED: &str = "doubt-accept-asked";

/// The kind of the record that the daemon did so. It repeats the one it names as its resource.
pub const DOUBT_ACCEPTED: &str = "doubt-accepted";

/// What the tag of a record by a landing command begins with; its kind follows.
const OWN_TAG: &str = "dev-landing:";

/// One request: accept what was `shown`, and nothing that was heard since.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcceptRequest {
    pub shown: ShownDoubt,
    /// The CID of its [`DOUBT_ASKED`] record in this device's own flow log.
    pub event: String,
}

/// What came of a request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcceptAnswer {
    /// Why nothing was changed; `None` when the doubt was taken away.
    pub refused: Option<String>,
    /// The CID of the [`DOUBT_ACCEPTED`] record, when the doubt was taken away.
    pub accepted: Option<String>,
}

/// Where the requests to the daemon with this `state_dir` are left. Its file names are the fetch
/// queue's ([`crate::fetch_request_path`], [`crate::fetch_done_path`]).
pub fn accept_queue_dir(state_dir: &Path) -> PathBuf {
    state_dir.join("accept-doubt")
}

/// Whether this device recorded `event`, and as a record of `kind` by its own writer: the tag names
/// the kind too. A note can carry the kind, and its tag is a note's.
fn is_own(event: &FlowEvent, kind: &str) -> bool {
    let tag = event.classified_as.first();
    via_device(event).is_none()
        && tag.and_then(|tag| tag.strip_prefix(OWN_TAG)) == Some(kind)
        && single_slot(event, KIND_SLOT) == Some(kind)
}

/// The record in `events` that `request` names, with its CID.
///
/// # Errors
///
/// Why it gives no leave: this device did not record it, it says something else, it is not of the
/// last 60 s, or it was carried out already.
pub(crate) fn asked_record<'a>(
    request: &AcceptRequest,
    events: &'a [(Cid, FlowEvent)],
    now: u64,
) -> Result<&'a (Cid, FlowEvent), &'static str> {
    let named = events
        .iter()
        .find(|(cid, event)| cid.to_string() == request.event && is_own(event, DOUBT_ASKED));
    let Some(record) = named else {
        return Err("no record of this device says that anyone asked for it");
    };
    let (cid, event) = record;
    let says = |said: &str| slots(event).any(|slot| slot == said);
    if !request.shown.slots().iter().all(|slot| says(slot)) {
        return Err("the record of who asked for it says something else");
    }
    let at = slots(event)
        .find_map(|slot| slot.strip_prefix("env:at="))
        .and_then(crate::lease_view::unix_ms);
    let age = at.and_then(|at| now.checked_sub(at));
    if age.is_none_or(|age| age > ACCEPT_WITHIN_MS) {
        return Err("it was not asked for within the last 60 s");
    }
    if events
        .iter()
        .any(|(_, done)| done.resource == *cid && is_own(done, DOUBT_ACCEPTED))
    {
        return Err("it was carried out before");
    }
    Ok(record)
}

/// The record that what `asked` asks for was done at `occurred_at`.
pub(crate) fn accepted_record((cid, asked): &(Cid, FlowEvent), occurred_at: String) -> FlowEvent {
    let mut done = asked.clone();
    done.resource = *cid;
    done.occurred_at = occurred_at;
    for slot in &mut done.classified_as {
        for before in [OWN_TAG, KIND_SLOT] {
            if slot.strip_prefix(before) == Some(DOUBT_ASKED) {
                *slot = format!("{before}{DOUBT_ACCEPTED}");
            }
        }
    }
    done
}

#[cfg(test)]
mod tests {
    use elohim_epr_rea::{AgentRef, Magnitude, ReaVerb};
    use eprfs_core::BlobCid;

    use super::*;
    use crate::head_table::InDoubt;

    /// A note states a kind under a measure, and its tag is a note's. The command's own record has a
    /// tag that names the kind.
    #[test]
    fn only_the_command_s_own_record_gives_leave() {
        let shown = ShownDoubt {
            device: "did:key:other".into(),
            doubt: InDoubt::default(),
            run: "a run".into(),
            doubts: 1,
        };
        let at: Cid = BlobCid::compute_bytes(b"at").to_string().parse().unwrap();
        let record = |tag: &str, kind: &str, more: &[&str]| {
            let mut slots = vec![tag.to_string(), ".".into(), format!("{KIND_SLOT}{kind}")];
            slots.extend(shown.slots());
            slots.push("env:at=1000.000".into());
            slots.extend(more.iter().map(ToString::to_string));
            let event = FlowEvent {
                action: ReaVerb::Cite,
                provider: AgentRef("own".into()),
                receiver: AgentRef("own".into()),
                resource: at,
                quantity: Magnitude::Count {
                    value: 1.0,
                    unit: "note".into(),
                },
                process: None,
                in_scope_of: at,
                fulfills: Vec::new(),
                satisfies: Vec::new(),
                occurred_at: "2026-12-26T00:00:00Z".into(),
                classified_as: slots,
            };
            (at, event)
        };
        let request = AcceptRequest {
            shown: shown.clone(),
            event: at.to_string(),
        };
        let leave = |events: &[(Cid, FlowEvent)]| {
            asked_record(&request, events, 1_001_000)
                .map(|_| ())
                .map_err(str::to_string)
        };
        let own = |kind: &str| format!("dev-landing:{kind}");
        let asked = record(&own(DOUBT_ASKED), DOUBT_ASKED, &[]);
        assert_eq!(leave(std::slice::from_ref(&asked)), Ok(()));
        let nobody = Err("no record of this device says that anyone asked for it".to_string());
        for (tag, more) in [
            ("run:observation", &["measure:dev-landing@1"][..]),
            ("run:observation", &["measure:another@1"][..]),
            ("run:observation", &[][..]),
            (&own(DOUBT_ACCEPTED), &[][..]),
            (&own(DOUBT_ASKED), &["reason:something else"][..]),
            (&own(DOUBT_ASKED), &["via:did:key:other"][..]),
        ] {
            assert_eq!(
                leave(&[record(tag, DOUBT_ASKED, more)]),
                nobody,
                "{tag} {more:?}"
            );
        }

        // It gives leave once.
        let done = accepted_record(&asked, "2026-12-26T00:00:01Z".into());
        let before = Err("it was carried out before".to_string());
        assert_eq!(leave(&[asked, (at, done)]), before);
    }
}
