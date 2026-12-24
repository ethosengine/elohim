//! `epr flow graduate`: widen the reach of one result that enough independent people reproduced.
//!
//! Its contract names three steps. `propose` judges the evidence and builds a private bundle and a
//! decision. `witness` judges it again with its own readers and signs that decision. Both confer
//! nothing. `mint` is refused on every network, because no graduation counts yet. No reader
//! supplies whole evidence or whole identities, so the commands `propose` and `witness` answer
//! `unmeasured`; the judgement itself is exercised by fixture people in `tests`.
//!
//! This is not `epr flow memory graduate`, which rehearses a memory contribution.

use std::collections::BTreeSet;
use std::process::ExitCode;

use base64::Engine;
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
use self::shown::{few, printed_json};
use self::witness::Statement;
use super::{FlowError, FlowResult};

pub mod account;
pub mod evidence;
pub mod frame;
mod location;
pub mod mint;
mod people;
pub mod propose;
mod records;
pub mod refusal;
pub mod request;
pub mod shown;
#[cfg(test)]
mod tests;
pub mod witness;

/// The exit code of a refusal, as in `epr flow station check`.
pub const EXIT_REFUSED: u8 = 3;
/// The exit code of `unmeasured`: nothing was judged, and nothing is known to be wrong.
pub const EXIT_UNMEASURED: u8 = 4;

pub const USAGE: &str = "epr flow graduate propose --result-action <uhCkk…> --method <cid> --input-form projected|raw --input <cid> --output <cid> --target-reach trusted|familiar|community|public|commons [--json] [--root DIR] | witness --decision <cid> [--json] | mint --decision <cid> [--json]";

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
    store.keep(&proposal).map_err(Halt::fault)?;
    Ok(proposal)
}

/// Run the command. `args` is what follows the shared flags.
pub(super) fn run(args: &[String], json: bool) -> FlowResult<ExitCode> {
    match args
        .split_first()
        .map(|(step, fields)| (step.as_str(), fields))
    {
        Some(("propose", fields)) => Ok(print(&run_propose(fields), json)),
        Some(("witness", fields)) => Ok(print(&run_witness(fields), json)),
        Some(("mint", fields)) => Ok(print(&run_mint(fields), json)),
        _ => Err(FlowError::InvalidArguments(format!("usage: {USAGE}"))),
    }
}

/// Whole seconds since 1970, UTC.
fn now() -> u64 {
    u64::try_from(chrono::Utc::now().timestamp()).unwrap_or_default()
}

fn run_propose(fields: &[String]) -> Result<Proposal, Halt> {
    let mut salt = [0u8; 32];
    OsRng.fill_bytes(&mut salt);
    let moment = Moment {
        read_at: now(),
        salt,
    };
    let request = Request::from_args(fields)?;
    propose_and_keep(&request, &NoReader, &NoReader, &moment, &mut NoStore)
}

/// This program has no reader for a decision and no way to the agent key of a witness.
fn run_witness(fields: &[String]) -> Result<Statement, Halt> {
    let cid = request::decision_from_args(fields)?;
    let short = Short::new(
        cid.to_string(),
        "this program has no reader yet that reads it whole",
    );
    Err(Halt::Unmeasured(short))
}

fn run_mint(fields: &[String]) -> Result<Statement, Halt> {
    request::decision_from_args(fields)?;
    Err(mint::not_activated().into())
}

/// What a step answers when nothing stops it, in both forms.
trait Answer {
    fn json(&self) -> Value;
    fn lines(&self) -> Vec<String>;
}

impl Answer for Proposal {
    fn json(&self) -> Value {
        json!({
            "answer": "proposed",
            "decision": self.decision_cid,
            "bundle": self.bundle_cid,
            "observedK": self.bundle.observed_k,
            "mintBy": self.decision.mint_by,
            "account": self.account,
        })
    }

    fn lines(&self) -> Vec<String> {
        let mut lines = vec![format!(
            "proposed: decision {} over bundle {}; {} independent reproduction(s); it confers nothing until it is witnessed and minted",
            self.decision_cid, self.bundle_cid, self.bundle.observed_k
        )];
        lines.extend(self.account.lines());
        lines
    }
}

impl Answer for Statement {
    fn json(&self) -> Value {
        let signature = base64::engine::general_purpose::STANDARD.encode(self.signature);
        json!({
            "answer": "witnessed",
            "decision": self.decision,
            "signer": self.signer,
            "signature": signature,
        })
    }

    fn lines(&self) -> Vec<String> {
        vec![format!(
            "witnessed: decision {} by {}; it confers nothing until a quorum signs and it is minted",
            self.decision, self.signer
        )]
    }
}

fn print<T: Answer>(answer: &Result<T, Halt>, json: bool) -> ExitCode {
    if json {
        println!("{}", printed_json(&as_json(answer)));
    } else {
        println!("{}", as_text(answer));
    }
    ExitCode::from(exit_code(answer))
}

fn exit_code<T>(answer: &Result<T, Halt>) -> u8 {
    match answer {
        Ok(_) => 0,
        Err(Halt::Refused(_)) => EXIT_REFUSED,
        Err(Halt::Unmeasured(_)) => EXIT_UNMEASURED,
        Err(Halt::Fault(_)) => 1,
    }
}

fn as_json<T: Answer>(answer: &Result<T, Halt>) -> Value {
    let refusal = |refusal: &Refusal| {
        json!({
            "code": refusal.code.as_str(),
            "at": refusal.at,
            "cure": refusal.cure,
        })
    };
    let short = |short: &Short| json!({ "source": short.source, "why": short.why });
    match answer {
        Ok(done) => done.json(),
        Err(Halt::Refused(refused)) => json!({
            "answer": "refused",
            "first": refusal(&refused.first),
            "also": refused.also.iter().map(refusal).collect::<Vec<_>>(),
            "short": refused.short.as_ref().map(short),
            "account": refused.account,
        }),
        Err(Halt::Unmeasured(read)) => json!({
            "answer": "unmeasured",
            "source": read.source,
            "why": read.why,
        }),
        Err(Halt::Fault(why)) => json!({ "answer": "fault", "why": why }),
    }
}

/// The answer in lines. A long list is cut with a count; the JSON answer holds the whole of it.
fn as_text<T: Answer>(answer: &Result<T, Halt>) -> String {
    let mut lines = Vec::new();
    match answer {
        Ok(done) => lines = done.lines(),
        Err(Halt::Refused(refused)) => {
            lines.push(format!("refused: {}", refused.first));
            lines.extend(few(refused.also.iter().map(|one| format!("also {one}"))));
            lines.extend(refused.short.iter().map(|short| {
                format!("not read whole after that: {}: {}", short.source, short.why)
            }));
            lines.extend(refused.account.iter().flat_map(|account| account.lines()));
        }
        Err(Halt::Unmeasured(short)) => lines.push(format!(
            "unmeasured: {}: {}; nothing was written",
            short.source, short.why
        )),
        Err(Halt::Fault(why)) => lines.push(format!("fault: {why}; nothing was written")),
    }
    lines.join("\n  ")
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
