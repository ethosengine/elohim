//! The lease store kept on disk between calls, so that a call decodes only what was appended.
//!
//! The rule: the store read from the kept file plus the added lines equals the store built from the
//! whole log, or the kept file is not used. A wrong answer could let two devices hold one lease, so
//! every doubt ends in a full build. Design:
//! `genesis/docs/superpowers/specs/2026-12-28-kept-lease-store-design.md`.
//!
//! One file for each log and each `epr` executable. It names the prefix of the log it was built from
//! by length and digest, and every call hashes that prefix again: a log that was cut or edited
//! between two calls is not the one the file speaks of.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::{self, DirBuilder, File, Metadata, OpenOptions, TryLockError};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use cid::Cid;
use elohim_epr_rea::SidecarFlowStore;
use serde::{Deserialize, Serialize};
use serde_bytes::ByteBuf;

use super::captured::CapturedFlowLog;
use super::{LeaseEvent, LeaseStore};
use crate::error::PeerError;
use crate::head_table::EventChain;

/// Eight bytes that say what the file is, the last two its format. A changed layout or another
/// digest takes a new number.
const FORMAT: &[u8; 8] = b"eprlse01";
const DIGEST_BYTES: usize = blake3::OUT_LEN;
const HEADER_BYTES: usize = FORMAT.len() + DIGEST_BYTES;

/// How much may have been added to the log before the kept file is written again.
pub(super) const ADDED_LIMIT: u64 = 2 * 1024 * 1024;

/// Kept files for one log, one for each executable that read it lately.
const FILES_FOR_A_LOG: usize = 4;

/// How long a full build waits for another writer.
const BUILD_WAITS: Duration = Duration::from_secs(1);

/// A temporary file older than this belongs to a writer that is gone.
const LEFTOVER_AFTER: Duration = Duration::from_secs(60 * 60);

const KEPT: &str = "kept";
const LOCK: &str = "lock";
const TEMPORARY: &str = "tmp";
/// Beside the kept files of one log: the path of that log.
const LOG_NAME: &str = "log";

type Digest = [u8; DIGEST_BYTES];

/// The running program and the log it reads. A program cannot set a file's change time, so another
/// `epr` put at the same path with the same length and time is still another reader.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Reader {
    device: u64,
    inode: u64,
    length: u64,
    modified: (i64, i64),
    changed: (i64, i64),
    log: ByteBuf,
}

/// Where the kept file for one log and one executable lies.
#[derive(Debug, Clone)]
pub(super) struct Place {
    directory: PathBuf,
    name: String,
    reader: Reader,
}

/// What the kept file holds after its header: every field of a [`LeaseStore`], and what it was
/// built from.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Body {
    reader: Reader,
    prefix_len: u64,
    prefix_digest: ByteBuf,
    own: Vec<LeaseEvent>,
    folded: Vec<LeaseEvent>,
    events: Vec<Cid>,
    chain: ByteBuf,
    event_offsets: Vec<Option<u64>>,
    record_offsets: Vec<u64>,
    via_offsets: BTreeMap<String, Vec<u64>>,
}

/// A kept file that passed every check of its own; the log is not yet compared.
#[derive(Debug)]
struct Kept {
    store: LeaseStore,
    prefix_len: u64,
    prefix_digest: Digest,
    /// The digest in its header, by which a writer knows it again.
    seal: Digest,
}

/// Why no kept file was used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Unused {
    /// There is none, which is how the first call of an executable finds it.
    Missing,
    Unusable(String),
}

/// Which way an answer was reached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Way {
    /// The kept file, and this many records decoded after it.
    Kept {
        decoded: usize,
    },
    Built(Unused),
}

/// What became of the kept file at the end of a call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Saved {
    /// Too little was added.
    NotDue,
    Written,
    /// Another writer was at work, or had replaced the file this call read.
    LeftToAnother,
    Failed(String),
}

