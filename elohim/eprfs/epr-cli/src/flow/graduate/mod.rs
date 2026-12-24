//! `epr flow graduate`: widen the reach of one result that enough independent people reproduced.
//!
//! Its contract names three steps. `propose` is here: it judges the evidence and builds a private
//! bundle and a decision, which confer nothing. `witness` and `mint` are not built. No reader yet
//! supplies whole evidence or whole identities, so the command answers `unmeasured`; the judgement
//! itself is exercised by fixture people in `tests`.
//!
//! This is not `epr flow memory graduate`, which rehearses a memory contribution.

use std::collections::BTreeSet;
use std::process::ExitCode;

use elohim_epr::Reach;
use elohim_epr_rea::standing::Signer;
use eprfs_core::{AdoptedHead, BlobCid, DerivationKey, MethodDescriptor};
use rand_core::{OsRng, RngCore};
use serde_json::{json, Value};

use self::evidence::{
    Actor, Declaration, Evidence, EvidenceReader, GraduationPolicy, IdentityReader, KeyTies,
    Members, Membership, Reading, ResultRecord, RootKeys, Sought, WitnessPolicy,
};
use self::propose::{propose, Moment, Proposal};
use self::refusal::{Halt, Refusal, Short};
use self::request::{ActionHash, Request};
use super::{FlowError, FlowResult};

pub mod evidence;
pub mod frame;
mod people;
pub mod propose;
mod records;
pub mod refusal;
pub mod request;
#[cfg(test)]
mod tests;

/// The exit code of a refusal, as in `epr flow station check`.
pub const EXIT_REFUSED: u8 = 3;
/// The exit code of `unmeasured`: nothing was judged, and nothing is known to be wrong.
pub const EXIT_UNMEASURED: u8 = 4;

pub const USAGE: &str = "epr flow graduate propose --result-action <uhCkk…> --method <cid> --input-form projected|raw --input <cid> --output <cid> --target-reach trusted|familiar|community|public|commons [--json] [--root DIR]";

/// Where a proposal is kept: the space's own store, at the space's reach.
pub trait ProposalStore {
    /// Keep both frames, or neither.
    fn keep(&mut self, proposal: &Proposal) -> Result<(), String>;
}

/// Judge `request`, and keep the proposal when there is one. The only call to `store`.
pub fn propose_and_keep(
    request: &Request,
    evidence: &dyn EvidenceReader,
    identities: &dyn IdentityReader,
    moment: &Moment,
    store: &mut dyn ProposalStore,
) -> Result<Proposal, Halt> {
    let proposal = propose(request, evidence, identities, moment)?;
    store.keep(&proposal).map_err(Halt::Fault)?;
    Ok(proposal)
}

/// Run the command. `args` is what follows the shared flags.
pub(super) fn run(args: &[String], json: bool) -> FlowResult<ExitCode> {
    match args.split_first() {
        Some((step, fields)) if step == "propose" => run_propose(fields, json),
        Some((step, _)) if step == "witness" || step == "mint" => Err(FlowError::InvalidArguments(
            format!("graduate {step} is not built yet; only `propose` is"),
        )),
        _ => Err(FlowError::InvalidArguments(format!("usage: {USAGE}"))),
    }
}

fn run_propose(fields: &[String], json: bool) -> FlowResult<ExitCode> {
    let mut salt = [0u8; 32];
    OsRng.fill_bytes(&mut salt);
    let moment = Moment {
        read_at: u64::try_from(chrono::Utc::now().timestamp()).unwrap_or_default(),
        salt,
    };
    let answer = Request::from_args(fields)
        .map_err(|first| Halt::Refused {
            first,
            also: Vec::new(),
        })
        .and_then(|request| {
            propose_and_keep(&request, &NoReader, &NoReader, &moment, &mut NoStore)
        });
    let code = match &answer {
        Ok(_) => ExitCode::SUCCESS,
        Err(Halt::Refused { .. }) => ExitCode::from(EXIT_REFUSED),
        Err(Halt::Unmeasured(_)) => ExitCode::from(EXIT_UNMEASURED),
        Err(Halt::Fault(_)) => ExitCode::FAILURE,
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&as_json(&answer))?);
    } else {
        println!("{}", as_text(&answer));
    }
    Ok(code)
}

