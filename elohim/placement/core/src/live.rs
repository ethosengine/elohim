//! Placement for a live session in one steward's authenticated device roster.
//! Commitments are standing offers. Selecting a reachable subset never grants a
//! device permission to host, read another circle, or update a durable record.

use crate::{
    admit, AgentRefKey, Candidate, Capacity, Charge, Consent, Demand, DiversityAware, EprScope,
    Expresser, ExpresserKind, FailureDomain, GrantScope, HostView, IneligibleReason, KindId,
    MethodId, MishpatAction, Need, NeedClass, NeedKey, NeedTerms, OfferTerms, PlacementKind,
    Posture, RankInput, Ranking, Requirements, Scratch, Weights,
};
use cid::Cid;
use elohim_epr::Reach;
use elohim_epr_rea::AgentRef;
use seam_contracts::Answer;
use std::collections::BTreeSet;

/// MVP policy. The replica target is an input to selection, independent of admission.
pub const DEFAULT_REPLICAS: usize = 2;

/// Local projection of one **verified**, unrevoked, in-force live-session grant
/// to the room. Never deserialize host eligibility from a relayed self-report.
/// The adapter intersects grant and envelope limits and resolves reader status.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Host {
    pub device: String,
    pub household: Option<String>,
    pub device_kind: Option<String>,
    pub room: [u8; 32],
    pub reader: bool,
    pub reachable: bool,
    pub commitment: String,
    pub expires_ms: u64,
    pub max_senders: usize,
}

pub struct LiveSession;

impl PlacementKind for LiveSession {
    fn id(&self) -> KindId {
        KindId::LiveSession
    }

    fn action(&self, _: &Need) -> MishpatAction {
        MishpatAction::DelegatesCompute {
            scope: GrantScope::LiveSession,
        }
    }

    fn scope(&self, _: &Need) -> Option<GrantScope> {
        Some(GrantScope::LiveSession)
    }

    fn receiver_may_carry(&self) -> bool {
        // Even a device inside the room needs a distinct grant to host it.
        false
    }

    fn fits(
        &self,
        need: &Need,
        _: &Candidate,
        offer: &OfferTerms,
        _: &Capacity,
    ) -> Result<Charge, IneligibleReason> {
        if need.kind != self.id()
            || !matches!(need.key, NeedKey::Session(c) if c == need.in_scope_of)
            || !matches!(need.terms, NeedTerms::None)
        {
            return Err(IneligibleReason::Kind {
                label: "live-session",
            });
        }
        if offer.deferred || !offer.scopes.contains(&GrantScope::LiveSession) {
            return Err(IneligibleReason::NoPosture);
        }
        Ok(Charge::of_requires(&need.requires))
    }

    fn default_method(&self) -> MethodId {
        DiversityAware.method()
    }
}

fn need(room: &[u8; 32], target: u16) -> Need {
    let cid = elohim_epr::cid::compute_raw_cid(room);
    let id = cid.to_string();
    Need {
        kind: KindId::LiveSession,
        key: NeedKey::Session(cid),
        demand: Demand {
            holders: target,
            domains: 1,
        },
        // A pre-reserved sender slot must hold at least one maximum-sized frame.
        requires: Requirements {
            memory_bytes: Some(4096),
            ..Requirements::default()
        },
        terms: NeedTerms::None,
        reach: Reach::Intimate,
        receiver: AgentRef(id.clone()),
        expressed_by: Expresser {
            by: ExpresserKind::Charter,
            id,
        },
        class: NeedClass::Member,
        in_scope_of: cid,
    }
}

