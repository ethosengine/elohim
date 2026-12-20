//! A follow stream is a succession of local observations. There is no event
//! queue or producer task: backpressure coalesces to the next available view.
//! Only the last semantic index and one checkout fold are retained.
use super::{read, *};
use std::{
    io::{self, Write},
    path::PathBuf,
    time::{Duration, Instant, SystemTime},
};

type Index = BTreeMap<String, Vec<String>>;
type Stamp = Option<(SystemTime, u64)>;

fn stamp(path: &Path) -> Stamp {
    let m = std::fs::metadata(path).ok()?;
    Some((m.modified().ok()?, m.len()))
}

fn fingerprint(view: &Value) -> Index {
    let mut out = Index::new();
    for row in view["rows"].as_array().into_iter().flatten() {
        let mut fact = row.clone();
        if let Some(fields) = fact.as_object_mut() {
            fields.remove("seenS");
            fields.remove("expiresInMs");
        }
        let label = format!(
            "{} {} {}",
            row["device"].as_str().unwrap_or("?"),
            row["subject"].as_str().unwrap_or("?"),
            row["session"].as_str().unwrap_or("")
        );
        out.entry(label.trim_end().to_owned())
            .or_default()
            .push(read::hash(fact.to_string().as_bytes()));
    }
    for values in out.values_mut() {
        values.sort();
    }
    // A newer bound head with no disclosure matters when a contact disappears.
    // Ordinary advancement of an unrelated log does not.
    for (device, head) in view["heads"].as_object().into_iter().flatten() {
        out.insert(
            format!("peer view {device}"),
            vec![json!([head["fresh"], head["incomplete"], head["disclosure"]]).to_string()],
        );
    }
    for key in ["issues", "omitFromSuggestions"] {
        out.insert(key.to_owned(), vec![view[key].to_string()]);
    }
    out
}

fn delta(previous: &Index, next: &Index) -> Vec<String> {
    let mut changes = Vec::new();
    for (k, value) in next {
        if previous.get(k) != Some(value) {
            changes.push(format!("changed {k}"));
        }
    }
    for k in previous.keys() {
        if !next.contains_key(k) {
            changes.push(format!("no longer observed {k}"));
        }
    }
    changes
}

fn emit(out: &mut impl Write, json: bool, view: &Value) -> io::Result<()> {
    if json {
        writeln!(out, "{view}")?;
    } else {
        write!(out, "{}", read::render(view))?;
    }
    out.flush()
}

#[cfg(feature = "peer")]
pub(super) fn live_marker() -> Stamp {
    crate::peer::peer_dir()
        .ok()
        .and_then(|dir| stamp(&dir.join("live-revision")))
}

#[cfg(not(feature = "peer"))]
pub(super) fn live_marker() -> Stamp {
    None
}

// Watch signatures and the actual serving store even when the checkout the
// reader launched from is a linked worktree with its own flow log.
fn inputs(root: &Path) -> Vec<PathBuf> {
    let mut paths = vec![root.join(crossing::BINDING_CACHE_REL)];
    if let Some(roster) = crossing::BindingCache::load(root).roster {
        paths.push(roster);
    }
    #[cfg(feature = "peer")]
    if let Ok(dir) = crate::peer::peer_dir() {
        paths.push(dir.join(eprfs_peer::HeadTable::FILE_NAME));
        let fold = crate::flow::carry::DeviceFold::read(root);
        paths.push(fold.root.join(crossing::BINDING_CACHE_REL));
        if let Ok(log) = crate::flow::plane::flows_path(&fold.root) {
            paths.push(log);
        }
        if let Some(roster) = crossing::BindingCache::load(&fold.root).roster {
            paths.push(roster);
        }
        let policy = fold.heads.and_then(|h| h.rules).map_or_else(
            || fold.root.join(crate::peer::POLICY_REL),
            |rules| rules.policy,
        );
        paths.push(policy);
    }
    paths
}

fn stamps(paths: &[PathBuf]) -> Vec<Stamp> {
    paths.iter().map(|p| stamp(p)).collect()
}

fn refocus(query: read::Query<'_>, view: &mut Value) {
    let Value::Array(mut rows) = view["rows"].take() else {
        return;
    };
    rows.retain(|r| r["relation"] != "focus");
    let mut issues: Vec<String> = view["issues"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|s| !s.starts_with("live session"))
        .map(String::from)
        .collect();
    read::live_rows(query.root, &mut rows, &mut issues);
    query.select(&mut rows);
    view["rows"] = json!(rows);
    view["issues"] = json!(issues);
}

