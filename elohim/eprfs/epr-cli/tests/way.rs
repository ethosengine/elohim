//! `epr way`, through the binary, over a throwaway repository with invented records: the scenarios
//! of `genesis/a2o/features/devflow/way-reads-the-whole.feature` (`@concern:way-reads-true`), one
//! test for each. They prove how a reading behaves, not that any product is good.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use elohim_epr_cli::flow::memory::{self, offer};
use elohim_epr_cli::flow::note;
use elohim_epr_cli::{actor, device_key};
use elohim_epr_rea::{
    AgentRef, FlowEvent, FlowRecord, FlowStore, Magnitude, ReaVerb, SidecarFlowStore,
};
use eprfs_agent::memory::{Affiliation, AffiliationStanding, FileRef, MemberKind, MembershipRole};
use eprfs_core::BlobCid;
use serde_json::Value;
use tempfile::TempDir;

const COLLECTIVE: &str = ".epr-meta/collective.json";
const APP: &str = "apps/recipes";
const OFFER: &str = "apps/recipes/.epr-meta/offers/school.offer.md";
const AUTHOR: &str = "agent:implementer@claude-opus-5-6";

const COMMON: &str = r#"---
wayVersion: 1
id: common-life
speaksFrom: ["our street"]
questions:
  - { id: for,    ask: "What is it for?",                         from: [purpose] }
  - { id: means,  ask: "What does it need, and give?",            from: [offers] }
  - { id: keeps,  ask: "What does it promise to keep doing?",     from: [habits] }
  - { id: shown,  ask: "How do we know?",                         from: [checks, gate] }
  - { id: hurts,  ask: "Who hears when it hurts?",                from: [bounds, corrections] }
  - { id: leaves, ask: "How do you leave, and what do you keep?", from: [offer-terms, revocation] }
---
Why we ask.
"#;

const SECOND: &str = r#"---
wayVersion: 1
id: harbour
speaksFrom: ["the harbour"]
questions:
  - { id: part,     ask: "Who may take part?",        from: [collective, habits] }
  - { id: disputes, ask: "How are disputes settled?", from: [corrections] }
---
Why we ask.
"#;

struct Fixture {
    dir: TempDir,
    home: TempDir,
}