impl Host {
    fn candidate(&self, need: &Need, domain: &FailureDomain, now_ms: u64) -> Option<Candidate> {
        if self.device.is_empty()
            || !self.reader
            || self.max_senders == 0
            || self.commitment.parse::<Cid>().is_err()
            || self.expires_ms <= now_ms
        {
            return None;
        }
        let recipient = AgentRefKey::of(&need.receiver);
        let offer = OfferTerms {
            compute: Some(Capacity {
                memory_bytes: Some((self.max_senders as u64).saturating_mul(4096)),
                ..Capacity::default()
            }),
            scopes: [GrantScope::LiveSession].into(),
            ..OfferTerms::default()
        };
        let consent = Consent::Granted {
            grant: self.commitment.clone(),
            scope: GrantScope::LiveSession,
            recipient: recipient.clone(),
            // The adapter supplies currently valid grants only. Recheck expiry at ms precision above.
            valid_from: now_ms / 1000,
            valid_until: self.expires_ms.div_ceil(1000),
            // The recipient is the room itself, never the device or the whole repository.
            epr_scope: EprScope::All,
        };
        Some(Candidate {
            domain: domain.clone(),
            posture: Posture {
                carrier: AgentRef(self.device.clone()),
                offers: [(KindId::LiveSession, offer)].into(),
                reach: need.reach,
                written_at: now_ms / 1000,
            },
            live: Answer::Present(self.reachable),
            admitted: [(recipient.clone(), Answer::Present(need.reach))].into(),
            consent: [(recipient, Answer::Present(consent))].into(),
        })
    }
}

/// Rank the currently reachable hosts. Zero returns direct-only operation.
/// The floor sees one private roster. Host location and hardware diversity
/// refine the ordering inside that admitted roster, never its membership.
pub fn select(room: &[u8; 32], hosts: &[Host], target: usize, now_ms: u64) -> Vec<String> {
    if target == 0 || now_ms == 0 {
        return Vec::new();
    }
    let need = need(room, target.min(u16::MAX as usize) as u16);
    let domain = FailureDomain::of(None, &need.receiver);
    // Conflicting projections for the same origin are ambiguous. Never count one device twice.
    let mut unique = std::collections::BTreeMap::new();
    for host in hosts.iter().filter(|h| &h.room == room) {
        let entry = unique.entry(&host.device).or_insert(Some(host));
        if *entry != Some(host) {
            *entry = None;
        }
    }
    let candidates: Vec<_> = unique
        .values()
        .flatten()
        .filter_map(|host| host.candidate(&need, &domain, now_ms))
        .collect();
    let eligible: Vec<_> = candidates
        .iter()
        .filter_map(|candidate| {
            let remaining = Capacity::of_offer(&candidate.posture.offers[&KindId::LiveSession]);
            admit(
                &LiveSession,
                &need,
                candidate,
                HostView::Peer,
                Some(&domain),
                &remaining,
                now_ms / 1000,
            )
            .ok()
        })
        .collect();
    let mut order = Vec::new();
    DiversityAware.rank(
        &RankInput {
            need: &need,
            receiver_domain: Some(&domain),
            input_root: None,
        },
        &eligible,
        &vec![false; eligible.len()],
        &Weights::new(),
        &Scratch::default(),
        &mut order,
    );
    let mut ranked: Vec<_> = order
        .into_iter()
        .filter_map(|i| unique[&eligible[i].candidate().agent().0])
        .collect();
    let mut selected = Vec::new();
    let mut households = BTreeSet::new();
    let mut kinds = BTreeSet::new();
    while selected.len() < usize::from(need.demand.holders) && !ranked.is_empty() {
        // The first host is the canonical rank winner. Then prefer a new household,
        // a new device kind, and finally the existing order. No unknown gets diversity credit.
        let index = if selected.is_empty() {
            0
        } else {
            ranked
                .iter()
                .enumerate()
                .max_by_key(|(i, h)| {
                    (
                        h.household
                            .as_ref()
                            .is_some_and(|v| !v.is_empty() && !households.contains(v)),
                        h.device_kind
                            .as_ref()
                            .is_some_and(|v| !v.is_empty() && !kinds.contains(v)),
                        std::cmp::Reverse(*i),
                    )
                })
                .map_or(0, |(i, _)| i)
        };
        let host = ranked.remove(index);
        if let Some(v) = &host.household {
            households.insert(v);
        }
        if let Some(v) = &host.device_kind {
            kinds.insert(v);
        }
        selected.push(host.device.clone());
    }
    selected
}

