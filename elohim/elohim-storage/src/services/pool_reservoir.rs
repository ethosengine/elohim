//! Local admission for public repairs. Capacity samples, peer identities and
//! reservations stay here. A shortage is evidence for an intent, never authority.
//! No DHT entries or policy writes are produced by this controller.

use crate::blob_store::BlobStore;
use crate::db::models::MishpatCommitment;
use crate::services::{capacity_reporter::CapacityMeasurement, constitutional_ratio_registry};
use ark_core::manifest::ResourceQuota;
use chrono::{DateTime, Utc};
use elohim_epr::address::compute_bytes_cid;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use tokio::sync::Mutex;

mod stock;
pub use stock::*;
#[cfg(test)]
mod tests;

/// Independent ceilings. The Ark envelope and steward's limits can only
/// tighten one another. No bandwidth or availability is inferred from disk.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Policy {
    /// Absent participation level is private-only. No device is promoted
    /// merely because it reports spare capacity.
    pub storage_level: u8,
    pub runtime_reserve_bytes: u64,
    pub recovery_slots: Option<usize>,
    pub inflight_bytes: Option<u32>,
    pub upload_bytes_per_second: Option<u64>,
    pub quota: ResourceQuota,
    pub allocations: Vec<Allocation>,
}

/// Device assent applies to one named object. This first controller does
/// not infer rights to other objects, private custody, compute or onward draws.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Allocation {
    pub device: String,
    pub supplier: String,
    pub recipient: String,
    pub commitment: String,
    pub object: String,
    pub bytes: u64,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Bands {
    pub own: u64,
    pub dwelling: u64,
    pub collective: u64,
    pub commons: u64,
    /// Additional bytes that fit above the runtime and filesystem floors.
    /// Occupied storage (including pinned and running objects) is never free.
    pub headroom: u64,
}

impl Policy {
    pub fn bands(&self, sample: &CapacityMeasurement, level: u8, min_free_pct: u8) -> Bands {
        let ceiling = sample
            .total_bytes
            .min(self.quota.disk_bytes.unwrap_or(u64::MAX));
        let usable = ceiling.saturating_sub(self.runtime_reserve_bytes);
        if level < 3 {
            return Bands {
                own: usable,
                ..Default::default()
            };
        }
        let pct =
            |bytes: u64, part: u8| (u128::from(bytes) * u128::from(part.min(100)) / 100) as u64;
        let ratios = constitutional_ratio_registry::effective_ratios().ratios;
        let commons = pct(usable, ratios.commons_pct);
        let dwelling = pct(usable, ratios.dwelling_pct);
        let collective = pct(usable, ratios.collective_pct);
        let own = usable
            .saturating_sub(commons)
            .saturating_sub(dwelling)
            .saturating_sub(collective);
        let available = sample
            .free_bytes
            .saturating_sub(pct(sample.total_bytes, min_free_pct))
            .saturating_sub(self.runtime_reserve_bytes);
        let headroom =
            available.min(usable.saturating_sub(sample.used_bytes.max(sample.stewarded_bytes)));
        Bands {
            own,
            dwelling,
            collective,
            commons,
            headroom,
        }
    }

    pub(crate) fn byte_limit(&self) -> Option<u32> {
        let memory = self
            .quota
            .memory_bytes
            .map(|n| u32::try_from(n).unwrap_or(u32::MAX));
        self.inflight_bytes.into_iter().chain(memory).min()
    }
}

/// Read only anchored, current, non-withdrawn provides. General provides
/// count once on their provider projection. Admission also needs a recipient.
pub(super) fn current_bytes(row: &MishpatCommitment, now: DateTime<Utc>) -> Option<u64> {
    if row.action != "replicates-commons"
        || row.state != "active"
        || row.revoked_at.is_some()
        || row.dht_anchor_hash.as_deref().is_none_or(str::is_empty)
        || row.provider.is_empty()
        || now < DateTime::parse_from_rfc3339(&row.valid_from).ok()?
        || now >= DateTime::parse_from_rfc3339(&row.valid_until).ok()?
    {
        return None;
    }
    let bounds: serde_json::Value = serde_json::from_str(&row.bounds_json).ok()?;
    bounds.get("commons_bytes")?.as_u64().filter(|n| *n > 0)
}

/// A fresh reading from the local, trusted membership/commitment resolver.
/// No wire deserializer. Until a collective-to-recipient binding is verified
/// the resolver must return None. A caller's requested scope cannot supply it.
pub struct Authority {
    pub device: String,
    pub provider: String,
    pub supplier: String,
    pub recipient: String,
    pub pledge: MishpatCommitment,
    pub bands: Bands,
    pub reserve: u64,
    pub expires: DateTime<Utc>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Restored,
    AlreadyHeld,
    /// Leave the deficit open. No delegated authority or credit is minted.
    Intent,
}

