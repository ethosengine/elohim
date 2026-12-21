//! One immutable ledger per command. Nothing here survives a read.
use super::{acceptance::EvidenceResources, rec, stations, BTreeMap, FlowRecord, FlowResult, Path};
use crate::flow::{plane, FlowError};
use cid::Cid;
use elohim_epr_rea::{ActorClaim, Commitment};
use std::cell::{OnceCell, RefCell};

type Claim<'a> = (&'a Cid, &'a Commitment);
pub(super) struct Readings<'a> {
    root: &'a Path,
    records: &'a [(Cid, FlowRecord)],
    claims: Vec<Claim<'a>>,
    actors: OnceCell<FlowResult<BTreeMap<Cid, ActorClaim>>>,
    evidence: RefCell<BTreeMap<Cid, rec::CommitmentEvidence>>,
    states: RefCell<BTreeMap<String, String>>,
}

impl<'a> Readings<'a> {
    pub(super) fn new(root: &'a Path, records: &'a [(Cid, FlowRecord)]) -> Self {
        Self {
            root,
            records,
            claims: records
                .iter()
                .filter_map(|(id, r)| match r {
                    FlowRecord::Commitment(c) => Some((id, c)),
                    _ => None,
                })
                .collect(),
            actors: OnceCell::new(),
            evidence: RefCell::default(),
            states: RefCell::default(),
        }
    }

    pub(super) fn claims(&self, station: &stations::Station) -> Vec<Claim<'a>> {
        let links = stations::folded_intents(station);
        self.claims
            .iter()
            .copied()
            .filter(|(_, c)| links.iter().any(|(i, _)| c.satisfies.contains(i)))
            .collect()
    }

    pub(super) fn evidence(&self, id: &Cid, c: &Commitment) -> rec::CommitmentEvidence {
        self.evidence
            .borrow_mut()
            .entry(*id)
            .or_insert_with(|| rec::commitment_evidence(self, id, c, self.records, vec![]))
            .clone()
    }

    pub(super) fn state(&self, station: &stations::Station) -> String {
        self.states
            .borrow_mut()
            .entry(station.address.clone())
            .or_insert_with(|| {
                let evidence: Vec<_> = self
                    .claims(station)
                    .into_iter()
                    .map(|(id, c)| self.evidence(id, c))
                    .collect();
                rec::station_reading_of(self, self.records, station, &evidence)
            })
            .clone()
    }

    fn actor(&self, id: &Cid) -> FlowResult<&ActorClaim> {
        let actors = self.actors.get_or_init(|| {
            if !plane::actors_present(self.root) {
                return Err(super::acceptance::refused(
                    "registered actor claim required",
                ));
            }
            Ok(super::acceptance::actor_claims(self.root)?
                .into_iter()
                .collect())
        });
        actors
            .as_ref()
            .map_err(|e| match e {
                FlowError::InvalidArguments(reason) => FlowError::InvalidArguments(reason.clone()),
                _ => FlowError::Unavailable(e.to_string()),
            })?
            .get(id)
            .ok_or_else(|| super::acceptance::refused("actor claim is not registered"))
    }
}

impl EvidenceResources for Readings<'_> {
    fn read_text(&self, path: &str) -> FlowResult<String> {
        self.root.read_text(path)
    }
    fn actor_identity(&self, id: &Cid) -> FlowResult<String> {
        Ok(self.actor(id)?.claimed.0.clone())
    }
    fn actor_session(&self, id: &Cid) -> FlowResult<String> {
        Ok(self.actor(id)?.session.clone())
    }
    fn feedback_entry(&self, id: &Cid) -> FlowResult<elohim_epr_rea::feedback::Entry> {
        self.root.feedback_entry(id)
    }
    fn household(
        &self,
    ) -> Option<std::rc::Rc<crate::flow::station_crossing::household::Household>> {
        self.root.household()
    }
}
