//! Daemon-independent local custody for chunked derivation artifacts.
//!
//! This is the one-device floor: storage is direct library I/O and observations append to the
//! existing flow store. No endpoint, daemon, peer, credential, or publication head participates.

use bytes::{Bytes, BytesMut};
use elohim_epr_rea::{AgentRef, FlowEvent, FlowRecord, FlowStore, Magnitude, ReaVerb};
use eprfs_core::{BlobCid, DerivationRecord, EprfsStorage};
use eprfs_storage::{
    put_tier_blob, stream_tier_blob, TierBlobChunk, TierBlobDraw, TierBlobPut, TierBlobSink,
    TierBlobStreamDraw,
};

use crate::allow::{KIND_SLOT, MEASURE_SLOT};
use crate::PeerError;

/// Attribution and scope supplied by the local caller. The storage path has no clock or identity
/// resolver of its own, and this context does not claim signer standing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalBlobContext {
    pub custodian: AgentRef,
    pub in_scope_of: cid::Cid,
    /// RFC 3339 timestamp supplied by the caller.
    pub occurred_at: String,
    /// `(measure, kind)` for a Produce event that is to cross to the person's other devices: the
    /// event then carries `measure:<measure>` and `reason:<kind>`, and crosses exactly when the
    /// crossing allow-list lists that kind for that measure. `None` keeps the event local. Use
    /// events never carry it.
    pub crossing: Option<(String, String)>,
}

/// Put a chunked derivation artifact and record its Produce event without a daemon.
///
/// # Errors
///
/// Returns [`PeerError::LocalBlob`] when custody fails. If custody succeeds but the flow append
/// fails, returns [`PeerError::LocalBlobUnrecorded`] carrying the persisted manifest CID; success
/// is never reported without the event.
pub async fn put_local_blob<S, F>(
    store: &S,
    flow: &mut F,
    record: DerivationRecord,
    bytes: Bytes,
    context: &LocalBlobContext,
) -> Result<TierBlobPut, PeerError>
where
    S: EprfsStorage + ?Sized,
    F: FlowStore + ?Sized,
{
    put_local_blob_with(store, flow, record, bytes, context, Vec::new()).await
}

/// [`put_local_blob`], with `extra` classification slots appended after the crossing slots: a
/// crossing record's own fields, as `env:<k>=<v>` (artifact-store design §3.a.3). With no extra
/// slot the event is byte-for-byte the one [`put_local_blob`] records.
///
/// # Errors
///
/// As [`put_local_blob`].
pub async fn put_local_blob_with<S, F>(
    store: &S,
    flow: &mut F,
    record: DerivationRecord,
    bytes: Bytes,
    context: &LocalBlobContext,
    extra: Vec<String>,
) -> Result<TierBlobPut, PeerError>
where
    S: EprfsStorage + ?Sized,
    F: FlowStore + ?Sized,
{
    let put = put_tier_blob(store, record, bytes)
        .await
        .map_err(PeerError::LocalBlob)?;
    let mut classified_as = vec![
        "custody-blob".into(),
        put.manifest.record.output.to_string(),
        format!("manifest:{}", put.manifest_cid),
        "copy:self".into(),
    ];
    if let Some((measure, kind)) = &context.crossing {
        classified_as.push(format!("{MEASURE_SLOT}{measure}"));
        classified_as.push(format!("{KIND_SLOT}{kind}"));
    }
    classified_as.extend(extra);
    let event = FlowEvent {
        action: ReaVerb::Produce,
        provider: AgentRef(put.manifest.record.computed_by.clone()),
        receiver: context.custodian.clone(),
        resource: *put.manifest.record.output.as_cid(),
        quantity: Magnitude::Count {
            value: put.manifest.byte_len as f64,
            unit: "bytes".into(),
        },
        process: None,
        in_scope_of: context.in_scope_of,
        fulfills: Vec::new(),
        satisfies: Vec::new(),
        occurred_at: context.occurred_at.clone(),
        classified_as,
    };
    flow.append(FlowRecord::Event(event))
        .map_err(|source| PeerError::LocalBlobUnrecorded {
            manifest: Box::new(put.manifest_cid.clone()),
            source,
        })?;
    Ok(put)
}

/// Stream a local chunked artifact and record one Use event for its typed outcome.
///
/// # Errors
///
/// Returns [`PeerError::LocalBlobDrawUnrecorded`] when the one completion/stoppage Use event cannot
/// be appended. A sink may then hold a verified prefix, but the caller receives no completed draw.
pub async fn stream_local_blob<S, F, T>(
    store: &S,
    flow: &mut F,
    manifest_cid: &BlobCid,
    context: &LocalBlobContext,
    sink: &mut T,
) -> Result<TierBlobStreamDraw, PeerError>
where
    S: EprfsStorage + ?Sized,
    F: FlowStore + ?Sized,
    T: TierBlobSink + ?Sized,
{
    stream_local_blob_with(store, flow, manifest_cid, context, sink, Vec::new()).await
}

