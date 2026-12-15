//! Explicit provider consent for the existing native compute delegation.
//! A grant and its consent are existing Class-A Commitment/EconomicEvent records;
//! activation is a Class-A2 CommitmentByState link. SQL is only their projection.
//! Caller holds the local compute capability, verified performer and MUTATIONS lock.
//! Read-before-write preserves exact actions across retries on this local issuer;
//! independent direct-conductor writers are outside that serialization guarantee.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use holochain_types::prelude::*;
use serde_json::{json, Value};

use crate::{
    db::{AppContext, DbPool},
    error::StorageError,
    hc_client::HcClient,
    services::{
        commitment_record::CommitmentRecordPins,
        conductor_writes::{self as native, CreateMishpatCommitmentInput},
    },
};

fn invalid(message: &str) -> StorageError {
    StorageError::InvalidInput(format!("compute grant: {message}"))
}

fn stamp(input: &Value, field: &str) -> Result<DateTime<Utc>, StorageError> {
    let raw = input[field]
        .as_str()
        .ok_or_else(|| invalid("issuedAt, validFrom and validUntil are required"))?;
    DateTime::parse_from_rfc3339(raw)
        .map(|t| t.with_timezone(&Utc))
        .map_err(|_| invalid("timestamps must be RFC3339"))
}

/// The delegated-scope vocabulary this surface will notarize. A caller NAMES a
/// scope, it does not invent one: every accepted value is a `&'static str` from
/// this list, so no caller-supplied bytes ever reach the notarized payload.
/// Extending the protocol's social vocabulary is an entry in this list plus its
/// consumer, never a new entry type — the commitment stays the existing
/// `delegates-compute` Mishpat entry and the DNA hash does not move.
///
/// Index 0 is the historical default a scope-less request notarizes; new
/// scopes append so no existing caller's notarized bytes change.
const GRANT_SCOPES: [&str; 4] = [
    "sweettest-feedback",
    "hosted-cell",
    MEASURE_STAGE_SCOPE,
    "live-session",
];

/// The event class a peer-executed a2o stage spends: a measure-class run on a
/// neighbour's capacity. It is an EVENT class, never the envelope's
/// `a2o-stage:` project prefix — the task adapter maps that requester-supplied
/// prefix one-way onto this required scope (`compute_tasks::required_scope`),
/// so granted authority is never derived from the requester's own bytes.
pub(crate) const MEASURE_STAGE_SCOPE: &str = "measure-stage";

/// The scope a grant request names, or the historical default.
///
/// Pure. An absent scope answers `"sweettest-feedback"` so every caller that
/// predates the field notarizes byte-identical payload bytes; a named scope is
/// admitted only when it is one of [`GRANT_SCOPES`]; anything else is refused
/// rather than silently dropped (dropping is what made every grant this surface
/// ever issued read as `sweettest-feedback`, whatever it was actually for).
fn grant_scope(input: &Value) -> Result<&'static str, StorageError> {
    let Some(named) = input.get("scope") else {
        return Ok(GRANT_SCOPES[0]);
    };
    let named = named
        .as_str()
        .ok_or_else(|| invalid("scope must be a string"))?;
    GRANT_SCOPES
        .into_iter()
        .find(|known| *known == named)
        .ok_or_else(|| invalid("unknown grant scope"))
}

