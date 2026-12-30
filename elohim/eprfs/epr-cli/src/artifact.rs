//! `epr artifact` — derivation artifacts this device builds, records and draws from its person's
//! other devices (artifact-store design §3).
//!
//! - `describe` writes the `mesh-build` method descriptor for one crate binary (§3.a.1): its
//!   tools, flags, declared view and non-path inputs. Its CID is the method CID.
//! - `key` computes the derivation key for a descriptor at this checkout's HEAD: `(method CID,
//!   input)`, and the key's own CID, which is what a build attestation's `inputs_hash` and a
//!   crossing record's `key` name.
//! - `put` records a built artifact (§3.a.3): the descriptor under its CID in the payload store,
//!   the brit build attestation, and one custody Produce through the tier put that is both this
//!   device's custody ledger and, with `--cross`, the `artifact-produce@1` crossing record.
//! - `fetch` asks this device's running `epr peer serve` to draw the artifact for the key from
//!   the person's other devices (§3.b), and answers the installed artifact or a typed gap.
//!
//! **The key input is the labelled interim (§3.a.2).** `KeyInput::Projected(project_view(...))`
//! needs the HEAD tree as an eprfs Tree v1 closure in a store, and no producer of one exists on this
//! tree yet (Track A's F1r). The input is therefore `KeyInput::Raw(<closure CID>)`, the
//! `epr bin` source-state closure form (`path\ttree-or-blob-oid\n` per declared view path at HEAD,
//! addressed under the byte profile), computed over the descriptor's own normalized view, and it
//! is labelled `basis-key:git-tree` wherever it is recorded. One function computes it, for the
//! producer and the consumer alike, so the two sides cannot derive two keys for one closure. A
//! closure with uncommitted changes inside the view has no key: the bytes would not be the HEAD
//! tree's.
//!
//! Host tool lines name the selected C driver, its target defaults and resolved link inputs.
//! System linkers enter only through a recorded selection; rustc's full identity accounts for
//! its bundled linker. `put` checks the ELF linker witness before recording any build evidence.

use crate::flow::ledger_view::LocalFlowStore;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use elohim_epr_rea::AgentRef;
use eprfs_core::{
    BlobCid, DerivationBasis, DerivationKey, DerivationRecord, EprRef, KeyInput, MethodDescriptor,
    TreePath, View, Witness,
};
use eprfs_peer::{
    ensure_queue_dir, fetch_cancel_path, fetch_done_path, fetch_queue_dir, fetch_request_path,
    key_cid, put_local_blob_with, put_method_record, read_queue_file, resolve_holders,
    resolve_output_holders, write_queue_file, Bytes, FetchAuthority, FetchDone, FetchFor, FetchGap,
    FetchRequest, FetchTransport, HeadTable, LocalBlobContext, Rules, ARTIFACT_PRODUCE_KIND,
    ARTIFACT_PRODUCE_MEASURE, FETCH_STALL, FETCH_TOTAL,
};
use serde::Serialize;

mod attestation;
mod cargo_project;
mod compiler_inputs;
mod custody;
mod describe;
mod destinations;
mod extract;
mod family;
pub(crate) mod gate_produce;
pub(crate) mod gate_use;
mod generated;
mod inputs;
mod isa_c;
mod isa_c_archive;
mod isa_c_evidence;
mod preflight;
mod reach;
mod requires;
mod storage_floor;
mod storage_make;
pub(crate) mod variants;
pub(crate) use requires::inline_doc as requires_inline_doc;
#[cfg(test)]
use requires::read_requires;
pub mod sysroot;
#[path = "artifact/sysroot_cli.rs"]
mod sysroot_cli;

use crate::device_key::{self, DeviceKey};
use crate::peer::{self, PeerCliError, ServeLock};

/// The method name every mesh build descriptor carries.
pub const MESH_BUILD: &str = "mesh-build";

/// The slot naming the interim key basis (§3.a.2): the input is a git-tree closure CID, not a
/// projected eprfs root.
pub const BASIS_KEY_SLOT: &str = "basis-key:git-tree";

/// The payload formats an epr release opens, carried on the epr bin's Produce.
pub(crate) const PAYLOAD_FORMATS_SLOT: &str = "env:payload-formats";

/// The exit code of a typed refusal: an unrecorded put, a fetch gap, a closure with no key. The
/// caller proceeds (the build succeeds unrecorded; the build runs locally).
pub const EXIT_GAP: u8 = 3;

/// Non-path inputs that change only how fast a build runs, never its bytes.
const RESOURCE_CAPS: [&str; 2] = ["CARGO_BUILD_JOBS", "RUST_TEST_THREADS"];

