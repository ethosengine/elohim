//! One-time dev-integration transition. No automatic enrollment, rollback or role changes.
use super::{Device, Options, PeerCliError, PeerResult};
use crate::flow::station_crossing::{BindingCache, LaneFreeze, SignedStatement};
use eprfs_peer::{Admission, LanePresence, Settlement};
use std::collections::BTreeSet;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

const FILE: &str = "lane-freeze-v1.json";

pub(super) fn local(
    dir: &Path,
    did: &str,
    chain: &str,
    repo: &str,
) -> PeerResult<Option<LaneFreeze>> {
    match std::fs::read(dir.join(FILE)) {
        Ok(bytes) => {
            let signed =
                SignedStatement::verified(&bytes, did).map_err(PeerCliError::InvalidArguments)?;
            let statement = signed.statement;
            if statement.chain_root != chain
                || statement.repository != repo
                || statement.lane_v1.is_none()
            {
                return Err(PeerCliError::InvalidArguments(
                    "lane freeze does not match this repository and device lineage".into(),
                ));
            }
            Ok(statement.lane_v1)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn members(admission: &Admission) -> BTreeSet<String> {
    admission.devices().into_iter().map(str::to_owned).collect()
}

pub(super) fn freeze(args: &[String]) -> PeerResult<ExitCode> {
    use crate::flow::station_crossing as crossing;
    if args
        .chunks(2)
        .any(|pair| pair.len() != 2 || !matches!(pair[0].as_str(), "--root" | "--peer"))
    {
        return Err(PeerCliError::InvalidArguments(
            "lane-freeze accepts only --peer DID and --root DIR".into(),
        ));
    }
    let options = Options::parse(args)?;
    let device = Device::open(&options.root, options.handle.as_deref())?;
    crossing::served_store_authority_in(
        &device.peer_dir,
        crossing::invoking_checkout().as_deref(),
        &options.root,
    )
    .map_err(|e| PeerCliError::InvalidArguments(e.to_string()))?;
    let admission = device.admission()?;
    let roster = members(&admission);
    let always_on: BTreeSet<_> = options.peers.iter().cloned().collect();
    if !roster.contains(&device.key.did_key())
        || always_on.is_empty()
        || !always_on.is_subset(&roster)
    {
        return Err(PeerCliError::InvalidArguments(
            "name the admitted always-on device DIDs with --peer".into(),
        ));
    }
    let path = device.peer_dir.join(FILE);
    let freeze = LaneFreeze {
        members: roster,
        always_on,
        frozen_ms: super::unix_ms(),
    };
    let mut file = tempfile::NamedTempFile::new_in(&device.peer_dir)?;
    let signed = crossing::Statement {
        version: crossing::STATEMENT_VERSION.into(),
        device: device.key.did_key(),
        chain_root: admission.chain_root().to_owned(),
        repository: crate::flow::repository_agent(&options.root)
            .map_err(|e| PeerCliError::InvalidArguments(e.to_string()))?
            .0,
        stores: Vec::new(),
        lane_v1: Some(freeze),
    }
    .sign(|message| device.key.sign(message));
    file.write_all(&signed.to_bytes())?;
    file.as_file().sync_all()?;
    file.persist_noclobber(path).map_err(|e| e.error)?;
    std::fs::File::open(&device.peer_dir)?.sync_all()?;
    println!("dev-integration frozen locally. Restart the upgraded peer to publish its signed agreement.");
    Ok(ExitCode::SUCCESS)
}

pub(super) fn policy(
    root: &Path,
    device: &Device,
    admission: &Admission,
    now: u64,
    settlement: Settlement,
) -> PeerResult<Option<LanePresence>> {
    let me = device.key.did_key();
    let repository = crate::flow::repository_agent(root).ok().map(|a| a.0);
    let Some(local) = local(
        &device.peer_dir,
        &me,
        admission.chain_root(),
        repository.as_deref().unwrap_or_default(),
    )?
    else {
        return Ok(None);
    };
    let cache = BindingCache::load(root);
    let active_from_ms = activation(&local, &members(admission), &me, now, settlement, |did| {
        let signed = &cache.devices.get(did)?.statement;
        let statement = SignedStatement::verified(&signed.to_bytes(), did)
            .ok()?
            .statement;
        if statement.chain_root != admission.chain_root()
            || Some(statement.repository) != repository
        {
            return None;
        }
        statement.lane_v1
    });
    Ok(Some(LanePresence {
        always_on: local.always_on,
        active_from_ms,
    }))
}

fn activation(
    local: &LaneFreeze,
    roster: &BTreeSet<String>,
    me: &str,
    now: u64,
    settlement: Settlement,
    receipt: impl Fn(&str) -> Option<LaneFreeze>,
) -> Option<u64> {
    if local.members != *roster
        || !roster.contains(me)
        || local.always_on.is_empty()
        || !local.always_on.is_subset(roster)
    {
        return None;
    }
    let mut last = local.frozen_ms;
    for did in roster.iter().filter(|did| *did != me) {
        let peer = receipt(did)?;
        if peer.members != *roster || peer.always_on != local.always_on {
            return None;
        }
        last = last.max(peer.frozen_ms);
    }
    let wait = 600u64
        .checked_add(settlement.max_skew_s)?
        .checked_add(settlement.fence_margin_s)?;
    let start = last.checked_add(wait.checked_mul(1000)?)?;
    (now >= start).then_some(start)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_partial_activation_or_early_restart() {
        let local = LaneFreeze {
            members: BTreeSet::from(["a".into(), "b".into()]),
            always_on: BTreeSet::from(["a".into()]),
            frozen_ms: 1000,
        };
        let check = |now, peer: Option<LaneFreeze>| {
            activation(
                &local,
                &local.members,
                "a",
                now,
                Settlement::default(),
                |_| peer.clone(),
            )
        };
        assert_eq!(check(u64::MAX, None), None);
        assert_eq!(check(600_999, Some(local.clone())), None);
        let mut other = local.clone();
        other.always_on.insert("b".into());
        assert_eq!(check(u64::MAX, Some(other)), None);
        assert!(check(1_000_000, Some(local.clone())).is_some());
    }
}