/// [`stream_local_blob`], with `extra` classification slots after `copy:self` (a sibling fetch's
/// install read adds `basis:sibling`, `fetched-from:<did>` and `wasted:<n>`). With no extra slot
/// the event is byte-for-byte the one [`stream_local_blob`] records.
///
/// # Errors
///
/// As [`stream_local_blob`].
pub async fn stream_local_blob_with<S, F, T>(
    store: &S,
    flow: &mut F,
    manifest_cid: &BlobCid,
    context: &LocalBlobContext,
    sink: &mut T,
    extra: Vec<String>,
) -> Result<TierBlobStreamDraw, PeerError>
where
    S: EprfsStorage + ?Sized,
    F: FlowStore + ?Sized,
    T: TierBlobSink + ?Sized,
{
    stream_with_receipt(store, flow, manifest_cid, context, sink, extra)
        .await
        .map(|(draw, _)| draw)
}

pub(crate) async fn stream_with_receipt<S, F, T>(
    store: &S,
    flow: &mut F,
    manifest_cid: &BlobCid,
    context: &LocalBlobContext,
    sink: &mut T,
    extra: Vec<String>,
) -> Result<(TierBlobStreamDraw, cid::Cid), PeerError>
where
    S: EprfsStorage + ?Sized,
    F: FlowStore + ?Sized,
    T: TierBlobSink + ?Sized,
{
    let draw = stream_tier_blob(store, manifest_cid, sink).await;
    let (resource, byte_len, outcome) = match &draw {
        TierBlobStreamDraw::Completed { manifest } => (
            *manifest.record.output.as_cid(),
            manifest.byte_len as f64,
            "draw:hit".to_string(),
        ),
        TierBlobStreamDraw::Miss { .. } => (*manifest_cid.as_cid(), 0.0, "draw:miss".to_string()),
        TierBlobStreamDraw::Unavailable { .. } => {
            (*manifest_cid.as_cid(), 0.0, "draw:unavailable".to_string())
        }
    };
    let mut slots = vec![outcome, "copy:self".into()];
    slots.extend(extra);
    if let Some(reason) = draw.reason() {
        slots.push(format!("reason:{reason}"));
    }
    let event = custody_use_event(
        context,
        &manifest_cid.to_string(),
        resource,
        byte_len,
        slots,
    );
    let receipt = flow.append(FlowRecord::Event(event)).map_err(|source| {
        PeerError::LocalBlobDrawUnrecorded {
            manifest: Box::new(manifest_cid.clone()),
            source,
        }
    })?;
    Ok((draw, receipt))
}

/// The one shape of a custody `Use` event: `custody-blob` and its subject, then `slots`, drawn by
/// and for `context.custodian` (a serve sets its own receiver). It carries no `measure:` slot, so
/// it never crosses (`CrossingAllowList::crosses`); `context.crossing` is a Produce's alone.
pub(crate) fn custody_use_event(
    context: &LocalBlobContext,
    subject: &str,
    resource: cid::Cid,
    bytes: f64,
    slots: Vec<String>,
) -> FlowEvent {
    let mut classified_as = vec!["custody-blob".to_string(), subject.to_string()];
    classified_as.extend(slots);
    FlowEvent {
        action: ReaVerb::Use,
        provider: context.custodian.clone(),
        receiver: context.custodian.clone(),
        resource,
        quantity: Magnitude::Count {
            value: bytes,
            unit: "bytes".into(),
        },
        process: None,
        in_scope_of: context.in_scope_of,
        fulfills: Vec::new(),
        satisfies: Vec::new(),
        occurred_at: context.occurred_at.clone(),
        classified_as,
    }
}

/// Read a complete local chunked artifact into memory and record exactly one Use event.
///
/// This convenience wrapper is intended for small artifacts. It withholds collected bytes if the
/// Use event cannot be recorded; large-artifact callers should use [`stream_local_blob`].
///
/// # Errors
///
/// Returns [`PeerError::LocalBlobDrawUnrecorded`] when the Use event cannot be appended.
pub async fn read_local_blob<S, F>(
    store: &S,
    flow: &mut F,
    manifest_cid: &BlobCid,
    context: &LocalBlobContext,
) -> Result<TierBlobDraw, PeerError>
where
    S: EprfsStorage + ?Sized,
    F: FlowStore + ?Sized,
{
    let mut bytes = BytesMut::new();
    let mut collect = |_: &TierBlobChunk, chunk: Bytes| {
        bytes.extend_from_slice(&chunk);
        Ok(())
    };
    match stream_local_blob(store, flow, manifest_cid, context, &mut collect).await? {
        TierBlobStreamDraw::Completed { manifest } => Ok(TierBlobDraw::Hit {
            manifest,
            bytes: bytes.freeze(),
        }),
        TierBlobStreamDraw::Miss { manifest_cid, why } => {
            Ok(TierBlobDraw::Miss { manifest_cid, why })
        }
        TierBlobStreamDraw::Unavailable { manifest_cid, why } => {
            Ok(TierBlobDraw::Unavailable { manifest_cid, why })
        }
    }
}