fn as_json(answer: &Result<Proposal, Halt>) -> Value {
    let refusal = |refusal: &Refusal| {
        json!({
            "code": refusal.code.as_str(),
            "at": refusal.at,
            "cure": refusal.cure,
        })
    };
    match answer {
        Ok(proposal) => json!({
            "answer": "proposed",
            "decision": proposal.decision_cid,
            "bundle": proposal.bundle_cid,
            "observedK": proposal.bundle.observed_k,
            "mintBy": proposal.decision.mint_by,
        }),
        Err(Halt::Refused { first, also }) => json!({
            "answer": "refused",
            "first": refusal(first),
            "also": also.iter().map(refusal).collect::<Vec<_>>(),
        }),
        Err(Halt::Unmeasured(short)) => json!({
            "answer": "unmeasured",
            "source": short.source,
            "why": short.why,
        }),
        Err(Halt::Fault(why)) => json!({ "answer": "fault", "why": why }),
    }
}

fn as_text(answer: &Result<Proposal, Halt>) -> String {
    match answer {
        Ok(proposal) => format!(
            "proposed: decision {} over bundle {}; {} independent reproduction(s); it confers nothing until it is witnessed and minted",
            proposal.decision_cid, proposal.bundle_cid, proposal.bundle.observed_k
        ),
        Err(Halt::Refused { first, also }) => {
            let mut lines = vec![format!("refused: {first}")];
            lines.extend(also.iter().map(|refusal| format!("  also {refusal}")));
            lines.join("\n")
        }
        Err(Halt::Unmeasured(short)) => format!(
            "unmeasured: {}: {}; nothing was written",
            short.source, short.why
        ),
        Err(Halt::Fault(why)) => format!("fault: {why}; nothing was written"),
    }
}

/// The readers this program has: none. Every answer is short, so nothing is ever concluded.
struct NoReader;

fn unread<T>(what: &str) -> Reading<T> {
    Reading::Short(Short::new(
        what,
        "this program has no reader yet that reads it whole",
    ))
}

impl EvidenceReader for NoReader {
    fn actor(&self) -> Reading<Actor> {
        unread("the acting session")
    }

    fn result(&self, _action: &ActionHash) -> Reading<Sought<ResultRecord>> {
        unread("the result's record")
    }

    fn declaration(&self, _action: &ActionHash) -> Reading<Sought<Declaration>> {
        unread("the declaration")
    }

    fn graduation_policy(&self, _action: &ActionHash) -> Reading<Sought<GraduationPolicy>> {
        unread("the graduation policy")
    }

    fn witness_policy(&self, _action: &ActionHash) -> Reading<Sought<WitnessPolicy>> {
        unread("the witness policy")
    }

    fn live_graduations(&self, _request: &Request) -> Reading<Vec<Reach>> {
        unread("the result's graduations")
    }

    fn stewards(&self, _space: &ActionHash) -> Reading<BTreeSet<ActionHash>> {
        unread("the space's stewards")
    }

    fn method(&self, _method: &BlobCid) -> Reading<Sought<MethodDescriptor>> {
        unread("the method descriptor")
    }

    fn evidence(&self, _sources: &[String], _derivation: &DerivationKey) -> Reading<Evidence> {
        unread("the space's evidence sources")
    }

    fn membership(&self, _space: &ActionHash, _member: &ActionHash) -> Reading<Membership> {
        unread("the space's memberships")
    }

    fn adopted_head(&self, _channel: &str) -> Reading<Option<AdoptedHead>> {
        unread("the release channel's adopted head")
    }
}

impl IdentityReader for NoReader {
    fn roots_of(&self, _key: &Signer) -> Reading<KeyTies> {
        unread("a key's identities")
    }

    fn keys_of(&self, _root: &ActionHash) -> Reading<RootKeys> {
        unread("an identity's keys")
    }

    fn members_of(&self, _root: &ActionHash) -> Reading<Option<Members>> {
        unread("a collective's members")
    }
}

/// No store at a space's reach exists yet (the contract's §10).
struct NoStore;

impl ProposalStore for NoStore {
    fn keep(&mut self, _proposal: &Proposal) -> Result<(), String> {
        Err("there is no store yet to keep a proposal at the space's reach".to_string())
    }
}