/// Why an `epr artifact` verb could not run.
#[derive(Debug, thiserror::Error)]
pub enum ArtifactError {
    #[error("invalid arguments: {0}")]
    InvalidArguments(String),
    /// A typed refusal: the work proceeds without the record or the fetch.
    #[error("{0}")]
    Gap(String),
    #[error(transparent)]
    SysrootLimit(#[from] sysroot::limits::Limit),
    #[error("sysroot script {path}: {reason}")]
    SysrootScript { path: String, reason: String },
    #[error("{0}")]
    Peer(#[from] PeerCliError),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid Requires number at {path}: {number}; expected a plain-decimal u64")]
    RequiresNumber { path: String, number: String },
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
}

type ArtifactResult<T> = Result<T, ArtifactError>;

pub fn usage() -> String {
    "usage: epr artifact <\n  \
     describe --project P --bin B [--features F] --rustflags R [--sources MANIFEST#STEP] \
     [--crate DIR] [--env K=V]... [--target-isa LEVEL] [--target-<name> VALUE]... [--repo ROOT] [--out FILE] \
     (the mesh-build method descriptor; target names: arch, isa, os, libc, cflags, sysroot)\n  \
     | key --method FILE [--repo ROOT] [--print input|key|lines] [--json] \
     (compute the derivation key at HEAD. Use --print lines for the exact input document before a build. A dirty view exits 3 and emits no lines)\n  \
     | conform LOCAL_BINARY SIBLING_BINARY SIBLING_NOTES_REPO --method FILE [--repo ROOT] [--handle H]\n  \
     | put --method FILE --input CID [--bytes PATH] --project P [--commit SHA] [--duration-ms N] \
     [--build-messages FILE] \
     [--requires FILE.json] [--repository NAME] [--cross] [--release CID --release-bin NAME] \
     [--repo ROOT] [--payload-store DIR] [--json] \
     (storage with target.sysroot builds internally using EPR_STORAGE_ARCHIVE, EPR_STORAGE_CACHE, EPR_STORAGE_GCC and CARGO_TARGET_DIR; omit --bytes and --build-messages. Record a built artifact: descriptor, brit build attestation, one custody Produce carrying \
     the reach derived from its inputs (self or private, never an argument) that crosses with \
     --cross unless private; extracts ELF Requires and evidence; --requires may only tighten; \
     Requires and evidence are stored locally, not yet served to siblings (K3 part 2: \
     explicit default-deny disclosure permission with admit, following K6 slice 1); \
     a declared target is recorded only as target.isa with target.cflags exactly \
     -march=<target.isa>, declared alike by pool-policy.json declared_targets at HEAD for the \
     method's triple and workspace, whose recorded CFLAGS_<triple> is target.cflags, and whose \
     --build-messages (the cargo --message-format=json output of the build of --bytes) show every \
     cc compile at that -march alone or a named exception, stamped env:isa-c=<target.isa>; \
     exits 3 `unrecorded: <reason>`)\n  \
     | sysroot pack --from DIR --triple T --out FILE [--json]\n  \
     | sysroot materialize --archive FILE --output CID --dest CACHE_DIR [--json]\n  \
     (verify the pinned archive and print the usable floor at CACHE_DIR/sysroots/CID/root)\n  \
     | sysroot put --archive FILE [--project P] [--requires FILE.json] [--repository NAME] [--cross] [--repo ROOT] [--payload-store DIR] [--json]\n  \
     | fetch (--method FILE | --output CID [--conformance-copy]) --dest PATH [--repo ROOT] [--handle H] [--transport tier|iroh-blobs] \
     [--stall S] [--total S] [--expect-output CID] [--json] \
     (on a method-key miss, admit the family's requirements, select the most specific target, \
     and verify its method over the local input before fetching; --output pins exact bytes; exits 3 `fetch gap: <kind>: <reason>`)\n  \
     | inputs show <key-or-descriptor> [--repo ROOT] [--payload-store DIR]\n  \
     | inputs diff <key-or-descriptor> --device <did:key> [--repo ROOT] [--handle H] \
     [--payload-store DIR] [--stall S] [--total S] \
     (verified input lines at reach self; descriptor FILE compares the newest Produce occurred_at of \
     the same method and source commit, refusing different-input time ties; key CID pins that exact key; \
     provenance on stderr; diff: - this device, + sibling, sorted without context; \
     exits 0 identical, 1 different, 3 refused/unavailable)\n  \
     | inputs diff <key-a> <key-b> [--documents DIR]... [--fetch] [--partial] [--json] [--repo ROOT] \
     [--handle H] [--payload-store DIR] [--stall S] [--total S] \
     (two explicit Produce keys, this device's or an admitted sibling's: each method and input \
     document is read from the payload store or a --documents DIR (files named by CID) and \
     verified against its own CID; every differing method field and ordered input line, - a, + b, \
     classed byte-affecting | key-only | unresolved with its reason, order-only moves shown as \
     such; --fetch draws missing sibling method and input documents through epr peer serve; a document \
     not held refuses naming its cure, --partial compares what is held; \
     exits 0 identical, 1 different, 3 refused/unavailable)\n  \
     | holders (--key CID | --output CID | --family CID) [--min N] [--json] [--repo ROOT] [--handle H]\n  \
     | requires --output CID [--write FILE] [--json] [--repo ROOT] [--handle H] [--payload-store DIR] \
     (the output's recorded requirement from this device's own store, never the network; `self` \
     only when this device's key recorded the Produce; exits 0 found or `unmeasured`, 2 unknown \
     output, 3 document not held locally, 4 MergeError)>"
        .to_string()
}

/// Entry point for `epr artifact …`.
pub fn run(args: &[String]) -> ArtifactResult<ExitCode> {
    let verb = args.first().map(String::as_str);
    if matches!(verb, Some("--help" | "-h" | "help")) {
        println!("{}", usage());
        return Ok(ExitCode::SUCCESS);
    }
    if matches!(verb, Some("conform" | "inputs"))
        && args.iter().any(|arg| arg == "--conformance-copy")
    {
        return Err(ArtifactError::InvalidArguments(
            "--conformance-copy belongs only to fetch --output".into(),
        ));
    }
    if verb == Some("conform") {
        return variants::run(&args[1..]);
    }
    if verb == Some("inputs") {
        return inputs::run(&args[1..]);
    }
    let sysroot_verb = (verb == Some("sysroot"))
        .then(|| args.get(1).map(String::as_str))
        .flatten();
    let options = Options::parse(
        args.get(if verb == Some("sysroot") { 2 } else { 1 }..)
            .unwrap_or_default(),
    )?;
    if options.conformance_copy
        && (verb != Some("fetch")
            || options.output.is_none()
            || options.method.is_some()
            || options.input.is_some()
            || options.key.is_some()
            || options.family.is_some()
            || options.expect_output.is_some()
            || options.transport != FetchTransport::Tier)
    {
        return Err(ArtifactError::InvalidArguments(
            "--conformance-copy requires fetch --output alone over tier".into(),
        ));
    }
    let raw_lines = verb == Some("key") && options.print.as_deref() == Some("lines");
    if raw_lines && options.json {
        return Err(ArtifactError::InvalidArguments(
            "--print lines cannot be combined with --json".into(),
        ));
    }
    let outcome = match verb {
        Some("sysroot") => sysroot_cli::run(sysroot_verb, &options),
        Some("describe") => describe::describe(&options),
        Some("key") => key(&options),
        Some("put") => put(&options),
        Some("fetch") => fetch(&options),
        Some("holders") => custody::holders(&options),
        Some("requires") => custody::requires(&options),
        Some(other) => {
            return Err(ArtifactError::InvalidArguments(format!(
                "unknown artifact verb `{other}`{}\n{}",
                crate::hint::did_you_mean(
                    other,
                    "epr artifact",
                    &["describe", "key", "put", "fetch", "holders", "requires"]
                ),
                usage()
            )))
        }
        None => return Err(ArtifactError::InvalidArguments(usage())),
    };
    match outcome {
        Err(
            error @ (ArtifactError::Gap(_)
            | ArtifactError::SysrootLimit(_)
            | ArtifactError::SysrootScript { .. }),
        ) => {
            let reason = error.to_string();
            if raw_lines {
                eprintln!("{reason}");
            } else if options.json {
                println!("{}", serde_json::json!({ "gap": reason }));
            } else {
                println!("{reason}");
            }
            Ok(ExitCode::from(EXIT_GAP))
        }
        other => other,
    }
}

#[derive(Debug, Default, Clone)]
struct Options {
    repo: PathBuf,
    from: Option<PathBuf>,
    triple: Option<String>,
    archive: Option<PathBuf>,
    project: Option<String>,
    repository: Option<String>,
    bin: Option<String>,
    features: Option<String>,
    rustflags: Option<String>,
    sources: Option<String>,
    crate_dir: Option<String>,
    env: Vec<String>,
    target: Vec<(String, String)>,
    out: Option<PathBuf>,
    write: Option<PathBuf>,
    method: Option<PathBuf>,
    requires: Option<PathBuf>,
    print: Option<String>,
    input: Option<String>,
    bytes: Option<PathBuf>,
    /// The cargo `--message-format=json` lines of the build that produced `bytes`: under a
    /// declared target, put's evidence of the C level (`isa_c_evidence`).
    build_messages: Option<PathBuf>,
    commit: Option<String>,
    /// The bin-store release these bytes are one bin of, stamped on the Produce as
    /// `env:release` with `env:release-bin`, so a sibling following that release finds it.
    release: Option<String>,
    release_bin: Option<String>,
    duration_ms: u64,
    conformance_copy: bool,
    update_bytes: Option<u64>,
    received: std::cell::Cell<u64>,
    cross: bool,
    payload_store: Option<PathBuf>,
    dest: Option<PathBuf>,
    handle: Option<String>,
    transport: FetchTransport,
    stall: Option<u64>,
    total: Option<u64>,
    /// Set only by [`fetch_update`]: when it stops waiting and withdraws the fetch.
    until: Option<Instant>,
    expect_output: Option<BlobCid>,
    key: Option<BlobCid>,
    family: Option<BlobCid>,
    output: Option<BlobCid>,
    min: Option<u64>,
    json: bool,
    /// Set only by in-process callers ([`fetch_output`]): stdout belongs to them, so the verb
    /// prints nothing of its own.
    quiet: bool,
}

impl Options {
    fn parse(args: &[String]) -> ArtifactResult<Options> {
        let mut options = Options {
            repo: PathBuf::from("."),
            ..Options::default()
        };
        let mut i = 0;
        while i < args.len() {
            // `--flag=value` carries its value inline and consumes no next argument; `--flag
            // value` takes the next argument as it is, even when it starts with `-`.
            let (flag, inline) = match args[i].split_once('=') {
                Some((flag, value)) if flag.starts_with("--") => (flag, Some(value.to_string())),
                _ => (args[i].as_str(), None),
            };
            match flag {
                "--json" | "--cross" | "--conformance-copy" if inline.is_some() => {
                    return Err(ArtifactError::InvalidArguments(format!(
                        "{flag} takes no value\n{}",
                        usage()
                    )))
                }
                "--json" => {
                    options.json = true;
                    i += 1;
                    continue;
                }
                "--conformance-copy" => {
                    options.conformance_copy = true;
                    i += 1;
                    continue;
                }
                "--cross" => {
                    options.cross = true;
                    i += 1;
                    continue;
                }
                _ => {}
            }
            let step = if inline.is_some() { 1 } else { 2 };
            let value = inline.or_else(|| args.get(i + 1).cloned()).ok_or_else(|| {
                ArtifactError::InvalidArguments(format!("{flag} needs a value\n{}", usage()))
            })?;
            let seconds = |value: &str| {
                value
                    .parse::<u64>()
                    .map_err(|e| ArtifactError::InvalidArguments(format!("{flag} {value}: {e}")))
            };
            match flag {
                "--from" => options.from = Some(PathBuf::from(value)),
                "--triple" => options.triple = Some(value),
                "--archive" => options.archive = Some(PathBuf::from(value)),
                "--repo" => options.repo = PathBuf::from(value),
                "--project" => options.project = Some(value),
                "--repository" => options.repository = Some(value),
                "--bin" => options.bin = Some(value),
                "--features" => options.features = Some(value),
                "--rustflags" => options.rustflags = Some(value),
                "--sources" => options.sources = Some(value),
                "--crate" => options.crate_dir = Some(value),
                "--env" => options.env.push(value),
                flag if flag.starts_with("--target-") => {
                    let name = format!("target.{}", &flag[9..]);
                    options.target.push((name, value));
                }
                "--out" => options.out = Some(PathBuf::from(value)),
                "--write" => options.write = Some(PathBuf::from(value)),
                "--method" => options.method = Some(PathBuf::from(value)),
                "--requires" => options.requires = Some(PathBuf::from(value)),
                "--print" => options.print = Some(value),
                "--input" => options.input = Some(value),
                "--bytes" => options.bytes = Some(PathBuf::from(value)),
                "--build-messages" => options.build_messages = Some(PathBuf::from(value)),
                "--commit" => options.commit = Some(value),
                "--release" => options.release = Some(value),
                "--release-bin" => options.release_bin = Some(value),
                "--duration-ms" => options.duration_ms = seconds(&value)?,
                "--payload-store" => options.payload_store = Some(PathBuf::from(value)),
                "--dest" => options.dest = Some(PathBuf::from(value)),
                "--handle" => options.handle = Some(value),
                "--expect-output" => options.expect_output = Some(custody::parse_cid(&value)?),
                "--key" => options.key = Some(custody::parse_cid(&value)?),
                "--family" => options.family = Some(custody::parse_cid(&value)?),
                "--output" => options.output = Some(custody::parse_cid(&value)?),
                "--min" => options.min = Some(seconds(&value)?),
                "--transport" => {
                    options.transport = match value.as_str() {
                        "tier" => FetchTransport::Tier,
                        "iroh-blobs" => FetchTransport::IrohBlobs,
                        other => {
                            return Err(ArtifactError::InvalidArguments(format!(
                                "--transport {other}: expected tier or iroh-blobs"
                            )))
                        }
                    }
                }
                "--stall" => options.stall = Some(seconds(&value)?),
                "--total" => options.total = Some(seconds(&value)?),
                other => {
                    return Err(ArtifactError::InvalidArguments(format!(
                        "unknown artifact argument `{other}`\n{}",
                        usage()
                    )))
                }
            }
            i += step;
        }
        options.repo = std::fs::canonicalize(&options.repo).unwrap_or(options.repo);
        Ok(options)
    }

    fn required<'a>(value: &'a Option<String>, flag: &str) -> ArtifactResult<&'a str> {
        value.as_deref().ok_or_else(|| {
            ArtifactError::InvalidArguments(format!("{flag} needs a value\n{}", usage()))
        })
    }
}

// ---------------------------------------------------------------------------
// the key
// ---------------------------------------------------------------------------

/// The derivation key of a descriptor at a checkout's HEAD.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClosureKey {
    pub method: BlobCid,
    pub input: BlobCid,
    /// The DAG-CBOR CID of the [`DerivationKey`].
    pub key_cid: BlobCid,
    pub basis: &'static str,
    pub head: String,
    /// Paths inside the view with uncommitted changes (`git status --porcelain`); a dirty closure
    /// has no usable key.
    pub dirty: Vec<String>,
    /// Ignored generated-output directories inside the view left out of the key because no
    /// tracked source names them ([`generated`]); never part of the key, so a clean checkout keys
    /// alike.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub excluded: Vec<String>,
    #[serde(skip)]
    pub key: DerivationKey,
    /// Exact bytes hashed for a mesh-build input; absent for the sysroot manifest basis.
    #[serde(skip)]
    pub input_lines: Option<String>,
}

fn git(repo: &Path, args: &[&str]) -> ArtifactResult<crate::process::CommandOutput> {
    crate::process::run("git", args, repo)
        .map_err(|e| ArtifactError::Gap(format!("git {} failed: {e}", args.join(" "))))
}

fn git_ok(repo: &Path, args: &[&str]) -> ArtifactResult<String> {
    let out = git(repo, args)?;
    if out.success {
        Ok(out.stdout)
    } else {
        Err(ArtifactError::Gap(format!(
            "git {} failed: {}",
            args.join(" "),
            out.stderr
        )))
    }
}

/// The `non_path_inputs` entry naming the crate directory (relative to the checkout), so the
/// closure can find every Cargo configuration file cargo reads for that crate.
pub const CRATE_INPUT: &str = "crate";

/// Build variables cargo reads that change where or how fast a build runs, never its bytes.
const BENIGN_BUILD_ENV: [&str; 7] = [
    "CARGO_HOME",
    "RUSTUP_HOME",
    "CARGO_TARGET_DIR",
    "CARGO_BUILD_JOBS",
    "RUST_TEST_THREADS",
    "RUST_BACKTRACE",
    "RUST_LOG",
];

/// The native toolchain variables a mesh build passes to cargo; `describe` records each one set.
pub const NATIVE_BUILD_ENV: [&str; 9] = [
    "CC",
    "CXX",
    "AR",
    "LIBCLANG_PATH",
    "PKG_CONFIG_PATH",
    "OPENSSL_DIR",
    "OPENSSL_LIB_DIR",
    "OPENSSL_INCLUDE_DIR",
    "PROTOC",
];

