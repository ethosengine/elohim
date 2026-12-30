//! Read and compare the exact documents named by artifact keys, at self reach only.

use std::collections::BTreeMap;

use eprfs_core::FetchPolicy;
use eprfs_peer::RequestedHolder;

use super::*;

mod classify;
mod pair;
pub(super) use pair::held_method;

/// `inputs diff <key> <key> [...]`: the second positional is the second key; its flags are read
/// here and the rest go to the shared artifact options.
fn run_pair(subject: &str, second: &str, args: &[String]) -> ArtifactResult<ExitCode> {
    let mut flags = pair::PairFlags::default();
    let mut rest = Vec::new();
    let mut iter = args.iter();
    while let Some(flag) = iter.next() {
        match flag.as_str() {
            "--documents" => flags
                .documents
                .push(PathBuf::from(iter.next().ok_or_else(|| {
                    ArtifactError::InvalidArguments("--documents needs a directory".into())
                })?)),
            "--fetch" => flags.fetch = true,
            "--partial" => flags.partial = true,
            "--device" => {
                return Err(ArtifactError::InvalidArguments(
                    "inputs diff with two keys takes no --device: each key's record names its \
                     own device"
                        .into(),
                ))
            }
            _ => rest.push(flag.clone()),
        }
    }
    let options = Options::parse(&rest)?;
    match pair::diff_keys(subject, second, &flags, &options) {
        Ok(exit) => Ok(exit),
        Err(ArtifactError::InvalidArguments(why)) => Err(ArtifactError::InvalidArguments(why)),
        Err(error) => {
            if options.json {
                println!("{}", serde_json::json!({ "gap": error.to_string() }));
            }
            eprintln!("inputs unavailable: {error}");
            Ok(ExitCode::from(EXIT_GAP))
        }
    }
}

pub(super) fn run(args: &[String]) -> ArtifactResult<ExitCode> {
    if matches!(
        args.first().map(String::as_str),
        Some("--help" | "-h" | "help")
    ) {
        println!("{}", usage());
        return Ok(ExitCode::SUCCESS);
    }
    let verb = args.first().map(String::as_str);
    let subject = args
        .get(1)
        .ok_or_else(|| ArtifactError::InvalidArguments(usage()))?;
    if verb == Some("diff") {
        if let Some(second) = args.get(2).filter(|arg| !arg.starts_with("--")) {
            return run_pair(subject, second, &args[3..]);
        }
    }
    let mut device = None;
    let mut rest = Vec::new();
    let mut flags = args[2..].iter();
    while let Some(flag) = flags.next() {
        if flag == "--device" {
            device = Some(
                flags
                    .next()
                    .ok_or_else(|| {
                        ArtifactError::InvalidArguments("--device needs a did:key".into())
                    })?
                    .clone(),
            );
        } else {
            rest.push(flag.clone());
        }
    }
    let options = Options::parse(&rest)?;
    let outcome = match verb {
        Some("show") if device.is_none() => show(subject, &options),
        Some("diff") => diff(
            subject,
            device.as_deref().ok_or_else(|| {
                ArtifactError::InvalidArguments("inputs diff needs --device <did:key>".into())
            })?,
            &options,
        ),
        _ => return Err(ArtifactError::InvalidArguments(usage())),
    };
    match outcome {
        Ok(exit) => Ok(exit),
        Err(error) => {
            eprintln!("inputs unavailable: {error}");
            Ok(ExitCode::from(EXIT_GAP))
        }
    }
}

pub(super) fn recorded_key(row: &peer::SiblingArtifact) -> ArtifactResult<DerivationKey> {
    let cid = |value: Option<&str>| {
        value
            .ok_or_else(|| ArtifactError::Gap("record has no method/input CID".into()))
            .and_then(custody::parse_cid)
    };
    let key = DerivationKey {
        method: cid(row.method.as_deref())?,
        input: KeyInput::Raw(cid(row.input.as_deref())?),
    };
    if key_cid(&key)
        .map_err(|e| ArtifactError::Gap(e.to_string()))?
        .to_string()
        != row.key
    {
        return Err(ArtifactError::Gap(
            "record's method/input disagree with its key CID".into(),
        ));
    }
    Ok(key)
}