fn grant_input(
    provider: &str,
    input: &Value,
    now: DateTime<Utc>,
) -> Result<CreateMishpatCommitmentInput, StorageError> {
    let fields = input
        .as_object()
        .ok_or_else(|| invalid("expected object"))?;
    if fields.keys().any(|k| {
        !matches!(
            k.as_str(),
            "recipient" | "scope" | "issuedAt" | "validFrom" | "validUntil" | "bounds"
        )
    }) {
        return Err(invalid(
            "unknown grant field; provider is server-owned and scope must be named from the accepted list",
        ));
    }
    let delegated = grant_scope(input)?;
    let recipient = input["recipient"]
        .as_str()
        .ok_or_else(|| invalid("recipient required"))?;
    AgentPubKey::try_from(recipient)
        .map_err(|_| invalid("recipient must be a Holochain agent key"))?;
    let issued = stamp(input, "issuedAt")?;
    let from = stamp(input, "validFrom")?;
    let until = stamp(input, "validUntil")?;
    if issued > now || from >= until || until <= now || issued >= until {
        return Err(invalid(
            "grant requires an unexpired finite window and non-future issuedAt",
        ));
    }
    let bounds = input["bounds"]
        .as_object()
        .ok_or_else(|| invalid("explicit bounds required"))?;
    // Narrow supported subset of delegates-compute.schema.json. Do not accept
    // extra controls that the launch validator would silently fail to enforce.
    if bounds.keys().any(|k| {
        !matches!(
            k.as_str(),
            "epr_scope" | "reach_ceiling" | "rate_per_hour" | "rotation_ttl_days"
        )
    }) {
        return Err(invalid("unsupported compute bound"));
    }
    let scope = input["bounds"]["epr_scope"]
        .as_array()
        .ok_or_else(|| invalid("epr_scope required"))?;
    if scope.is_empty()
        || scope.len() > 64
        || scope
            .iter()
            .any(|v| v.as_str().is_none_or(|s| s.is_empty() || s.len() > 256))
    {
        return Err(invalid(
            "epr_scope requires 1..64 explicit task CIDs or '*'",
        ));
    }
    for value in scope {
        let target = value.as_str().expect("checked scope string");
        if target != "*" && target.parse::<cid::Cid>().is_err() {
            return Err(invalid("epr_scope must name task CIDs or explicit '*'"));
        }
    }
    let rate = input["bounds"]["rate_per_hour"]
        .as_u64()
        .filter(|n| *n > 0 && *n <= u32::MAX as u64);
    let days = input["bounds"]["rotation_ttl_days"]
        .as_u64()
        .filter(|n| *n > 0 && *n <= u32::MAX as u64);
    if rate.is_none() || days.is_none() || input["bounds"]["reach_ceiling"] != "commons" {
        return Err(invalid("positive finite rate_per_hour and rotation_ttl_days, and commons reach_ceiling required"));
    }
    if (until - from).num_seconds() > days.expect("checked rotation days") as i64 * 86400 {
        return Err(invalid(
            "validity window exceeds explicit rotation lifetime",
        ));
    }
    let payload = json!({
        "action":"delegates-compute", "scope":delegated,
        "provider":provider, "recipient":recipient, "bounds":input["bounds"],
        "valid_from":from.to_rfc3339(), "valid_until":until.to_rfc3339()
    });
    Ok(CreateMishpatCommitmentInput {
        action: "delegates-compute".into(),
        payload_json: payload.to_string(),
        signed_at: issued.to_rfc3339(),
    })
}

/// The lifecycle states that mean a provider has WITHDRAWN the authority it
/// granted. Withdrawal is terminal by construction: [`issue`] refuses to
/// reactivate anything carrying one of these, and [`revoke`] authors one.
const WITHDRAWN_STATES: [&str; 3] = ["revoked", "cancelled", "sunset"];

/// When THIS provider withdrew the grant, read off the notarized state links.
///
/// Pure. The DHT link — not the SQL row — is the authority for lifecycle, so the
/// answer is the link's own deterministic `signed_at`, which makes a repeated
/// withdrawal write the same projection value rather than a fresh timestamp.
/// A withdrawal link authored by anyone else is NOT this provider's withdrawal.
/// An empty slice is an ANSWER ("no withdrawal on this conductor's view"), never
/// an outage — the outage is the `Err` from the read that produced it.
fn provider_withdrawal_at<'a>(
    provider: &str,
    states: &'a [native::CommitmentStateLink],
) -> Option<&'a str> {
    states
        .iter()
        .find(|s| s.author == provider && WITHDRAWN_STATES.contains(&s.state.as_str()))
        .map(|s| s.signed_at.as_str())
}

/// The predicate [`issue`] consults before it reactivates anything, and the one
/// [`revoke`] confirms its own write against. One home, two readers.
fn withdrawn_by_provider(provider: &str, states: &[native::CommitmentStateLink]) -> bool {
    provider_withdrawal_at(provider, states).is_some()
}

