//! `epr actor device signer` — the row that binds a clone's Brit key to this device.
//!
//! Brit signs build records with one key per clone, apart from the device key. A
//! [`ParticipantRow::SignerBinding`] signed by BOTH keys says whose key it is; without one, the
//! records it signs count for nobody (standing-read design 2026-11-22, S3 link a).
//!
//! **How Brit's key signs.** `epr` runs in the same clone, so it opens the key there and signs in
//! this process: Brit's seed and its path are never written or printed, and no seed is minted.
//! [`BritKey`] has no call that signs given bytes. [`BritKey::countersign`] takes a row, signs only a signer binding
//! that names its own key, and hands back only a row on which both halves verify. The CLI asks
//! `brit-build-ref signer` first and uses the key only when the two agree
//! ([`BritKey::of_clone`]), so Brit stays the authority on which key it signs with.
//!
//! **Writing is held closed.** A release that does not read `participant-roster/v2` fails on the
//! whole roster that holds one such row. [`device_signer`] therefore appends to no roster, wherever
//! it lies, until this release declares that it writes that form (`WRITES` in `state_forms.rs`),
//! which is also what `epr state compare` holds against an installed release. Station
//! F6-signer-read opens it. Only this crate's own unit tests append before that, and only to a
//! roster in no checkout.
//!
//! **One append at a time.** An append reads every handle's roster and writes one, so it holds
//! [`APPEND_LOCK_REL`] from before it opens its roster until the row is on it. Lock order: that
//! lock, then the roster's own.
//!
//! **An unwritten row is not handed out.** Without an append the row is made and verified here,
//! then returned with both signatures emptied and no CID: it shows that both keys can sign, and
//! nobody can paste it into a roster past the refusal above.

use std::path::Path;
use std::time::Duration;

use elohim_device_runtime::flock::Flock;
use elohim_epr::proof::{self, AgentKeypair};
use elohim_epr_rea::participants::{read_signer, verify_signer_binding, SignerReading};

use super::{
    endpoint_handle, hex_lower, lineage_root, read_roster, refuse_degenerate, roster_file,
    roster_rel, short_cid_str, short_did, verifier, warn_set_aside, ActorError, ActorResult,
    DeviceKey, OsRng, ParticipantRow, RngCore, Roster, Serialize, SidecarRoster,
};

/// The roster form that holds signer bindings.
const ROSTER_FORM: &str = "participant-roster/v2";

/// The lock every signer append in a checkout takes, whatever its handle. It lies beside the
/// rosters' directory, where nothing is tracked.
const APPEND_LOCK_REL: &str = ".eprfs/status/signer-binding.lock";

/// How long an append waits for another one, which holds the lock for one read and one write.
const APPEND_PATIENCE: Duration = Duration::from_secs(10);

/// The key Brit signs this clone's build records with, open for one act.
pub struct BritKey(AgentKeypair);

impl BritKey {
    /// The key of the clone `root` is a checkout of: the one `brit-build-ref signer` names.
    ///
    /// # Errors
    ///
    /// Refused when the clone has no key (none is made here), when Brit does not answer, or when
    /// the key in the clone is not the one Brit names.
    pub fn of_clone(root: &Path) -> ActorResult<Self> {
        let named = crate::covenant::repository_signer(root)
            .map_err(ActorError::Refused)?
            .ok_or_else(|| {
                ActorError::Refused(
                    "this clone has no Brit key, and this verb never makes one: Brit makes it \
                     when it signs the clone's first build record"
                        .into(),
                )
            })?;
        let output = crate::git::command(root)
            .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
            .output()?;
        if !output.status.success() {
            return Err(ActorError::Refused(
                "this checkout's common git directory does not resolve".into(),
            ));
        }
        let common = String::from_utf8_lossy(&output.stdout);
        let key = Self::load(&Path::new(common.trim()).join("brit").join("agent-key"))?;
        if hex_lower(&key.0.public_key_bytes()) != named {
            return Err(ActorError::Refused(
                "the key in this clone is not the one Brit says it signs with: nothing is signed"
                    .into(),
            ));
        }
        Ok(key)
    }

    /// Open the existing 32-byte seed at `path`. Never creates one, changes its mode or names the
    /// path in an error.
    pub fn load(path: &Path) -> ActorResult<Self> {
        let seed = std::fs::read(path).map_err(|error| {
            ActorError::Refused(format!(
                "this clone's Brit key cannot be opened ({}), and this verb never makes one",
                error.kind()
            ))
        })?;
        AgentKeypair::from_secret(&seed)
            .map(Self)
            .map_err(|_| ActorError::Refused("this clone's Brit key is not a 32-byte seed".into()))
    }

    /// The key's public name, `did:key:…`.
    pub fn did_key(&self) -> String {
        did_bridge::codec::core32_to_did_key(&self.0.public_key_bytes())
    }

