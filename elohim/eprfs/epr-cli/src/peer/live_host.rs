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
    fn record(&self, host: &str) -> PeerResult<FlowRecord> {
        let stamp = |ms| DateTime::<Utc>::from_timestamp_millis(ms).map(|t| t.to_rfc3339());
        let room = station_room(&self.chain, &self.repository);
        Ok(FlowRecord::Commitment(Commitment {
            action: ReaVerb::Use,
            provider: AgentRef(self.chain.clone()),
            receiver: AgentRef(host.into()),
            resource_spec: ResourceSpec {
                quantity: None,
                classified_as: vec![SCOPE.into(), room.to_string()],
            },
            in_scope_of: flow::repository::scope_of(&AgentRef(self.repository.clone()))
                .map_err(invalid)?,
            state: CommitmentState::Active,
            satisfies: Vec::new(),
            valid_from: stamp(self.issued as i64),
            valid_until: stamp(self.issued.saturating_add(DAY) as i64),
            bound: Some(Bound {
                limit: CAP as f64,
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
            || now.checked_sub(t.issued).is_none_or(|age| age >= DAY)
            || !verifier()(&t.chain, &t.bytes()?, &self.signature)
        {
            return Err(invalid(
                "wrong room, expired or unsigned live hosting agreement",
            ));
        }
        let a = device.admission()?;
        if !a.admits_device(&device.key.did_key()) || !a.admits_device(&t.chain) {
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
                    expires_ms: t.issued + DAY,
                    max_senders: CAP,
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
        [verb, hosts @ ..] if verb == "issue" => {
            if d.key.did_key() != d.lineage.chain_root {
                return Err(invalid("the roster root must sign hosting terms"));
            }
            let terms = Terms {
                chain: d.lineage.chain_root.clone(),
                repository: repository.clone(),
                issued: now,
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
        }
        [verb] if verb == "status" => {
            let hosts = if path.exists() {
                load(&path)?.verify(&d, &repository, now)?
            } else {
                vec![]
            };
            println!(
                "{}",
                serde_json::json!({"authorized":hosts.iter().map(|h|&h.device).collect::<Vec<_>>(),
                "expiresMs":hosts.first().map(|h|h.expires_ms),"boundedPeer":crate::device::supervise::bounded_peer(&root,None)})
            );
        }
        _ => {
            return Err(invalid(
                "live-host issue [HOST_DID ...] | install FILE | status",
            ))
        }
    }
    Ok(ExitCode::SUCCESS)
}

pub(super) fn configure(options: &mut Options, device: &Device, root: &Path) {
    let path = device.peer_dir.join(FILE);
    if !path.exists() {
        return;
    }
    match load(&path).and_then(|a| a.verify(device, &options.repository, super::unix_ms())) {
        Ok(hosts) => {
            options.serve = hosts.iter().any(|h| h.device == device.key.did_key());
            options.hosts = hosts;
            let root = root.to_owned();
            options.envelope = Some(Arc::new(move || {
                crate::device::supervise::bounded_peer(&root, Some(std::process::id()))
            }));
        }
        Err(e) => eprintln!("live hosting disabled: {e}"),
    }
}