impl Authority {
    fn admits(&self, policy: &Policy, request: &Demand, now: DateTime<Utc>) -> bool {
        let row = &self.pledge;
        if policy.storage_level < 3
            || self.expires <= now
            || self.device.is_empty()
            || self.supplier.is_empty()
            || self.supplier == self.recipient
            || self.recipient.is_empty()
            || self.recipient != request.recipient
            || self.provider != row.provider
            || row.recipient != self.recipient
            || row.scope != "replicates-commons"
            || self.bands.headroom.saturating_sub(self.reserve) < request.bytes
            || request.bytes == 0
            || request.expires <= now
            || policy.recovery_slots == Some(0)
            || policy.quota.cpu_millis == Some(0)
            || policy
                .byte_limit()
                .is_some_and(|n| request.bytes > u64::from(n))
        {
            return false;
        }
        let Ok(bounds) = serde_json::from_str::<serde_json::Value>(&row.bounds_json) else {
            return false;
        };
        if bounds["reach_ceiling"] != "commons"
            || bounds["rate_per_minute"]
                .as_u64()
                .is_none_or(|rate| rate == 0)
            || current_bytes(row, now).is_none_or(|n| n < request.bytes)
        {
            return false;
        }
        // One store, one physical ceiling. No summing aliases, or allocating
        // one pledge to several volumes, even for different collectives.
        let mut seen = HashSet::new();
        let mut total = 0u64;
        let mut matched = false;
        for a in &policy.allocations {
            if a.device != self.device || a.commitment.is_empty() || !seen.insert(&a.commitment) {
                return false;
            }
            let Some(sum) = total.checked_add(a.bytes) else {
                return false;
            };
            total = sum;
            if a.commitment == row.cid
                && a.recipient == self.recipient
                && a.supplier == self.supplier
                && a.object == request.cid.to_string()
                && a.bytes == request.bytes
            {
                matched = true;
            }
        }
        matched && total <= self.bands.commons
    }
}

/// One in-progress exchange per store. Drop on cancellation frees admission.
/// Re-read authority and physical headroom after network I/O. Only a verified
/// local copy discharges demand, including after a process restart.
#[derive(Default)]
pub(crate) struct Exchange {
    pub(crate) policy: Policy,
    reservation: Mutex<()>,
    upload: Mutex<()>,
    inbound: std::sync::OnceLock<Inbound>,
}

impl BlobStore {
    pub fn with_reservoir(mut self, policy: Policy) -> Self {
        self.exchange.policy = policy;
        self
    }

    /// Local orchestration only. The fetch closure must use the normal
    /// reach-checked public request path. The resolver takes no peer input.
    pub async fn restore_public<F, Fut>(
        &self,
        request: &Demand,
        mut resolve: impl FnMut() -> Option<Authority>,
        fetch: F,
    ) -> Outcome
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Option<Vec<u8>>>,
    {
        let Ok(_permit) = self.exchange.reservation.try_lock() else {
            return Outcome::Intent;
        };
        let mut admitted =
            || resolve().is_some_and(|a| a.admits(&self.exchange.policy, request, Utc::now()));
        // A replay makes no new promise and moves no bytes. The prior
        // repair may itself have consumed the last allocatable byte.
        if self.get(&request.cid).await.is_ok() {
            return Outcome::AlreadyHeld;
        }
        if !admitted() {
            return Outcome::Intent;
        }
        let Some(bytes) = fetch().await else {
            return Outcome::Intent;
        };
        if bytes.len() as u64 != request.bytes
            || compute_bytes_cid(&bytes) != request.cid
            || !admitted()
        {
            return Outcome::Intent;
        }
        if self.store(&bytes).await.is_ok() && self.get(&request.cid).await.is_ok() {
            Outcome::Restored
        } else {
            Outcome::Intent
        }
    }

    /// Pace the verified replies of both transports together. A cancelled
    /// sleeper leaves no time debt. Local and reach-refused reads never wait.
    pub(crate) async fn pace_upload(&self, bytes: usize) -> bool {
        let Some(rate) = self.exchange.policy.upload_bytes_per_second else {
            return true;
        };
        if rate == 0 {
            return false;
        }
        let _slot = self.exchange.upload.lock().await;
        tokio::time::sleep(std::time::Duration::from_secs_f64(
            bytes as f64 / rate as f64,
        ))
        .await;
        true
    }
}

use std::sync::Arc;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// Separate from recovery draws so reciprocal requests cannot deadlock.
struct Inbound {
    payloads: Arc<Semaphore>,
    control: Arc<Semaphore>,
    bytes: Arc<Semaphore>,
}

/// Held until transport completion, including queued, paced replies.
pub struct ReplyPermit {
    _slot: OwnedSemaphorePermit,
    budget: Arc<Semaphore>,
    bytes: Option<OwnedSemaphorePermit>,
}

impl ReplyPermit {
    pub(crate) fn reserve(&mut self, len: u64) -> bool {
        let Ok(n) = u32::try_from(len) else {
            return false;
        };
        self.bytes = self.budget.clone().try_acquire_many_owned(n).ok();
        self.bytes.is_some()
    }
}

impl Exchange {
    pub(crate) fn admit_reply(&self, payload: bool) -> Option<ReplyPermit> {
        let limits = self.inbound.get_or_init(|| {
            // Cap unconfigured peers at eight concurrent payloads. Metadata
            // has its own small lane, independent of upload pacing.
            let slots = self.policy.recovery_slots.unwrap_or(8).clamp(1, 8);
            let bytes = self.policy.byte_limit().unwrap_or(u32::MAX) as usize;
            Inbound {
                payloads: Arc::new(Semaphore::new(slots)),
                control: Arc::new(Semaphore::new(2)),
                bytes: Arc::new(Semaphore::new(bytes.min(Semaphore::MAX_PERMITS))),
            }
        });
        let lane = if payload {
            &limits.payloads
        } else {
            &limits.control
        };
        Some(ReplyPermit {
            _slot: lane.clone().try_acquire_owned().ok()?,
            budget: limits.bytes.clone(),
            bytes: None,
        })
    }
}
