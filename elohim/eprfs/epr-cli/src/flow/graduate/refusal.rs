//! What stops a graduation: the closed refusals of the contract's §4, in its order, and
//! `unmeasured`, which is not a refusal.

use std::fmt;

use super::account::Account;
use super::evidence::Reading;
use super::shown::Shown;

/// A refusal's code. The list is closed and declared in the contract's order, which is the order
/// refusals are reported in. The first stage answers only the rows the native verb checks; the
/// others name the same codes for the witness, the coordinator and the validator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Code {
    MalformedInput,
    ResultUnnamed,
    NoDeclaration,
    PolicyInvalid,
    NoWiderReach,
    NotASteward,
    BuilderConflict,
    BuilderUnresolved,
    ClosureUncertified,
    BuilderIsActor,
    InheritedDebt,
    OutputDiverges,
    Contested,
    TooFewPrincipals,
    EvidenceOmitted,
    WitnessPolicyWeak,
    WitnessIneligible,
    WitnessQuorumUnmet,
    DecisionMismatch,
    DecisionStale,
    WrongDoor,
    NotActivated,
}

impl Code {
    /// Every code, in the contract's order.
    pub const ALL: [Code; 22] = [
        Code::MalformedInput,
        Code::ResultUnnamed,
        Code::NoDeclaration,
        Code::PolicyInvalid,
        Code::NoWiderReach,
        Code::NotASteward,
        Code::BuilderConflict,
        Code::BuilderUnresolved,
        Code::ClosureUncertified,
        Code::BuilderIsActor,
        Code::InheritedDebt,
        Code::OutputDiverges,
        Code::Contested,
        Code::TooFewPrincipals,
        Code::EvidenceOmitted,
        Code::WitnessPolicyWeak,
        Code::WitnessIneligible,
        Code::WitnessQuorumUnmet,
        Code::DecisionMismatch,
        Code::DecisionStale,
        Code::WrongDoor,
        Code::NotActivated,
    ];

    /// The code as the contract spells it.
    pub fn as_str(self) -> &'static str {
        match self {
            Code::MalformedInput => "malformed-input",
            Code::ResultUnnamed => "result-unnamed",
            Code::NoDeclaration => "no-declaration",
            Code::PolicyInvalid => "policy-invalid",
            Code::NoWiderReach => "no-wider-reach",
            Code::NotASteward => "not-a-steward",
            Code::BuilderConflict => "builder-conflict",
            Code::BuilderUnresolved => "builder-unresolved",
            Code::ClosureUncertified => "closure-uncertified",
            Code::BuilderIsActor => "builder-is-actor",
            Code::InheritedDebt => "inherited-debt",
            Code::OutputDiverges => "output-diverges",
            Code::Contested => "contested",
            Code::TooFewPrincipals => "too-few-principals",
            Code::EvidenceOmitted => "evidence-omitted",
            Code::WitnessPolicyWeak => "witness-policy-weak",
            Code::WitnessIneligible => "witness-ineligible",
            Code::WitnessQuorumUnmet => "witness-quorum-unmet",
            Code::DecisionMismatch => "decision-mismatch",
            Code::DecisionStale => "decision-stale",
            Code::WrongDoor => "wrong-door",
            Code::NotActivated => "not-activated",
        }
    }
}

/// One refusal: its code, the record or fact at fault, and the cure if there is one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub code: Code,
    pub at: Shown,
    pub cure: Option<&'static str>,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code.as_str(), self.at)?;
        match self.cure {
            Some(cure) => write!(f, " (cure: {cure})"),
            None => Ok(()),
        }
    }
}

/// A read that stopped before the whole: which source, and why. It establishes no absence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Short {
    pub source: Shown,
    pub why: Shown,
}

impl Short {
    pub fn new(source: impl Into<Shown>, why: impl Into<Shown>) -> Self {
        Self {
            source: source.into(),
            why: why.into(),
        }
    }
}

/// Why a proposal was not made. In every case nothing is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Halt {
    Refused(Box<Refused>),
    /// Something the answer needs could not be read whole.
    Unmeasured(Short),
    /// This program could not encode what it judged. Not an answer about the result.
    Fault(Shown),
}

/// What was established against a proposal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    /// The first refusal in the contract's order.
    pub first: Refusal,
    /// The others already established, in the same order.
    pub also: Vec<Refusal>,
    /// The read that came up short afterwards and ended the judgement. It takes nothing back.
    pub short: Option<Short>,
    /// Whose records did not count, where the judgement came as far as the count.
    pub account: Option<Account>,
}

impl Halt {
    pub(super) fn fault(why: impl Into<Shown>) -> Self {
        Halt::Fault(why.into())
    }
}

impl From<Refusal> for Halt {
    fn from(first: Refusal) -> Self {
        Halt::Refused(Box::new(Refused {
            first,
            also: Vec::new(),
            short: None,
            account: None,
        }))
    }
}

/// The refusals established so far.
///
/// One rule decides between a refusal and `unmeasured`: a refusal already established stands,
/// whatever could not be read after it; with none established, a short read is `unmeasured`. So
/// what needs no further read is judged before the next one. A refusal that rests on something
/// being absent is established only from a whole read, which [`Judgement::whole`] sees to.
#[derive(Debug, Default)]
pub(super) struct Judgement(Vec<Refusal>);

impl Judgement {
    pub(super) fn refuse(&mut self, code: Code, at: impl Into<Shown>, cure: Option<&'static str>) {
        self.0.push(Refusal {
            code,
            at: at.into(),
            cure,
        });
    }

    /// Refuse, and stop here: what follows cannot be judged without what is missing.
    pub(super) fn stop(
        &mut self,
        code: Code,
        at: impl Into<Shown>,
        cure: Option<&'static str>,
    ) -> Halt {
        self.refuse(code, at, cure);
        self.stopped()
    }

    /// The answer where a refusal already established ends the judgement.
    pub(super) fn stopped(&self) -> Halt {
        self.halted(None, None)
            .unwrap_or_else(|| Halt::fault("the judgement stopped and refused nothing"))
    }

    /// What a whole read found, or the answer when it came up short.
    pub(super) fn whole<T>(&self, reading: Reading<T>) -> Result<T, Halt> {
        reading.whole().map_err(|short| self.short(short))
    }

    /// The answer when a read this judgement needs came up short.
    pub(super) fn short(&self, short: Short) -> Halt {
        self.halted(Some(short.clone()), None)
            .unwrap_or(Halt::Unmeasured(short))
    }

    /// Stop here when anything is refused, and say whose records did not count.
    pub(super) fn settle(&self, account: &Account) -> Result<(), Halt> {
        self.halted(None, Some(account.clone())).map_or(Ok(()), Err)
    }

    fn halted(&self, short: Option<Short>, account: Option<Account>) -> Option<Halt> {
        let mut refused = self.0.clone();
        refused.sort_by_key(|refusal| refusal.code);
        let mut refused = refused.into_iter();
        refused.next().map(|first| {
            Halt::Refused(Box::new(Refused {
                first,
                also: refused.collect(),
                short,
                account,
            }))
        })
    }
}
