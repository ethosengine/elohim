//! Where the flow plane lives: one store per repository on a device (placement design
//! `genesis/docs/superpowers/specs/2026-11-23-placement-read-and-notes-store-design.md` §2.3).
//!
//! A linked worktree reads and writes the flow log, the actor log and the feedback store of its
//! repository's main checkout, so a note written in a worktree is read from the main checkout and
//! survives the worktree's removal. `--root` still names the checkout for tree reads; only these
//! stores resolve through [`store_root`]. Everything else under `.eprfs/status/` (`gap-items/`,
//! `memory/`, `balance/`, `participants/`, `labels.json`, `index/`, `affiliations.jsonl`,
//! `memory-writes.jsonl`, the memory import log) stays with its checkout.
//!
//! The main checkout comes from the one resolver, [`crate::git::main_checkout`], and an
//! unresolvable link refuses: the plane never falls back to a worktree's own store, because a
//! record written there is stranded when the worktree goes.
//!
//! Every flow-plane path is formed here. [`super::ledger_view`] opens the flow store through
//! [`store_root`]; a structural test there refuses a raw flows, actors or feedback path form in
//! any other non-test source of this crate.

use std::path::{Path, PathBuf};

/// The flow log, relative to the store root.
pub const FLOWS_REL: &str = ".eprfs/status/flows.jsonl";
/// The actor log, relative to the store root.
pub const ACTORS_REL: &str = ".eprfs/status/actors.jsonl";
/// The feedback store's directory, relative to the store root.
pub const FEEDBACK_DIR_REL: &str = ".eprfs/status/feedback";
/// The directory every plane store sits in, relative to the store root.
pub const STATUS_REL: &str = ".eprfs/status";

/// The checkout whose `.eprfs/status/` holds the flow plane for the checkout at `root`: `root`
/// itself, or for a linked worktree its main checkout.
///
/// # Errors
///
/// When `root` is a linked worktree whose main checkout cannot be established; the message names
/// the path. The caller refuses; it never reads or writes the worktree's own store instead.
pub fn store_root(root: &Path) -> std::io::Result<PathBuf> {
    crate::git::main_checkout(root).map_err(std::io::Error::other)
}

/// The flow log the checkout at `root` reads and writes.
///
/// # Errors
///
/// As [`store_root`].
pub fn flows_path(root: &Path) -> std::io::Result<PathBuf> {
    Ok(store_root(root)?.join(FLOWS_REL))
}

/// The actor log the checkout at `root` reads and writes.
///
/// # Errors
///
/// As [`store_root`].
pub fn actors_path(root: &Path) -> std::io::Result<PathBuf> {
    Ok(store_root(root)?.join(ACTORS_REL))
}

/// The root a feedback store is opened at (`FeedbackStore::new(feedback_root(root)?, …)`): the
/// flow store's own root, since the flow store's open reads the feedback state beside it.
///
/// # Errors
///
/// As [`store_root`].
pub fn feedback_root(root: &Path) -> std::io::Result<PathBuf> {
    store_root(root)
}

/// The feedback store's directory for the checkout at `root`.
///
/// # Errors
///
/// As [`store_root`].
pub fn feedback_dir(root: &Path) -> std::io::Result<PathBuf> {
    Ok(store_root(root)?.join(FEEDBACK_DIR_REL))
}

/// Whether the flow log exists for the checkout at `root`, without creating one: the guard a
/// read takes before it opens the store through [`super::ledger_view`]. Only a log that is not
/// there reads as absent. An unresolvable link, or anything else at the log's path (a directory,
/// a dangling link, an entry that cannot be read), reads as present, so the open that follows
/// refuses; it never reads as an empty store.
pub fn flows_present(root: &Path) -> bool {
    flows_path(root).map_or(true, |path| entry_present(&path))
}

/// Whether the actor log exists for the checkout at `root`, without creating one: the guard a
/// read takes before [`open_actors`]. Read as [`flows_present`] reads the flow log.
pub fn actors_present(root: &Path) -> bool {
    actors_path(root).map_or(true, |path| entry_present(&path))
}

