//! Signed, repeatable changes to dev-integration. Each revision names the previous
//! agreement. A proposal is reversible; a durable acknowledgement never rolls back.
//! The lineage root acknowledges first so competing proposals cannot split a cohort.
use super::{Device, Options, PeerCliError, PeerResult};
use crate::flow::station_crossing::{
    self as crossing, BindingCache, LaneFreeze, LaneRevision, LaneStage, SignedStatement,
};
use eprfs_peer::{Admission, HeadTable, LanePresence, Settlement, StewardScope};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

const FILE: &str = "lane-freeze-v1.json";
const READY: &str = "lane-stage-v1.json";
const STAGE_LIFETIME_MS: u64 = 3_600_000;
const LANE: &str = "dev-integration";

fn invalid(reason: impl Into<String>) -> PeerCliError {
    PeerCliError::InvalidArguments(reason.into())
}

fn read(
    path: &Path,
    did: &str,
    chain: &str,
    repo: &str,
) -> PeerResult<Option<crossing::Statement>> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let s = SignedStatement::verified(&bytes, did)
        .map_err(invalid)?
        .statement;
    if s.chain_root != chain || s.repository != repo || !s.stores.is_empty() {
        return Err(invalid(
            "lane record belongs to another repository or lineage",
        ));
    }
    Ok(Some(s))
}

pub(super) fn local(
    dir: &Path,
    did: &str,
    chain: &str,
    repo: &str,
) -> PeerResult<Option<LaneFreeze>> {
    read(&dir.join(FILE), did, chain, repo)?
        .map(|s| {
            s.lane_v1
                .ok_or_else(|| invalid("missing durable lane acknowledgement"))
        })
        .transpose()
}

pub(super) fn ready(
    dir: &Path,
    did: &str,
    chain: &str,
    repo: &str,
) -> PeerResult<Option<LaneStage>> {
    read(&dir.join(READY), did, chain, repo)?
        .map(|s| {
            s.lane_ready_v1
                .ok_or_else(|| invalid("missing lane readiness"))
        })
        .transpose()
}

fn members(admission: &Admission) -> BTreeSet<String> {
    admission.devices().into_iter().map(str::to_owned).collect()
}

/// Clocks and arrival order are intentionally absent from agreement identity.
fn revision(
    chain: &str,
    repository: &str,
    roster: &BTreeSet<String>,
    always_on: &BTreeSet<String>,
    predecessor: &str,
    limits: Settlement,
) -> PeerResult<LaneRevision> {
    let bytes = serde_json::to_vec(&(
        "dev-integration/roles/v2",
        chain,
        repository,
        roster,
        always_on,
        predecessor,
        limits.confirm_wait_s,
        limits.max_skew_s,
        limits.fence_margin_s,
    ))?;
    Ok(LaneRevision {
        predecessor: predecessor.to_owned(),
        id: format!("{:x}", Sha256::digest(bytes)),
    })
}

/// The last verified durable vote remains useful when a laptop goes offline.
/// A *new* transition, unlike a settled vote, needs a current complete head.
struct Agreement<'a> {
    me: String,
    chain: &'a str,
    repo: String,
    roster: BTreeSet<String>,
    now: u64,
    limits: Settlement,
    local: Option<LaneFreeze>,
    stage: Option<LaneStage>,
    cache: BindingCache,
}

impl<'a> Agreement<'a> {
    fn load(
        root: &Path,
        device: &Device,
        admission: &'a Admission,
        now: u64,
        limits: Settlement,
    ) -> PeerResult<Self> {
        let me = device.key.did_key();
        let chain = admission.chain_root();
        let repo = crate::flow::repository_agent(root)
            .map_err(|e| invalid(e.to_string()))?
            .0;
        Ok(Self {
            local: local(&device.peer_dir, &me, chain, &repo)?,
            stage: ready(&device.peer_dir, &me, chain, &repo)?,
            cache: BindingCache::load(root),
            me,
            chain,
            repo,
            roster: members(admission),
            now,
            limits,
        })
    }

