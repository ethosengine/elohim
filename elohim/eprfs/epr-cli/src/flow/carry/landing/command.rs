//! `epr flow landing grant | offer | admit | move`.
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
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use chrono::{SecondsFormat, Utc};
use cid::Cid;
use elohim_device_runtime::flock::Flock;
use elohim_epr_rea::store::FlowRecordPrefix;
use elohim_epr_rea::{FlowRecord, FlowStore, ReaVerb, Roster};
use eprfs_peer::{Admission, Rules};
use serde::Serialize;

use super::programs::{self, RefMove};
use super::{judge_landing, ChecksAnswer, LandingDecision, LandingRequest};
use crate::actor::PARTICIPANTS_REL;
use crate::device_key;
use crate::flow::carry::admit::stamp;
use crate::flow::carry::grant::pinned_steward;
use crate::flow::carry::landing_grant::{self, landable_ref, terms_from_now, Asked, DEV_REF};
use crate::flow::carry::landing_offer::{Offer, LANDING_OFFER_KIND};
use crate::flow::carry::update::{heads_moved, read_fold, unmoved};
use crate::flow::carry::{halt, DeviceFold};
use crate::flow::intend::{self, event_record, next_dseq, EventCommon};
use crate::flow::ledger_view::LocalFlowStore;
use crate::flow::note::resolve_attribution;
use crate::flow::station_crossing::shape_registry;
use crate::flow::{
    head_commit_provenance, parse_global, plane, repository_agent, repository_scope,
    resolve_session, wants_help, FlowError, FlowResult,
};
use crate::process::build_command;

pub(in crate::flow) const USAGE: &str =
    "epr flow landing grant --lander <did> --ref <ref> --for <hours>h|<days>d [--json] | \
    offer --grant <cid> --ref <ref> --predecessor <hex> --candidate <hex> [--json] | \
    admit --lander <did> --grant <cid> --ref <ref> --predecessor <hex> --candidate <hex> [--json] | \
    move <the same as admit> [--json] \
    (let another device of yours land on refs/heads/dev or a refs/trial/ ref without the forge, offer \
    one landing on the device that was let, ask on another one whether it may be accepted, or accept \
    it. grant, offer: exit 0 recorded. admit moves nothing: \
    exit 0 admitted, 1 refused. move: exit 0 moved or already there, 1 refused, 4 unknown: look at \
    the ref. A move of refs/heads/dev also needs berth.landing.mode `on` in the policy `epr peer \
    serve` loaded)";

/// How long a move waits for the flow log before it says the log is busy.
const LOCK_PATIENCE: Duration = Duration::from_secs(5);
const LOCK_POLL: Duration = Duration::from_millis(20);
/// The longest that one small durable write may take before a move is worth starting. A free disk
/// answers in a few milliseconds.
const DISK_PATIENCE: Duration = Duration::from_millis(500);
/// The exit of a move whose outcome is not known.
const UNKNOWN: u8 = 4;

pub(in crate::flow) fn run(args: &[String]) -> FlowResult<ExitCode> {
    let (global, rest) = parse_global(args)?;
    if wants_help(&rest) {
        println!("usage: {USAGE}");
        return Ok(ExitCode::SUCCESS);
    }
    let Some((verb, rest)) = rest.split_first() else {
        return Err(usage("landing needs grant, offer, admit or move"));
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
            print(&done, global.json, Done::text)?;
            Ok(match done.outcome {
                Outcome::Moved | Outcome::AlreadyThere => ExitCode::SUCCESS,
                Outcome::Refused => ExitCode::FAILURE,
                Outcome::MoveUnknown => ExitCode::from(UNKNOWN),
            })
        }
        _ => Err(usage("landing needs grant, offer, admit or move")),
    }
}

fn usage(message: &str) -> FlowError {
    FlowError::InvalidArguments(format!("{message}\nusage: {USAGE}"))
}

fn print<T: Serialize>(value: &T, json: bool, text: impl Fn(&T) -> String) -> FlowResult<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(value)?);
    } else {
        println!("{}", text(value));
    }
    Ok(())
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
            checks: programs::run_checks(&root, &asked.predecessor, &asked.candidate),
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
            Err(FlowError::Unavailable(
                "`epr peer serve` changed the store it serves while this ran; ask again".into(),
            ))
        }
    }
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
    let object = format!("{commit}:{PARTICIPANTS_REL}/{handle}.jsonl");
    let output = build_command("git", &["cat-file", "blob", &object], root, &[])
        .output()
        .map_err(|error| format!("git did not start: {error}"))?;
    if !output.status.success() {
        return Err(format!("{object} is not readable"));
    }
    let text = String::from_utf8(output.stdout).map_err(|_| format!("{object} is not text"))?;
    let roster = Roster::from_jsonl(handle, &text).map_err(|error| error.to_string())?;
    let rows: Vec<_> = roster.rows().iter().map(|(_, row)| row.clone()).collect();
    Ok(Admission::from_roster(
        &rows,
        chain_root,
        &crate::peer::verifier(),
    ))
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
    #[serde(skip_serializing_if = "Option::is_none")]
    decision: Option<LandingDecision>,
}

impl Done {
    fn refused(reason: &str, why: Vec<String>) -> Self {
        Self {
            outcome: Outcome::Refused,
            reason: Some(reason.into()),
            why,
            recorded: None,
            locked_ms: None,
            decision: None,
        }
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
        lines.join("\n")
    }
}

fn move_landing(root: &Path, asked: &Landing) -> FlowResult<Done> {
    let switched_off = |fold: &DeviceFold| asked.git_ref == DEV_REF && !switched_on(fold);
    let off = || {
        Done::refused(
            "switched-off",
            vec!["berth.landing.mode is `on` in the policy `epr peer serve` loaded".into()],
        )
    };
    if switched_off(&read_fold(root)?) {
        return Ok(off());
    }
    let facts = Facts::read(root, asked)?;
    let mut log = halt::read_log(&facts.root)?;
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
    let mut locked_ms = None;
    let answer = programs::move_ref(
        &facts.root,
        &program,
        &asked.git_ref,
        &asked.predecessor,
        &asked.candidate,
        || {
            drop(lock);
            locked_ms = u64::try_from(taken.elapsed().as_millis()).ok();
        },
    );
    let (outcome, reason) = match answer.outcome {
        RefMove::Moved => (Outcome::Moved, None),
        RefMove::AlreadyThere => (Outcome::AlreadyThere, None),
        RefMove::Refused => (Outcome::Refused, Some("ref-moved")),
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
        match record(&facts.root, asked, &decision, seen) {
            Ok(cid) => done.recorded = Some(cid.to_string()),
            Err(error) => done
                .why
                .push(format!("the landing is NOT RECORDED here: {error}")),
        }
    }
    done.decision = Some(decision);
    Ok(done)
}

/// Whether the policy the peer daemon runs on lets this device accept a landing on `dev`. Anything
/// that cannot be read is off.
fn switched_on(fold: &DeviceFold) -> bool {
    fold.heads
        .as_ref()
        .and_then(|heads| heads.rules.as_ref())
        .and_then(|rules| std::fs::read(&rules.policy).ok())
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .is_some_and(|policy| mode_is_on(&policy))
}

fn mode_is_on(policy: &serde_json::Value) -> bool {
    policy
        .pointer("/berth/landing/mode")
        .is_some_and(|mode| mode == "on")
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
    }
    let mut store = LocalFlowStore::open(root)?.transaction()?;
    env.push(("dseq".into(), next_dseq(&store.records()?).to_string()));
    Ok(store.append(landing_event(root, "accepted", asked.grant, env)?)?)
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