/// What a provider-side withdrawal must do to a grant this peer holds.
#[derive(Debug, Clone, PartialEq, Eq)]
enum RevokeVerdict {
    /// No provider withdrawal on the anchor yet — author the `"revoked"` link.
    Withdraw,
    /// The provider already withdrew: write nothing native, and answer with the
    /// withdrawal's own signed time so the projection converges on replay.
    AlreadyWithdrawn { at: String },
}

/// Decide whether a withdrawal request may proceed, and whether it has anything
/// left to do.
///
/// Pure over the authenticated commitment content and the notarized state links.
/// Refuses a commitment that is not a `delegates-compute` grant, and refuses a
/// grant this peer is not the PROVIDER of — withdrawal is the provider's act,
/// never the recipient's and never a bystander's.
fn revoke_verdict(
    provider: &str,
    action: &str,
    payload_json: &str,
    states: &[native::CommitmentStateLink],
) -> Result<RevokeVerdict, StorageError> {
    if action != "delegates-compute" {
        return Err(invalid("only a delegates-compute grant is withdrawn here"));
    }
    let payload: Value =
        serde_json::from_str(payload_json).map_err(|_| invalid("grant payload unreadable"))?;
    if payload["provider"].as_str() != Some(provider) {
        return Err(invalid("only the grant's provider may withdraw it"));
    }
    Ok(match provider_withdrawal_at(provider, states) {
        Some(at) => RevokeVerdict::AlreadyWithdrawn { at: at.to_owned() },
        None => RevokeVerdict::Withdraw,
    })
}

/// Parse the withdrawal body variant of the EXISTING grant route:
/// `{ "grantCid": "<entry hash>", "revoke": true }`. No new route — the same
/// `POST /api/v1/compute/grants`, exactly as the dev-seed lever already does it
/// (`api::seed_delegates_compute`).
fn revoke_cid(input: &Value) -> Result<String, StorageError> {
    let fields = input
        .as_object()
        .ok_or_else(|| invalid("expected object"))?;
    if fields
        .keys()
        .any(|k| !matches!(k.as_str(), "grantCid" | "revoke"))
    {
        return Err(invalid("withdrawal takes grantCid and revoke only"));
    }
    if input["revoke"] != json!(true) {
        return Err(invalid("withdrawal requires an explicit revoke:true"));
    }
    let cid = input["grantCid"]
        .as_str()
        .filter(|c| !c.is_empty())
        .ok_or_else(|| invalid("grantCid required"))?;
    EntryHash::try_from(cid)
        .map_err(|_| invalid("grantCid must be a base64 commitment entry hash"))?;
    Ok(cid.to_owned())
}

/// Reuse Holochain's canonical app-entry encoding and hash, never a parallel CID encoder.
fn grant_hash(input: &CreateMishpatCommitmentInput) -> Result<EntryHash, StorageError> {
    let bytes = rmp_serde::to_vec_named(input).map_err(|e| invalid(&e.to_string()))?;
    let app = AppEntryBytes::try_from(SerializedBytes::from(UnsafeBytes::from(bytes)))
        .map_err(|e| invalid(&e.to_string()))?;
    Ok(EntryHash::with_data_sync(&Entry::App(app)))
}