    /// Add this key's half to `row`, which the device has already signed.
    ///
    /// Refused unless `row` is a signer binding naming this key and both halves then verify, so
    /// the key's signature never leaves here on anything else.
    fn countersign(&self, mut row: ParticipantRow) -> ActorResult<ParticipantRow> {
        let message = row.signing_message()?;
        match &mut row {
            ParticipantRow::SignerBinding { signer, sig_b, .. } if *signer == self.did_key() => {
                *sig_b = hex_lower(&proof::sign(&self.0, &message));
            }
            _ => {
                return Err(ActorError::Refused(
                    "a Brit key signs only a signer binding that names it".into(),
                ))
            }
        }
        verify_signer_binding(&row, &verifier())
            .map_err(|error| ActorError::Refused(format!("signer binding refused: {error}")))?;
        Ok(row)
    }
}

/// What the caller asks of [`device_signer`] beyond the row itself.
#[derive(Debug, Clone, Copy, Default)]
pub struct SignerAsk {
    /// Bind a key whose earlier binding was contested, by a new row with a new nonce.
    pub again: bool,
    /// Append the row. Otherwise nothing is written and the signatures are not kept.
    pub append: bool,
}

/// What became of the row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SignerAct {
    /// The roster already binds this key to this device. No row was made.
    AlreadyBound,
    /// Both keys signed a row that verified. It was not written, and the signatures were not kept.
    NotWritten,
    /// The row was appended to the roster.
    Appended,
}

/// The machine-facing result of `device signer`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignerOutcome {
    pub act: SignerAct,
    pub handle: String,
    pub chain_root: String,
    /// This device, `did:key:…`.
    pub device: String,
    /// The clone's Brit key, `did:key:…`.
    pub signer: String,
    /// CID of the row on the roster that binds the key; `null` when nothing was appended and none
    /// stood.
    pub row_cid: Option<String>,
    /// The row made now: signed by both keys when it was appended, with both signatures empty when
    /// it was not; `null` when the key was already bound.
    pub row: Option<ParticipantRow>,
    pub roster_path: String,
}

impl SignerOutcome {
    /// The one-line human summary printed on stderr.
    pub fn summary(&self) -> String {
        let (signer, device) = (short_did(&self.signer), short_did(&self.device));
        match self.act {
            SignerAct::AlreadyBound => format!(
                "signer  {}: {signer} already signs for {device} — nothing appended",
                self.handle
            ),
            SignerAct::NotWritten => format!(
                "signer  {}: {signer} would sign for {device} — both keys can sign it; the row was \
                 NOT written and the signatures were not kept",
                self.handle
            ),
            SignerAct::Appended => format!(
                "signer  {}: {signer} signs for {device} (row appended — it travels to the other \
                 devices by git)",
                self.handle
            ),
        }
    }
}