#[derive(Debug)]
pub(super) struct Answer {
    pub(super) store: LeaseStore,
    pub(super) way: Way,
    pub(super) saved: Saved,
}

/// How the kept file compared with a full build of the same prefix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeaseRebuild {
    Agree,
    /// The kept file gave another store than the log: a defect, or a file somebody changed.
    Differ,
    NoKeptFile,
    NotUsable(String),
}

impl Place {
    /// The place for the program that is running now.
    ///
    /// # Errors
    ///
    /// Why this call has to do without a kept file.
    pub(super) fn for_this_program(log: &Path) -> io::Result<Place> {
        let base = cache_base().ok_or_else(|| {
            io::Error::new(ErrorKind::NotFound, "no cache directory for this account")
        })?;
        // The running program, even after another took its path.
        Place::of(&base, log, &File::open("/proc/self/exe")?)
    }

    pub(super) fn of(cache: &Path, log: &Path, executable: &File) -> io::Result<Place> {
        let log = fs::canonicalize(log)?;
        let log = log.as_os_str().as_bytes();
        let program = executable.metadata()?;
        let reader = Reader {
            device: program.dev(),
            inode: program.ino(),
            length: program.len(),
            modified: (program.mtime(), program.mtime_nsec()),
            changed: (program.ctime(), program.ctime_nsec()),
            log: ByteBuf::from(log),
        };
        let encoded = serde_ipld_dagcbor::to_vec(&reader).map_err(io::Error::other)?;
        Ok(Place {
            directory: cache
                .join("elohim/lease-store")
                .join(blake3::hash(log).to_hex().as_str()),
            name: blake3::hash(&encoded).to_hex().to_string(),
            reader,
        })
    }

    fn file(&self, extension: &str) -> PathBuf {
        self.directory.join(format!("{}.{extension}", self.name))
    }

    /// The kept file, when it is this reader's own and undamaged.
    fn read(&self) -> Result<Kept, Unused> {
        let bytes = self.bytes()?;
        let (header, body) = bytes
            .split_at_checked(HEADER_BYTES)
            .ok_or_else(|| unusable("it was cut short"))?;
        let (format, seal) = header.split_at(FORMAT.len());
        if format != FORMAT {
            return Err(unusable("it has another format"));
        }
        // Before anything is decoded: a damaged length never reaches the decoder.
        let found = blake3::hash(body);
        if found.as_bytes() != seal {
            return Err(unusable("it is damaged"));
        }
        let body: Body = serde_ipld_dagcbor::from_slice(body)
            .map_err(|error| unusable(&format!("it does not decode: {error}")))?;
        if body.reader != self.reader {
            return Err(unusable("another program or another log wrote it"));
        }
        body.restore(*found.as_bytes())
            .ok_or_else(|| unusable("its lists do not fit together"))
    }