/// Device-wide sender slots. The owner passes the *same* budget to every
/// space. Custody and non-relay reservations are outside this offered slice.
#[derive(Debug)]
pub struct RelayBudget {
    ceiling: usize,
    draws: std::collections::BTreeMap<[u8; 32], usize>,
    released: u64,
}

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Refusal {
    NoOffer,
    WrongRoom,
    NotReader,
    Unreachable,
    Expired,
    NoEnvelope,
    ExcessDemand,
}

impl RelayBudget {
    pub fn new(ceiling: usize) -> Self {
        Self {
            ceiling,
            draws: Default::default(),
            released: 0,
        }
    }

    pub fn used(&self) -> usize {
        self.draws.values().sum()
    }
    pub fn reserved(&self, room: &[u8; 32]) -> usize {
        self.draws.get(room).copied().unwrap_or_default()
    }
    pub fn released(&self) -> u64 {
        self.released
    }

    /// Replace one room's draw, never charging twice for renewals. Excess demand preserves an existing draw within its limits.
    /// Lost authority retires only this room. The adapter supplies verified LiveSession hosts.
    pub fn reconcile(
        &mut self,
        room: [u8; 32],
        host: Option<&Host>,
        demand: usize,
        enforced: bool,
        now_ms: u64,
    ) -> Result<(), Refusal> {
        let old = self.draws.remove(&room).unwrap_or_default();
        let result = if demand == 0 {
            Ok(())
        } else {
            match host {
                None => Err(Refusal::NoOffer),
                Some(h) if h.room != room => Err(Refusal::WrongRoom),
                Some(h) if !h.reader => Err(Refusal::NotReader),
                Some(h) if !h.reachable => Err(Refusal::Unreachable),
                Some(h) if h.expires_ms <= now_ms => Err(Refusal::Expired),
                Some(h) if h.commitment.parse::<Cid>().is_err() || h.device.is_empty() => {
                    Err(Refusal::NoOffer)
                }
                Some(h) if h.max_senders == 0 => Err(Refusal::NoOffer),
                Some(_) if !enforced => Err(Refusal::NoEnvelope),
                Some(h)
                    if demand > h.max_senders
                        || demand > self.ceiling.saturating_sub(self.used()) =>
                {
                    if old > 0
                        && old <= h.max_senders
                        && old <= self.ceiling.saturating_sub(self.used())
                    {
                        self.draws.insert(room, old);
                    }
                    Err(Refusal::ExcessDemand)
                }
                Some(_) => {
                    self.draws.insert(room, demand);
                    Ok(())
                }
            }
        };
        let retained = self.draws.get(&room).copied().unwrap_or_default();
        self.released = self
            .released
            .saturating_add(old.saturating_sub(retained) as u64);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: [u8; 32] = [7; 32];

    fn host(device: &str) -> Host {
        Host {
            device: device.into(),
            household: Some("one".into()),
            device_kind: Some("rack".into()),
            room: ROOM,
            reader: true,
            reachable: true,
            commitment: elohim_epr::cid::compute_raw_cid(device.as_bytes()).to_string(),
            expires_ms: 12_500,
            max_senders: 4,
        }
    }

    #[test]
    fn only_reachable_admitted_committed_readers_of_this_room() {
        let mut hosts = [
            host("a"),
            host("b"),
            host("c"),
            host("d"),
            host("e"),
            host("f"),
            host("g"),
        ];
        hosts[1].reachable = false;
        hosts[2].room = [4; 32];
        hosts[3].reader = false;
        hosts[4].expires_ms = 12_000;
        hosts[5].max_senders = 0;
        hosts[6].commitment = "unverified".into();
        assert_eq!(select(&ROOM, &hosts, DEFAULT_REPLICAS, 12_000), ["a"]);
        assert!(select(&ROOM, &hosts, 2, 12_500).is_empty());
        assert!(select(&ROOM, &hosts, 0, 12_000).is_empty());
        assert!(select(&ROOM, &hosts, 2, 0).is_empty());
        assert_eq!(select(&ROOM, &[host("a"), host("a")], 2, 12_000), ["a"]);
        let mut conflict = host("a");
        conflict.reader = false;
        assert!(select(&ROOM, &[host("a"), conflict], 2, 12_000).is_empty());
    }

    #[test]
    fn deterministic_two_then_diversify_then_fail_over() {
        let mut hosts = [host("a"), host("b"), host("c"), host("d")];
        let order = select(&ROOM, &hosts, 4, 12_100);
        assert_eq!(order.len(), 4);
        hosts.reverse();
        assert_eq!(select(&ROOM, &hosts, DEFAULT_REPLICAS, 12_100), order[..2]);
        for h in &mut hosts {
            if h.device == order[3] {
                h.household = Some("two".into());
            }
            if h.device == order[2] {
                h.device_kind = Some("mobile".into());
            }
        }
        assert_eq!(
            select(&ROOM, &hosts, 3, 12_100),
            [&order[0], &order[3], &order[2]].map(Clone::clone)
        );
        hosts
            .iter_mut()
            .find(|h| h.device == order[3])
            .unwrap()
            .reachable = false;
        assert_eq!(
            select(&ROOM, &hosts, DEFAULT_REPLICAS, 12_100),
            [order[0].clone(), order[2].clone()]
        );
    }

    #[test]
    fn scope_requirements_cannot_be_widened_by_a_task_or_an_ordinary_offer() {
        let mut n = need(&ROOM, 2);
        let domain = FailureDomain::of(None, &n.receiver);
        let mut c = host("a").candidate(&n, &domain, 12_000).unwrap();
        let capacity = Capacity::of_offer(&c.posture.offers[&KindId::LiveSession]);
        let accepts = |n: &Need, c: &Candidate| {
            admit(
                &LiveSession,
                n,
                c,
                HostView::Peer,
                Some(&domain),
                &capacity,
                12,
            )
            .is_ok()
        };
        assert!(accepts(&n, &c));
        assert_eq!(
            LiveSession.action(&n),
            MishpatAction::DelegatesCompute {
                scope: GrantScope::LiveSession
            }
        );
        n.key = NeedKey::Task(n.in_scope_of);
        assert!(!accepts(&n, &c));
        n.key = NeedKey::Session(n.in_scope_of);
        c.posture
            .offers
            .get_mut(&KindId::LiveSession)
            .unwrap()
            .scopes = [GrantScope::HostedCell].into();
        assert!(!accepts(&n, &c));
    }

    #[test]
    fn idle_demand_and_withdrawal() {
        let mut pool = RelayBudget::new(3);
        let h = host("relay");
        for (demand, released) in [(0, 0), (2, 0), (2, 0), (1, 1), (0, 2)] {
            pool.reconcile(ROOM, Some(&h), demand, true, 1).unwrap();
            assert_eq!((pool.used(), pool.released()), (demand, released));
        }
    }
    #[test]
    fn shared_capacity_and_refusal() {
        let mut pool = RelayBudget::new(3);
        let h = host("relay");
        let mut second = h.clone();
        second.room = [2; 32];
        pool.reconcile(ROOM, Some(&h), 2, true, 1).unwrap();
        assert_eq!(
            pool.reconcile(second.room, Some(&second), 2, true, 1),
            Err(Refusal::ExcessDemand)
        );
        assert_eq!(pool.used(), 2);
        assert_eq!(
            pool.reconcile(second.room, Some(&h), 1, true, 1),
            Err(Refusal::WrongRoom)
        );
        pool.reconcile(second.room, Some(&second), 1, true, 1)
            .unwrap();
        assert_eq!(
            pool.reconcile(ROOM, None, 1, true, 1),
            Err(Refusal::NoOffer)
        );
        assert_eq!(pool.used(), 1);
        assert_eq!(
            pool.reconcile(second.room, Some(&second), 1, false, 1),
            Err(Refusal::NoEnvelope)
        );
        assert_eq!(pool.used(), 0);
    }
    #[test]
    fn host_loss_and_restoration() {
        let mut hosts = [host("a"), host("b")];
        for (available, count) in [
            ([true, true], 2),
            ([true, false], 1),
            ([false, false], 0),
            ([true, true], 2),
        ] {
            for (host, up) in hosts.iter_mut().zip(available) {
                host.reachable = up;
            }
            assert_eq!(select(&ROOM, &hosts, 2, 12000).len(), count);
        }
    }
}