/// `epr actor device signer [--handle <h>] [--again] [--append]` — make the row that binds the
/// clone's Brit key `brit` to this device, signed by both, and append it when asked. Only an
/// appended row is returned signed.
///
/// Refused, appending nothing: this device does not stand on the handle's roster; the roster's
/// root is not the one this device pinned, or its founding record is contested; the two keys are
/// one; the key is or was a device key of the lineage; another device's row, or more than one
/// row, claims the key (a second claim makes it count for nobody); an earlier binding of the key
/// was contested and `again` is not set; a roster of another handle in this checkout holds the
/// key, or cannot be read; `append` while this release does not write signer bindings, or while
/// another append holds the checkout's lock too long. A row the roster's own reader would not count is refused too.
pub fn device_signer(
    root: &Path,
    handle: Option<&str>,
    device: &DeviceKey,
    brit: &BritKey,
    ask: SignerAsk,
) -> ActorResult<SignerOutcome> {
    let (did, signer) = (device.did_key(), brit.did_key());
    refuse_degenerate("this device's", &did)?;
    refuse_degenerate("this clone's Brit", &signer)?;
    if did == signer {
        return Err(ActorError::Refused(
            "this clone's Brit key is the device key itself: a signer binding names a key apart \
             from it"
                .into(),
        ));
    }
    let handle = match handle {
        Some(handle) => {
            Roster::new(handle)?;
            handle.to_string()
        }
        None => endpoint_handle(root, &did)?,
    };
    let file = roster_file(root, &handle);
    if !file.is_file() {
        return Err(ActorError::InvalidArguments(format!(
            "{handle} has no roster in this checkout ({})",
            roster_rel(&handle)
        )));
    }
    // Declared before `held`, so the roster's own lock is released first.
    let mut _append_lock = None;
    let mut held = None;
    let roster = if ask.append {
        refuse_unopened_write(&file)?;
        _append_lock = Some(lock_appends(root)?);
        let transaction = held.insert(SidecarRoster::open(root, &handle)?.transaction()?);
        warn_set_aside(root, transaction.read()?)
    } else {
        read_roster(root, &handle)?
    };
    let chain_root = lineage_root(&roster, &handle, &did, device.path())?;
    refuse_contested_founding(&roster, &chain_root)?;

    let mut outcome = SignerOutcome {
        act: SignerAct::AlreadyBound,
        roster_path: roster_rel(&handle),
        handle,
        chain_root,
        device: did,
        signer,
        row_cid: None,
        row: None,
    };
    if let Some(row_cid) = already_bound(&roster, &outcome, ask.again)? {
        outcome.row_cid = Some(row_cid);
        return Ok(outcome);
    }
    refuse_bound_elsewhere(&file, &outcome)?;

    let mut nonce = [0u8; 16];
    OsRng.fill_bytes(&mut nonce);
    let mut row = ParticipantRow::SignerBinding {
        handle: outcome.handle.clone(),
        chain_root: outcome.chain_root.clone(),
        device: outcome.device.clone(),
        signer: outcome.signer.clone(),
        sig_a: String::new(),
        sig_b: String::new(),
        nonce: hex_lower(&nonce),
    };
    let message = row.signing_message()?;
    if let ParticipantRow::SignerBinding { sig_a, .. } = &mut row {
        *sig_a = hex_lower(&device.sign(&message));
    }
    let mut row = brit.countersign(row)?;
    refuse_uncounted(&roster, &row, &outcome)?;

    if let Some(transaction) = &mut held {
        outcome.row_cid = Some(transaction.append(row.clone())?.to_string());
        outcome.act = SignerAct::Appended;
    } else {
        if let ParticipantRow::SignerBinding { sig_a, sig_b, .. } = &mut row {
            sig_a.clear();
            sig_b.clear();
        }
        outcome.act = SignerAct::NotWritten;
    }
    outcome.row = Some(row);
    Ok(outcome)
}

/// Whether this release declares that it writes [`ROSTER_FORM`]. A build without the peer stack
/// declares no forms, so it never does.
fn release_writes_bindings() -> bool {
    #[cfg(feature = "peer")]
    let writes = crate::state_forms::writes(ROSTER_FORM);
    #[cfg(not(feature = "peer"))]
    let writes = false;
    writes
}

/// Refuse to append to the roster `file` until this release writes signer bindings. The one
/// exemption is for this crate's unit tests, on a roster in no checkout: in a built binary
/// `cfg!(test)` is false, so no layout of links or directories opens it.
fn refuse_unopened_write(file: &Path) -> ActorResult<()> {
    let file = file.canonicalize()?;
    let in_checkout = file.ancestors().any(|dir| dir.join(".git").exists());
    if !release_writes_bindings() && (in_checkout || !cfg!(test)) {
        return Err(ActorError::Refused(format!(
            "this epr appends a signer binding to no roster: a device whose epr does not read \
             {ROSTER_FORM} would fail on the whole roster. Station F6-signer-read opens this once every admitted device reads it; without --append the verb only shows that both keys can sign the row"
        )));
    }
    Ok(())
}

/// Take the lock common to every handle's signer append in the checkout at `root`.
fn lock_appends(root: &Path) -> ActorResult<Flock> {
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join(APPEND_LOCK_REL))?;
    Flock::exclusive_within(file, APPEND_PATIENCE, Duration::from_millis(20))?.map_err(|_| {
        ActorError::Refused(
            "another signer append holds this checkout's lock: nothing was appended, try again"
                .into(),
        )
    })
}

/// Refuse a lineage whose founding record is contested. A root device that was only retired (its
/// genesis row contested) leaves the lineage standing. A genesis row counts only when it alone
/// founds a roster with this root, which is the reader's own check of its signature.
fn refuse_contested_founding(roster: &Roster, root: &str) -> ActorResult<()> {
    let contested = roster.contested(&verifier());
    let founded = roster.rows().iter().any(|(_, row)| {
        matches!(row, ParticipantRow::Genesis { chain_root, record_cid, .. }
            if chain_root == root && !contested.contains(record_cid))
            && Roster::new(roster.handle()).is_ok_and(|mut alone| {
                alone.append(row.clone()).is_ok() && alone.chain_root_matches(root, &verifier())
            })
    });
    if founded {
        return Ok(());
    }
    Err(ActorError::Refused(format!(
        "the founding record of {}'s roster is contested: no key is bound on it",
        roster.handle()
    )))
}

