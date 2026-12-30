//! One captured prefix of the append-only flow log, read in parts through a single open file.
//!
//! A reader that keeps what it built from the first part of a log needs three things: the length
//! taken once, the bytes of the known part without decoding them, and the records after it with
//! every check a full read makes.

use std::fs::File;
use std::io::{ErrorKind, Read, Seek};

use cid::Cid;
use elohim_epr_rea::{FabricError, FlowRecord, SidecarFlowStore};

use crate::transport_store::decode_transport_records;

type Result<T> = std::result::Result<T, FabricError>;

const BLOCK_BYTES: usize = 256 * 1024;

/// A flow log as it stood when it was captured. Bytes appended later are never read.
#[derive(Debug)]
pub(super) struct CapturedFlowLog {
    file: File,
    length: u64,
    position: u64,
    at_line_start: bool,
}

impl CapturedFlowLog {
    /// Open the log of a store the caller already opened, and take its length under the shared
    /// lock, which is not kept.
    pub(super) fn open(store: &SidecarFlowStore) -> Result<Self> {
        let file = File::open(store.log_path())?;
        file.lock_shared()?;
        let length = file.metadata()?.len();
        file.unlock()?;
        Ok(Self {
            file,
            length,
            position: 0,
            at_line_start: true,
        })
    }

    /// The end of the captured prefix.
    pub(super) fn length(&self) -> u64 {
        self.length
    }

    /// Hand the bytes from here up to `end` to `take` without decoding them. `false` when `end`
    /// lies outside the captured prefix, or does not follow a newline.
    ///
    /// # Errors
    ///
    /// [`FabricError::Decode`] when the log became shorter than it was when captured, and
    /// [`FabricError::Io`] when it cannot be read.
    pub(super) fn pass_to(&mut self, end: u64, mut take: impl FnMut(&[u8])) -> Result<bool> {
        if end < self.position || end > self.length {
            return Ok(false);
        }
        let mut block = vec![0_u8; BLOCK_BYTES];
        while self.position < end {
            let left = end - self.position;
            let want = usize::try_from(left).map_or(BLOCK_BYTES, |left| left.min(BLOCK_BYTES));
            let part = &mut block[..want];
            self.file.read_exact(part).map_err(shrank)?;
            self.at_line_start = part.last() == Some(&b'\n');
            self.position += want as u64;
            take(part);
        }
        Ok(self.at_line_start)
    }

    /// Decode every record from here to the end of the captured prefix, recomputing each CID, and
    /// hand the same bytes to `take`. Errors read as those of a decode of the whole log.
    ///
    /// # Errors
    ///
    /// What a full read gives for the same bytes, and [`FabricError::Decode`] when the present
    /// position does not follow a newline.
    pub(super) fn decode_rest(
        &mut self,
        mut take: impl FnMut(&[u8]),
    ) -> Result<Vec<(u64, Cid, FlowRecord)>> {
        if !self.at_line_start {
            return Err(FabricError::Decode(
                "a record cannot start inside a line of the flow log".into(),
            ));
        }
        let start = self.position;
        let length = usize::try_from(self.length - start)
            .map_err(|_| FabricError::Decode("flow log is too large for this reader".into()))?;
        let mut bytes = vec![0_u8; length];
        self.file.read_exact(&mut bytes).map_err(shrank)?;
        self.position = self.length;
        self.at_line_start = bytes.last().is_none_or(|byte| *byte == b'\n');
        take(&bytes);
        let text = std::str::from_utf8(&bytes).map_err(|error| not_utf8(error, start))?;
        let records = decode_transport_records(text)?;
        let starts = record_starts(text, start);
        if starts.len() != records.len() {
            return Err(FabricError::Decode(
                "the flow log's lines and records do not match".into(),
            ));
        }
        Ok(starts
            .into_iter()
            .zip(records)
            .map(|(start, (cid, record))| (start, cid, record))
            .collect())
    }

    /// Go back to the start of the log; the captured length stays.
    ///
    /// # Errors
    ///
    /// [`FabricError::Io`] when the file cannot be repositioned.
    pub(super) fn rewind(&mut self) -> Result<()> {
        self.file.rewind()?;
        self.position = 0;
        self.at_line_start = true;
        Ok(())
    }
}

/// Where each line that holds a record starts, counted from the start of the log. Blank lines hold
/// none, as in the decoder.
fn record_starts(text: &str, start: u64) -> Vec<u64> {
    let mut next = start;
    let mut starts = Vec::new();
    for line in text.split_inclusive('\n') {
        if !line.trim().is_empty() {
            starts.push(next);
        }
        next = next.saturating_add(u64::try_from(line.len()).unwrap_or(u64::MAX));
    }
    starts
}

fn shrank(error: std::io::Error) -> FabricError {
    if error.kind() == ErrorKind::UnexpectedEof {
        FabricError::Decode("flow log shrank while reading an append-only prefix".into())
    } else {
        FabricError::Io(error)
    }
}

/// The text `Utf8Error` gives, with the position counted from the start of the log.
fn not_utf8(error: std::str::Utf8Error, start: u64) -> FabricError {
    let at = start.saturating_add(u64::try_from(error.valid_up_to()).unwrap_or(u64::MAX));
    FabricError::Decode(match error.error_len() {
        Some(length) => format!("invalid utf-8 sequence of {length} bytes from index {at}"),
        None => format!("incomplete utf-8 byte sequence from index {at}"),
    })
}