    fn proposal(&self, always_on: BTreeSet<String>) -> PeerResult<LaneStage> {
        if !self.roster.contains(&self.me)
            || !self.roster.contains(self.chain)
            || always_on.is_empty()
            || !always_on.is_subset(&self.roster)
        {
            return Err(invalid("name admitted always-on device DIDs with --peer and use the full roster including the lineage root"));
        }
        let predecessor = match &self.local {
            None => "legacy",
            Some(old) => {
                if old.members != self.roster {
                    return Err(invalid(
                        "roster changed; a removed member requires a separate fence",
                    ));
                }
                &old.revision
                    .as_ref()
                    .ok_or_else(|| invalid("unversioned freeze: migration required"))?
                    .id
            }
        };
        let revision = revision(
            self.chain,
            &self.repo,
            &self.roster,
            &always_on,
            predecessor,
            self.limits,
        )?;
        Ok(LaneStage {
            members: self.roster.clone(),
            always_on,
            staged_ms: self.now,
            revision: Some(revision),
        })
    }

    fn peer(&self, did: &str) -> Option<crossing::Statement> {
        let cached = self.cache.devices.get(did)?;
        let s = SignedStatement::verified(&cached.statement.to_bytes(), did)
            .ok()?
            .statement;
        (s.chain_root == self.chain && s.repository == self.repo && !s.stores.is_empty())
            .then_some(s)
    }

    fn observed_vote(&self) -> Option<LaneFreeze> {
        self.roster
            .iter()
            .filter(|d| **d != self.me)
            .find_map(|did| self.peer(did)?.lane_v1)
    }

    fn valid_terms(&self, vote: &LaneFreeze) -> bool {
        self.roster.contains(&self.me)
            && self.roster.contains(self.chain)
            && vote.members == self.roster
            && !vote.always_on.is_empty()
            && vote.always_on.is_subset(&self.roster)
            && vote.revision.as_ref().is_some_and(|rev| {
                revision(
                    self.chain,
                    &self.repo,
                    &self.roster,
                    &vote.always_on,
                    &rev.predecessor,
                    self.limits,
                )
                .is_ok_and(|expected| expected == *rev)
            })
    }

    fn activation(&self) -> Option<u64> {
        let f = self.local.as_ref().filter(|f| self.valid_terms(f))?;
        let mut last = f.frozen_ms;
        for did in self.roster.iter().filter(|d| **d != self.me) {
            let other = self.peer(did)?.lane_v1?;
            if other.members != f.members
                || other.always_on != f.always_on
                || other.revision != f.revision
            {
                return None;
            }
            last = last.max(other.frozen_ms);
        }
        let wait = 600u64
            .checked_add(self.limits.max_skew_s)?
            .checked_add(self.limits.fence_margin_s)?;
        last.checked_add(wait.checked_mul(1000)?)
    }

    fn matches_vote(&self, did: &str, want: &LaneStage) -> bool {
        self.peer(did).and_then(|s| s.lane_v1).is_some_and(|f| {
            f.members == want.members
                && f.always_on == want.always_on
                && f.revision == want.revision
        })
    }

    fn can_propose(&self, want: &LaneStage) -> bool {
        if self.local.is_none() {
            return self.observed_vote().is_none()
                || (self.me != self.chain && self.matches_vote(self.chain, want));
        }
        if !self
            .local
            .as_ref()
            .is_some_and(|vote| self.valid_terms(vote))
        {
            return false;
        }
        self.activation().is_some_and(|t| t <= self.now)
            // After the first vote, slower peers see mixed epochs. They may
            // finish that exact successor but no competing one.
            || (self.me != self.chain && self.matches_vote(self.chain, want))
    }

