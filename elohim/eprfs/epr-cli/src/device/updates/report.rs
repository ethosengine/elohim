//! What `epr device updates status` and the one line of `epr device status` say, from the state
//! file alone.
use super::super::{
    arrival::{Check, State},
    arrival_work,
};
use super::{Build, Outcome, Process, Record, Step, Tool};
use crate::actor::short_did;
use chrono::{DateTime, Utc};
use elohim_device_runtime::bin_store::{Registry, Store};
use serde::Serialize;

/// A last look older than this says nothing about now.
const STALE_S: i64 = 60 * 60;

/// What the last run found, in plain words.
#[derive(Serialize)]
pub(super) struct Said {
    pub(super) state: State,
    pub(super) line: String,
    #[serde(skip)]
    pub(super) detail: Vec<String>,
    cure: Option<String>,
}

type Stored = Result<Option<Record>, String>;

fn stored() -> Stored {
    let dir = arrival_work::worker_dir().map_err(|e| e.to_string())?;
    let mut record = super::read(&dir).map_err(super::Unread::why)?;
    if let Some(record) = &mut record {
        say_fetches(record);
        forget_what_is_gone(record, &|tool, release| {
            crate::bin::sibling::not_run_dir(tool).is_ok_and(|dir| {
                std::fs::read_dir(dir.join(release)).is_ok_and(|mut bins| bins.next().is_some())
            })
        });
    }
    Ok(record)
}

/// A release is fetched only while its files are `here`, whatever the last look recorded.
pub(super) fn forget_what_is_gone(record: &mut Record, here: &dyn Fn(&str, &str) -> bool) {
    for (name, tool) in &mut record.tools {
        if tool
            .fetched
            .take_if(|build| !here(name, &build.release))
            .is_some()
            && tool.outcome == Outcome::Fetched
        {
            tool.outcome = Outcome::NotFetched;
            tool.why =
                Some("it was fetched, but its files are gone; the next look fetches it".into());
        }
    }
}

/// Say how far each chosen fetch is, from whether the run that chose it still works.
pub(super) fn say_fetches(record: &mut Record) {
    let running = record.fetching.as_ref().is_some_and(Process::is_running);
    for tool in record.tools.values_mut() {
        let Some(step) = tool.draw else {
            continue;
        };
        let how = match (step, running) {
            (Step::Waiting, true) => "its fetch has not started yet",
            (Step::Started, true) => "it is being fetched now",
            (Step::Waiting, false) => "the look was interrupted before its fetch started",
            (Step::Started, false) => "its fetch was interrupted",
        };
        tool.why = Some(match tool.why.take() {
            Some(why) => format!("{how}; {why}"),
            None => how.into(),
        });
    }
}

fn say_now(record: &Stored) -> Said {
    let registry = Registry::discover().ok();
    say(record, Utc::now(), &|tool| {
        let store = Store::from_environment(tool, registry.as_ref()?).ok()?;
        crate::bin::current_cid(&store)
    })
}

pub(super) fn print() {
    let said = say_now(&stored());
    println!("{}", said.line);
    said.detail.iter().for_each(|line| println!("{line}"));
}

pub(super) fn json() -> Result<serde_json::Value, String> {
    let record = stored();
    let mut out = serde_json::to_value(say_now(&record)).map_err(|e| e.to_string())?;
    out["record"] = serde_json::to_value(record.ok().flatten()).map_err(|e| e.to_string())?;
    Ok(out)
}

/// The one line `epr device status` shows.
pub(in crate::device) fn check() -> Check {
    let said = say_now(&stored());
    Check::new("updates", said.state, said.line, said.cure)
}

/// One line of plain text. A reason can carry what another device wrote, and these lines are read
/// at every session start.
fn plain(text: &str) -> String {
    const MOST: usize = 600;
    let mut line: String = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() || c == ' ' {
                c
            } else {
                '?'
            }
        })
        .collect();
    if line.len() > MOST {
        line.truncate(MOST - 3);
        line.push_str("...");
    }
    line
}

