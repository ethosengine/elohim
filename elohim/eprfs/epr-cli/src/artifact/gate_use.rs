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
use crate::flow::ledger_view::LocalFlowStore;
use std::{io::Read, path::Path};

use chrono::{SecondsFormat, Utc};
use cid::Cid;
use elohim_epr_rea::{AgentRef, FlowEvent, FlowRecord, FlowStore, Magnitude, ReaVerb};
use serde::Deserialize;

use crate::{
    flow::{repository_scope, FlowError, FlowResult},
    peer::verdict_derivation::VerifiedDerivation,
};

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

/// What a draw needs the verified Produce to say. The reader proves the record is signed and that
/// its output is the tree of the exact result bytes; it does not judge what the result says. The
/// gate's own consumer makes this reading before it asks for a draw, and the verb makes it again
/// so a caller that skipped it cannot record a `Use` of a partial, failed or foreign-commit result.
pub(crate) fn drawable(produced_commit: &str, verified: &VerifiedDerivation) -> Result<(), String> {
    if verified.basis != "computed" {
        return Err(format!(
            "produce-basis: basis {} is not computed",
            verified.basis
        ));
    }
    if !verified.deterministic {
        return Err("produce-not-deterministic: the signed record is not deterministic".into());
    }
    if verified.input_form != "projected" {
        return Err(format!(
            "produce-input-form: input form {} is not projected",
            verified.input_form
        ));
    }
    full_keyed_pass(produced_commit, &verified.result)
}

/// The signed result is a full keyed pass for `produced_commit`.
pub(crate) fn full_keyed_pass(
    produced_commit: &str,
    result: &serde_json::Value,
) -> Result<(), String> {
    let text = |name: &str| result.get(name).and_then(serde_json::Value::as_str);
    if result.get("v").and_then(serde_json::Value::as_u64) != Some(1)
        || text("verdict") != Some("pass")
        || result.get("full").and_then(serde_json::Value::as_bool) != Some(true)
        || text("bytes") != Some("key")
    {
        return Err("produce-result: the signed result is not a full keyed pass".into());
    }
    if text("commit") != Some(produced_commit) {
        return Err(format!(
            "produce-result-commit: the signed result is not for the record's commit \
             {produced_commit}"
        ));
    }
    Ok(())
}

/// The producer's wall seconds: the record's quantity, which must be a finite, non-negative
/// `wall-s` count equal to the `env:seconds` the same record states.
pub(crate) fn wall_seconds(quantity: &Magnitude, stated: f64) -> Result<f64, String> {
    match quantity {
        Magnitude::Count { value, unit }
            if unit == "wall-s" && value.is_finite() && *value >= 0.0 =>
        {
            // Written as "not close", so a stated value that is not a number is refused too.
            if !stated.is_finite() || (value - stated).abs() > 1e-9 {
                return Err(format!(
                    "produce-quantity: the Produce states {value} wall seconds as its quantity \
                     and {stated} in env:seconds"
                ));
            }
            Ok(*value)
        }
        _ => Err(
            "produce-quantity: the Produce does not state finite, non-negative wall seconds".into(),
        ),
    }
}

/// One verified, green, drawable Produce.
struct Drawn {
    /// The device it was folded from.
    from: String,
    /// The producer's commit.
    commit: String,
    /// The signed output.
    output: String,
    /// The producer's wall seconds.
    wall_seconds: f64,
}

/// The one admitted, verified, green Produce `request` names.
fn drawn(root: &Path, request: &Request) -> FlowResult<Drawn> {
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
    let verified = row
        .derivation
        .as_ref()
        .ok_or_else(|| invalid("no-verified-produce"))?;
    drawable(&row.commit, verified).map_err(invalid)?;
    let wall_seconds = wall_seconds(&event.quantity, row.seconds).map_err(invalid)?;
    let output = verified.output.clone();
    Ok(Drawn {
        from: row.device,
        commit: row.commit,
        output,
        wall_seconds,
    })
}