/// A descriptor means this checkout's computed key. A key CID means the local recorded key,
/// so inspecting an old build never silently substitutes today's compiler or checkout.
fn local_key(subject: &str, options: &Options) -> ArtifactResult<DerivationKey> {
    if let Ok(cid) = BlobCid::parse(subject) {
        let found = peer::custody_artifacts(&options.repo, options.handle.as_deref())?;
        let row = newest_record(
            found
                .rows
                .iter()
                .filter(|row| row.device == found.device && row.key == cid.to_string()),
        )?
        .ok_or_else(|| ArtifactError::Gap(format!("no local record for key {cid}")))?;
        recorded_key(row)
    } else {
        let descriptor: MethodDescriptor = serde_json::from_slice(&std::fs::read(subject)?)?;
        Ok(clean_key(&options.repo, &descriptor)?.key)
    }
}

pub(super) fn read_document(options: &Options, input: &BlobCid) -> ArtifactResult<String> {
    let path = peer::payload_store_dir(&peer::Options {
        root: options.repo.clone(),
        payload_store: options.payload_store.clone(),
        ..peer::Options::default()
    })?;
    if !path.exists() {
        return Err(ArtifactError::Gap(format!(
            "no local payload store at {}",
            path.display()
        )));
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let store = crate::payload::open_payload_store(&path, crate::payload::Access::Shared)
            .await
            .map_err(|e| ArtifactError::Gap(e.to_string()))?
            .store;
        let blob = store
            .fetch_blob(input, FetchPolicy::LocalOnly)
            .await
            .map_err(|e| ArtifactError::Gap(format!("input document {input}: {e}")))?;
        if blob.cid != *input || !input.verifies(&blob.bytes) {
            return Err(ArtifactError::Gap(
                "local input document CID mismatch".into(),
            ));
        }
        String::from_utf8(blob.bytes.to_vec())
            .map_err(|e| ArtifactError::Gap(format!("input document is not UTF-8 lines: {e}")))
    })
}

fn show(subject: &str, options: &Options) -> ArtifactResult<ExitCode> {
    let key = local_key(subject, options)?;
    print!("{}", read_document(options, key.input.cid())?);
    Ok(ExitCode::SUCCESS)
}

fn candidate(row: &peer::SiblingArtifact) -> String {
    format!(
        "input={} commit={} time={}",
        row.input.as_deref().unwrap_or("unrecorded"),
        row.commit,
        row.at
    )
}

/// Select by parsed occurred_at, with commit/manifest/output as a stable ascending tie-break.
/// This also defines literal-key selection, independent of local append or sibling fold order.
fn newest_record<'a>(
    rows: impl Iterator<Item = &'a peer::SiblingArtifact>,
) -> ArtifactResult<Option<&'a peer::SiblingArtifact>> {
    let mut ordered = Vec::new();
    for row in rows {
        let at = chrono::DateTime::parse_from_rfc3339(&row.at).map_err(|error| {
            ArtifactError::Gap(format!(
                "invalid Produce occurred_at: {}: {error}",
                candidate(row)
            ))
        })?;
        ordered.push((at, row));
    }
    ordered.sort_by(|(a, left), (b, right)| {
        b.cmp(a).then_with(|| {
            (&left.commit, &left.manifest, &left.output).cmp(&(
                &right.commit,
                &right.manifest,
                &right.output,
            ))
        })
    });
    Ok(ordered.first().map(|(_, row)| *row))
}

