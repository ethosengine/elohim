//! The first [`DerivationIndex`]: brit's build attestations, read for one gate closure.
//!
//! A gate verdict is already a derivation keyed by its input closure: `gate-runner.mjs` records it
//! with `brit-build-ref build put --step gate:<project> --inputs-hash <key>` and finds it with
//! `build find`. This adapter reads that same store and admits a record only under the reuse rules
//! of `genesis/orchestrator/gate-evidence.mjs::reusableHit`, ported rule for rule. It writes no
//! second store: brit stays the one writer, and [`DerivationIndex::record`] only confirms that the
//! attestation it names already stands.
//!
//! One index answers for one closure: it is opened on the closure's input root, its brit dedup
//! key and the gate method it was built for, and every other key reads as not recorded. It lives
//! in this CLI crate rather than eprfs-core because it shells out to a CLI.

use std::{
    collections::BTreeMap,
    env,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
};

use crate::declared_trust::DeclaredTrust;
use ark_supervisor::say;
use async_trait::async_trait;
use eprfs_core::{
    BlobCid, DerivationBasis, DerivationIndex, DerivationKey, DerivationLookup, DerivationRecord,
    DerivationUnanswered, EprRef, EprfsError, KeyInput, MethodDescriptor, ProjectedRoot, Requester,
    TreeView, Witness,
};
use seam_contracts::{ComeBack, Meanwhile, Unanswered};
use serde::Deserialize;

/// The reuse decision's inputs that are not in brit: what `gate-runner.mjs` passes to
/// `reusableHit` beside the evidence rows.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReuseContext {
    /// `GATE_EVIDENCE`; only `reuse` admits a record.
    pub mode: Option<String>,
    /// The project is listed in `pool-policy.json` `gate_reuse`.
    pub enabled: bool,
    /// This workspace's brit signer, or null when it has no key.
    pub self_id: Option<String>,
    /// The declared inputs are dirty (true), clean (false) or unknown (null).
    pub dirty: Option<bool>,
    /// The commit being gated, against which an attested commit's changes are read.
    pub commit: String,
}

/// One `build find` row.
#[derive(Debug, Clone, Deserialize)]
pub struct Row {
    pub commit: Option<String>,
    pub attestation: Attestation,
}

impl Row {
    /// Why this row is a miss though brit printed it: an epoch-3 note names the commit it was
    /// signed for, and it must be the commit it is attached to. brit 0.3.16 already omits such a
    /// row; this is the reader's own check, said once, never a veto.
    pub fn misplaced(&self) -> Option<String> {
        if self.attestation.epoch_kind() != NoteEpoch::V3 {
            return None;
        }
        let attached = self.commit.as_deref().unwrap_or("");
        match self.attestation.commit.as_deref() {
            Some(signed) if signed == attached => None,
            Some(signed) => Some(format!(
                "misplaced-attestation: {attached} signed commit {signed}"
            )),
            None => Some(format!(
                "misplaced-attestation: {attached} signed commit (the note carries none)"
            )),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attestation {
    pub agent_id: Option<String>,
    pub built_at: Option<String>,
    pub success: Option<bool>,
    #[serde(default)]
    pub output_cid: Vec<u8>,
    /// Epoch-1 (frozen) signature: hex, no `epoch` key on the row.
    #[serde(default)]
    pub signature: String,
    /// The note epoch as brit printed it. Absent or 1 is the frozen shape; 2 is the envelope
    /// shape; anything else is held ([`Attestation::epoch_kind`]). Kept raw so a non-number is
    /// held too, never silently read as epoch 1.
    #[serde(default)]
    pub epoch: Option<serde_json::Value>,
    /// Epoch-2 signature scheme (0 = strict Ed25519).
    #[serde(default)]
    pub scheme: Option<u64>,
    /// Epoch-2 signer key bytes (`ed 01 || public key` for scheme 0).
    #[serde(default)]
    pub key: Vec<u8>,
    /// Epoch-2 signature bytes.
    #[serde(default)]
    pub sig: Vec<u8>,
    /// Epoch 3: the full id of the commit the note was signed for. On @3 it must equal the row's
    /// own commit, or the note was copied onto another commit ([`Row::misplaced`]).
    #[serde(default)]
    pub commit: Option<String>,
}

/// The note epochs this reader admits (`BUILD_NOTE_EPOCHS` in
/// `genesis/orchestrator/scripts/build-note-epochs.json`; a test reads that file and
/// compares; `epoch_kind` admits exactly these).
pub const BUILD_NOTE_EPOCHS: [u64; 3] = [1, 2, 3];

/// How a row's `epoch` key reads. Readers decide on that key alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoteEpoch {
    /// Absent or 1: `agentId` plus hex `signature`.
    V1,
    /// 2: body fields plus `epoch`/`scheme`/`key`/`sig`, no `signature`.
    V2,
    /// 3: the epoch-2 envelope plus the signed `commit`.
    V3,
    /// Any other value, or an envelope row missing what it must carry: never a row.
    Held(String),
}

impl Attestation {
    /// The epoch this row reads under.
    pub fn epoch_kind(&self) -> NoteEpoch {
        match self.epoch.as_ref() {
            None => NoteEpoch::V1,
            Some(value) => match value.as_u64() {
                Some(1) => NoteEpoch::V1,
                Some(epoch @ (2 | 3)) if BUILD_NOTE_EPOCHS.contains(&epoch) => {
                    if self.scheme.is_some() && !self.key.is_empty() && !self.sig.is_empty() {
                        // Each envelope epoch is named: a listed epoch this reader has no arm
                        // for (a future @4) is held below, never read as @3.
                        match epoch {
                            2 => NoteEpoch::V2,
                            _ => NoteEpoch::V3,
                        }
                    } else {
                        NoteEpoch::Held(format!("epoch {epoch} row lacks scheme, key or sig"))
                    }
                }
                _ => NoteEpoch::Held(format!(
                    "note epoch {value} is not implemented by this reader"
                )),
            },
        }
    }

    /// The signature as the derivation witness carries it. Epoch 1: the stored hex, unchanged.
    /// Epochs 2 and 3: `brit@<epoch>/<scheme>/<hex key>/<hex sig>` (the form `noteSignature` in
    /// `brit-attest.mjs` writes), so key, scheme and epoch travel with the
    /// signature in the witness's one string.
    pub fn witness_sig(&self) -> String {
        let epoch = match self.epoch_kind() {
            NoteEpoch::V2 => 2,
            NoteEpoch::V3 => 3,
            _ => return self.signature.clone(),
        };
        format!(
            "brit@{epoch}/{}/{}/{}",
            self.scheme.unwrap_or(0),
            hex_of(&self.key),
            hex_of(&self.sig)
        )
    }
}

fn hex_of(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

impl Attestation {
    /// `Date.parse(builtAt)` in milliseconds; an absent or unreadable time sorts oldest.
    fn built_at_ms(&self) -> i64 {
        self.built_at
            .as_deref()
            .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
            .map_or(i64::MIN, |at| at.timestamp_millis())
    }

    /// When the attested run ended, in seconds since the Unix epoch.
    pub fn built_at_secs(&self) -> u64 {
        u64::try_from(self.built_at_ms().max(0) / 1000).unwrap_or(0)
    }
}

/// Follow `reusableHit` through the mode, policy, signer, newest verdict and clean-input checks.
/// Before selection, require a signed commit matching the attachment. This refusal uses the
/// wording of gate Produce.
pub fn reusable<'r>(
    rows: &'r [Row],
    ctx: &ReuseContext,
    selector: impl Fn(&str) -> Result<(), String>,
) -> Result<&'r Row, String> {
    if ctx.mode.as_deref() != Some("reuse") {
        return Err("report-only".into());
    }
    if !ctx.enabled {
        return Err("project not enabled for reuse".into());
    }
    let Some(self_id) = &ctx.self_id else {
        return Err("no workspace key".into());
    };
    // Newest first; a stable sort keeps brit's order between equal times, as Array#sort does.
    let mut newest: Vec<&Row> = rows.iter().collect();
    newest.sort_by_key(|row| std::cmp::Reverse(row.attestation.built_at_ms()));
    let Some(row) = newest.first().copied() else {
        return Err("no attestation for this closure yet".into());
    };
    if row.attestation.success != Some(true) {
        return Err("newest attestation is red".into());
    }
    if row.attestation.agent_id.as_deref() != Some(self_id.as_str()) {
        let signer = row.attestation.agent_id.as_deref().unwrap_or("unsigned");
        return Err(format!(
            "signer {} is not this workspace",
            &signer[..signer.len().min(12)]
        ));
    }
    match ctx.dirty {
        Some(false) => {}
        Some(true) => return Err("declared inputs dirty".into()),
        None => return Err("working tree state unknown".into()),
    }
    // Brit verifies the signature. Only V3 signs the attachment itself.
    let commit = row.commit.as_deref().unwrap_or_default();
    if row.attestation.epoch_kind() != NoteEpoch::V3
        || row.attestation.commit.as_deref() != Some(commit)
        || !matches!(commit.len(), 40 | 64)
        || !commit.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err("gate attestation lacks a matching signed commit".into());
    }
    selector(commit)?;
    Ok(row)
}