/// The C-family flag stems the cc crate reads, alone, `HOST_`/`TARGET_`-prefixed, or
/// `_<triple>`-suffixed in either spelling. cc 1.11.1 reads `CFLAGS`, `CXXFLAGS`, `ARFLAGS`
/// (lib.rs:4725) and `RANLIBFLAGS` (lib.rs:4774) through `envflags` over `target_envs`
/// (lib.rs:5452, 5482): `<var>_<target>`, `<var>_<target_u>`, `HOST_|TARGET_<var>`, `<var>`.
/// `CPPFLAGS` and `ASMFLAGS` are conservative project inputs.
const C_FAMILY_FLAGS: [&str; 7] = [
    "CFLAGS",
    "CXXFLAGS",
    "CPPFLAGS",
    "ASMFLAGS",
    "ARFLAGS",
    "RANLIBFLAGS",
    "CRATE_CC_NO_DEFAULTS",
];

/// The C tools cc 1.11.1 selects by `getenv_with_target_prefixes` (lib.rs:5464) in every spelling
/// of [`C_FAMILY_FLAGS`]: the compilers, the archiver and ranlib (`get_base_archiver_variant`,
/// lib.rs:4744, 4785, 4788), nvcc (lib.rs:4372), the MASM assembler (lib.rs:3716) and the C++
/// standard library (lib.rs:4608, 4685). Plain `CC`, `CXX` and `AR` are [`NATIVE_BUILD_ENV`].
const C_FAMILY_TOOLS: [&str; 8] = [
    "CC",
    "CXX",
    "AR",
    "RANLIB",
    "NVCC",
    "CC_MASM_ASM",
    "CXXSTDLIB",
    "CXXSTDLIB_STATIC",
];

/// C-family variables cc reads that only make it log (`CC_ENABLE_DEBUG_OUTPUT`: each command it
/// runs, as `running: <command>`, command_helpers.rs:56 and :644): recorded like the rest, and
/// never refused under a declared target, whose gate declares them (pool-policy.json
/// declared_targets `env`) so that put can read the compile commands as evidence.
pub const DIAGNOSTIC_C_ENV: [&str; 1] = ["CC_ENABLE_DEBUG_OUTPUT"];

/// Whether `name` is a C-family build variable (row 29.2): a flags variable in any spelling the
/// cc crate reads (`CFLAGS`, `CFLAGS_<triple>` underscored or dashed, `HOST_`/`TARGET_` forms,
/// `CXXFLAGS`, `CPPFLAGS`, `ASMFLAGS`, `ARFLAGS`, `RANLIBFLAGS`, `CRATE_CC_NO_DEFAULTS`), a tool
/// selection in any of those spellings ([`C_FAMILY_TOOLS`]: `HOST_AR`, `AR_<triple>`, `RANLIB`, …),
/// or any other `CC_*`/`CXX_*` name (cc's own switches, such as `CC_FORCE_DISABLE`, which changes
/// what is built, and [`DIAGNOSTIC_C_ENV`]). Plain `CC`/`CXX`/`AR` are [`NATIVE_BUILD_ENV`].
/// `describe` records each one set, as a build input; `key` and `put` refuse one set and not
/// recorded with that value.
pub fn is_c_family_var(name: &str) -> bool {
    let bare = name
        .strip_prefix("HOST_")
        .or_else(|| name.strip_prefix("TARGET_"))
        .unwrap_or(name);
    let stem = |stem: &str| {
        bare.strip_prefix(stem)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('_'))
    };
    if C_FAMILY_FLAGS.into_iter().any(stem) {
        return true;
    }
    if bare == name {
        if NATIVE_BUILD_ENV.contains(&name) {
            return false;
        }
        name.starts_with("CC_") || name.starts_with("CXX_") || C_FAMILY_TOOLS.into_iter().any(stem)
    } else {
        C_FAMILY_TOOLS.contains(&bare)
    }
}

/// The sole classification table for recorded environment and declared-target inputs.
/// Benign variables remain method-class if explicitly recorded (resource caps are omitted).
/// The final fallback covers caller-declared `--env` names, including Cargo's dynamic names.
/// Only the reserved target namespace is target-class; no environment variable is erased
/// by `MethodDescriptor::family_cid`.
const BUILD_INPUT_CLASSES: &[(&str, BuildInputClass)] = &[
    ("CC", BuildInputClass::Method),
    ("CXX", BuildInputClass::Method),
    ("AR", BuildInputClass::Method),
    ("LIBCLANG_PATH", BuildInputClass::Method),
    ("PKG_CONFIG_PATH", BuildInputClass::Method),
    ("OPENSSL_DIR", BuildInputClass::Method),
    ("OPENSSL_LIB_DIR", BuildInputClass::Method),
    ("OPENSSL_INCLUDE_DIR", BuildInputClass::Method),
    ("PROTOC", BuildInputClass::Method),
    ("CARGO_HOME", BuildInputClass::Method),
    ("RUSTUP_HOME", BuildInputClass::Method),
    ("CARGO_TARGET_DIR", BuildInputClass::Method),
    ("CARGO_BUILD_JOBS", BuildInputClass::Method),
    ("RUST_TEST_THREADS", BuildInputClass::Method),
    ("RUST_BACKTRACE", BuildInputClass::Method),
    ("RUST_LOG", BuildInputClass::Method),
    ("RUSTFLAGS", BuildInputClass::Method),
    ("RUSTUP_TOOLCHAIN", BuildInputClass::Method),
    ("target.*", BuildInputClass::Target),
    ("*", BuildInputClass::Method),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BuildInputClass {
    Method,
    Target,
}

fn build_input_class(name: &str) -> BuildInputClass {
    BUILD_INPUT_CLASSES
        .iter()
        .find(|(pattern, _)| {
            pattern
                .strip_suffix('*')
                .map_or(*pattern == name, |prefix| name.starts_with(prefix))
        })
        .expect("classification table has a final fallback")
        .1
}

/// `target.*` is the extension point for declared targets, closed to these six slots for now.
/// K6 supplies the sysroot artifact; K2 only validates its content address, never its availability.
fn validate_target_inputs(inputs: &BTreeMap<String, String>) -> ArtifactResult<()> {
    for (name, value) in inputs {
        if build_input_class(name) != BuildInputClass::Target {
            continue;
        }
        match name.as_str() {
            "target.arch" | "target.isa" | "target.os" | "target.libc" | "target.cflags" => {}
            "target.sysroot" => {
                BlobCid::parse(value)
                    .map_err(|e| ArtifactError::Gap(format!("{name} must be a CID: {e}")))?;
            }
            _ => {
                return Err(ArtifactError::Gap(format!(
                    "unknown declared target input `{name}`"
                )))
            }
        }
        if value.trim().is_empty() && name != "target.cflags" {
            return Err(ArtifactError::Gap(format!("{name} needs a nonempty value")));
        }
    }
    if inputs.contains_key("target.isa") {
        for (name, value) in inputs {
            if name == "RUSTFLAGS" || name.ends_with("_RUSTFLAGS") {
                let flags: Vec<String> = if name == "CARGO_ENCODED_RUSTFLAGS" {
                    value.split('\u{1f}').map(str::to_owned).collect()
                } else {
                    value.split_whitespace().map(str::to_owned).collect()
                };
                if host::codegen_options(&flags)
                    .iter()
                    .any(|(key, _)| key == "target-cpu")
                {
                    return Err(ArtifactError::Gap(format!(
                        "target.isa and {name} target-cpu both declare the ISA; remove target-cpu from {name}"
                    )));
                }
            }
        }
    }
    Ok(())
}

fn is_build_var(name: &str) -> bool {
    name.starts_with("CARGO_")
        || name.starts_with("RUST")
        || NATIVE_BUILD_ENV.contains(&name)
        || is_c_family_var(name)
}

/// Why `env` is not the environment `descriptor` records (review H3), or `None` when it is: every
/// `CARGO_*`, `RUST*`, native toolchain and C-family variable set must be benign or recorded with the same
/// value, and every recorded variable must be set to it (an empty `RUSTFLAGS` and an unset one are
/// one build).
pub fn build_env_refusal(
    descriptor: &MethodDescriptor,
    env: impl IntoIterator<Item = (String, String)>,
) -> Option<String> {
    let env: BTreeMap<String, String> = env.into_iter().collect();
    for (name, value) in &env {
        if !is_build_var(name) || BENIGN_BUILD_ENV.contains(&name.as_str()) {
            continue;
        }
        let recorded = descriptor.non_path_inputs.get(name);
        let toolchain =
            name == "RUSTUP_TOOLCHAIN" && descriptor.tools.get("toolchain") == Some(value);
        if recorded != Some(value) && !toolchain {
            return Some(format!(
                "{name} is set in the build environment and the method does not record it with \
                 that value; build under the recorded environment (the mesh build scrubs it)"
            ));
        }
    }
    for (name, value) in &descriptor.non_path_inputs {
        if name == CRATE_INPUT || !is_build_var(name) {
            continue;
        }
        let unset_is_same = name == "RUSTFLAGS" && value.is_empty();
        if !env.contains_key(name) && !unset_is_same {
            return Some(format!(
                "the method records {name}={value}, and it is not set in the build environment"
            ));
        }
    }
    None
}

/// One view path at HEAD: `path\t<mode> <type> <oid>` for a tree, blob or symlink (the mode is
/// part of what was read), the gitlink commit for a path at or under a submodule (git cannot see
/// inside it from here), `-` when absent. Every gitlink met is added to `gitlinks` for the dirty
/// check.
fn closure_line(repo: &Path, path: &str, gitlinks: &mut Vec<String>) -> ArtifactResult<String> {
    let parts: Vec<&str> = path.split('/').collect();
    for end in (1..=parts.len()).rev() {
        let prefix = parts[..end].join("/");
        let listed = git_ok(repo, &["ls-tree", "HEAD", "--", &prefix])?;
        let Some(entry) = listed
            .lines()
            .find_map(|line| line.strip_suffix(&format!("\t{prefix}")))
        else {
            continue;
        };
        if let Some(sha) = entry.strip_prefix("160000 commit ") {
            gitlinks.push(prefix.clone());
            return Ok(format!("{path}\tgitlink:{prefix}@{sha}\n"));
        }
        if end == parts.len() {
            return Ok(format!("{path}\t{entry}\n"));
        }
        // An ancestor exists and is no gitlink, so the path itself is absent.
        break;
    }
    Ok(format!("{path}\t-\n"))
}

/// `path` with `.` and `..` resolved lexically, or `None` when it climbs above the checkout.
fn lexical(path: &str) -> Option<String> {
    let mut kept: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                kept.pop()?;
            }
            other => kept.push(other),
        }
    }
    Some(kept.join("/"))
}

fn under_view(path: &str, view: &[String]) -> bool {
    view.iter()
        .any(|v| path == v || path.starts_with(&format!("{v}/")))
}