fn expiry(view: &Value) -> Duration {
    view["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| r["expiresInMs"].as_u64())
        .min()
        .map(Duration::from_millis)
        .unwrap_or(Duration::from_secs(60))
}

/// One producer per terminal. A cursor after a disconnect is checked by the
/// same scoped reader as a one-shot query. Never fake a sequence of missed events.
pub(super) fn run(query: read::Query<'_>, since: Option<&str>, json: bool) -> FlowResult<ExitCode> {
    let mut stdout = io::stdout().lock();
    let mut last = None;
    let mut prepared = None;
    let mut files = vec![crate::flow::plane::flows_path(&query.root)?];
    let mut local = vec![];
    let mut recent = Instant::now();
    let mut view = Value::Null;
    let mut marker = None;
    let mut deadline = Instant::now();
    let mut observed = vec![];
    let mut paths = inputs(query.root);
    let mut discovery = Instant::now();
    let mut gap = false;
    loop {
        let now = Instant::now();
        let next_local = stamps(&files);
        let next = stamps(&paths);
        let signal = live_marker();
        let rebuild = prepared.is_none()
            || next_local != local
            || (!query.brief && now.duration_since(discovery) >= Duration::from_secs(120));
        if rebuild || next != observed || now.duration_since(recent) >= Duration::from_secs(10) {
            if rebuild {
                let fresh = query.prepare();
                match fresh {
                    Ok(base) => {
                        let changed_during_read = stamps(&files) != next_local;
                        files.truncate(1);
                        files.extend(
                            base.declared
                                .stations
                                .iter()
                                .map(|s| query.root.join(&s.path)),
                        );
                        files[1..].sort();
                        files.dedup();
                        // Preserve a write that races a refresh. Check every
                        // previously watched declaration as well as the log.
                        local = stamps(&files);
                        prepared = Some(base);
                        discovery = now;
                        // A simultaneous append belongs to the next read.
                        if changed_during_read || local.first() != next_local.first() {
                            local.clear();
                        }
                    }
                    Err(err) => {
                        if !gap {
                            let unavailable = json!({"version":"work-presence@1","rows":[],
                                "historyGap":true,"baseline":false,"issues":[format!("local projection unavailable: {err}")]});
                            if let Err(e) = emit(&mut stdout, json, &unavailable) {
                                return output_error(e);
                            }
                        }
                        gap = true;
                        prepared = None;
                        std::thread::sleep(Duration::from_secs(2));
                        continue;
                    }
                }
            }
            recent = now;
            observed = next;
            paths = inputs(query.root);
            view = query.report(prepared.as_ref(), since.filter(|_| last.is_none()), None)?;
        } else if marker != signal || now >= deadline {
            refocus(query, &mut view);
        } else {
            std::thread::sleep(Duration::from_secs(1));
            continue;
        }
        marker = signal;
        deadline = Instant::now() + expiry(&view).min(Duration::from_secs(60));
        let index = fingerprint(&view);
        if gap || last.as_ref() != Some(&index) {
            if gap {
                view["baseline"] = json!(true);
                view["historyGap"] = json!(true);
                if let Some(object) = view.as_object_mut() {
                    object.remove("changes");
                }
                gap = false;
            } else if let Some(old) = &last {
                view["baseline"] = json!(false);
                view["historyGap"] = json!(false);
                view["changes"] = json!(delta(old, &index));
            }
            view["streamCursor"] = json!(read::hash(&serde_json::to_vec(&index)?));
            if let Err(e) = emit(&mut stdout, json, &view) {
                return output_error(e);
            }
            last = Some(index);
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn output_error(e: io::Error) -> FlowResult<ExitCode> {
    if e.kind() == io::ErrorKind::BrokenPipe {
        Ok(ExitCode::SUCCESS)
    } else {
        Err(e.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renewal_and_age_are_quiet_but_expiry_and_freshness_are_visible() {
        let mut v = json!({"heads":{"A":{"seq":1,"fresh":true,"disclosure":true}},
            "rows":[{"device":"A","subject":"station:a/b","session":"s","relation":"focus","seenS":1,"expiresInMs":9000}]});
        let first = fingerprint(&v);
        v["rows"][0]["seenS"] = json!(5);
        v["rows"][0]["expiresInMs"] = json!(5000);
        v["heads"]["A"]["seq"] = json!(2);
        assert_eq!(first, fingerprint(&v));
        v["heads"]["A"]["fresh"] = json!(false);
        v["rows"] = json!([]);
        let changes = delta(&first, &fingerprint(&v));
        assert!(changes.contains(&"changed peer view A".to_owned()));
        assert!(changes.contains(&"no longer observed A station:a/b s".to_owned()));
    }

    #[test]
    fn ndjson_is_one_complete_view_per_line() {
        let mut out = vec![];
        let v = json!({"version":"work-presence@1","rows":[{"subject":"a\nb"}]});
        emit(&mut out, true, &v).unwrap();
        emit(&mut out, true, &v).unwrap();
        assert_eq!(String::from_utf8(out).unwrap().lines().count(), 2);
    }
}
