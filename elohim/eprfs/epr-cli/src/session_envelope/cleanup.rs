//! Seal and release under the device guard, then witness outside it.
//! A sealed generation cannot do new work or admit a successor until closed.
use super::{
    berth, berth_path, covenant, envelope, err, home, json, note, state_root, verify_release,
    BTreeMap, Envelope, ExitCode, Path, PathBuf, Result, Store,
};

fn prepare(store: &Store, mut record: Envelope) -> Result<Envelope> {
    if record.closed_at.is_some() && record.release_receipt.is_some() {
        return Ok(record);
    }
    if record.closed_at.is_none() {
        berth_path(&record)?;
        // Checkpoint the seal before release. Retry reuses it and never invents a grant/revocation.
        if record.covenant_seal.is_none() {
            let clauses = covenant::show(
                &state_root(&record),
                record.id(),
                &record.covenant_session(),
            )?;
            record.covenant_seal = Some(store.seal_covenant(&clauses).map_err(err)?);
            store.save(&record).map_err(err)?;
        }
        berth(&record, "unmoor")?;
    }
    // A legacy closed record has no receipt: only verification repeats, never unmooring.
    verify_release(store, &mut record)?;
    Ok(record)
}

fn witness(batch: &mut note::CloseWitnesses, record: &Envelope) -> Result<String> {
    let reason = format!(
        "session {} closed; opened {}; covenant {}",
        record.covenant_session(),
        record.opened_at,
        record.covenant_seal.as_deref().unwrap_or_default()
    );
    batch.witness(&reason).map_err(err)
}

// Never take a session lock under a ledger transaction. Re-read the checkpoint:
// a concurrent retry may have finished, or a successor may already own the id.
fn finish(key: &Path, prepared: &Envelope, cid: String) -> Result<Envelope> {
    let store = Store::lock(key).map_err(err)?;
    let mut current = store
        .read(prepared.id())
        .map_err(err)?
        .ok_or("closing session disappeared")?;
    if current.generation != prepared.generation
        || current.covenant_seal != prepared.covenant_seal
        || current.release_receipt != prepared.release_receipt
        || current.repository != prepared.repository
        || current.opened_at != prepared.opened_at
    {
        return Err("session changed during close".into());
    }
    if current.closed_at.is_none() {
        current.witness = Some(cid);
        current.closed_at = Some(envelope::now());
        store.save(&current).map_err(err)?;
    }
    Ok(current)
}

pub(super) fn close(store: Store, record: Envelope) -> Result<Envelope> {
    let record = prepare(&store, record)?;
    drop(store);
    if record.closed_at.is_some() {
        return Ok(record);
    }
    let cid = match &record.witness {
        Some(cid) => cid.clone(),
        None => witness(
            &mut note::CloseWitnesses::open(&state_root(&record)).map_err(err)?,
            &record,
        )?,
    };
    finish(&home()?, &record, cid)
}

fn prepare_dead(key: &Path, proc_root: &Path, seen: &Envelope) -> Result<Option<Envelope>> {
    let store = Store::lock(key).map_err(err)?;
    let Some(record) = store.read(seen.id()).map_err(err)? else {
        return Ok(None);
    };
    if record.generation != seen.generation
        || record.closed_at.is_some()
        || !record.owner_dead(proc_root)
    {
        return Ok(None);
    }
    prepare(&store, record).map(Some)
}

pub(super) fn collect(key: &Path, proc_root: &Path) -> Result<ExitCode> {
    let candidates = Store::shared(key).map_err(err)?.records().map_err(err)?;
    let mut groups: BTreeMap<PathBuf, Vec<Envelope>> = BTreeMap::new();
    let mut failed = Vec::new();
    let mut closed = Vec::new();
    for seen in candidates {
        if seen.closed_at.is_some() || !seen.owner_dead(proc_root) {
            continue;
        }
        match prepare_dead(key, proc_root, &seen) {
            Ok(Some(record)) => groups.entry(state_root(&record)).or_default().push(record),
            Ok(None) => (),
            Err(error) => failed.push(json!({"session":seen.id(),"error":error})),
        }
    }
    for (root, group) in groups {
        let mut pending = Vec::new();
        {
            let mut batch = note::CloseWitnesses::open(&root).map_err(err);
            for record in group {
                let result = if let Some(cid) = &record.witness {
                    Ok(cid.clone())
                } else {
                    match &mut batch {
                        Ok(batch) => witness(batch, &record),
                        Err(error) => Err(error.clone()),
                    }
                };
                pending.push((record, result));
            }
        }
        for (record, result) in pending {
            match result.and_then(|cid| finish(key, &record, cid)) {
                Ok(record) => closed.push(record),
                Err(error) => failed.push(json!({"session":record.id(),"error":error})),
            }
        }
    }
    let succeeded = failed.is_empty();
    let value = json!({"closed":closed,"failed":failed});
    println!("{}", serde_json::to_string_pretty(&value).map_err(err)?);
    Ok(if succeeded {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
