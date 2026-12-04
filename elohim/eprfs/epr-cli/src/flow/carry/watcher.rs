//! The native verbs the grant-bound carry watcher calls beside the claim verbs: who may answer a
//! proposal (`carry answerer`), the two carrier exception observations (`carry observe`), and the
//! supervised entry point that starts the watcher pass (`carry watch`).
//!
//! Station C1 of the unattended gate carry plan (brief `c1-cut.md`, contracts N5, N6 and N9). The
//! watcher itself is Python (`genesis/agentic/bin/held-tool-watch carry-watch`); these verbs are
//! the records and judgements it asks the device for, so no script decides them.

use std::collections::BTreeMap;
use std::process::ExitCode;

use cid::Cid;
use elohim_epr_rea::FlowRecord;
use serde::Serialize;

use crate::flow::note::MEASURE_SLOT_PREFIX;
use crate::flow::{flag_hint, measures, parse_global, take_opt, FlowError, FlowResult};

pub(in crate::flow) const ANSWERER_USAGE: &str =
    "epr flow carry answerer --session S [--json] [--root DIR]";
pub(in crate::flow) const OBSERVE_USAGE: &str =
    "epr flow carry observe --measure carry-unanswered@1|carry-grant-expired@1 --grant G --subject S [--json] [--root DIR]";
pub(in crate::flow) const WATCH_USAGE: &str =
    "epr flow carry watch --grant G [--every SECONDS] [--code-root DIR]";

/// How a watcher-pass refusal names the checkout it looked in.
const SERVED_CHECKOUT: &str = "served checkout";
const CODE_ROOT: &str = "code root";

/// The only measures `carry observe` writes: the carrying device's two exception readings.
const OBSERVED_MEASURES: [&str; 2] = ["carry-unanswered@1", "carry-grant-expired@1"];

/// Every flag of one verb takes a value, at most once; anything else is a usage error.
fn value_flags(rest: &[String], allowed: &[&str], usage: &str) -> FlowResult<()> {
    let mut seen = Vec::new();
    let mut index = 0;
    while index < rest.len() {
        let flag = rest[index].as_str();
        if !allowed.contains(&flag) {
            return Err(FlowError::InvalidArguments(format!(
                "unknown argument `{flag}`{}\nusage: {usage}",
                flag_hint(flag, allowed)
            )));
        }
        if rest
            .get(index + 1)
            .is_none_or(|value| value.trim().is_empty() || value.starts_with("--"))
        {
            return Err(FlowError::InvalidArguments(format!(
                "{flag} needs a value\nusage: {usage}"
            )));
        }
        if seen.contains(&flag) {
            return Err(FlowError::InvalidArguments(format!(
                "{flag} is accepted only once\nusage: {usage}"
            )));
        }
        seen.push(flag);
        index += 2;
    }
    Ok(())
}

fn need(rest: &[String], flag: &str, usage: &str) -> FlowResult<String> {
    take_opt(rest, flag)?
        .ok_or_else(|| FlowError::InvalidArguments(format!("needs {flag}\nusage: {usage}")))
}

fn grant_cid(raw: &str) -> FlowResult<Cid> {
    raw.parse().map_err(|_| {
        FlowError::InvalidArguments(format!("--grant `{raw}` is not a content identifier"))
    })
}

/// Whether a session could answer a carry proposal on this device.
#[derive(Debug, Serialize)]
struct Answerer {
    session: String,
    eligible: bool,
    reason: Option<&'static str>,
}