/// Anything at `path` but a plain absence.
fn entry_present(path: &Path) -> bool {
    !matches!(std::fs::symlink_metadata(path), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
}

/// Open the actor store the checkout at `root` uses, creating the log as the store's own open
/// does.
///
/// # Errors
///
/// When the main checkout cannot be established, or the store cannot be opened; an open refused
/// for permission in a linked worktree names the sandbox cure ([`unwritable`]).
pub fn open_actors(root: &Path) -> elohim_epr_rea::Result<elohim_epr_rea::SidecarActorStore> {
    let store = store_root(root)?;
    elohim_epr_rea::SidecarActorStore::open(&store).map_err(|error| unwritable(root, &store, error))
}

/// Open the feedback store the checkout at `root` uses: the flow store's own root.
///
/// # Errors
///
/// When the main checkout cannot be established, or the policy is invalid.
pub fn open_feedback(
    root: &Path,
    policy: elohim_epr_rea::feedback::Policy,
) -> elohim_epr_rea::Result<elohim_epr_rea::feedback_store::FeedbackStore> {
    elohim_epr_rea::feedback_store::FeedbackStore::new(&feedback_root(root)?, policy)
}

/// An open of the device store refused for permission from a linked worktree is a sandbox that
/// admits the worktree but not the main checkout's status directory. Name the cure; never fall
/// back to the worktree's own store (placement design §2.3, "Shift sandbox").
pub fn unwritable(
    root: &Path,
    store: &Path,
    error: elohim_epr_rea::FabricError,
) -> elohim_epr_rea::FabricError {
    let elohim_epr_rea::FabricError::Io(io) = &error else {
        return error;
    };
    let denied = matches!(
        io.kind(),
        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem
    );
    if !denied || same_place(root, store) {
        return error;
    }
    let status = store.join(STATUS_REL);
    elohim_epr_rea::FabricError::Io(std::io::Error::new(
        io.kind(),
        format!(
            "the device flow store under {} is not writable from the linked worktree {} ({io}); \
             a sandboxed step must admit it as a writable root, e.g. codex exec -c \
             'sandbox_workspace_write.writable_roots=[\"{}\"]'; records are never written to the \
             worktree's own store",
            status.display(),
            root.display(),
            status.display()
        ),
    ))
}

/// A checkout's OWN flow-plane stores, wherever the plane resolves it: for a linked worktree,
/// the logs it stranded before one store served every checkout. Only the fold and the
/// [`notice_stranded`] stat read these.
pub struct OwnStore {
    pub flows: PathBuf,
    pub actors: PathBuf,
    /// The feedback store: its directory, and the legacy single log and lock beside it.
    pub feedback_dir: PathBuf,
    pub feedback_log: PathBuf,
    pub feedback_lock: PathBuf,
}

/// The legacy single feedback log, relative to a checkout.
pub const FEEDBACK_LOG_REL: &str = ".eprfs/status/feedback.jsonl";
/// The feedback store's lock, relative to a checkout.
pub const FEEDBACK_LOCK_REL: &str = ".eprfs/status/feedback.lock";

/// The stores under `checkout`'s own `.eprfs/status/`.
pub fn own_store(checkout: &Path) -> OwnStore {
    OwnStore {
        flows: checkout.join(FLOWS_REL),
        actors: checkout.join(ACTORS_REL),
        feedback_dir: checkout.join(FEEDBACK_DIR_REL),
        feedback_log: checkout.join(FEEDBACK_LOG_REL),
        feedback_lock: checkout.join(FEEDBACK_LOCK_REL),
    }
}

/// Where `epr flow store fold --apply` records what it folded, one marker per worktree, in the
/// device store's status directory.
const FOLD_MARKERS_REL: &str = ".eprfs/status/store-fold";

/// What the fold saw of one worktree's own flow log when it folded it: the byte length and the
/// last line's CID. A cache, never a record: deleting a marker only brings the REVALIDATE notice
/// back until the next `epr flow store fold --apply`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FoldMarker {
    pub worktree: String,
    pub length: u64,
    pub last_cid: Option<String>,
}

