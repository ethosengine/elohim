use super::*;
use crate::flow::{reconciliation as rec, stations};
use sha2::{Digest, Sha256};

fn overlap(pattern: &str, path: &str) -> bool {
    glob::Pattern::new(pattern).is_ok_and(|p| p.matches(path))
        || pattern
            .strip_prefix(path.trim_end_matches('/'))
            .is_some_and(|s| s.starts_with('/'))
}

fn facts(
    rows: &mut Vec<Value>,
    device: &str,
    offers: Vec<Offer>,
    contacts: Vec<Contact>,
    live: bool,
) {
    for o in offers {
        if work::valid(&o.subject)
            && safe(&o.session)
            && o.cid.parse::<Cid>().is_ok()
            && o.path.as_deref().is_none_or(relative)
        {
            rows.push(json!({"subject":o.subject,"relation":"intends","session":o.session,"device":device,"evidence":o.cid,"path":o.path,"currentView":live}));
        }
    }
    for c in contacts {
        if !safe(&c.session)
            || !c.writes.iter().all(|p| relative(p))
            || !matches!(
                c.activity.as_str(),
                "working" | "waiting" | "idle" | "unknown"
            )
        {
            continue;
        }
        rows.push(json!({"subject":format!("session:{}",c.session),"session":c.session,"relation":"moored","device":"local","writes":c.writes,"activity":c.activity,"seenS":c.seen_s,"evidence":"berth status --no-peer"}));
    }
}

#[cfg(feature = "peer")]
fn peer_contacts(
    fold: &crate::flow::carry::DeviceFold,
    rows: &mut Vec<Value>,
    issues: &mut Vec<String>,
) -> Option<()> {
    use eprfs_peer::{lease_events, other_devices, FoldCoverageState};
    let table = fold.heads.as_ref()?;
    let me = fold.me.as_deref()?;
    let admission = fold.admission.as_ref()?;
    let freshness = fold.freshness_s?;
    let place = table.store.as_ref().filter(|p| p.log.is_file())?;
    let policy = table.rules.as_ref().map_or_else(
        || place.root.join(crate::peer::POLICY_REL),
        |r| r.policy.clone(),
    );
    let policy: Value = serde_json::from_slice(&std::fs::read(policy).ok()?).ok()?;
    let ttl = match policy.get("berth")?.get("mooring_ttl_s") {
        None => 3 * 3600,
        Some(seconds) => seconds.as_u64()?,
    };
    let store = crate::flow::ledger_view::open_raw_for_crossing(&place.root).ok()?;
    let events = lease_events(&store).ok()?;
    let others = other_devices(me, &events, table, admission).ok()?;
    let now = arrival::now();
    for (did, peer) in others {
        let current = table.devices.get(&did).is_some_and(|head| {
            table.channel.advertised.get(&did) == Some(&head.seq)
                && now
                    .checked_sub(head.folded_at / 1000)
                    .is_some_and(|age| age <= freshness)
                && events.fold_coverage(&did, head) == FoldCoverageState::Complete
                && !table.nacks.get(&did).is_some_and(|n| {
                    !n.refused.is_subset(&n.unrelated) || !n.quarantined.is_empty()
                })
        });
        if !current {
            issues.push(format!("stale or incomplete contact view from {did}"));
            continue;
        }
        for (session, at) in peer.moorings {
            let ttl = ttl.min(peer.mooring_limits_s.get(&session).copied().unwrap_or(ttl));
            let Some(age) = now.checked_sub(at / 1000).filter(|age| *age < ttl) else {
                continue;
            };
            if safe(&session) {
                rows.push(
                    json!({"subject":format!("session:{session}"),"session":session,
                    "relation":"moored","device":did,"writes":[],"activity":"unknown",
                    "seenS":age,"currentView":true,"evidence":"berth peer fold"}),
                );
            }
        }
    }
    Some(())
}

