//! Contract `flow-note-relay@1`: a note from a sandboxed shift step reaches the device store
//! through the shift launcher, never through a sandbox widened to the store.
//!
//! A linked worktree writes its main checkout's flow store ([`super::plane`]). A step sandboxed
//! to its worktree cannot. The shift launcher, which runs outside the sandbox, gives each agent
//! step an empty directory inside the worktree and names it in [`super::plane::RELAY_ENV`]. When
//! the device store refuses `epr flow note` for permission ([`super::plane::store_refusal`]), the
//! verb runs every check it can without the write ([`super::note::check_note_dated`]), leaves one
//! request here, and exits 0 saying the note is deferred. After the step the launcher runs the
//! real verb with the request's arguments and session (`genesis/agentic/shift_ops.py`,
//! `drain_note_relay`) and keeps the outcome in the step's receipt.
//!
//! The request is transient. The only durable record is the ordinary flow note the launcher's
//! run writes. Only `epr flow note` defers: every other write verb refuses in the sandbox.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::plane::{RELAY_CONTRACT, RELAY_ENV};

/// One deferred note, as the launcher reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    /// Always [`RELAY_CONTRACT`].
    pub contract: String,
    /// The verb's own arguments after `epr flow note`, exactly as given.
    pub args: Vec<String>,
    /// The session the verb resolved, which the launcher passes explicitly.
    pub session: String,
    /// The worktree the note was made in: the launcher's working directory for the real verb.
    pub worktree: String,
    /// When the step made the request (RFC 3339, UTC).
    pub requested_at: String,
}

impl Request {
    /// A request for `args`, made now in `worktree` under `session`.
    pub fn new(args: &[String], session: &str, worktree: &Path) -> Self {
        Self {
            contract: RELAY_CONTRACT.to_string(),
            args: args.to_vec(),
            session: session.to_string(),
            worktree: worktree.display().to_string(),
            requested_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        }
    }
}

/// The relay directory the launcher declared for the checkout at `root`: `None` when
/// [`RELAY_ENV`] is unset or empty.
///
/// # Errors
///
/// A declared relay that is not an existing directory strictly inside `root`, with the reason;
/// the verb then refuses as if no relay were declared.
pub fn declared(root: &Path) -> Result<Option<PathBuf>, String> {
    declared_from(root, std::env::var_os(RELAY_ENV))
}

/// [`declared`] with the variable's value given.
pub(crate) fn declared_from(
    root: &Path,
    value: Option<std::ffi::OsString>,
) -> Result<Option<PathBuf>, String> {
    let Some(value) = value.filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let path = PathBuf::from(&value);
    if !path.is_absolute() {
        return Err(format!(
            "{RELAY_ENV}={} is not an absolute path",
            path.display()
        ));
    }
    let dir = path.canonicalize().map_err(|error| {
        format!(
            "{RELAY_ENV}={} names no directory ({error})",
            path.display()
        )
    })?;
    if !dir.is_dir() {
        return Err(format!("{RELAY_ENV}={} is not a directory", path.display()));
    }
    let worktree = root
        .canonicalize()
        .map_err(|error| format!("the worktree {} cannot be read ({error})", root.display()))?;
    if dir == worktree || !dir.starts_with(&worktree) {
        return Err(format!(
            "{RELAY_ENV}={} is not inside the worktree {}",
            path.display(),
            worktree.display()
        ));
    }
    Ok(Some(dir))
}

/// Leave `request` in `dir` atomically: written under a temporary name, synced, then renamed to
/// `<nanoseconds>-<pid>.json`, so the launcher, which reads names in order, never reads half a
/// request and reads them in the order they were made.
///
/// # Errors
///
/// When the request cannot be written.
pub fn write_request(dir: &Path, request: &Request) -> std::io::Result<PathBuf> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let name = format!("{nanos:020}-{}.json", std::process::id());
    let path = dir.join(&name);
    let temporary = dir.join(format!(".{name}.tmp"));
    let text = serde_json::to_string_pretty(request).map_err(std::io::Error::other)?;
    {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(text.as_bytes())?;
        file.write_all(b"\n")?;
        file.sync_all()?;
    }
    if path.exists() {
        let _ = std::fs::remove_file(&temporary);
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("relay request {} already exists", path.display()),
        ));
    }
    std::fs::rename(&temporary, &path)?;
    Ok(path)
}