    fn bytes(&self) -> Result<Vec<u8>, Unused> {
        let me = rustix::process::geteuid().as_raw();
        self.directory_is_ours(me).map_err(not_opened)?;
        let mut file =
            open_plain(OpenOptions::new().read(true), &self.file(KEPT)).map_err(not_opened)?;
        let metadata = file.metadata().map_err(not_opened)?;
        ours(&metadata, metadata.is_file(), me).map_err(unusable)?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).map_err(not_opened)?;
        Ok(bytes)
    }

    fn directory_is_ours(&self, me: u32) -> io::Result<()> {
        let metadata = fs::symlink_metadata(&self.directory)?;
        ours(&metadata, metadata.is_dir(), me).map_err(|why| {
            io::Error::new(ErrorKind::PermissionDenied, format!("its directory: {why}"))
        })
    }

    /// Write `store` as built from the log's first `prefix_len` bytes. A call that extended a kept
    /// file names it by `read`, does not wait, and gives way when another took its place.
    fn write(
        &self,
        store: &LeaseStore,
        prefix_len: u64,
        prefix_digest: &Digest,
        read: Option<&Digest>,
    ) -> Saved {
        self.try_write(store, prefix_len, prefix_digest, read)
            .unwrap_or_else(|error| Saved::Failed(error.to_string()))
    }

    fn try_write(
        &self,
        store: &LeaseStore,
        prefix_len: u64,
        prefix_digest: &Digest,
        read: Option<&Digest>,
    ) -> io::Result<Saved> {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.directory)?;
        self.directory_is_ours(rustix::process::geteuid().as_raw())?;
        let wait = if read.is_some() {
            Duration::ZERO
        } else {
            BUILD_WAITS
        };
        let Some(_lock) = lock(&self.file(LOCK), wait)? else {
            return Ok(Saved::LeftToAnother);
        };
        if read.is_some_and(|seal| self.seal().as_ref() != Some(seal)) {
            return Ok(Saved::LeftToAnother);
        }
        let body = Body::of(store, &self.reader, prefix_len, prefix_digest);
        let body = serde_ipld_dagcbor::to_vec(&body).map_err(io::Error::other)?;
        let mut file = tempfile::Builder::new()
            .prefix(&format!("{}.{}-", self.name, std::process::id()))
            .suffix(&format!(".{TEMPORARY}"))
            .tempfile_in(&self.directory)?;
        file.write_all(FORMAT)?;
        file.write_all(blake3::hash(&body).as_bytes())?;
        file.write_all(&body)?;
        file.persist(self.file(KEPT)).map_err(|error| error.error)?;
        self.tidy();
        if read.is_none() {
            fs::write(self.directory.join(LOG_NAME), &self.reader.log)?;
            self.forget_lost_logs();
        }
        Ok(Saved::Written)
    }

    /// The digest in the header of the kept file that lies there now.
    fn seal(&self) -> Option<Digest> {
        let mut file = open_plain(OpenOptions::new().read(true), &self.file(KEPT)).ok()?;
        let mut header = [0_u8; HEADER_BYTES];
        file.read_exact(&mut header).ok()?;
        header[FORMAT.len()..].try_into().ok()
    }

    /// Keep the newest files of this log and delete the others, and what dead writers left. A file
    /// whose writer is at work stays this time. Lock files are never deleted: two programs could
    /// then hold "the" lock on two different files. Nothing here can fail a call.
    fn tidy(&self) {
        let Ok(entries) = fs::read_dir(&self.directory) else {
            return;
        };
        let mut others = Vec::new();
        for path in entries.flatten().map(|entry| entry.path()) {
            let Ok(written) = fs::symlink_metadata(&path).and_then(|found| found.modified()) else {
                continue;
            };
            let extension = path.extension().and_then(|extension| extension.to_str());
            if extension == Some(TEMPORARY) {
                let age = SystemTime::now().duration_since(written);
                if age.is_ok_and(|age| age > LEFTOVER_AFTER) {
                    let _ = fs::remove_file(&path);
                }
            } else if extension == Some(KEPT) && path != self.file(KEPT) {
                others.push((written, path));
            }
        }
        others.sort();
        let surplus = (others.len() + 1).saturating_sub(FILES_FOR_A_LOG);
        for (_, path) in others.into_iter().take(surplus) {
            if let Ok(Some(_lock)) = lock(&path.with_extension(LOCK), Duration::ZERO) {
                let _ = fs::remove_file(&path);
            }
        }
    }
}

impl Place {
    /// Delete the directories of logs that are gone, such as those of scratch checkouts. Nobody can
    /// be reading or writing for a log that does not exist, so its lock file goes too. A directory
    /// that does not say which log it is for stays.
    fn forget_lost_logs(&self) {
        let Some(entries) = self
            .directory
            .parent()
            .and_then(|all| fs::read_dir(all).ok())
        else {
            return;
        };
        for directory in entries.flatten().map(|entry| entry.path()) {
            let Ok(log) = fs::read(directory.join(LOG_NAME)) else {
                continue;
            };
            let log = Path::new(OsStr::from_bytes(&log));
            if log.is_absolute() && log.try_exists().is_ok_and(|exists| !exists) {
                let _ = fs::remove_dir_all(&directory);
            }
        }
    }
}

