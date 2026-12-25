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

use crate::allow::{slots, via_device, KIND_SLOT};
use crate::head_table::ShownDoubt;

/// How long after its record was written a request is still applied, in milliseconds.
pub const ACCEPT_WITHIN_MS: u64 = 60_000;

/// The kind of the record that someone asked to accept a doubt. Its [`ShownDoubt::slots`] say what.
pub const DOUBT_ASKED: &str = "doubt-accept-asked";

/// The kind of the record that the daemon did so. It repeats the one it names as its resource.
pub const DOUBT_ACCEPTED: &str = "doubt-accepted";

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

fn is_own(event: &FlowEvent, kind: &str) -> bool {
    via_device(event).is_none()
        && slots(event).any(|slot| slot.strip_prefix(KIND_SLOT) == Some(kind))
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
        for before in ["dev-landing:", KIND_SLOT] {
            if slot.strip_prefix(before) == Some(DOUBT_ASKED) {
                *slot = format!("{before}{DOUBT_ACCEPTED}");
            }
        }
    }
    done
}