/// The flags a relayed note may carry, each at most once with its value in the next argument;
/// the shift launcher parses a request against the same list (`genesis/agentic/shift_ops.py`,
/// `NOTE_RELAY_FLAGS`). Every one is required. No `--closes`: closing a note is a disposition a
/// step names in its report, recorded from outside the sandbox.
pub const RELAY_FLAGS: [&str; 3] = ["--on", "--kind", "--reason"];

/// The flags a relayed note must carry: all of [`RELAY_FLAGS`].
pub const RELAY_REQUIRED: [&str; 3] = RELAY_FLAGS;

/// The kinds a relayed note may be: a finding or a correction.
pub const RELAY_KINDS: [&str; 2] = ["observation", "correction"];

/// The longest reason a relayed note may carry, in bytes (the launcher's
/// `NOTE_RELAY_MAX_REASON_BYTES`).
pub const RELAY_MAX_REASON_BYTES: usize = 16 * 1024;

/// Whether `args`, the verb's arguments after `epr flow note`, ask for only what the launcher
/// relays: a finding or a correction on a target, with a reason. Checked when the note would be deferred, so an honest step hears a refusal at ask time
/// instead of its operation failing at the drain.
///
/// # Errors
///
/// What the arguments ask beyond that, in words.
pub fn relayable(args: &[String]) -> Result<(), String> {
    let mut seen: Vec<&str> = Vec::new();
    let mut kind = None;
    let mut reason = None;
    let mut index = 0;
    while index < args.len() {
        let flag = args[index].as_str();
        let Some(known) = RELAY_FLAGS.iter().find(|known| **known == flag) else {
            return Err(format!(
                "a relayed note carries only {}; `{flag}` is made from outside the sandbox",
                RELAY_FLAGS.join(", ")
            ));
        };
        if seen.contains(known) {
            return Err(format!("a relayed note names {flag} once"));
        }
        let Some(value) = args.get(index + 1) else {
            return Err(format!("{flag} needs a value"));
        };
        if value.is_empty() || value.starts_with("--") {
            return Err(format!(
                "{flag} value `{value}` is empty or reads as a flag"
            ));
        }
        match flag {
            "--kind" => kind = Some(value.as_str()),
            "--reason" => reason = Some(value.as_str()),
            _ => {}
        }
        seen.push(known);
        index += 2;
    }
    let missing: Vec<&str> = RELAY_REQUIRED
        .iter()
        .copied()
        .filter(|flag| !seen.contains(flag))
        .collect();
    if !missing.is_empty() {
        return Err(format!("a relayed note needs {}", missing.join(", ")));
    }
    if let Some(kind) = kind.filter(|kind| !RELAY_KINDS.contains(kind)) {
        return Err(format!(
            "a relayed note is a finding or a correction (--kind {}), never `{kind}`",
            RELAY_KINDS.join("|")
        ));
    }
    if reason.is_some_and(|reason| reason.len() > RELAY_MAX_REASON_BYTES) {
        return Err(format!("--reason exceeds {RELAY_MAX_REASON_BYTES} bytes"));
    }
    Ok(())
}