/// Refuse a tracked symlink inside the view whose target leaves it (review H4): cargo would read
/// bytes no closure line names.
fn refuse_escaping_symlinks(repo: &Path, view: &[String]) -> ArtifactResult<()> {
    let mut args = vec!["ls-tree", "-r", "HEAD", "--"];
    args.extend(view.iter().map(String::as_str));
    let listed = git_ok(repo, &args)?;
    for line in listed.lines() {
        let Some(rest) = line.strip_prefix("120000 blob ") else {
            continue;
        };
        let Some((oid, link)) = rest.split_once('\t') else {
            continue;
        };
        let target = git_ok(repo, &["cat-file", "blob", oid])?;
        let dir = link.rsplit_once('/').map_or("", |(dir, _)| dir);
        let resolved = if target.starts_with('/') {
            None
        } else {
            lexical(&format!("{dir}/{target}"))
        };
        if !resolved.is_some_and(|resolved| under_view(&resolved, view)) {
            return Err(ArtifactError::Gap(format!(
                "the tracked symlink {link} points outside the method's view ({target}), so the \
                 closure does not name what the build reads"
            )));
        }
    }
    Ok(())
}

/// Refuse index flags that hide working-tree changes from `git status` inside the view:
/// assume-unchanged (a lowercase `ls-files -v` tag) and skip-worktree (`S`).
fn refuse_index_flags(repo: &Path, view: &[String]) -> ArtifactResult<()> {
    let mut args = vec!["ls-files", "-v", "--"];
    args.extend(view.iter().map(String::as_str));
    let listed = git_ok(repo, &args)?;
    let flagged: Vec<&str> = listed
        .lines()
        .filter(|line| {
            line.chars()
                .next()
                .is_some_and(|tag| tag.is_ascii_lowercase() || tag == 'S')
        })
        .take(3)
        .collect();
    if flagged.is_empty() {
        Ok(())
    } else {
        Err(ArtifactError::Gap(format!(
            "index flags (assume-unchanged or skip-worktree) hide changes inside the view: {}",
            flagged.join("; ")
        )))
    }
}

/// Refuse a submodule inside the view whose `ignore` setting would hide its changes.
fn refuse_ignored_submodules(repo: &Path, view: &[String]) -> ArtifactResult<()> {
    let gitmodules = repo.join(".gitmodules");
    let config =
        |args: &[&str]| -> String { git(repo, args).map(|out| out.stdout).unwrap_or_default() };
    let mut ignoring = Vec::new();
    for listed in [
        config(&["config", "--get-regexp", r"^submodule\..*\.ignore$"]),
        if gitmodules.is_file() {
            config(&[
                "config",
                "-f",
                ".gitmodules",
                "--get-regexp",
                r"^submodule\..*\.ignore$",
            ])
        } else {
            String::new()
        },
    ] {
        for line in listed.lines() {
            let Some((key, value)) = line.split_once(' ') else {
                continue;
            };
            if value.trim() == "none" {
                continue;
            }
            if let Some(name) = key
                .strip_prefix("submodule.")
                .and_then(|k| k.strip_suffix(".ignore"))
            {
                ignoring.push(name.to_string());
            }
        }
    }
    for name in ignoring {
        let mut path = config(&["config", "--get", &format!("submodule.{name}.path")]);
        if path.is_empty() && gitmodules.is_file() {
            path = config(&[
                "config",
                "-f",
                ".gitmodules",
                "--get",
                &format!("submodule.{name}.path"),
            ]);
        }
        let path = path.trim();
        let overlaps =
            under_view(path, view) || view.iter().any(|v| v.starts_with(&format!("{path}/")));
        if !path.is_empty() && overlaps {
            return Err(ArtifactError::Gap(format!(
                "the submodule {path} inside the view is configured to ignore changes"
            )));
        }
    }
    Ok(())
}

/// The Cargo configuration cargo reads for the crate, by content and never by path (so two
/// checkouts at different places key alike): every `.cargo/config(.toml)` from the crate's
/// directory up to the filesystem root, nearest first, and `$CARGO_HOME/config(.toml)` (`-` when
/// absent).
fn cargo_config_lines(
    repo: &Path,
    descriptor: &MethodDescriptor,
) -> ArtifactResult<(String, toml::Value)> {
    let mut lines = String::new();
    let mut configs = Vec::new();
    let Some(crate_dir) = descriptor.non_path_inputs.get(CRATE_INPUT) else {
        return Ok((lines, toml::Value::Table(Default::default())));
    };
    let content = |path: &Path| -> ArtifactResult<Option<(String, Vec<u8>)>> {
        match std::fs::read(path) {
            Ok(bytes) => Ok(Some((BlobCid::compute_bytes(&bytes).to_string(), bytes))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(ArtifactError::Gap(format!(
                "the cargo configuration {} does not read: {e}",
                path.display()
            ))),
        }
    };
    let start = repo.join(crate_dir);
    let mut found = 0usize;
    let mut seen = std::collections::BTreeSet::new();
    for dir in start.ancestors() {
        let mut active = true;
        for name in ["config", "config.toml"] {
            let path = dir.join(".cargo").join(name);
            if let Some((cid, bytes)) = content(&path)? {
                if active && seen.insert(path.clone()) {
                    configs.push((path, bytes));
                }
                active = false;
                lines.push_str(&format!("cargo-config:{found}:{name}\t{cid}\n"));
                found += 1;
            }
        }
    }
    let home = std::env::var_os("CARGO_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cargo")));
    let mut active = true;
    for name in ["config", "config.toml"] {
        let content = match &home {
            Some(home) => content(&home.join(name))?,
            None => None,
        };
        let cid = content.map(|(cid, bytes)| {
            if let Some(home) = &home {
                let path = home.join(name);
                if active && seen.insert(path.clone()) {
                    configs.push((path, bytes));
                }
            }
            active = false;
            cid
        });
        lines.push_str(&format!(
            "cargo-home:{name}\t{}\n",
            cid.as_deref().unwrap_or("-")
        ));
    }
    Ok((lines, host::merge_configs(configs)?))
}

/// The `non_path_inputs` entry naming the fixed `PATH` a recorded mesh build runs cargo under.
pub const PATH_INPUT: &str = "PATH";

mod host;
use crate::host_link::{resolve_tool, resolve_tool_path};
use host::{check_linker, tool_lines};

/// The link-input probe's refusals are the artifact key's typed gaps.
impl From<crate::host_link::Gap> for ArtifactError {
    fn from(gap: crate::host_link::Gap) -> Self {
        ArtifactError::Gap(gap.0)
    }
}

/// Untracked files `git status --ignored` lists inside the view are inputs no closure line names;
/// `node_modules` directories are excluded by declaration (cargo never reads them; a residual the
/// report names). Generated outputs beside their manifests are left out only by proof
/// ([`generated::left_out`]).
fn is_excluded_ignored(path: &str) -> bool {
    path.split('/').any(|part| part == "node_modules")
}

/// An ignored `git status --porcelain` path (`!! <path>`) that overlaps the view component-wise:
/// at or under a view path, or an ancestor of one. git matches a directory pathspec by string
/// prefix when it lists ignored directories (`elohim/epr` lists `elohim/eprfs/eprfs-ts/dist/`),
/// so its ignored answer is filtered here; a quoted path is kept. Changed and untracked entries
/// are never filtered: a dirty line outside the view only refuses more.
fn status_in_view(path: &str, view: &[String]) -> bool {
    let path = path.trim_end_matches('/');
    path.starts_with('"')
        || under_view(path, view)
        || view.iter().any(|v| v.starts_with(&format!("{path}/")))
}

/// The derivation key of `descriptor` at `repo`'s HEAD (the interim `KeyInput::Raw` form; see the
/// module docs). The one key derivation for this closure: `put` and `fetch` both call it.
/// Inactive flag sources and unrelated target linker variables are omitted from the descriptor
/// used for the method CID; the supplied descriptor is left intact.
///
/// # Errors
///
/// [`ArtifactError::Gap`] when git cannot answer, the descriptor does not encode, or the closure
/// cannot name what a build would read: a tracked symlink leaving the view, an index flag or a
/// submodule `ignore` hiding changes, or ignored untracked files inside the view.
pub fn closure_key(repo: &Path, descriptor: &MethodDescriptor) -> ArtifactResult<ClosureKey> {
    closure_selection(repo, descriptor).map(|(key, _, _)| key)
}

/// Preserve the exact descriptor whose canonical bytes identify the resolved method.
fn effective_selection(
    descriptor: &MethodDescriptor,
    config: &toml::Value,
) -> ArtifactResult<(MethodDescriptor, host::Selections)> {
    validate_target_inputs(&descriptor.non_path_inputs)?;
    if storage_floor::selected(descriptor) {
        storage_floor::config(config)?;
    }
    let mut effective = descriptor.clone();
    let selections = host::resolve(
        &mut effective.non_path_inputs,
        config,
        host::target(descriptor),
    )?;
    Ok((effective, selections))
}

fn closure_selection(
    repo: &Path,
    descriptor: &MethodDescriptor,
) -> ArtifactResult<(ClosureKey, host::Selections, MethodDescriptor)> {
    let (config_lines, config) = cargo_config_lines(repo, descriptor)?;
    let (effective, selections) = effective_selection(descriptor, &config)?;
    let method = effective
        .cid()
        .map_err(|e| ArtifactError::Gap(format!("the method descriptor does not encode: {e}")))?;
    let head = git_ok(repo, &["rev-parse", "HEAD"])
        .map_err(|e| ArtifactError::Gap(format!("{} has no HEAD commit: {e}", repo.display())))?;
    let view: View = descriptor.view();
    let mut paths = Vec::new();
    for path in view.paths() {
        let text = path.to_slash_string().map_err(|e| {
            ArtifactError::Gap(format!(
                "a view path is not UTF-8 and cannot name a git path: {e}"
            ))
        })?;
        paths.push(text);
    }
    if paths.is_empty() || paths.iter().any(String::is_empty) {
        return Err(ArtifactError::Gap(
            "the method declares no view (or the whole tree), so no closure is keyed".into(),
        ));
    }
    refuse_escaping_symlinks(repo, &paths)?;
    refuse_index_flags(repo, &paths)?;
    refuse_ignored_submodules(repo, &paths)?;
    let mut lines = String::new();
    let mut gitlinks = Vec::new();
    for path in &paths {
        lines.push_str(&closure_line(repo, path, &mut gitlinks)?);
    }
    lines.push_str(&config_lines);
    lines.push_str(&tool_lines(descriptor, &selections)?);
    let mut status_args = vec![
        "status",
        "--porcelain",
        "--untracked-files=normal",
        "--ignored=matching",
        "--ignore-submodules=none",
        "--",
    ];
    status_args.extend(paths.iter().map(String::as_str));
    status_args.extend(gitlinks.iter().map(String::as_str));
    let status = git_ok(repo, &status_args)?;
    let mut dirty = Vec::new();
    let mut ignored = Vec::new();
    let mut status_view = paths.clone();
    status_view.extend(gitlinks.iter().cloned());
    for line in status.lines().map(str::trim_end).filter(|l| !l.is_empty()) {
        match line.strip_prefix("!! ") {
            Some(path) if !status_in_view(path, &status_view) => {}
            Some(path) if !is_excluded_ignored(path) => ignored.push(path.to_string()),
            Some(_) => {}
            None => dirty.push(line.trim().to_string()),
        }
    }
    let (excluded, ignored) = generated::left_out(repo, &paths, &gitlinks, ignored)?;
    if !ignored.is_empty() {
        return Err(ArtifactError::Gap(format!(
            "ignored files exist inside the method's view ({}); a build could read them and no \
             closure line names them",
            ignored
                .iter()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .join("; ")
        )));
    }
    let input = BlobCid::compute_bytes(lines.as_bytes());
    let key = DerivationKey {
        method: method.clone(),
        input: KeyInput::Raw(input.clone()),
    };
    let key_cid = key_cid(&key).map_err(|e| ArtifactError::Gap(e.to_string()))?;
    Ok((
        ClosureKey {
            method,
            input,
            key_cid,
            basis: BASIS_KEY_SLOT,
            head,
            dirty,
            excluded,
            key,
            input_lines: Some(lines),
        },
        selections,
        effective,
    ))
}