/// Append one `Use` of the verified sibling Produce `input` names; returns the new record's CID.
pub(crate) fn record(root: &Path, input: impl Read) -> FlowResult<Cid> {
    let request = read_request(input)?;
    crate::flow::intend::served_store_guard(root)?;
    let standing =
        crate::actor::standing_here(root).ok_or_else(|| invalid("device has no standing"))?;
    let Drawn {
        from,
        commit: produced_commit,
        output,
        wall_seconds,
    } = drawn(root, &request)?;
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
    LocalFlowStore::open(root)?.transaction()?.append(event)?;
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

    fn verified(result: serde_json::Value) -> VerifiedDerivation {
        VerifiedDerivation {
            produce: PRODUCE.into(),
            corpus_verified: None,
            output: "bafyreiepmk3ibsexkx5fwmbtw5usa2y76olpeddovcdzs742qghc4spy4y".into(),
            method: "bafyreig5h5zjdp7iy7yha6qqpw5y4v33p4mw42rmw5kmqx2b4y5nxgfham".into(),
            input: "bafyreieqm2oq3fkdejljrj2e3ksknwdy5tmjdn23dqyn7pdwcveskw6mrq".into(),
            input_form: "projected".into(),
            note: "bafyreigmbxcszrebjxy6ndkpks5qbf4oobezoj5mqqgo2jb2hua4ox6elq".into(),
            signer: format!("ed01{}", "1f".repeat(32)),
            signer_binding: "channel-claim".into(),
            basis: "computed".into(),
            deterministic: true,
            result,
        }
    }

    fn full_pass() -> serde_json::Value {
        serde_json::json!({"v": 1, "verdict": "pass", "full": true, "bytes": "key", "commit": COMMIT})
    }

    #[test]
    fn a_draw_needs_a_deterministic_projected_full_keyed_pass_on_the_record_commit() {
        assert_eq!(drawable(COMMIT, &verified(full_pass())), Ok(()));
        let refused = |change: fn(&mut VerifiedDerivation)| {
            let mut record = verified(full_pass());
            change(&mut record);
            drawable(COMMIT, &record).unwrap_err()
        };
        assert!(refused(|r| r.basis = "claimed".into()).starts_with("produce-basis:"));
        assert!(refused(|r| r.basis = "under-grant".into()).starts_with("produce-basis:"));
        assert!(refused(|r| r.deterministic = false).starts_with("produce-not-deterministic:"));
        assert!(refused(|r| r.input_form = "raw".into()).starts_with("produce-input-form:"));
        for (name, value) in [
            ("v", serde_json::json!(2)),
            ("verdict", serde_json::json!("fail")),
            ("full", serde_json::json!(false)),
            ("full", serde_json::json!("true")),
            ("bytes", serde_json::json!("tree")),
        ] {
            let mut result = full_pass();
            result[name] = value.clone();
            let cause = drawable(COMMIT, &verified(result)).unwrap_err();
            assert!(
                cause.starts_with("produce-result:"),
                "{name}={value}: {cause}"
            );
            let mut missing = full_pass();
            missing.as_object_mut().unwrap().remove(name);
            let cause = drawable(COMMIT, &verified(missing)).unwrap_err();
            assert!(cause.starts_with("produce-result:"), "no {name}: {cause}");
        }
        // The signed result is for another commit than the record's own.
        let other = "0".repeat(40);
        let cause = drawable(&other, &verified(full_pass())).unwrap_err();
        assert!(cause.starts_with("produce-result-commit:"), "{cause}");
        let mut uncommitted = full_pass();
        uncommitted.as_object_mut().unwrap().remove("commit");
        let cause = drawable(COMMIT, &verified(uncommitted)).unwrap_err();
        assert!(cause.starts_with("produce-result-commit:"), "{cause}");
    }

    #[test]
    fn wall_seconds_are_finite_non_negative_and_the_seconds_the_record_states() {
        let count = |value: f64, unit: &str| Magnitude::Count {
            value,
            unit: unit.into(),
        };
        assert_eq!(
            wall_seconds(&count(252.564, "wall-s"), 252.564),
            Ok(252.564)
        );
        assert_eq!(wall_seconds(&count(0.0, "wall-s"), 0.0), Ok(0.0));
        for (quantity, stated) in [
            (count(-1.0, "wall-s"), -1.0),
            (count(f64::NAN, "wall-s"), 1.0),
            (count(f64::INFINITY, "wall-s"), f64::INFINITY),
            (count(252.564, "uses"), 252.564),
            (count(252.564, "wall-s"), 252.0),
            (count(252.564, "wall-s"), f64::NAN),
        ] {
            let cause = wall_seconds(&quantity, stated).unwrap_err();
            assert!(
                cause.starts_with("produce-quantity:"),
                "{quantity:?} {stated}: {cause}"
            );
        }
    }
}
