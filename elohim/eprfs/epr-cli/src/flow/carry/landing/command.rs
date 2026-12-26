//! `epr flow landing grant | offer | admit | move | stands | forge-tip | mode`.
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
//!
//! `stands` asks the same of a landing that moved the ref here already, for whoever publishes it. It runs no
//! check again, and takes the gates from the record of the landing.
//!
//! With `--forge-away`, `admit` and `move` go on without the forge. Then the checks leave it out, it is asked
//! once after them and must give no answer, and [`baseline`] is asked as well: before the checks, and for a
//! move again under the lock.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use chrono::{SecondsFormat, Utc};
use cid::Cid;
use elohim_device_runtime::flock::Flock;
use elohim_epr_rea::store::FlowRecordPrefix;
use elohim_epr_rea::{FlowEvent, FlowRecord, FlowStore, ReaVerb, Roster};
use eprfs_peer::{slots, Admission, Rules, LANDING_MEASURE};
use serde::Serialize;
use serde_json::json;

use super::hold::Held;
use super::mode::{loaded_policy, switched_on, Modes, PolicyBytes};
use super::moving::{self, Word};
use super::programs::{self, RefMove};
use super::{
    away, judge_landing, ChecksAnswer, Evidence, LandingDecision, LandingReason, LandingRequest,
};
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
use crate::flow::note::{
    resolve_attribution, ENV_SLOT_PREFIX, MEASURE_SLOT_PREFIX, REASON_SLOT_PREFIX,
};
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
    admit --lander <did> --grant <cid> --ref <ref> --predecessor <hex> --candidate <hex> \
    [--forge-away] [--json] | \
    move <the same as admit> [--json] | \
    stands <the same as admit, without --forge-away> [--json] | \
    forge-tip --ref <ref> [--json] | \
    mode [--json] \
    (let another device of yours land on refs/heads/dev or a refs/trial/ ref without the forge, \
    offer one landing on the device that was let, ask on another one whether it may be accepted, \
    accept it, or ask whether an accepted one still stands. grant, offer: exit 0 recorded. A grant \
    for refs/heads/dev lasts 24 hours at most and asks at a terminal for a typed code; one for a \
    refs/trial/ ref lasts 31 days at most. admit moves nothing: exit 0 admitted, 1 refused. move: \
    exit 0 moved or already there, 1 refused, 4 unknown: look at the ref. One that is stopped by \
    SIGHUP, SIGINT, SIGQUIT or SIGTERM once the ref may be moving tells the move to stop, waits for \
    its answer, records a landing that was made, prints, and exits 129, 130, 131 or 143. stands \
    asks, for a landing that moved the ref here already, whether it may be published now: the mode, \
    the stops, the grant, the lander, the offer, the reds, the record of it here and the ref. It also says no when the flow log was let go \
    before the move had ended. It \
    writes nothing and runs no check again: exit 0 it stands, 1 it does not, 2 that cannot be read. \
    --forge-away accepts a landing while the forge gives no answer, when this device last read it at \
    the predecessor and knows of no other landing since; it is refused when the forge answers. \
    forge-tip reads the ref on the forge now and keeps what it said for that: exit 0 confirmed, 1 it \
    answered and that is not confirmed, 2 it could not be read. \
    A move of refs/heads/dev also needs berth.landing.mode `on`, as stands does, in the policy file \
    `epr peer serve` reads and in the commit the landing builds on. mode reads both for \
    refs/heads/dev and writes nothing: exit 0 both on, 1 not, 2 unreadable)";