#[cfg(feature = "peer")]
fn siblings(
    root: &Path,
    rows: &mut Vec<Value>,
    heads: &mut BTreeMap<String, Value>,
    issues: &mut Vec<String>,
    include_contacts: bool,
) {
    let fold = crate::flow::carry::DeviceFold::read(root);
    let cache = crossing::BindingCache::load(&fold.root);
    let repo = crate::flow::repository_agent(root).ok().map(|r| r.0);
    let now = arrival::now();
    let Some(table) = &fold.heads else {
        issues.push("peer view unavailable".into());
        return;
    };
    if include_contacts
        && (repo.is_none()
            || repo != crate::flow::repository_agent(&fold.root).ok().map(|r| r.0)
            || peer_contacts(&fold, rows, issues).is_none())
    {
        issues.push("peer contacts unavailable".into());
    }
    for (did, cached) in cache.devices {
        if !fold.admits(&did) {
            continue;
        }
        let Ok(signed) = crossing::SignedStatement::verified(&cached.statement.to_bytes(), &did)
        else {
            continue;
        };
        let s = signed.statement;
        if Some(s.repository) != repo
            || Some(s.chain_root) != cache.chain_root
            || s.stores.is_empty()
        {
            continue;
        }
        let Some(head) = table.devices.get(&did) else {
            continue;
        };
        let Some(d) = s.awareness_v1 else {
            continue;
        };
        let age = now.checked_sub(head.folded_at / 1000);
        let live = cached.seq <= head.seq
            && cached.root == head.root.to_string()
            && table.channel.advertised.get(&did) == Some(&head.seq)
            && fold.freshness_s.is_some_and(|ttl| {
                age.is_some_and(|a| a <= ttl)
                    && now
                        .checked_sub(head.folded_at / 1000)
                        .is_some_and(|a| a <= ttl)
            });
        heads.insert(did.clone(),json!({"seq":cached.seq,"root":cached.root,"ageS":age,"fresh":live,"incomplete":d.incomplete}));
        if !live || d.incomplete {
            issues.push(format!("stale or incomplete disclosure from {did}"));
        }
        facts(rows, &did, d.offers, Vec::new(), live);
    }
}

// Keep an advisory history edge for each contributor. A review is never promoted
// to acceptance here. The full reading verifies wording, attribution and appointment.
fn brief_claims(records: &[(Cid, FlowRecord)], rows: &mut Vec<Value>) {
    let mut claims = BTreeMap::new();
    for (cid, record) in records {
        match record {
            FlowRecord::Commitment(c) => {
                let Some((address, _)) = crossing::claim_station(c) else {
                    continue;
                };
                let slot = |prefix: &str| {
                    c.resource_spec
                        .classified_as
                        .iter()
                        .find_map(|s| s.strip_prefix(prefix))
                };
                claims.insert(*cid,json!({"subject":format!("station:{address}"),"session":slot("session:"),"device":"local","relation":"claimed","path":slot("declared-in:"),"evidence":cid.to_string()}));
            }
            FlowRecord::Event(e) if super::super::via_device(e).is_none() => {
                for id in &e.fulfills {
                    if let Some(row) = claims.get_mut(id) {
                        row["relation"] = json!("fulfilment reported");
                        row["fulfilment"] = json!(cid.to_string());
                    }
                }
                if e.classified_as.first().is_some_and(|s| s == "run:verdict") {
                    if let Some(row) = claims.get_mut(&e.resource) {
                        row["relation"] = json!("review recorded");
                        row["review"] = json!(cid.to_string());
                    }
                }
            }
            _ => {}
        }
    }
    rows.extend(claims.into_values());
}

