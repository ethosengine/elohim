//! Ephemeral folds over verified observations. A physical volume contributes
//! at most once, even if reachable over several transports.

use crate::recursion::{ChildCoverage, CoverageDomain, CoverageRollup, CoverageSet};
use crate::sharding::ShardManifest;
use chrono::{DateTime, TimeDelta, Utc};
use cid::Cid;
use elohim_epr::address::ByteCid;
use elohim_epr_rea::{
    model::{Bound, FlowEvent, Sense},
    stock::{stock_over_window_within, Stock, StockError, Window, Within},
};
use std::collections::{BTreeMap, BTreeSet};

/// There is one event per content address in the local ledger. Never treat
/// duplicate receipts as inflow or net rates as a physical inventory.
pub fn replenishment(
    resource: &Cid,
    scope: &Cid,
    ledger: &BTreeMap<Cid, FlowEvent>,
    window: &Window,
) -> Result<Stock, StockError> {
    let events: Vec<_> = ledger
        .values()
        .filter(|e| &e.resource == resource && &e.in_scope_of == scope)
        .cloned()
        .collect();
    stock_over_window_within(resource, Within::Scope(scope), &events, window, "B")
}

pub struct Reading<'a> {
    pub(super) scope: &'a str,
    pub(super) volume: &'a str,
    pub(super) cid: ByteCid,
    pub(super) verified: bool,
    pub(super) headroom: u64,
    pub(super) expires: DateTime<Utc>,
}

impl<'a> Reading<'a> {
    /// Count only a verified whole copy or a reconstruction that checks
    /// every stripe and the final payload CID. An absent layout is unknown.
    pub async fn audit(
        scope: &'a str,
        volume: &'a str,
        store: &crate::blob_store::BlobStore,
        layout: &ShardManifest,
        headroom: u64,
        expires: DateTime<Utc>,
    ) -> Option<Self> {
        if layout.reach != "commons" {
            return None;
        }
        let verified = crate::sharding::verified_local_recovery(store, layout)
            .await
            .ok()?
            .source
            .is_some();
        Some(Self {
            scope,
            volume,
            cid: layout.blob_cid,
            verified,
            headroom,
            expires,
        })
    }
}

/// This aggregate is local. Only the scoped demand can leave the observer.
pub struct PoolStock {
    pub coverage: CoverageRollup,
    pub headroom: u64,
    pub expires: DateTime<Utc>,
    cid: ByteCid,
}

impl PoolStock {
    pub fn observe(
        scope: &str,
        cid: ByteCid,
        required: u64,
        readings: &[Reading<'_>],
        now: DateTime<Utc>,
    ) -> Option<Self> {
        let mut volumes = BTreeMap::new();
        let mut copies = BTreeSet::new();
        let mut expires = DateTime::<Utc>::MAX_UTC;
        for r in readings.iter().filter(|r| r.scope == scope && r.cid == cid) {
            if r.volume.is_empty() || r.expires <= now || scope.is_empty() {
                return None;
            }
            expires = expires.min(r.expires);
            let prior = volumes.entry(r.volume).or_insert(r.headroom);
            *prior = (*prior).min(r.headroom);
            if r.verified {
                copies.insert(r.volume);
            }
        }
        if volumes.is_empty() || required == 0 {
            return None;
        }
        let children: Vec<_> = copies
            .into_iter()
            .enumerate()
            .map(|(i, volume)| {
                ChildCoverage::readable(
                    format!("{cid}/{volume}"),
                    CoverageSet::interval(i as u64, i as u64 + 1),
                )
            })
            .collect();
        Some(Self {
            coverage: CoverageRollup::rollup(
                scope,
                CoverageDomain::CorpusBytes,
                CoverageSet::full(required),
                &children,
            ),
            headroom: volumes.values().copied().fold(0, u64::saturating_add),
            expires,
            cid,
        })
    }

    /// A single public repair, never a chain of delegated requests.
    pub fn demand(&self, bytes: u64, now: DateTime<Utc>) -> Option<Demand> {
        (self.expires > now && self.coverage.deficit.measure() > 0 && bytes > 0).then(|| Demand {
            recipient: self.coverage.scope_cid.clone(),
            cid: self.cid,
            bytes,
            expires: self.expires,
        })
    }
}

pub struct Demand {
    pub(super) recipient: String,
    pub(super) cid: ByteCid,
    pub(super) bytes: u64,
    pub(super) expires: DateTime<Utc>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Pressure {
    Unknown,
    Stable,
    Watch,
    Request,
    Cooling,
}

/// One controller per (recipient, object). Use the REA floor's approach
/// margin for recovery. Debounce ordinary pressure, never a lost copy.
pub struct Controller {
    floor: Bound,
    dwell: TimeDelta,
    cooldown: TimeDelta,
    since: Option<DateTime<Utc>>,
    last: Option<DateTime<Utc>>,
    deficit: u64,
    requested: Option<DateTime<Utc>>,
    key: Option<(String, ByteCid)>,
}

impl Controller {
    pub fn new(
        floor: u64,
        threshold_pct: f64,
        dwell: TimeDelta,
        cooldown: TimeDelta,
    ) -> Option<Self> {
        if dwell < TimeDelta::zero() || cooldown < TimeDelta::zero() {
            return None;
        }
        Some(Self {
            floor: Bound::new(floor as f64, "B".into(), threshold_pct)
                .ok()?
                .with_sense(Sense::Floor),
            dwell,
            cooldown,
            since: None,
            last: None,
            deficit: 0,
            requested: None,
            key: None,
        })
    }

    pub fn sample(
        &mut self,
        stock: Option<&PoolStock>,
        flows: Option<&Stock>,
        now: DateTime<Utc>,
    ) -> Pressure {
        let Some(s) = stock.filter(|s| s.expires > now) else {
            self.since = None;
            return Pressure::Unknown;
        };
        let key = (s.coverage.scope_cid.clone(), s.cid);
        if self.key.get_or_insert(key.clone()) != &key || self.last.is_some_and(|at| now <= at) {
            return Pressure::Unknown;
        }
        self.last = Some(now);
        let deficit = s.coverage.deficit.measure();
        let new_loss = deficit > self.deficit;
        self.deficit = deficit;
        let loss = deficit > 0;
        let level = s.headroom as f64;
        let draining = flows
            .and_then(|f| f.net_change().ok())
            .is_some_and(|net| net.value < 0.0);
        let pressure = loss
            || self.floor.breached_by(level)
            || (self.floor.approached_by(level) && (draining || self.since.is_some()));
        if !pressure {
            self.since = None;
            self.requested = None;
            return Pressure::Stable;
        }
        let started = *self.since.get_or_insert(now);
        if !new_loss && self.requested.is_some_and(|at| now - at < self.cooldown) {
            return Pressure::Cooling;
        }
        if !loss && now - started < self.dwell {
            return Pressure::Watch;
        }
        self.requested = Some(now);
        Pressure::Request
    }
}
