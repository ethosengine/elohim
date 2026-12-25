//! A person takes the doubt about one device upon themselves: what `epr flow accept-doubt` asks of
//! the running daemon, and what the daemon answers.
//!
//! Only the daemon writes the head table. So the command leaves one request in a private directory
//! of the state dir, as `epr artifact fetch` does, and the daemon takes it at its next tick. Whoever
//! removes the request file has it: the daemon to apply it, or the command to take it back.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::head_table::InDoubt;

/// How long after it was written a request is still applied, in milliseconds.
pub const ACCEPT_WITHIN_MS: u64 = 60_000;

/// One request: accept `doubt` about `device`, and nothing that was heard since `shown`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcceptRequest {
    pub device: String,
    /// The doubt as the person saw it.
    pub doubt: InDoubt,
    /// When the head table with that doubt was read, unix milliseconds.
    pub shown: u64,
    /// When this request was written, unix milliseconds.
    pub asked: u64,
}

/// What came of a request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcceptAnswer {
    /// Why nothing was changed; `None` when the doubt was taken away.
    pub refused: Option<String>,
}

/// Where the requests to the daemon with this `state_dir` are left. Its file names are the fetch
/// queue's ([`crate::fetch_request_path`], [`crate::fetch_done_path`]).
pub fn accept_queue_dir(state_dir: &Path) -> PathBuf {
    state_dir.join("accept-doubt")
}