    fn blockers(
        &self,
        root: &Path,
        heads: &HeadTable,
        events: &eprfs_peer::LeaseStore,
        want: &LaneStage,
    ) -> BTreeMap<String, &'static str> {
        let ttl = crate::flow::carry::DeviceFold::read(root)
            .freshness_s
            .unwrap_or_default()
            .saturating_mul(1000);
        let current = |r: &LaneStage| {
            r.revision == want.revision
                && r.members == want.members
                && r.always_on == want.always_on
                && self
                    .now
                    .checked_sub(r.staged_ms)
                    .is_some_and(|age| age < STAGE_LIFETIME_MS)
        };
        let mut problems = BTreeMap::new();
        for did in &self.roster {
            let reason = if *did == self.me {
                (!self.stage.as_ref().is_some_and(current))
                    .then_some("local stage missing, expired or different")
            } else if !self
                .cache
                .devices
                .get(did)
                .zip(heads.devices.get(did))
                .is_some_and(|(cached, head)| {
                    cached.seq <= head.seq
                        && cached.root == head.root.to_string()
                        && heads.channel.advertised.get(did) == Some(&head.seq)
                        && self
                            .now
                            .checked_sub(head.folded_at)
                            .is_some_and(|age| age < ttl)
                        && !head.nack.lease_incomplete()
                        && events.fold_coverage(did, head)
                            == eprfs_peer::FoldCoverageState::Complete
                })
            {
                Some("missing, stale or incomplete accepted head")
            } else if self.matches_vote(did, want) {
                None
            } else if did == self.chain {
                Some("lineage root must acknowledge first")
            } else if self
                .peer(did)
                .and_then(|s| s.lane_ready_v1)
                .as_ref()
                .is_some_and(current)
            {
                None
            } else {
                Some("signed stage missing, expired or different")
            };
            if let Some(reason) = reason {
                problems.insert(did.clone(), reason);
            }
        }
        problems
    }
}

fn lane_events(root: &Path) -> PeerResult<eprfs_peer::LeaseStore> {
    if !root.join(".eprfs/status/flows.jsonl").is_file() {
        return Err(invalid(
            "no served flow log to inspect for outstanding leases",
        ));
    }
    let store = crate::flow::ledger_view::open_raw_for_crossing(root)
        .map_err(eprfs_peer::PeerError::FlowStore)?;
    Ok(eprfs_peer::lease_events(&store)?)
}

fn limits(root: &Path, heads: &HeadTable) -> PeerResult<Settlement> {
    let path = heads
        .rules
        .as_ref()
        .map_or_else(|| root.join(super::POLICY_REL), |s| s.policy.clone());
    let scope = StewardScope::from_policy_file(&path)?;
    if !scope.covers(LANE) {
        return Err(invalid("dev-integration must be steward-scoped"));
    }
    Ok(scope.settlement())
}

fn holds(
    state: &Agreement<'_>,
    admission: &Admission,
    heads: &HeadTable,
    events: &eprfs_peer::LeaseStore,
) -> PeerResult<Option<eprfs_peer::LeaseVerdict>> {
    // An outstanding claim counts even if a policy transition has already
    // made it ineffective. Do not start another transition on top of it.
    Ok(eprfs_peer::steward_lease_view(
        &state.me,
        events,
        heads,
        admission,
        state.now,
        state.limits,
    )?
    .remove(LANE))
}