/// The one line a deferred note prints.
pub fn deferred_line(request: &Path) -> String {
    format!(
        "DEFERRED: the device flow store is not writable from this sandbox; the note passed every \
         check and waits as {}; the shift launcher records it when this step ends \
         ({RELAY_CONTRACT}); no CID exists yet",
        request.display()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_directory_strictly_inside_the_worktree_is_a_relay() {
        let dir = tempfile::tempdir().unwrap();
        let worktree = dir.path().join("wt");
        let relay = worktree.join(".shift/operations/step/note-relay-1");
        std::fs::create_dir_all(&relay).unwrap();
        let outside = dir.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        assert_eq!(declared_from(&worktree, None), Ok(None));
        assert_eq!(declared_from(&worktree, Some("".into())), Ok(None));
        assert_eq!(
            declared_from(&worktree, Some(relay.clone().into())),
            Ok(Some(relay.canonicalize().unwrap()))
        );
        for refused in [
            outside.clone(),
            worktree.clone(),
            worktree.join("missing"),
            PathBuf::from("relative/dir"),
            worktree.join("../outside"),
        ] {
            let error = declared_from(&worktree, Some(refused.clone().into()))
                .expect_err(&refused.display().to_string());
            assert!(error.contains(RELAY_ENV), "{error}");
        }
        // A link inside the worktree to a directory outside it is outside.
        std::os::unix::fs::symlink(&outside, worktree.join("link")).unwrap();
        assert!(declared_from(&worktree, Some(worktree.join("link").into())).is_err());
    }

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn only_a_finding_or_a_correction_with_its_reason_is_relayable() {
        let note = ["--on", "a", "--kind", "observation", "--reason", "why"];
        assert_eq!(relayable(&strings(&note)), Ok(()));
        assert_eq!(
            relayable(&strings(&[
                "--reason",
                "why",
                "--kind",
                "correction",
                "--on",
                "a"
            ])),
            Ok(())
        );
        let long = "r".repeat(RELAY_MAX_REASON_BYTES + 1);
        let refused: Vec<Vec<&str>> = vec![
            vec!["--on", "a", "--kind", "ruling", "--reason", "why"],
            vec!["--on", "a", "--kind", "verdict", "--reason", "why"],
            [&note[..], &["--bind-actor", "bafyclaim"][..]].concat(),
            [&note[..], &["--session", "another"][..]].concat(),
            [&note[..], &["--report", "/etc/passwd"][..]].concat(),
            [&note[..], &["--purpose", "acceptance"][..]].concat(),
            [&note[..], &["--root", "/elsewhere"][..]].concat(),
            [&note[..], &["--json"][..]].concat(),
            [&note[..], &["--on", "b"][..]].concat(),
            [&note[..], &["extra"][..]].concat(),
            [&note[..], &["--closes", "bafyold"][..]].concat(),
            vec![
                "--closes",
                "bafyold",
                "--on",
                "a",
                "--kind",
                "correction",
                "--reason",
                "why",
            ],
            vec!["--on", "a", "--kind", "observation", "--reason"],
            vec!["--on=a", "--kind", "observation", "--reason", "why"],
            vec!["--on", "--root", "--kind", "observation", "--reason", "why"],
            vec!["--on", "a", "--kind", "observation"],
            vec![
                "--on",
                "a",
                "--kind",
                "observation",
                "--reason",
                long.as_str(),
            ],
        ];
        for args in refused {
            assert!(relayable(&strings(&args)).is_err(), "{args:?}");
        }
    }

    #[test]
    fn a_request_is_written_whole_under_an_ordered_name() {
        let dir = tempfile::tempdir().unwrap();
        let args: Vec<String> = ["--on", "a/b", "--kind", "observation", "--reason", "why"]
            .iter()
            .map(ToString::to_string)
            .collect();
        let request = Request::new(&args, "codex-1-2", dir.path());
        let first = write_request(dir.path(), &request).unwrap();
        let second = write_request(dir.path(), &request).unwrap();
        assert!(
            first.file_name() < second.file_name(),
            "{first:?} {second:?}"
        );
        let names: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert!(
            names.iter().all(|name| !name.ends_with(".tmp")),
            "{names:?}"
        );
        let read: Request =
            serde_json::from_str(&std::fs::read_to_string(&first).unwrap()).unwrap();
        assert_eq!(read, request);
        assert_eq!(read.contract, RELAY_CONTRACT);
        let value: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&first).unwrap()).unwrap();
        for field in ["contract", "args", "session", "worktree", "requestedAt"] {
            assert!(value.get(field).is_some(), "{field}: {value}");
        }
        let line = deferred_line(&first);
        assert!(line.starts_with("DEFERRED:"), "{line}");
        assert!(line.contains("no CID exists yet"), "{line}");
    }
}
