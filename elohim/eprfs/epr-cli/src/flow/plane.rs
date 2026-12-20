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
