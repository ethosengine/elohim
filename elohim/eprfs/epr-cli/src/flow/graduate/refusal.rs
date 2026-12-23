//! What stops a graduation: the closed refusals of the contract's §4, in its order, and
//! `unmeasured`, which is not a refusal.

use std::fmt;

use super::evidence::Reading;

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
    pub at: String,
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
    pub source: String,
    pub why: String,
}

impl Short {
    pub fn new(source: impl Into<String>, why: impl Into<String>) -> Self {
        Self {
            source: source.into(),
            why: why.into(),
        }
    }
}

/// Why a proposal was not made. In every case nothing is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Halt {
    /// The first refusal in the contract's order, and the others already established.
    Refused { first: Refusal, also: Vec<Refusal> },
    /// Something the answer needs could not be read whole.
    Unmeasured(Short),
    /// This program could not encode what it judged. Not an answer about the result.
    Fault(String),
}

/// The refusals established so far.
///
/// One rule decides between a refusal and `unmeasured`: a refusal already established stands,
/// whatever could not be read after it; with none established, a short read is `unmeasured`.
#[derive(Debug, Default)]
pub(super) struct Judgement(Vec<Refusal>);

impl Judgement {
    pub(super) fn refuse(&mut self, code: Code, at: impl Into<String>, cure: Option<&'static str>) {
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
        at: impl Into<String>,
        cure: Option<&'static str>,
    ) -> Halt {
        let refusal = Refusal {
            code,
            at: at.into(),
            cure,
        };
        self.0.push(refusal.clone());
        self.halted().unwrap_or(Halt::Refused {
            first: refusal,
            also: Vec::new(),
        })
    }

    /// What a whole read found, or the answer when it came up short.
    pub(super) fn whole<T>(&self, reading: Reading<T>) -> Result<T, Halt> {
        reading.whole().map_err(|short| self.short(short))
    }

    /// The answer when a read this judgement needs came up short.
    pub(super) fn short(&self, short: Short) -> Halt {
        self.halted().unwrap_or(Halt::Unmeasured(short))
    }

    /// Stop here when anything is refused.
    pub(super) fn settle(&self) -> Result<(), Halt> {
        self.halted().map_or(Ok(()), Err)
    }

    fn halted(&self) -> Option<Halt> {
        let mut refused = self.0.clone();
        refused.sort_by_key(|refusal| refusal.code);
        let mut refused = refused.into_iter();
        refused.next().map(|first| Halt::Refused {
            first,
            also: refused.collect(),
        })
    }
}
