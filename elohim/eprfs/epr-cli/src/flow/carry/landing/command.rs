//! `epr flow landing grant | offer | admit | move | mode`.
//!
//! The checks run first and with no lock held, because they take minutes and their answer depends on
//! the two commits and the programs alone. Then the rest is judged. For a move it is judged twice: once
//! unlocked, which refuses cheaply and has the whole flow log read and decoded, and once under the
//! log's own exclusive lock with only what was added since. While that lock is held no record can be
//! folded here, so no stop can enter the log between the last judgement and the move. One that was
//! heard and not folded yet shows in the head table, which is read once more just before the move. A
//! stop that arrives after that look comes too late, as with any order of two events.
//!
//! Everything read under the lock goes through the handle that holds it: this process would wait for
//! itself for ever on a second one.

use std::fs::File;
use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use chrono::{SecondsFormat, Utc};
use cid::Cid;
use elohim_device_runtime::flock::Flock;
use elohim_epr_rea::store::FlowRecordPrefix;
use elohim_epr_rea::{FlowRecord, FlowStore, ReaVerb, Roster};
use eprfs_peer::{Admission, Rules, LANDING_MEASURE};
use serde::Serialize;

use super::hold::Held;
use super::mode::Modes;
use super::programs::{self, RefMove};
use super::{judge_landing, ChecksAnswer, LandingDecision, LandingRequest};
use crate::actor::PARTICIPANTS_REL;
use crate::device_key;
use crate::flow::carry::admit::{env_values, stamp};
use crate::flow::carry::grant::pinned_steward;
use crate::flow::carry::landing_grant::{self, landable_ref, terms_from_now, Asked, DEV_REF};
use crate::flow::carry::landing_offer::{Offer, LANDING_OFFER_KIND};
use crate::flow::carry::update::{folding_devices, heads_moved, read_fold, unmoved};
use crate::flow::carry::{halt, DeviceFold};
use crate::flow::intend::{self, event_record, next_dseq, EventCommon};
use crate::flow::ledger_view::LocalFlowStore;
use crate::flow::note::{resolve_attribution, MEASURE_SLOT_PREFIX, REASON_SLOT_PREFIX};
use crate::flow::station_crossing::{is_crossing_envelope, shape_registry};
use crate::flow::{
    head_commit_provenance, parse_global, plane, repository_agent, repository_scope,
    resolve_session, wants_help, FlowError, FlowResult,
};
use crate::peer::POLICY_REL;
use crate::process::build_command;

pub(in crate::flow) const USAGE: &str =
    "epr flow landing grant --lander <did> --ref <ref> --for <hours>h|<days>d [--json] | \
    offer --grant <cid> --ref <ref> --predecessor <hex> --candidate <hex> [--json] | \
    admit --lander <did> --grant <cid> --ref <ref> --predecessor <hex> --candidate <hex> [--json] | \
    move <the same as admit> [--json] | \
    mode [--json] \
    (let another device of yours land on refs/heads/dev or a refs/trial/ ref without the forge, offer \
    one landing on the device that was let, ask on another one whether it may be accepted, or accept \
    it. grant, offer: exit 0 recorded. A grant for refs/heads/dev lasts 24 hours at most and asks at a \
    terminal for a typed code; one for a refs/trial/ ref lasts 31 days at most. \
    admit moves nothing: \
    exit 0 admitted, 1 refused. move: exit 0 moved or already there, 1 refused, 4 unknown: look at \
    the ref. One that is stopped by SIGHUP, SIGINT, SIGQUIT or SIGTERM once the ref may have moved still waits for \
    the answer, records the landing, prints, and exits 129, 130, 131 or 143. A move of refs/heads/dev also \
    needs berth.landing.mode `on` in the policy file `epr peer serve` reads and in the commit the landing \
    builds on. mode reads both for refs/heads/dev and writes nothing: exit 0 both on, 1 not, 2 unreadable)";

const VERBS: &str = "landing needs grant, offer, admit, move or mode";
/// Where a policy says whether landing on `dev` is on.
pub(super) const MODE: &str = "/berth/landing/mode";
/// How long a move waits for the flow log before it says the log is busy.
const LOCK_PATIENCE: Duration = Duration::from_secs(5);
const LOCK_POLL: Duration = Duration::from_millis(20);
/// The longest that one small durable write may take before a move is worth starting. A free disk
/// answers in a few milliseconds.
const DISK_PATIENCE: Duration = Duration::from_millis(500);
/// The exit of a move whose outcome is not known.
const UNKNOWN: u8 = 4;
/// How many characters of the lander's name a person types to let it land on `dev`.
const TYPED: usize = 8;
/// The kind of the record that a landing was accepted here.
const ACCEPTED: &str = "accepted";