/// `reuseSelector`, narrowed: an attested commit whose tree differs from the gated commit's is
/// refused rather than judged, because ark does not consult the rakia dependency oracle that
/// `gate-runner.mjs` asks. Stricter, never looser: an unchanged tree passes in both.
///
/// The diff carries this device's declared trust for `repo` ([`diff_command`]).
pub fn unchanged_since(repo: &Path, gate_commit: &str) -> impl Fn(&str) -> Result<(), String> {
    unchanged_since_with(repo, gate_commit, DeclaredTrust::device())
}

/// [`unchanged_since`] under the declarations `trust` reads.
pub fn unchanged_since_with(
    repo: &Path,
    gate_commit: &str,
    trust: DeclaredTrust,
) -> impl Fn(&str) -> Result<(), String> {
    let repo = repo.to_path_buf();
    let gate_commit = gate_commit.to_string();
    move |attested: &str| {
        if attested.is_empty() {
            return Err("attested commit unreadable".into());
        }
        let diff = diff_command(&repo, attested, &gate_commit, &trust)
            .output()
            .map_err(|_| "attested commit unreadable".to_string())?;
        if !diff.status.success() {
            return Err(format!(
                "attested commit unreadable{}",
                unapplied_clause(&trust, &repo)
            ));
        }
        let changed = String::from_utf8_lossy(&diff.stdout);
        match changed.lines().find(|line| !line.is_empty()) {
            None => Ok(()),
            Some(first) => Err(format!(
                "changed since attested commit ({first}); ark reads no rakia oracle, so only an \
                 unchanged tree is reused"
            )),
        }
    }
}

/// `git diff --name-only <attested> <gate_commit>` in `repo`, with the `-c safe.directory=<root>`
/// pair when this device declared `repo`'s checkout trusted (and nothing otherwise), so a
/// checkout another uid owns after a restart is still read.
pub fn diff_command(
    repo: &Path,
    attested: &str,
    gate_commit: &str,
    trust: &DeclaredTrust,
) -> Command {
    let mut command = Command::new("git");
    command
        .args(trust.git_args(repo))
        .arg("-C")
        .arg(repo)
        .args(["diff", "--name-only", attested, gate_commit]);
    command
}

/// `; no declared trust applied: <why>` when `trust` could not be applied to `repo` (the key
/// home did not resolve, or the declaration is unreadable or refused its custody), for a failed
/// child's message; empty in the ordinary states. Said only on failure, never on success.
fn unapplied_clause(trust: &DeclaredTrust, repo: &Path) -> String {
    trust
        .unapplied(repo)
        .map(|why| format!("; no declared trust applied: {why}"))
        .unwrap_or_default()
}

/// A `brit-build-ref --repo <repo> <args>` command run in `repo`. brit runs git itself, so the
/// device's declared trust for that checkout travels as `GIT_CONFIG_*` entries appended after
/// any this process already passes on; an undeclared checkout gets none.
fn brit_command(bin: &Path, repo: &Path, args: &[&str], trust: &DeclaredTrust) -> Command {
    let mut command = Command::new(bin);
    command
        .arg("--repo")
        .arg(repo)
        .args(args)
        .current_dir(repo)
        .envs(trust.git_config_env_inherited(repo));
    command
}

/// `build find --step <step> --inputs-hash <key>`, as [`find_rows`] spawns it.
pub fn find_command(
    bin: &Path,
    repo: &Path,
    step: &str,
    inputs_hash: &str,
    trust: &DeclaredTrust,
) -> Command {
    brit_command(
        bin,
        repo,
        &[
            "build",
            "find",
            "--step",
            step,
            "--inputs-hash",
            inputs_hash,
        ],
        trust,
    )
}

/// `signer --json`, as [`signer`] spawns it.
pub fn signer_command(bin: &Path, repo: &Path, trust: &DeclaredTrust) -> Command {
    brit_command(bin, repo, &["signer", "--json"], trust)
}

/// `brit-build-ref` as `gate-evidence.mjs::resolveBin` finds it: the first set of
/// `BRIT_BUILD_REF_BIN` and `BRIT_BUILD_REF` (relative to the working directory), else `PATH`.
pub fn resolve_build_ref() -> Option<PathBuf> {
    let executable = |path: &Path| {
        path.metadata()
            .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
    };
    for key in ["BRIT_BUILD_REF_BIN", "BRIT_BUILD_REF"] {
        let declared = env::var(key).unwrap_or_default();
        let declared = declared.trim();
        if declared.is_empty() {
            continue;
        }
        let path = env::current_dir().ok()?.join(declared);
        return executable(&path).then_some(path);
    }
    env::split_paths(&env::var_os("PATH")?)
        .map(|dir| dir.join("brit-build-ref"))
        .find(|path| executable(path))
}

/// brit's notes ref for a build step: `refs/notes/brit/build/<step>`, the characters git forbids
/// in a ref name percent-encoded as brit's `BritRefManager::encode_segment` encodes them.
pub fn build_ref_name(step: &str) -> String {
    let mut out = String::with_capacity(step.len());
    for c in step.chars() {
        match c {
            ':' => out.push_str("%3A"),
            '@' => out.push_str("%40"),
            '?' => out.push_str("%3F"),
            '*' => out.push_str("%2A"),
            '[' => out.push_str("%5B"),
            '\\' => out.push_str("%5C"),
            '^' => out.push_str("%5E"),
            '~' => out.push_str("%7E"),
            ' ' => out.push_str("%20"),
            c if c.is_ascii_control() => out.push_str(&format!("%{:02X}", u32::from(c))),
            c => out.push(c),
        }
    }
    format!("refs/notes/brit/build/{}", out.replace("..", "%2E%2E"))
}

/// One `unverifiable: <commit> <reason>` line on a brit read's stderr: a stored note brit refused
/// to verify. Every reader treats it as absent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unverifiable {
    pub commit: String,
    pub reason: String,
}

/// The `unverifiable:` lines of a brit read's stderr, in order. Every other line (the miss line,
/// a usage error) is left alone.
pub fn parse_unverifiable(stderr: &str) -> Vec<Unverifiable> {
    stderr
        .lines()
        .filter_map(|line| line.strip_prefix("unverifiable: "))
        .map(|rest| {
            let (commit, reason) = rest.split_once(' ').unwrap_or((rest, ""));
            Unverifiable {
                commit: commit.to_string(),
                reason: reason.to_string(),
            }
        })
        .collect()
}

/// One note a reader holds: a `held: <commit> <reason>` stderr line, or a row whose epoch this
/// reader does not implement. Reported, never admitted, never a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    pub commit: String,
    pub reason: String,
}

/// The `held:` lines of a brit read's stderr, in order.
pub fn parse_held(stderr: &str) -> Vec<Held> {
    stderr
        .lines()
        .filter_map(|line| line.strip_prefix("held: "))
        .map(|rest| {
            let (commit, reason) = rest.split_once(' ').unwrap_or((rest, ""));
            Held {
                commit: commit.to_string(),
                reason: reason.to_string(),
            }
        })
        .collect()
}

/// `misplaced-attestation: <attached> signed commit <signed>` lines: brit omitted the row (a note
/// copied onto another commit). A miss, held here so it is said once; never a veto.
pub fn parse_misplaced(stderr: &str) -> Vec<Held> {
    stderr
        .lines()
        .filter(|line| line.starts_with("misplaced-attestation: "))
        .map(|line| {
            let rest = &line["misplaced-attestation: ".len()..];
            Held {
                commit: rest.split(' ').next().unwrap_or("").to_string(),
                reason: line.to_string(),
            }
        })
        .collect()
}

