//! Ephemeral focus is a session's latest open declaration while it remains
//! moored. Neither a file touch nor another session on this device can opt in.
use super::*;
use eprfs_peer::{LeaseEvent, LeaseKind};

pub(crate) fn work_focus(
    records: &[(Cid, FlowRecord)],
    limit_s: u64,
) -> BTreeMap<String, (String, u64)> {
    let offers = work::open(records);
    let mut ends = BTreeMap::new();
    let mut claims = BTreeMap::new();
    for (cid, r) in records {
        match r {
            FlowRecord::Event(e) if crate::flow::via_device(e).is_none() => {
                for fulfilled in &e.fulfills {
                    claims.remove(fulfilled);
                }
                if let Some(event) = LeaseEvent::from_event(e, 0) {
                    match event.kind {
                        LeaseKind::Moor => {
                            let ttl = event.ttl_s.unwrap_or(limit_s).min(limit_s);
                            ends.insert(
                                event.session,
                                event.at.saturating_add(ttl.saturating_mul(1000)),
                            );
                        }
                        LeaseKind::Unmoor => {
                            ends.remove(&event.session);
                        }
                        _ => {}
                    }
                }
            }
            FlowRecord::Commitment(c) if c.state == elohim_epr_rea::CommitmentState::Active => {
                if let Some((address, _)) = crossing::claim_station(c) {
                    if let Some(session) = c
                        .resource_spec
                        .classified_as
                        .iter()
                        .find_map(|t| t.strip_prefix("session:"))
                    {
                        claims.insert(*cid, (session.to_owned(), format!("station:{address}")));
                    }
                }
            }
            _ => {}
        }
    }
    let mut work = BTreeMap::new();
    for (id, _) in records.iter().rev() {
        let item = offers
            .get(id)
            .map(|o| (&o.session, &o.subject))
            .or_else(|| claims.get(id).map(|(s, a)| (s, a)));
        if let Some((session, station)) = item.filter(|(_, s)| s.starts_with("station:")) {
            if let Some(end) = ends.get(session) {
                work.entry(session.clone())
                    .or_insert_with(|| (station.clone(), *end));
            }
        }
    }
    work
}

pub(super) fn rows(root: &Path, rows: &mut Vec<Value>, issues: &mut Vec<String>) {
    let Ok(dir) = crate::peer::peer_dir() else {
        return;
    };
    if !dir.join("live.sock").exists() {
        return;
    }
    let fold = crate::flow::carry::DeviceFold::read(root);
    let (Some(admission), Ok(repo)) =
        (fold.admission.as_ref(), crate::flow::repository_agent(root))
    else {
        return;
    };
    let Ok(frames) = eprfs_peer::live::snapshot(&dir, admission.chain_root(), &repo.0) else {
        issues.push("live session unavailable".into());
        return;
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    for f in frames {
        if !admission.admits_device(&f.device) || !f.station.as_deref().is_some_and(work::valid) {
            continue;
        }
        let left = f
            .issued_ms
            .saturating_add(eprfs_peer::live::TTL_MS)
            .saturating_sub(now);
        if left > 0 {
            rows.push(json!({"subject":f.station,"session":f.session,"device":f.device,"relation":"focus",
                "activity":"unknown","evidence":"live session","currentView":true,"writes":[],
                "seenS":now.saturating_sub(f.issued_ms)/1000,"expiresInMs":left.min(eprfs_peer::live::TTL_MS)}));
        }
    }
}
