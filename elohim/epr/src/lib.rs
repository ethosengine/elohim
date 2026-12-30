//! elohim-epr — canonical codec for the Elohim EPR atom.
//!
//! See `genesis/docs/content/elohim-protocol/architecture/2026-04-21-elohim-core-graph-substrate-design.md`.
//!
//! # Example
//!
//! ```no_run
//! use elohim_epr::{cid::compute_cid, proof::AgentKeypair, Coupling, Epr, EprKind, Reach};
//! use chrono::Utc;
//!
//! let kp = AgentKeypair::from_secret(&[42u8; 32]).unwrap();
//! let agent_cid = compute_cid(&[100]);
//!
//! let epr = Epr::builder()
//!     .kind(EprKind::Manifest)
//!     .schema_ref(compute_cid(&[1]))
//!     .schema_key("app-manifest")
//!     .reach(Reach::Commons)
//!     .coupling(Coupling { governance: Some(compute_cid(&[4])), ..Default::default() })
//!     .issued_at(Utc::now())
//!     .payload(b"{}".to_vec())
//!     .sign(&kp, agent_cid)
//!     .unwrap();
//!
//! assert!(epr.verify_with_key(&kp.public_key_bytes()).is_ok());
//! ```

/// The addressing kernel: byte, record and citation CIDs, the full-decode byte-CID parser and
/// the fail-closed verifier. Re-exported so consumers of `elohim-epr` share one kernel.
pub use elohim_address as address;

pub mod algedonic;
pub mod cbor;
pub mod cid;
pub mod coupling;
pub mod envelope;
pub mod epr;
pub mod error;
pub mod generated;
pub mod head;
pub mod kind;
pub mod meaning;
pub mod measure;
pub mod profile;
pub mod proof;
pub mod reach;
pub mod signature;
pub mod validation;
pub mod verdict;
pub mod witness;

pub use coupling::Coupling;
pub use envelope::Envelope;
pub use epr::{Epr, EprBuilder};
pub use error::{EprError, Result};
pub use kind::{CouplingLeg, EprKind};
pub use proof::{sign, verify, AgentKeypair};
pub use reach::Reach;
pub use signature::{
    Multikey, Signature, SignatureCheck, SignatureEnvelope, SignatureScheme, TranscriptError,
};
pub use validation::validate_coupling;
pub use verdict::{
    CheckOutcome, CheckWitness, Decision, ReferQuestion, ReferReason, Verdict, Witness,
};
pub use witness::{
    ComputeSource, FrameClassification, FrameEvidence, FrameVerdict, Hop, Magnitude, ReaVerb,
    ResolutionProvenance, Span, WitnessId, WitnessedInteraction,
};