/// The row that already binds the key in `asked` to its device; `None` when no row does and a new
/// one may be made.
fn already_bound(
    roster: &Roster,
    asked: &SignerOutcome,
    again: bool,
) -> ActorResult<Option<String>> {
    let verifier = verifier();
    let signer = short_did(&asked.signer);
    let rows: Vec<ParticipantRow> = roster.rows().iter().map(|(_, row)| row.clone()).collect();
    match read_signer(&rows, &asked.chain_root, &asked.signer, &verifier) {
        SignerReading::OneDevice { device, row_cid } if device == asked.device => {
            return Ok(Some(row_cid))
        }
        SignerReading::OneDevice { device, row_cid } => {
            return Err(ActorError::Refused(format!(
                "{signer} already signs for {} ({}): a second claim would make it count for \
                 nobody",
                short_did(&device),
                short_cid_str(&row_cid)
            )))
        }
        SignerReading::Contested { row_cids, .. } => {
            return Err(ActorError::Refused(format!(
                "{} rows already claim {signer}, so it counts for nobody: contest all but one \
                 instead of adding another",
                row_cids.len()
            )))
        }
        SignerReading::UnboundSigner => {}
    }
    if roster.members(&verifier).contains(&asked.signer) {
        return Err(ActorError::Refused(format!(
            "{signer} was a device key of this lineage: it does not return as a signer"
        )));
    }
    let contested = roster.contested(&verifier);
    let dropped = roster.rows().iter().find(|(cid, row)| {
        matches!(row, ParticipantRow::SignerBinding { signer, .. } if *signer == asked.signer)
            && contested.contains(&cid.to_string())
    });
    match dropped {
        Some((cid, _)) if !again => Err(ActorError::Refused(format!(
            "an earlier binding of {signer} was contested ({}). That row does not count again: \
             only a new row with a new nonce, signed by both keys, binds the key. Pass --again to \
             make one",
            short_cid_str(&cid.to_string())
        ))),
        _ => Ok(None),
    }
}

/// Refuse a key that another handle's roster beside `file` holds: a signer row no contest rejects,
/// or a device key that stands. [`read_signer`] answers for one lineage, so it cannot see this. A
/// roster that cannot be read refuses too. Rosters that are not in this checkout are not seen.
fn refuse_bound_elsewhere(file: &Path, asked: &SignerOutcome) -> ActorResult<()> {
    let verifier = verifier();
    let unread = |path: &Path, why: String| {
        ActorError::Refused(format!(
            "{} could not be read ({why}), so whether it already binds this key is unknown",
            path.display()
        ))
    };
    let dir = file.parent().unwrap_or(file);
    for entry in std::fs::read_dir(dir).map_err(|error| unread(dir, error.to_string()))? {
        let path = entry
            .map_err(|error| unread(dir, error.to_string()))?
            .path();
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        if path.extension().is_none_or(|kind| kind != "jsonl") || stem == asked.handle.as_str() {
            continue;
        }
        let text =
            std::fs::read_to_string(&path).map_err(|error| unread(&path, error.to_string()))?;
        let roster =
            Roster::from_jsonl(&stem, &text).map_err(|error| unread(&path, error.to_string()))?;
        let contested = roster.contested(&verifier);
        let claim = roster
            .rows()
            .iter()
            .find(|(cid, row)| {
                matches!(row, ParticipantRow::SignerBinding { signer, .. }
                    if *signer == asked.signer)
                    && !contested.contains(&cid.to_string())
                    && verify_signer_binding(row, &verifier).is_ok()
            })
            .map(|(cid, _)| cid.to_string())
            .or_else(|| {
                let standing = roster.uncontested_standing_rows(&asked.signer, &verifier);
                standing.into_iter().next()
            });
        if let Some(row_cid) = claim {
            return Err(ActorError::Refused(format!(
                "{} is already bound under another handle, {stem} (row {row_cid}): one key signs \
                 for one device of one lineage. Contest that row first",
                short_did(&asked.signer)
            )));
        }
    }
    Ok(())
}

/// Refuse `row` unless the roster's reader, with `row` on it, counts the key for this device.
fn refuse_uncounted(
    roster: &Roster,
    row: &ParticipantRow,
    asked: &SignerOutcome,
) -> ActorResult<()> {
    let made = row.cid()?.to_string();
    let mut rows: Vec<ParticipantRow> = roster.rows().iter().map(|(_, row)| row.clone()).collect();
    rows.push(row.clone());
    match read_signer(&rows, &asked.chain_root, &asked.signer, &verifier()) {
        SignerReading::OneDevice { device, row_cid }
            if device == asked.device && row_cid == made =>
        {
            Ok(())
        }
        _ => Err(ActorError::Refused(format!(
            "with this row {} would still count for nobody: an earlier row still claims it, for a \
             retired device or under a retired device's contest. Contest that row from a standing \
             device first",
            short_did(&asked.signer)
        ))),
    }
}

#[cfg(test)]
mod tests;
