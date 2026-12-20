//! Device-local inspection of the exact pre-claim tuple in a proposal note.
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;

use cid::Cid;
use serde::Serialize;

use super::grant::GrantVerification;
use crate::flow::{
    flag_hint, intend,
    misses::{self, OpenMiss},
    parse_global, FlowError, FlowResult,
};

pub(in crate::flow) const USAGE: &str =
    "epr flow carry show --miss <folded-event-cid> --project P --closure K --commit C --grant <commitment-cid> [--json] [--root DIR]";

#[derive(Serialize)]
struct Selection<'a> {
    miss: String,
    project: &'a str,
    closure: &'a str,
    commit: &'a str,
    grant: String,
}

impl<'a> Selection<'a> {
    fn parse(args: &'a [String]) -> FlowResult<Self> {
        let flags = ["--miss", "--project", "--closure", "--commit", "--grant"];
        let mut fields = BTreeMap::new();
        for pair in args.chunks(2) {
            let flag = pair[0].as_str();
            if !flags.contains(&flag) {
                return Err(FlowError::InvalidArguments(format!(
                    "unknown carry show argument `{flag}`{}\nusage: {USAGE}",
                    flag_hint(flag, &flags)
                )));
            }
            let value = pair
                .get(1)
                .map(String::as_str)
                .filter(|v| !v.trim().is_empty() && !v.starts_with("--"))
                .ok_or_else(|| {
                    FlowError::InvalidArguments(format!("{flag} needs a value\nusage: {USAGE}"))
                })?;
            if fields.insert(flag, value).is_some() {
                return Err(FlowError::InvalidArguments(format!(
                    "carry show accepts {flag} only once"
                )));
            }
        }
        let field = |key| {
            fields.get(key).copied().ok_or_else(|| {
                FlowError::InvalidArguments(format!("carry show needs {key}\nusage: {USAGE}"))
            })
        };
        let cid = |key| -> FlowResult<String> {
            let raw = field(key)?;
            Ok(raw
                .parse::<Cid>()
                .map_err(|_| {
                    FlowError::InvalidArguments(format!("{key} needs a content identifier"))
                })?
                .to_string())
        };
        let project = field("--project")?;
        let closure = field("--closure")?;
        super::validate_project(project)?;
        super::validate_closure(closure)?;
        let commit = field("--commit")?;
        intend::validate_oid(commit, "--commit")?;
        Ok(Self {
            miss: cid("--miss")?,
            project,
            closure,
            commit,
            grant: cid("--grant")?,
        })
    }
}

/// The closed set of `reasonCode`s a refused inspection carries (C1 cut, N7). The watcher maps
/// each to its pass: `grant`, `signer` and `declined-by-grant` decline the miss under the grant;
/// `settled`, `stale` and `already-carried` skip it with no decline; `unreadable` ends the pass.
pub(in crate::flow) const REASON_CODES: [&str; 7] = [
    "grant",
    "signer",
    "declined-by-grant",
    "settled",
    "stale",
    "already-carried",
    "unreadable",
];