/// `epr flow carry answerer`: exit 0 when the session is eligible, 1 when it is not, 2 on a usage
/// error or when its records cannot be read. Read-only.
pub(in crate::flow) fn run_answerer(args: &[String]) -> FlowResult<ExitCode> {
    let (opts, rest) = parse_global(args)?;
    value_flags(&rest, &["--session"], ANSWERER_USAGE)?;
    let session = need(&rest, "--session", ANSWERER_USAGE)?;
    let reason = match super::grant::session_standing(&opts.root, &session) {
        Ok(_) => None,
        Err(refusal) => Some(refusal.answerer_reason().ok_or_else(|| {
            FlowError::Unavailable(format!(
                "session `{session}` could not be read: {}",
                refusal.detail()
            ))
        })?),
    };
    let answer = Answerer {
        session,
        eligible: reason.is_none(),
        reason,
    };
    if opts.json {
        println!("{}", serde_json::to_string(&answer)?);
    } else {
        match answer.reason {
            None => println!("eligible  {}", answer.session),
            Some(reason) => println!("not eligible  {}  ({reason})", answer.session),
        }
    }
    Ok(if answer.eligible {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// The receipt of one carrier exception observation.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Observed {
    measure: String,
    subject: String,
    grant: String,
    runner: String,
    written: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    record: Option<String>,
}

/// `epr flow carry observe`: one runner-attributed observation of a carrier exception, at most
/// once per (measure, subject) from this device.
pub(in crate::flow) fn run_observe(args: &[String]) -> FlowResult<ExitCode> {
    let (opts, rest) = parse_global(args)?;
    value_flags(&rest, &["--measure", "--grant", "--subject"], OBSERVE_USAGE)?;
    let measure = need(&rest, "--measure", OBSERVE_USAGE)?;
    if !OBSERVED_MEASURES.contains(&measure.as_str()) {
        return Err(FlowError::InvalidArguments(format!(
            "carry observe writes only {}; got `{measure}`",
            OBSERVED_MEASURES.join(" or ")
        )));
    }
    let grant = grant_cid(&need(&rest, "--grant", OBSERVE_USAGE)?)?.to_string();
    let subject = need(&rest, "--subject", OBSERVE_USAGE)?;
    super::grant::require_observed_grant(&opts.root, &grant)?;
    let runner = super::grant::current_device().map_err(FlowError::InvalidArguments)?;
    let records = super::grant::read_records(&opts.root)?;
    let mut observed = Observed {
        measure,
        subject,
        grant,
        runner,
        written: false,
        record: None,
    };
    if let Some(existing) = own_observation(&records, &observed.measure, &observed.subject) {
        observed.record = Some(existing.to_string());
    } else {
        let env = BTreeMap::from([
            ("grant".to_string(), observed.grant.clone()),
            ("runner".to_string(), observed.runner.clone()),
        ]);
        let outcome = crate::flow::note::observe_as_runner(
            &opts.root,
            "observation",
            &observed.measure,
            &observed.subject,
            1.0,
            None,
            &env,
            Some(&format!("carrier exception under grant {}", observed.grant)),
            &observed.runner,
            &measures::default_measures(&opts.root),
        )?;
        observed.written = outcome.appended;
        observed.record = Some(outcome.record_cid);
    }
    if opts.json {
        println!("{}", serde_json::to_string(&observed)?);
    } else if observed.written {
        println!("observed {}  {}", observed.measure, observed.subject);
    } else {
        println!(
            "{} on {} is already recorded from this device",
            observed.measure, observed.subject
        );
    }
    Ok(ExitCode::SUCCESS)
}

/// This device's own observation of `measure` on `subject`, if one is in its fold. A record
/// folded from a sibling (`via:`) is that sibling's, not this device's.
fn own_observation(records: &[(Cid, FlowRecord)], measure: &str, subject: &str) -> Option<Cid> {
    let measure_slot = format!("{MEASURE_SLOT_PREFIX}{measure}");
    records.iter().find_map(|(cid, record)| match record {
        FlowRecord::Event(event)
            if event.classified_as.iter().any(|slot| slot == &measure_slot)
                && !event
                    .classified_as
                    .iter()
                    .any(|slot| slot.starts_with(crate::flow::intend::VIA_PREFIX))
                && (event.classified_as.get(1).map(String::as_str) == Some(subject)
                    || event.resource.to_string() == subject) =>
        {
            Some(*cid)
        }
        _ => None,
    })
}

/// The only variables the watcher pass inherits (ruling R10 of the C1 cut): a keep list, never a
/// drop list, so no undeclared lookup input (`NODE_OPTIONS`, `PYTHONPATH`, `JUST_*`, a pinned tool
/// binary, a session's identity, any `GIT_*`) reaches the gate the pass runs. Python reads its own
/// variables before the pass could scrub them, so the scrub happens here, before the exec.
pub(crate) fn kept(name: &str) -> bool {
    const EXACT: [&str; 5] = [
        "HOME",
        "PATH",
        "CARGO_HOME",
        "RUSTUP_HOME",
        "CARGO_TARGET_POOL_ROOT",
    ];
    EXACT.contains(&name) || name.starts_with("XDG_")
}

/// `epr flow carry watch`: exec the watcher pass with only the kept environment. It exists so
/// `epr device supervise`, which runs only `bin:` programs, can keep the Python pass alive.
///
/// Without `--code-root` the pass is the one in the checkout this device's peer serves, run there.
/// With `--code-root R` (an absolute path to an existing directory) the pass is R's own, resolved
/// by the same checks, run in R and told the served store with `--store-root`. The launcher
/// validates nothing else about R (whether it is a linked worktree, clean or enrolled): the watcher
/// does that.
pub(in crate::flow) fn run_watch(args: &[String]) -> FlowResult<ExitCode> {
    value_flags(args, &["--grant", "--every", "--code-root"], WATCH_USAGE)?;
    let grant = grant_cid(&need(args, "--grant", WATCH_USAGE)?)?.to_string();
    let every = take_opt(args, "--every")?
        .map(|raw| match raw.parse::<u64>() {
            Ok(seconds) if seconds > 0 => Ok(seconds),
            _ => Err(FlowError::InvalidArguments(format!(
                "--every needs a positive number of seconds, got `{raw}`"
            ))),
        })
        .transpose()?;
    let code_root = take_opt(args, "--code-root")?
        .map(code_root_dir)
        .transpose()?;
    let store = served_root()?;
    let (root, place) = match &code_root {
        Some(code_root) => (code_root, CODE_ROOT),
        None => (&store, SERVED_CHECKOUT),
    };
    let script = watcher_script(root, place)?;
    let python = resolve_python()?;
    let mut command = std::process::Command::new(&python);
    command
        .arg(&script)
        .args(["carry-watch", "--grant", &grant])
        .current_dir(root);
    if code_root.is_some() {
        eprintln!(
            "carry watch: exec {} {} carry-watch --grant {grant} --store-root {} in code root {}",
            python.display(),
            script.display(),
            store.display(),
            root.display()
        );
        command.arg("--store-root").arg(&store);
    } else {
        eprintln!(
            "carry watch: exec {} {} carry-watch --grant {grant} in {}",
            python.display(),
            script.display(),
            root.display()
        );
    }
    if let Some(every) = every {
        command.args(["--every", &every.to_string()]);
    }
    command.env_clear();
    for (name, value) in std::env::vars_os() {
        if name.to_str().is_some_and(kept) {
            command.env(&name, value);
        }
    }
    command.env("PYTHONDONTWRITEBYTECODE", "1");
    exec(command)
}

/// `--code-root`: an absolute path to an existing directory, refused as a usage error otherwise.
fn code_root_dir(raw: String) -> FlowResult<std::path::PathBuf> {
    let root = std::path::PathBuf::from(&raw);
    if !root.is_absolute() {
        return Err(FlowError::InvalidArguments(format!(
            "--code-root `{raw}` is not an absolute path\nusage: {WATCH_USAGE}"
        )));
    }
    if !std::fs::metadata(&root).is_ok_and(|metadata| metadata.is_dir()) {
        return Err(FlowError::InvalidArguments(format!(
            "--code-root `{raw}` is not an existing directory\nusage: {WATCH_USAGE}"
        )));
    }
    Ok(root)
}

/// The watcher pass in the checkout `root` (review N-B7): `root` is absolute, and the script is a
/// regular file, not a symlink, whose canonical path lies under the canonical root. Each refusal
/// names which of these failed, and names `root` as `place` (the served checkout or the code root).
fn watcher_script(root: &std::path::Path, place: &str) -> FlowResult<std::path::PathBuf> {
    const SCRIPT: &str = "genesis/agentic/bin/held-tool-watch";
    if !root.is_absolute() {
        return Err(FlowError::Unavailable(format!(
            "the {place} `{}` is not an absolute path",
            root.display()
        )));
    }
    let script = root.join(SCRIPT);
    let metadata = std::fs::symlink_metadata(&script).map_err(|error| {
        FlowError::Unavailable(format!(
            "the {place} {} has no {SCRIPT}: {error}",
            root.display()
        ))
    })?;
    if metadata.file_type().is_symlink() {
        return Err(FlowError::Unavailable(format!(
            "{} is a symlink; the watcher pass must be a regular file in the {place}",
            script.display()
        )));
    }
    if !metadata.is_file() {
        return Err(FlowError::Unavailable(format!(
            "{} is not a regular file",
            script.display()
        )));
    }
    let canonical_root = root.canonicalize().map_err(|error| {
        FlowError::Unavailable(format!(
            "the {place} {} does not resolve: {error}",
            root.display()
        ))
    })?;
    let canonical = script.canonicalize().map_err(|error| {
        FlowError::Unavailable(format!("{} does not resolve: {error}", script.display()))
    })?;
    if !canonical.starts_with(&canonical_root) {
        return Err(FlowError::Unavailable(format!(
            "{} resolves to {}, outside the {place} {}",
            script.display(),
            canonical.display(),
            canonical_root.display()
        )));
    }
    Ok(canonical)
}

/// `python3`, resolved once to an absolute path from the PATH the pass keeps. That PATH is the
/// device's declared toolchain and stays trusted (review N-B7); resolving it here only fixes which
/// interpreter runs, names it in the start line, and skips any relative PATH entry.
fn resolve_python() -> FlowResult<std::path::PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join("python3"))
        .find(|candidate| is_executable(candidate))
        .ok_or_else(|| {
            FlowError::Unavailable("no python3 on an absolute entry of PATH".to_string())
        })
}