/// `installed` is each tool's release now, which a landing since the last look may have moved.
pub(super) fn say(
    record: &Stored,
    now: DateTime<Utc>,
    installed: &dyn Fn(&str) -> Option<String>,
) -> Said {
    let unknown = |line: String, detail: Vec<String>, cure: &str| Said {
        state: State::Unknown,
        line,
        detail,
        cure: Some(cure.into()),
    };
    let record = match record {
        Ok(Some(record)) => record,
        Ok(None) => {
            return unknown(
                "this device has not looked for updates yet".into(),
                Vec::new(),
                "epr device updates run",
            )
        }
        Err(why) => {
            return unknown(
                format!("could not look: {}", plain(why)),
                Vec::new(),
                "epr device updates run",
            )
        }
    };
    let last = record.looked_at.as_deref().unwrap_or("never");
    let mut detail = Vec::new();
    let mut lines = Vec::new();
    let mut state = State::Ok;
    for (name, tool) in &record.tools {
        let current = installed(name);
        let (tool_state, line) = tool_line(name, tool, current.as_deref());
        if state == State::Ok || tool_state == State::Unknown {
            state = tool_state;
        }
        detail.push(line.clone());
        detail.extend(tool_detail(name, tool, current.as_deref()));
        lines.push(line);
    }
    for (name, receipt) in &record.trials {
        if record.tools.get(name).and_then(|t| t.trial.as_ref()) != Some(&receipt.detail) {
            detail.push(format!(
                "  {name} last trial at {}: {}",
                super::stamp(receipt.at),
                plain(&receipt.detail)
            ));
        }
    }
    detail.push(format!("last look: {last}"));
    if let Some(failure) = &record.could_not_look {
        return unknown(
            format!(
                "could not look at {}: {}; last look: {last}",
                failure.at,
                plain(&failure.why)
            ),
            detail,
            "epr device updates run",
        );
    }
    let age = DateTime::parse_from_rfc3339(last)
        .ok()
        .map(|at| (now - at.with_timezone(&Utc)).num_seconds());
    if !age.is_some_and(|age| (-60..=STALE_S).contains(&age)) {
        return unknown(
            format!("could not look lately; last look: {last}"),
            detail,
            "epr peer serve looks about every 15 minutes, and never when it was started with \
             EPR_UPDATES_EVERY_S=0",
        );
    }
    Said {
        state,
        line: if lines.is_empty() {
            format!("this device follows no tool; last look: {last}")
        } else {
            format!("{}; last look: {last}", lines.join("; "))
        },
        detail,
        cure: None,
    }
}

fn tool_line(name: &str, tool: &Tool, installed: Option<&str>) -> (State, String) {
    let why = &tool
        .why
        .as_deref()
        .map_or_else(|| "no reason was recorded".into(), plain);
    let commit = |build: &Option<Build>| {
        build
            .as_ref()
            .and_then(|build| build.commit.get(..12))
            .unwrap_or("unknown")
            .to_owned()
    };
    match tool.outcome {
        Outcome::Skipped => return (State::Ok, format!("{name}: not looked for, {why}")),
        Outcome::CouldNotLook => return (State::Unknown, format!("{name}: could not look: {why}")),
        Outcome::NoneNewer | Outcome::NotFetched | Outcome::Fetched => {}
    }
    let Some(installed) = installed else {
        return (
            State::Unknown,
            format!("{name}: could not read the installed release"),
        );
    };
    let is = |build: &Option<Build>| build.as_ref().is_some_and(|b| b.release == installed);
    if !is(&tool.installed) {
        return (
            State::Ok,
            if is(&tool.fetched) || is(&tool.newest) {
                format!("{name}: the newer release was installed since the last look")
            } else {
                format!("{name}: the installed release changed since the last look")
            },
        );
    }
    let newest = commit(&tool.newest);
    match tool.outcome {
        Outcome::Fetched => {
            let fetched = commit(&tool.fetched);
            let still_newer = if fetched == newest {
                String::new()
            } else {
                format!("; {newest} is newer still and was not fetched: {why}")
            };
            (
                State::Ok,
                format!(
                    "{name}: a newer release ({fetched}) is on this device, not installed\
                     {still_newer}"
                ),
            )
        }
        Outcome::NotFetched => (
            State::Degraded,
            format!("{name}: a newer release ({newest}) is offered but was not fetched: {why}"),
        ),
        _ => (
            State::Ok,
            format!(
                "{name}: no newer release is offered; {} is installed",
                commit(&tool.installed)
            ),
        ),
    }
}

fn tool_detail(name: &str, tool: &Tool, current: Option<&str>) -> Vec<String> {
    let build = |build: &Option<Build>, none: &str| {
        build.as_ref().map_or_else(
            || none.to_owned(),
            |build| {
                let from = build
                    .device
                    .as_deref()
                    .map(|device| format!(", from {}", short_did(device)))
                    .unwrap_or_default();
                format!("{} built from {}{from}", build.release, build.commit)
            },
        )
    };
    if tool.outcome == Outcome::Skipped {
        return Vec::new();
    }
    let (none, not_here) = if matches!(tool.outcome, Outcome::CouldNotLook | Outcome::Skipped) {
        ("unknown", "unknown")
    } else {
        ("none newer", "no")
    };
    let mut lines = vec![
        format!("  installed: {}", current.unwrap_or("unknown")),
        format!(
            "  installed at last look: {}",
            build(&tool.installed, "unknown")
        ),
        format!("  newest available: {}", build(&tool.newest, none)),
        format!("  fetched: {}", build(&tool.fetched, not_here)),
    ];
    if tool.received_bytes > 0 || tool.reused_bytes > 0 {
        lines.push(format!(
            "  received {} bytes, reused {} bytes",
            tool.received_bytes, tool.reused_bytes
        ));
    }
    if let Some(trial) = &tool.trial {
        lines.push(format!("  trial: {}", plain(trial)));
    }
    if tool.outcome == Outcome::Fetched
        && current.is_some_and(|cid| {
            tool.fetched.as_ref().is_some_and(|f| f.release != cid)
                && tool
                    .installed
                    .as_ref()
                    .is_some_and(|old| old.release == cid)
        })
    {
        lines.push(format!("  to install from the matching published checkout use epr bin follow --tool {name} --repo <checkout>"));
    }
    lines.extend(tool.why.iter().map(|why| format!("  why: {}", plain(why))));
    lines.extend(
        tool.passed_over
            .iter()
            .map(|why| format!("  passed over: {}", plain(why))),
    );
    lines
}