/// Fixed number of bounded native calls, no polling/retry loop or implicit grants.
pub async fn issue(
    hc: &Arc<HcClient>,
    pool: &DbPool,
    input: &Value,
) -> Result<Value, StorageError> {
    let provider = hc.agent_key_uhcak();
    let delegated = grant_scope(input)?;
    let grant = grant_input(&provider, input, Utc::now())?;
    let entry_hash = grant_hash(&grant)?;
    let cid = entry_hash.to_string();
    // The generic native read may choose a foreign duplicate Create. We refuse
    // that answer below rather than treating matching payload as provider consent.
    let action_hash = match native::get_commitment(hc, &cid).await? {
        Some(existing) => existing.action_hash,
        None => {
            let bytes = crate::chain_write_gate::as_writer(
                crate::chain_write_gate::WriterKind::ComputeDelegate,
                native::call_create_commitment(hc, grant.clone()),
            )
            .await?;
            let created: native::CreateCommitmentOutput =
                rmp_serde::from_slice(&bytes).map_err(|e| invalid(&e.to_string()))?;
            if created.entry_hash != entry_hash {
                return Err(invalid("native grant entry differs from submitted content"));
            }
            created.action_hash
        }
    };
    let authenticated = native::get_authenticated_commitment_record(
        hc,
        CommitmentRecordPins {
            action_hash: action_hash.clone(),
            entry_hash: entry_hash.clone(),
            author: AgentPubKey::from_raw_39(hc.agent_pub_key()),
        },
    )
    .await?
    .ok_or_else(|| invalid("signed grant unavailable"))?;
    let content = authenticated.content();
    if content.action != grant.action
        || content.payload_json != grant.payload_json
        || content.signed_at != grant.signed_at
    {
        return Err(invalid("existing grant differs from explicit consent"));
    }
    let states = native::get_commitment_authority_links(hc, &cid).await?;
    if withdrawn_by_provider(&provider, &states) {
        return Err(invalid("withdrawn grant cannot be reactivated"));
    }
    {
        let mut conn = pool.get().map_err(|e| invalid(&e.to_string()))?;
        if let Some(row) = crate::db::mishpat_commitments::get_by_cid(&mut conn, &cid)? {
            if row.revoked_at.is_some()
                || matches!(row.state.as_str(), "revoked" | "cancelled" | "sunset")
            {
                return Err(invalid(
                    "withdrawn projection requires reconciliation, never reactivation",
                ));
            }
        }
    }

    let metadata =
        json!({"grant_cid":cid,"grant_action_hash":action_hash.to_string(),"scope":delegated});
    let consent_input: shefa_types::CreateReaEconomicEventInput = serde_json::from_value(json!({
        "id":format!("compute-consent:{cid}"), "action":"accept", "provider":provider,
        "receiver":input["recipient"], "has_point_in_time":grant.signed_at,
        "metadata_json":metadata.to_string()
    }))?;
    let query = rmp_serde::to_vec_named(&consent_input.id).map_err(|e| invalid(&e.to_string()))?;
    let bytes = hc
        .call_zome("content_store", "get_rea_economic_event", query)
        .await?;
    let existing: Option<shefa_types::ReaEconomicEventOutput> =
        rmp_serde::from_slice(&bytes).map_err(|e| invalid(&e.to_string()))?;
    let consent = match existing {
        Some(event) => event,
        None => rmp_serde::from_slice(
            &crate::chain_write_gate::as_writer(
                crate::chain_write_gate::WriterKind::ComputeDelegate,
                native::call_create_rea_economic_event(hc, &consent_input),
            )
            .await?,
        )
        .map_err(|e| invalid(&e.to_string()))?,
    };
    // Recover the actual signed record, not a provider string supplied by a peer.
    let carried = native::call_get_record_for_action(hc, &consent.action_hash.to_string())
        .await?
        .ok_or_else(|| invalid("native consent record unavailable"))?;
    let event = verify_consent(&carried.record, &consent, &consent_input, hc)?;
    let event_hash = consent.action_hash.to_string();
    if !states
        .iter()
        .any(|s| s.author == provider && s.state == "active" && s.event_hash == event_hash)
    {
        crate::chain_write_gate::as_writer(
            crate::chain_write_gate::WriterKind::ComputeDelegate,
            native::call_create_commitment_state_link(
                hc,
                native::CreateCommitmentStateLinkInput {
                    commitment_cid: cid.clone(),
                    state: "active".into(),
                    event_hash: event_hash.clone(),
                    signed_at: grant.signed_at.clone(),
                },
            ),
        )
        .await?;
    }
    let confirmed = native::get_commitment_authority_links(hc, &cid).await?;
    if withdrawn_by_provider(&provider, &confirmed)
        || !confirmed
            .iter()
            .any(|s| s.author == provider && s.state == "active" && s.event_hash == event_hash)
    {
        return Err(invalid("provider activation not confirmed"));
    }
    // Eagerly project only authenticated content, after native activation. The
    // consent does not carry bounded_by: it grants authority, it does not spend it.
    let mut row = match crate::mishpat_projection::parse_commitment_payload(
        &content.action,
        &content.payload_json,
        &cid,
        &action_hash.to_string(),
    )
    .map_err(|e| invalid(&e))?
    {
        crate::mishpat_projection::CommitmentProjection::Upsert(row) => row,
        _ => return Err(invalid("grant projection mismatch")),
    };
    row.state = "active".into();
    {
        let mut conn = pool.get().map_err(|e| invalid(&e.to_string()))?;
        crate::db::mishpat_commitments::upsert_with_anchor(&mut conn, row)?;
    }
    let signal = serde_json::from_value(json!({"type":"ReaEconomicEventCommitted", "payload":{
        "action_hash":event_hash, "entry_hash":consent.entry_hash.to_string(),
        "author":provider, "event":event
    }}))?;
    crate::rea_projection::handle_rea_signal(signal, pool, &AppContext::default())?;
    Ok(
        json!({"grantCid":cid,"grantActionHash":action_hash.to_string(),
        "consentActionHash":event_hash,"provider":provider,"recipient":input["recipient"],"state":"active"}),
    )
}