fn station_rows(
    root: &Path,
    records: &[(Cid, FlowRecord)],
    declared: &stations::Declared,
    rows: &mut Vec<Value>,
) {
    let mut by_intent = BTreeMap::new();
    for (cid, r) in records {
        if let FlowRecord::Commitment(c) = r {
            for i in &c.satisfies {
                by_intent.entry(*i).or_insert_with(Vec::new).push((cid, c));
            }
        }
    }
    for station in &declared.stations {
        let links = stations::folded_intents(station);
        if !station.ticked && !links.iter().any(|(i, _)| by_intent.contains_key(i)) {
            continue;
        }
        let state = rec::station_state_folded(root, records, station);
        let mut contributions = Vec::new();
        for (id, c) in links
            .iter()
            .flat_map(|(i, _)| by_intent.get(i).into_iter().flatten())
        {
            let session = c
                .resource_spec
                .classified_as
                .iter()
                .find_map(|t| t.strip_prefix("session:"));
            let evidence = rec::commitment_evidence(root, id, c, records, vec![]);
            contributions.push(json!({"provider":c.provider.0,"session":session,"satisfies":c.satisfies.iter().map(ToString::to_string).collect::<Vec<_>>(),"evidence":evidence,"state":rec::commitment_state_of(root,records,id,c)}));
        }
        let reading = rec::station_reading(root, records, station, &[]);
        rows.push(json!({"subject":format!("station:{}",station.address),"relation":state,"path":station.path,
            "device":"local","intent":station.intent,"reading":reading,"contributions":contributions,
            "missingFulfilment":station.ticked&&!matches!(state,"fulfilled"|"accepted")}));
    }
}

#[cfg(feature = "peer")]
fn lanes(records: &[(Cid, FlowRecord)], rows: &mut Vec<Value>) {
    let mut latest = BTreeMap::new();
    for (_, r) in records {
        let FlowRecord::Event(e) = r else { continue };
        if !e
            .classified_as
            .iter()
            .any(|t| t == "measure:dev-berth-events@1")
        {
            continue;
        }
        let Some(ob) = eprfs_peer::LeaseEvent::from_event(e, 0) else {
            continue;
        };
        let Some(resource) = ob.resource else {
            continue;
        };
        if resource != "dev-integration" && !resource.starts_with("lane:") {
            continue;
        }
        let did = ob.via.as_deref().unwrap_or("local");
        let name = resource.strip_prefix("lane:").unwrap_or(&resource);
        let key = (did.to_owned(), resource.clone());
        let row = json!({"subject":format!("lane:{name}"),"device":did,"relation":"observed","event":format!("{:?}",ob.kind),"atMs":ob.at,"session":ob.session,"evidence":ob.cid.to_string()});
        latest.insert(key, row);
    }
    rows.extend(latest.into_values());
}