impl Body {
    fn of(store: &LeaseStore, reader: &Reader, prefix_len: u64, prefix_digest: &Digest) -> Body {
        // Without `..`, so that a field added to the store later cannot be forgotten here.
        let LeaseStore {
            own,
            folded,
            events,
            event_offsets,
            record_offsets,
            via_offsets,
            log_end: _,
        } = store;
        Body {
            reader: reader.clone(),
            prefix_len,
            prefix_digest: ByteBuf::from(*prefix_digest),
            own: own.clone(),
            folded: folded.clone(),
            events: events.events().to_vec(),
            chain: ByteBuf::from(events.digest_bytes()),
            event_offsets: event_offsets.clone(),
            record_offsets: record_offsets.iter().copied().collect(),
            via_offsets: via_offsets.clone(),
        }
    }

    fn restore(self, seal: Digest) -> Option<Kept> {
        if self.event_offsets.len() != self.events.len() {
            return None;
        }
        Some(Kept {
            store: LeaseStore {
                own: self.own,
                folded: self.folded,
                events: EventChain::from_kept(self.events, &self.chain)?,
                event_offsets: self.event_offsets,
                record_offsets: self.record_offsets.into_iter().collect(),
                via_offsets: self.via_offsets,
                log_end: Some(self.prefix_len),
            },
            prefix_len: self.prefix_len,
            prefix_digest: self.prefix_digest.as_slice().try_into().ok()?,
            seal,
        })
    }
}

/// A store with the digest of the log bytes it was built from.
struct Built {
    store: LeaseStore,
    digest: Digest,
    decoded: usize,
}

/// `kept` with the records after its prefix; `None` when the log does not begin with that prefix.
fn extend(
    kept: LeaseStore,
    prefix_len: u64,
    prefix_digest: &Digest,
    log: &mut CapturedFlowLog,
) -> Result<Option<Built>, PeerError> {
    let mut hash = blake3::Hasher::new();
    let whole_lines = log
        .pass_to(prefix_len, |bytes| {
            hash.update(bytes);
        })
        .map_err(PeerError::FlowStore)?;
    if !whole_lines || hash.finalize().as_bytes() != prefix_digest {
        return Ok(None);
    }
    append(kept, hash, log).map(Some)
}

/// `store` with every record from the log's present position to its end.
fn append(
    mut store: LeaseStore,
    mut hash: blake3::Hasher,
    log: &mut CapturedFlowLog,
) -> Result<Built, PeerError> {
    let records = log
        .decode_rest(|bytes| {
            hash.update(bytes);
        })
        .map_err(PeerError::FlowStore)?;
    let decoded = records.len();
    store.extend_with_records(log.length(), records);
    Ok(Built {
        store,
        digest: *hash.finalize().as_bytes(),
        decoded,
    })
}

/// The store built from the whole captured log, every CID recomputed.
fn build(log: &mut CapturedFlowLog) -> Result<Built, PeerError> {
    log.rewind().map_err(PeerError::FlowStore)?;
    append(LeaseStore::default(), blake3::Hasher::new(), log)
}