/// The marker file for the worktree at `checkout` under the device store `store`, named by a
/// digest of the worktree's canonical path.
fn fold_marker_path(store: &Path, checkout: &Path) -> PathBuf {
    use sha2::{Digest, Sha256};
    let canonical = checkout
        .canonicalize()
        .unwrap_or_else(|_| checkout.to_path_buf());
    let digest = Sha256::digest(canonical.to_string_lossy().as_bytes());
    let name: String = digest[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    store.join(FOLD_MARKERS_REL).join(format!("{name}.json"))
}

/// Record that the worktree at `checkout` was folded into the device store `store`.
///
/// # Errors
///
/// When the marker cannot be written.
pub fn write_fold_marker(
    store: &Path,
    checkout: &Path,
    marker: &FoldMarker,
) -> std::io::Result<()> {
    let path = fold_marker_path(store, checkout);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string(marker).map_err(std::io::Error::other)?;
    std::fs::write(path, format!("{text}\n"))
}

/// The marker the fold left for the worktree at `checkout`, if any.
pub fn fold_marker(store: &Path, checkout: &Path) -> Option<FoldMarker> {
    let text = std::fs::read_to_string(fold_marker_path(store, checkout)).ok()?;
    serde_json::from_str(&text).ok()
}

static NOTICED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Once per invocation, on stderr: a linked worktree with a non-empty flow log of its own that
/// `epr flow store fold --apply` has not folded at its current length. It may hold records the
/// device store lacks; the exact count is the dry fold's to say. Write verbs and the two reads
/// that show notes (`flow context`, `flow concerns`) call this; it never refuses (the write still
/// goes to the device store). The automatic fold on write that the design names is deferred.
///
/// Cost: the resolver's reads, one stat of the worktree's own log and one read of a small marker;
/// when the marker's length matches, a read of the log's tail for its last line's CID. A main
/// checkout, a submodule or a plain directory stops after the resolver.
pub fn notice_stranded(root: &Path) {
    if NOTICED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    if let Some(notice) = stranded_notice(root) {
        eprintln!("{notice}");
    }
}

/// The REVALIDATE line for the checkout at `root`, or `None` when it has no unfolded log of its
/// own. A marker silences it only while the log keeps both the folded length and the folded last
/// line: a log rewritten to the same length with other records is unfolded.
fn stranded_notice(root: &Path) -> Option<String> {
    let store = crate::git::main_checkout(root).ok()?;
    if same_place(root, &store) {
        return None;
    }
    let own = own_store(root).flows;
    let length = std::fs::metadata(&own).ok()?.len();
    if length == 0 {
        return None;
    }
    let folded = fold_marker(&store, root).is_some_and(|marker| {
        marker.length == length && marker.last_cid == last_line_cid(&own, length)
    });
    (!folded).then(|| {
        format!(
            "REVALIDATE: this worktree has its own flow log ({length} bytes) that may hold \
             records the device store lacks; see: epr flow store fold"
        )
    })
}

/// The `cid` of the last terminated line of the log at `path`, `length` bytes long, read from its
/// tail: the read grows from 4 KiB until it holds the line's start, never past the whole file.
/// An unterminated last line is an append in progress and is skipped, as the fold skips it.
pub(super) fn last_line_cid(path: &Path, length: u64) -> Option<String> {
    use std::io::{Read as _, Seek as _, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let mut window: u64 = 4096;
    loop {
        let start = length.saturating_sub(window);
        file.seek(SeekFrom::Start(start)).ok()?;
        let mut tail = Vec::new();
        file.by_ref()
            .take(length - start)
            .read_to_end(&mut tail)
            .ok()?;
        let line = tail
            .iter()
            .rposition(|byte| *byte == b'\n')
            .and_then(|end| {
                let terminated = &tail[..end];
                match terminated.iter().rposition(|byte| *byte == b'\n') {
                    Some(at) => Some(&terminated[at + 1..]),
                    None => (start == 0).then_some(terminated),
                }
            });
        match line {
            Some(line) => return line_cid(line),
            None if start == 0 => return None,
            None => window = window.saturating_mul(2),
        }
    }
}

/// A log line's leading `cid` field, read without decoding the line.
pub(super) fn line_cid(line: &[u8]) -> Option<String> {
    let rest = line.strip_prefix(b"{\"cid\":\"")?;
    let end = rest.iter().position(|byte| *byte == b'"')?;
    String::from_utf8(rest[..end].to_vec()).ok()
}

/// The fold is the cure, so it never prints the notice.
pub fn quiet_stranded_notice() {
    NOTICED.store(true, std::sync::atomic::Ordering::Relaxed);
}

fn same_place(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linked(dir: &Path) -> (PathBuf, PathBuf) {
        let main = dir.join("main");
        let private = main.join(".git/worktrees/wt");
        std::fs::create_dir_all(&private).unwrap();
        std::fs::write(private.join("commondir"), "../..\n").unwrap();
        let worktree = dir.join("wt");
        std::fs::create_dir_all(&worktree).unwrap();
        std::fs::write(
            worktree.join(".git"),
            format!("gitdir: {}\n", private.display()),
        )
        .unwrap();
        (main.canonicalize().unwrap(), worktree)
    }

    #[test]
    fn a_linked_worktree_resolves_every_plane_store_to_its_main_checkout() {
        let dir = tempfile::tempdir().unwrap();
        let (main, worktree) = linked(dir.path());
        assert_eq!(store_root(&worktree).unwrap(), main);
        assert_eq!(flows_path(&worktree).unwrap(), main.join(FLOWS_REL));
        assert_eq!(actors_path(&worktree).unwrap(), main.join(ACTORS_REL));
        assert_eq!(feedback_root(&worktree).unwrap(), main);
        assert_eq!(
            feedback_dir(&worktree).unwrap(),
            main.join(FEEDBACK_DIR_REL)
        );
        assert_eq!(store_root(&main).unwrap(), main);
    }

    #[test]
    fn an_unresolvable_link_refuses_and_never_names_the_worktree_store() {
        let dir = tempfile::tempdir().unwrap();
        let (_, worktree) = linked(dir.path());
        std::fs::write(worktree.join(".git"), "gitdir: /nonexistent/wt\n").unwrap();
        let error = store_root(&worktree).unwrap_err().to_string();
        assert!(
            error.contains("cannot establish the main checkout"),
            "{error}"
        );
        // Present, so the open that follows refuses rather than reading an empty store.
        assert!(flows_present(&worktree));
        assert!(actors_present(&worktree));
        assert!(open_actors(&worktree).is_err());
        assert!(
            !worktree.join(ACTORS_REL).exists(),
            "no worktree store is created"
        );
    }

    #[test]
    fn a_fold_marker_at_the_current_length_silences_the_notice() {
        let dir = tempfile::tempdir().unwrap();
        let (main, worktree) = linked(dir.path());
        let own = own_store(&worktree).flows;
        std::fs::create_dir_all(own.parent().unwrap()).unwrap();
        std::fs::write(&own, "{\"cid\":\"x\"}\n").unwrap();
        assert_eq!(fold_marker(&main, &worktree), None);
        let marker = FoldMarker {
            worktree: worktree.display().to_string(),
            length: std::fs::metadata(&own).unwrap().len(),
            last_cid: Some("x".into()),
        };
        write_fold_marker(&main, &worktree, &marker).unwrap();
        assert_eq!(fold_marker(&main, &worktree), Some(marker));
        // The marker lives in the device store, never in the worktree.
        assert!(main.join(FOLD_MARKERS_REL).is_dir());
        assert!(!worktree.join(FOLD_MARKERS_REL).exists());
        assert_eq!(stranded_notice(&worktree), None, "folded at this length");
    }

    /// Review 2, finding 6: the marker holds the length and the last line's CID, and a log
    /// rewritten to the same length with another last record is unfolded.
    #[test]
    fn a_same_length_log_with_another_last_record_keeps_the_notice() {
        let dir = tempfile::tempdir().unwrap();
        let (main, worktree) = linked(dir.path());
        let own = own_store(&worktree).flows;
        std::fs::create_dir_all(own.parent().unwrap()).unwrap();
        // A long first line, so the last line's start lies beyond the first 4 KiB tail read.
        let first = format!("{{\"cid\":\"a\",\"pad\":\"{}\"}}\n", "p".repeat(9000));
        std::fs::write(&own, format!("{first}{{\"cid\":\"b\"}}\n")).unwrap();
        let length = std::fs::metadata(&own).unwrap().len();
        assert_eq!(last_line_cid(&own, length).as_deref(), Some("b"));
        let marker = FoldMarker {
            worktree: worktree.display().to_string(),
            length,
            last_cid: Some("b".into()),
        };
        write_fold_marker(&main, &worktree, &marker).unwrap();
        assert_eq!(stranded_notice(&worktree), None);
        // Same length, another last record.
        std::fs::write(&own, format!("{first}{{\"cid\":\"c\"}}\n")).unwrap();
        assert_eq!(std::fs::metadata(&own).unwrap().len(), length);
        let notice = stranded_notice(&worktree).expect("unfolded");
        assert!(notice.starts_with("REVALIDATE:"), "{notice}");
        // One line longer than any tail window, unterminated: read whole, and skipped.
        std::fs::write(&own, format!("{{\"cid\":\"d\"}}\n{}", "q".repeat(20000))).unwrap();
        let length = std::fs::metadata(&own).unwrap().len();
        assert_eq!(last_line_cid(&own, length).as_deref(), Some("d"));
    }

    #[test]
    fn a_denied_open_from_a_worktree_names_the_writable_root_cure() {
        let dir = tempfile::tempdir().unwrap();
        let (main, worktree) = linked(dir.path());
        let denied = elohim_epr_rea::FabricError::Io(std::io::Error::from(
            std::io::ErrorKind::PermissionDenied,
        ));
        let message = unwritable(&worktree, &main, denied).to_string();
        assert!(
            message.contains("sandbox_workspace_write.writable_roots"),
            "{message}"
        );
        assert!(
            message.contains(&main.join(STATUS_REL).display().to_string()),
            "{message}"
        );
        // In the main checkout itself the error is the store's own.
        let denied = elohim_epr_rea::FabricError::Io(std::io::Error::from(
            std::io::ErrorKind::PermissionDenied,
        ));
        let message = unwritable(&main, &main, denied).to_string();
        assert!(!message.contains("writable_roots"), "{message}");
    }
}