/// Produce carries occurred_at (exposed as at), not a production-ordered fold position.
fn same_source<'a>(
    rows: &'a [peer::SiblingArtifact],
    device: &str,
    local: &peer::SiblingArtifact,
) -> ArtifactResult<&'a peer::SiblingArtifact> {
    let mut candidates: Vec<_> = rows
        .iter()
        .filter(|row| row.device == device && row.method == local.method)
        .collect();
    candidates.sort_by_key(|row| (&row.input, &row.commit, &row.at, &row.manifest, &row.output));
    let mut matching = Vec::new();
    for row in &candidates {
        if row.commit == local.commit {
            let at = chrono::DateTime::parse_from_rfc3339(&row.at).map_err(|error| {
                ArtifactError::Gap(format!(
                    "invalid Produce occurred_at: {}: {error}",
                    candidate(row)
                ))
            })?;
            matching.push((at, *row));
        }
    }
    let newest = matching.iter().map(|(at, _)| at).max().ok_or_else(|| {
        ArtifactError::Gap(format!(
            "no same-source sibling record for commit {}; pass a literal key; candidates (up to 5):\n{}",
            local.commit,
            candidates.iter().take(5).map(|row| candidate(row)).collect::<Vec<_>>().join("\n")
        ))
    })?;
    let tied: Vec<_> = matching
        .iter()
        .filter(|(at, _)| at == newest)
        .map(|(_, row)| *row)
        .collect();
    let selected = tied[0];
    if tied.iter().any(|row| row.input != selected.input) {
        return Err(ArtifactError::Gap(format!(
            "ambiguous newest same-source Produce records; pass a literal key:\n{}",
            tied.iter()
                .map(|row| candidate(row))
                .collect::<Vec<_>>()
                .join("\n")
        )));
    }
    Ok(selected)
}

fn diff(subject: &str, device: &str, options: &Options) -> ArtifactResult<ExitCode> {
    let key = local_key(subject, options)?;
    let local = read_document(options, key.input.cid())?;
    let exact = BlobCid::parse(subject).ok();
    let found = peer::custody_artifacts(&options.repo, options.handle.as_deref())?;
    if device == found.device || !device.starts_with("did:key:") {
        return Err(ArtifactError::Gap(
            "--device must name an admitted sibling".into(),
        ));
    }
    let local_cid = key_cid(&key)
        .map_err(|e| ArtifactError::Gap(e.to_string()))?
        .to_string();
    let locals = || {
        found
            .rows
            .iter()
            .filter(|row| row.device == found.device && row.key == local_cid)
    };
    let newest = newest_record(locals())?
        .ok_or_else(|| ArtifactError::Gap(format!("no local record for key {local_cid}")))?;
    // The custody reader filters by roster admission. Descriptors select the newest local
    // occurrence with a common commit; literal keys keep exact-key semantics across commits.
    let local_row = if exact.is_some() {
        newest
    } else {
        newest_record(locals().filter(|local| {
            found.rows.iter().any(|row| {
                row.device == device && row.method == local.method && row.commit == local.commit
            })
        }))?
        .unwrap_or(newest)
    };
    recorded_key(local_row)?;
    let row = match exact {
        Some(cid) => newest_record(
            found
                .rows
                .iter()
                .filter(|row| row.device == device && row.key == cid.to_string()),
        )?
        .ok_or_else(|| ArtifactError::Gap("no admitted sibling record for this key".into()))?,
        None => same_source(&found.rows, device, local_row)?,
    };
    let remote = recorded_key(row)?;
    draw_key_document(options, row, &remote, remote.input.cid(), None)?;
    let sibling = read_document(options, remote.input.cid())?;
    let lines = line_diff(&local, &sibling);
    eprintln!("inputs diff method={}", key.method);
    for (side, record) in [("this device", local_row), ("sibling", row)] {
        eprintln!(
            "{side}: device={} key={} input={} commit={} manifest={}",
            record.device,
            record.key,
            record.input.as_deref().unwrap_or("unrecorded"),
            record.commit,
            record.manifest
        );
    }
    print!("{lines}");
    Ok(ExitCode::from(u8::from(!lines.is_empty())))
}