const ANOTHER_RUNS: &str = "another landing without the forge runs on this device; ask again";
const VERBS: &str = "landing needs grant, offer, admit, move, stands, forge-tip or mode";
/// How long a move waits for the flow log before it says the log is busy.
const LOCK_PATIENCE: Duration = Duration::from_secs(5);
const LOCK_POLL: Duration = Duration::from_millis(20);
/// The longest that writing the word of a move may take before the move is worth starting. A free disk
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
            let decision = admit(&global.root, &Landing::parse_away(rest)?)?;
            print(&decision, global.json, LandingDecision::text)?;
            Ok(if decision.admit {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
        }
        "move" => {
            let done = move_landing(&global.root, &Landing::parse_away(rest)?)?;
            let (mut out, mut err) = (std::io::stdout(), std::io::stderr());
            Ok(ExitCode::from(answer_move(
                &mut out,
                &mut err,
                &done,
                global.json,
            )))
        }
        "stands" => {
            let stands = Stands::ask(&global.root, &Landing::parse(rest)?)?;
            print(&stands, global.json, Stands::text)?;
            Ok(if stands.stands {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
        }
        "forge-tip" => {
            let [git_ref] = options(rest, ["--ref"])?;
            let tip = ForgeTip::read(&global.root, checked_ref(git_ref)?)?;
            print(&tip, global.json, ForgeTip::text)?;
            Ok(if tip.state == away::State::Known {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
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

/// What the forge said of a ref, as it is kept for a landing without it.
#[derive(Debug, Serialize)]
struct ForgeTip {
    #[serde(rename = "ref")]
    git_ref: String,
    tip: Option<String>,
    state: away::State,
}

impl ForgeTip {
    fn read(root: &Path, git_ref: String) -> FlowResult<Self> {
        let root = read_fold(root)?.root;
        let (tip, state) = away::read_forge(&root, &git_ref, &stamp(Utc::now()))
            .map_err(FlowError::Unavailable)?;
        Ok(Self {
            git_ref,
            tip,
            state,
        })
    }

    fn text(&self) -> String {
        let tip = self.tip.as_deref().unwrap_or("nothing: it has no such ref");
        let word = match self.state {
            away::State::Known => "confirmed",
            away::State::Reading => "not confirmed",
            away::State::Conflict => "in conflict with what was read before",
        };
        format!("the forge's {} is at {tip}, {word}", self.git_ref)
    }
}

/// The landing asked about.
struct Landing {
    lander: String,
    grant: Cid,
    git_ref: String,
    predecessor: String,
    candidate: String,
    /// It is to be accepted without the forge, which gives no answer.
    away: bool,
}

impl Landing {
    /// [`Self::parse`] for what may also be asked with `--forge-away`.
    fn parse_away(args: &[String]) -> FlowResult<Self> {
        let at = args.iter().position(|word| word == "--forge-away");
        let mut args = args.to_vec();
        if let Some(at) = at {
            args.remove(at);
        }
        Ok(Self {
            away: at.is_some(),
            ..Self::parse(&args)?
        })
    }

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
            away: false,
        })
    }

    /// What the word of its move says ([`moving`]).
    fn word(&self) -> serde_json::Value {
        json!({
            "lander": self.lander,
            "grant": self.grant.to_string(),
            "ref": self.git_ref,
            "predecessor": self.predecessor,
            "candidate": self.candidate,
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
    /// What the checks answered; `None` when they are not asked, for a landing accepted here before.
    checks: Option<Result<ChecksAnswer, String>>,
}

impl Facts {
    /// Those of a landing that is to be accepted.
    fn read(root: &Path, asked: &Landing) -> FlowResult<Self> {
        let mut facts = Self::without_checks(root, asked)?;
        facts.checks = Some(programs::run_checks(
            &facts.root,
            &asked.git_ref,
            asked.away,
            &asked.predecessor,
            &asked.candidate,
        ));
        Ok(facts)
    }

    fn without_checks(root: &Path, asked: &Landing) -> FlowResult<Self> {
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
            checks: None,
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
        let passes = accepted(
            log.records.iter().map(|(_, cid, record)| (cid, record)),
            asked,
        )
        .map(|(_, event)| env_values(event, "pass"));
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
            evidence: match &self.checks {
                Some(answer) => Evidence::Checks(answer.as_ref().map_err(String::as_str)),
                None => Evidence::Accepted(passes.as_deref()),
            },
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
    // A replace ref on this device would show another text than the commit holds.
    let env = [("GIT_NO_REPLACE_OBJECTS", "1")];
    let output = build_command("git", &["cat-file", "blob", &object], root, &env)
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
    /// The flow log was let go while the move still ran, so a stop may have come too late unseen.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    unlocked: bool,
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
            unlocked: false,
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

    /// What a landing this device has accepted already, as `record` says, is by where the ref is now.
    fn repeated(asked: &Landing, record: &FlowEvent, tip: Option<String>) -> Self {
        if tip.as_deref() == Some(asked.candidate.as_str()) {
            let unlocked = was_unlocked(record);
            let mut why = vec!["this device has recorded this landing already".to_string()];
            why.extend(unlocked.then(|| programs::LET_GO_EARLY.to_string()));
            return Self {
                outcome: Outcome::AlreadyThere,
                reason: None,
                why,
                recorded: None,
                unlocked,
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

/// Why nothing lands on the ref of `asked` here, by the policy file as `fold` names it and the policy
/// `landed` in the commit the landing builds on; `None` when it may.
fn switched_off(
    asked: &Landing,
    fold: &DeviceFold,
    landed: &PolicyBytes,
) -> Option<(&'static str, Vec<String>)> {
    if asked.git_ref != DEV_REF || switched_on(&loaded_policy(fold), landed) {
        return None;
    }
    let why = format!(
        "berth.landing.mode is not `on`, or the rules beside it cannot be read, in the policy file \
         `epr peer serve` reads or in {}; `epr flow landing mode` reads both",
        asked.predecessor
    );
    Some(("switched-off", vec![why]))
}

/// Whether a landing that moved the ref here may be published now.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct Stands {
    stands: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    why: Vec<String>,
}

impl Stands {
    fn ask(root: &Path, asked: &Landing) -> FlowResult<Self> {
        let facts = Facts::without_checks(root, asked)?;
        let landed = file_in(&facts.root, &asked.predecessor, POLICY_REL);
        let mut log = halt::read_log(&facts.root)?;
        let (decision, last) =
            facts.judge(asked, &mut log, |log| halt::read_on(&facts.root, log))?;
        let unlocked = accepted(
            log.records.iter().map(|(_, cid, record)| (cid, record)),
            asked,
        )
        .is_some_and(|(_, record)| was_unlocked(record));
        Ok(Self::of(
            asked,
            switched_off(asked, &last, &landed),
            &decision,
            unlocked,
            tip_of(&facts.root, &asked.git_ref).as_deref(),
        ))
    }

    /// The answer, when the mode is `off` for that reason or not, the move was `unlocked` or not, and the
    /// ref is at `tip` here.
    fn of(
        asked: &Landing,
        off: Option<(&'static str, Vec<String>)>,
        decision: &LandingDecision,
        unlocked: bool,
        tip: Option<&str>,
    ) -> Self {
        let no = |reason: &str, why| Self {
            stands: false,
            reason: Some(reason.to_string()),
            why,
        };
        if let Some((reason, why)) = off {
            return no(reason, why);
        }
        if !decision.admit {
            return no(&decision.reason.word(), decision.checks.clone());
        }
        if unlocked {
            return no("moved-unlocked", vec![programs::LET_GO_EARLY.into()]);
        }
        if tip != Some(asked.candidate.as_str()) {
            return no("ref-moved", vec![where_it_is(asked, tip)]);
        }
        Self {
            stands: true,
            reason: None,
            why: Vec::new(),
        }
    }

    fn text(&self) -> String {
        match &self.reason {
            Some(reason) => format!("does not stand: {reason} ({})", self.why.join("; ")),
            None => "stands".into(),
        }
    }
}

/// Where the ref of `asked` is, in words.
fn where_it_is(asked: &Landing, tip: Option<&str>) -> String {
    let git_ref = &asked.git_ref;
    match tip {
        None => format!("{git_ref} could not be read here"),
        Some(tip) if tip == asked.predecessor => {
            format!("{git_ref} is at {tip} here now, the predecessor")
        }
        Some(tip) if tip == asked.candidate => {
            format!("{git_ref} is at {tip} here now, the candidate")
        }
        Some(tip) => format!("{git_ref} is at {tip} here now, which is neither of the two commits"),
    }
}

/// Whether this device can go on from the predecessor of `asked` while the forge is away, and why not.
///
/// It was the forge's tip when that was last read, the ref here is at one of the two commits, no other run
/// has left word that it may have moved the ref to a commit that the predecessor lacks, and `records` name no
/// landing on it that the predecessor lacks. A word of the same landing stops too: how that run moved the ref,
/// only that run knew.
///
/// A word whose candidate lies in the predecessor is over, even when its move still runs. The forge has that
/// candidate, so nothing is unsettled about it. And that move takes effect only while the ref is at the word's
/// own predecessor, which is older than its candidate. So it is older than both commits of `asked` too, and
/// the ref is at one of these.
///
/// The lock that comes with a yes keeps the first of these so.
fn baseline(
    repo: &away::Repo<'_>,
    asked: &Landing,
    records: &[(u64, Cid, FlowRecord)],
    own: Option<&Word>,
) -> Result<(Flock, String), String> {
    let git_ref = asked.git_ref.as_str();
    let lock = repo.last_known(git_ref, &asked.predecessor)?;
    let tip = match repo.tip_of(git_ref) {
        Some(tip) if [&asked.predecessor, &asked.candidate].contains(&&tip) => tip,
        tip => return Err(where_it_is(asked, tip.as_deref())),
    };
    let left = moving::left_for(&moving::place_in(&repo.common), git_ref, own)
        .map_err(|error| format!("the words of earlier moves cannot be read: {error}"))?;
    for word in left {
        // One that names no commit, or one that cannot be asked about, stops as well.
        let is_over = word.candidate.is_some_and(|candidate| {
            let outside = repo.outside(&asked.predecessor, &BTreeSet::from([candidate]));
            outside == Ok(None)
        });
        if !is_over {
            return Err(format!(
                "a run may have moved {git_ref} and left no record of it: {}. When the forge is back, the \
                 ordinary command for that landing settles this. Until then a person sees that nothing of \
                 that run is alive and finds out whether the forge or another device has its candidate, and \
                 only then removes the file. That the ref is at the predecessor again is not enough",
                word.said
            ));
        }
    }
    match repo.outside(&asked.predecessor, &landed_commits(records, asked)?)? {
        None => Ok((lock, tip)),
        Some(why) => Err(format!(
            "another landing on {git_ref} is on record, and this one does not build on it: {why}"
        )),
    }
}

/// The commit that `git_ref` is at here, when a landing moved it there and the forge did not have it when it
/// was last read. An error says that this cannot be told. A commit that a person put there is no landing.
pub(super) fn catch_up(root: &Path, git_ref: &str) -> Result<Option<String>, String> {
    let repo = away::Repo::calm(root)?;
    let Some(tip) = repo.tip_of(git_ref) else {
        return Ok(None);
    };
    let had = repo.forge_had(git_ref, &tip);
    if had == Ok(true) {
        return Ok(None);
    }
    let log = halt::read_log(root).map_err(|error| error.to_string())?;
    let tag = format!("dev-landing:{ACCEPTED}");
    let is_on_record = log.records.iter().any(|(_, _, record)| {
        matches!(record, FlowRecord::Event(event) if event.classified_as.contains(&tag)
            && env_values(event, "ref").contains(&git_ref)
            && env_values(event, "candidate").contains(&tip.as_str()))
    });
    let words = moving::left_for(&moving::place_in(&repo.common), git_ref, None)
        .map_err(|error| format!("the words of earlier moves cannot be read: {error}"))?;
    let is_in_a_word = |word: &moving::Left| word.candidate.as_ref() == Some(&tip);
    if !is_on_record && !words.iter().any(is_in_a_word) {
        return Ok(None);
    }
    had.map(|_| Some(tip))
}

/// The commits that `records` say were landed on the ref of `asked`, here or on another device, but for its
/// own candidate. Nobody follows a move of that one that a stop may have come too late for.
fn landed_commits(
    records: &[(u64, Cid, FlowRecord)],
    asked: &Landing,
) -> Result<BTreeSet<String>, String> {
    let mut commits = BTreeSet::new();
    for (_, cid, record) in records {
        let FlowRecord::Event(event) = record else {
            continue;
        };
        let is = |kind: &str| {
            let tag = format!("dev-landing:{kind}");
            event.classified_as.contains(&tag)
        };
        let named = if is(ACCEPTED) && env_values(event, "ref").contains(&asked.git_ref.as_str()) {
            env_values(event, "candidate")
        } else if asked.git_ref == DEV_REF && is("landed") {
            env_values(event, "commit")
        } else {
            continue;
        };
        if named.is_empty() {
            return Err(format!("the record {cid} of a landing names no commit"));
        }
        if named.contains(&asked.candidate.as_str()) && was_unlocked(event) {
            return Err(format!(
                "{cid} records this candidate as moved when a stop may have come too late"
            ));
        }
        let others = named
            .into_iter()
            .filter(|commit| *commit != asked.candidate);
        commits.extend(others.map(str::to_string));
    }
    Ok(commits)
}

/// Judge the landing `asked` about, and move nothing.
fn admit(root: &Path, asked: &Landing) -> FlowResult<LandingDecision> {
    if asked.away {
        return admit_away(root, asked);
    }
    let facts = Facts::read(root, asked)?;
    let mut log = halt::read_log(&facts.root)?;
    let (decision, _) = facts.judge(asked, &mut log, |log| halt::read_on(&facts.root, log))?;
    Ok(decision)
}

/// [`admit`] without the forge. What a move asks beside the judgement is asked here too, before the checks,
/// which are then not run for nothing, and once more after them. It says what is so now: a record that comes
/// later is seen by the move, which has the log locked.
fn admit_away(root: &Path, asked: &Landing) -> FlowResult<LandingDecision> {
    let mut facts = Facts::without_checks(root, asked)?;
    let served = facts.root.clone();
    let landed = file_in(&served, &asked.predecessor, POLICY_REL);
    let mut log = halt::read_log(&served)?;
    let ask = |fold: &DeviceFold, log: &FlowRecordPrefix| {
        if let Some((_, why)) = switched_off(asked, fold, &landed) {
            return Err(why.concat());
        }
        let repo = away::Repo::calm(&served)?;
        let (_lock, tip) = baseline(&repo, asked, &log.records, None)?;
        match made_before(asked, log, || Some(tip)) {
            Some(done) if done.outcome == Outcome::Refused => Err(done.why.concat()),
            _ => Ok(()),
        }
    };
    let alone = away::Repo::calm(&served).and_then(|repo| {
        let alone = repo.one_at_a_time(&asked.git_ref);
        alone
            .map_err(|error| error.to_string())?
            .ok_or_else(|| ANOTHER_RUNS.to_string())
    });
    let mut stands = match &alone {
        Ok(_) => ask(&facts.fold()?, &log),
        Err(why) => Err(why.clone()),
    };
    if let Err(why) = &stands {
        facts.checks = Some(Err(why.clone()));
    } else {
        facts = Facts::read(&served, asked)?;
        if facts.root != served {
            return Err(store_changed());
        }
    }
    let (mut decision, last) =
        facts.judge(asked, &mut log, |log| halt::read_on(&facts.root, log))?;
    if decision.admit {
        stands = away::gives_no_answer(&served, &asked.git_ref, &stamp(Utc::now()))
            .and_then(|_| ask(&last, &log));
    }
    if let Err(why) = stands {
        decision.admit = false;
        decision.reason = LandingReason::Baseline;
        decision.checks = vec![why];
        decision.relied_on = None;
    }
    Ok(decision)
}

fn move_landing(root: &Path, asked: &Landing) -> FlowResult<Done> {
    let fold = read_fold(root)?;
    let landed = file_in(&fold.root, &asked.predecessor, POLICY_REL);
    if let Some((reason, why)) = switched_off(asked, &fold, &landed) {
        return Ok(Done::refused(reason, why));
    }
    // One landing at a time without the forge. Held until this returns, and taken before anything is written.
    let calm = asked.away.then(|| away::Repo::calm(&fold.root));
    let calm = calm.transpose().map_err(FlowError::Unavailable)?;
    let _alone = if let Some(repo) = &calm {
        let Some(alone) = repo.one_at_a_time(&asked.git_ref)? else {
            return Ok(Done::refused("busy", vec![ANOTHER_RUNS.into()]));
        };
        Some(alone)
    } else {
        None
    };
    // Asked before the checks, which take minutes.
    let mut log = halt::read_log(&fold.root)?;
    let asked_about = log.records.len();
    if let Some(repo) = &calm {
        // A landing that is recorded here passes all of this too, before it is said to be there.
        if let Err(why) = baseline(repo, asked, &log.records, None) {
            return Ok(Done::refused("baseline", vec![why]));
        }
    } else if let Some(done) = made_before(asked, &log, || tip_of(&fold.root, &asked.git_ref)) {
        return Ok(without_words(&fold.root, asked, done));
    }
    let facts = Facts::read(root, asked)?;
    if facts.root != fold.root {
        return Err(store_changed());
    }
    let (decision, _) = facts.judge(asked, &mut log, |log| halt::read_on(&facts.root, log))?;
    if !decision.admit {
        return Ok(Done::not_admitted(decision));
    }
    let mut silence = None;
    if asked.away {
        match away::gives_no_answer(&facts.root, &asked.git_ref, &stamp(Utc::now())) {
            Ok(why) => {
                silence = Some(format!("the forge was asked and gave no answer: {why}"));
            }
            Err(why) => return Ok(Done::refused("baseline", vec![why])),
        }
    }

    let program = match programs::move_program(&facts.root, &asked.predecessor) {
        Ok(program) => program,
        Err(why) => return Ok(Done::refused("move-unavailable", vec![why])),
    };
    // Written before the lock, so that a flooded disk keeps nobody waiting for the log. How long it takes
    // tells whether the disk is free. It is no promise for the move itself, which has its own time limit.
    let place = moving::place(&facts.root);
    let started = Instant::now();
    let written = place.and_then(|place| Word::write(&place, asked.word()));
    let took = started.elapsed();
    let word = match written {
        Ok(word) if took <= DISK_PATIENCE => word,
        Ok(_) => {
            return Ok(Done::refused(
                "disk-busy",
                vec![format!(
                    "the word that the ref is about to move is on disk within {} ms, not {} ms; ask again",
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
    };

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
    let late = || {
        (taken.elapsed() > programs::START_LIMIT).then(|| {
            Done::refused(
                "busy",
                vec!["the last look at the log ends soon enough to start a move; ask again".into()],
            )
        })
    };
    // Held until this returns, so that no other tip of the forge is heard of before the ref has moved.
    let relied = if asked.away {
        if !decision.admit {
            return Ok(Done::not_admitted(decision));
        }
        if let Some((reason, why)) = switched_off(asked, &last, &landed) {
            return Ok(Done::refused(reason, why));
        }
        // Of the records only those that were not asked about before.
        let since = &log.records[asked_about..];
        let relied = away::Repo::brief(&facts.root, taken + programs::START_LIMIT)
            .and_then(|repo| baseline(&repo, asked, since, Some(&word)));
        let relied = match relied {
            Ok(relied) => relied,
            Err(why) => return Ok(Done::refused("baseline", vec![why])),
        };
        if let Some(done) = late() {
            return Ok(done);
        }
        Some(relied)
    } else {
        None
    };
    // Another run may have made this landing while the checks ran here, and the ref may have been taken
    // back since: only the log, with its lock held, tells that from a first landing.
    let tip = || match &relied {
        Some((_, tip)) => Some(tip.clone()),
        None => tip_of(&facts.root, &asked.git_ref),
    };
    let told = |mut done: Done| {
        if matches!(done.outcome, Outcome::Moved | Outcome::AlreadyThere) {
            done.why.extend(silence);
        }
        done
    };
    if let Some(done) = made_before(asked, &log, tip) {
        drop(lock);
        // Without the forge no word was left a moment ago, and one that is there since is not settled here.
        return Ok(if asked.away {
            told(done)
        } else {
            without_words(&facts.root, asked, done)
        });
    }
    if !decision.admit {
        return Ok(Done::not_admitted(decision));
    }
    if let Some((reason, why)) = switched_off(asked, &last, &landed) {
        return Ok(Done::refused(reason, why));
    }
    if let Some(done) = late() {
        return Ok(done);
    }
    let done = move_and_record(&facts.root, &program, asked, decision, word, (lock, taken));
    Ok(told(done))
}

/// `done`, for a landing that is recorded here, once the words of the runs that died over it are gone.
fn without_words(root: &Path, asked: &Landing, mut done: Done) -> Done {
    let gone = plane::flows_path(root)
        .and_then(|log| moving::close(&log, &moving::place(root)?, &asked.word()));
    if let Err(error) = gone {
        done.why.push(word_stays(&error));
    }
    done
}

fn word_stays(error: &std::io::Error) -> String {
    format!("the word that the ref is about to move is still on disk: {error}")
}

/// The answer to a landing that `log` says this device accepted already, with `tip` for where the ref is;
/// `None` when it does not.
fn made_before(
    asked: &Landing,
    log: &FlowRecordPrefix,
    tip: impl FnOnce() -> Option<String>,
) -> Option<Done> {
    let records = log.records.iter().map(|(_, cid, record)| (cid, record));
    let (_, record) = accepted(records, asked)?;
    Some(Done::repeated(asked, record, tip()))
}

/// The part that a signal does not cut short: move the ref with the flow log locked by `lock` since
/// `taken`, and record the landing that `decision` admitted. `word` stays on disk until it is recorded, or
/// known not to have been made.
fn move_and_record(
    root: &Path,
    program: &str,
    asked: &Landing,
    decision: LandingDecision,
    mut word: Word,
    (lock, taken): (Flock, Instant),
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
    word.stay();
    let answer = programs::move_ref(
        root,
        &programs::Move {
            program,
            git_ref: &asked.git_ref,
            predecessor: &asked.predecessor,
            candidate: &asked.candidate,
        },
        taken,
        || held.signal().is_some(),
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
        unlocked: answer.let_go_early,
        locked_ms,
        stopped_by: None,
        decision: None,
    };
    if outcome == Outcome::MoveUnknown && answer.tip.is_none() {
        let tip = tip_of(root, &asked.git_ref);
        done.why.push(where_it_is(asked, tip.as_deref()));
    }
    // How another run moved it, only that run knew, and it may have died before it said so.
    if outcome == Outcome::AlreadyThere && !done.unlocked && !word.alone().unwrap_or(false) {
        done.unlocked = true;
        done.why.push(programs::LEFT_BY_ANOTHER.into());
    }
    let seen = match outcome {
        // A stop may have been recorded while the move still ran.
        Outcome::Moved if done.unlocked => Some("moved-unlocked"),
        Outcome::AlreadyThere if done.unlocked => Some("found-unlocked"),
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
            Ok(cid) => {
                done.recorded = Some(cid.to_string());
                if let Err(error) = plane::flows_path(root).and_then(|log| word.close(&log)) {
                    done.why.push(word_stays(&error));
                }
            }
            Err(error) => done
                .why
                .push(format!("the landing is NOT RECORDED here: {error}")),
        }
    } else if outcome == Outcome::Refused {
        if let Err(error) = word.withdraw() {
            done.why.push(word_stays(&error));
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

/// This device's record that it accepted exactly this landing already. Its permission and offer still stand
/// then, and after a rollback they would land it again with nobody having asked.
///
/// It is read as [`record`] writes it: the tag of that command first, and each word once. A record that says
/// two things about one landing is none.
fn accepted<'a>(
    records: impl IntoIterator<Item = (&'a Cid, &'a FlowRecord)>,
    asked: &Landing,
) -> Option<(&'a Cid, &'a FlowEvent)> {
    let grant = asked.grant.to_string();
    let tag = format!("dev-landing:{ACCEPTED}");
    let same = [
        (MEASURE_SLOT_PREFIX.to_string(), LANDING_MEASURE),
        (REASON_SLOT_PREFIX.to_string(), ACCEPTED),
        (format!("{ENV_SLOT_PREFIX}lander="), &asked.lander),
        (format!("{ENV_SLOT_PREFIX}grant="), &grant),
        (format!("{ENV_SLOT_PREFIX}ref="), &asked.git_ref),
        (format!("{ENV_SLOT_PREFIX}predecessor="), &asked.predecessor),
        (format!("{ENV_SLOT_PREFIX}candidate="), &asked.candidate),
    ];
    let mut events = records
        .into_iter()
        .filter_map(|(cid, record)| match record {
            FlowRecord::Event(event) => Some((cid, event)),
            _ => None,
        });
    events.find(|(_, event)| {
        !is_crossing_envelope(event)
            && folding_devices(event).is_empty()
            && event.classified_as.first() == Some(&tag)
            && same.iter().all(|(prefix, value)| {
                let said = slots(event).filter_map(|slot| slot.strip_prefix(prefix.as_str()));
                said.eq([*value])
            })
    })
}

/// Whether `record` says that the flow log was let go while the move still ran.
fn was_unlocked(record: &FlowEvent) -> bool {
    env_values(record, "seen")
        .iter()
        .any(|seen| seen.ends_with("-unlocked"))
}

/// Record the landing on this device: whose it is, what it relied on, and whether the move was made
/// or found made. One that is there already is that record: a try that failed may have written it.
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
    let records = store.records()?;
    if let Some((cid, _)) = accepted(records.iter().map(|(cid, record)| (cid, record)), asked) {
        return Ok(*cid);
    }
    env.push(("dseq".into(), next_dseq(&records).to_string()));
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

    /// Not a test: the process that [`stopped_move`] stops. A signal is for a whole process,
    /// and here that would be every test.
    #[test]
    #[ignore = "another test starts it in a process of its own"]
    fn a_move_to_be_stopped() {
        let root = PathBuf::from(std::env::var(STAND_IN).expect("the directory of the stand-in"));
        let asked = landing("refs/trial/dev");
        let decision = admitted(&asked);
        let log = File::open(plane::flows_path(&root).unwrap()).unwrap();
        let Ok(lock) = Flock::exclusive_within(log, LOCK_PATIENCE, LOCK_POLL).unwrap() else {
            panic!("the log is free");
        };
        let program = root.join("move.sh").display().to_string();
        let word = Word::write(&root.join("words"), asked.word()).unwrap();
        let held = (lock, Instant::now());
        let done = move_and_record(&root, &program, &asked, decision, word, held);
        std::fs::write(root.join("done.json"), serde_json::to_vec(&done).unwrap()).unwrap();
        std::process::exit(done.exit().into());
    }

    /// Start [`a_move_to_be_stopped`] in `root` with `script` for the move, which writes `ready` when it may
    /// be stopped. `signal` goes to the whole process group, as a key typed at a terminal sends it. The
    /// answer, and the exit.
    fn stopped_move(
        root: &Path,
        script: &str,
        signal: rustix::process::Signal,
    ) -> (serde_json::Value, Option<i32>) {
        use rustix::process::{kill_process_group, Pid};
        use std::os::unix::process::CommandExt;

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
        write("move.sh", &format!("cd \"${{0%/*}}\"; {script}\n"));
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
        while !root.join("ready").exists() {
            assert!(started.elapsed() < Duration::from_secs(60), "never ready");
            assert_eq!(child.try_wait().unwrap(), None, "ended before the move");
            std::thread::sleep(Duration::from_millis(10));
        }
        let group = Pid::from_raw(child.id().try_into().unwrap()).unwrap();
        kill_process_group(group, signal).unwrap();
        let ended = child.wait().unwrap();
        let done = std::fs::read(root.join("done.json")).unwrap();
        (serde_json::from_slice(&done).unwrap(), ended.code())
    }

    fn recorded(root: &Path) -> bool {
        let log = halt::read_log(root).unwrap();
        let records = log.records.iter().map(|(_, cid, record)| (cid, record));
        accepted(records, &landing("refs/trial/dev")).is_some()
    }

    /// How many words of a move are left in `root`.
    fn words(root: &Path) -> usize {
        std::fs::read_dir(root.join("words")).unwrap().count()
    }

    /// The stand-in for the move has moved the ref by then, so it finishes and answers a second later.
    #[test]
    fn a_move_that_is_stopped_is_waited_for_and_recorded() {
        use rustix::process::Signal;
        for (signal, name, exit) in [
            (Signal::HUP, "SIGHUP", 129),
            (Signal::INT, "SIGINT", 130),
            (Signal::QUIT, "SIGQUIT", 131),
            (Signal::TERM, "SIGTERM", 143),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let committed = r#"trap '' TERM; : > ready; sleep 1; echo '{"state":"moved"}'"#;
            let (done, code) = stopped_move(dir.path(), committed, signal);
            assert_eq!(
                code,
                Some(exit),
                "{name} is held until the move has answered"
            );
            assert_eq!(done["outcome"], "moved", "{done}");
            assert_eq!(done["stoppedBy"], name);
            assert!(recorded(dir.path()), "{done}");
            assert_eq!(words(dir.path()), 0, "a recorded landing leaves no word");
        }
    }

    /// Only the run that moved the ref knew whether the log was still held, and here it left no more than its
    /// word.
    #[test]
    fn a_landing_that_a_dead_run_made_is_not_recorded_as_a_clean_one() {
        let found = r#"trap '' TERM; : > ready; sleep 1; echo '{"state":"already-there"}'"#;
        let died =
            format!("for own in words/*.json; do cp \"$own\" words/dead.json; done; {found}");
        for (script, unlocked) in [(found, false), (died.as_str(), true)] {
            let dir = tempfile::tempdir().unwrap();
            let (done, _) = stopped_move(dir.path(), script, rustix::process::Signal::INT);
            assert_eq!(done["outcome"], "already-there", "{done}");
            assert_eq!(done["unlocked"] == true, unlocked, "{done}");
            let log = halt::read_log(dir.path()).unwrap();
            let records = log.records.iter().map(|(_, cid, record)| (cid, record));
            let (_, record) = accepted(records, &landing("refs/trial/dev")).unwrap();
            assert_eq!(was_unlocked(record), unlocked);
            assert_eq!(words(dir.path()), 0, "the record says it now");
        }
    }

    /// One that has not committed yet is told at once, and moves nothing. Left alone, this one would move.
    #[test]
    fn a_stop_is_passed_on_to_a_move_that_has_not_committed() {
        let dir = tempfile::tempdir().unwrap();
        let waits = r#"said() { echo "{\"state\":\"$1\"}"; exit $2; }
            trap 'said refused 3' TERM
            : > ready
            for _ in 1 2 3 4 5; do sleep 0.5; done
            said moved 0"#;
        let (done, code) = stopped_move(dir.path(), waits, rustix::process::Signal::INT);
        assert_eq!(done["outcome"], "refused", "{done}");
        assert_eq!((code, &done["stoppedBy"]), (Some(130), &json!("SIGINT")));
        assert!(!recorded(dir.path()));
        assert_eq!(words(dir.path()), 0, "nothing moved, so there is no word");
    }

    /// One that is stopped before it can answer leaves its outcome open, and the answer says where the ref
    /// is.
    #[test]
    fn a_move_that_ends_without_an_answer_leaves_word_where_the_ref_is() {
        let silent = r#": > ready; sleep 2; echo '{"state":"moved"}'"#;
        let int = rustix::process::Signal::INT;
        let says = |done: &serde_json::Value, what: &str| {
            assert!(done["why"].to_string().contains(what), "{what}: {done}");
        };
        let dir = tempfile::tempdir().unwrap();
        let (done, code) = stopped_move(dir.path(), silent, int);
        assert_eq!(done["outcome"], "move-unknown", "{done}");
        assert_eq!(code, Some(130));
        says(&done, "refs/trial/dev could not be read here");
        assert!(!recorded(dir.path()));
        assert_eq!(words(dir.path()), 1, "the ref may have moved");

        let asked = landing("refs/trial/dev");
        for (tip, what) in [
            (&asked.predecessor, "here now, the predecessor"),
            (&asked.candidate, "here now, the candidate"),
            (&"c".repeat(40), "neither of the two"),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let made = build_command("git", &["init", "-q"], dir.path(), &[]).status();
            assert!(made.unwrap().success());
            let file = dir.path().join(".git/refs/trial/dev");
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, format!("{tip}\n")).unwrap();
            let (done, _) = stopped_move(dir.path(), silent, int);
            assert_eq!(done["outcome"], "move-unknown");
            says(&done, &format!("refs/trial/dev is at {tip}"));
            says(&done, what);
        }
    }

    fn admitted(asked: &Landing) -> LandingDecision {
        LandingDecision {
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
        }
    }

    /// A move asks this again once it holds the log, of what was written since it first asked.
    #[test]
    fn a_landing_that_another_run_made_meanwhile_is_seen_in_the_log() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join(".epr-meta")).unwrap();
        std::fs::write(
            root.join(".epr-meta/repository.yaml"),
            "version: 1\nagent: repo:fixture\n",
        )
        .unwrap();
        let asked = landing("refs/trial/dev");
        let mut log = halt::read_log(root).unwrap();
        let tip = || tip_of(root, &asked.git_ref);
        assert!(made_before(&asked, &log, tip).is_none());
        record(root, &asked, &admitted(&asked), "moved").unwrap();
        halt::read_on(root, &mut log).unwrap();
        // The ref is not at the candidate here, as after a move that was taken back.
        let done = made_before(&asked, &log, tip).unwrap();
        assert_eq!(done.outcome, Outcome::Refused);
        assert_eq!(done.reason.as_deref(), Some("landed-before"));
    }

    /// The first try may have written its record and failed after that.
    #[test]
    fn a_landing_recorded_twice_is_one_record() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join(".epr-meta")).unwrap();
        std::fs::write(
            root.join(".epr-meta/repository.yaml"),
            "version: 1\nagent: repo:fixture\n",
        )
        .unwrap();
        let count = || halt::read_log(root).unwrap().records.len();
        let note = |asked: &Landing| record(root, asked, &admitted(asked), "moved").unwrap();
        let first = note(&landing("refs/trial/dev"));
        assert_eq!(note(&landing("refs/trial/dev")), first);
        assert_eq!(count(), 1);
        // Another landing has a record of its own.
        assert_ne!(note(&landing("refs/trial/other")), first);
        assert_eq!(count(), 2);
    }

    #[test]
    fn a_landing_stands_with_the_mode_the_judgement_and_the_ref_in_place() {
        let asked = landing(DEV_REF);
        let candidate = Some(asked.candidate.as_str());
        let stands = Stands::of(&asked, None, &admitted(&asked), false, candidate);
        assert_eq!(
            serde_json::to_value(&stands).unwrap(),
            json!({"stands": true})
        );
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("policy.json");
        std::fs::write(&file, ON).unwrap();
        let fold = fold_with(dir.path(), Some(file.clone()));
        let on: PolicyBytes = Ok(ON.to_vec());
        assert_eq!(switched_off(&asked, &fold, &on), None);
        std::fs::write(&file, "{}").unwrap();
        let off = switched_off(&asked, &fold, &on);
        assert_eq!(switched_off(&landing("refs/trial/dev"), &fold, &on), None);

        let mut refused = admitted(&asked);
        refused.admit = false;
        refused.reason = super::super::LandingReason::LandingHalted;
        refused.checks = vec!["a stop".into()];
        for (off, decision, unlocked, tip, reason, why) in [
            (off, &refused, true, None, "switched-off", "mode is not"),
            (None, &refused, true, None, "landing-halted", "a stop"),
            (
                None,
                &admitted(&asked),
                true,
                candidate,
                "moved-unlocked",
                "let go before the move had ended",
            ),
            (
                None,
                &admitted(&asked),
                false,
                Some(asked.predecessor.as_str()),
                "ref-moved",
                "the predecessor",
            ),
            (
                None,
                &admitted(&asked),
                false,
                None,
                "ref-moved",
                "could not be read",
            ),
        ] {
            let stands = Stands::of(&asked, off, decision, unlocked, tip);
            let said = serde_json::to_value(&stands).unwrap();
            assert_eq!(
                (&said["stands"], &said["reason"]),
                (&json!(false), &json!(reason))
            );
            assert!(said["why"][0].as_str().unwrap().contains(why), "{said}");
            assert!(stands
                .text()
                .starts_with(&format!("does not stand: {reason}")));
        }
    }

    fn landing(git_ref: &str) -> Landing {
        Landing {
            lander: "did:key:zLander".into(),
            grant: elohim_epr_rea::atom_cid(&"grant".to_string()).unwrap(),
            git_ref: git_ref.into(),
            predecessor: "a".repeat(40),
            candidate: "b".repeat(40),
            away: false,
        }
    }

    /// A served checkout with a forge beside it, one commit on it, and that commit's child.
    fn away_world() -> (tempfile::TempDir, PathBuf, Landing) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("here");
        std::fs::create_dir_all(root.join(".epr-meta")).unwrap();
        std::fs::write(
            root.join(".epr-meta/repository.yaml"),
            "version: 1\nagent: repo:fixture\n",
        )
        .unwrap();
        run_git(&root, &["init", "-q", "--bare", "../forge.git"]);
        run_git(&root, &["init", "-q"]);
        let forge = dir.path().join("forge.git").display().to_string();
        run_git(&root, &["remote", "add", "origin", &forge]);
        let predecessor = child_of(&root, &[], "one");
        let candidate = child_of(&root, &[&predecessor], "two");
        let asked = Landing {
            predecessor,
            candidate,
            away: true,
            ..landing("refs/trial/dev")
        };
        run_git(&root, &["update-ref", &asked.git_ref, &asked.predecessor]);
        run_git(&root, &["push", "-q", "origin", &asked.git_ref]);
        away::read_forge(&root, &asked.git_ref, "now").unwrap();
        (dir, root, asked)
    }

    fn run_git(root: &Path, args: &[&str]) -> String {
        let who = ["-c", "user.name=a", "-c", "user.email=a@example.org"];
        let args: Vec<&str> = who.iter().chain(args).copied().collect();
        let output = build_command("git", &args, root, &[]).output().unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap().trim().into()
    }

    fn child_of(root: &Path, parents: &[&str], text: &str) -> String {
        let tree = run_git(root, &["write-tree"]);
        let mut args = vec!["commit-tree", &tree, "-m", text];
        args.extend(parents.iter().flat_map(|parent| ["-p", parent]));
        run_git(root, &args)
    }

    #[test]
    fn without_the_forge_nothing_may_be_unsettled_here() {
        let (_dir, root, asked) = away_world();
        let ask = |asked: &Landing, own: Option<&Word>| {
            let log = halt::read_log(&root).unwrap();
            let repo = away::Repo::calm(&root).unwrap();
            baseline(&repo, asked, &log.records, own).map(drop)
        };
        let no = |asked: &Landing, what: &str| {
            let why = ask(asked, None).unwrap_err();
            assert!(why.contains(what), "{what}: {why}");
        };
        ask(&asked, None).unwrap();
        // A word of its own is no matter, and one of another run is, of the same landing too.
        let place = moving::place(&root).unwrap();
        let own = Word::write(&place, asked.word()).unwrap();
        ask(&asked, Some(&own)).unwrap();
        no(&asked, "left no record");
        drop(own);
        // The ref at the candidate, as after a run that was recorded. Anywhere else is a no.
        run_git(&root, &["update-ref", &asked.git_ref, &asked.candidate]);
        ask(&asked, None).unwrap();
        let aside = child_of(&root, &[&asked.predecessor], "aside");
        run_git(&root, &["update-ref", &asked.git_ref, &aside]);
        no(&asked, "neither of the two");
        run_git(&root, &["update-ref", &asked.git_ref, &asked.candidate]);
        // Its own record does not stand in its way. The next landing waits for the forge.
        record(&root, &asked, &admitted(&asked), "moved").unwrap();
        ask(&asked, None).unwrap();
        let next = Landing {
            predecessor: asked.candidate.clone(),
            candidate: child_of(&root, &[&asked.candidate], "three"),
            away: true,
            ..landing(&asked.git_ref)
        };
        no(&next, "waits until the forge has it");
        // A landing of another line, under whatever permission it was made.
        let other = Landing {
            candidate: aside,
            predecessor: asked.predecessor.clone(),
            ..landing(&asked.git_ref)
        };
        record(&root, &other, &admitted(&other), "moved").unwrap();
        no(&asked, "does not build on it");
    }

    /// Once the forge has what the word was to land. Anything else that a word names still stops.
    #[test]
    fn a_word_is_over_when_the_predecessor_has_its_candidate() {
        let (_dir, root, asked) = away_world();
        let next = Landing {
            predecessor: asked.candidate.clone(),
            candidate: child_of(&root, &[&asked.candidate], "three"),
            away: true,
            ..landing(&asked.git_ref)
        };
        run_git(&root, &["update-ref", &asked.git_ref, &asked.candidate]);
        run_git(&root, &["push", "-q", "origin", &asked.git_ref]);
        away::read_forge(&root, &asked.git_ref, "later").unwrap();
        let ask = || {
            let repo = away::Repo::calm(&root).unwrap();
            baseline(&repo, &next, &[], None).map(drop)
        };
        let place = moving::place(&root).unwrap();
        let over = Word::write(&place, asked.word()).unwrap();
        ask().unwrap();
        let aside = child_of(&root, &[&asked.predecessor], "aside");
        for candidate in [
            json!(aside),
            json!(next.candidate),
            json!("0".repeat(40)),
            json!(asked.candidate[..12]),
            json!(null),
        ] {
            let mut word = asked.word();
            word["candidate"] = candidate.clone();
            let word = Word::write(&place, word).unwrap();
            let why = ask().expect_err(&candidate.to_string());
            assert!(why.contains("left no record"), "{candidate}: {why}");
            drop(word);
        }
        ask().unwrap();
        drop(over);
    }

    #[test]
    fn a_landing_that_the_forge_lacks_is_owed_to_it() {
        let (_dir, root, asked) = away_world();
        let owed = || catch_up(&root, &asked.git_ref);
        let to = |commit: &str| run_git(&root, &["update-ref", &asked.git_ref, commit]);
        assert_eq!(owed(), Ok(None), "the forge has it");
        to(&asked.candidate);
        assert_eq!(owed(), Ok(None), "no landing put it there");
        let word = Word::write(&moving::place(&root).unwrap(), asked.word()).unwrap();
        assert_eq!(owed(), Ok(Some(asked.candidate.clone())), "left no record");
        drop(word);
        record(&root, &asked, &admitted(&asked), "moved").unwrap();
        assert_eq!(owed(), Ok(Some(asked.candidate.clone())));
        assert_eq!(catch_up(&root, "refs/trial/other"), Ok(None));
        to(&asked.predecessor);
        assert_eq!(owed(), Ok(None), "it was taken back");
        to(&asked.candidate);
        run_git(&root, &["push", "-q", "origin", &asked.git_ref]);
        assert_eq!(owed(), Ok(Some(asked.candidate.clone())), "not read yet");
        away::read_forge(&root, &asked.git_ref, "later").unwrap();
        assert_eq!(owed(), Ok(None));
        std::fs::remove_dir_all(root.join(".git/landing/forge-tips")).unwrap();
        assert!(owed().unwrap_err().contains("not read the forge's tip"));
    }

    /// What it says of the candidate counts under another permission too.
    #[test]
    fn nobody_follows_a_move_that_a_stop_may_have_come_too_late_for() {
        let (_dir, root, asked) = away_world();
        let theirs = Landing {
            grant: elohim_epr_rea::atom_cid(&"another".to_string()).unwrap(),
            predecessor: asked.predecessor.clone(),
            candidate: asked.candidate.clone(),
            ..landing(&asked.git_ref)
        };
        record(&root, &theirs, &admitted(&theirs), "moved-unlocked").unwrap();
        let log = halt::read_log(&root).unwrap();
        let repo = away::Repo::calm(&root).unwrap();
        let why = baseline(&repo, &asked, &log.records, None).err().unwrap();
        assert!(why.contains("too late"), "{why}");
        // What was asked about before the lock is not asked again.
        assert!(baseline(&repo, &asked, &log.records[1..], None).is_ok());
        // A trial says nothing about dev.
        let dev = Landing {
            away: true,
            ..landing(DEV_REF)
        };
        assert_eq!(landed_commits(&log.records, &dev), Ok(BTreeSet::new()));
    }

    const ON: &[u8] = br#"{"berth":{"landing":{"mode":"on"}}}"#;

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
        // What the commit holds counts, and not what a replace ref shows in its place.
        let on = head();
        std::fs::write(&file, "{}").unwrap();
        git(&["commit", "-q", "-a", "-m", "off"]);
        let off = head();
        git(&["replace", &off, &on]);
        assert_eq!(file_in(root, &off, POLICY_REL).unwrap(), b"{}");
        std::fs::write(&file, ON).unwrap();
        assert_eq!(tip_of(root, "refs/trial/none"), None);
        assert_eq!(
            loaded_policy(&fold_with(root, Some(file.clone()))).unwrap(),
            ON
        );
        assert!(loaded_policy(&fold_with(root, None)).is_err());
        std::fs::remove_file(&file).unwrap();
        assert!(loaded_policy(&fold_with(root, Some(file))).is_err());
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
        let before = |record: &FlowRecord| accepted([(&asked.grant, record)], &asked).is_some();
        assert!(before(&event(ACCEPTED, &asked, &[])));
        assert!(!before(&event(LANDING_OFFER_KIND, &asked, &[])));
        assert!(!before(&event(ACCEPTED, &asked, &["via:did:key:zOther"])));
        assert!(!before(&event(ACCEPTED, &landing("refs/trial/other"), &[])));
        // A record that another command wrote, and ones that say two things.
        let mut noted = event(ACCEPTED, &asked, &[]);
        let FlowRecord::Event(tagged) = &mut noted else {
            unreachable!("landing_event makes an event");
        };
        tagged.classified_as[0] = "run:observation".into();
        assert!(!before(&noted));
        for more in ["reason:landed", "measure:other@1", "env:candidate=other"] {
            assert!(!before(&event(ACCEPTED, &asked, &[more])), "{more}");
        }
        // What stands in the place of the subject is no slot.
        let mut early = event(ACCEPTED, &asked, &[]);
        let FlowRecord::Event(moved) = &mut early else {
            unreachable!("landing_event makes an event");
        };
        moved.classified_as.remove(1);
        assert!(!before(&early));
        for (seen, unlocked) in [
            ("moved", false),
            ("found", false),
            ("moved-unlocked", true),
            ("found-unlocked", true),
        ] {
            let record = event(ACCEPTED, &asked, &[&format!("env:seen={seen}")]);
            let (_, record) = accepted([(&asked.grant, &record)], &asked).unwrap();
            let there = Done::repeated(&asked, record, Some(asked.candidate.clone()));
            assert_eq!(there.outcome, Outcome::AlreadyThere);
            let said = serde_json::to_value(&there).unwrap();
            assert_eq!(said["unlocked"] == true, unlocked, "{said}");
            assert_eq!(
                said["why"].to_string().contains("let go before"),
                unlocked,
                "{said}"
            );
        }
        let record = event(ACCEPTED, &asked, &[]);
        let (_, record) = accepted([(&asked.grant, &record)], &asked).unwrap();
        for tip in [Some(asked.predecessor.clone()), None] {
            let again = Done::repeated(&asked, record, tip);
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
        assert!(!parsed.away && !Landing::parse_away(&whole).unwrap().away);
        for at in (0..=whole.len()).step_by(2) {
            let mut away = whole.clone();
            away.insert(at, "--forge-away".into());
            assert!(Landing::parse_away(&away).unwrap().away);
            assert!(Landing::parse(&away).is_err(), "stands does not take it");
            away.insert(at, "--forge-away".into());
            assert!(Landing::parse_away(&away).is_err(), "twice");
        }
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