pub(in crate::flow) fn run(args: &[String]) -> FlowResult<ExitCode> {
    let (global, rest) = parse_global(args)?;
    if wants_help(&rest) {
        println!("usage: {USAGE}");
        return Ok(ExitCode::SUCCESS);
    }
    let Some((verb, rest)) = rest.split_first() else {
        return Err(usage(VERBS));
    };
    match verb.as_str() {
        "grant" => grant(&global.root, rest, global.json),
        "offer" => offer(&global.root, rest, global.json),
        "admit" => {
            let asked = Landing::parse(rest)?;
            let facts = Facts::read(&global.root, &asked)?;
            let mut log = halt::read_log(&facts.root)?;
            let (decision, _) =
                facts.judge(&asked, &mut log, |log| halt::read_on(&facts.root, log))?;
            print(&decision, global.json, LandingDecision::text)?;
            Ok(if decision.admit {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
        }
        "move" => {
            let done = move_landing(&global.root, &Landing::parse(rest)?)?;
            let (mut out, mut err) = (std::io::stdout(), std::io::stderr());
            Ok(ExitCode::from(answer_move(
                &mut out,
                &mut err,
                &done,
                global.json,
            )))
        }
        "mode" => {
            options(rest, [])?;
            let modes = Modes::read(&global.root)?;
            print(&modes, global.json, Modes::text)?;
            Ok(modes.exit())
        }
        _ => Err(usage(VERBS)),
    }
}

fn usage(message: &str) -> FlowError {
    FlowError::InvalidArguments(format!("{message}\nusage: {USAGE}"))
}

fn print<T: Serialize>(value: &T, json: bool, text: impl Fn(&T) -> String) -> FlowResult<()> {
    println!("{}", shown(value, json, text)?);
    Ok(())
}

fn shown<T: Serialize>(
    value: &T,
    json: bool,
    text: impl Fn(&T) -> String,
) -> serde_json::Result<String> {
    if json {
        serde_json::to_string_pretty(value)
    } else {
        Ok(text(value))
    }
}

/// Print what became of a move, and return its exit. That says whether the ref moved, so an answer that
/// nobody can read does not change it: the terminal may be gone, and its closing what stopped the move.
fn answer_move(out: &mut impl Write, err: &mut impl Write, done: &Done, json: bool) -> u8 {
    let told = shown(done, json, Done::text)
        .map_err(std::io::Error::from)
        .and_then(|text| writeln!(out, "{text}"))
        .and_then(|()| out.flush());
    if let Err(error) = told {
        // Where this cannot be said either, the exit still is.
        let _ = writeln!(
            err,
            "epr flow landing: the answer could not be printed: {error}"
        );
    }
    done.exit()
}

/// The values of exactly these options, each given once.
fn options<const N: usize>(args: &[String], names: [&str; N]) -> FlowResult<[String; N]> {
    let mut found: [Option<String>; N] = [const { None }; N];
    for pair in args.chunks(2) {
        let index = names
            .iter()
            .position(|name| *name == pair[0])
            .ok_or_else(|| usage(&format!("unknown argument `{}`", pair[0])))?;
        let value = pair
            .get(1)
            .filter(|value| !value.trim().is_empty() && !value.starts_with("--"))
            .ok_or_else(|| usage(&format!("{} needs a value", names[index])))?;
        if found[index].replace(value.clone()).is_some() {
            return Err(usage(&format!("{} is given once", names[index])));
        }
    }
    if let Some(missing) = found.iter().position(Option::is_none) {
        return Err(usage(&format!("{} is needed", names[missing])));
    }
    Ok(found.map(Option::unwrap_or_default))
}

fn checked_ref(name: String) -> FlowResult<String> {
    if landable_ref(&name) {
        Ok(name)
    } else {
        Err(usage(
            "--ref is refs/heads/dev or one plain name under refs/trial/",
        ))
    }
}

/// Whom this device stands for on its pinned roster.
fn steward_of(root: &Path, me: &str) -> Result<String, String> {
    let key_file = device_key::resolve_path().map_err(|error| error.to_string())?;
    pinned_steward(root, me, &key_file).map(|(_, steward)| steward)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Granted {
    grant: String,
    lander: String,
    #[serde(rename = "ref")]
    git_ref: String,
    valid_until: String,
}

/// `6h` or `30d`. How long is allowed is the terms' question.
fn lasting(text: &str) -> Option<chrono::Duration> {
    let (count, unit) = text.split_at_checked(text.len().checked_sub(1)?)?;
    let count: u16 = count.parse().ok()?;
    match unit {
        "h" => Some(chrono::Duration::hours(count.into())),
        "d" => Some(chrono::Duration::days(count.into())),
        _ => None,
    }
}

/// Record a permission here, only when it would reach the other devices: one that stayed on this
/// device could be used by nobody.
fn grant(root: &Path, args: &[String], json: bool) -> FlowResult<ExitCode> {
    let [lander, git_ref, lasts] = options(args, ["--lander", "--ref", "--for"])?;
    let git_ref = checked_ref(git_ref)?;
    let lasts = lasting(&lasts).ok_or_else(|| usage("--for is a time such as 6h or 30d"))?;
    let nothing = |why: String| FlowError::Unavailable(format!("nothing was recorded: {why}"));
    let fold = read_fold(root)?;
    let root = fold.root.as_path();
    intend::served_store_guard(root)?;
    let me = fold
        .me
        .as_deref()
        .ok_or_else(|| nothing("this workspace stands on no roster".into()))?;
    if !fold.admits(&lander) {
        return Err(nothing(format!("the roster does not admit {lander}")));
    }
    let steward = steward_of(root, me).map_err(nothing)?;
    let scope = repository_scope(root)?;
    let terms = terms_from_now(&steward, scope, me, &lander, &git_ref, lasts, Utc::now())?;
    let commitment = terms.commitment();
    let cid = commitment.cid()?;
    let event = landing_event(root, halt::LANDING_GRANT, cid, terms.env())?;
    if !crosses(&fold, &event) {
        return Err(nothing(
            "the policy `epr peer serve` loaded lets no landing-grant cross, so no other device \
             would read it"
                .into(),
        ));
    }
    if git_ref == DEV_REF {
        let stdin = std::io::stdin();
        let until = stamp(terms.valid_until);
        ask_a_person(&lander, &until, stdin.is_terminal(), &mut stdin.lock()).map_err(nothing)?;
    }
    LocalFlowStore::open(root)?
        .transaction()?
        .append_batch(vec![commitment, event])?;
    let granted = Granted {
        grant: cid.to_string(),
        lander,
        git_ref,
        valid_until: stamp(terms.valid_until),
    };
    print(&granted, json, |granted| {
        format!(
            "landing grant {}\n  {} may land on {} until {}\n  `epr flow grant-end {} --why \
             <line>` ends it",
            granted.grant, granted.lander, granted.git_ref, granted.valid_until, granted.grant
        )
    })?;
    Ok(ExitCode::SUCCESS)
}

/// Ask for a typed code before `lander` may land on `dev`. It asks for a person and does not prove that
/// one answered.
fn ask_a_person(
    lander: &str,
    until: &str,
    terminal: bool,
    input: &mut impl BufRead,
) -> Result<(), String> {
    if !terminal {
        return Err(format!(
            "a permission for {DEV_REF} asks at a terminal, and stdin is not one"
        ));
    }
    let code = lander
        .char_indices()
        .rev()
        .nth(TYPED - 1)
        .map_or(lander, |(start, _)| &lander[start..]);
    eprintln!("{lander} may then land on {DEV_REF} here and on your other devices until {until}.");
    eprintln!("This asks for a person. It does not prove that one answered.");
    eprint!("Type the last {TYPED} characters of its name ({code}) to let it: ");
    let mut typed = String::new();
    input
        .read_line(&mut typed)
        .map_err(|error| format!("the answer could not be read: {error}"))?;
    if typed.trim() == code {
        Ok(())
    } else {
        Err("the typed characters are not the device's".into())
    }
}

/// Whether the policy the peer daemon runs on lets `record` cross to the other devices.
fn crosses(fold: &DeviceFold, record: &FlowRecord) -> bool {
    fold.heads
        .as_ref()
        .and_then(|heads| heads.rules.as_ref())
        .and_then(|rules| Rules::from_policy_file(&rules.policy, &shape_registry()).ok())
        .is_some_and(
            |rules| matches!(record, FlowRecord::Event(event) if rules.allow().admits(event)),
        )
}

#[derive(Debug, Serialize)]
struct Offered {
    offer: String,
}

/// Record here that this device offers one landing, when the permission holds for it now and the record
/// would reach the others. Whether the change may land is the receiver's question.
fn offer(root: &Path, args: &[String], json: bool) -> FlowResult<ExitCode> {
    let names = ["--grant", "--ref", "--predecessor", "--candidate"];
    let [grant, git_ref, predecessor, candidate] = options(args, names)?;
    let nothing = |why: String| FlowError::Unavailable(format!("nothing was recorded: {why}"));
    let fold = read_fold(root)?;
    let root = fold.root.as_path();
    intend::served_store_guard(root)?;
    let me = fold
        .me
        .as_deref()
        .ok_or_else(|| nothing("this workspace stands on no roster".into()))?;
    let asked = Landing::of(me.into(), &grant, git_ref, predecessor, candidate)?;
    let log = halt::read_log(root)?;
    let records: Vec<_> = log
        .records
        .iter()
        .map(|(_, cid, record)| (*cid, record.clone()))
        .collect();
    let steward = steward_of(root, me).map_err(nothing)?;
    landing_grant::read(
        &records,
        &Asked {
            grant: &asked.grant,
            lander: me,
            git_ref: &asked.git_ref,
            me,
            steward: &steward,
            repository: &repository_scope(root)?,
            now: Utc::now(),
        },
    )
    .map_err(|(_, check)| nothing(format!("the permission does not hold here: {check}")))?;
    let offer = Offer {
        grant: &asked.grant,
        git_ref: &asked.git_ref,
        predecessor: &asked.predecessor,
        candidate: &asked.candidate,
    };
    let event = landing_event(root, LANDING_OFFER_KIND, asked.grant, offer.env())?;
    if !crosses(&fold, &event) {
        return Err(nothing(
            "the policy `epr peer serve` loaded lets no landing-offer cross, so no other device \
             would read it"
                .into(),
        ));
    }
    let cid = LocalFlowStore::open(root)?.transaction()?.append(event)?;
    let offered = Offered {
        offer: cid.to_string(),
    };
    print(&offered, json, |offered| {
        format!("landing offer {}", offered.offer)
    })?;
    Ok(ExitCode::SUCCESS)
}

/// One `dev-landing@1` event of this device's.
fn landing_event(
    root: &Path,
    kind: &str,
    on: Cid,
    env: Vec<(String, String)>,
) -> FlowResult<FlowRecord> {
    let receiver = repository_agent(root)?;
    let scope = repository_scope(root)?;
    let author =
        head_commit_provenance(root).map_or_else(|| receiver.0.clone(), |(author, _)| author);
    let attribution = resolve_attribution(root, None, resolve_session(None).as_deref(), &author);
    let provider = attribution.provider(&author);
    Ok(event_record(
        kind,
        ReaVerb::Cite,
        on,
        Vec::new(),
        env,
        &EventCommon {
            provider: &provider,
            receiver: &receiver,
            scope: &scope,
            occurred_at: &Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
            unit_slot: None,
            attribution: &attribution,
        },
    ))
}

/// The landing asked about.
struct Landing {
    lander: String,
    grant: Cid,
    git_ref: String,
    predecessor: String,
    candidate: String,
}

impl Landing {
    fn parse(args: &[String]) -> FlowResult<Self> {
        let [lander, grant, git_ref, predecessor, candidate] = options(
            args,
            [
                "--lander",
                "--grant",
                "--ref",
                "--predecessor",
                "--candidate",
            ],
        )?;
        Self::of(lander, &grant, git_ref, predecessor, candidate)
    }

    fn of(
        lander: String,
        grant: &str,
        git_ref: String,
        predecessor: String,
        candidate: String,
    ) -> FlowResult<Self> {
        intend::validate_oid(&predecessor, "--predecessor")?;
        intend::validate_oid(&candidate, "--candidate")?;
        if predecessor == candidate {
            return Err(usage(
                "the candidate is another commit than the predecessor",
            ));
        }
        Ok(Self {
            lander,
            grant: grant
                .parse()
                .map_err(|_| usage("--grant is a content identifier"))?,
            git_ref: checked_ref(git_ref)?,
            predecessor,
            candidate,
        })
    }
}

/// What does not change while one landing is judged.
struct Facts {
    /// The served store's checkout, which is judged from and whose ref moves.
    root: PathBuf,
    steward: String,
    repository: Cid,
    /// The roster of the commit the landing builds on.
    before: Result<Admission, String>,
    checks: Result<ChecksAnswer, String>,
}

impl Facts {
    fn read(root: &Path, asked: &Landing) -> FlowResult<Self> {
        let fold = read_fold(root)?;
        let root = fold.root.clone();
        // Without standing the judge refuses before it looks at any of these.
        let steward = fold
            .me
            .as_deref()
            .and_then(|me| steward_of(&root, me).ok())
            .unwrap_or_default();
        let before = fold
            .admission
            .as_ref()
            .ok_or_else(|| "this device reads no roster".to_string())
            .and_then(|now| admission_at(&root, &asked.predecessor, &steward, now.chain_root()));
        Ok(Self {
            repository: repository_scope(&root)?,
            checks: programs::run_checks(
                &root,
                &asked.git_ref,
                &asked.predecessor,
                &asked.candidate,
            ),
            root,
            steward,
            before,
        })
    }

    /// Judge from `log`, which `read_on` brings up to now, and from the head table read around it. With the
    /// answer comes the last table read, so that whoever acts on it need not read another one, which could
    /// show a head this judgement has not seen.
    fn judge(
        &self,
        asked: &Landing,
        log: &mut FlowRecordPrefix,
        read_on: impl Fn(&mut FlowRecordPrefix) -> FlowResult<()>,
    ) -> FlowResult<(LandingDecision, DeviceFold)> {
        let first = self.fold()?;
        read_on(log)?;
        // The daemon may fold while this runs, and the roster may have changed too. The stop is asked
        // of the second table and of the log read after it.
        let fold = self.fold()?;
        read_on(log)?;
        // Whole, with the station envelopes: a grant's end or a red may be written in the shape of one.
        let records: Vec<_> = log
            .records
            .iter()
            .map(|(_, cid, record)| (*cid, record.clone()))
            .collect();
        let now = Utc::now();
        let (halts, halt_view) = halt::reading(&fold, log, &halt::indexed(log), now);
        let admits = |device: &str| fold.admits(device);
        let admitted_before =
            |device: &str| matches!(&self.before, Ok(before) if before.admits_device(device));
        let request = LandingRequest {
            lander: &asked.lander,
            grant: &asked.grant,
            git_ref: &asked.git_ref,
            predecessor: &asked.predecessor,
            candidate: &asked.candidate,
            me: fold.me.as_deref(),
            admits: &admits,
            admitted_before: match &self.before {
                Ok(_) => Ok(&admitted_before),
                Err(cause) => Err(cause.as_str()),
            },
            steward: &self.steward,
            repository: &self.repository,
            lander_folded_at: unmoved(&first, &fold, &asked.lander),
            halts: &halts,
            halt_view: &halt_view,
            checks: self.checks.as_ref().map_err(String::as_str),
            now,
        };
        let decision = judge_landing(&records, &request);
        // The last look at the table: a head heard since the second one may carry a stop.
        let last = self.fold()?;
        if !decision.admit || !heads_moved(&fold, &last) {
            return Ok((decision, last));
        }
        let mut moved = halt_view.clone();
        moved.moved();
        let decision = judge_landing(
            &records,
            &LandingRequest {
                halt_view: &moved,
                ..request
            },
        );
        Ok((decision, last))
    }

    /// The head table and roster now, refused when the served store is no longer the one judged from.
    fn fold(&self) -> FlowResult<DeviceFold> {
        let fold = read_fold(&self.root)?;
        if fold.root == self.root {
            Ok(fold)
        } else {
            Err(store_changed())
        }
    }
}

fn store_changed() -> FlowError {
    FlowError::Unavailable(
        "`epr peer serve` changed the store it serves while this ran; ask again".into(),
    )
}

/// Whom the steward's roster in `commit` admits. The lineage is the one this device reads now, so a
/// commit that carries another root under the same name admits nobody.
fn admission_at(
    root: &Path,
    commit: &str,
    steward: &str,
    chain_root: &str,
) -> Result<Admission, String> {
    let handle = steward
        .strip_prefix("human:")
        .ok_or("this device stands for nobody")?;
    let path = format!("{PARTICIPANTS_REL}/{handle}.jsonl");
    let text = String::from_utf8(file_in(root, commit, &path)?)
        .map_err(|_| format!("{commit}:{path} is not text"))?;
    let roster = Roster::from_jsonl(handle, &text).map_err(|error| error.to_string())?;
    let rows: Vec<_> = roster.rows().iter().map(|(_, row)| row.clone()).collect();
    Ok(Admission::from_roster(
        &rows,
        chain_root,
        &crate::peer::verifier(),
    ))
}

/// The bytes of the file at `path` in `commit`.
pub(super) fn file_in(root: &Path, commit: &str, path: &str) -> Result<Vec<u8>, String> {
    let object = format!("{commit}:{path}");
    let output = build_command("git", &["cat-file", "blob", &object], root, &[])
        .output()
        .map_err(|error| format!("git did not start: {error}"))?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(format!("{object} is not readable"))
    }
}

/// The commit `git_ref` is at, or `None` when that cannot be read.
pub(super) fn tip_of(root: &Path, git_ref: &str) -> Option<String> {
    let output = build_command("git", &["rev-parse", "--verify", "-q", git_ref], root, &[])
        .output()
        .ok()?;
    let tip = String::from_utf8(output.stdout).ok()?;
    output.status.success().then(|| tip.trim_end().to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Outcome {
    Moved,
    AlreadyThere,
    Refused,
    MoveUnknown,
}

/// What a move answers.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Done {
    outcome: Outcome,
    /// Why it was refused, or is not known, in one word.
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    why: Vec<String>,
    /// The record of the landing, on this device.
    #[serde(skip_serializing_if = "Option::is_none")]
    recorded: Option<String>,
    /// How long nothing else could write to the flow log.
    #[serde(skip_serializing_if = "Option::is_none")]
    locked_ms: Option<u64>,
    /// The signal that would have ended this once the ref might have moved.
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "signal_name"
    )]
    stopped_by: Option<(&'static str, u8)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    decision: Option<LandingDecision>,
}

fn signal_name<S: serde::Serializer>(
    signal: &Option<(&'static str, u8)>,
    to: S,
) -> Result<S::Ok, S::Error> {
    signal.map(|(name, _)| name).serialize(to)
}

impl Done {
    fn refused(reason: &str, why: Vec<String>) -> Self {
        Self {
            outcome: Outcome::Refused,
            reason: Some(reason.into()),
            why,
            recorded: None,
            locked_ms: None,
            stopped_by: None,
            decision: None,
        }
    }

    /// The exit: that of the outcome, or the usual one of a command that a signal ended.
    fn exit(&self) -> u8 {
        if let Some((_, number)) = self.stopped_by {
            return 128 + number;
        }
        match self.outcome {
            Outcome::Moved | Outcome::AlreadyThere => 0,
            Outcome::Refused => 1,
            Outcome::MoveUnknown => UNKNOWN,
        }
    }

    /// What a landing this device has accepted already is, by where the ref is now.
    fn repeated(asked: &Landing, tip: Option<String>) -> Self {
        if tip.as_deref() == Some(asked.candidate.as_str()) {
            return Self {
                outcome: Outcome::AlreadyThere,
                reason: None,
                why: vec!["this device has recorded this landing already".into()],
                recorded: None,
                locked_ms: None,
                stopped_by: None,
                decision: None,
            };
        }
        Self::refused(
            "landed-before",
            vec![format!(
                "this is a new landing: this device accepted it once and {} has left {} since; a \
                 new permission lets it land again",
                asked.git_ref, asked.candidate
            )],
        )
    }

    fn not_admitted(decision: LandingDecision) -> Self {
        Self {
            decision: Some(decision.clone()),
            ..Self::refused(&decision.reason.word(), decision.checks)
        }
    }

    fn text(&self) -> String {
        let word = match self.outcome {
            Outcome::Moved => "moved",
            Outcome::AlreadyThere => "already there",
            Outcome::Refused => "refused",
            Outcome::MoveUnknown => "UNKNOWN: the ref may have moved; look at it",
        };
        let mut lines = vec![match &self.reason {
            Some(reason) => format!("{word}: {reason}"),
            None => word.to_string(),
        }];
        lines.extend(self.why.iter().map(|why| format!("  {why}")));
        if let Some((name, _)) = self.stopped_by {
            lines.push(format!("  {name} came meanwhile and was held until now"));
        }
        lines.join("\n")
    }
}

fn move_landing(root: &Path, asked: &Landing) -> FlowResult<Done> {
    let off = || {
        Done::refused(
            "switched-off",
            vec![format!(
                "berth.landing.mode is `on` in the policy file `epr peer serve` reads and in {}",
                asked.predecessor
            )],
        )
    };
    let fold = read_fold(root)?;
    let landed_policy = file_in(&fold.root, &asked.predecessor, POLICY_REL).ok();
    let switched_off = |fold: &DeviceFold| {
        asked.git_ref == DEV_REF && !switched_on(loaded_policy(fold), landed_policy.as_deref())
    };
    if switched_off(&fold) {
        return Ok(off());
    }
    // Asked before the checks, which take minutes.
    let mut log = halt::read_log(&fold.root)?;
    if accepted_before(log.records.iter().map(|(_, _, record)| record), asked) {
        return Ok(Done::repeated(asked, tip_of(&fold.root, &asked.git_ref)));
    }
    let facts = Facts::read(root, asked)?;
    if facts.root != fold.root {
        return Err(store_changed());
    }
    let (decision, _) = facts.judge(asked, &mut log, |log| halt::read_on(&facts.root, log))?;
    if !decision.admit {
        return Ok(Done::not_admitted(decision));
    }

    let program = match programs::move_program(&facts.root, &asked.predecessor) {
        Ok(program) => program,
        Err(why) => return Ok(Done::refused("move-unavailable", vec![why])),
    };
    // Asked before the lock, so that a flooded disk keeps nobody waiting for the log. It is no promise
    // for the move itself, which has its own time limit.
    match programs::durable_write_time(&facts.root) {
        Ok(took) if took <= DISK_PATIENCE => {}
        Ok(took) => {
            return Ok(Done::refused(
                "disk-busy",
                vec![format!(
                    "one small durable write ends within {} ms, not {} ms; ask again",
                    DISK_PATIENCE.as_millis(),
                    took.as_millis()
                )],
            ))
        }
        Err(error) => {
            return Ok(Done::refused(
                "disk-busy",
                vec![format!("the disk under the refs can be written: {error}")],
            ))
        }
    }

    let path = plane::flows_path(&facts.root)?;
    let file = File::open(&path).map_err(|source| FlowError::Read { path, source })?;
    let Ok(lock) = Flock::exclusive_within(file, LOCK_PATIENCE, LOCK_POLL)? else {
        return Ok(Done::refused(
            "busy",
            vec!["the flow log was free for a moment; ask again".into()],
        ));
    };
    let taken = Instant::now();
    let (decision, last) = facts.judge(asked, &mut log, |log| {
        halt::read_on_held(&facts.root, lock.file(), log)
    })?;
    if !decision.admit {
        return Ok(Done::not_admitted(decision));
    }
    if switched_off(&last) {
        return Ok(off());
    }
    if taken.elapsed() > programs::START_LIMIT {
        return Ok(Done::refused(
            "busy",
            vec!["the last look at the log ends soon enough to start a move; ask again".into()],
        ));
    }
    Ok(move_and_record(
        &facts.root,
        &program,
        asked,
        decision,
        lock,
        taken,
    ))
}

/// The part that a signal does not cut short: move the ref with the flow log locked by `lock` since
/// `taken`, and record the landing that `decision` admitted.
fn move_and_record(
    root: &Path,
    program: &str,
    asked: &Landing,
    decision: LandingDecision,
    lock: Flock,
    taken: Instant,
) -> Done {
    let held = match Held::start() {
        Ok(held) => held,
        Err(error) => {
            return Done::refused(
                "move-unavailable",
                vec![format!(
                    "a stop of this command can be held while the ref moves: {error}"
                )],
            )
        }
    };
    let mut locked_ms = None;
    let answer = programs::move_ref(
        root,
        program,
        &asked.git_ref,
        &asked.predecessor,
        &asked.candidate,
        taken,
        || {
            drop(lock);
            locked_ms = u64::try_from(taken.elapsed().as_millis()).ok();
        },
    );
    let (outcome, reason) = match answer.outcome {
        RefMove::Moved => (Outcome::Moved, None),
        RefMove::AlreadyThere => (Outcome::AlreadyThere, None),
        RefMove::Refused => (Outcome::Refused, Some(refusal(&answer, &asked.predecessor))),
        RefMove::Unknown => (Outcome::MoveUnknown, Some("move-unknown")),
    };
    let mut done = Done {
        outcome,
        reason: reason.map(str::to_string),
        why: (!answer.why.is_empty())
            .then_some(answer.why)
            .into_iter()
            .collect(),
        recorded: None,
        locked_ms,
        stopped_by: None,
        decision: None,
    };
    let seen = match outcome {
        // A stop may have been recorded while the move still ran.
        Outcome::Moved if answer.let_go_early => Some("moved-unlocked"),
        Outcome::Moved => Some("moved"),
        // The run that moved it did not record it, or it was no landing of this kind. Which one
        // cannot be known here, and the record says so.
        Outcome::AlreadyThere => Some("found"),
        Outcome::Refused | Outcome::MoveUnknown => None,
    };
    // The ref has moved by now, so a record that fails is a reason and never an error.
    if let Some(seen) = seen {
        // The same key at the terminal that this process holds ends the Git that a record asks, so one
        // that failed is tried once more.
        let first = record(root, asked, &decision, seen);
        let recorded = match first {
            Err(_) if held.signal().is_some() => record(root, asked, &decision, seen),
            first => first,
        };
        match recorded {
            Ok(cid) => done.recorded = Some(cid.to_string()),
            Err(error) => done
                .why
                .push(format!("the landing is NOT RECORDED here: {error}")),
        }
    }
    done.decision = Some(decision);
    done.stopped_by = held.signal();
    done
}

/// Why a move that refused did: the ref was elsewhere, or something else its own words name.
fn refusal(answer: &programs::MoveAnswer, predecessor: &str) -> &'static str {
    if answer.tip.as_deref().is_some_and(|tip| tip != predecessor) {
        "ref-moved"
    } else {
        "move-refused"
    }
}

/// Whether this device has accepted exactly this landing already. Its permission and offer still stand
/// then, and after a rollback they would land it again with nobody having asked.
fn accepted_before<'a>(records: impl IntoIterator<Item = &'a FlowRecord>, asked: &Landing) -> bool {
    let grant = asked.grant.to_string();
    let same = [
        ("lander", asked.lander.as_str()),
        ("grant", &grant),
        ("ref", &asked.git_ref),
        ("predecessor", &asked.predecessor),
        ("candidate", &asked.candidate),
    ];
    records.into_iter().any(|record| {
        let FlowRecord::Event(event) = record else {
            return false;
        };
        let says = |prefix: &str, word: &str| {
            event
                .classified_as
                .iter()
                .any(|slot| slot.strip_prefix(prefix) == Some(word))
        };
        !is_crossing_envelope(event)
            && folding_devices(event).is_empty()
            && says(MEASURE_SLOT_PREFIX, LANDING_MEASURE)
            && says(REASON_SLOT_PREFIX, ACCEPTED)
            && same
                .iter()
                .all(|(name, value)| env_values(event, name) == [*value])
    })
}

/// The policy file `epr peer serve` reads, as it is now.
fn loaded_policy(fold: &DeviceFold) -> Option<Vec<u8>> {
    let rules = fold.heads.as_ref()?.rules.as_ref()?;
    std::fs::read(&rules.policy).ok()
}

/// Whether this device may accept a landing on `dev`: both the policy file the daemon reads and the one
/// in the commit the landing builds on say so. The file alone may hold an edit nobody has landed.
/// Anything that cannot be read is off.
fn switched_on(loaded: Option<Vec<u8>>, landed: Option<&[u8]>) -> bool {
    [loaded.as_deref(), landed].into_iter().all(|policy| {
        policy
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(bytes).ok())
            .is_some_and(|policy| mode_is_on(&policy))
    })
}