/// Provider-side withdrawal of a grant this peer issued. A fixed number of
/// bounded native calls (read, one link write, one confirming read) — no polling
/// loop, and no implicit revocation of anything the caller did not name.
///
/// Reached by the EXISTING `POST /api/v1/compute/grants` as the body variant
/// `{ "grantCid": "<cid>", "revoke": true }` — no new route, no second route
/// family, no parallel encoder. The `"revoked"` `CommitmentByState` link is the
/// truth; `mishpat_commitments.revoked_at` is its projection.
///
/// Withdrawal is terminal by construction and needs no new guard: [`issue`]
/// already refuses both a native withdrawal ("withdrawn grant cannot be
/// reactivated") and a withdrawn projection ("withdrawn projection requires
/// reconciliation, never reactivation").
pub async fn revoke(
    hc: &Arc<HcClient>,
    pool: &DbPool,
    input: &Value,
) -> Result<Value, StorageError> {
    let provider = hc.agent_key_uhcak();
    let cid = revoke_cid(input)?;
    let held = native::get_commitment(hc, &cid)
        .await?
        .ok_or_else(|| invalid("grant unavailable"))?;
    let states = native::get_commitment_authority_links(hc, &cid).await?;
    let verdict = revoke_verdict(&provider, &held.action, &held.payload_json, &states)?;
    let withdrawn_at = match &verdict {
        RevokeVerdict::AlreadyWithdrawn { at } => at.clone(),
        RevokeVerdict::Withdraw => {
            let signed_at = Utc::now().to_rfc3339();
            crate::chain_write_gate::as_writer(
                crate::chain_write_gate::WriterKind::ComputeDelegate,
                native::call_create_commitment_state_link(
                    hc,
                    native::CreateCommitmentStateLinkInput {
                        commitment_cid: cid.clone(),
                        state: "revoked".into(),
                        // A withdrawal spends no economic event — it RETRACTS the
                        // authority the grant conferred — so the transition points
                        // at the grant's own notarizing action.
                        event_hash: held.action_hash.to_string(),
                        signed_at: signed_at.clone(),
                    },
                ),
            )
            .await?;
            let confirmed = native::get_commitment_authority_links(hc, &cid).await?;
            provider_withdrawal_at(&provider, &confirmed)
                .ok_or_else(|| invalid("provider withdrawal not confirmed"))?
                .to_owned()
        }
    };
    // Eagerly project the CONFIRMED native withdrawal. Writing the LINK's own
    // signed time (not `now()`) is what makes a repeated call a no-op on the row.
    {
        let mut conn = pool.get().map_err(|e| invalid(&e.to_string()))?;
        crate::db::mishpat_commitments::set_revoked_at(&mut conn, &cid, &withdrawn_at)?;
    }
    Ok(json!({"grantCid":cid,"provider":provider,"state":"revoked",
        "revokedAt":withdrawn_at,
        "alreadyWithdrawn":matches!(verdict, RevokeVerdict::AlreadyWithdrawn { .. })}))
}

