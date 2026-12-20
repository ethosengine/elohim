//! One flow store per repository on a device (placement design
//! `genesis/docs/superpowers/specs/2026-11-23-placement-read-and-notes-store-design.md` §2.3;
//! station `agents-arrive-briefed/One-note-store`).
//!
//! A note written in a linked worktree is read from the main checkout and survives the worktree's
//! removal: the worktree's flow, actor and feedback stores resolve to its main checkout's
//! `.eprfs/status/`. A worktree whose link cannot be resolved refuses and writes nothing anywhere.
//! Every fixture here is a temporary repository built with real `git worktree add` and
//! `git worktree remove`.

use std::path::{Path, PathBuf};

use elohim_epr_cli::flow::note::{self, NoteActor};
use elohim_epr_rea::{ActorStore, FlowStore, SidecarActorStore, SidecarFlowStore};
use tempfile::TempDir;

const FIXTURE_DATE: &str = "2026-12-19T00:00:00+00:00";
const SESSION: &str = "session-one-note-store";
const CLAIMED: &str = "agent:rust-architect@opus-5";

fn git(root: &Path, args: &[&str]) {
    let out = elohim_epr_cli::process::build_command("git", args, root, &[])
        .env("GIT_AUTHOR_NAME", "Fixture Author")
        .env("GIT_COMMITTER_NAME", "Fixture Author")
        .env("GIT_AUTHOR_EMAIL", "fixture@example.test")
        .env("GIT_COMMITTER_EMAIL", "fixture@example.test")
        .env("GIT_AUTHOR_DATE", FIXTURE_DATE)
        .env("GIT_COMMITTER_DATE", FIXTURE_DATE)
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A committed repository at `path`, declaring the fixture's repository agent.
fn seed(path: &Path) {
    std::fs::create_dir_all(path.join(".epr-meta/elohim/packages/agents")).unwrap();
    std::fs::write(
        path.join(".epr-meta/repository.yaml"),
        "version: 1\nagent: repo:ethosengine/elohim\n",
    )
    .unwrap();
    std::fs::write(
        path.join(".epr-meta/elohim/packages/agents/rust-architect.json"),
        "{\n  \"kind\": \"AgentPackage\",\n  \"metadata\": { \"id\": \"rust-architect\" }\n}\n",
    )
    .unwrap();
    std::fs::create_dir_all(path.join("docs")).unwrap();
    std::fs::write(path.join("docs/a.md"), "# A\nbody\n").unwrap();
    git(path, &["init", "-q"]);
    git(path, &["add", "-A"]);
    git(path, &["commit", "-qm", "fixture"]);
}

/// A committed main checkout and a linked worktree of it, side by side in one temp directory.
fn main_and_worktree() -> (TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().expect("tempdir");
    let main = dir.path().join("main");
    seed(&main);
    let worktree = dir.path().join("wt");
    git(
        &main,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            worktree.to_str().unwrap(),
        ],
    );
    let main = main.canonicalize().unwrap();
    (dir, main, worktree)
}

fn write_note(root: &Path, reason: &str) -> note::NoteOutcome {
    note::note_with_options_closing(
        root,
        "docs/a.md",
        "correction",
        reason,
        None,
        None,
        None,
        &NoteActor::default(),
        &Default::default(),
    )
    .unwrap_or_else(|error| panic!("note in {}: {error}", root.display()))
}

fn recorded(root: &Path) -> Vec<String> {
    SidecarFlowStore::open(root)
        .unwrap()
        .records()
        .unwrap()
        .into_iter()
        .map(|(cid, _)| cid.to_string())
        .collect()
}

#[test]
fn a_note_written_in_a_worktree_is_read_from_main_and_survives_its_removal() {
    let (_dir, main, worktree) = main_and_worktree();
    let outcome = write_note(&worktree, "STALE: written from the worktree");
    assert!(outcome.appended, "the note was appended");
    assert!(
        !worktree.join(".eprfs/status/flows.jsonl").exists(),
        "the worktree holds no flow log of its own"
    );
    assert!(
        recorded(&main).contains(&outcome.record_cid),
        "the main checkout's store holds the worktree's note"
    );

    git(&main, &["worktree", "remove", worktree.to_str().unwrap()]);
    assert!(!worktree.exists(), "the worktree is gone");
    assert!(
        recorded(&main).contains(&outcome.record_cid),
        "the note survives the worktree's removal"
    );
    // Written again from main, the same note is the same record: one store, one ledger.
    let again = write_note(&main, "STALE: written from the worktree");
    assert_eq!(again.record_cid, outcome.record_cid);
}

#[test]
fn an_actor_claim_made_in_a_worktree_is_the_main_checkouts() {
    let (_dir, main, worktree) = main_and_worktree();
    elohim_epr_cli::actor::claim(&worktree, CLAIMED, SESSION).expect("claim registers");
    assert!(
        !worktree.join(".eprfs/status/actors.jsonl").exists(),
        "the worktree holds no actor log of its own"
    );
    git(&main, &["worktree", "remove", worktree.to_str().unwrap()]);
    let claims = SidecarActorStore::open(&main).unwrap().claims().unwrap();
    assert!(
        claims
            .iter()
            .any(|(_, claim)| claim.session == SESSION && claim.claimed.0 == CLAIMED),
        "the claim is in the main checkout's actor log: {claims:?}"
    );
}

#[test]
fn an_unresolvable_worktree_link_refuses_and_writes_nowhere() {
    let (_dir, main, worktree) = main_and_worktree();
    std::fs::write(worktree.join(".git"), "gitdir: /nonexistent/worktrees/wt\n").unwrap();
    let error = note::note_with_options_closing(
        &worktree,
        "docs/a.md",
        "correction",
        "refused",
        None,
        None,
        None,
        &NoteActor::default(),
        &Default::default(),
    )
    .expect_err("an unresolvable link refuses");
    assert!(
        error
            .to_string()
            .contains("cannot establish the main checkout"),
        "{error}"
    );
    assert!(!worktree.join(".eprfs/status/flows.jsonl").exists());
    assert!(!main.join(".eprfs/status/flows.jsonl").exists());
}