/// What `build find` answered: the rows brit verified, the notes it refused, and the notes it
/// (or this reader) holds.
#[derive(Debug, Clone, Default)]
pub struct Found {
    pub rows: Vec<Row>,
    pub unverifiable: Vec<Unverifiable>,
    pub held: Vec<Held>,
}

/// `build find` for a step and closure key. The rows are brit's stdout, the verified read; each
/// `unverifiable:` line on its stderr names a note brit refused, which is absent here (a row on
/// that commit is dropped) and returned for the look-up to say once ([`say_unverifiable`]). This
/// prints nothing itself, because one `ark task` reads the same closure twice (the look-up, then
/// `record`). A read git could not answer (exit 1) is an error, never an absence.
pub fn find_rows(bin: &Path, repo: &Path, step: &str, inputs_hash: &str) -> Result<Found, String> {
    find_rows_with(bin, repo, step, inputs_hash, &DeclaredTrust::device())
}

/// [`find_rows`] under the declarations `trust` reads.
pub fn find_rows_with(
    bin: &Path,
    repo: &Path,
    step: &str,
    inputs_hash: &str,
    trust: &DeclaredTrust,
) -> Result<Found, String> {
    let out = find_command(bin, repo, step, inputs_hash, trust)
        .output()
        .map_err(|error| format!("build find: {error}"))?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    if !out.status.success() {
        let last = stderr.trim().lines().last().unwrap_or("").to_string();
        return Err(format!(
            "build find failed: {last}{}",
            unapplied_clause(trust, repo)
        ));
    }
    let rows: Vec<Row> =
        serde_json::from_slice(&out.stdout).map_err(|_| "build find: not JSON rows".to_string())?;
    let unverifiable = parse_unverifiable(&stderr);
    let mut held = parse_held(&stderr);
    held.extend(parse_misplaced(&stderr));
    let mut admitted = Vec::new();
    for row in rows {
        if let Some(reason) = row.misplaced() {
            held.push(Held {
                commit: row.commit.clone().unwrap_or_default(),
                reason,
            });
        } else if let NoteEpoch::Held(reason) = row.attestation.epoch_kind() {
            held.push(Held {
                commit: row.commit.clone().unwrap_or_default(),
                reason,
            });
        } else {
            admitted.push(row);
        }
    }
    let rows = admitted
        .into_iter()
        .filter(|row| {
            let at = row.commit.as_deref();
            !unverifiable
                .iter()
                .any(|note| at == Some(note.commit.as_str()))
                && !held.iter().any(|note| at == Some(note.commit.as_str()))
        })
        .collect();
    Ok(Found {
        rows,
        unverifiable,
        held,
    })
}

/// Say each note brit refused for `step`, once, with its ref and reason: the one place a
/// `find` result is voiced, so a closure read twice is said once.
pub fn say_unverifiable(step: &str, found: &Found) {
    let refused = build_ref_name(step);
    for note in &found.unverifiable {
        say!(
            "ark brit: unverifiable attestation on {refused} at {}: {}; it vetoes reuse until replaced or removed",
            note.commit, note.reason
        );
    }
    for note in &found.held {
        say!(
            "ark brit: held attestation on {refused} at {}: {}; this reader does not admit it",
            note.commit,
            note.reason
        );
    }
}

/// Whether a look-up consults the signer at all: `reusableHit` refuses on the mode and the
/// policy list before it reads the key, so a report-only or unlisted project asks brit for no
/// signer and `signer --json` is spawned only when its answer can decide anything.
pub fn asks_signer(ctx: &ReuseContext) -> bool {
    ctx.mode.as_deref() == Some("reuse") && ctx.enabled
}

/// What `brit-build-ref signer --json` says this repository's signer is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Signer {
    /// brit answered: the key's agent id, or none when the repository keeps no key.
    Known(Option<String>),
    /// This brit predates `signer` (clap's usage error, exit 2): the caller's own reading of the
    /// key file stands.
    Unsupported,
    /// brit knows `signer` but could not answer; its first stderr line.
    Failed(String),
}

/// clap's first stderr line when the pinned brit has no `signer` subcommand.
const SIGNER_UNKNOWN: &str = "error: unrecognized subcommand 'signer'";

/// `signer --json`, which never mints a key. An error is why brit could not be run at all.
pub fn signer(bin: &Path, repo: &Path) -> Result<Signer, String> {
    signer_with(bin, repo, &DeclaredTrust::device())
}