/// One refusal: its closed code and the sentence a reader is shown.
type Refusal = (&'static str, String);

fn refusal(code: &'static str, reason: impl Into<String>) -> Refusal {
    debug_assert!(REASON_CODES.contains(&code));
    (code, reason.into())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Inspection<'a> {
    selection: &'a Selection<'a>,
    status: &'static str,
    served_store: Option<PathBuf>,
    reason: Option<String>,
    reason_code: Option<&'static str>,
    proposal: Option<OpenMiss>,
    grant: Option<GrantVerification>,
    local_integration_landing: Option<crate::flow::misses::Landing>,
    ref_reachability: &'static str,
}

impl<'a> Inspection<'a> {
    fn refused(selection: &'a Selection<'a>) -> Self {
        Self {
            selection,
            status: "refused",
            served_store: None,
            reason: None,
            reason_code: None,
            proposal: None,
            grant: None,
            local_integration_landing: None,
            ref_reachability: "unchecked-before-fetch",
        }
    }
}

pub(in crate::flow) fn run(args: &[String]) -> FlowResult<ExitCode> {
    let (opts, rest) = parse_global(args)?;
    let selection = Selection::parse(&rest)?;
    let mut result = Inspection::refused(&selection);
    match inspect(&mut result)? {
        Ok(()) => result.status = "proposed",
        Err((code, reason)) => {
            result.reason_code = Some(code);
            result.reason = Some(reason);
        }
    }
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&result)?);
    } else {
        println!(
            "{}  miss {}  grant {}",
            result.status, selection.miss, selection.grant
        );
        println!(
            "project {}  closure {}  commit {}",
            selection.project, selection.closure, selection.commit
        );
        if let Some(root) = &result.served_store {
            println!("served checkout {}", root.display());
        }
        if let Some(proposal) = &result.proposal {
            println!(
                "intent {}  ref {}  announcer {}  wait until {}",
                proposal.intent,
                proposal.git_ref,
                proposal.announcer.as_deref().unwrap_or("local"),
                proposal
                    .wait_until
                    .map_or_else(|| "unknown".into(), |s| s.to_string())
            );
        }
        if let Some(grant) = &result.grant {
            if let Some(bound) = &grant.verified_bound {
                println!(
                    "verified grant clause {}  bound {}",
                    grant.clause.as_deref().unwrap_or("unknown"),
                    serde_json::to_string(bound)?
                );
            } else {
                println!(
                    "grant audit: {}  current verified bound unavailable",
                    grant.status
                );
            }
        }
        if let (Some(code), Some(reason)) = (result.reason_code, &result.reason) {
            println!("reason ({code}): {reason}");
        }
        if let Some(landing) = result.local_integration_landing {
            println!(
                "local integration landing: {}",
                serde_json::to_string(&landing)?
            );
        }
        println!("authorized ref ancestry: {}", result.ref_reachability);
    }
    Ok(if result.status == "proposed" {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

struct Inspector {
    root: PathBuf,
    me: String,
    steward: String,
    admits: Box<super::Admits<'static>>,
}

#[cfg(not(feature = "peer"))]
fn inspector() -> Result<Inspector, String> {
    Err("peer support is unavailable in this build".into())
}

#[cfg(feature = "peer")]
fn inspector() -> Result<Inspector, String> {
    use crate::{device_key, peer};
    use eprfs_peer::HeadTable;

    let peer_dir = peer::peer_dir().map_err(|e| e.to_string())?;
    let heads =
        HeadTable::load(&peer_dir).map_err(|e| format!("cannot read the served store: {e}"))?;
    let store = heads
        .store
        .ok_or("this device has no recorded served flow store")?;
    let root = store.root;
    let expected_log = crate::flow::plane::flows_path(&root).map_err(|e| e.to_string())?;
    let log = store
        .log
        .canonicalize()
        .map_err(|e| format!("the recorded served flow log is unavailable: {e}"))?;
    if !log.is_file() || expected_log.canonicalize().ok().as_ref() != Some(&log) {
        return Err("the recorded flow log differs from the served checkout".into());
    }
    let key_file = device_key::resolve_path().map_err(|e| e.to_string())?;
    let key = device_key::DeviceKey::inspect(&key_file)
        .map_err(|e| format!("cannot inspect this device key: {e}"))?;
    let me = key.did_key();
    let (lineage, steward) = super::grant::pinned_steward(&root, &me, &key_file)?;
    let device = peer::Device {
        key,
        lineage,
        peer_dir,
    };
    let admission = device.admission().map_err(|e| e.to_string())?;
    if !admission.admits_device(&me) {
        return Err("the carrying device has no admitted endpoint on the pinned roster".into());
    }
    Ok(Inspector {
        root,
        me,
        steward,
        admits: Box::new(move |did| admission.admits_device(did)),
    })
}

fn inspect(result: &mut Inspection<'_>) -> FlowResult<Result<(), Refusal>> {
    let selection = result.selection;
    let Inspector {
        root,
        me,
        steward,
        admits,
    } = match inspector() {
        Ok(inspector) => inspector,
        Err(why) => return Ok(Err(refusal("unreadable", why))),
    };
    result.served_store = Some(root.clone());
    let records = super::grant::read_records(&root)?;
    let grant_id = selection
        .grant
        .parse::<Cid>()
        .map_err(|e| FlowError::InvalidArguments(e.to_string()))?;
    let grant = result.grant.insert(super::grant::inspect_grant(
        &root, &records, &grant_id, &me,
    )?);
    let Some(bound) = &grant.verified_bound else {
        return Ok(Err(refusal(
            "grant",
            "the exact grant has no current verified bound",
        )));
    };
    if !bound.signed_for(&me, &steward) {
        return Ok(Err(refusal(
            "signer",
            "the verified grant runner or steward differs from the pinned roster",
        )));
    }

    let open = misses::open_misses_with(
        &records,
        &*admits,
        Some(&me),
        misses::Reposts::LatestPosting,
    );
    let mut matches = open.iter().filter(|row| {
        row.event == selection.miss
            && row.project == selection.project
            && row.closure == selection.closure
            && row.commit == selection.commit
    });
    let Some(miss) = matches.next() else {
        let posting = records
            .iter()
            .find(|(cid, _)| cid.to_string() == selection.miss);
        // A posting the fold holds but did not admit is a signer refusal, which the pass stops
        // on and records; `settled` would let it skip silently (review N-B8).
        if let Some((_, elohim_epr_rea::FlowRecord::Event(event))) = posting {
            if crate::flow::via_device(event).is_some_and(|writer| writer == me || !admits(writer))
            {
                return Ok(Err(refusal(
                    "signer",
                    "the miss did not cross from an admitted sibling of the grant's steward",
                )));
            }
        }
        if let Some(posting) = posting {
            let old = misses::open_misses(std::slice::from_ref(posting), &*admits, Some(&me));
            if let Some(current) = old
                .iter()
                .filter(|row| {
                    row.project == selection.project
                        && row.closure == selection.closure
                        && row.commit == selection.commit
                })
                .find_map(|old| {
                    open.iter().find(|row| {
                        row.intent == old.intent
                            && row.announcer == old.announcer
                            && row.project == old.project
                            && row.closure == old.closure
                            && row.event != old.event
                    })
                })
            {
                return Ok(Err(refusal(
                    "stale",
                    format!(
                        "stale proposal; the current folded posting is {} at commit {} on {}",
                        current.event, current.commit, current.git_ref
                    ),
                )));
            }
        }
        return Ok(Err(refusal(
            "settled",
            "no open folded miss matches this event, project, closure and commit",
        )));
    };
    if matches.next().is_some() || !exact_posting(&records, miss) {
        return Ok(Err(refusal(
            "unreadable",
            "the named posting has ambiguous or mismatched proposal fields",
        )));
    }
    let miss = result.proposal.insert(miss.clone());
    if miss
        .announcer
        .as_deref()
        .is_none_or(|did| did == me || !admits(did))
    {
        return Ok(Err(refusal(
            "signer",
            "the miss did not cross from an admitted sibling of the grant's steward",
        )));
    }
    if !bound.covers_project(&miss.project) {
        return Ok(Err(refusal(
            "declined-by-grant",
            "the verified grant does not cover this project",
        )));
    }
    if miss.git_ref.strip_prefix("refs/heads/").is_none() {
        return Ok(Err(refusal(
            "declined-by-grant",
            "the posting does not name a full branch ref",
        )));
    }
    if !bound.covers_ref(&miss.git_ref) {
        return Ok(Err(refusal(
            "declined-by-grant",
            "the proposed branch is outside the verified grant",
        )));
    }
    let landing = crate::flow::misses::landing_probe(&root)(miss);
    result.local_integration_landing = Some(landing);
    let now = super::unix_ms() / 1000;
    if miss.wait_until.is_none() {
        return Ok(Err(refusal(
            "unreadable",
            "the posting has no usable wait deadline",
        )));
    }
    let (_, settled) = crate::flow::misses::offerable_misses(vec![miss.clone()], &|_| landing, now);
    if let Some(row) = settled.first() {
        return Ok(Err(refusal("settled", super::settled_reason(miss, row.by))));
    }
    if let Some(claim) = super::live_carries(&records, &admits, Some(&me), now)
        .iter()
        .find(|c| c.intent == miss.intent && c.project == miss.project && c.closure == miss.closure)
    {
        return Ok(Err(refusal(
            "already-carried",
            format!("this miss already has a live carry {}", claim.commitment),
        )));
    }
    Ok(Ok(()))
}

fn exact_posting(records: &[(Cid, elohim_epr_rea::FlowRecord)], miss: &OpenMiss) -> bool {
    let Some((_, elohim_epr_rea::FlowRecord::Event(event))) = records
        .iter()
        .find(|(cid, _)| cid.to_string() == miss.event)
    else {
        return false;
    };
    // The open-miss display coalesces rows and tolerates repeated env keys. A proposal must be
    // independently identifiable on this one posting even when the posting lists several projects.
    let single = |prefix| intend::slot(&event.classified_as, prefix);
    let Some(projects) = single("env:miss=").and_then(|raw| intend::posted_closures(raw).ok())
    else {
        return false;
    };
    event.action == elohim_epr_rea::ReaVerb::Cite
        && event.classified_as.first().map(String::as_str) == Some("dev-landing:misses")
        && projects.get(&miss.project) == Some(&miss.closure)
        && single("env:commit=") == Some(&miss.commit)
        && single("env:ref=") == Some(&miss.git_ref)
        && single("env:change=") == Some(&miss.change)
        && single("via:") == miss.announcer.as_deref()
        && single("env:wait_until=").and_then(|value| value.parse().ok()) == miss.wait_until
}
