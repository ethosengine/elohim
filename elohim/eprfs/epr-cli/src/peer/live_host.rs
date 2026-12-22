//! A standing, short-lived resource delegation for a private station room.
//! The root authorizes a set, each host installs it, Ark supplies the local
//! ceiling. A signed landing role has no meaning here.
use super::{verifier, Device, PeerCliError, PeerResult};
use crate::flow::{self, ledger_view::LocalFlowStore};
use chrono::{DateTime, Utc};
use elohim_epr_rea::{
    AgentRef, Bound, Commitment, CommitmentState, FlowRecord, FlowStore, ReaVerb, ResourceSpec,
};
use eprfs_peer::live::{station_room, Options, ReaderHost};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fs, io::Write, path::Path, process::ExitCode, sync::Arc};

mod evidence;
mod standing;
const FILE: &str = "live-hosts-v1.json";
const SCOPE: &str = "delegates-compute/live-session@1";
const DAY: u64 = 86_400_000;
const CAP: usize = 16;

fn invalid(e: impl std::fmt::Display) -> PeerCliError {
    PeerCliError::InvalidArguments(e.to_string())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Terms {
    chain: String,
    repository: String,
    issued: u64,
    hosts: BTreeSet<String>,
    // Omission keeps the v1 signing bytes and its one-day deadline identical.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    standing: Option<standing::Charter>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Agreement {
    terms: Terms,
    signature: Vec<u8>,
}

impl Terms {
    fn bytes(&self) -> PeerResult<Vec<u8>> {
        let mut bytes = SCOPE.as_bytes().to_vec();
        bytes.push(0);
        serde_json::to_writer(&mut bytes, self).map_err(invalid)?;
        Ok(bytes)
    }
    fn expires(&self) -> u64 {
        self.standing
            .as_ref()
            .map_or_else(|| self.issued.saturating_add(DAY), |c| c.until)
    }
    fn slots(&self) -> usize {
        self.standing.as_ref().map_or(CAP, |c| c.slots)
    }
    fn record(&self, host: &str) -> PeerResult<FlowRecord> {
        let stamp = |ms| DateTime::<Utc>::from_timestamp_millis(ms).map(|t| t.to_rfc3339());
        let room = station_room(&self.chain, &self.repository);
        Ok(FlowRecord::Commitment(Commitment {
            action: ReaVerb::Use,
            provider: AgentRef(self.chain.clone()),
            receiver: AgentRef(host.into()),
            resource_spec: ResourceSpec {
                quantity: None,
                classified_as: {
                    let mut tags = vec![SCOPE.into(), room.to_string()];
                    if let Some(c) = &self.standing {
                        tags.push(c.collective.clone());
                        tags.extend(c.readers.iter().map(|did| format!("reader:{did}")));
                        tags.push("self-issue/live-session@1".into());
                    }
                    tags
                },
            },
            in_scope_of: flow::repository::scope_of(&AgentRef(self.repository.clone()))
                .map_err(invalid)?,
            state: CommitmentState::Active,
            satisfies: Vec::new(),
            valid_from: stamp(self.issued as i64),
            valid_until: stamp(self.expires() as i64),
            bound: Some(Bound {
                limit: self.slots() as f64,
                unit: "concurrent-focus-senders".into(),
                threshold_pct: 85.,
                sense: None,
                source: None,
            }),
        }))
    }
}

impl Agreement {
    fn verify(&self, device: &Device, repo: &str, now: u64) -> PeerResult<Vec<ReaderHost>> {
        let t = &self.terms;
        if t.chain != device.lineage.chain_root
            || t.repository != repo
            || t.hosts.len() > CAP
            || !t.current(now)
            || !verifier()(&t.chain, &t.bytes()?, &self.signature)
        {
            return Err(invalid(
                "wrong room, expired or unsigned live hosting agreement",
            ));
        }
        let a = device.admission()?;
        if t.standing
            .as_ref()
            .is_some_and(|c| !c.readers.contains(&device.key.did_key()))
            || !a.admits_device(&device.key.did_key())
            || !a.admits_device(&t.chain)
        {
            return Err(invalid("unadmitted device or issuer"));
        }
        t.hosts
            .iter()
            .map(|did| {
                if !a.admits_device(did) {
                    return Err(invalid("host outside admitted reader roster"));
                }
                Ok(ReaderHost {
                    device: did.clone(),
                    room: station_room(&t.chain, repo).0,
                    reader: true,
                    reachable: true,
                    commitment: t.record(did)?.cid().map_err(invalid)?.to_string(),
                    expires_ms: t.expires(),
                    max_senders: t.slots(),
                    household: None,
                    device_kind: None,
                })
            })
            .collect()
    }
}

fn load(path: &Path) -> PeerResult<Agreement> {
    let data = fs::read(path).map_err(invalid)?;
    if data.len() > 16384 {
        return Err(invalid("oversized hosting agreement"));
    }
    serde_json::from_slice(&data).map_err(invalid)
}

pub(super) fn run(args: &[String]) -> PeerResult<ExitCode> {
    let root = std::env::current_dir().map_err(invalid)?;
    let d = Device::open(&root, None)?;
    let repository = flow::repository_agent(&root).map_err(invalid)?.0;
    let now = super::unix_ms();
    let path = d.peer_dir.join(FILE);
    match args {
        [verb, args @ ..] if verb == "issue" || verb == "delegate" => {
            let (standing, hosts) = if verb == "delegate" {
                let [collective, slots, days, participants @ ..] = args else {
                    return Err(invalid("delegate COLLECTIVE SLOTS DAYS HOST_DID ... [--readers DID ...]"));
                };
                let (hosts, readers) = match participants.iter().position(|s| s == "--readers") {
                    Some(i) if i + 1 == participants.len() => return Err(invalid("name at least one additional reader")),
                    Some(i) => (&participants[..i], &participants[i + 1..]),
                    None => (participants, &[][..]),
                };
                if hosts.is_empty() {
                    return Err(invalid("name at least one host"));
                }
                // Roster membership authenticates a device. Only an explicit
                // selection admits it to this room, even on direct fallback.
                let mut charter = standing::Charter::new(collective, slots, days, now)?;
                charter.readers.insert(d.lineage.chain_root.clone());
                let roster = d.admission()?;
                for did in hosts.iter().chain(readers) {
                    if !roster.admits_device(did) {
                        return Err(invalid("reader outside admitted device roster"));
                    }
                    charter.readers.insert(did.clone());
                }
                (Some(charter), hosts)
            } else {
                (None, args)
            };
            if d.key.did_key() != d.lineage.chain_root {
                return Err(invalid("the roster root must sign hosting terms"));
            }
            let terms = Terms {
                chain: d.lineage.chain_root.clone(),
                repository: repository.clone(),
                issued: now,
                standing,
                hosts: hosts.iter().cloned().collect(),
            };
            let agreement = Agreement {
                signature: d.key.sign(&terms.bytes()?),
                terms,
            };
            let eligible = agreement.verify(&d, &repository, now)?;
            flow::intend::served_store_guard(&root).map_err(invalid)?;
            let rows = eligible
                .iter()
                .map(|h| agreement.terms.record(&h.device))
                .collect::<PeerResult<Vec<_>>>()?;
            if !rows.is_empty() {
                LocalFlowStore::open(&root)
                    .map_err(invalid)?
                    .transaction()
                    .map_err(invalid)?
                    .append_batch(rows)
                    .map_err(invalid)?;
            }
            println!("{}", serde_json::to_string(&agreement).map_err(invalid)?);
        }
        [verb, file] if verb == "install" => {
            let agreement = load(Path::new(file))?;
            agreement.verify(&d, &repository, now)?;
            let _lock = super::ServeLock::acquire(&d.peer_dir)?;
            if path.exists() {
                let old = load(&path)?;
                if old.terms.issued >= agreement.terms.issued {
                    return Err(invalid("hosting agreement must advance"));
                }
            }
            let tmp = path.with_extension("new");
            let mut f = fs::File::create(&tmp).map_err(invalid)?;
            f.write_all(&serde_json::to_vec(&agreement).map_err(invalid)?)
                .map_err(invalid)?;
            f.sync_all().map_err(invalid)?;
            fs::rename(tmp, &path).map_err(invalid)?;
            fs::File::open(&d.peer_dir)
                .and_then(|dir| dir.sync_all())
                .map_err(invalid)?;
            println!("Hosting agreement installed. Start the peer through Ark.");
            if let Some(c) = &agreement.terms.standing {
                println!("{} may use up to {} live-session slots until {} ms UTC. Hosting starts only after live-host contribute SLOTS. Choose 0 to withdraw. For example, epr device offer --share 200 --availability always-on reserves 80% for personal work. Choose your own share. Ark enforcement is required.",c.collective,c.slots,c.until);
            }
        }
        [verb, slots] if verb == "contribute" => {
            let agreement = load(&path)?;
            let hosts = agreement.verify(&d, &repository, now)?;
            let host = hosts
                .iter()
                .find(|h| h.device == d.key.did_key())
                .ok_or_else(|| invalid("not a designated host"))?;
            standing::accept(&d, host, slots)?;
        }
        [verb] if verb == "evidence" => {
            let agreement = load(&path)?;
            let hosts = agreement.verify(&d, &repository, now)?;
            let host = hosts
                .iter()
                .find(|h| h.device == d.key.did_key())
                .ok_or_else(|| invalid("not a designated host"))?;
            let runtime =
                eprfs_peer::live::diagnostics(&d.peer_dir, &d.lineage.chain_root, &repository)
                    .map_err(invalid)?;
            println!("{}", evidence::record(&root, host, &repository, &runtime)?);
        }
        [verb] if verb == "status" => {
            let agreement = path.exists().then(|| load(&path)).transpose()?;
            let verified = agreement
                .as_ref()
                .map(|g| g.verify(&d, &repository, now))
                .transpose();
            let refusal = verified.as_ref().err().map(ToString::to_string);
            let hosts = verified.ok().flatten().unwrap_or_default();
            let standing = agreement.as_ref().and_then(|a| a.terms.standing.as_ref());
            let offer = hosts
                .iter()
                .find(|h| h.device == d.key.did_key())
                .map(|h| standing::offer(&d.peer_dir, h, standing.is_some()));
            let bounded = crate::device::supervise::bounded_peer(&root, None);
            let local_refusal = match offer {
                None => Some("no authorized local host".to_string()),
                Some(0) => Some("no contribution for this commitment".to_string()),
                Some(_) if !bounded => Some("bounded peer unavailable".to_string()),
                Some(_) if standing.is_some() => crate::device::admit::relay_admission().err(),
                Some(_) => None,
            };
            println!(
                "{}",
                serde_json::json!({"authorized":hosts.iter().map(|h|&h.device).collect::<Vec<_>>(),
                "expiresMs":agreement.as_ref().map(|a|a.terms.expires()),
                "standing":standing,"offeredSlots":offer,"refusal":refusal,
                "localCapacityRefusal":local_refusal,"relayFrameBudgetBytes":eprfs_peer::live::RELAY_FRAME_BUDGET,
                "service":SCOPE,"recipient":repository,
                "commitments":hosts.iter().map(|h|&h.commitment).collect::<Vec<_>>(),
                "runtime":eprfs_peer::live::diagnostics(&d.peer_dir,&d.lineage.chain_root,&repository).ok(),
                "adjust":"live-host contribute SLOTS (0 withdraws). Example: 3 of 16 slots, approximately 20%.","boundedPeer":bounded})
            );
        }
        _ => {
            return Err(invalid(
                "live-host issue [HOST_DID ...] | delegate COLLECTIVE SLOTS DAYS HOST_DID ... [--readers DID ...] | install FILE | contribute SLOTS | status | evidence",
            ))
        }
    }
    Ok(ExitCode::SUCCESS)
}

pub(super) fn configure(options: &mut Options, device: &Device, root: &Path) {
    let path = device.peer_dir.join(FILE);
    if matches!(path.try_exists(), Ok(false)) {
        return;
    }
    // A failed host check must never turn a restricted room into an open
    // roster. A valid signature still bounds readers after the lease ends.
    options.readers = Some(Arc::default());
    match load(&path).and_then(|a| {
        let t = &a.terms;
        if t.chain == device.lineage.chain_root
            && t.repository == options.repository
            && verifier()(&t.chain, &t.bytes()?, &a.signature)
        {
            options.readers = t.standing.as_ref().map(|c| Arc::new(c.readers.clone()));
        }
        a.verify(device, &options.repository, super::unix_ms())
            .map(|hosts| (hosts, a))
    }) {
        Ok((hosts, agreement)) => {
            let standing = agreement.terms.standing.is_some();
            if let Some(host) = hosts.iter().find(|h| h.device == device.key.did_key()) {
                options.contribution = Some(standing::provider(device, host.clone(), agreement));
            }
            options.serve = hosts.iter().any(|h| h.device == device.key.did_key());
            options.hosts = hosts;
            let root = root.to_owned();
            options.envelope = Some(Arc::new(move || {
                crate::device::supervise::bounded_peer(&root, Some(std::process::id()))
                    && (!standing || crate::device::admit::relay_admission().is_ok())
            }));
        }
        Err(e) => eprintln!("live hosting disabled: {e}"),
    }
}

/// The stored samples of the two hosting files, and the readers that judge them.
#[cfg(test)]
pub(crate) mod sample {
    use super::*;
    use crate::device_key::DeviceKey;

    pub(crate) use standing::{read_consent, sample_consent as consent};

    /// An agreement with every field set, signed by `root` as `live-host delegate` signs one.
    pub(crate) fn agreement(root: &DeviceKey) -> Vec<u8> {
        let terms = Terms {
            chain: root.did_key(),
            repository: "repo:sample/one".into(),
            issued: 1_700_000_000_000,
            hosts: BTreeSet::from(["did:key:host".into()]),
            standing: Some(standing::Charter {
                collective: "collective:sample/one".into(),
                readers: BTreeSet::from(["did:key:reader".into()]),
                until: 1_700_000_086_400_000,
                slots: 2,
            }),
        };
        serde_json::to_vec(&Agreement {
            signature: root.sign(&terms.bytes().expect("terms to sign")),
            terms,
        })
        .expect("agreement JSON")
    }

    /// The agreement loads and its chain root signed its terms.
    pub(crate) fn read_agreement(path: &Path) -> Result<(), String> {
        let read = load(path).map_err(|error| error.to_string())?;
        let signed = read.terms.bytes().map_err(|error| error.to_string())?;
        if !verifier()(&read.terms.chain, &signed, &read.signature) {
            return Err("the hosting agreement's signature does not verify".into());
        }
        Ok(())
    }
}