/// What this peer has promised: `GET /api/v1/compute/grants[?recipient=&scope=]`
/// on the local compute API, the read twin of [`issue`] and [`revoke`]. Every
/// `delegates-compute` grant this node's own cell issued, in any state, from the
/// projection — `withdrawn` when a revocation is projected, else the row's state
/// (a lapsed window still reads its state; `validUntil` says when it ends). A
/// scope outside [`GRANT_SCOPES`] is refused, never matched against free text.
pub fn list(provider: &str, pool: &DbPool, query: &str) -> Result<Value, StorageError> {
    let params: std::collections::HashMap<String, String> =
        url::form_urlencoded::parse(query.as_bytes())
            .into_owned()
            .collect();
    let scope = match params.get("scope") {
        Some(named) => Some(
            GRANT_SCOPES
                .into_iter()
                .find(|known| known == named)
                .ok_or_else(|| invalid("unknown grant scope"))?,
        ),
        None => None,
    };
    let mut conn = pool.get().map_err(|e| invalid(&e.to_string()))?;
    let rows = crate::db::mishpat_commitments::list_delegates_compute_from_provider(
        &mut conn,
        provider,
        params.get("recipient").map(String::as_str),
        scope,
    )?;
    Ok(json!({"provider": provider, "grants": rows.iter().map(grant_view).collect::<Vec<_>>()}))
}

fn grant_view(row: &crate::db::models::MishpatCommitment) -> Value {
    let state = if row.revoked_at.is_some() {
        "withdrawn"
    } else {
        row.state.as_str()
    };
    json!({
        "grantCid": row.cid,
        "scope": row.scope,
        "provider": row.provider,
        "recipient": row.recipient,
        "state": state,
        "validFrom": row.valid_from,
        "validUntil": row.valid_until,
        "revokedAt": row.revoked_at,
        "bounds": serde_json::from_str::<Value>(&row.bounds_json).unwrap_or(Value::Null),
    })
}