#[cfg(unix)]
fn is_executable(path: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &std::path::Path) -> bool {
    path.is_file()
}

#[cfg(feature = "peer")]
fn served_root() -> FlowResult<std::path::PathBuf> {
    let dir = crate::peer::peer_dir().map_err(|error| {
        FlowError::Unavailable(format!("this device's peer directory: {error}"))
    })?;
    let table = eprfs_peer::HeadTable::load(&dir).map_err(|error| {
        FlowError::Unavailable(format!("the head table in {}: {error}", dir.display()))
    })?;
    let store = table.store.ok_or_else(|| {
        FlowError::Unavailable(
            "this device has no recorded served flow store; start epr peer serve first".into(),
        )
    })?;
    Ok(store.root)
}

#[cfg(not(feature = "peer"))]
fn served_root() -> FlowResult<std::path::PathBuf> {
    Err(FlowError::Unavailable(
        "peer support is unavailable in this build".into(),
    ))
}

#[cfg(unix)]
fn exec(mut command: std::process::Command) -> FlowResult<ExitCode> {
    use std::os::unix::process::CommandExt;
    Err(FlowError::Io(command.exec()))
}

#[cfg(not(unix))]
fn exec(mut command: std::process::Command) -> FlowResult<ExitCode> {
    let status = command.status()?;
    Ok(ExitCode::from(
        u8::try_from(status.code().unwrap_or(1)).unwrap_or(1),
    ))
}