/// The lease store of `flows`, through the kept file at `place` when it can be used.
///
/// # Errors
///
/// [`PeerError::FlowStore`] when the log cannot be read or a record in it fails its check. The kept
/// file never fails a call.
pub(super) fn read(
    flows: &SidecarFlowStore,
    place: Result<&Place, &str>,
    limit: u64,
) -> Result<Answer, PeerError> {
    let mut log = CapturedFlowLog::open(flows.log_path()).map_err(PeerError::FlowStore)?;
    let found = place
        .map_err(unusable)
        .and_then(|place| Ok((place, place.read()?)));
    let unused = match found {
        Ok((place, kept)) => {
            let extended = extend(kept.store, kept.prefix_len, &kept.prefix_digest, &mut log)?;
            if let Some(built) = extended {
                let added = log.length().saturating_sub(kept.prefix_len);
                let saved = if added > limit {
                    place.write(&built.store, log.length(), &built.digest, Some(&kept.seal))
                } else {
                    Saved::NotDue
                };
                return Ok(Answer {
                    store: built.store,
                    way: Way::Kept {
                        decoded: built.decoded,
                    },
                    saved,
                });
            }
            unusable("the log is not the one it was built from")
        }
        Err(why) => why,
    };
    let built = build(&mut log)?;
    let saved = place.map_or(Saved::NotDue, |place| {
        place.write(&built.store, log.length(), &built.digest, None)
    });
    Ok(Answer {
        store: built.store,
        way: Way::Built(unused),
        saved,
    })
}

/// Build the store from the whole log, compare the kept file with it, and write that file anew.
/// Both sides stop at one captured length, so a line appended meanwhile changes neither.
///
/// # Errors
///
/// As [`read`].
pub(super) fn rebuild(
    flows: &SidecarFlowStore,
    place: Result<&Place, &str>,
) -> Result<(LeaseStore, LeaseRebuild, Saved), PeerError> {
    let mut log = CapturedFlowLog::open(flows.log_path()).map_err(PeerError::FlowStore)?;
    let kept = place.map_err(unusable).and_then(Place::read);
    let extended = match kept {
        // An error in the added part is met again by the full build, which reports it.
        Ok(kept) => extend(kept.store, kept.prefix_len, &kept.prefix_digest, &mut log)
            .ok()
            .flatten()
            .ok_or_else(|| unusable("the log is not the one it was built from")),
        Err(why) => Err(why),
    };
    let built = build(&mut log)?;
    let found = match extended {
        Ok(extended) if extended.store == built.store => LeaseRebuild::Agree,
        Ok(_) => LeaseRebuild::Differ,
        Err(Unused::Missing) => LeaseRebuild::NoKeptFile,
        Err(Unused::Unusable(why)) => LeaseRebuild::NotUsable(why),
    };
    let saved = place.map_or_else(
        |why| Saved::Failed(why.to_string()),
        |place| place.write(&built.store, log.length(), &built.digest, None),
    );
    Ok((built.store, found, saved))
}

/// This account's cache directory: `XDG_CACHE_HOME`, else `~/.cache`, whichever names an absolute path.
fn cache_base() -> Option<PathBuf> {
    let named = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    named("XDG_CACHE_HOME").or_else(|| named("HOME").map(|home| home.join(".cache")))
}

fn unusable(why: &str) -> Unused {
    Unused::Unusable(why.to_string())
}

fn not_opened(error: io::Error) -> Unused {
    if error.kind() == ErrorKind::NotFound {
        Unused::Missing
    } else {
        Unused::Unusable(error.to_string())
    }
}

/// Whether only this account can have written what `metadata` describes.
fn ours(metadata: &Metadata, expected_kind: bool, me: u32) -> Result<(), &'static str> {
    if !expected_kind {
        Err("it is not of the expected kind")
    } else if metadata.uid() != me {
        Err("another account owns it")
    } else if metadata.mode() & 0o022 != 0 {
        Err("other accounts may write it")
    } else {
        Ok(())
    }
}

/// Open without following a link in the last part of the path, and without waiting on a FIFO.
fn open_plain(options: &mut OpenOptions, path: &Path) -> io::Result<File> {
    options
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
}

/// Hold the lock at `path`, waiting at most `wait` for another holder; `None` when it stayed taken.
fn lock(path: &Path, wait: Duration) -> io::Result<Option<File>> {
    let file = open_plain(OpenOptions::new().write(true).create(true), path)?;
    let end = Instant::now() + wait;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(Some(file)),
            Err(TryLockError::Error(error)) => return Err(error),
            Err(TryLockError::WouldBlock) if Instant::now() >= end => return Ok(None),
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

#[cfg(test)]
mod tests;