pub(super) fn prepare(args: &[String], verb: &str) -> PeerResult<ExitCode> {
    let unstage = verb == "lane-unstage";
    let freeze = verb == "lane-freeze";
    if args
        .chunks(2)
        .any(|pair| pair.len() != 2 || !(pair[0] == "--root" || (!unstage && pair[0] == "--peer")))
    {
        return Err(invalid(format!("unsupported argument to {verb}")));
    }
    let options = Options::parse(args)?;
    let root = &options.root;
    let device = Device::open(root, None)?;
    let dir = &device.peer_dir;
    crossing::served_store_authority_in(dir, crossing::invoking_checkout().as_deref(), root)
        .map_err(|e| invalid(e.to_string()))?;
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("lane-transition.lock"))?;
    let _guard = elohim_device_runtime::flock::Flock::try_exclusive(file)?
        .map_err(|_| invalid("another local lane transition is in progress"))?;
    let admission = device.admission()?;
    let heads = HeadTable::load(dir)?;
    let state = Agreement::load(
        root,
        &device,
        &admission,
        super::unix_ms(),
        limits(root, &heads)?,
    )?;
    if unstage {
        let Some(s) = &state.stage else {
            return Err(invalid("no local readiness staged"));
        };
        if state
            .local
            .as_ref()
            .is_some_and(|f| f.revision == s.revision)
            || state.matches_vote(state.chain, s)
        {
            return Err(invalid("binding agreement already started; complete this revision before proposing a successor"));
        }
        std::fs::remove_file(dir.join(READY))?;
        std::fs::File::open(dir)?.sync_all()?;
        println!("readiness withdrawn locally. Restart the peer to publish the change.");
        return Ok(ExitCode::SUCCESS);
    }
    let stage = state.proposal(options.peers.into_iter().collect())?;
    if !state.can_propose(&stage) {
        return Err(invalid(
            "prior revision is incomplete or draining; finish it before proposing a successor",
        ));
    }
    if freeze {
        let events = lane_events(root)?;
        let problems = state.blockers(root, &heads, &events, &stage);
        if !problems.is_empty() {
            return Err(invalid(format!(
                "lane readiness incomplete: {problems:?}. No freeze written"
            )));
        }
        if holds(&state, &admission, &heads, &events)?.is_some() {
            return Err(invalid(
                "dev-integration has an outstanding claim; drain it first",
            ));
        }
    }
    let vote = freeze.then(|| LaneFreeze {
        members: stage.members.clone(),
        always_on: stage.always_on.clone(),
        frozen_ms: super::unix_ms(),
        revision: stage.revision.clone(),
    });
    let signed = crossing::Statement {
        version: crossing::STATEMENT_VERSION.into(),
        device: state.me,
        chain_root: state.chain.to_owned(),
        repository: state.repo,
        stores: Vec::new(),
        lane_v1: vote,
        lane_ready_v1: (!freeze).then_some(stage),
        awareness_v1: None,
    }
    .sign(|message| device.key.sign(message));
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(&signed.to_bytes())?;
    file.as_file().sync_all()?;
    let path = dir.join(if freeze { FILE } else { READY });
    if freeze && state.local.is_none() {
        file.persist_noclobber(path).map_err(|e| e.error)?;
    } else {
        file.persist(path).map_err(|e| e.error)?;
    }
    std::fs::File::open(dir)?.sync_all()?;
    if freeze {
        println!("dev-integration paused locally. Restart the peer to publish the signed acknowledgement.");
    } else {
        println!("readiness staged for one hour. Current rules remain in force. Restart the peer to publish.");
    }
    Ok(ExitCode::SUCCESS)
}

pub(super) fn policy(
    root: &Path,
    device: &Device,
    admission: &Admission,
    now: u64,
    settlement: Settlement,
) -> PeerResult<Option<LanePresence>> {
    if !device.peer_dir.join(FILE).try_exists()?
        && !BindingCache::load(root)
            .devices
            .values()
            .any(|cached| cached.statement.statement.lane_v1.is_some())
    {
        return Ok(None);
    }
    let state = Agreement::load(root, device, admission, now, settlement)?;
    let active_from_ms = state.activation().filter(|start| *start <= now);
    // A peer's vote can pause legacy claims, never enable the new rules.
    // This includes a device which has lost its own durable file.
    let vote = state.local.clone().or_else(|| state.observed_vote());
    Ok(vote.map(|f| LanePresence {
        always_on: f.always_on,
        active_from_ms,
        revision: f.revision.map(|r| r.id),
    }))
}