fn read_descriptor(options: &Options) -> ArtifactResult<MethodDescriptor> {
    let path = options.method.as_ref().ok_or_else(|| {
        ArtifactError::InvalidArguments(format!("--method needs a value\n{}", usage()))
    })?;
    let text = std::fs::read_to_string(path).map_err(|e| {
        ArtifactError::Gap(format!(
            "the method descriptor {} does not read: {e}",
            path.display()
        ))
    })?;
    serde_json::from_str(&text).map_err(|e| {
        ArtifactError::Gap(format!(
            "the method descriptor {} is not one: {e}",
            path.display()
        ))
    })
}

fn clean_key(repo: &Path, descriptor: &MethodDescriptor) -> ArtifactResult<ClosureKey> {
    clean_selection(repo, descriptor).map(|(key, _, _)| key)
}

fn clean_selection(
    repo: &Path,
    descriptor: &MethodDescriptor,
) -> ArtifactResult<(ClosureKey, host::Selections, MethodDescriptor)> {
    let (key, selections, effective) = closure_selection(repo, descriptor)?;
    if !key.dirty.is_empty() {
        return Err(ArtifactError::Gap(format!(
            "the closure has uncommitted changes inside the method's view ({}), so the bytes \
             are not HEAD's and no key names them",
            key.dirty.join("; ")
        )));
    }
    Ok((key, selections, effective))
}

/// [`build_env_refusal`] against this process's environment.
fn check_build_env(descriptor: &MethodDescriptor) -> ArtifactResult<()> {
    match build_env_refusal(descriptor, std::env::vars()) {
        Some(reason) => Err(ArtifactError::Gap(reason)),
        None => Ok(()),
    }
}

/// Diagnostic for an off-revision sibling release. Only a clean checkout has a comparable key.
pub(crate) fn local_epr_input(repo: &Path) -> ArtifactResult<String> {
    let descriptor = describe::descriptor(&Options {
        repo: repo.into(),
        project: Some("eprfs".into()),
        bin: Some("epr".into()),
        features: Some("blob-store".into()),
        rustflags: Some(String::new()),
        sources: Some("elohim/eprfs/bin-build-view.json#bin-build".into()),
        crate_dir: Some("elohim/eprfs/epr-cli".into()),
        ..Default::default()
    })?;
    let key = clean_key(repo, &descriptor)?;
    Ok(key.input.to_string())
}

fn key(options: &Options) -> ArtifactResult<ExitCode> {
    let descriptor = read_descriptor(options)?;
    check_build_env(&descriptor)?;
    let key = closure_key(&options.repo, &descriptor)?;
    if !key.excluded.is_empty() {
        eprintln!(
            "epr artifact: left out ignored generated outputs no tracked source names: {}",
            key.excluded.join("; ")
        );
    }
    if options.json {
        println!("{}", serde_json::to_string_pretty(&key)?);
    } else {
        match options.print.as_deref() {
            Some("input") => println!("{}", key.input),
            Some("key") => println!("{}", key.key_cid),
            Some("lines") if key.dirty.is_empty() => {
                let lines = key
                    .input_lines
                    .as_deref()
                    .ok_or_else(|| ArtifactError::Gap("this key has no input document".into()))?;
                print!("{lines}");
            }
            Some("lines") => {} // Report the shared dirty-view gap below, without emitting bytes.
            Some(other) => {
                return Err(ArtifactError::InvalidArguments(format!(
                    "--print {other}: expected input, key or lines"
                )))
            }
            None => println!(
                "method {}  input {} ({})  key {}  head {}",
                key.method, key.input, key.basis, key.key_cid, key.head
            ),
        }
    }
    if key.dirty.is_empty() {
        Ok(ExitCode::SUCCESS)
    } else {
        eprintln!(
            "epr artifact: the closure has uncommitted changes inside the view: {}",
            key.dirty.join("; ")
        );
        Ok(ExitCode::from(EXIT_GAP))
    }
}

// ---------------------------------------------------------------------------
// describe
// ---------------------------------------------------------------------------

/// A declared source glob as the view path covering it: its components up to the first glob
/// character. Wider is safe (a change anywhere under it re-keys); narrower is never produced.
fn glob_prefix(glob: &str) -> Option<String> {
    let kept: Vec<&str> = glob
        .split('/')
        .take_while(|part| !part.contains(['*', '?', '[', '{']))
        .filter(|part| !part.is_empty())
        .collect();
    (!kept.is_empty()).then(|| kept.join("/"))
}

fn tool_line(program: &str, args: &[&str], cwd: &Path) -> ArtifactResult<String> {
    let out = crate::process::run(program, args, cwd)
        .map_err(|e| ArtifactError::Gap(format!("{program} {}: {e}", args.join(" "))))?;
    if !out.success {
        return Err(ArtifactError::Gap(format!(
            "{program} {} failed: {}",
            args.join(" "),
            out.stderr
        )));
    }
    Ok(out.stdout)
}

// ---------------------------------------------------------------------------
// put
// ---------------------------------------------------------------------------

/// What a `put` recorded.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Recorded {
    project: String,
    method: String,
    input: String,
    key: String,
    output: String,
    manifest: String,
    bytes: u64,
    commit: String,
    agent_id: String,
    /// The derived reach (`self` or `private`), as the Produce's `env:reach` slot names it.
    reach: &'static str,
    crosses: bool,
}

fn unrecorded(reason: impl std::fmt::Display) -> ArtifactError {
    ArtifactError::Gap(format!("unrecorded: {reason}"))
}

/// `BRIT_BUILD_REF_BIN`, else `brit-build-ref` on PATH.
fn brit_bin() -> ArtifactResult<PathBuf> {
    if let Some(path) = std::env::var_os(crate::covenant::BRIT_BIN_ENV).filter(|v| !v.is_empty()) {
        let path = PathBuf::from(path);
        return if path.is_file() {
            Ok(path)
        } else {
            Err(unrecorded(format!(
                "{}={} is not a file",
                crate::covenant::BRIT_BIN_ENV,
                path.display()
            )))
        };
    }
    std::env::var_os("PATH")
        .and_then(|paths| {
            std::env::split_paths(&paths)
                .map(|dir| dir.join("brit-build-ref"))
                .find(|candidate| candidate.is_file())
        })
        .ok_or_else(|| unrecorded("brit-build-ref not found on PATH"))
}

/// Run brit-build-ref on `repo`, with `env` added to the child. brit runs git itself, so it gets
/// this device's declared checkout trust as `GIT_CONFIG_*` variables (as the covenant and walk
/// spawns do): a workspace restart wipes git's global `safe.directory`, and put must not fail on a
/// checkout the device declared. The caller reads the exit status; [`brit`] is the strict form.
fn brit_raw(
    repo: &Path,
    args: &[&str],
    env: &[(&str, &str)],
) -> ArtifactResult<std::process::Output> {
    let bin = brit_bin()?;
    let mut command = std::process::Command::new(&bin);
    command.arg("--repo").arg(repo).args(args).current_dir(repo);
    for key in crate::process::GIT_LOCATION_ENV {
        command.env_remove(key);
    }
    command.envs(crate::git::trust_env(repo));
    command.envs(env.iter().copied());
    command
        .output()
        .map_err(|e| unrecorded(format!("cannot run {}: {e}", bin.display())))
}

fn brit_failed(args: &[&str], output: &std::process::Output) -> ArtifactError {
    let stderr = String::from_utf8_lossy(&output.stderr);
    unrecorded(format!(
        "brit-build-ref {} failed ({}): {}",
        args.first().copied().unwrap_or(""),
        output.status,
        stderr.lines().next().unwrap_or("").trim()
    ))
}

