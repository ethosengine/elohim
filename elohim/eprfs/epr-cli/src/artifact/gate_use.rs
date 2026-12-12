//! Record one draw on a verified sibling gate Produce as a `Use` (`epr flow gate-use`).
//!
//! A device that reuses an admitted sibling's signed gate output instead of running the gate
//! records the draw on its own ledger: provider and receiver are the standing subject, the
//! resource is the signed output, and the quantity is the producer's wall seconds, the run this
//! device did not pay for (spec 2026-11-04 native dev plane §6: every draw is a `Use`, and draw
//! ledgers stay on the drawer's device).
//!
//! Stdin names only which Produce to draw on and what this device is gating. Everything about the
//! Produce is read from this device's own flow store, through the same admitted-sibling reader
//! `epr peer verdicts` uses ([`crate::peer::sibling_verdicts`]), and must be a derivation
//! [`crate::peer::verdict_derivation::judge`] verifies. Nothing is appended unless exactly one
//! such green record names the requested Produce.
//!
//! Each call is one draw, so the writer is deliberately not idempotent: `env:observedAt` is the
//! time of this call, and a retried push that reuses the output again records a second draw.
//!
//! The record stays on this device: the channel carries only measures and kinds the
//! `berth.channel.crosses` allow-list in `pool-policy.json` names
//! (`eprfs_peer::CrossingAllowList::admits`, which `epr peer serve` applies when it projects the
//! channel), and [`USE_MEASURE`] is not among them.
use std::{io::Read, path::Path};

use chrono::{SecondsFormat, Utc};
use cid::Cid;
use elohim_epr_rea::{
    AgentRef, FlowEvent, FlowRecord, FlowStore, Magnitude, ReaVerb, SidecarFlowStore,
};
use serde::Deserialize;

use crate::flow::{repository_scope, FlowError, FlowResult};

/// The measure a draw is recorded under. It is not on the crossing allow-list.
pub(crate) const USE_MEASURE: &str = "gate-use@1";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    /// The Produce's CID as its device wrote it (`derivation.produce` in `epr peer verdicts`).
    produce: String,
    project: String,
    closure: String,
    /// The commit this device is gating, which may differ from the producer's.
    commit: String,
}

fn invalid(message: impl ToString) -> FlowError {
    FlowError::InvalidArguments(message.to_string())
}

fn hex_of_len(value: &str, lens: &[usize]) -> bool {
    lens.contains(&value.len()) && value.bytes().all(|b| b.is_ascii_hexdigit())
}

fn read_request(input: impl Read) -> FlowResult<Request> {
    let limit = eprfs_peer::MAX_EVENT_BYTES;
    let mut bytes = Vec::new();
    input.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(invalid("gate-use request exceeds the peer event limit"));
    }
    let request: Request = serde_json::from_slice(&bytes)?;
    if request.produce.parse::<Cid>().is_err() {
        return Err(invalid("produce is not a CID"));
    }
    if request.project.is_empty()
        || request
            .project
            .contains(|c: char| c.is_whitespace() || c == '=')
    {
        return Err(invalid("project must be one token"));
    }
    if !hex_of_len(&request.commit, &[40, 64]) || !hex_of_len(&request.closure, &[64]) {
        return Err(invalid("expected a full commit and gate closure"));
    }
    Ok(request)
}

/// The one admitted, verified, green Produce `request` names: its folded record, the device it
/// was folded from, and the producer's commit.
fn drawn(root: &Path, request: &Request) -> FlowResult<(FlowEvent, String, String, String)> {
    let rows = crate::peer::sibling_verdicts(root, None, &request.project, &request.closure)
        .map_err(|error| FlowError::Unavailable(format!("sibling verdicts: {error}")))?;
    let mut refused = Vec::new();
    let mut found = Vec::new();
    for (event, row) in rows {
        match (&row.derivation, &row.derivation_refused) {
            (Some(verified), _) if verified.produce == request.produce => {
                found.push((event, row));
            }
            (None, Some(cause)) => refused.push(format!("{}: {cause}", row.device)),
            _ => {}
        }
    }
    let (event, row) = match found.len() {
        1 => found.remove(0),
        0 if refused.is_empty() => {
            return Err(invalid(format!(
                "no-verified-produce: no admitted sibling's verified gate Produce {} for {} \
                 closure {}",
                request.produce, request.project, request.closure
            )))
        }
        0 => {
            return Err(invalid(format!(
                "no-verified-produce: no verified Produce {} for {} closure {}; refused here: {}",
                request.produce,
                request.project,
                request.closure,
                refused.join("; ")
            )))
        }
        n => {
            return Err(invalid(format!(
                "ambiguous-produce: {n} folded records verify as Produce {}",
                request.produce
            )))
        }
    };
    if !row.success {
        return Err(invalid(format!(
            "produce-not-green: Produce {} records a failed gate",
            request.produce
        )));
    }
    let output = row
        .derivation
        .as_ref()
        .map(|verified| verified.output.clone())
        .ok_or_else(|| invalid("no-verified-produce"))?;
    Ok((event, row.device, row.commit, output))
}

