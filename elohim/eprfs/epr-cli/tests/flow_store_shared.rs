//! One flow store per repository on a device (placement design
//! `genesis/docs/superpowers/specs/2026-11-23-placement-read-and-notes-store-design.md` §2.3;
//! station `agents-arrive-briefed/One-note-store`).
//!
//! A note written in a linked worktree is read from the main checkout and survives the worktree's
//! removal: the worktree's flow, actor and feedback stores resolve to its main checkout's
//! `.eprfs/status/`; a submodule's worktree resolves to the submodule's checkout. A worktree whose
//! link cannot be resolved refuses and writes nothing anywhere.
//! Every fixture here is a temporary repository built with real `git worktree add` and
//! `git worktree remove`.

use std::path::{Path, PathBuf};

use elohim_epr_cli::flow::note::{self, NoteActor};
use elohim_epr_cli::flow::store_fold;
use elohim_epr_rea::{
    ActorStore, AgentRef, FlowEvent, FlowRecord, FlowStore, Magnitude, ReaVerb, SidecarActorStore,
    SidecarFlowStore,
};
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

/// A linked worktree of a submodule belongs to the submodule's checkout, not to the repository
/// that holds the submodule: its notes are the submodule's own.
#[test]
fn a_note_written_in_a_submodules_worktree_is_read_from_the_submodules_checkout() {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = dir.path().join("source");
    seed(&source);
    let holder = dir.path().join("holder");
    seed(&holder);
    git(
        &holder,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            source.to_str().unwrap(),
            "parts/sub",
        ],
    );
    let sub = holder.join("parts/sub").canonicalize().unwrap();
    assert!(sub.join(".git").is_file(), "the submodule is absorbed");
    let worktree = dir.path().join("sub-wt");
    git(
        &sub,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            worktree.to_str().unwrap(),
        ],
    );

    let outcome = write_note(&worktree, "STALE: written from the submodule's worktree");
    assert!(outcome.appended, "the note was appended");
    assert!(
        recorded(&sub).contains(&outcome.record_cid),
        "the submodule's checkout holds its worktree's note"
    );
    for other in [&worktree, &holder] {
        assert!(
            !other.join(".eprfs/status/flows.jsonl").exists(),
            "{} holds no record of it",
            other.display()
        );
    }

    // A log an older epr left in such a worktree is found by the fold, from the submodule's list.
    std::fs::create_dir_all(sub.join("genesis/agentic")).unwrap();
    std::fs::write(
        sub.join("genesis/agentic/pool-policy.json"),
        r#"{"berth":{"channel":{"crosses":{}}}}"#,
    )
    .unwrap();
    let old = dir.path().join("old");
    seed(&old);
    write_note(&old, "STALE: stranded in a submodule's worktree");
    strand(&old, &worktree);
    let report = store_fold::fold(&sub, false, false).unwrap();
    assert_eq!(report.worktrees_unreadable, None);
    assert_eq!(report.records, 1, "{report:?}");

    git(
        &sub,
        &["worktree", "remove", "--force", worktree.to_str().unwrap()],
    );
    assert!(
        recorded(&sub).contains(&outcome.record_cid),
        "the note survives the worktree's removal"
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

// ── The fold: records stranded before one store served every checkout ─────────────────────────

/// What an older epr left in a worktree's own `.eprfs/status/`: logs written in a plain checkout
/// of the same repository, copied in byte for byte.
fn strand(from: &Path, worktree: &Path) {
    let status = worktree.join(".eprfs/status");
    std::fs::create_dir_all(&status).unwrap();
    for log in ["flows.jsonl", "actors.jsonl"] {
        let source = from.join(".eprfs/status").join(log);
        if source.exists() {
            std::fs::copy(&source, status.join(log)).unwrap();
        }
    }
}

fn event(slots: &[&str], text: &str) -> FlowRecord {
    FlowRecord::Event(FlowEvent {
        action: ReaVerb::Cite,
        provider: AgentRef("agent:fixture@test".into()),
        receiver: AgentRef("repo:ethosengine/elohim".into()),
        resource: elohim_epr_cli::flow::body_cid(text),
        quantity: Magnitude::Count {
            value: 1.0,
            unit: "note".into(),
        },
        process: None,
        in_scope_of: elohim_epr_cli::flow::body_cid("scope"),
        fulfills: vec![],
        satisfies: vec![],
        occurred_at: "2026-12-19T00:00:00Z".into(),
        classified_as: slots.iter().map(|slot| slot.to_string()).collect(),
    })
}

#[test]
fn fold_carries_the_claims_its_notes_pin() {
    let (dir, main, worktree) = main_and_worktree();
    std::fs::create_dir_all(main.join("genesis/agentic")).unwrap();
    std::fs::write(
        main.join("genesis/agentic/pool-policy.json"),
        r#"{"berth":{"channel":{"crosses":{"dev-landing@1":["intent"]}}}}"#,
    )
    .unwrap();
    // An older epr wrote these in the worktree's own store: a claim, a note attributed through
    // it, and a record of a kind that crosses rather than folds.
    let old = dir.path().join("old");
    seed(&old);
    elohim_epr_cli::actor::claim(&old, CLAIMED, SESSION).expect("claim registers");
    let pinned = note::note_with_options_closing(
        &old,
        "docs/a.md",
        "correction",
        "STALE: stranded in a worktree",
        None,
        None,
        None,
        &NoteActor {
            as_ref: None,
            session: Some(SESSION.into()),
        },
        &Default::default(),
    )
    .expect("an attributed note");
    let claim = pinned.actor_claim.clone().expect("the note pins its claim");
    SidecarFlowStore::open(&old)
        .unwrap()
        .append(event(
            &["run:dev-landing", "measure:dev-landing@1"],
            "crossing",
        ))
        .unwrap();
    strand(&old, &worktree);
    let stranded_bytes = std::fs::read(worktree.join(".eprfs/status/flows.jsonl")).unwrap();

    // Dry by default: counted, nothing written anywhere.
    let dry = store_fold::fold(&worktree, false, false).unwrap();
    assert_eq!((dry.records, dry.claims), (1, 1), "{dry:?}");
    assert_eq!(dry.crossing.get("dev-landing@1"), Some(&1));
    assert_eq!(
        elohim_epr_cli::flow::plane::fold_marker(&main, &worktree),
        None,
        "a dry run leaves no fold marker"
    );
    assert!(
        !main.join(".eprfs/status/flows.jsonl").exists(),
        "a dry run writes nothing"
    );
    assert!(
        !main.join(".eprfs/status/actors.jsonl").exists(),
        "a dry run writes nothing"
    );

    let applied = store_fold::fold(&worktree, true, false).unwrap();
    assert!(applied.applied);
    assert!(recorded(&main).contains(&pinned.record_cid));
    let claims: Vec<String> = SidecarActorStore::open(&main)
        .unwrap()
        .records()
        .unwrap()
        .into_iter()
        .map(|(cid, _)| cid.to_string())
        .collect();
    assert!(
        claims.contains(&claim),
        "the pinned claim folded first: {claims:?}"
    );
    assert_eq!(
        std::fs::read(worktree.join(".eprfs/status/flows.jsonl")).unwrap(),
        stranded_bytes,
        "no worktree file is changed"
    );
    let marker = elohim_epr_cli::flow::plane::fold_marker(&main, &worktree)
        .expect("an apply leaves a fold marker in the device store");
    assert_eq!(
        marker.length,
        stranded_bytes.len() as u64,
        "the marker holds the folded log's length, so the notice stays silent"
    );
    assert!(marker.last_cid.is_some());
    // Folded once: a second fold finds nothing missing.
    let again = store_fold::fold(&main, true, false).unwrap();
    assert_eq!((again.records, again.claims), (0, 0), "{again:?}");
}

#[test]
fn an_inversion_refuses_apply_unless_accepted() {
    let (dir, main, worktree) = main_and_worktree();
    let old = dir.path().join("old");
    seed(&old);
    let correction = write_note(&old, "STALE: closed from the device store");
    strand(&old, &worktree);
    // The device store already holds a note closing that correction.
    SidecarFlowStore::open(&main)
        .unwrap()
        .append(event(
            &[
                "run:note",
                format!("closes:{}", correction.record_cid).as_str(),
            ],
            "closure",
        ))
        .unwrap();
    let dry = store_fold::fold(&main, false, false).unwrap();
    assert_eq!(dry.inversions, 1, "{dry:?}");
    let refused = store_fold::fold(&main, true, false).expect_err("an inversion refuses");
    assert!(
        refused.to_string().contains("--accept-inversions"),
        "{refused}"
    );
    assert!(!recorded(&main).contains(&correction.record_cid));
    store_fold::fold(&main, true, true).expect("accepted");
    assert!(recorded(&main).contains(&correction.record_cid));
}

#[test]
fn a_read_in_a_worktree_with_a_stranded_log_says_revalidate() {
    let (dir, main, worktree) = main_and_worktree();
    let old = dir.path().join("old");
    seed(&old);
    write_note(&old, "STALE: stranded");
    strand(&old, &worktree);
    let config = tempfile::tempdir().unwrap();
    let concerns = |root: &std::path::Path| {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_epr"))
            .args(["flow", "concerns", "--corrections", "--root"])
            .arg(root)
            .current_dir(root)
            .env_remove("BERTH_BIN")
            .env_remove("EPR_BIN")
            .env_remove("ELOHIM_DEVICE_KEY_FILE")
            .env("XDG_CONFIG_HOME", config.path().join("xdg-config"))
            .env("HOME", config.path().join("home"))
            .env("XDG_CACHE_HOME", config.path().join("xdg-cache"))
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stderr).to_string()
    };
    let bytes = std::fs::metadata(worktree.join(".eprfs/status/flows.jsonl"))
        .unwrap()
        .len();
    let stderr = concerns(&worktree);
    let line = format!(
        "REVALIDATE: this worktree has its own flow log ({bytes} bytes) that may hold records \
         the device store lacks; see: epr flow store fold"
    );
    assert_eq!(
        stderr.matches(&line).count(),
        1,
        "once per invocation: {stderr}"
    );
    // The main checkout never pays for, or prints, the notice.
    assert!(!concerns(&main).contains("REVALIDATE"));
    // Folded at this length: silent. Deleting the marker (a cache) brings the notice back.
    store_fold::fold(&worktree, true, false).unwrap();
    assert!(!concerns(&worktree).contains("REVALIDATE"));
    std::fs::remove_dir_all(main.join(".eprfs/status/store-fold")).unwrap();
    assert_eq!(concerns(&worktree).matches(&line).count(), 1);
}