pub(crate) fn snapshot(
    root: &Path,
    on: Option<&str>,
    who: Option<&str>,
    path: Option<&str>,
    since: Option<&str>,
    remember: Option<&str>,
    brief: bool,
) -> FlowResult<Value> {
    // A path or work subject cannot match a redacted peer address. Avoid a full
    // channel replay in path context and overlap checks. In an arrival brief the
    // channel and local projections use independent snapshots and can overlap.
    let mut rows = vec![];
    let mut issues = Vec::new();
    let mut heads = BTreeMap::<String, Value>::new();
    let (input, local) = std::thread::scope(|scope| {
        #[cfg(feature = "peer")]
        scope.spawn(|| {
            let include_contacts = path.is_none() && on.is_none_or(|s| s.starts_with("session:"));
            siblings(root, &mut rows, &mut heads, &mut issues, include_contacts);
        });
        let local = scope.spawn(contacts);
        let input = raw(root, brief);
        (input, local.join().ok().flatten())
    });
    let (raw, end) = input?;
    let declared = if brief {
        stations::Declared::default()
    } else {
        stations::declared(root)
    };
    let peers = crossing::readings(root, &raw, &declared);
    let omit = (!brief).then(|| crossing::fresh_claims(root, &peers, end, arrival::now()));
    let records = crossing::local_records(raw);
    if let Some(issue) = &declared.read_issue {
        issues.push(issue.clone());
    }
    if local.is_none() {
        issues.push("local session activity unavailable".into());
    }
    facts(
        &mut rows,
        "local",
        work::open(&records).into_values().collect(),
        local.unwrap_or_default(),
        true,
    );
    #[cfg(feature = "peer")]
    lanes(&records, &mut rows);
    if brief {
        brief_claims(&records, &mut rows);
    } else {
        station_rows(root, &records, &declared, &mut rows);
    }
    for p in peers {
        rows.push(json!({"subject":format!("station:{}",p.address),"relation":"peerEvidence","device":p.device,"evidence":p}));
    }
    rows.retain(|r| {
        on.is_none_or(|s| r["subject"] == s || r["subject"] == format!("station:{s}"))
            && who.is_none_or(|w| {
                r["session"] == w
                    || r["device"] == w
                    || r["contributions"]
                        .as_array()
                        .is_some_and(|a| a.iter().any(|c| c["session"] == w || c["provider"] == w))
            })
            && path.is_none_or(|p| {
                r["path"].as_str().is_some_and(|x| overlap(x, p))
                    || r["writes"]
                        .as_array()
                        .is_some_and(|a| a.iter().filter_map(Value::as_str).any(|x| overlap(x, p)))
                    || r["subject"] == format!("artifact:{p}")
            })
    });
    rows.sort_by_key(|r| match r["relation"].as_str() {
        Some("intends" | "peerEvidence") => 0,
        Some("claimed") => 1,
        Some("moored") => 2,
        Some("observed") if r["subject"] == "lane:dev-integration" => 3,
        _ => 4,
    });
    let mut view = json!({"version":"work-presence@1","advisoryBrief":brief,"rows":rows,"issues":issues,"localRevision":end,"heads":heads,"omitFromSuggestions":omit});
    let scope = serde_json::to_vec(&("work-presence@1", brief, on, who, path))?;
    changes(root, &mut view, since, remember, &scope)?;
    Ok(view)
}

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn changes(
    root: &Path,
    v: &mut Value,
    since: Option<&str>,
    remember: Option<&str>,
    scope: &[u8],
) -> FlowResult<()> {
    let dir = root.join(".eprfs/status/presence");
    let key = remember.map(|s| dir.join(format!("session-{}", hash(s.as_bytes()))));
    let previous = key.as_ref().and_then(|p| std::fs::read_to_string(p).ok());
    let prior = since.or(previous.as_deref());
    let mut index = BTreeMap::<String, Vec<String>>::new();
    for row in v["rows"].as_array().into_iter().flatten() {
        // Never checkpoint passing activity. Compare declared writes separately.
        let mut fact = row.clone();
        if row["relation"] == "moored" {
            if row["writes"].as_array().is_none_or(Vec::is_empty) {
                continue;
            }
            fact = json!({"writes":row["writes"]});
        }
        let label = format!(
            "{} {}",
            row["device"].as_str().unwrap_or("?"),
            row["subject"].as_str().unwrap_or("?")
        );
        index
            .entry(label)
            .or_default()
            .push(hash(&serde_json::to_vec(&fact)?));
    }
    for values in index.values_mut() {
        values.sort();
    }
    let bytes = serde_json::to_vec(&index)?;
    // Changing filters or switching between a brief and reconciliation must
    // never manufacture removals. The digest binds the index to its scope.
    let digest = |data: &[u8]| {
        format!(
            "{:x}",
            Sha256::new()
                .chain_update(scope)
                .chain_update(data)
                .finalize()
        )
    };
    let cursor = digest(&bytes);
    let old = prior
        .filter(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
        .and_then(|s| {
            // An unchanged stateless snapshot is its own comparison point.
            // Session checkpoints still need a readable, intact prior index.
            if since.is_some() && s == cursor {
                return Some(index.clone());
            }
            let data = std::fs::read(dir.join(s)).ok()?;
            if digest(&data) != s {
                return None;
            }
            serde_json::from_slice::<BTreeMap<String, Vec<String>>>(&data).ok()
        });
    v["cursor"] = json!(cursor);
    v["baseline"] = json!(old.is_none());
    v["historyGap"] = json!(prior.is_some() && old.is_none());
    if let Some(old) = old {
        let mut delta = Vec::new();
        for (k, val) in &index {
            if old.get(k) != Some(val) {
                delta.push(format!("changed {k}"));
            }
        }
        for k in old.keys() {
            if !index.contains_key(k) {
                delta.push(format!("no longer observed {k}"));
            }
        }
        v["changes"] = json!(delta);
    }
    if let Some(key) = key {
        std::fs::create_dir_all(&dir)?;
        for (p, data) in [
            (dir.join(&cursor), bytes.as_slice()),
            (key, cursor.as_bytes()),
        ] {
            let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
            std::io::Write::write_all(&mut tmp, data)?;
            tmp.persist(p).map_err(|e| e.error)?;
        }
    }
    Ok(())
}

pub(crate) fn render(view: &Value) -> String {
    let mut out =
        String::from("Coordination (peer reports are advisory, verify before integrating)\n");
    if view["baseline"] == true {
        out.push_str("Current baseline. No comparable prior brief.\n");
    }
    for d in view["changes"].as_array().into_iter().flatten().take(5) {
        out.push_str(&format!("  {d}\n"));
    }
    // Reserve two of the ten lines for addresses even on a busy station board.
    let rows = view["rows"].as_array().map_or(&[][..], Vec::as_slice);
    let first: Vec<_> = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r["relation"] == "moored" && r["currentView"] == true)
        .take(2)
        .map(|(i, _)| i)
        .collect();
    let mut shown = 0;
    for i in first
        .iter()
        .copied()
        .chain((0..rows.len()).filter(|i| !first.contains(i)))
    {
        let r = &rows[i];
        if r["relation"] == "accepted" && r["missingFulfilment"] != true {
            continue;
        }
        if shown == 10 {
            out.push_str("  More available via epr flow presence --json\n");
            break;
        }
        let contact = r["session"]
            .as_str()
            .filter(|s| safe(s))
            .map(|s| format!(" — berth say --to {s}"))
            .unwrap_or_default();
        let detail = if r["currentView"] == false {
            "last known"
        } else {
            r["activity"]
                .as_str()
                .or_else(|| r["event"].as_str())
                .or_else(|| r["reading"].as_str())
                .or_else(|| r["evidence"]["lines"][0].as_str())
                .unwrap_or("")
        };
        out.push_str(&format!(
            "  {} {} {} {}{}\n",
            r["device"],
            r["relation"],
            r["subject"],
            json!(detail.chars().take(170).collect::<String>()),
            format_args!(
                "{}{}",
                contact,
                if let Some(path) = r["path"].as_str() {
                    format!(" · {}", json!(path))
                } else if let Some(first) = r["writes"].as_array().and_then(|a| a.first()) {
                    format!(" · {first}")
                } else {
                    String::new()
                }
            )
        ));
        shown += 1;
    }
    for issue in view["issues"].as_array().into_iter().flatten().take(3) {
        out.push_str(&format!("  {issue}\n"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy_brief_keeps_peer_addresses_and_work_visible_once() {
        let mut rows = vec![json!({"relation":"peerEvidence","subject":"station:work/A"}); 72];
        for id in ["first", "second"] {
            rows.push(json!({"relation":"moored","session":id,"currentView":true}));
        }
        let text = render(&json!({"rows":rows}));
        for id in ["first", "second"] {
            assert_eq!(text.matches(&format!("berth say --to {id}")).count(), 1);
        }
        assert_eq!(text.matches("station:work/A").count(), 8);
        assert!(text.contains("More available"));
    }
}