fn write(root: &Path, path: &str, text: &str) {
    let file = root.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

fn habit(id: &str, status: &str, checks: &str) -> String {
    format!(
        "---\nepr-habit-version: 1\nid: {id}\nstatus: {status}\nactive: false\ninvariant: >-\n  The {id} promise is \
         kept. More about it.\nchecks: {checks}\nretire-when: never needed\n---\n\nDELTA \
         2026-01-02: born.\n"
    )
}

impl Fixture {
    fn new() -> Self {
        let fixture = Self {
            dir: tempfile::tempdir().unwrap(),
            home: tempfile::tempdir().unwrap(),
        };
        let root = fixture.root();
        write(
            root,
            ".epr-meta/repository.yaml",
            "version: 1\nagent: repo:street/table\n",
        );
        write(
            root,
            COLLECTIVE,
            r#"{"version":1,"id":"collective:street/table","displayName":"Our street","charter":"We eat together. Then we wash up.","participation":"registered-local-session","sourceRules":[{"path":"apps","maxLocality":"repository"}]}"#,
        );
        write(root, ".epr-meta/ways/common-life.way.md", COMMON);
        write(root, ".epr-meta/ways/harbour.way.md", SECOND);
        write(
            root,
            "apps/recipes/.epr-meta/manifest.md",
            "---\nepr-meta-version: 1\npurpose: Keeps the street's recipes. In one place.\n---\n\nBody.\n",
        );
        write(
            root,
            "apps/recipes/.epr-meta/backed-up.habit.md",
            &habit(
                "backed-up",
                "green",
                "[\"just gate recipes (the backup is restored)\"]",
            ),
        );
        write(
            root,
            "apps/recipes/build-manifest.json",
            r#"{"gate":{"projects":{"recipes":{"dir":"apps/recipes"}}}}"#,
        );
        write(
            root,
            "apps/recipes/.epr-meta/plain-words.habit.md",
            &habit("plain-words", "unwired", "[]"),
        );
        fixture.git(&["init", "-q"]);
        fixture.git(&["add", "-A"]);
        fixture.git(&["commit", "-qm", "fixture"]);
        fixture.affiliate("human:alice", None);
        fixture.affiliate("human:bob", Some("human:alice"));
        // An empty ledger is a ledger that was read; a missing one is not.
        write(root, ".eprfs/status/flows.jsonl", "");
        fixture.gate_run("2026-01-03T00:00:00Z", true);
        fixture
    }

    /// The app's gate ran on the files of the last commit, and this is what it said.
    fn gate_run(&self, at: &str, passed: bool) {
        let commit = self.git(&["rev-parse", "HEAD"]);
        self.run_at(commit.trim(), Some(at), at, passed);
    }

    fn run_at(&self, commit: &str, observed: Option<&str>, at: &str, passed: bool) {
        let cid = BlobCid::compute_raw(b"fixture")
            .to_string()
            .parse()
            .unwrap();
        SidecarFlowStore::open(self.root())
            .unwrap()
            .append(FlowRecord::Event(FlowEvent {
                action: ReaVerb::Cite,
                provider: AgentRef("runner".into()),
                receiver: AgentRef("runner".into()),
                resource: cid,
                quantity: Magnitude::Count {
                    value: 1.0,
                    unit: "verdicts".into(),
                },
                process: None,
                in_scope_of: cid,
                fulfills: vec![],
                satisfies: vec![],
                occurred_at: at.into(),
                classified_as: [
                    "reason:verdict".into(),
                    "measure:gate-verdict@1".into(),
                    "env:project=recipes".into(),
                    format!("env:commit={commit}"),
                    format!("env:success={passed}"),
                ]
                .into_iter()
                .chain(observed.map(|at| format!("env:observedAt={at}")))
                .collect(),
            }))
            .unwrap();
    }

    fn root(&self) -> &Path {
        self.dir.path()
    }

    fn git(&self, args: &[&str]) -> String {
        let out = elohim_epr_cli::process::build_command("git", args, self.root(), &[])
            .env("GIT_AUTHOR_NAME", "Fixture")
            .env("GIT_COMMITTER_NAME", "Fixture")
            .env("GIT_AUTHOR_EMAIL", "fixture@example.test")
            .env("GIT_COMMITTER_EMAIL", "fixture@example.test")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }

    fn affiliate(&self, member: &str, sponsor: Option<&str>) {
        let bytes = std::fs::read(self.root().join(COLLECTIVE)).unwrap();
        let record = Affiliation {
            version: 1,
            collective: FileRef {
                path: COLLECTIVE.into(),
                cid: BlobCid::compute_raw(&bytes).to_string(),
            },
            member: member.into(),
            member_kind: MemberKind::Person,
            role: MembershipRole::Steward,
            sponsor: sponsor.map(str::to_string),
            acts_for: None,
            standing: AffiliationStanding::Standing,
            since: "2026-01-01T00:00:00Z".into(),
            withdrawn: None,
        };
        let path = self.root().join(memory::AFFILIATIONS_PATH);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        writeln!(file, "{}", memory::affiliation_line(&record).unwrap()).unwrap();
    }

    fn epr(&self, args: &[&str]) -> Output {
        let home = self.home.path();
        Command::new(env!("CARGO_BIN_EXE_epr"))
            .arg("way")
            .args(args)
            .current_dir(self.root())
            .env("HOME", home)
            .env("XDG_CONFIG_HOME", home.join("config"))
            .env("XDG_DATA_HOME", home.join("data"))
            .env("XDG_CACHE_HOME", home.join("cache"))
            .env("XDG_STATE_HOME", home.join("state"))
            .env(device_key::DEVICE_KEY_ENV, home.join("seed"))
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let out = self.epr(args);
        assert!(
            out.status.success(),
            "epr way {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }

    fn read_with(&self, way: &str) -> Value {
        serde_json::from_str(&self.ok(&["show", APP, "--way", way, "--json"])).unwrap()
    }

    fn read_at(&self, dir: &str) -> Value {
        serde_json::from_str(&self.ok(&["show", dir, "--json"])).unwrap()
    }

    fn read(&self) -> Value {
        self.read_with("common-life")
    }

    /// Every file in the repository and its bytes.
    fn everything(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fn walk(dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, out);
                } else {
                    out.insert(path.clone(), std::fs::read(&path).unwrap());
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(self.root(), &mut out);
        walk(self.home.path(), &mut out);
        out
    }

    /// The offer the app's author made, on record and approved by nobody.
    fn offer(&self) -> String {
        let text = format!(
            "---\nofferVersion: 1\nid: school\ncollective: {COLLECTIVE}\nprovider: \
             collective:street/table\nreceiver: service:school\nauthor: {AUTHOR}\nrecipe:\n  id: \
             share\n  version: 1\noffered:\n  - \"the recipes\"\nterms:\n  optional: true\n  \
             exclusive: false\n  withdrawable: true\n  claims: none\n  settlement: \
             none\ncrossesNetwork: false\ndisclosure:\n  inflows:\n    - presence: \
             presence:school\n      brings: \"a kitchen\"\n  heldCapabilities:\n    - id: \
             kitchen:key\n      what: \"opens the kitchen\"\n  externalities:\n    positive:\n      \
             - \"children eat\"\n    negative:\n      - \"washing up\"\n---\nThe recipes, for the \
             school.\n"
        );
        write(self.root(), OFFER, &text);
        let doc = offer::load_offer(self.root(), OFFER).unwrap();
        SidecarFlowStore::open(self.root())
            .unwrap()
            .append(FlowRecord::Intent(offer::offer_intent(&doc).unwrap()))
            .unwrap();
        let cid = offer::offer_cid(&doc).unwrap();
        offer::offer_standing(self.root(), doc.declaration(), &cid).unwrap();
        cid.to_string()
    }

    fn verdict(&self, who: &str, session: &str, cid: &str) {
        self.note(
            who,
            session,
            cid,
            "verdict",
            "read and agreed",
            Some("approved"),
        );
    }

    fn note(
        &self,
        who: &str,
        session: &str,
        on: &str,
        kind: &str,
        reason: &str,
        verdict: Option<&str>,
    ) {
        actor::claim(self.root(), who, session).unwrap();
        note::note(
            self.root(),
            on,
            kind,
            reason,
            None,
            verdict,
            &note::NoteActor {
                as_ref: None,
                session: Some(session.into()),
            },
        )
        .unwrap();
    }
}

fn answer<'a>(reading: &'a Value, ask: &str) -> &'a Value {
    reading["reading"]["answers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["ask"] == ask)
        .unwrap_or_else(|| panic!("no answer to {ask:?} in {reading:#}"))
}

fn line<'a>(answer: &'a Value, starts: &str) -> &'a Value {
    answer["lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["statement"].as_str().unwrap().starts_with(starts))
        .unwrap_or_else(|| panic!("no line {starts:?} in {answer:#}"))
}

const KEEPS: &str = "What does it promise to keep doing?";
const LEAVES: &str = "How do you leave, and what do you keep?";
const MEANS: &str = "What does it need, and give?";

#[test]
fn a_person_sees_which_promises_are_backed_and_which_are_only_words() {
    let reading = Fixture::new().read();
    let purpose = answer(&reading, "What is it for?");
    assert_eq!(
        purpose["lines"][0]["statement"], "Keeps the street's recipes. …",
        "a cut is marked"
    );
    let keeps = answer(&reading, KEEPS);
    assert_eq!(line(keeps, "backed-up: ")["standing"], "shown");
    assert_eq!(line(keeps, "plain-words: ")["standing"], "said");
    assert_eq!(keeps["state"], "said", "as weak as its weakest promise");
    for a in reading["reading"]["answers"].as_array().unwrap() {
        for l in a["lines"].as_array().unwrap() {
            let record = l["record"].as_str().unwrap();
            assert!(record.parse::<cid::Cid>().is_ok(), "{l:#}");
        }
    }
}

const KNOW: &str = "How do we know?";

const MEASURES: &str = "version: 1
measures:
  - id: jars
    version: 1
    unit: jars
lenses:
  - id: spoilt
    version: 1
    consumes: [jars@1]
    hard: 1
    concern: backed-up
AGENT    status: active
";

/// The word `green` in a promise's own file is its author's word. Only a run this device holds, on
/// the files that are here, shows a check.
#[test]
fn a_status_word_is_not_a_check_that_was_seen_to_run() {
    let fixture = Fixture::new();
    let ways = "apps/recipes/.epr-meta/";
    write(
        fixture.root(),
        &format!("{ways}unseen.habit.md"),
        &habit("unseen", "green", "[\"cargo test unseen\"]"),
    );
    write(
        fixture.root(),
        &format!("{ways}half-seen.habit.md"),
        &habit(
            "half-seen",
            "green",
            "[\"just gate recipes\", \"cargo test unseen\"]",
        ),
    );
    write(
        fixture.root(),
        &format!("{ways}owed.habit.md"),
        &habit("owed", "red", "[\"cargo test owed\"]"),
    );
    fixture.git(&["add", "-A", "apps"]);
    fixture.git(&["commit", "-qm", "more promises"]);
    fixture.gate_run("2026-01-05T00:00:00Z", true);
    let reading = fixture.read();
    let (keeps, know) = (answer(&reading, KEEPS), answer(&reading, KNOW));
    let standing = |a: &Value, id: &str| line(a, &format!("{id}: "))["standing"].clone();
    assert_eq!(standing(know, "backed-up"), "shown");
    for id in ["unseen", "half-seen"] {
        assert_eq!(standing(keeps, id), "said", "{id}");
        assert_eq!(standing(know, id), "said", "{id}");
    }
    assert_eq!(standing(keeps, "owed"), "contrary", "its own file says so");
    assert_eq!(standing(know, "owed"), "said", "nobody saw its check fail");
    assert_eq!(keeps["state"], "contrary");
    assert_eq!(know["state"], "said");
}

#[test]
fn a_run_speaks_for_the_files_it_judged_and_no_others() {
    let fixture = Fixture::new();
    write(
        fixture.root(),
        "apps/recipes/.epr-meta/plain-words.habit.md",
        &habit("plain-words", "unwired", "[] # changed"),
    );
    let reading = fixture.read();
    let run = line(answer(&reading, KNOW), "gate recipes passed").clone();
    assert_eq!(run["standing"], "said");
    assert!(run["statement"]
        .as_str()
        .unwrap()
        .ends_with("1 file of apps/recipes changed since"));
    let backed = line(answer(&reading, KEEPS), "backed-up: ").clone();
    assert_eq!(backed["standing"], "said", "the files moved on");
}

#[test]
fn a_new_file_nobody_has_added_yet_was_not_judged() {
    let fixture = Fixture::new();
    write(fixture.root(), "apps/recipes/soup.txt", "never checked");
    let reading = fixture.read();
    for start in ["gate recipes passed", "backed-up: "] {
        assert_eq!(line(answer(&reading, KNOW), start)["standing"], "said");
    }
}

#[test]
fn a_gate_is_seen_from_the_directory_above_it() {
    let fixture = Fixture::new();
    fixture.gate_run("2026-01-04T00:00:00Z", false);
    let reading = fixture.read_at("apps");
    let know = answer(&reading, KNOW);
    assert_eq!(line(know, "gate recipes failed")["standing"], "contrary");
    // The promise is as broken from up here as it is where it was made.
    for ask in [KEEPS, KNOW] {
        let kept = line(answer(&reading, ask), "backed-up: ");
        assert_eq!(kept["standing"], "contrary", "{ask}");
    }

    // A directory with no gate of its own names the ones that take it as an input.
    write(
        fixture.root(),
        "apps/recipes/build-manifest.json",
        r#"{"gate":{"projects":{"recipes":{"dir":"apps/recipes","inputs":{"sources":["apps/oven/**"]}}}}}"#,
    );
    write(fixture.root(), "apps/oven/a.txt", "");
    let gaps = answer(&fixture.read_at("apps/oven"), KNOW)["gaps"].to_string();
    assert!(gaps.contains("take it as an input: recipes"), "{gaps}");

    write(
        fixture.root(),
        "apps/recipes/build-manifest.json",
        "{ broken",
    );
    let gaps = answer(&fixture.read(), KNOW)["gaps"].clone();
    assert_eq!(gaps[0]["unread"], true, "broken is not absent: {gaps:#}");
}

#[test]
fn a_newer_run_that_said_otherwise_is_told() {
    let fixture = Fixture::new();
    let unknown = "0123456789abcdef0123456789abcdef01234567";
    fixture.run_at(
        unknown,
        Some("2026-01-09T00:00:00Z"),
        "2026-01-09T00:00:00Z",
        false,
    );
    let run = line(answer(&fixture.read(), KNOW), "gate recipes passed").clone();
    let says = run["statement"].as_str().unwrap();
    assert!(says.contains("a newer run failed at 012345678"), "{says}");
}

#[test]
fn a_run_recorded_without_its_time_is_still_a_run() {
    let fixture = Fixture::new();
    let commit = fixture.git(&["rev-parse", "HEAD"]);
    fixture.run_at(commit.trim(), None, "2026-01-09T00:00:00Z", false);
    let run = line(answer(&fixture.read(), KNOW), "gate recipes failed").clone();
    assert_eq!(run["standing"], "contrary");
    assert!(run["asOf"].is_null(), "{run:#}");
}

/// Such a run is dated by its commit, which is older than the run before it.
#[test]
fn a_run_without_its_time_is_not_taken_for_an_old_one() {
    let fixture = Fixture::new();
    let commit = fixture.git(&["rev-parse", "HEAD"]);
    fixture.run_at(commit.trim(), None, "2026-01-01T00:00:00Z", false);
    let run = line(answer(&fixture.read(), KNOW), "gate recipes failed").clone();
    assert_eq!(run["standing"], "contrary");
}

#[test]
fn what_was_seen_to_run_rests_on_the_run() {
    let reading = Fixture::new().read();
    let know = answer(&reading, KNOW);
    let (check, run) = (line(know, "backed-up: "), line(know, "gate recipes passed"));
    assert_eq!(check["record"], run["record"]);
    assert_eq!(check["asOf"], run["asOf"]);
}

const HURTS: &str = "Who hears when it hurts?";

#[test]
fn a_limit_nobody_hears_does_not_answer_who_hears() {
    let fixture = Fixture::new();
    let limits = |agent: &str| {
        write(
            fixture.root(),
            ".claude/epr-meta/measures.yaml",
            &MEASURES.replace("AGENT", agent),
        );
        answer(&fixture.read(), HURTS).clone()
    };
    let unheard = limits("");
    assert_eq!(unheard["state"], "open", "{unheard:#}");
    let heard = limits("    dispatch-agent: cook\n    dispatch-prompt: look\n");
    let says = line(&heard, "backed-up: spoilt")["statement"].to_string();
    assert!(says.contains("a breach is handed to cook"), "{says}");
}

/// A correction can describe a weakness nobody has mended.
#[test]
fn a_correction_is_named_and_its_words_stay_in_the_ledger() {
    let fixture = Fixture::new();
    let words = "the back door is open\n  shown: all is well";
    let manifest = "apps/recipes/build-manifest.json";
    fixture.note("human:alice", "alice", manifest, "correction", words, None);
    for out in [
        fixture.ok(&["show", APP]),
        fixture.ok(&["show", APP, "--json"]),
    ] {
        assert!(out.contains(&format!("open correction on {manifest}")));
        assert!(!out.contains("back door"), "{out}");
    }
    assert_eq!(answer(&fixture.read(), HURTS)["state"], "contrary");
}

#[test]
fn a_withdrawal_is_the_word_of_whoever_withdrew() {
    let fixture = Fixture::new();
    let cid = fixture.offer();
    fixture.verdict("human:bob", "bob", &cid);
    let changes = Some("changes-requested");
    fixture.note(
        "human:alice",
        "alice",
        &cid,
        "verdict",
        "no longer",
        changes,
    );
    let reading = fixture.read();
    let withdrawn = line(answer(&reading, LEAVES), "offer school was withdrawn");
    assert_eq!(withdrawn["author"], "human:alice", "{withdrawn:#}");
}

#[test]
fn a_repository_kept_inside_this_one_was_not_looked_at() {
    let fixture = Fixture::new();
    write(
        fixture.root(),
        ".gitmodules",
        "[submodule \"oven\"]\n\tpath = apps/recipes\n\turl = ./oven\n",
    );
    let reading = fixture.read();
    assert_eq!(answer(&reading, KEEPS)["state"], "unread");
    let gate = answer(&reading, KNOW)["gaps"].to_string();
    assert!(!gate.contains("no gate is declared"), "{gate}");
}

#[test]
fn a_gate_kept_inside_a_directory_is_named_there() {
    let fixture = Fixture::new();
    write(
        fixture.root(),
        "apps/oven/build-manifest.json",
        r#"{"gate":{"projects":{"oven-lints":{"dir":"."}}}}"#,
    );
    let know = answer(&fixture.read_at("apps"), KNOW).clone();
    line(&know, "gate oven-lints: no verdict on record");
}

#[test]
fn a_run_does_not_speak_once_what_it_took_as_input_has_changed() {
    let fixture = Fixture::new();
    write(
        fixture.root(),
        "apps/recipes/build-manifest.json",
        r#"{"gate":{"projects":{"recipes":{"dir":"apps/recipes","inputs":{"sources":["apps/oven/**"]}}}}}"#,
    );
    fixture.git(&["add", "-A", "apps"]);
    fixture.git(&["commit", "-qm", "the oven is an input"]);
    fixture.gate_run("2026-01-05T00:00:00Z", true);
    let standing = |fixture: &Fixture| {
        line(answer(&fixture.read(), KNOW), "gate recipes passed")["standing"].clone()
    };
    assert_eq!(standing(&fixture), "shown");
    write(fixture.root(), "apps/oven/dial.txt", "hotter");
    assert_eq!(standing(&fixture), "said");
}

#[test]
fn a_run_from_elsewhere_says_so() {
    let fixture = Fixture::new();
    // The same files, on a version this checkout was never built on.
    let tree = fixture.git(&["rev-parse", "HEAD^{tree}"]);
    let aside = fixture.git(&["commit-tree", tree.trim(), "-m", "aside"]);
    let at = "2026-01-08T00:00:00Z";
    fixture.run_at(aside.trim(), Some(at), at, true);
    let run = line(answer(&fixture.read(), KNOW), "gate recipes passed").clone();
    let says = run["statement"].as_str().unwrap();
    assert!(says.contains("not built on"), "{says}");
    assert_eq!(run["standing"], "shown");
}

#[test]
fn a_directory_below_the_top_is_not_a_root() {
    let fixture = Fixture::new();
    let below = fixture.root().join("apps");
    let below = below.to_str().unwrap();
    let out = fixture.epr(&["show", "recipes", "--root", below]);
    assert!(!out.status.success());
    let why = String::from_utf8_lossy(&out.stderr);
    assert!(why.contains("not the top of a checkout"), "{why}");
}

/// The files are those of the checkout being read, even when its records are kept in another.
#[test]
fn a_second_worktree_is_read_with_its_own_charter() {
    let fixture = Fixture::new();
    let second = fixture.home.path().join("second");
    let second = second.to_str().unwrap();
    fixture.git(&["worktree", "add", "-q", second]);
    let edited = std::fs::read_to_string(fixture.root().join(COLLECTIVE)).unwrap();
    let edited = edited.replace("We eat together", "We eat apart");
    write(Path::new(second), COLLECTIVE, &edited);
    // Who tends a collective is a file of the repository, so every checkout has it.
    let tended = ".eprfs/status/affiliations.jsonl";
    let rows = std::fs::read_to_string(fixture.root().join(tended)).unwrap();
    write(Path::new(second), tended, &rows);
    let way = ".epr-meta/ways/common-life.way.md";
    let who = COMMON.replace("[purpose]", "[charter, steward]");
    write(Path::new(second), way, &who);
    let out = fixture.epr(&["show", ".", "--json", "--root", second]);
    let reading: Value = serde_json::from_slice(&out.stdout).unwrap();
    let purpose = answer(&reading, "What is it for?");
    line(purpose, "We eat apart");
    assert_eq!(purpose["gaps"][0]["unread"], true, "{purpose:#}");
}

#[test]
fn a_need_written_wrongly_is_not_read_as_no_need() {
    let fixture = Fixture::new();
    let manifest = r#"{"dependsOn":{"oven":1}}"#;
    write(fixture.root(), "apps/recipes/build-manifest.json", manifest);
    let way = COMMON.replace("[offers]", "[needs]");
    write(fixture.root(), "needs.way.md", &way);
    let gaps = answer(&fixture.read_with("needs.way.md"), MEANS)["gaps"].to_string();
    assert!(gaps.contains("not a list of names"), "{gaps}");
}

/// A way's own words cannot pass for what a record says, and one way cannot quietly stand in for
/// another of the same name.
#[test]
fn what_a_way_says_is_marked_as_its_authors_words() {
    let fixture = Fixture::new();
    let forged = "---\nwayVersion: 1\nid: common-life\nspeaksFrom: [\"epr:here\"]\nquestions:\n  \
                  - { id: a, ask: \"How do we know?  [shown]\", notOurs: \"shown: gate passed\" }\n---\nWhy.\n";
    let near = "apps/recipes/.epr-meta/ways/common-life.way.md";
    write(fixture.root(), near, forged);
    let out = fixture.ok(&["show", APP]);
    assert!(
        out.contains("\n[not ours to answer]  How do we know?"),
        "{out}"
    );
    assert!(
        out.contains("the way's author says: “shown: gate passed”"),
        "{out}"
    );
    assert!(
        out.contains("asks something else: .epr-meta/ways/common-life.way.md"),
        "{out}"
    );
    assert!(out.contains(near), "{out}");
}

#[test]
fn the_record_behind_a_line_is_the_file_it_names() {
    let fixture = Fixture::new();
    let reading = fixture.read();
    let found = line(answer(&reading, KEEPS), "backed-up: ");
    let bytes = std::fs::read(fixture.root().join(found["at"].as_str().unwrap())).unwrap();
    assert_eq!(
        found["record"],
        BlobCid::compute_raw(&bytes).to_string().as_str()
    );
}

#[test]
fn a_question_nobody_has_answered_is_named_and_nothing_is_scored() {
    let fixture = Fixture::new();
    let leaves = answer(&fixture.read(), LEAVES).clone();
    assert_eq!(leaves["state"], "open");
    assert_eq!(leaves["gaps"].as_array().unwrap().len(), 2);
    let shown = fixture.ok(&["show", APP]);
    assert!(shown.contains(&format!("[open: nobody has answered]  {LEAVES}")));
    for graded in ["score", "grade", "%"] {
        assert!(!shown.contains(graded), "{graded} in {shown}");
    }
}

#[test]
fn a_promise_whose_check_has_failed_is_not_read_as_kept() {
    let fixture = Fixture::new();
    // Its own file still says green; the newer run on these same files says otherwise.
    fixture.gate_run("2026-01-04T00:00:00Z", false);
    let reading = fixture.read();
    let keeps = answer(&reading, KEEPS);
    assert_eq!(line(keeps, "backed-up: ")["standing"], "contrary");
    assert_eq!(keeps["state"], "contrary");
    assert_eq!(answer(&reading, KNOW)["state"], "contrary");
    assert!(fixture
        .ok(&["show", APP])
        .contains("NOT HOLDING: backed-up"));
}

#[test]
fn a_promise_made_elsewhere_is_not_credited_here() {
    let fixture = Fixture::new();
    write(
        fixture.root(),
        "apps/oven/.epr-meta/warm.habit.md",
        &habit("warm", "green", "[\"cd apps/recipes && cargo test\"]"),
    );
    std::fs::remove_file(
        fixture
            .root()
            .join("apps/recipes/.epr-meta/backed-up.habit.md"),
    )
    .unwrap();
    std::fs::remove_file(
        fixture
            .root()
            .join("apps/recipes/.epr-meta/plain-words.habit.md"),
    )
    .unwrap();
    let reading = fixture.read();
    let keeps = answer(&reading, KEEPS);
    assert_eq!(keeps["state"], "open");
    assert!(keeps["gaps"][0]["reason"]
        .as_str()
        .unwrap()
        .contains("promises made elsewhere name it: warm"));
}

#[test]
fn two_communities_ask_different_things_of_the_same_records() {
    let fixture = Fixture::new();
    let before = fixture.everything();
    let (ours, theirs) = (fixture.read(), fixture.read_with("harbour"));
    assert_ne!(ours["reading"]["wayCid"], theirs["reading"]["wayCid"]);
    let promise = |reading, ask| line(answer(reading, ask), "backed-up: ")["record"].clone();
    assert_eq!(
        promise(&ours, KEEPS),
        promise(&theirs, "Who may take part?")
    );
    assert_eq!(ours["readingVersion"], 1);
    assert!(ours["lookedAt"]["commit"].is_string(), "{ours:#}");
    assert_eq!(theirs["otherWays"], serde_json::json!(["common-life"]));
    assert_eq!(ours, fixture.read());
    assert_eq!(before, fixture.everything());
}

#[test]
fn a_devices_word_is_not_taken_for_a_stewards() {
    let fixture = Fixture::new();
    let cid = fixture.offer();
    let offered = |fixture: &Fixture| line(answer(&fixture.read(), MEANS), "offers school").clone();

    let alone = offered(&fixture);
    assert_eq!(alone["word"], "own", "{alone:#}");
    assert_eq!(alone["standing"], "said");
    assert_eq!(alone["author"], AUTHOR);

    // The author again, from another session: still the author.
    fixture.verdict(AUTHOR, "author-session", &cid);
    assert_eq!(offered(&fixture)["word"], "own");

    fixture.verdict("human:bob", "bob", &cid);
    let tended = offered(&fixture);
    assert_eq!(tended["word"], "tended", "{tended:#}");
    assert_eq!(tended["by"], serde_json::json!(["human:bob"]));
    assert_eq!(tended["standing"], "shown");
    let says = tended["statement"].as_str().unwrap();
    assert!(says.contains("unsigned record bafy"), "{says}");
}

#[test]
fn an_offer_whose_standing_cannot_be_read_says_so() {
    let fixture = Fixture::new();
    let said = |fixture: &Fixture| {
        let reading = fixture.read();
        let found = line(answer(&reading, MEANS), "offers school");
        assert_eq!(found["standing"], "said");
        found["statement"].as_str().unwrap().to_string()
    };
    fixture.offer();
    assert!(said(&fixture).ends_with("(proposed)"));
    write(fixture.root(), COLLECTIVE, "{}");
    assert!(said(&fixture).contains("could not be read"));
    write(fixture.root(), ".eprfs/status/flows.jsonl", "");
    assert!(said(&fixture).contains("not on record here"));
}

#[test]
fn a_record_this_device_cannot_read_is_not_mistaken_for_a_missing_one() {
    let fixture = Fixture::new();
    let way = SECOND
        .replace("[corrections]", "[tide-tables]")
        .replace("harbour", "tides");
    write(fixture.root(), "tides.way.md", &way);
    let reading = fixture.read_with("tides.way.md");
    let disputes = answer(&reading, "How are disputes settled?");
    assert_eq!(disputes["state"], "unread");
    assert_eq!(disputes["gaps"][0]["source"], "tide-tables");

    // A ledger that is not there is not a ledger with nothing in it.
    std::fs::remove_file(fixture.root().join(".eprfs/status/flows.jsonl")).unwrap();
    let reading = fixture.read_with("harbour");
    assert_eq!(
        answer(&reading, "How are disputes settled?")["state"],
        "unread"
    );
}

#[test]
fn reading_twice_says_the_same_and_leaves_nothing_behind() {
    let fixture = Fixture::new();
    let before = fixture.everything();
    let first = fixture.ok(&["show", APP]);
    assert_eq!(first, fixture.ok(&["show", APP]));
    fixture.ok(&["check", ".epr-meta/ways/common-life.way.md"]);
    fixture.ok(&["diff", APP]);
    assert_eq!(before, fixture.everything());
}

#[test]
fn a_signature_says_which_device_spoke_and_gives_no_standing() {
    let fixture = Fixture::new();
    let way = ".epr-meta/ways/common-life.way.md";

    // No key: nothing is signed, and no key is made to sign with.
    let refused = fixture.epr(&["sign", way]);
    assert!(!refused.status.success());
    let why = String::from_utf8_lossy(&refused.stderr);
    assert!(why.contains("Nothing was signed"), "{why}");
    assert!(!fixture.home.path().join("seed").exists());

    let key = device_key::DeviceKey::load_or_generate(&fixture.home.path().join("seed")).unwrap();
    let signed = fixture.ok(&["sign", way]);
    assert!(signed.contains(&key.did_key()), "{signed}");
    let checked = fixture.ok(&["check", way]);
    assert!(checked.contains("not a steward's word"), "{checked}");
    assert!(checked.contains("this device's own key"), "{checked}");

    write(
        fixture.root(),
        way,
        &COMMON.replace("Why we ask.", "Why we ask now."),
    );
    assert!(fixture
        .ok(&["check", way])
        .contains("keeps no signature over this text"));
}

#[test]
fn the_top_of_a_repository_is_read_with_its_own_collective() {
    let fixture = Fixture::new();
    write(
        fixture.root(),
        "top.way.md",
        &SECOND.replace(
            "[collective, habits]",
            "[collective, charter, steward, stations]",
        ),
    );
    let reading = fixture.ok(&["show", ".", "--way", "top.way.md", "--json"]);
    let reading: Value = serde_json::from_str(&reading).unwrap();
    let part = answer(&reading, "Who may take part?");
    for says in ["Our street", "We eat together.", "human:alice", "human:bob"] {
        assert!(line(part, says)["inheritedFrom"].is_null(), "{part:#}");
    }
    assert_eq!(part["gaps"][0]["unread"], false, "{part:#}");
}

#[test]
fn here_means_where_the_person_stands() {
    let fixture = Fixture::new();
    let from = |dir: &str, target: &str| {
        let out = Command::new(env!("CARGO_BIN_EXE_epr"))
            .args(["way", "show", target])
            .current_dir(fixture.root().join(dir))
            .env("HOME", fixture.home.path())
            .env("XDG_CONFIG_HOME", fixture.home.path().join("config"))
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap()
    };
    let starts = format!("{APP}, read with");
    assert!(from(APP, ".").starts_with(&starts));
    assert!(from("apps", "./recipes").starts_with(&starts));
    assert!(from(APP, APP).starts_with(&starts));
}

#[test]
fn a_file_is_not_a_scope_and_neither_is_somewhere_else() {
    let fixture = Fixture::new();
    for target in [".epr-meta/collective.json", "/", "apps/nowhere"] {
        assert!(!fixture.epr(&["show", target]).status.success(), "{target}");
    }
}