/// [`signer`] under the declarations `trust` reads.
pub fn signer_with(bin: &Path, repo: &Path, trust: &DeclaredTrust) -> Result<Signer, String> {
    let out = signer_command(bin, repo, trust)
        .output()
        .map_err(|error| format!("signer: {error}"))?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    let first = stderr.lines().next().unwrap_or("").trim().to_string();
    if out.status.code() == Some(2) && first.starts_with(SIGNER_UNKNOWN) {
        return Ok(Signer::Unsupported);
    }
    if !out.status.success() {
        let first = if first.is_empty() {
            format!("signer: {}", out.status)
        } else {
            first
        };
        return Ok(Signer::Failed(format!(
            "{first}{}",
            unapplied_clause(trust, repo)
        )));
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Answer {
        agent_id: Option<String>,
    }
    Ok(match serde_json::from_slice::<Answer>(&out.stdout) {
        Ok(answer) => Signer::Known(answer.agent_id),
        Err(_) => Signer::Failed("signer: not JSON".to_string()),
    })
}

/// This workspace's signer: brit's answer over the caller's own reading of the key file. The
/// caller's reading stands only under a brit that predates `signer`; a brit that knows the key
/// and cannot load it leaves the workspace with no key, said once.
pub fn self_id_from(answer: Signer, callers: Option<String>) -> Option<String> {
    match answer {
        Signer::Known(id) => id,
        Signer::Unsupported => callers,
        Signer::Failed(why) => {
            say!("ark brit: {why}; this workspace has no key");
            None
        }
    }
}

/// The brit-backed index for one gate closure.
pub struct BritIndex {
    pub build_ref: Option<PathBuf>,
    pub repo: PathBuf,
    /// `gate:<project>`, the attestation step.
    pub step: String,
    /// brit's `--inputs-hash`: the closure key, a dedup key.
    pub inputs_hash: String,
    pub input: TreeView,
    pub projected: ProjectedRoot,
    pub method: MethodDescriptor,
    pub ctx: ReuseContext,
    /// What the last [`DerivationIndex::lookup`] saw beyond its answer, for the caller to say.
    pub last: Mutex<Option<Note>>,
}

/// Why the last look-up answered as it did: the trait answers only found or not, and a person
/// wants `reusableHit`'s reason, the admitted row's commit and time, and whether anything is held.
#[derive(Debug, Clone, Default)]
pub struct Note {
    /// `reusableHit`'s refusal, or why brit could not be read.
    pub why: Option<String>,
    pub row: Option<Row>,
    pub held: bool,
}

/// What a look-up decided, with `reusableHit`'s reason when no record was admitted.
pub struct Decided {
    pub lookup: DerivationLookup,
    pub why: Option<String>,
    /// The admitted row, for the completion it carries.
    pub row: Option<Row>,
    /// Some attestation exists for this closure, admitted or not.
    pub held: bool,
}

impl BritIndex {
    /// Ruling 7's answer when brit could not be read: come back once `brit-build-ref` answers,
    /// and meanwhile run the gate here. Its reason is [`BritIndex::decide`]'s error.
    pub fn unreachable() -> Unanswered<DerivationUnanswered> {
        Unanswered::new(
            DerivationUnanswered::IndexUnreachable,
            ComeBack::OnEvent {
                event: "brit-build-ref-available".into(),
            },
            Meanwhile::RunHere,
        )
    }

    fn bin(&self) -> Result<&Path, String> {
        self.build_ref.as_deref().ok_or_else(|| {
            "brit-build-ref not on BRIT_BUILD_REF_BIN/BRIT_BUILD_REF or PATH".to_string()
        })
    }

    /// `build find` for this closure's step and key: the verified rows, with every note brit
    /// refused absent ([`find_rows`]); [`BritIndex::decide`] names them, `record` reads silently.
    pub fn find(&self) -> Result<Found, String> {
        find_rows(self.bin()?, &self.repo, &self.step, &self.inputs_hash)
    }

    /// This workspace's signer, from `signer --json` first and from the reuse context's own
    /// reading of the key file only under a brit that has no `signer` ([`self_id_from`]). Asked
    /// only when the answer can decide anything ([`asks_signer`]).
    pub fn self_id(&self) -> Result<Option<String>, String> {
        Ok(self_id_from(
            signer(self.bin()?, &self.repo)?,
            self.ctx.self_id.clone(),
        ))
    }

    fn key(&self) -> Result<DerivationKey, String> {
        Ok(DerivationKey {
            method: self.method.cid().map_err(|error| error.to_string())?,
            input: KeyInput::Projected(self.projected.clone()),
        })
    }

    /// A brit row as the derivation record it is: (method, projected input) → the stored verdict
    /// node, computed by the row's signer. The build note's signature covers the build body, not
    /// this record (D1), so the converted record carries no signature: its witness points at the
    /// original note, and it stands only as far as [`reusable`] admits it — this workspace's own
    /// signer, at most `self`.
    fn record_of(&self, row: &Row) -> Result<DerivationRecord, String> {
        let output = cid::Cid::try_from(row.attestation.output_cid.as_slice())
            .map_err(|error| format!("attested output: {error}"))?;
        Ok(DerivationRecord {
            key: self.key()?,
            output: BlobCid::parse(&output.to_string()).map_err(|error| error.to_string())?,
            computed_by: row.attestation.agent_id.clone().unwrap_or_default(),
            basis: DerivationBasis::Computed,
            deterministic: self.method.deterministic,
            witness: Witness::Attestation {
                epr: EprRef::new(format!(
                    "brit-build-note:{}@{}#{}",
                    build_ref_name(&self.step),
                    row.commit.as_deref().unwrap_or(""),
                    row.attestation.witness_sig()
                )),
            },
        })
    }

    /// The look-up with its reason. Another input or method than the one this index was opened
    /// for is not recorded here. An error is why brit could not be read (the index is
    /// unreachable, [`BritIndex::unreachable`]).
    pub fn decide(&self, at: &TreeView, method: &MethodDescriptor) -> Result<Decided, String> {
        let other = |why: &str| Decided {
            lookup: DerivationLookup::NotRecorded,
            why: Some(why.to_string()),
            row: None,
            held: false,
        };
        if at != &self.input {
            return Ok(other(
                "this index answers only the closure it was opened on",
            ));
        }
        if method != &self.method {
            return Ok(other(
                "this index answers only the method it was opened for",
            ));
        }
        let found = self.find()?;
        say_unverifiable(&self.step, &found);
        let held = !found.rows.is_empty();
        // D5 (steward-space spec :850): a red of any provenance or verification state vetoes.
        // brit cannot say what closure or verdict a note it will not vouch for carried, so one
        // unverifiable note under this step is a possible red: nothing is reused, the task runs.
        if let Some(note) = found.unverifiable.first() {
            let why = format!(
                "unverifiable note under this step at {}: {} (a red of any verification state \
                 vetoes; replace or remove the note)",
                note.commit, note.reason
            );
            return Ok(Decided {
                held,
                ..other(&why)
            });
        }
        let self_id = if asks_signer(&self.ctx) {
            self.self_id()?
        } else {
            self.ctx.self_id.clone()
        };
        let ctx = ReuseContext {
            self_id,
            ..self.ctx.clone()
        };
        match reusable(
            &found.rows,
            &ctx,
            unchanged_since(&self.repo, &self.ctx.commit),
        ) {
            Ok(row) => {
                let record = self.record_of(row)?;
                Ok(Decided {
                    lookup: DerivationLookup::Found(vec![record]),
                    why: None,
                    row: Some(row.clone()),
                    held,
                })
            }
            // `ark task` prints this line.
            Err(why) => Ok(Decided {
                held,
                ..other(&why)
            }),
        }
    }
}

#[async_trait]
impl DerivationIndex for BritIndex {
    /// A local store on this device: `who` is the device itself, and nothing here is served.
    async fn lookup(
        &self,
        _who: &Requester,
        at: &TreeView,
        method: &MethodDescriptor,
    ) -> Result<DerivationLookup, Unanswered<DerivationUnanswered>> {
        let decided = self.decide(at, method);
        let (answer, note) = match decided {
            Ok(decided) => (
                Ok(decided.lookup),
                Note {
                    why: decided.why,
                    row: decided.row,
                    held: decided.held,
                },
            ),
            Err(why) => (
                Err(Self::unreachable()),
                Note {
                    why: Some(why),
                    ..Note::default()
                },
            ),
        };
        if let Ok(mut last) = self.last.lock() {
            *last = Some(note);
        }
        answer
    }

    async fn lookup_many(
        &self,
        who: &Requester,
        at: &TreeView,
        methods: &[MethodDescriptor],
    ) -> Result<BTreeMap<BlobCid, DerivationLookup>, Unanswered<DerivationUnanswered>> {
        let mut answers = BTreeMap::new();
        for method in methods {
            let cid = method.cid().map_err(|_| Self::unreachable())?;
            answers.insert(cid, self.lookup(who, at, method).await?);
        }
        Ok(answers)
    }

    /// Writes nothing: `brit-build-ref build put`, run by `gate-runner.mjs::recordEvidence`, is
    /// the one writer. Confirms that a green attestation for this closure, by the record's agent
    /// and with its output, already stands, and otherwise refuses naming where it must be written.
    async fn record(&self, record: &DerivationRecord) -> eprfs_core::Result<()> {
        let refuse = |why: String| {
            EprfsError::Storage(format!(
                "{why}; this index writes no second store: the attestation is \
                 `brit-build-ref build put --step {} --inputs-hash {}` \
                 (genesis/orchestrator/gate-evidence.mjs recordEvidence)",
                self.step, self.inputs_hash
            ))
        };
        if record.deterministic != self.method.deterministic {
            return Err(refuse(
                "the record's determinism is not its method's".into(),
            ));
        }
        if self.key().map_err(refuse)? != record.key {
            return Err(refuse("the record is keyed for another closure".into()));
        }
        let found = self.find().map_err(refuse)?;
        let stands = found.rows.iter().any(|row| {
            row.attestation.success == Some(true)
                && row.attestation.agent_id.as_deref() == Some(record.computed_by.as_str())
                && self
                    .record_of(row)
                    .is_ok_and(|held| held.output == record.output)
        });
        if stands {
            Ok(())
        } else {
            Err(refuse(
                "no green attestation by this agent with this output".into(),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(agent: &str, at: &str, success: bool, commit: &str) -> Row {
        Row {
            commit: Some(commit.into()),
            attestation: Attestation {
                agent_id: Some(agent.into()),
                built_at: Some(at.into()),
                success: Some(success),
                output_cid: Vec::new(),
                signature: String::new(),
                epoch: None,
                scheme: None,
                key: Vec::new(),
                sig: Vec::new(),
                commit: None,
            },
        }
    }

    fn ctx() -> ReuseContext {
        ReuseContext {
            mode: Some("reuse".into()),
            enabled: true,
            self_id: Some("me".into()),
            dirty: Some(false),
            commit: "HEAD".into(),
        }
    }

    fn same(_: &str) -> Result<(), String> {
        Ok(())
    }

    /// A stand-in `brit-build-ref` that prints exactly what the contract says and exits as it
    /// does; written where the test runs, never in the tree.
    fn stub(dir: &Path, name: &str, stdout: &str, stderr: &str, code: i32) -> PathBuf {
        let mut script = String::from("#!/bin/sh\n");
        if !stdout.is_empty() {
            script.push_str(&format!("cat <<'BRIT_OUT'\n{stdout}\nBRIT_OUT\n"));
        }
        if !stderr.is_empty() {
            script.push_str(&format!("cat >&2 <<'BRIT_ERR'\n{stderr}\nBRIT_ERR\n"));
        }
        script.push_str(&format!("exit {code}\n"));
        executable_script(dir, name, &script)
    }

    /// Write `script` as an executable in `dir` and wait out the ETXTBSY window before returning.
    fn executable_script(dir: &Path, name: &str, script: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Tests run on many threads: a sibling test may fork while this file is still open
        // for writing and hold the inherited descriptor until its own exec, so exec'ing the
        // stub can fail ETXTBSY for a few microseconds (seen once under a pre-push plate).
        // Probe it until that window has closed; the probe's output is discarded.
        for _ in 0..200 {
            match Command::new(&path).output() {
                Err(error) if error.raw_os_error() == Some(26) => {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                _ => break,
            }
        }
        path
    }

    const OLD_SIGNER_STDERR: &str = "error: unrecognized subcommand 'signer'\n\n\
        Usage: brit-build-ref [OPTIONS] <COMMAND>\n\n\
        For more information, try '--help'.";

    fn find_row(commit: &str) -> String {
        format!(
            r#"{{"commit":"{commit}","attestation":{{"agentId":"6d65","buildDurationMs":1200,"builtAt":"2026-10-26T10:00:00Z","hardwareProfile":"x","inputsHash":"k","manifestCid":[1,85,18,32],"outputCid":[1,85,18,32],"signature":"00","stepName":"gate:x","success":true}}}}"#
        )
    }

    #[test]
    fn a_note_brit_names_unverifiable_is_absent_and_the_rest_stand() {
        let dir = tempfile::tempdir().unwrap();
        let stdout = format!("[{},{}]", find_row("aaaa1111"), find_row("bbbb2222"));
        let stderr = "unverifiable: bbbb2222 signature does not verify against agentId \"6d65\"\n\
                      unverifiable: cccc3333 stepName \"gate:y\" does not match this ref's \"gate:x\"";
        let bin = stub(dir.path(), "brit-build-ref", &stdout, stderr, 0);
        let found = find_rows(&bin, dir.path(), "gate:x", "k").unwrap();
        let commits: Vec<&str> = found
            .rows
            .iter()
            .map(|row| row.commit.as_deref().unwrap())
            .collect();
        assert_eq!(commits, ["aaaa1111"], "a refused note is never a hit");
        assert_eq!(
            found.unverifiable,
            [
                Unverifiable {
                    commit: "bbbb2222".into(),
                    reason: "signature does not verify against agentId \"6d65\"".into(),
                },
                Unverifiable {
                    commit: "cccc3333".into(),
                    reason: "stepName \"gate:y\" does not match this ref's \"gate:x\"".into(),
                },
            ]
        );
        assert_eq!(found.rows[0].attestation.output_cid, [1, 85, 18, 32]);
    }

    fn v2_row(commit: &str, epoch: u64) -> String {
        format!(
            r#"{{"commit":"{commit}","attestation":{{"agentId":"6d65","builtAt":"2026-10-26T10:00:00Z","epoch":{epoch},"key":[237,1,109,101],"outputCid":[1,85,18,32],"scheme":0,"sig":[146,50,191],"stepName":"gate:x","success":true}}}}"#
        )
    }

    #[test]
    fn epoch_one_row_reads_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let bin = stub(
            dir.path(),
            "brit-build-ref",
            &format!("[{}]", find_row("aaaa1111")),
            "",
            0,
        );
        let found = find_rows(&bin, dir.path(), "gate:x", "k").unwrap();
        assert_eq!(found.rows.len(), 1);
        assert!(found.held.is_empty());
        let at = &found.rows[0].attestation;
        assert_eq!(at.epoch_kind(), NoteEpoch::V1);
        assert_eq!(at.witness_sig(), "00");
    }

    #[test]
    fn epoch_two_row_is_admitted_with_sig_key_and_scheme_carried() {
        let dir = tempfile::tempdir().unwrap();
        let bin = stub(
            dir.path(),
            "brit-build-ref",
            &format!("[{}]", v2_row("aaaa1111", 2)),
            "",
            0,
        );
        let found = find_rows(&bin, dir.path(), "gate:x", "k").unwrap();
        assert_eq!(found.rows.len(), 1, "an envelope row is a row");
        assert!(found.held.is_empty());
        let at = &found.rows[0].attestation;
        assert_eq!(at.epoch_kind(), NoteEpoch::V2);
        assert_eq!(at.signature, "", "an envelope row has no `signature`");
        assert_eq!(at.witness_sig(), "brit@2/0/ed016d65/9232bf");
        assert_eq!(at.agent_id.as_deref(), Some("6d65"));
    }

    /// An epoch-3 row: the epoch-2 envelope plus the signed `commit`.
    fn v3_row(attached: &str, signed: Option<&str>) -> String {
        let signed = signed.map_or(String::new(), |c| format!(r#""commit":"{c}","#));
        format!(
            r#"{{"commit":"{attached}","attestation":{{"agentId":"6d65","builtAt":"2026-10-26T10:00:00Z",{signed}"epoch":3,"key":[237,1,109,101],"outputCid":[1,85,18,32],"scheme":0,"sig":[146,50,191],"stepName":"gate:x","success":true}}}}"#
        )
    }

    #[test]
    fn epoch_three_row_signed_for_its_own_commit_is_admitted() {
        let dir = tempfile::tempdir().unwrap();
        let bin = stub(
            dir.path(),
            "brit-build-ref",
            &format!("[{}]", v3_row("aaaa1111", Some("aaaa1111"))),
            "",
            0,
        );
        let found = find_rows(&bin, dir.path(), "gate:x", "k").unwrap();
        assert_eq!(found.rows.len(), 1);
        assert!(found.held.is_empty() && found.unverifiable.is_empty());
        let at = &found.rows[0].attestation;
        assert_eq!(at.epoch_kind(), NoteEpoch::V3);
        assert_eq!(at.witness_sig(), "brit@3/0/ed016d65/9232bf");
    }

    #[test]
    fn epoch_three_row_signed_for_another_commit_is_a_miss_said_once_never_a_veto() {
        let dir = tempfile::tempdir().unwrap();
        for signed in [Some("bbbb2222"), None] {
            let stdout = format!("[{},{}]", v3_row("aaaa1111", signed), find_row("cccc3333"));
            let bin = stub(dir.path(), "brit-build-ref", &stdout, "", 0);
            let found = find_rows(&bin, dir.path(), "gate:x", "k").unwrap();
            let commits: Vec<&str> = found
                .rows
                .iter()
                .map(|r| r.commit.as_deref().unwrap())
                .collect();
            assert_eq!(commits, ["cccc3333"], "the misplaced row is a miss");
            assert_eq!(found.held.len(), 1);
            assert_eq!(found.held[0].commit, "aaaa1111");
            assert!(found.held[0]
                .reason
                .starts_with("misplaced-attestation: aaaa1111 signed commit"));
            assert!(found.unverifiable.is_empty(), "never a veto");
        }
    }

    #[test]
    fn a_misplaced_line_on_stderr_is_held_once() {
        let dir = tempfile::tempdir().unwrap();
        let stderr = "misplaced-attestation: aaaa1111 signed commit bbbb2222";
        let bin = stub(dir.path(), "brit-build-ref", "[]", stderr, 0);
        let found = find_rows(&bin, dir.path(), "gate:x", "k").unwrap();
        assert!(found.rows.is_empty() && found.unverifiable.is_empty());
        assert_eq!(
            found.held,
            [Held {
                commit: "aaaa1111".into(),
                reason: stderr.into()
            }]
        );
    }

    #[test]
    fn unknown_epoch_is_held_never_a_row() {
        let dir = tempfile::tempdir().unwrap();
        let stdout = format!("[{},{}]", v2_row("aaaa1111", 7), find_row("bbbb2222"));
        let stderr = "held: cccc3333 note epoch 9 is not implemented by this reader";
        let bin = stub(dir.path(), "brit-build-ref", &stdout, stderr, 0);
        let found = find_rows(&bin, dir.path(), "gate:x", "k").unwrap();
        let commits: Vec<&str> = found
            .rows
            .iter()
            .map(|r| r.commit.as_deref().unwrap())
            .collect();
        assert_eq!(commits, ["bbbb2222"]);
        assert_eq!(
            found.held,
            [
                Held {
                    commit: "cccc3333".into(),
                    reason: "note epoch 9 is not implemented by this reader".into()
                },
                Held {
                    commit: "aaaa1111".into(),
                    reason: "note epoch 7 is not implemented by this reader".into()
                },
            ]
        );
        assert!(found.unverifiable.is_empty(), "held is not unverifiable");
    }

    #[test]
    fn note_epochs_equal_the_declared_file() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../genesis/orchestrator/scripts/build-note-epochs.json");
        let declared: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let epochs: Vec<u64> = declared["epochs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n.as_u64().unwrap())
            .collect();
        assert_eq!(epochs, BUILD_NOTE_EPOCHS);
        assert_eq!(declared["commitReadFloor"]["gate"], 3);
    }

    #[test]
    fn a_find_miss_is_empty_and_a_failed_git_read_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let miss = stub(dir.path(), "miss", "[]", "", 0);
        let found = find_rows(&miss, dir.path(), "gate:x", "k").unwrap();
        assert!(found.rows.is_empty() && found.unverifiable.is_empty());
        let failed = stub(
            dir.path(),
            "failed",
            "",
            "Error: git command failed: git notes --ref refs/notes/brit/build/gate%3Ax list: \
             fatal: not a git repository",
            1,
        );
        let why = find_rows(&failed, dir.path(), "gate:x", "k").unwrap_err();
        assert_eq!(
            why,
            "build find failed: Error: git command failed: git notes --ref \
             refs/notes/brit/build/gate%3Ax list: fatal: not a git repository"
        );
    }

    #[test]
    fn parse_unverifiable_reads_only_its_lines() {
        let lines = "no build ref found for step=gate:x commit=HEAD\n\
                     unverifiable: aaaa1111 does not decode: unknown field `trusted`\n";
        assert_eq!(
            parse_unverifiable(lines),
            [Unverifiable {
                commit: "aaaa1111".into(),
                reason: "does not decode: unknown field `trusted`".into(),
            }]
        );
        assert!(parse_unverifiable("[]\n").is_empty());
    }

    #[test]
    fn build_ref_name_encodes_as_brit_does() {
        assert_eq!(build_ref_name("gate:x"), "refs/notes/brit/build/gate%3Ax");
        assert_eq!(
            build_ref_name("a b..c@d"),
            "refs/notes/brit/build/a%20b%2E%2Ec%40d"
        );
    }

    #[test]
    fn signer_json_is_read_first() {
        let dir = tempfile::tempdir().unwrap();
        let id = "6d65".repeat(16);
        let keyed = stub(
            dir.path(),
            "keyed",
            &format!(r#"{{"agentId":"{id}"}}"#),
            "",
            0,
        );
        assert_eq!(
            signer(&keyed, dir.path()).unwrap(),
            Signer::Known(Some(id.clone()))
        );
        let keyless = stub(dir.path(), "keyless", r#"{"agentId":null}"#, "", 0);
        assert_eq!(signer(&keyless, dir.path()).unwrap(), Signer::Known(None));
        assert_eq!(
            self_id_from(Signer::Known(Some(id.clone())), Some("file".into())),
            Some(id)
        );
        assert_eq!(self_id_from(Signer::Known(None), Some("file".into())), None);
    }

    #[test]
    fn a_brit_without_signer_leaves_the_callers_reading_of_the_key() {
        let dir = tempfile::tempdir().unwrap();
        let old = stub(dir.path(), "old", "", OLD_SIGNER_STDERR, 2);
        assert_eq!(signer(&old, dir.path()).unwrap(), Signer::Unsupported);
        assert_eq!(
            self_id_from(Signer::Unsupported, Some("file".into())),
            Some("file".into())
        );
        assert_eq!(self_id_from(Signer::Unsupported, None), None);
    }

    #[test]
    fn a_brit_that_cannot_load_the_key_leaves_no_key() {
        let dir = tempfile::tempdir().unwrap();
        let broken = stub(
            dir.path(),
            "broken",
            "",
            "Error: cannot load the repository signer key\n\nCaused by:\n    seed has 31 bytes",
            1,
        );
        let answer = signer(&broken, dir.path()).unwrap();
        assert_eq!(
            answer,
            Signer::Failed("Error: cannot load the repository signer key".into())
        );
        assert_eq!(self_id_from(answer, Some("file".into())), None);
    }

    /// The signer is consulted only once the mode and the policy list would let it decide: a
    /// report-only or unlisted project spawns no `signer --json`, and its context stands as is.
    #[test]
    fn the_signer_is_asked_only_under_reuse_for_an_enabled_project() {
        assert!(asks_signer(&ctx()));
        assert!(!asks_signer(&ReuseContext {
            mode: None,
            ..ctx()
        }));
        assert!(!asks_signer(&ReuseContext {
            mode: Some("report".into()),
            ..ctx()
        }));
        assert!(!asks_signer(&ReuseContext {
            enabled: false,
            ..ctx()
        }));
    }

    fn bound_green(commit: &str) -> Row {
        let mut green = row("me", "2026-10-26T11:00:00Z", true, commit);
        green.attestation.epoch = Some(3.into());
        green.attestation.scheme = Some(0);
        green.attestation.key = vec![1; 34];
        green.attestation.sig = vec![2; 64];
        green.attestation.commit = Some(commit.into());
        green
    }

    #[test]
    fn reuse_requires_a_bound_commit_before_selection() {
        let full = "a".repeat(40);
        for epoch in [
            None,
            Some(1.into()),
            Some(2.into()),
            Some(4.into()),
            Some("3".into()),
        ] {
            let mut green = bound_green(&full);
            green.attestation.epoch = epoch;
            assert!(reusable(&[green], &ctx(), |_| panic!("selected wrong epoch")).is_err());
        }
        for bad in ["", "abcd", &"z".repeat(40), &"a".repeat(41)] {
            assert!(reusable(&[bound_green(bad)], &ctx(), |_| panic!(
                "selected malformed id"
            ))
            .is_err());
        }
        let mut missing = bound_green(&full);
        missing.commit = None;
        let mut unsigned = bound_green(&full);
        unsigned.attestation.sig.clear();
        let mut copied = bound_green(&full);
        copied.attestation.commit = Some("b".repeat(40));
        let mut legacy = bound_green(&full);
        legacy.attestation.commit = None;
        for bad in [missing, unsigned, copied, legacy] {
            assert!(reusable(&[bad], &ctx(), |_| panic!("selected unbound note")).is_err());
        }
        for id in [full, "b".repeat(64)] {
            reusable(&[bound_green(&id)], &ctx(), |selected| {
                assert_eq!(selected, id);
                Ok(())
            })
            .unwrap();
        }
    }

    #[test]
    fn reuse_follows_reusable_hit_rule_for_rule() {
        let green = [bound_green(&"a".repeat(40))];
        let refused = |rows: &[Row], ctx: &ReuseContext| reusable(rows, ctx, same).unwrap_err();
        assert_eq!(
            refused(
                &green,
                &ReuseContext {
                    mode: None,
                    ..ctx()
                }
            ),
            "report-only"
        );
        assert_eq!(
            refused(
                &green,
                &ReuseContext {
                    enabled: false,
                    ..ctx()
                }
            ),
            "project not enabled for reuse"
        );
        assert_eq!(
            refused(
                &green,
                &ReuseContext {
                    self_id: None,
                    ..ctx()
                }
            ),
            "no workspace key"
        );
        assert_eq!(refused(&[], &ctx()), "no attestation for this closure yet");
        // The newest decides: a red after a green is not reusable.
        let red_after = [
            row("me", "2026-10-26T10:00:00Z", true, "c1"),
            row("me", "2026-10-26T11:00:00Z", false, "c2"),
        ];
        assert_eq!(refused(&red_after, &ctx()), "newest attestation is red");
        let theirs = [row("0123456789abcdef", "2026-10-26T10:00:00Z", true, "c1")];
        assert_eq!(
            refused(&theirs, &ctx()),
            "signer 0123456789ab is not this workspace"
        );
        assert_eq!(
            refused(
                &green,
                &ReuseContext {
                    dirty: Some(true),
                    ..ctx()
                }
            ),
            "declared inputs dirty"
        );
        assert_eq!(
            refused(
                &green,
                &ReuseContext {
                    dirty: None,
                    ..ctx()
                }
            ),
            "working tree state unknown"
        );
        let mut copied = bound_green(&"a".repeat(40));
        copied.attestation.commit = Some("b".repeat(40));
        assert_eq!(
            refused(&[copied], &ctx()),
            "gate attestation lacks a matching signed commit"
        );
        assert_eq!(
            reusable(&green, &ctx(), |_| Err("changed".into())).unwrap_err(),
            "changed"
        );
        let green_after = [
            row("me", "2026-10-26T10:00:00Z", false, "c1"),
            bound_green(&"b".repeat(40)),
        ];
        let admitted = reusable(&green_after, &ctx(), same).unwrap();
        assert_eq!(admitted.commit, Some("b".repeat(40)));
    }

    #[test]
    fn an_attested_commit_with_another_tree_is_never_reused() {
        let repo = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| {
            let out = Command::new("git")
                .arg("-C")
                .arg(repo.path())
                .args(args)
                .output()
                .unwrap();
            assert!(out.status.success(), "git {args:?}");
            String::from_utf8(out.stdout).unwrap().trim().to_string()
        };
        git(&["init", "-q"]);
        git(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "a",
        ]);
        let first = git(&["rev-parse", "HEAD"]);
        git(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "b",
        ]);
        let empty = git(&["rev-parse", "HEAD"]);
        std::fs::write(repo.path().join("f"), "x").unwrap();
        git(&["add", "f"]);
        git(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "-m",
            "c",
        ]);
        let changed = git(&["rev-parse", "HEAD"]);
        assert!(unchanged_since(repo.path(), &empty)(&first).is_ok());
        let refused = unchanged_since(repo.path(), &changed)(&first).unwrap_err();
        assert!(
            refused.contains("changed since attested commit (f)"),
            "{refused}"
        );
        assert_eq!(
            unchanged_since(repo.path(), &changed)("").unwrap_err(),
            "attested commit unreadable"
        );
    }

    /// Strip everything a parent process could pass that changes which repository or config git
    /// reads — inherited `GIT_CONFIG_*` entries, `GIT_CONFIG_PARAMETERS`, `GIT_DIR`,
    /// `GIT_WORK_TREE`, `SUDO_UID` — except entries the command sets itself, and turn off the
    /// global and system config so a host `safe.directory=*` cannot stand in for the declaration.
    fn isolate(command: &mut Command) -> &mut Command {
        let explicit: Vec<std::ffi::OsString> = command
            .get_envs()
            .filter(|(_, value)| value.is_some())
            .map(|(key, _)| key.to_owned())
            .collect();
        for (key, _) in env::vars_os() {
            let name = key.to_string_lossy();
            let steers_git = name.starts_with("GIT_CONFIG_KEY_")
                || name.starts_with("GIT_CONFIG_VALUE_")
                || matches!(
                    name.as_ref(),
                    "GIT_CONFIG_COUNT"
                        | "GIT_CONFIG_PARAMETERS"
                        | "GIT_CONFIG"
                        | "GIT_DIR"
                        | "GIT_WORK_TREE"
                        | "GIT_COMMON_DIR"
                        | "GIT_INDEX_FILE"
                        | "SUDO_UID"
                );
            if steers_git && !explicit.contains(&key) {
                command.env_remove(&key);
            }
        }
        command
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
    }

    fn isolated(mut command: Command) -> std::process::Output {
        isolate(&mut command).output().unwrap()
    }

    /// A scratch checkout with one commit, and a declaration file for it outside the checkout.
    struct Declared {
        _dir: tempfile::TempDir,
        repo: PathBuf,
        file: PathBuf,
        head: String,
    }

    fn declared_checkout() -> Declared {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().canonicalize().unwrap();
        let repo = base.join("repo");
        std::fs::create_dir(&repo).unwrap();
        let git = |args: &[&str]| {
            let mut command = Command::new("git");
            command.arg("-C").arg(&repo).args(args);
            let out = isolated(command);
            assert!(out.status.success(), "git {args:?}");
            String::from_utf8(out.stdout).unwrap().trim().to_string()
        };
        git(&["init", "-q"]);
        git(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "a",
        ]);
        let head = git(&["rev-parse", "HEAD"]);
        let file = base.join("device").join("trusted-checkouts");
        std::fs::create_dir(file.parent().unwrap()).unwrap();
        std::fs::write(&file, format!("{}\n", repo.display())).unwrap();
        Declared {
            _dir: dir,
            repo,
            file,
            head,
        }
    }

    /// The declarations at `d.file`, as if this process passed on no `GIT_CONFIG_COUNT`.
    fn trust_of(d: &Declared) -> DeclaredTrust {
        DeclaredTrust::at(&d.file).inheriting(None)
    }

    fn args_of(command: &Command) -> Vec<String> {
        command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    }

    /// The `GIT_CONFIG_*` entries the command sets, by name.
    fn config_env_of(command: &Command) -> BTreeMap<String, String> {
        command
            .get_envs()
            .filter_map(|(k, v)| {
                let k = k.to_string_lossy().into_owned();
                k.starts_with("GIT_CONFIG_")
                    .then(|| v.map(|v| (k, v.to_string_lossy().into_owned())))
                    .flatten()
            })
            .collect()
    }

    #[test]
    fn brit_spawns_carry_the_declared_trust_for_the_repo() {
        let d = declared_checkout();
        let bin = Path::new("/bin/brit-build-ref");
        let root = d.repo.display().to_string();
        for (inherited, index) in [(None, 0), (Some("2"), 2)] {
            let trust = trust_of(&d).inheriting(inherited.map(Into::into));
            let expected = BTreeMap::from([
                (
                    format!("GIT_CONFIG_KEY_{index}"),
                    "safe.directory".to_string(),
                ),
                (format!("GIT_CONFIG_VALUE_{index}"), root.clone()),
                ("GIT_CONFIG_COUNT".to_string(), (index + 1).to_string()),
            ]);
            for command in [
                find_command(bin, &d.repo, "gate:x", "k", &trust),
                signer_command(bin, &d.repo, &trust),
            ] {
                assert_eq!(config_env_of(&command), expected);
                assert!(
                    !args_of(&command)
                        .iter()
                        .any(|a| a.contains("safe.directory")),
                    "brit takes trust through the environment, not as an argument"
                );
            }
        }
        assert_eq!(
            args_of(&find_command(bin, &d.repo, "gate:x", "k", &trust_of(&d)))[2..],
            ["build", "find", "--step", "gate:x", "--inputs-hash", "k"]
        );
    }

    #[test]
    fn git_diff_carries_the_declared_trust_as_arguments() {
        let d = declared_checkout();
        let command = diff_command(&d.repo, "a", "b", &trust_of(&d));
        assert_eq!(
            args_of(&command)[..2],
            [
                "-c".to_string(),
                format!("safe.directory={}", d.repo.display())
            ]
        );
        assert_eq!(
            args_of(&command)[2..],
            [
                "-C".to_string(),
                d.repo.display().to_string(),
                "diff".into(),
                "--name-only".into(),
                "a".into(),
                "b".into()
            ]
        );
    }

    #[test]
    fn an_undeclared_or_other_checkout_gets_no_trust() {
        let d = declared_checkout();
        let elsewhere = tempfile::tempdir().unwrap();
        std::fs::write(&d.file, format!("{}\n", elsewhere.path().display())).unwrap();
        let bin = Path::new("/bin/brit-build-ref");
        for trust in [trust_of(&d), DeclaredTrust::none().inheriting(None)] {
            let find = find_command(bin, &d.repo, "gate:x", "k", &trust);
            assert!(config_env_of(&find).is_empty());
            assert!(config_env_of(&signer_command(bin, &d.repo, &trust)).is_empty());
            let diff = diff_command(&d.repo, "a", "b", &trust);
            assert!(!args_of(&diff).iter().any(|a| a.contains("safe.directory")));
            assert!(!args_of(&diff).iter().any(|a| a.contains('*')));
        }
    }

    /// A child that fails while the declaration could not be applied says why, in the message it
    /// already returns; a healthy or absent declaration adds nothing to it.
    #[test]
    fn a_failed_child_names_the_trust_that_could_not_be_applied() {
        use std::os::unix::fs::PermissionsExt;
        let d = declared_checkout();
        std::fs::set_permissions(&d.file, std::fs::Permissions::from_mode(0o666)).unwrap();
        let refused = trust_of(&d);
        let dir = tempfile::tempdir().unwrap();
        let failed = stub(
            dir.path(),
            "failed",
            "",
            "fatal: detected dubious ownership",
            1,
        );

        let why = find_rows_with(&failed, &d.repo, "gate:x", "k", &refused).unwrap_err();
        assert!(
            why.starts_with("build find failed: fatal: detected dubious ownership; no declared trust applied: the checkout-trust declaration"),
            "{why}"
        );
        let Signer::Failed(why) = signer_with(&failed, &d.repo, &refused).unwrap() else {
            panic!("signer failed");
        };
        assert!(
            why.starts_with("fatal: detected dubious ownership; no declared trust applied: "),
            "{why}"
        );
        let why = unchanged_since_with(&d.repo, "no-such-commit", refused.clone())("also-missing")
            .unwrap_err();
        assert!(
            why.starts_with("attested commit unreadable; no declared trust applied: "),
            "{why}"
        );
        let unresolved = DeclaredTrust::device_with(&|_| None);
        let why = find_rows_with(&failed, &d.repo, "gate:x", "k", &unresolved).unwrap_err();
        assert!(
            why.contains("; no declared trust applied: device trust file not located"),
            "{why}"
        );

        // The ordinary states say nothing extra.
        std::fs::set_permissions(&d.file, std::fs::Permissions::from_mode(0o600)).unwrap();
        for trust in [trust_of(&d), DeclaredTrust::none()] {
            assert_eq!(
                find_rows_with(&failed, &d.repo, "gate:x", "k", &trust).unwrap_err(),
                "build find failed: fatal: detected dubious ownership"
            );
        }
    }

    /// Hand the scratch checkout to another uid, so git sees it as dubiously owned. Only root can.
    fn hand_to_another_uid(repo: &Path) {
        fn walk(path: &Path) -> std::io::Result<()> {
            std::os::unix::fs::lchown(path, Some(65534), Some(65534))?;
            if path.is_dir() && !path.is_symlink() {
                for entry in std::fs::read_dir(path)? {
                    walk(&entry?.path())?;
                }
            }
            Ok(())
        }
        walk(repo).expect("staging the cross-uid checkout needs root (run with --ignored as root)");
    }

    fn stderr_of(out: &std::process::Output) -> String {
        String::from_utf8_lossy(&out.stderr).into_owned()
    }

    #[test]
    #[ignore = "needs root to chown a scratch repo to another uid"]
    fn a_checkout_another_uid_owns_is_read_with_only_the_device_declaration() {
        let d = declared_checkout();
        hand_to_another_uid(&d.repo);
        let trust = trust_of(&d);
        let none = DeclaredTrust::none().inheriting(None);
        let rev_parse = |trust: &DeclaredTrust| {
            let mut command = Command::new("git");
            command
                .args(trust.git_args(&d.repo))
                .arg("-C")
                .arg(&d.repo)
                .args(["rev-parse", "--git-dir"]);
            isolated(command)
        };

        // git, given the `-c` pair: refused for its owner without it, read with it.
        let refused = rev_parse(&none);
        assert!(
            stderr_of(&refused).contains("dubious ownership"),
            "{}",
            stderr_of(&refused)
        );
        assert!(rev_parse(&trust).status.success());
        // `git diff` on an untrusted checkout falls out of repository mode and reports the commit
        // as inaccessible rather than naming ownership (the rev-parse above names the cause).
        let refused = isolated(diff_command(&d.repo, &d.head, &d.head, &none));
        assert!(
            stderr_of(&refused).contains("Could not access"),
            "{}",
            stderr_of(&refused)
        );
        let read = isolated(diff_command(&d.repo, &d.head, &d.head, &trust));
        assert!(read.status.success(), "{}", stderr_of(&read));

        // A child that runs git itself, given the GIT_CONFIG_* entries.
        let bin_dir = tempfile::tempdir().unwrap();
        let bin = executable_script(
            bin_dir.path(),
            "brit-build-ref",
            "#!/bin/sh\ngit -C \"$2\" rev-parse --show-toplevel >/dev/null || exit 1\necho '[]'\n",
        );
        let refused = isolated(find_command(&bin, &d.repo, "gate:x", "k", &none));
        assert!(
            stderr_of(&refused).contains("dubious ownership"),
            "{}",
            stderr_of(&refused)
        );
        let found = isolated(find_command(&bin, &d.repo, "gate:x", "k", &trust));
        assert!(found.status.success(), "{}", stderr_of(&found));
        assert_eq!(String::from_utf8_lossy(&found.stdout).trim(), "[]");
    }

    fn method_named(name: &str) -> MethodDescriptor {
        MethodDescriptor {
            name: name.into(),
            tools: BTreeMap::new(),
            flags: Vec::new(),
            params: None,
            exec: None,
            step: Some("gate:x".into()),
            embedder: None,
            view: Vec::new(),
            non_path_inputs: BTreeMap::new(),
            deterministic: true,
        }
    }

    /// An index opened on one closure and one method. It has no `brit-build-ref`, so anything
    /// that reaches brit errors: an answer from it was given before brit was asked.
    fn index_without_brit() -> BritIndex {
        let root = serde_json::to_value(BlobCid::compute(b"projected")).unwrap();
        BritIndex {
            build_ref: None,
            repo: PathBuf::from("/nonexistent"),
            step: "gate:x".into(),
            inputs_hash: "k".into(),
            input: TreeView::new(BlobCid::compute(b"closure"), &eprfs_core::View::whole()),
            projected: serde_json::from_value(root).unwrap(),
            method: method_named("brit-gate"),
            ctx: ctx(),
            last: Mutex::new(None),
        }
    }

    /// A green epoch-1 build note as brit's `find` returns it, with a real output CID.
    fn converted_row() -> Row {
        let mut converted = row("6d65", "2026-10-26T10:00:00Z", true, "aaaa1111");
        let output = BlobCid::compute_raw(b"out").to_string();
        converted.attestation.output_cid = cid::Cid::try_from(output.as_str()).unwrap().to_bytes();
        converted
    }

    /// Station C adversarial review 2026-12-17, F4: the converted-note guards had no test. A
    /// converted (unsigned) build note is keyed by its index, never by anything the note says.
    #[test]
    fn a_converted_note_carries_its_index_key_and_no_signature() {
        let index = index_without_brit();
        let record = index.record_of(&converted_row()).unwrap();
        assert_eq!(record.key, index.key().unwrap());
        assert_eq!(record.key.method, index.method.cid().unwrap());
        assert_eq!(
            record.key.input,
            KeyInput::Projected(index.projected.clone())
        );
        assert_eq!(record.basis, DerivationBasis::Computed);
        assert_eq!(record.computed_by, "6d65");
        assert!(
            matches!(record.witness, Witness::Attestation { .. }),
            "a conversion carries a pointer to the note, never a signature"
        );
    }

    /// F4: asked under another method or another input, the index answers not recorded with
    /// its reason, before brit is read, so a converted note never stands for them.
    #[test]
    fn a_converted_note_never_answers_for_a_substituted_method_or_input() {
        let index = index_without_brit();
        let refused = |at: &TreeView, method: &MethodDescriptor, why: &str| {
            let decided = index
                .decide(at, method)
                .expect("answered before brit is asked");
            assert!(matches!(decided.lookup, DerivationLookup::NotRecorded));
            assert_eq!(decided.why.as_deref(), Some(why));
            assert!(decided.row.is_none());
        };
        refused(
            &index.input,
            &method_named("another-gate"),
            "this index answers only the method it was opened for",
        );
        let mut nondeterministic = index.method.clone();
        nondeterministic.deterministic = false;
        refused(
            &index.input,
            &nondeterministic,
            "this index answers only the method it was opened for",
        );
        let whole = eprfs_core::View::whole();
        refused(
            &TreeView::new(BlobCid::compute(b"another closure"), &whole),
            &index.method,
            "this index answers only the closure it was opened on",
        );
    }

    /// F4: a record for another method, another input or another determinism than the index's
    /// is refused before brit is read, so a converted note cannot be confirmed under them.
    #[test]
    fn a_record_for_a_substituted_method_input_or_determinism_is_refused_before_brit() {
        let index = index_without_brit();
        let honest = index.record_of(&converted_row()).unwrap();
        let refused = |record: &DerivationRecord, why: &str| {
            let error = futures::executor::block_on(index.record(record))
                .unwrap_err()
                .to_string();
            assert!(error.contains(why), "{error}");
            assert!(
                !error.contains("brit-build-ref not on"),
                "reached brit: {error}"
            );
        };
        let mut other_method = honest.clone();
        other_method.key.method = method_named("another-gate").cid().unwrap();
        refused(&other_method, "keyed for another closure");
        let mut other_input = honest.clone();
        other_input.key.input = KeyInput::Raw(BlobCid::compute_raw(b"another input"));
        refused(&other_input, "keyed for another closure");
        let mut other_determinism = honest;
        other_determinism.deterministic = false;
        refused(&other_determinism, "determinism is not its method's");
    }
}