/// Run brit-build-ref on `repo`; a non-zero exit is an error.
fn brit(repo: &Path, args: &[&str]) -> ArtifactResult<String> {
    let output = brit_raw(repo, args, &[])?;
    if !output.status.success() {
        return Err(brit_failed(args, &output));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Refuse when this device's serving daemon serves another payload store than `payload_dir`
/// (review M9): the custody record would reach its flow store and siblings while its bytes sit
/// where it never serves from.
fn served_store_matches(payload_dir: &Path) -> ArtifactResult<()> {
    let peer_dir = peer::peer_dir()?;
    if ServeLock::held(&peer_dir) != Some(true) {
        return Ok(());
    }
    // Serving, and no readable record of what it serves: fail closed (review M9, ruling item 9).
    // `serve` writes the record right after taking the lock, so this also covers its first moment.
    let marker = peer_dir.join(peer::PAYLOAD_STORE_RECORD);
    let recorded = match std::fs::read_to_string(&marker) {
        Ok(text) if !text.trim().is_empty() => PathBuf::from(text.trim()),
        Ok(_) => {
            return Err(unrecorded(format!(
                "this device's epr peer serve is running and its payload-store record {} is \
                 empty, so this put cannot tell it writes the store the daemon serves; restart \
                 epr peer serve",
                marker.display()
            )))
        }
        Err(e) => {
            return Err(unrecorded(format!(
                "this device's epr peer serve is running and its payload-store record {} does \
                 not read ({e}), so this put cannot tell it writes the store the daemon serves; \
                 restart epr peer serve",
                marker.display()
            )))
        }
    };
    let ours = std::fs::canonicalize(payload_dir).unwrap_or_else(|_| payload_dir.to_path_buf());
    if ours == recorded {
        Ok(())
    } else {
        Err(unrecorded(format!(
            "this device's epr peer serve serves the payload store {}, and this put writes {}; \
             pass --payload-store {} (or the same EPR_PAYLOAD_STORE)",
            recorded.display(),
            ours.display(),
            recorded.display()
        )))
    }
}

/// Why this device's running `epr peer serve` cannot be confirmed to enforce the reach gate, or
/// `None` when it can or when no daemon serves. A head table with no loaded rules is unconfirmed
/// (a false warning on a no-policy daemon is accepted). The daemon exposes no gate version of its own; its head table records the digest
/// of the rules it loaded, and that digest covers the gate semantics version (T17). A digest equal
/// to this binary's digest of the same policy file confirms the semantics; anything else is
/// unconfirmed (an older daemon, a newer one, or a policy edit not yet reloaded). A warning only:
/// a pre-K12 daemon serving a `private` record is the design's residual T16, not closed here.
fn reach_gate_unconfirmed() -> Option<String> {
    let peer_dir = peer::peer_dir().ok()?;
    if ServeLock::held(&peer_dir) != Some(true) {
        return None;
    }
    let loaded = match HeadTable::load(&peer_dir) {
        Ok(table) => match table.rules {
            Some(loaded) => loaded,
            // A daemon that predates recording its rules (or one with no policy, which serves
            // nothing): no evidence either way, so warn rather than read the silence as a gate.
            None => return Some("its head table records no loaded rules".into()),
        },
        Err(e) => return Some(format!("its head table does not read: {e}")),
    };
    match Rules::from_policy_file(
        &loaded.policy,
        &crate::flow::station_crossing::shape_registry(),
    ) {
        Ok(rules) if rules.digest().as_str() == loaded.digest.as_str() => None,
        Ok(rules) => Some(format!(
            "its loaded rules digest {} is not this epr's digest {} of the same policy {}",
            loaded.digest.short(),
            rules.digest().short(),
            loaded.policy.display()
        )),
        Err(e) => Some(format!(
            "its policy {} does not read here: {e}",
            loaded.policy.display()
        )),
    }
}

/// What a staged executable requires, re-extracted here from its own `bytes` the way `put`
/// extracts it (canonical requirement document), and whether its x86 decode was partial
/// (the `isa.x86.partial-decode` gap). `path` only names the bytes in messages.
///
/// # Errors
///
/// When the bytes are not an executable extraction reads.
pub(crate) fn staged_requires(path: &Path, bytes: &[u8]) -> Result<(Vec<u8>, bool), String> {
    let (requires, evidence) =
        requires::documents(bytes, path, None, false, None).map_err(|e| e.to_string())?;
    let (_, document) = requires.ok_or_else(|| format!("{}: no requirement", path.display()))?;
    let partial = match evidence {
        Some((_, evidence)) => preflight::partial_decode(&evidence).map_err(|e| e.to_string())?,
        None => false,
    };
    Ok((document.to_vec(), partial))
}

/// Finding 6: a crossing custody Produce must fit the fold's per-event cap
/// ([`eprfs_peer::MAX_EVENT_BYTES`]) as encoded. A larger one would be quarantined unread by
/// every sibling, and an unacknowledged quarantine holds that sibling's fold of this device
/// incomplete, so it is refused here, before anything is attested or appended.
fn crossing_fits(record: &elohim_epr_rea::FlowRecord) -> ArtifactResult<()> {
    let elohim_epr_rea::FlowRecord::Event(event) = record else {
        return Ok(());
    };
    let encoded = elohim_epr_rea::model::canonical_bytes(event)
        .map_err(|e| unrecorded(format!("the custody Produce does not encode: {e}")))?;
    if encoded.len() > eprfs_peer::MAX_EVENT_BYTES {
        return Err(unrecorded(format!(
            "the custody Produce encodes to {} bytes, over the {}-byte per-event cap a sibling's \
             fold reads; it would stall that fold, so nothing is recorded",
            encoded.len(),
            eprfs_peer::MAX_EVENT_BYTES
        )));
    }
    Ok(())
}

/// The `env:release` / `env:release-bin` slots for `--release CID --release-bin NAME`: both or
/// neither, each one token, since a slot is `key=value` with no further structure.
fn release_slots(options: &Options) -> ArtifactResult<Vec<String>> {
    let token = |flag: &str, value: &str| {
        if value.is_empty() || value.contains(|c: char| c.is_whitespace() || c == '=') {
            Err(ArtifactError::InvalidArguments(format!(
                "{flag} {value:?}: expected one token with no whitespace or '='"
            )))
        } else {
            Ok(())
        }
    };
    match (&options.release, &options.release_bin) {
        (None, None) => Ok(Vec::new()),
        (Some(release), Some(bin)) => {
            token("--release", release)?;
            token("--release-bin", bin)?;
            Ok(vec![
                format!("env:release={release}"),
                format!("env:release-bin={bin}"),
            ])
        }
        _ => Err(ArtifactError::InvalidArguments(
            "--release and --release-bin go together".into(),
        )),
    }
}

/// The epr release's payload-format statement, asked of the exact executable being published.
/// Other release bins carry no statement.
fn payload_formats_slot(
    options: &Options,
    descriptor: &MethodDescriptor,
    bytes: &[u8],
) -> ArtifactResult<Option<String>> {
    payload_formats_slot_with(options, descriptor, bytes, |bytes| {
        crate::payload::PayloadFormat::probe_supported_bytes(bytes)
    })
}

fn payload_formats_slot_with(
    options: &Options,
    descriptor: &MethodDescriptor,
    bytes: &[u8],
    probe: impl FnOnce(&[u8]) -> Result<Vec<crate::payload::PayloadFormat>, String>,
) -> ArtifactResult<Option<String>> {
    if options.release_bin.as_deref() != Some("epr") {
        return Ok(None);
    }
    if !descriptor.flags.iter().any(|flag| flag == "--bin=epr") {
        return Err(unrecorded(
            "--release-bin epr requires a method descriptor for --bin=epr",
        ));
    }
    options
        .bytes
        .as_deref()
        .ok_or_else(|| unrecorded("--release-bin epr requires --bytes"))?;
    let formats = probe(bytes)
        .map_err(|why| unrecorded(format!("the epr bytes cannot state payload formats: {why}")))?
        .into_iter()
        .map(|format| format.to_string())
        .collect::<Vec<_>>()
        .join(",");
    Ok(Some(format!("{PAYLOAD_FORMATS_SLOT}={formats}")))
}

/// Draw the exact output `output` from admitted siblings into `dest` through this device's
/// `epr peer serve`, as `epr artifact fetch --output CID --dest PATH` does. `epr bin follow`
/// uses it to take a sibling's landed release instead of compiling.
///
/// # Errors
///
/// [`ArtifactError::Gap`] (`fetch gap: <kind>: <reason>`) for every reason the draw did not
/// install, including a daemon that is not serving.
pub(crate) fn fetch_output(repo: &Path, output: &str, dest: &Path) -> ArtifactResult<()> {
    let options = Options {
        repo: std::fs::canonicalize(repo).unwrap_or_else(|_| repo.to_path_buf()),
        output: Some(custody::parse_cid(output)?),
        dest: Some(dest.to_path_buf()),
        quiet: true,
        ..Options::default()
    };
    fetch(&options).map(|_| ())
}

/// [`fetch_output`] for an update nobody has asked to install: through a store of its own, which
/// goes when the fetch ends, into a fresh file. It is withdrawn from the daemon at `until`.
#[cfg(feature = "peer")]
pub(crate) fn fetch_update(
    repo: &Path,
    output: &str,
    dest: &Path,
    until: Instant,
    bytes: u64,
) -> ArtifactResult<u64> {
    let options = Options {
        repo: std::fs::canonicalize(repo).unwrap_or_else(|_| repo.to_path_buf()),
        output: Some(custody::parse_cid(output)?),
        dest: Some(dest.to_path_buf()),
        quiet: true,
        conformance_copy: true,
        update_bytes: Some(bytes),
        until: Some(until),
        ..Options::default()
    };
    fetch(&options).map(|_| options.received.get())
}

fn put(options: &Options) -> ArtifactResult<ExitCode> {
    Options::required(&options.project, "--project")?;
    release_slots(options)?;
    Options::required(&options.input, "--input")?;
    let descriptor = read_descriptor(options).map_err(unrecorded)?;
    let build = if storage_floor::selected(&descriptor) {
        match storage_floor::build(options, &descriptor)? {
            Some(b) => Some(b),
            None => return Ok(ExitCode::SUCCESS),
        }
    } else {
        None
    };
    let options = build.as_ref().map_or(options, |b| &b.options);
    let prepared = preflight::check(options, &descriptor, build.as_ref())?;
    record_artifact(
        options,
        &prepared.descriptor,
        &prepared.key,
        prepared.bytes,
        None,
        &prepared.gaps,
        prepared.isa_c.as_deref(),
    )
}

/// Archive method names are reserved for their validators, not selected by an executable's
/// supplied descriptor. Add future archive methods here together with their validator dispatch.
fn check_payload_method(method: &str, archive: bool) -> ArtifactResult<()> {
    if (method == "sysroot-pack") != archive {
        return Err(unrecorded(format!("method/validator mismatch: {method}; sysroot-pack is reserved for the sysroot archive validator")));
    }
    Ok(())
}

// The only recording tail. Each caller must validate its payload first: ELF linker witness for
// executable put, complete manifest/evidence verification for sysroot put.
fn record_artifact(
    options: &Options,
    descriptor: &MethodDescriptor,
    key: &ClosureKey,
    bytes: Bytes,
    sysroot_manifest: Option<&sysroot::Manifest>,
    gaps: &[String],
    c_baseline: Option<&str>,
) -> ArtifactResult<ExitCode> {
    let basis = key.basis;
    check_payload_method(&descriptor.name, sysroot_manifest.is_some())?;
    // Ask the exact epr executable before any attestation, payload-store write or flow append.
    // Non-epr releases and sysroot archives have no payload-format statement.
    let payload_formats = payload_formats_slot(options, descriptor, &bytes)?;
    if let Some(lines) = &key.input_lines {
        if BlobCid::compute_bytes(lines.as_bytes()) != key.input {
            return Err(unrecorded(
                "input document CID differs from the key's input CID",
            ));
        }
    } else if sysroot_manifest.is_none() {
        return Err(unrecorded("the key has no input document"));
    }
    // Validate and canonicalize both documents before any attestation or blob is written.
    // Archives retain their existing validator and optional caller document.
    let (requires, requires_evidence) = requires::documents(
        &bytes,
        options
            .bytes
            .as_deref()
            .unwrap_or_else(|| Path::new("sysroot archive")),
        options.requires.as_deref(),
        sysroot_manifest.is_some(),
        Some((
            &extract::declared(&descriptor.non_path_inputs),
            &key.method.to_string(),
        )),
    )?;

    if let Some(manifest) = sysroot_manifest {
        if &sysroot::verify(&bytes)? != manifest {
            return Err(unrecorded(
                "archive validator manifest disagrees with payload",
            ));
        }
    }
    let project = options.project.as_deref().unwrap_or("sysroot");
    let repo = &options.repo;
    let step = format!("{}:{project}", descriptor.name);
    let output = BlobCid::compute_bytes(&bytes);

    let signer: serde_json::Value = serde_json::from_str(&brit(repo, &["signer", "--json"])?)
        .map_err(|e| unrecorded(format!("brit-build-ref signer --json is not JSON: {e}")))?;
    let agent_id = signer["agentId"]
        .as_str()
        .filter(|id| !id.is_empty())
        .ok_or_else(|| unrecorded("this repository has no brit signer (agentId is null)"))?
        .to_string();
    // A build note newer than this writer writes may stand here. Refuse before any payload-store,
    // custody or flow write when this run cannot confirm it attests the same output; the put
    // itself stays where it was.
    attestation::precheck(repo, key, &step, &output, &agent_id)?;
    let device = DeviceKey::load(&device_key::resolve_path()?)
        .map_err(|e| unrecorded(format!("this workspace has no device key: {e}")))?
        .did_key();

    let peer_options = peer::Options {
        root: repo.clone(),
        payload_store: options.payload_store.clone(),
        ..peer::Options::default()
    };
    let payload_dir = peer::payload_store_dir(&peer_options)?;
    let flow_root = peer::served_root(repo).map_err(unrecorded)?;
    let scope = preflight::repository_scope(options)?;
    destinations::payload(&payload_dir)?;
    destinations::flow(&flow_root)?;
    destinations::brit(repo)?;
    // Open and lock the flow log before content writes, then validate again under that lock.
    use elohim_epr_rea::FlowStore;
    let flow = LocalFlowStore::open(&flow_root).map_err(unrecorded)?;
    let mut transaction = flow.transaction().map_err(unrecorded)?;
    let previous = transaction.records().map_err(unrecorded)?;
    // Reach is derived from what was hashed into the key and the method, never from an argument
    // or the environment (K12 §2, T8). A recorded artifact the method names is read from this
    // device's own flow log, under the same lock.
    let hashed = match (sysroot_manifest, key.input_lines.as_deref()) {
        (Some(manifest), None) => reach::Hashed::Floor(manifest),
        (None, Some(document)) => reach::Hashed::Document(document),
        _ => {
            return Err(unrecorded(
                "the key has no single input to classify for reach",
            ))
        }
    };
    let held: Vec<&elohim_epr_rea::FlowEvent> = previous
        .iter()
        .filter_map(|(_, record)| match record {
            elohim_epr_rea::FlowRecord::Event(event) => Some(event),
            _ => None,
        })
        .collect();
    let derived = reach::derive_reach(hashed, &key.input, descriptor, project, gaps, &held);
    // A private record's Produce does not cross, even with --cross (ruling Q2): a crossed event
    // tells the person's other devices its output, key and commit.
    let private = derived.reach == elohim_epr::Reach::Private;
    let crosses = options.cross && !private;
    // The runtime the put runs on: a blob-store payload backend is opened inside it (shared: the
    // serving daemon, when up, is the store's owner).
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let store = runtime
        .block_on(crate::payload::open_payload_store(
            &payload_dir,
            crate::payload::Access::Shared,
        ))
        .map_err(|e| unrecorded(format!("the payload store does not open: {e}")))?
        .store;
    served_store_matches(&payload_dir)?;
    let record = DerivationRecord {
        key: key.key.clone(),
        output: output.clone(),
        computed_by: agent_id.clone(),
        basis: DerivationBasis::Computed,
        deterministic: descriptor.deterministic,
        witness: Witness::Attestation {
            epr: EprRef::new(format!("brit-build-ref:{step}@{}", key.head)),
        },
    };
    let context = LocalBlobContext {
        custodian: AgentRef(device),
        in_scope_of: scope,
        occurred_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        crossing: crosses.then(|| {
            (
                ARTIFACT_PRODUCE_MEASURE.to_string(),
                ARTIFACT_PRODUCE_KIND.to_string(),
            )
        }),
    };
    let byte_len = bytes.len() as u64;
    let mut extra = vec![
        basis.to_string(),
        format!("env:project={project}"),
        format!("env:method={}", key.method),
        format!(
            "env:family={}",
            descriptor.family_cid().map_err(unrecorded)?
        ),
        format!("env:input={}", key.input),
        format!("env:key={}", key.key_cid),
        format!("env:output={output}"),
        format!("env:bytes={byte_len}"),
        format!("env:commit={}", key.head),
        format!("env:agentId={agent_id}"),
        // Exactly one reach slot per custody Produce, for every recorder (K12).
        derived.slot(),
    ];
    extra.extend(preflight::gap_annotation(gaps));
    // Exactly one C-baseline slot, and only for a declared target the C checks realized
    // (`isa_c`): a sibling draws this release by it (row 29.2).
    if let Some(isa) = c_baseline {
        extra.push(format!("{}={isa}", isa_c::SLOT));
    }
    if let Some((cid, bytes)) = &requires {
        extra.push(format!("env:requires={cid}"));
        // Row 12: the statement crosses with the Produce, so a device can refuse the output
        // from it before fetching a byte.
        match requires::inline_slot(bytes) {
            Some(slot) => extra.push(slot),
            None => eprintln!(
                "requires: {cid} is {} bytes, over the {}-byte inline cap; a sibling sees only \
                 its CID and treats the requirement as unmeasured",
                bytes.len(),
                requires::INLINE_MAX
            ),
        }
    }
    if let Some(slot) = payload_formats {
        extra.push(slot);
    }
    extra.extend(release_slots(options)?);
    if let Some((cid, _)) = &requires_evidence {
        extra.push(format!("env:requires-evidence={cid}"));
    }
    let mut pending = elohim_epr_rea::MemoryFlowStore::new();
    let put = runtime.block_on(async {
        if let Some(manifest) = sysroot_manifest {
            store
                .put_blob_verified(&manifest.cid()?, Bytes::from(manifest.canonical_bytes()?))
                .await
                .map_err(unrecorded)?;
        }
        if let Some(lines) = &key.input_lines {
            eprfs_peer::put_input_document(store.as_ref(), &key.input, Bytes::from(lines.clone()))
                .await
                .map_err(unrecorded)?;
        }
        put_method_record(store.as_ref(), descriptor)
            .await
            .map_err(|e| unrecorded(format!("the method record is not stored: {e}")))?;
        if let Some((cid, bytes)) = requires {
            store
                .put_blob_verified(&cid, bytes)
                .await
                .map_err(|e| unrecorded(format!("the Requires document is not stored: {e}")))?;
        }
        if let Some((cid, bytes)) = requires_evidence {
            store
                .put_blob_verified(&cid, bytes)
                .await
                .map_err(|e| unrecorded(format!("the Requires evidence is not stored: {e}")))?;
        }
        put_local_blob_with(store.as_ref(), &mut pending, record, bytes, &context, extra)
            .await
            .map_err(unrecorded)
    }).map_err(|e| unrecorded(format!("{e}; orphan content-addressed blobs may remain in {} (input {}, method {}, output {})", payload_dir.display(), key.input, key.method, output)))?;
    let event = pending
        .records()
        .map_err(unrecorded)?
        .into_iter()
        .next()
        .ok_or_else(|| unrecorded("custody produced no event"))?
        .1;
    if crosses {
        crossing_fits(&event)?;
    }
    let duration = options.duration_ms.to_string();
    attestation::publish(
        repo,
        &[
            "build",
            "put",
            "--step",
            &step,
            "--manifest",
            &key.method.to_string(),
            "--output",
            &output.to_string(),
            "--inputs-hash",
            &key.key_cid.to_string(),
            "--commit",
            &key.head,
            "--success",
            "true",
            "--duration-ms",
            &duration,
        ],
        key,
        &step,
        &output,
        &agent_id,
    )
    .map_err(|e| {
        unrecorded(format!(
            "{e}; orphan content-addressed blobs remain in {} (manifest {})",
            payload_dir.display(),
            put.manifest_cid
        ))
    })?;
    // A retry after an uncertain append/sync must not duplicate a complete Produce. Compare
    // the entire event except its observation time under the same exclusive flow lock.
    let already_produced = previous.iter().any(|(_, prior)| match (prior, &event) {
        (elohim_epr_rea::FlowRecord::Event(prior), elohim_epr_rea::FlowRecord::Event(next)) => {
            let mut prior = prior.clone();
            prior.occurred_at.clone_from(&next.occurred_at);
            prior == *next
        }
        _ => false,
    });
    if !already_produced {
        transaction.append(event).map_err(|e| {
            unrecorded(format!(
                "attested, not produced: re-run put with the same arguments to complete; {e}"
            ))
        })?;
    }
    let recorded = Recorded {
        project: project.to_string(),
        method: key.method.to_string(),
        input: key.input.to_string(),
        key: key.key_cid.to_string(),
        output: output.to_string(),
        manifest: put.manifest_cid.to_string(),
        bytes: byte_len,
        commit: key.head.clone(),
        agent_id,
        reach: reach::level_name(derived.reach),
        crosses,
    };
    eprintln!("reach: {}", recorded.reach);
    for why in &derived.narrowed_by {
        eprintln!("reach: private because of {why}");
    }
    if private && options.cross {
        eprintln!(
            "reach: private records do not cross: --cross was given, and this Produce stays on \
             this device"
        );
    }
    if private {
        if let Some(why) = reach_gate_unconfirmed() {
            eprintln!(
                "reach: warning: cannot confirm the serving daemon reads reach slots ({why}); a \
                 daemon that predates the reach gate ignores env:reach and serves this private \
                 record to the person's other devices through its method's serves row; restart \
                 epr peer serve with this epr"
            );
        }
    }
    if options.json {
        println!("{}", serde_json::to_string_pretty(&recorded)?);
    } else {
        println!(
            "recorded {} output {} manifest {} key {}{}",
            recorded.project,
            recorded.output,
            recorded.manifest,
            recorded.key,
            if recorded.crosses { " (crosses)" } else { "" }
        );
    }
    Ok(ExitCode::SUCCESS)
}

// ---------------------------------------------------------------------------
// fetch
// ---------------------------------------------------------------------------

fn gap(gap: &FetchGap) -> ArtifactError {
    ArtifactError::Gap(format!("fetch gap: {}: {gap}", gap.kind()))
}

/// Wait up to `wait` for the answer at `done_path` that is for `expected`: its nonce, key, output
/// and destination all equal. Anything else there (another request's answer, a stale or forged
/// one, a file that is not a regular file within the cap) is never taken for it, and is left
/// unread or removed; the matching answer is removed once read.
pub fn wait_for_answer(done_path: &Path, expected: &FetchFor, wait: Duration) -> Option<FetchDone> {
    let started = Instant::now();
    loop {
        if let Ok(bytes) = read_queue_file(done_path) {
            match serde_json::from_slice::<FetchDone>(&bytes) {
                Ok(done) if done.for_request() == expected => {
                    let _ = std::fs::remove_file(done_path);
                    return Some(done);
                }
                // Not this request's: removed so the daemon's own answer can take its place.
                Ok(_) => {
                    let _ = std::fs::remove_file(done_path);
                }
                // Half-written or not an answer: looked at again on the next turn.
                Err(_) => {}
            }
        }
        if started.elapsed() >= wait {
            return None;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// The wire budget is whole seconds. Keep a fractional last second usable and
/// enforce the exact end separately when waiting on the queue.
fn remaining_seconds(deadline: Instant) -> ArtifactResult<u64> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(ArtifactError::Gap(
            "fetch gap: deadline-exceeded: no time was left for the fetch".into(),
        ));
    }
    Ok(remaining
        .as_secs()
        .saturating_add(u64::from(remaining.subsec_nanos() != 0)))
}

fn fetch(options: &Options) -> ArtifactResult<ExitCode> {
    let dest = options.dest.as_ref().ok_or_else(|| {
        ArtifactError::InvalidArguments(format!("--dest needs a value\n{}", usage()))
    })?;
    let dest = if dest.is_absolute() {
        dest.clone()
    } else {
        std::env::current_dir()?.join(dest)
    };
    if options.method.is_some() == options.output.is_some() {
        return Err(ArtifactError::InvalidArguments(
            "fetch needs exactly one of --method or --output".into(),
        ));
    }
    if options.output.is_some() && options.expect_output.is_some() {
        return Err(ArtifactError::InvalidArguments(
            "--expect-output belongs to method fetch; --output is already an exact pin".into(),
        ));
    }
    let (mut authority, family_method) = if let Some(output) = &options.output {
        (
            FetchAuthority::Output {
                cid: output.clone(),
            },
            None,
        )
    } else {
        let descriptor = read_descriptor(options)
            .map_err(|e| ArtifactError::Gap(format!("fetch gap: no-key: {e}")))?;
        let (key, _, effective) = clean_selection(&options.repo, &descriptor)
            .map_err(|e| ArtifactError::Gap(format!("fetch gap: no-key: {e}")))?;
        (
            FetchAuthority::Derivation {
                key: key.key,
                key_cid: key.key_cid,
            },
            Some(effective),
        )
    };
    let peer_dir = peer::peer_dir()?;
    if ServeLock::held(&peer_dir) != Some(true) {
        return Err(gap(&FetchGap::DaemonDown));
    }
    let found = peer::custody_artifacts(&options.repo, options.handle.as_deref())
        .map_err(|e| ArtifactError::Gap(format!("fetch gap: no-record: {e}")))?;
    let records = custody::records(&found);
    let exact = match &authority {
        FetchAuthority::Variant { key_cid, .. } | FetchAuthority::Derivation { key_cid, .. } => {
            resolve_holders(
                key_cid,
                &records,
                &found.device,
                options.expect_output.as_ref(),
            )
        }
        FetchAuthority::Output { cid } => resolve_output_holders(cid, &records, &found.device),
    };
    let mut own_deadline = options.until;
    let mut family_draw = None;
    let selection = match (exact, family_method.as_ref(), authority.key()) {
        (Ok(selection), _, _) => selection,
        (
            Err(miss @ (FetchGap::NoRecord | FetchGap::LocalOnlyCustody { .. })),
            Some(method),
            Some(local),
        ) if options.expect_output.is_none() => {
            let deadline = Instant::now()
                .checked_add(Duration::from_secs(
                    options.total.unwrap_or(FETCH_TOTAL.as_secs()),
                ))
                .ok_or_else(|| {
                    ArtifactError::InvalidArguments("--total exceeds the clock range".into())
                })?;
            let Some((chosen, selection)) =
                family::select(options, method, local, &found, &records, deadline)?
            else {
                return Err(gap(&miss));
            };
            let family = method
                .family_cid()
                .map_err(|e| ArtifactError::Gap(e.to_string()))?;
            if !options.quiet {
                eprintln!(
                    "fetch: selected key {} from family {family} on miss for {}",
                    chosen.cid(),
                    authority.cid()
                );
            }
            family_draw = Some((family, authority.cid().clone()));
            own_deadline = Some(deadline);
            authority = chosen;
            selection
        }
        (Err(why), _, _) => return Err(gap(&why)),
    };
    let scope = crate::flow::repository::repository_scope(&options.repo)
        .map_err(|e| ArtifactError::Gap(format!("fetch gap: local-store: {e}")))?;
    let stall = options.stall.unwrap_or(FETCH_STALL.as_secs());
    let total = if let Some(end) = own_deadline {
        remaining_seconds(end)?
    } else {
        options.total.unwrap_or(FETCH_TOTAL.as_secs())
    };
    let request = FetchRequest {
        nonce: FetchRequest::fresh_nonce(),
        conformance_copy: options.conformance_copy,
        // Older readers deny unknown fields. Keep their original private
        // request shape and check the length before retaining the result.
        update_bytes: options.update_bytes.filter(|_| {
            ServeLock::holder(&peer_dir).is_some_and(|pid| {
                std::fs::canonicalize(format!("/proc/{pid}/exe")).is_ok_and(|exe| {
                    std::fs::canonicalize("/proc/self/exe").is_ok_and(|this| exe == this)
                })
            })
        }),
        inputs_only: false,
        document: None,
        authority: authority.clone(),
        output: selection.output.clone(),
        expect_output: options.expect_output.clone(),
        holders: selection.holders.clone(),
        dest: dest.clone(),
        scope: scope.to_string(),
        transport: options.transport,
        stall_s: stall,
        total_s: total,
    };
    let variant_receipt = variants::receipt(&authority, &found.device)?;
    let queue = fetch_queue_dir(&peer_dir);
    ensure_queue_dir(&queue)?;
    let stem = request.stem();
    let request_path = fetch_request_path(&queue, &stem);
    let done_path = fetch_done_path(&queue, &stem);
    let expected = FetchFor::of(&request);
    write_queue_file(&request_path, &request)?;
    let wait = Duration::from_secs(total.saturating_add(stall).saturating_add(30));
    let wait = own_deadline.map_or(wait, |end| {
        wait.min(end.saturating_duration_since(Instant::now()))
    });
    let Some(done) = wait_for_answer(&done_path, &expected, wait) else {
        // Unclaimed: withdrawn here. Claimed: the daemon is told to stop, and whatever it
        // answers later names this request's nonce, which nobody waits on any more.
        if std::fs::remove_file(&request_path).is_err() {
            let _ = write_queue_file(&fetch_cancel_path(&queue, &stem), &expected);
        }
        return Err(ArtifactError::Gap(format!(
            "fetch gap: deadline-exceeded: this device's epr peer serve did not answer the \
             queued fetch within {} s; it was withdrawn",
            wait.as_secs()
        )));
    };
    match done {
        FetchDone::Installed {
            fetched_from,
            chunks_fetched,
            chunks_resumed,
            bytes_fetched,
            use_record,
            wasted,
            seconds,
            manifest,
            ..
        } => {
            if let FetchAuthority::Derivation { key_cid, .. }
            | FetchAuthority::Variant { key_cid, .. } = &authority
            {
                custody::record_divergence(&found.served_root, &found.device, key_cid, &selection)?;
            }
            options.received.set(bytes_fetched);
            if options.quiet {
                return Ok(ExitCode::SUCCESS);
            }
            if !options.json && selection.outputs.len() > 1 {
                println!(
                    "divergence: key {} outputs {} chosen {} rule {}",
                    authority.cid(),
                    selection
                        .outputs
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(","),
                    selection.output,
                    selection.rule
                );
            }
            if options.json {
                let mut receipt = serde_json::json!({
                    "installed": dest,
                    "keyCid": authority.key().map(|_| authority.cid()),
                    "authority": authority,
                    "output": selection.output,
                    "rule": selection.rule,
                    "outputs": selection.outputs,
                    "manifest": manifest,
                    "fetchedFrom": fetched_from,
                    "chunksFetched": chunks_fetched,
                    "chunksResumed": chunks_resumed,
                    "bytesFetched": bytes_fetched,
                    "use": use_record,
                    "wasted": wasted,
                    "seconds": seconds,
                });
                if request.conformance_copy {
                    receipt["conformanceCopy"] = serde_json::json!(true);
                }
                if let Some(serde_json::Value::Object(fields)) = variant_receipt {
                    receipt["bytesCached"] =
                        serde_json::json!(dest.metadata()?.len().saturating_sub(bytes_fetched));
                    for (name, value) in fields {
                        receipt[name] = value;
                    }
                }
                if let Some((family, requested_key)) = family_draw {
                    receipt["family"] = serde_json::json!(family);
                    receipt["requestedKey"] = serde_json::json!(requested_key);
                }
                println!("{receipt}");
            } else {
                println!(
                    "fetched {} from {} (rule {}, {chunks_fetched} chunks, {chunks_resumed} resumed, \
                     {wasted} bytes wasted, {seconds:.1} s)",
                    dest.display(),
                    fetched_from.join(", "),
                    selection.rule
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        FetchDone::Gap { gap: why, .. } => Err(gap(&why)),
        FetchDone::InputDocument { .. } => Err(ArtifactError::Gap(
            "unexpected input document answer".into(),
        )),
    }
}

#[cfg(test)]
mod conformance_copy_tests {
    use super::*;

    #[test]
    fn only_explicit_tier_output_fetch_may_request_a_conformance_copy() {
        let cid = BlobCid::compute_bytes(b"copy").to_string();
        for invalid in [
            "fetch --method file".to_string(),
            "conform local sibling notes --method file".to_string(),
            "inputs diff local sibling".to_string(),
            format!("fetch --output {cid} --method file"),
            format!("fetch --output {cid} --input input"),
            format!("fetch --output {cid} --transport iroh-blobs"),
            format!("holders --output {cid}"),
            format!("fetch --output {cid} --family {cid}"),
            format!("fetch --output {cid} --key {cid}"),
            format!("fetch --output {cid} --expect-output {cid}"),
        ] {
            let args = format!("{invalid} --dest unused --conformance-copy")
                .split_whitespace()
                .map(String::from)
                .collect::<Vec<_>>();
            assert!(
                matches!(run(&args), Err(ArtifactError::InvalidArguments(_))),
                "{invalid}"
            );
        }
        assert!(Options::parse(&["--conformance-copy=false".into()]).is_err());
    }
}

#[cfg(test)]
mod payload_format_statement_tests {
    use super::*;

    fn epr_descriptor() -> MethodDescriptor {
        MethodDescriptor {
            name: "mesh-build".into(),
            tools: Default::default(),
            flags: vec!["--bin=epr".into(), "--features=blob-store".into()],
            params: None,
            exec: None,
            step: None,
            embedder: None,
            view: Vec::new(),
            non_path_inputs: Default::default(),
            deterministic: false,
        }
    }

    fn epr_options() -> Options {
        Options {
            bytes: Some(PathBuf::from("built-epr")),
            release_bin: Some("epr".into()),
            ..Options::default()
        }
    }

    #[test]
    fn descriptor_blob_store_text_cannot_override_the_built_binary_answer() {
        let slot =
            payload_formats_slot_with(&epr_options(), &epr_descriptor(), b"exact bytes", |_| {
                Ok(vec![crate::payload::PayloadFormat::DirectoryV1])
            })
            .unwrap();
        assert_eq!(slot.as_deref(), Some("env:payload-formats=directory-v1"));
    }

    #[test]
    fn an_epr_binary_that_cannot_answer_refuses_the_put_statement() {
        for why in ["exit status: 2", "payload formats answer is not JSON"] {
            let error = payload_formats_slot_with(
                &epr_options(),
                &epr_descriptor(),
                b"exact bytes",
                |_| Err(why.to_string()),
            )
            .unwrap_err();
            let said = error.to_string();
            assert!(
                said.contains("the epr bytes cannot state payload formats"),
                "{said}"
            );
            assert!(said.contains(why), "{said}");
            assert_eq!(said.lines().count(), 1, "{said}");
        }
    }
}

#[cfg(test)]
#[path = "artifact/crossing_fits_tests.rs"]
mod crossing_fits_tests;
#[cfg(test)]
#[path = "artifact/target_tests.rs"]
mod target_tests;