fn verify_consent(
    bytes: &[u8],
    output: &shefa_types::ReaEconomicEventOutput,
    expected: &shefa_types::CreateReaEconomicEventInput,
    hc: &HcClient,
) -> Result<Value, StorageError> {
    use ed25519_dalek::VerifyingKey;
    if bytes.len() > crate::services::commitment_record::MAX_COMMITMENT_RECORD_BYTES {
        return Err(invalid("consent record exceeds limit"));
    }
    let record: Record = rmp_serde::from_slice(bytes).map_err(|e| invalid(&e.to_string()))?;
    let author = AgentPubKey::from_raw_39(hc.agent_pub_key());
    if record.action().author() != &author
        || ActionHash::with_data_sync(record.action()) != output.action_hash
    {
        return Err(invalid("consent action or author mismatch"));
    }
    let ActionData::Create(create) = &record.action().data else {
        return Err(invalid("consent requires Create"));
    };
    let EntryType::App(definition) = &create.entry_type else {
        return Err(invalid("consent requires an app entry"));
    };
    // lamad's sole integrity zome; EntryTypes::EconomicEvent is index 26.
    if definition.zome_index != ZomeIndex(0)
        || definition.entry_index != EntryDefIndex(26)
        || definition.visibility != EntryVisibility::Public
    {
        return Err(invalid("consent must be the native EconomicEvent entry"));
    }
    let Some(entry @ Entry::App(app)) = record.entry().as_option() else {
        return Err(invalid("consent entry missing"));
    };
    if EntryHash::with_data_sync(entry) != output.entry_hash
        || create.entry_hash != output.entry_hash
    {
        return Err(invalid("consent entry hash mismatch"));
    }
    let key_bytes: [u8; 32] = author
        .get_raw_32()
        .try_into()
        .map_err(|_| invalid("invalid provider key"))?;
    let key = VerifyingKey::from_bytes(&key_bytes).map_err(|_| invalid("invalid provider key"))?;
    let sig = ed25519_dalek::Signature::from_slice(record.signature().as_ref())
        .map_err(|_| invalid("invalid consent signature"))?;
    key.verify_strict(
        &encode(record.action()).map_err(|e| invalid(&e.to_string()))?,
        &sig,
    )
    .map_err(|_| invalid("consent signature mismatch"))?;
    let event: shefa_types::EconomicEvent =
        rmp_serde::from_slice(app.bytes()).map_err(|e| invalid(&e.to_string()))?;
    if event.id != expected.id
        || event.action != expected.action
        || event.provider != expected.provider
        || event.receiver != expected.receiver
        || event.has_point_in_time != expected.has_point_in_time
        || event.metadata_json != expected.metadata_json.as_deref().unwrap_or("")
    {
        return Err(invalid("existing consent differs from explicit grant"));
    }
    Ok(serde_json::to_value(event)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> Value {
        json!({"recipient":AgentPubKey::from_raw_32(vec![3;32]).to_string(),
            "issuedAt":"2026-09-07T00:00:00Z", "validFrom":"2026-09-07T00:00:00Z",
            "validUntil":"2026-09-08T00:00:00Z",
            "bounds":{"epr_scope":["*"],"reach_ceiling":"commons","rate_per_hour":2,"rotation_ttl_days":1}})
    }
    fn now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-09-07T01:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    #[test]
    fn explicit_window_and_bounds_are_required_without_defaults() {
        for pointer in ["issuedAt", "validFrom", "validUntil", "bounds", "recipient"] {
            let mut raw = input();
            raw.as_object_mut().unwrap().remove(pointer);
            assert!(grant_input("provider", &raw, now()).is_err(), "{pointer}");
        }
        for (field, value) in [
            ("rate_per_hour", json!(0)),
            ("rotation_ttl_days", json!(0)),
            ("reach_ceiling", json!("public")),
            ("epr_scope", json!([])),
        ] {
            let mut raw = input();
            raw["bounds"][field] = value;
            assert!(grant_input("provider", &raw, now()).is_err(), "{field}");
        }
    }

    #[test]
    fn exact_retry_hash_is_stable_and_changed_consent_is_new_content() {
        let first = grant_input("provider", &input(), now()).unwrap();
        let second = grant_input("provider", &input(), now() + chrono::Duration::hours(1)).unwrap();
        assert_eq!(grant_hash(&first).unwrap(), grant_hash(&second).unwrap());
        let mut changed = input();
        changed["bounds"]["rate_per_hour"] = json!(3);
        assert_ne!(
            grant_hash(&first).unwrap(),
            grant_hash(&grant_input("provider", &changed, now()).unwrap()).unwrap()
        );
        let schema: Value = serde_json::from_str(include_str!(
            "../../../sdk/schemas/v1/commitments/delegates-compute.schema.json"
        ))
        .unwrap();
        let payload: Value = serde_json::from_str(&first.payload_json).unwrap();
        assert!(jsonschema::validator_for(&schema)
            .unwrap()
            .is_valid(&payload));
    }

    #[test]
    fn a_named_scope_reaches_the_notarized_payload() {
        let mut raw = input();
        raw["scope"] = json!("hosted-cell");
        let grant = grant_input("provider", &raw, now()).expect("accepted");
        let payload: Value = serde_json::from_str(&grant.payload_json).unwrap();
        assert_eq!(payload["scope"], "hosted-cell");
    }

    #[test]
    fn an_unnamed_scope_still_defaults_to_the_sweettest_feedback_lane() {
        // existing callers pass no scope; their notarized payload must not change
        let grant = grant_input("provider", &input(), now()).expect("accepted");
        let payload: Value = serde_json::from_str(&grant.payload_json).unwrap();
        assert_eq!(payload["scope"], "sweettest-feedback");
    }

    /// Interfaces spec §0 finding 12: `GRANT_SCOPES` and placement-core's closed `GrantScope`
    /// (which mirrors `enums/grant-scope.schema.json`) are one list, in one order, and the hosted
    /// custody arm's constant is one of its labels.
    #[test]
    fn grant_scopes_equal_placement_cores_grant_scope() {
        let placement: Vec<&str> = placement_core::GrantScope::ALL
            .iter()
            .map(|s| s.label())
            .collect();
        assert_eq!(GRANT_SCOPES.to_vec(), placement);
        assert!(GRANT_SCOPES.contains(&crate::api::hosted_custody::HOSTED_CELL_SCOPE));
        assert_eq!(
            placement_core::required_scope(Some("a2o-stage:x")).label(),
            MEASURE_STAGE_SCOPE
        );
    }

    #[test]
    fn the_measure_stage_scope_is_named_without_moving_the_default() {
        assert_eq!(GRANT_SCOPES[0], "sweettest-feedback");
        let mut raw = input();
        raw["scope"] = json!(MEASURE_STAGE_SCOPE);
        let grant = grant_input("provider", &raw, now()).expect("accepted");
        let payload: Value = serde_json::from_str(&grant.payload_json).unwrap();
        assert_eq!(payload["scope"], "measure-stage");
        // the task-side prefix is not a grant scope: authority is named, not derived
        raw["scope"] = json!("a2o-stage");
        assert!(grant_input("provider", &raw, now()).is_err());
    }

    #[test]
    fn an_unknown_scope_value_is_refused() {
        let mut raw = input();
        raw["scope"] = json!("whatever-i-want");
        assert!(grant_input("provider", &raw, now()).is_err());
    }

    fn grant_payload(provider: &str) -> String {
        let base = input();
        json!({"action":"delegates-compute","scope":"hosted-cell","provider":provider,
            "recipient":AgentPubKey::from_raw_32(vec![3;32]).to_string(),
            "bounds":base["bounds"],
            "valid_from":"2026-09-07T00:00:00Z","valid_until":"2026-09-08T00:00:00Z"})
        .to_string()
    }

    fn link(author: &str, state: &str, at: &str) -> native::CommitmentStateLink {
        native::CommitmentStateLink {
            author: author.into(),
            state: state.into(),
            signed_at: at.into(),
            event_hash: ActionHash::from_raw_32(vec![9; 32]).to_string(),
        }
    }

    #[test]
    fn revoke_is_idempotent() {
        let payload = grant_payload("provider");
        assert_eq!(
            revoke_verdict("provider", "delegates-compute", &payload, &[]).unwrap(),
            RevokeVerdict::Withdraw
        );
        // Once the provider's own withdrawal is on the anchor, a repeat writes
        // nothing native and answers with the LINK's signed time, so the second
        // call projects the same `revoked_at` the first one did.
        let after = [link("provider", "revoked", "2026-09-07T02:00:00Z")];
        let first = revoke_verdict("provider", "delegates-compute", &payload, &after).unwrap();
        let second = revoke_verdict("provider", "delegates-compute", &payload, &after).unwrap();
        assert_eq!(
            first,
            RevokeVerdict::AlreadyWithdrawn {
                at: "2026-09-07T02:00:00Z".into()
            }
        );
        assert_eq!(first, second);
    }

    #[test]
    fn revoke_refuses_a_grant_this_peer_did_not_provide() {
        assert!(revoke_verdict(
            "provider",
            "delegates-compute",
            &grant_payload("another-agent"),
            &[]
        )
        .is_err());
        // and a commitment that is not a compute grant at all
        assert!(
            revoke_verdict("provider", "custody-blob", &grant_payload("provider"), &[]).is_err()
        );
        // the withdrawal body variant is explicit, never inferred
        let cid = EntryHash::from_raw_32(vec![7; 32]).to_string();
        assert_eq!(
            revoke_cid(&json!({"grantCid":cid,"revoke":true})).unwrap(),
            cid
        );
        for refused in [
            json!({"grantCid":cid,"revoke":false}),
            json!({"grantCid":cid}),
            json!({"grantCid":"","revoke":true}),
            json!({"grantCid":"not-a-hash","revoke":true}),
            json!({"grantCid":cid,"revoke":true,"provider":"someone"}),
        ] {
            assert!(revoke_cid(&refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn a_revoked_grant_cannot_be_reissued() {
        // the exact predicate `issue` consults before it reactivates anything
        assert!(withdrawn_by_provider(
            "provider",
            &[link("provider", "revoked", "2026-09-07T02:00:00Z")]
        ));
        for not_a_withdrawal in [
            link("someone-else", "revoked", "2026-09-07T02:00:00Z"),
            link("provider", "active", "2026-09-07T02:00:00Z"),
        ] {
            assert!(!withdrawn_by_provider("provider", &[not_a_withdrawal]));
        }
    }

    #[test]
    fn expired_extended_and_caller_owned_authority_are_refused() {
        for (field, value) in [
            ("issuedAt", json!("2026-09-09T00:00:00Z")),
            ("validUntil", json!("2026-09-07T00:30:00Z")),
            ("validUntil", json!("2026-09-10T00:00:00Z")),
            ("provider", json!("another-agent")),
            ("scope", json!("operator-reconcile")),
        ] {
            let mut raw = input();
            raw[field] = value;
            assert!(grant_input("provider", &raw, now()).is_err(), "{field}");
        }
    }
}