pub(super) fn status(args: &[String]) -> PeerResult<ExitCode> {
    let options = Options::parse(args)?;
    let heads = HeadTable::load(&super::peer_dir()?)?;
    let root = &heads
        .store
        .as_ref()
        .ok_or_else(|| invalid("no served store"))?
        .root;
    let device = Device::open(root, options.handle.as_deref())?;
    let admission = device.admission()?;
    let state = Agreement::load(
        root,
        &device,
        &admission,
        super::unix_ms(),
        limits(root, &heads)?,
    )?;
    let events = lane_events(root)?;
    let hold = holds(&state, &admission, &heads, &events)?;
    let start = state.activation();
    let phase = match (&state.local, start) {
        (None, _) if state.observed_vote().is_some() => "awaiting-local-acknowledgement",
        (None, _) => "legacy",
        (Some(f), _) if f.revision.is_none() => "unversioned-freeze",
        (Some(f), _) if !state.valid_terms(f) => "terms-mismatch",
        (_, None) => "awaiting-agreement",
        (_, Some(t)) if t > state.now => "draining",
        _ => "active",
    };
    let observed = state.observed_vote();
    let target = state.local.as_ref().or(observed.as_ref());
    let mut missing = Vec::new();
    let mut evidence = BTreeMap::new();
    for did in &state.roster {
        let (vote, stage) = if *did == state.me {
            (state.local.clone(), state.stage.clone())
        } else {
            state
                .peer(did)
                .map(|s| (s.lane_v1, s.lane_ready_v1))
                .unwrap_or_default()
        };
        if target.is_some_and(|want| {
            !vote.as_ref().is_some_and(|f| {
                f.revision == want.revision
                    && f.members == want.members
                    && f.always_on == want.always_on
            })
        }) {
            missing.push(did);
        }
        evidence.insert(
            did,
            json!({
                "agreement": vote,
                "termsMatch": vote.as_ref().map(|f| state.valid_terms(f)),
                "stage": stage,
                "stageCurrent": stage.as_ref().is_some_and(|s| {
                    state.now.checked_sub(s.staged_ms).is_some_and(|age| age < STAGE_LIFETIME_MS)
                }),
            }),
        );
    }
    let staged = state.stage.as_ref().filter(|s| {
        !state
            .local
            .as_ref()
            .is_some_and(|f| f.revision == s.revision)
    });
    let mut blockers = BTreeMap::new();
    let mut ready_to_ack = false;
    let mut reason = None;
    if let Some(stage) = staged {
        match state.proposal(stage.always_on.clone()) {
            Ok(want) => {
                blockers = state.blockers(root, &heads, &events, &want);
                let permitted = state.can_propose(&want);
                if !permitted {
                    reason =
                        Some("incomplete, draining or incompatible prior agreement".to_owned());
                }
                ready_to_ack = permitted && blockers.is_empty() && hold.is_none();
            }
            Err(error) => reason = Some(error.to_string()),
        }
    }
    let out: Value = json!({
        "phase":phase, "device":state.me, "firstAcknowledgement":state.chain,
        "roster":state.roster, "nowMs":state.now, "activeFromMs":start,
        "agreement":state.local, "proposed":staged, "missingAgreements":missing,
        "stageBlockers":blockers, "outstanding":hold, "readyToAcknowledge":ready_to_ack,
        "proposalError":reason, "memberEvidence":evidence, "confirmWaitS":state.limits.confirm_wait_s,
        "maxSkewS":state.limits.max_skew_s, "fenceMarginS":state.limits.fence_margin_s,
    });
    if options.json {
        println!("{out}");
    } else {
        println!("{}", serde_json::to_string_pretty(&out)?);
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revisiting_the_same_roles_does_not_revive_a_retired_revision() {
        let roster = BTreeSet::from(["a".into(), "b".into()]);
        let limits = Settlement::default();
        let rev = |old: &str, role: &str| {
            revision(
                "a",
                "repo",
                &roster,
                &BTreeSet::from([role.into()]),
                old,
                limits,
            )
            .unwrap()
        };
        let one = rev("legacy", "a");
        let two = rev(&one.id, "b");
        let three = rev(&two.id, "a");
        assert_ne!(three.id, one.id);
        assert_eq!(two.predecessor, one.id);
        assert_ne!(rev(&one.id, "a"), two);
        let changed = Settlement {
            max_skew_s: 31,
            ..limits
        };
        assert_ne!(
            one,
            revision(
                "a",
                "repo",
                &roster,
                &BTreeSet::from(["a".into()]),
                "legacy",
                changed
            )
            .unwrap()
        );
    }

    #[test]
    fn a_second_transition_waits_for_the_previous_drain_and_full_roster() {
        let mut state = Agreement {
            me: "a".into(),
            chain: "a",
            repo: "repo".into(),
            roster: BTreeSet::from(["a".into()]),
            now: 1_000,
            limits: Settlement::default(),
            local: None,
            stage: None,
            cache: BindingCache::default(),
        };
        let proposal = state.proposal(state.roster.clone()).unwrap();
        state.local = Some(LaneFreeze {
            members: proposal.members,
            always_on: proposal.always_on,
            revision: proposal.revision,
            frozen_ms: state.now,
        });
        assert_eq!(state.activation(), Some(661_000));
        let next = state.proposal(state.roster.clone()).unwrap();
        assert!(!state.can_propose(&next));
        state.now = 661_000;
        assert!(state.can_propose(&next));
        state.roster.insert("b".into());
        assert_eq!(state.activation(), None);
        assert!(state.proposal(state.roster.clone()).is_err());
    }
}
