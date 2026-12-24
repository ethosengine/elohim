//! Native Elohim development coherence and reach-readiness tooling.
//!
//! The working tree remains a local authoring space. This library produces
//! reconstructible operational evidence; only the `ready` composition treats a
//! finding as relevant to a requested reach event.

pub mod actor;
pub mod approver;
#[cfg(feature = "peer")]
pub mod artifact;
pub mod authority;
pub mod canon_lift;
pub mod check;
pub mod covenant;
pub(crate) mod derivation_note;
pub mod device;
pub mod device_key;
pub mod doctor;
pub mod error;
pub mod exercise;
pub mod explain;
pub mod feedback;
pub mod flow;
#[cfg(all(test, unix))]
pub(crate) mod fork_test;
pub mod frames;
pub mod git;
pub mod govern;
pub mod hint;
pub(crate) mod host_link;
pub mod integrate;
#[cfg(feature = "lsp")]
pub mod lsp;
#[cfg(feature = "peer")]
pub mod payload;
#[cfg(feature = "peer")]
pub mod peer;
pub mod policy_reason;
pub(crate) mod printable;
#[cfg(feature = "peer")]
pub(crate) mod private_probe;
pub mod process;
pub mod prose;
pub mod ready;
pub mod report;
pub mod repository_validators;
pub mod seam;
pub mod setup;
#[cfg(feature = "peer")]
pub mod state_forms;
pub mod view;
pub mod way;

pub use error::{Error, Result};
pub use report::{Finding, FindingStatus, Report};

pub use elohim_device_runtime::session;
pub mod bin;

pub mod session_attribution;
pub mod session_envelope;
pub mod session_stasis;
