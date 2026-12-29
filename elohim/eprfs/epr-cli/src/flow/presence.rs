//! A local projection. Time-bounded disclosures never authorize work, review or acceptance.
use super::{arrival, station_crossing as crossing, FlowError, FlowResult};
use cid::Cid;
use elohim_epr_rea::FlowRecord;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::Path, process::ExitCode};

mod follow;
#[cfg(all(feature = "peer", unix))]
pub(crate) mod live;
pub(super) mod read;
pub(crate) mod work;

fn invalid(s: impl Into<String>) -> FlowError {
    FlowError::InvalidArguments(s.into())
}

fn safe(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 256
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_./:#@+*".contains(&b))
}
fn relative(p: &str) -> bool {
    safe(p) && !p.split('/').any(|s| matches!(s, "" | "." | ".."))
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Offer {
    cid: String,
    subject: String,
    session: String,
    path: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Contact {
    seen_s: Option<u64>,
    session: String,
    activity: String,
    writes: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Disclosure {
    offers: Vec<Offer>,
    incomplete: bool,
}

/// A disclosure with every field set, for the serve statement's stored sample.
#[cfg(all(test, feature = "peer"))]
pub(crate) fn maximal_disclosure() -> Disclosure {
    Disclosure {
        offers: vec![Offer {
            cid: "bafy-offer".into(),
            subject: "station:sample/one".into(),
            session: "session-one".into(),
            path: Some("src/lib.rs".into()),
        }],
        incomplete: true,
    }
}

pub(super) fn raw(root: &Path, brief: bool) -> FlowResult<(Vec<(Cid, FlowRecord)>, u64)> {
    let read = super::timing::leg("ledger.read");
    let text = match super::plane::flows_path(root).and_then(std::fs::read_to_string) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
    drop(read);
    let end = text.len() as u64;
    // A brief only observes claims, their evidence, offers and integration activity.
    // Do not consult this reduced input for acceptance, lease decisions or suggestions.
    let selected = if brief {
        text.split_inclusive('\n')
            .filter(|line| {
                line.contains("work-offer@1")
                    || line.contains("work-withdraw@1")
                    || line.contains("station-record@1")
                    || line.contains("\"kind\":\"commitment\"")
                    || line.contains("run:verdict")
                    || line.contains("run:ruling")
                    || line.contains("\"fulfills\":[[")
                    || (line.contains("dev-berth-events@1")
                        && (line.contains("env:resource=dev-integration")
                            || line.contains("env:resource=lane:")))
            })
            .collect()
    } else {
        text
    };
    let decoded = super::timing::time("ledger.decode", || {
        super::ledger_view::decode_for_crossing(&selected)
    })?;
    Ok((decoded, end))
}

fn contacts() -> Option<Vec<Contact>> {
    let _leg = super::timing::leg("berth-status");
    // Only use the installed runtime. Never run a script supplied by the target checkout.
    let result = super::participate::run_bounded(
        Path::new("berth"),
        &["status", "--json", "--no-peer"],
        std::time::Duration::from_secs(2),
    )
    .ok()?;
    if result.0 != Some(0) {
        return None;
    }
    let status: Value = serde_json::from_slice(&result.1).ok()?;
    Some(
        status["moorings"]
            .as_array()?
            .iter()
            // --no-peer may still contain cached sibling reports.
            .filter(|m| m.get("device").is_none())
            .filter_map(|m| {
                if !matches!(m["runtime"].as_str(), Some("codex" | "claude-code")) {
                    return None;
                }
                let session = m["session"].as_str().filter(|s| safe(s))?;
                let activity = match m["presence"]["state"].as_str() {
                    Some("working") => "working",
                    Some("idle") => "idle",
                    Some("waiting") => "waiting",
                    _ => "unknown",
                };
                let writes = m["writes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .filter(|p| relative(p))
                    .take(12)
                    .map(str::to_owned)
                    .collect();
                Some(Contact {
                    seen_s: m["seenS"].as_u64(),
                    session: crate::session_envelope::arrival_generation(session)?,
                    activity: activity.into(),
                    writes,
                })
            })
            .collect(),
    )
}

#[cfg(feature = "peer")]
pub(crate) fn disclosure(records: &[(Cid, FlowRecord)]) -> Option<Disclosure> {
    let offers = work::open(records);
    // No offer means the legacy binding bytes, including after the final withdrawal.
    if offers.is_empty() {
        return None;
    }
    let mut d = Disclosure {
        incomplete: offers.len() > 40,
        offers: offers.into_values().take(40).collect(),
    };
    while serde_json::to_vec(&d).ok()?.len() > 10 * 1024 {
        d.incomplete = true;
        d.offers.pop()?;
    }
    Some(d)
}

const USAGE:&str="usage: epr flow presence [--on SUBJECT] [--participant SESSION_OR_DID] [--path PATH] [--brief] [--follow] [--since CURSOR] [--json]
       epr flow presence --intend SUBJECT [--path PATH] --session ID
       epr flow presence --withdraw OFFER_CID --session ID
       subjects: station:habit/name, task:CID, backlog:ledger#row, lane:name, artifact:path
       --brief --session ID compares and remembers the local briefing. All other reads are stateless.
       --brief --session ID --updates prints only after a change or gap (use one ID per reader).
       --follow emits complete replacement views on change (one JSON object per line with --json).
       --since keeps the requested view. Changed stateless views return a new baseline with historyGap.";

pub(super) fn run(args: &[String]) -> FlowResult<ExitCode> {
    let (opts, rest) = super::parse_global(args)?;
    if super::wants_help(&rest) {
        println!("{USAGE}");
        return Ok(ExitCode::SUCCESS);
    }
    let mut flags = BTreeMap::new();
    let mut words = rest.iter().map(String::as_str);
    while let Some(k) = words.next() {
        let v = match k {
            "--brief" | "--follow" | "--updates" => "yes",
            "--on" | "--participant" | "--path" | "--since" | "--session" | "--intend"
            | "--withdraw" => words
                .next()
                .filter(|s| !s.starts_with("--"))
                .ok_or_else(|| invalid(USAGE))?,
            _ => return Err(invalid(USAGE)),
        };
        if flags.insert(k, v).is_some() {
            return Err(invalid(USAGE));
        }
    }
    let get = |k: &str| flags.get(k).copied();
    let root = &opts.root;
    let (intend, withdraw, path) = (get("--intend"), get("--withdraw"), get("--path"));
    if intend.is_some() || withdraw.is_some() {
        if intend.is_some() == withdraw.is_some()
            || flags.len() != 2 + usize::from(intend.is_some() && path.is_some())
        {
            return Err(invalid(USAGE));
        }
        let id = work::change(
            root,
            get("--session").ok_or_else(|| invalid(USAGE))?,
            intend,
            withdraw,
            path,
        )?;
        if opts.json {
            println!("{}", json!({"cid":id.to_string()}));
        } else {
            println!("{id}");
        }
    } else {
        let remember = get("--brief").is_some();
        let updates = get("--updates").is_some();
        if (updates && get("--session").is_none())
            || (get("--session").is_some()
                && (!remember || flags.len() != 2 + usize::from(updates)))
        {
            return Err(invalid(USAGE));
        }
        let query = read::Query {
            root,
            on: get("--on"),
            who: get("--participant"),
            path,
            brief: remember,
        };
        if get("--follow").is_some() {
            return follow::run(query, get("--since"), opts.json);
        }
        let reader = get("--session").map(|id| read::Reader {
            id,
            rolling: updates,
        });
        let _read = super::timing::read();
        let result = query.report(None, get("--since"), reader)?;
        if updates
            && result["baseline"] == false
            && result["signalsChanged"] == false
            && result["changes"].as_array().is_some_and(Vec::is_empty)
        {
            return Ok(ExitCode::SUCCESS);
        }
        let _render = super::timing::leg("render");
        if opts.json {
            println!("{result}");
        } else {
            print!("{}", read::render(&result));
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// Live generation labels only. Missing Berth coverage never releases a commitment.
pub(super) fn activity() -> Option<BTreeMap<String, String>> {
    contacts().map(|rows| rows.into_iter().map(|c| (c.session, c.activity)).collect())
}