pub(super) fn mode_is_on(policy: &serde_json::Value) -> bool {
    policy.pointer(MODE).is_some_and(|mode| mode == "on")
}

/// Record the landing on this device: whose it is, what it relied on, and whether the move was made
/// or found made.
fn record(root: &Path, asked: &Landing, decision: &LandingDecision, seen: &str) -> FlowResult<Cid> {
    let mut env: Vec<(String, String)> = [
        ("lander", asked.lander.as_str()),
        ("grant", &asked.grant.to_string()),
        ("ref", &asked.git_ref),
        ("predecessor", &asked.predecessor),
        ("candidate", &asked.candidate),
        ("seen", seen),
    ]
    .map(|(key, value)| (key.to_string(), value.to_string()))
    .into();
    if let Some(on) = &decision.relied_on {
        env.push(("issuer".into(), on.issuer.clone()));
        env.push(("offer".into(), on.offer.clone()));
        env.extend(
            on.gates
                .iter()
                .map(|proof| ("pass".to_string(), proof.pass.clone())),
        );
        // A red and what answered it, so that a reader of the record need not work it out again.
        env.extend(
            on.gates
                .iter()
                .flat_map(|proof| &proof.answered)
                .map(|one| {
                    (
                        "red-answered".to_string(),
                        format!("{} by {}", one.red, one.by),
                    )
                }),
        );
    }
    let mut store = LocalFlowStore::open(root)?.transaction()?;
    env.push(("dseq".into(), next_dseq(&store.records()?).to_string()));
    Ok(store.append(landing_event(root, ACCEPTED, asked.grant, env)?)?)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_permission_lasts_hours_or_days() {
        assert_eq!(lasting("6h"), Some(chrono::Duration::hours(6)));
        assert_eq!(lasting("30d"), Some(chrono::Duration::days(30)));
        for wrong in [
            "", "h", "6", "6m", "-6h", "6 h", "1.5d", "99999d", "6\u{e9}",
        ] {
            assert_eq!(lasting(wrong), None, "{wrong}");
        }
    }

    /// Not a test: it writes one damaged record into the throwaway log of the two-device trial, which no
    /// verb would write. `F3_TRIAL_DAMAGE=grant` records a permission without its end time for
    /// `F3_TRIAL_LANDER` on `refs/trial/dev`; `F3_TRIAL_DAMAGE=end` ends the grant `F3_TRIAL_GRANT` in a
    /// record that names its kind twice and gives no reason. It prints the CID to ask about.
    #[test]
    #[ignore = "writes into the log of the repository F3_TRIAL_ROOT names"]
    fn a_damaged_record_for_the_trial() {
        let given = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} is needed"));
        let fold = read_fold(Path::new(&given("F3_TRIAL_ROOT"))).unwrap();
        let root = fold.root.as_path();
        let remotes = build_command("git", &["remote"], root, &[])
            .output()
            .unwrap();
        assert!(
            remotes.status.success() && remotes.stdout.is_empty(),
            "a repository with a remote is no throwaway one"
        );
        let me = fold.me.as_deref().unwrap();
        let (records, asked_about) = match given("F3_TRIAL_DAMAGE").as_str() {
            "grant" => {
                let terms = terms_from_now(
                    &steward_of(root, me).unwrap(),
                    repository_scope(root).unwrap(),
                    me,
                    &given("F3_TRIAL_LANDER"),
                    "refs/trial/dev",
                    chrono::Duration::hours(6),
                    Utc::now(),
                )
                .unwrap();
                let commitment = terms.commitment();
                let cid = commitment.cid().unwrap();
                let mut env = terms.env();
                env.retain(|(name, _)| name != "valid_until");
                let event = landing_event(root, halt::LANDING_GRANT, cid, env).unwrap();
                (vec![commitment, event], cid)
            }
            "end" => {
                let grant = given("F3_TRIAL_GRANT").parse().unwrap();
                let mut event = landing_event(root, "grant-end", grant, Vec::new()).unwrap();
                if let FlowRecord::Event(event) = &mut event {
                    event.classified_as.push("reason:grant-end-again".into());
                }
                (vec![event], grant)
            }
            other => panic!("F3_TRIAL_DAMAGE is grant or end, not {other}"),
        };
        LocalFlowStore::open(root)
            .unwrap()
            .transaction()
            .unwrap()
            .append_batch(records)
            .unwrap();
        println!("{asked_about}");
    }

    #[test]
    fn only_the_word_on_switches_it_on() {
        assert!(mode_is_on(&json!({"berth": {"landing": {"mode": "on"}}})));
        for policy in [
            json!({}),
            json!({"berth": {}}),
            json!({"berth": {"landing": {"mode": "off"}}}),
            json!({"berth": {"landing": {"mode": "On"}}}),
            json!({"berth": {"landing": {"mode": true}}}),
            json!({"landing": {"mode": "on"}}),
        ] {
            assert!(!mode_is_on(&policy), "{policy}");
        }
    }

    #[test]
    fn a_move_that_a_signal_ended_exits_as_one() {
        for (outcome, code) in [
            (Outcome::Moved, 0),
            (Outcome::AlreadyThere, 0),
            (Outcome::Refused, 1),
            (Outcome::MoveUnknown, 4),
        ] {
            let mut done = Done::refused("", Vec::new());
            done.outcome = outcome;
            assert_eq!(done.exit(), code);
            done.stopped_by = Some(("SIGINT", 2));
            assert_eq!(done.exit(), 130);
            assert_eq!(serde_json::to_value(&done).unwrap()["stoppedBy"], "SIGINT");
        }
    }

    /// The terminal whose closing stopped the move is the one its answer goes to.
    #[test]
    fn an_answer_that_nobody_can_read_leaves_the_exit_as_it_is() {
        struct Gone;
        impl Write for Gone {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("the terminal is gone"))
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Err(std::io::Error::other("the terminal is gone"))
            }
        }
        for (outcome, stopped_by, code) in [
            (Outcome::Moved, Some(("SIGHUP", 1)), 129),
            (Outcome::Moved, None, 0),
            (Outcome::Refused, None, 1),
            (Outcome::MoveUnknown, None, 4),
        ] {
            let mut done = Done::refused("", Vec::new());
            done.outcome = outcome;
            done.stopped_by = stopped_by;
            for json in [true, false] {
                assert_eq!(answer_move(&mut Gone, &mut Gone, &done, json), code);
                let (mut out, mut err) = (Vec::new(), Vec::new());
                assert_eq!(answer_move(&mut out, &mut err, &done, json), code);
                assert!(out.ends_with(b"\n") && err.is_empty());
                assert_eq!(
                    serde_json::from_slice::<serde_json::Value>(&out).is_ok(),
                    json
                );
                // Whoever can still be told is told.
                assert_eq!(answer_move(&mut Gone, &mut err, &done, json), code);
                assert!(String::from_utf8(err)
                    .unwrap()
                    .contains("the terminal is gone"));
            }
        }
    }

    const STAND_IN: &str = "EPR_TEST_MOVE_STAND_IN";

    /// Not a test: the process that [`a_move_that_is_stopped_is_waited_for_and_recorded`] stops. A signal
    /// is for a whole process, and here that would be every test.
    #[test]
    #[ignore = "another test starts it in a process of its own"]
    fn a_move_to_be_stopped() {
        let root = PathBuf::from(std::env::var(STAND_IN).expect("the directory of the stand-in"));
        let asked = landing("refs/trial/dev");
        let decision = LandingDecision {
            admit: true,
            reason: super::super::LandingReason::Admitted,
            receiver: None,
            lander: asked.lander.clone(),
            grant: asked.grant.to_string(),
            git_ref: asked.git_ref.clone(),
            predecessor: asked.predecessor.clone(),
            candidate: asked.candidate.clone(),
            as_of: String::new(),
            checks: Vec::new(),
            relied_on: None,
            not_heard: Vec::new(),
            not_admitted: Vec::new(),
        };
        let log = File::open(plane::flows_path(&root).unwrap()).unwrap();
        let Ok(lock) = Flock::exclusive_within(log, LOCK_PATIENCE, LOCK_POLL).unwrap() else {
            panic!("the log is free");
        };
        let program = root.join("move.sh").display().to_string();
        let done = move_and_record(&root, &program, &asked, decision, lock, Instant::now());
        std::fs::write(root.join("done.json"), serde_json::to_vec(&done).unwrap()).unwrap();
        std::process::exit(done.exit().into());
    }

    /// The signal goes to the whole process group, as a key typed at a terminal sends it. The stand-in
    /// for the move has moved the ref by then, and answers a second later.
    #[test]
    fn a_move_that_is_stopped_is_waited_for_and_recorded() {
        use rustix::process::{kill_process_group, Pid, Signal};
        use std::os::unix::process::{CommandExt, ExitStatusExt};

        for (signal, name, exit) in [
            (Signal::HUP, "SIGHUP", 129),
            (Signal::INT, "SIGINT", 130),
            (Signal::QUIT, "SIGQUIT", 131),
            (Signal::TERM, "SIGTERM", 143),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let write = |name: &str, text: &str| {
                let path = root.join(name);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, text).unwrap();
            };
            write(
                ".epr-meta/repository.yaml",
                "version: 1\nagent: repo:fixture\n",
            );
            write(".eprfs/status/flows.jsonl", "");
            write(
                "move.sh",
                "cd \"${0%/*}\"; : > moved; sleep 1; echo '{\"state\":\"moved\"}'\n",
            );
            // `node <program> …` is then a shell that runs the program.
            std::fs::create_dir(root.join("bin")).unwrap();
            std::os::unix::fs::symlink("/bin/sh", root.join("bin/node")).unwrap();
            let paths = std::env::var_os("PATH").unwrap_or_default();
            let paths = std::iter::once(root.join("bin")).chain(std::env::split_paths(&paths));

            let module = module_path!().split_once("::").unwrap().1;
            let mut child = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "--exact"])
                .arg(format!("{module}::a_move_to_be_stopped"))
                .env(STAND_IN, root)
                .env("PATH", std::env::join_paths(paths).unwrap())
                .stdout(std::process::Stdio::null())
                .process_group(0)
                .spawn()
                .unwrap();
            let started = Instant::now();
            while !root.join("moved").exists() {
                assert!(started.elapsed() < Duration::from_secs(60), "never moved");
                assert_eq!(child.try_wait().unwrap(), None, "ended before the move");
                std::thread::sleep(Duration::from_millis(10));
            }
            let group = Pid::from_raw(child.id().try_into().unwrap()).unwrap();
            kill_process_group(group, signal).unwrap();
            let ended = child.wait().unwrap();
            assert_eq!(
                (ended.code(), ended.signal()),
                (Some(exit), None),
                "{name} is held until the move has answered"
            );
            let done = std::fs::read(root.join("done.json")).unwrap();
            let done: serde_json::Value = serde_json::from_slice(&done).unwrap();
            assert_eq!(done["outcome"], "moved", "{done}");
            assert_eq!(done["stoppedBy"], name);
            let log = halt::read_log(root).unwrap();
            let asked = landing("refs/trial/dev");
            assert!(
                accepted_before(log.records.iter().map(|(_, _, record)| record), &asked),
                "{done}"
            );
        }
    }

    fn landing(git_ref: &str) -> Landing {
        Landing {
            lander: "did:key:zLander".into(),
            grant: elohim_epr_rea::atom_cid(&"grant".to_string()).unwrap(),
            git_ref: git_ref.into(),
            predecessor: "a".repeat(40),
            candidate: "b".repeat(40),
        }
    }

    const ON: &[u8] = br#"{"berth":{"landing":{"mode":"on"}}}"#;

    /// Both the file and the commit have to say it, and nothing unreadable does.
    #[test]
    fn dev_is_on_only_where_the_file_and_the_commit_say_so() {
        assert!(switched_on(Some(ON.to_vec()), Some(ON)));
        for other in [
            None,
            Some(&b"{}"[..]),
            Some(br#"{"berth":{"landing":{"mode":"off"}}}"#),
            Some(br#"{"berth":{"landing":{"mode":"on""#),
            Some(b"\xff"),
        ] {
            assert!(!switched_on(other.map(<[u8]>::to_vec), Some(ON)));
            assert!(!switched_on(Some(ON.to_vec()), other));
        }
    }

    /// A fold whose daemon reads the policy at `policy`.
    fn fold_with(root: &Path, policy: Option<PathBuf>) -> DeviceFold {
        let heads = eprfs_peer::HeadTable {
            rules: policy.map(|policy| eprfs_peer::RulesState {
                digest: serde_json::from_value(json!("0".repeat(64))).unwrap(),
                policy,
                loaded_at: 0,
                pending: None,
            }),
            ..Default::default()
        };
        DeviceFold {
            root: root.into(),
            me: None,
            admission: None,
            heads: Some(heads),
            freshness_s: None,
            max_skew_s: None,
        }
    }

    #[test]
    fn the_policy_of_the_daemon_and_of_a_commit_are_read_where_they_are() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let file = root.join(POLICY_REL);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let git = |args: &[&str]| {
            let identity = ["-c", "user.name=t", "-c", "user.email=t@t", "-c"];
            let args = [&identity[..], &["core.hooksPath=/dev/null"], args].concat();
            let output = build_command("git", &args, root, &[]).output().unwrap();
            assert!(output.status.success(), "{output:?}");
        };
        let head = || tip_of(root, "HEAD").unwrap();
        git(&["init", "-q"]);
        git(&["commit", "-q", "--allow-empty", "-m", "none"]);
        let none = head();
        std::fs::write(&file, ON).unwrap();
        git(&["add", "."]);
        git(&["commit", "-q", "-m", "on"]);
        assert_eq!(file_in(root, &head(), POLICY_REL).unwrap(), ON);
        assert!(file_in(root, &none, POLICY_REL).is_err());
        assert_eq!(tip_of(root, "refs/trial/none"), None);
        assert_eq!(
            loaded_policy(&fold_with(root, Some(file.clone()))).unwrap(),
            ON
        );
        assert_eq!(loaded_policy(&fold_with(root, None)), None);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(loaded_policy(&fold_with(root, Some(file))), None);
    }

    #[test]
    fn a_permission_for_dev_needs_the_typed_end_of_the_name() {
        let ask = |terminal, typed: &str| {
            ask_a_person(
                "did:key:z6MkLander",
                "then",
                terminal,
                &mut typed.as_bytes(),
            )
        };
        assert!(ask(true, "MkLander\n").is_ok());
        assert!(ask(false, "MkLander\n").is_err());
        for wrong in ["", "\n", "mklander\n", "Lander\n", "did:key:z6MkLander\n"] {
            assert!(ask(true, wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn a_refused_move_says_the_ref_moved_only_when_it_did() {
        let refused = |tip: Option<&str>| {
            let answer = programs::MoveAnswer {
                outcome: RefMove::Refused,
                why: String::new(),
                tip: tip.map(str::to_string),
                let_go_early: false,
            };
            refusal(&answer, "before")
        };
        assert_eq!(refused(Some("elsewhere")), "ref-moved");
        assert_eq!(refused(Some("before")), "move-refused");
        assert_eq!(refused(None), "move-refused");
    }

    fn event(kind: &str, asked: &Landing, more: &[&str]) -> FlowRecord {
        let env = [
            ("lander", asked.lander.clone()),
            ("grant", asked.grant.to_string()),
            ("ref", asked.git_ref.clone()),
            ("predecessor", asked.predecessor.clone()),
            ("candidate", asked.candidate.clone()),
        ]
        .map(|(name, value)| (name.to_string(), value))
        .into();
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".epr-meta")).unwrap();
        std::fs::write(
            dir.path().join(".epr-meta/repository.yaml"),
            "version: 1\nagent: repo:fixture\n",
        )
        .unwrap();
        let mut record = landing_event(dir.path(), kind, asked.grant, env).unwrap();
        let FlowRecord::Event(event) = &mut record else {
            unreachable!("landing_event makes an event");
        };
        event
            .classified_as
            .extend(more.iter().map(ToString::to_string));
        record
    }

    /// The same permission and offer would land it again after a rollback.
    #[test]
    fn a_landing_accepted_here_once_is_not_made_again() {
        let asked = landing("refs/trial/dev");
        let before = |record: &FlowRecord| accepted_before([record], &asked);
        assert!(before(&event(ACCEPTED, &asked, &[])));
        assert!(!before(&event(LANDING_OFFER_KIND, &asked, &[])));
        assert!(!before(&event(ACCEPTED, &asked, &["via:did:key:zOther"])));
        assert!(!before(&event(ACCEPTED, &landing("refs/trial/other"), &[])));
        let there = Done::repeated(&asked, Some(asked.candidate.clone()));
        assert_eq!(there.outcome, Outcome::AlreadyThere);
        for tip in [Some(asked.predecessor.clone()), None] {
            let again = Done::repeated(&asked, tip);
            assert_eq!(again.outcome, Outcome::Refused);
            assert_eq!(again.reason.as_deref(), Some("landed-before"));
        }
    }

    #[test]
    fn a_landing_is_asked_about_with_every_option_once() {
        let before = "a".repeat(40);
        let candidate = "b".repeat(40);
        let grant = elohim_epr_rea::atom_cid(&"grant".to_string())
            .unwrap()
            .to_string();
        let whole = args(&[
            "--candidate",
            &candidate,
            "--lander",
            "did:key:x",
            "--grant",
            &grant,
            "--ref",
            "refs/trial/one",
            "--predecessor",
            &before,
        ]);
        let parsed = Landing::parse(&whole).unwrap();
        assert_eq!(parsed.predecessor, before);
        assert_eq!(parsed.candidate, candidate);
        assert_eq!(parsed.git_ref, "refs/trial/one");
        for pair in 0..5 {
            let mut without = whole.clone();
            without.drain(pair * 2..pair * 2 + 2);
            assert!(Landing::parse(&without).is_err(), "without pair {pair}");
            let mut twice = whole.clone();
            twice.extend_from_slice(&whole[pair * 2..pair * 2 + 2]);
            assert!(Landing::parse(&twice).is_err(), "pair {pair} twice");
        }
        for (at, wrong) in [
            (1, before.as_str()),
            (1, "HEAD"),
            (5, "a grant"),
            (7, "refs/heads/main"),
            (7, "refs/trial/*"),
            (9, "dev"),
        ] {
            let mut changed = whole.clone();
            changed[at] = wrong.into();
            assert!(Landing::parse(&changed).is_err(), "{wrong}");
        }
        let mut more = whole;
        more.extend(args(&["--force", "yes"]));
        assert!(Landing::parse(&more).is_err());
    }
}