/// Ask the daemon for one CID named by the sibling's recorded derivation key.
/// The daemon stores the verified document without installing the artifact or recording Use.
pub(super) fn draw_key_document(
    options: &Options,
    row: &peer::SiblingArtifact,
    remote: &DerivationKey,
    document: &BlobCid,
    deadline: Option<Instant>,
) -> ArtifactResult<()> {
    let peer_dir = peer::peer_dir()?;
    if ServeLock::held(&peer_dir) != Some(true) {
        return Err(gap(&FetchGap::DaemonDown));
    }
    let method_read = document != remote.input.cid();
    // Older daemons can serve input documents but do not recognize the method selector.
    // Give a small standalone method read the stall budget unless the caller set a deadline.
    let default_total = if method_read {
        FETCH_STALL
    } else {
        FETCH_TOTAL
    };
    let mut total = options.total.unwrap_or(default_total.as_secs());
    if let Some(end) = deadline {
        total = total.min(remaining_seconds(end)?);
    }
    let request = FetchRequest {
        conformance_copy: false,
        update_bytes: None,
        inputs_only: true,
        document: method_read.then(|| document.clone()),
        nonce: FetchRequest::fresh_nonce(),
        authority: FetchAuthority::Derivation {
            key_cid: key_cid(remote).map_err(|e| ArtifactError::Gap(e.to_string()))?,
            key: remote.clone(),
        },
        output: custody::parse_cid(&row.output)?,
        expect_output: None,
        holders: vec![RequestedHolder {
            device: row.device.clone(),
            manifest: custody::parse_cid(&row.manifest)?,
        }],
        // Input-only requests do not install a file or record Use. These legacy artifact queue
        // fields are intentionally empty and are never used by the input branch of the daemon.
        dest: PathBuf::new(),
        scope: String::new(),
        transport: options.transport,
        stall_s: options.stall.unwrap_or(FETCH_STALL.as_secs()),
        total_s: total,
    };
    let queue = fetch_queue_dir(&peer_dir);
    ensure_queue_dir(&queue)?;
    let stem = request.stem();
    let path = fetch_request_path(&queue, &stem);
    let expected = FetchFor::of(&request);
    write_queue_file(&path, &request)?;
    let wait = Duration::from_secs(
        request
            .total_s
            .saturating_add(request.stall_s)
            .saturating_add(30),
    );
    let wait = deadline.map_or(wait, |end| {
        wait.min(end.saturating_duration_since(Instant::now()))
    });
    let done = wait_for_answer(&fetch_done_path(&queue, &stem), &expected, wait);
    match done {
        Some(FetchDone::InputDocument { cid, .. }) if cid == *document => {}
        Some(FetchDone::Gap { gap: why, .. }) => return Err(gap(&why)),
        Some(_) => {
            return Err(ArtifactError::Gap(format!(
                "unexpected answer for key document {document}"
            )))
        }
        None => {
            if std::fs::remove_file(&path).is_err() {
                let _ = write_queue_file(&fetch_cancel_path(&queue, &stem), &expected);
            }
            let reason = if method_read {
                "method document fetch timed out and was withdrawn; check that the peer daemon supports method document requests"
            } else {
                "input document fetch timed out and was withdrawn"
            };
            return Err(ArtifactError::Gap(reason.into()));
        }
    }
    Ok(())
}

/// Sorted multiset difference: repeated lines remain meaningful and no context is printed.
fn line_diff(local: &str, sibling: &str) -> String {
    let mut counts: BTreeMap<&str, i64> = BTreeMap::new();
    for line in local.lines() {
        *counts.entry(line).or_default() -= 1;
    }
    for line in sibling.lines() {
        *counts.entry(line).or_default() += 1;
    }
    let mut result = String::new();
    for (line, count) in counts {
        for _ in 0..count.unsigned_abs() {
            result.push(if count < 0 { '-' } else { '+' });
            result.push_str(line);
            result.push('\n');
        }
    }
    result
}