/// Append one `Use` of the verified sibling Produce `input` names; returns the new record's CID.
pub(crate) fn record(root: &Path, input: impl Read) -> FlowResult<Cid> {
    let request = read_request(input)?;
    crate::flow::intend::served_store_guard(root)?;
    let standing =
        crate::actor::standing_here(root).ok_or_else(|| invalid("device has no standing"))?;
    let (produced, from, produced_commit, output) = drawn(root, &request)?;
    let wall_seconds = match &produced.quantity {
        Magnitude::Count { value, unit } if unit == "wall-s" && value.is_finite() => *value,
        _ => {
            return Err(invalid(
                "produce-quantity: the Produce does not state its wall seconds",
            ))
        }
    };
    let resource: Cid = output
        .parse()
        .map_err(|_| invalid("the verified output is not a CID"))?;
    let occurred_at = crate::flow::commit_author_date(root, &request.commit)
        .ok_or_else(|| invalid("cannot date the draw from the gated commit"))?;
    let mut slots: Vec<String> = vec![
        "run:observation".into(),
        ".".into(),
        "reason:use".into(),
        format!("measure:{USE_MEASURE}"),
        "value:1".into(),
        "unit:uses".into(),
    ];
    for (name, value) in [
        ("project", request.project),
        ("commit", request.commit),
        ("closure", request.closure),
        ("produce", request.produce),
        ("from", from),
        ("producedCommit", produced_commit),
        (
            "observedAt",
            Utc::now().to_rfc3339_opts(SecondsFormat::Nanos, true),
        ),
    ] {
        slots.push(format!("env:{name}={value}"));
    }
    let party = AgentRef(standing.subject);
    let event = FlowRecord::Event(FlowEvent {
        action: ReaVerb::Use,
        provider: party.clone(),
        receiver: party,
        resource,
        quantity: Magnitude::Count {
            value: wall_seconds,
            unit: "wall-s".into(),
        },
        process: None,
        in_scope_of: repository_scope(root)?,
        fulfills: vec![],
        satisfies: vec![],
        occurred_at,
        classified_as: slots,
    });
    // Deliberately no existence check: each call is one draw.
    let cid = event.cid()?;
    SidecarFlowStore::open(root)?.transaction()?.append(event)?;
    Ok(cid)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRODUCE: &str = "bafyreibixmazygouqpmcn3fkn7khrfwctcsughr55htaunuecc7j4c22ye";
    const CLOSURE: &str = "44abca5ba58ab67a8c17453ffd8da44650807bdd895c10d98be8af9d185bd84a";
    const COMMIT: &str = "fbac5e8a8a0f47e61abee09f35d0693c9621cc80";

    fn request(text: &str) -> FlowResult<Request> {
        read_request(text.as_bytes())
    }

    #[test]
    fn a_request_names_a_cid_a_project_a_closure_and_a_full_commit() {
        let ok = format!(
            r#"{{"produce":"{PRODUCE}","project":"orchestrator","closure":"{CLOSURE}","commit":"{COMMIT}"}}"#
        );
        assert!(request(&ok).is_ok());
        for bad in [
            ok.replace(PRODUCE, "not-a-cid"),
            ok.replace("orchestrator", "two words"),
            ok.replace("orchestrator", ""),
            ok.replace(CLOSURE, &CLOSURE[..40]),
            ok.replace(COMMIT, &COMMIT[..12]),
            ok.replace(COMMIT, &"g".repeat(40)),
            ok.replace('}', r#","from":"did:key:zMe"}"#),
            ok.replace(
                r#","commit":"fbac5e8a8a0f47e61abee09f35d0693c9621cc80""#,
                "",
            ),
            "not json".to_string(),
        ] {
            assert!(request(&bad).is_err(), "{bad}");
        }
        let oversized = " ".repeat(eprfs_peer::MAX_EVENT_BYTES + 1);
        assert!(request(&oversized).is_err());
    }
}
