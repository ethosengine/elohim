//! `epr flow` — derive REA/ValueFlows records from the repository filesystem and walk
//! the developer value chain (spec §3–§5,
//! `genesis/docs/superpowers/specs/2026-07-18-epr-rea-valueflow-fabric-design.md`).
//!
//! The projection is deterministic + idempotent: resource identity is the canonical body
//! CID (frontmatter excluded, matching the Python cite oracle), all timestamps come from
//! git, and records are deduped by CID against the existing sidecar before append.

pub mod acceptance;
pub mod arrival;
pub mod backlog;
pub mod carry;
mod changelog;
pub mod cites;
pub mod claim;
pub mod closures;
pub mod cluster_state;
pub mod concern;
pub mod concerns;
pub mod context;
pub mod context_sections;
pub mod edges;
pub mod enrich;
pub mod env_scope;
pub mod fulfill;
pub mod gaps;
mod gate_fence;
pub mod governor;
pub mod graduate;
mod habit_census;
pub mod habits;
pub mod intend;
pub mod ledger;
pub mod ledger_view;
pub mod mapping;
pub mod measures;
pub mod memory;
pub mod misses;
pub mod note;
pub mod note_relay;
pub mod parity;
pub mod participate;
pub mod placement;
pub mod plane;
mod planning;
pub mod presence;
pub mod project;
pub mod published_head;
pub mod read;
pub mod reading;
pub mod reconciliation;
pub mod registers;
pub mod repository;
pub mod store_fold;
pub use repository::{repository_agent, repository_scope};
pub mod registry;
pub mod report;
pub mod retract;
pub mod scope;
pub mod seal;
pub mod sense;
pub(crate) mod sprint;
mod sprint_draws;
pub mod stasis;
pub mod station_check;
pub mod station_crossing;
pub mod station_files;
pub mod station_history;
pub mod station_lineage;
pub mod station_order;
pub mod station_verbs;
pub mod stations;
pub mod stations_file;
pub mod stocks;
pub(crate) mod timing;
pub mod walk;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use cid::Cid;
use elohim_epr_rea::{atom_cid, AgentRef, PinnedRef};
use eprfs_core::BlobCid;

/// Historical Elohim scope; retained for decoding fixtures and old addresses.
/// Production operations resolve the explicit local repository declaration.
pub const REPO_AGENT: &str = "repo:ethosengine/elohim";

/// Errors surfaced by the `flow` command family.
#[derive(Debug, thiserror::Error)]
pub enum FlowError {
    #[error("invalid arguments: {0}")]
    InvalidArguments(String),

    #[error("failed to read {path}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("io: {0}")]
    Io(#[from] std::io::Error),

    #[error("recipe registry parse ({path}): {source}")]
    Yaml {
        path: PathBuf,
        #[source]
        source: serde_yaml::Error,
    },

    #[error("json: {0}")]
    Json(#[from] serde_json::Error),

    #[error("fabric: {0}")]
    Fabric(#[from] elohim_epr_rea::FabricError),

    #[error("resource not found in sidecar labels or the tree: {0}")]
    UnknownResource(String),

    /// A declared route cannot run here and now — its interpreter, module, model or pinned bytes
    /// were checked at call time and found wanting. Not a fault in the question: a caller reports
    /// the reason on its screen and answers without that route.
    #[error("unavailable: {0}")]
    Unavailable(String),

    /// Another device's channel root could not be folded: it is not admitted, not reachable, or
    /// its tree does not hold events at their own CIDs. Nothing partial is trusted.
    #[error("fold: {0}")]
    Fold(String),
}

pub type FlowResult<T> = std::result::Result<T, FlowError>;

/// A label index: `cid string -> repo-relative path or descriptive label`.
pub type Labels = BTreeMap<String, String>;

#[cfg(feature = "peer")]
pub(crate) use eprfs_peer::via_device;

/// Match the peer slot grammar even in an offline build. Tag and subject are positional.
#[cfg(not(feature = "peer"))]
pub(crate) fn via_device(event: &elohim_epr_rea::FlowEvent) -> Option<&str> {
    event
        .classified_as
        .iter()
        .skip(2)
        .find_map(|slot| slot.strip_prefix("via:"))
}

/// Options shared by the flow subcommands.
struct GlobalOpts {
    root: PathBuf,
    json: bool,
}

/// `; did you mean …?` for a flag a flow subcommand does not take: its own
/// flags and the two every subcommand shares.
fn flag_hint(word: &str, own: &[&str]) -> String {
    let mut known = vec!["--json", "--root"];
    known.extend_from_slice(own);
    crate::hint::did_you_mean(word, "", &known)
}

/// Every flow subcommand, as a person types it.
const SUBCOMMANDS: &[&str] = &[
    "project",
    "backlog",
    "planning",
    "walk",
    "status",
    "seal",
    "reseal",
    "hold",
    "claim",
    "context",
    "ledger",
    "fulfill",
    "intend",
    "note",
    #[cfg(feature = "peer")]
    "gate-produce",
    #[cfg(feature = "peer")]
    "gate-use",
    "gate-fence",
    "enrich",
    "report",
    "stocks",
    "concerns",
    "memory",
    "cites",
    "retract",
    "sense",
    "habit",
    "reading",
    "carry",
    #[cfg(feature = "peer")]
    "halt",
    #[cfg(feature = "peer")]
    "halts",
    #[cfg(feature = "peer")]
    "unhalt",
    #[cfg(feature = "peer")]
    "accept-doubt",
    #[cfg(feature = "peer")]
    "grant-end",
    #[cfg(feature = "peer")]
    "landing",
    "graduate",
    "stations",
    "presence",
    "reconcile",
    "store",
];

/// Entry point invoked by `main` for `epr flow …`.
pub fn run(args: &[String]) -> FlowResult<ExitCode> {
    let Some(sub) = args.first().map(String::as_str) else {
        return Err(FlowError::InvalidArguments(usage()));
    };

    // `--help` is a question, so it is answered on STDOUT with a zero exit. The bare `epr flow`
    // arm above stays an argument ERROR (usage on stderr, non-zero) because an invocation that
    // named no subcommand asked for something this command cannot do — the two look similar and
    // are not the same event.
    if sub == "--help" || sub == "-h" {
        println!("{}", usage());
        return Ok(ExitCode::SUCCESS);
    }

    match sub {
        "project" => {
            let (opts, rest) = parse_global(&args[1..])?;
            let mut recipes = default_recipes(&opts.root);
            let mut adopt: Option<PathBuf> = None;
            let mut dry_run = false;
            let mut any_commit = false;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--dry-run" => {
                        dry_run = true;
                        i += 1;
                    }
                    // Mint from a tree that is not the published head. The summary names the
                    // commit read, which is all the station asks of a run it does not refuse.
                    "--any-commit" => {
                        any_commit = true;
                        i += 1;
                    }
                    "--recipes" => {
                        let value = rest.get(i + 1).ok_or_else(|| {
                            FlowError::InvalidArguments("--recipes needs a path".into())
                        })?;
                        recipes = resolve_under(&opts.root, value);
                        i += 2;
                    }
                    // The one-shot relocation. Takes an optional directory so the ordinary call is
                    // bare; the default is the kit's own home, which is the only directory this
                    // ever needs to read in practice.
                    "--adopt-gap-items" => {
                        let value = rest.get(i + 1).filter(|v| !v.starts_with("--"));
                        adopt = Some(match value {
                            Some(dir) => resolve_under(&opts.root, dir),
                            None => opts.root.join(".claude/memory-kit/gap-items"),
                        });
                        i += 1 + usize::from(value.is_some());
                    }
                    other => {
                        return Err(FlowError::InvalidArguments(format!(
                            "unknown project argument `{other}`{}",
                            flag_hint(
                                other,
                                &[
                                    "--recipes",
                                    "--adopt-gap-items",
                                    "--dry-run",
                                    "--any-commit"
                                ]
                            )
                        )))
                    }
                }
            }
            // Adoption is a MOVE, not a projection: it relocates the fallback store and returns,
            // rather than also deriving records, so the operator can see exactly what moved before
            // anything reads it.
            if let Some(source) = adopt {
                let summary = project::adopt_gap_items(&opts.root, &source)?;
                if opts.json {
                    println!("{}", serde_json::to_string_pretty(&summary)?);
                } else {
                    summary.render();
                }
                return Ok(ExitCode::SUCCESS);
            }
            // Station ledgers-fold-once/Flow-root: a minted intent has no withdrawal, so a tree
            // that is not the device's published head (or carries uncommitted edits the projector
            // reads) mints nothing unless told to; every run names the commit it read.
            let mint = if dry_run {
                project::Mint::DryRun
            } else {
                project::Mint::Append
            };
            let outcome = published_head::guarded_project(
                &opts.root,
                &recipes,
                &crate::device::published_refs(),
                mint,
                any_commit,
            )?;
            let summary = match outcome {
                published_head::Outcome::Ran(summary) => summary,
                published_head::Outcome::Refused(tree) => {
                    if opts.json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&serde_json::json!({
                                "refused": true,
                                "reason": tree.refusal(),
                                "tree": tree,
                            }))?
                        );
                    } else {
                        eprintln!("{}", tree.refusal());
                    }
                    return Ok(ExitCode::from(published_head::EXIT_REFUSED));
                }
            };
            if opts.json {
                println!("{}", serde_json::to_string_pretty(&summary)?);
            } else {
                summary.render(&opts.root);
            }
            Ok(ExitCode::SUCCESS)
        }
        "changelog" => changelog::run(&args[1..]),
        "walk" => {
            let Some(target) = args.get(1).filter(|a| !a.starts_with("--")) else {
                return Err(FlowError::InvalidArguments(
                    "usage: epr flow walk <path|process-or-intent-cid> [--json] [--root DIR]"
                        .into(),
                ));
            };
            let (opts, rest) = parse_global(&args[2..])?;
            if let Some(other) = rest.first() {
                return Err(FlowError::InvalidArguments(format!(
                    "unknown walk argument `{other}`{}",
                    flag_hint(other, &[])
                )));
            }
            // A record addressed by its atom CID (a Process or an Intent) walks directly; a
            // document still walks by its path.
            if let Ok(cid) = target.parse::<Cid>() {
                let result = walk::walk_cid(&opts.root, &cid)?;
                if opts.json {
                    println!("{}", serde_json::to_string_pretty(&result)?);
                } else {
                    result.render();
                }
                return Ok(ExitCode::SUCCESS);
            }
            let result = walk::walk(&opts.root, target)?;
            if opts.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                result.render();
            }
            Ok(ExitCode::SUCCESS)
        }
        "status" => {
            let (opts, rest) = parse_global(&args[1..])?;
            if let Some(other) = rest.first() {
                return Err(FlowError::InvalidArguments(format!(
                    "unknown status argument `{other}`{}",
                    flag_hint(other, &[])
                )));
            }
            let result = walk::status(&opts.root)?;
            if opts.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                result.render();
            }
            Ok(ExitCode::SUCCESS)
        }
        "seal" => run_seal(&args[1..]),
        "reseal" => run_reseal(&args[1..]),
        "hold" => run_hold(&args[1..]),
        "claim" => crossing_after(&args[1..], run_claim),
        "intend" => run_intend(&args[1..]),
        "carry" => run_carry(&args[1..]),
        #[cfg(feature = "peer")]
        "halt" => carry::halt::run_halt(&args[1..]),
        #[cfg(feature = "peer")]
        "halts" => carry::halt::run_halts(&args[1..]),
        #[cfg(feature = "peer")]
        "unhalt" => carry::halt::run_unhalt(&args[1..]),
        #[cfg(feature = "peer")]
        "accept-doubt" => carry::halt::run_accept_doubt(&args[1..]),
        #[cfg(feature = "peer")]
        "grant-end" => carry::halt::run_grant_end(&args[1..]),
        #[cfg(feature = "peer")]
        "landing" => carry::landing::command::run(&args[1..]),
        "graduate" => {
            let (opts, rest) = parse_global(&args[1..])?;
            if wants_help(&rest) {
                println!("usage: {}", graduate::USAGE);
                return Ok(ExitCode::SUCCESS);
            }
            graduate::run(&rest, opts.json)
        }
        "context" => run_context(&args[1..]),
        "ledger" => run_ledger(&args[1..]),
        "fulfill" => crossing_after(&args[1..], run_fulfill),
        "note" => crossing_after(&args[1..], run_note),
        #[cfg(feature = "peer")]
        "gate-produce" => {
            let (opts, rest) = parse_global(&args[1..])?;
            if wants_help(&rest) {
                println!("usage: epr flow gate-produce --root DIR < native-gate-receipt.json");
            } else if rest.is_empty() {
                let cid =
                    crate::artifact::gate_produce::record(&opts.root, std::io::stdin().lock())?;
                println!("{cid}");
            } else {
                return Err(FlowError::InvalidArguments(
                    "gate-produce takes a JSON receipt on stdin".into(),
                ));
            }
            Ok(ExitCode::SUCCESS)
        }
        #[cfg(feature = "peer")]
        "gate-use" => {
            let (opts, rest) = parse_global(&args[1..])?;
            if wants_help(&rest) {
                println!("usage: epr flow gate-use --root DIR < draw.json");
            } else if rest.is_empty() {
                let cid = crate::artifact::gate_use::record(&opts.root, std::io::stdin().lock())?;
                println!("{cid}");
            } else {
                return Err(FlowError::InvalidArguments(
                    "gate-use takes a JSON request on stdin".into(),
                ));
            }
            Ok(ExitCode::SUCCESS)
        }
        "gate-fence" => run_gate_fence(&args[1..]),
        "enrich" => run_enrich(&args[1..]),
        "report" => run_report(&args[1..]),
        "reading" => run_reading(&args[1..]),
        "stocks" => run_stocks(&args[1..]),
        "planning" => planning::run(&args[1..]),
        "backlog" => run_backlog(&args[1..]),
        "concerns" => run_concerns(&args[1..]),
        "memory" => memory::run(&args[1..]),
        "cites" => run_cites(&args[1..]),
        "retract" => run_retract(&args[1..]),
        "sense" => run_sense(&args[1..]),
        "fold" => run_fold(&args[1..]),
        "habit" => run_habit(&args[1..]),
        "presence" => presence::run(&args[1..]),
        "stations" => arrival::run(&args[1..]),
        "reconcile" => run_reconcile(&args[1..]),
        "station" => run_station(&args[1..]),
        "store" => store_fold::run(&args[1..]),
        other => Err(FlowError::InvalidArguments(format!(
            "unknown flow subcommand `{other}`{}\n{}",
            crate::hint::did_you_mean(other, "epr flow", SUBCOMMANDS),
            usage()
        ))),
    }
}

/// `epr flow gate-fence`: one JSON object on stdout and exit 0 when it answered, whatever the
/// answer. No answer is an error, which exits 2 with nothing on stdout.
fn run_gate_fence(args: &[String]) -> FlowResult<ExitCode> {
    use std::io::Write as _;

    let (opts, rest) = parse_global(args)?;
    if wants_help(&rest) {
        println!("usage: {}", gate_fence::USAGE);
        return Ok(ExitCode::SUCCESS);
    }
    let ask = gate_fence::Ask::parse(&rest).map_err(FlowError::InvalidArguments)?;
    let finding = ask.answer(&opts.root).map_err(FlowError::Unavailable)?;
    // Not `println!`: a reader that went away is an error with exit 2, and no panic.
    writeln!(std::io::stdout(), "{}", serde_json::to_string(&finding)?)?;
    Ok(ExitCode::SUCCESS)
}

/// `epr flow concerns --corrections [--since YYYY-MM-DD] [--json]`.
///
/// A subcommand of its own rather than another `context` flag: the edge view answers "which sealed
/// assertions drifted", and this answers "which recorded corrections were never discharged". They
/// share the word `concern` and nothing else — one reads the cite/sidecar edge planes, the other
/// reads run-note identity — and folding them into one flag surface is how a reader ends up
/// believing a clean edge page means there is nothing outstanding.
fn run_concerns(args: &[String]) -> FlowResult<ExitCode> {
    let (opts, rest) = parse_global(args)?;
    if wants_help(&rest) || rest.is_empty() {
        println!(
            "usage: epr flow concerns --corrections [--since YYYY-MM-DD] [--json] [--root DIR]"
        );
        return Ok(ExitCode::SUCCESS);
    }
    plane::notice_stranded(&opts.root);
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--corrections" => i += 1,
            "--since" => i += 2,
            other => {
                return Err(FlowError::InvalidArguments(format!(
                    "unknown concerns argument `{other}`{} — today the surface is --corrections",
                    flag_hint(other, &["--corrections", "--since"])
                )))
            }
        }
    }
    if !rest.iter().any(|a| a == "--corrections") {
        return Err(FlowError::InvalidArguments(
            "epr flow concerns needs --corrections; the sealed-edge view is `epr flow context <path> --concerns`".into(),
        ));
    }
    let since = take_opt(&rest, "--since")?;
    let result = concerns::corrections(&opts.root, since.as_deref())?;
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&result)?);
    } else {
        print!("{}", result.render_text());
    }
    // Parity with the reading this replaces: an unreadable ledger row is a REVALIDATE, and a
    // revalidation signal that exits zero is a signal nothing acts on.
    Ok(if result.issues.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(2)
    })
}

/// The positional `<file>` (first non-flag argument) plus the remaining args untouched.
fn positional_file(args: &[String]) -> FlowResult<(&str, &[String])> {
    match args.first() {
        Some(first) if !first.starts_with("--") => Ok((first.as_str(), &args[1..])),
        _ => Err(FlowError::InvalidArguments(
            "expected a <file> argument".into(),
        )),
    }
}

/// Pull a `--key <value>` option out of `rest`, erroring on a missing value.
fn take_opt(rest: &[String], key: &str) -> FlowResult<Option<String>> {
    let mut i = 0;
    while i < rest.len() {
        if rest[i] == key {
            let value = rest
                .get(i + 1)
                .ok_or_else(|| FlowError::InvalidArguments(format!("{key} needs a value")))?;
            return Ok(Some(value.clone()));
        }
        i += 1;
    }
    Ok(None)
}

fn run_seal(args: &[String]) -> FlowResult<ExitCode> {
    let (file, tail) = positional_file(args)?;
    let (opts, rest) = parse_global(tail)?;
    let on = take_opt(&rest, "--on")?
        .ok_or_else(|| FlowError::InvalidArguments("seal needs --on <upstream>".into()))?;
    // `--governor` absent → auto-derive from `.claude/epr-meta/governors.yaml` (spec §3).
    // An explicit `--governor` is a binding override that bypasses derivation entirely.
    let governor = take_opt(&rest, "--governor")?;
    let desc = take_opt(&rest, "--desc")?;
    let outcome = seal::seal(&opts.root, file, &on, governor.as_deref(), desc)?;
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&outcome)?);
    } else {
        outcome.render();
    }
    Ok(ExitCode::SUCCESS)
}

fn run_reseal(args: &[String]) -> FlowResult<ExitCode> {
    let (file, tail) = positional_file(args)?;
    let (opts, rest) = parse_global(tail)?;
    let on = take_opt(&rest, "--on")?;
    let all_stale = rest.iter().any(|a| a == "--all-stale");
    let outcomes = seal::reseal(&opts.root, file, on.as_deref(), all_stale)?;
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&outcomes)?);
    } else {
        for outcome in &outcomes {
            outcome.render();
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn run_hold(args: &[String]) -> FlowResult<ExitCode> {
    // `--scope` selects the SUBSTRATE-scope arm: the live↔held mover, not a cite-seal hold on one
    // document. The two share a verb because they are the same act at two granularities — holding
    // an artifact whose upstream is not ready — and the flag, not a second command name, is what
    // says which plane. The scope arm takes no positional file, so the branch is unambiguous.
    if args.iter().any(|a| a == "--scope") {
        return run_hold_scope(args);
    }
    let (file, tail) = positional_file(args)?;
    let (opts, rest) = parse_global(tail)?;
    let on = take_opt(&rest, "--on")?
        .ok_or_else(|| FlowError::InvalidArguments("hold needs --on <upstream>".into()))?;
    let reason = take_opt(&rest, "--reason")?
        .ok_or_else(|| FlowError::InvalidArguments("hold needs --reason <text>".into()))?;
    let valid_from = take_opt(&rest, "--valid-from")?;
    let outcome = seal::hold(&opts.root, file, &on, reason, valid_from.as_deref())?;
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&outcome)?);
    } else {
        outcome.render();
    }
    Ok(ExitCode::SUCCESS)
}

/// `epr flow hold --scope [--apply] [--set <res>=<on|off|degraded>] [--env] [--json]
/// [--cluster-state PATH]`.
///
/// The mover. Default is a DRY RUN that prints exactly what `--apply` would do — the same default
/// `scope-reconcile.py` carries, and for the same reason: a `git mv` across the plate is atomic and
/// wide, so seeing it first is the cheap half of the loop.
///
/// `--env` prints only the derived runtime export and performs no move, so
/// `eval "$(epr flow hold --scope --env)"` is safe in a shell profile.
fn run_hold_scope(args: &[String]) -> FlowResult<ExitCode> {
    let (opts, rest) = parse_global(args)?;
    let cluster =
        placement::cluster_state_arg(&opts.root, take_opt(&rest, "--cluster-state")?.as_deref())?;
    if rest.iter().any(|a| a == "--env") {
        println!("{}", scope::env_line(&opts.root, cluster.as_deref()));
        return Ok(ExitCode::SUCCESS);
    }
    let apply = rest.iter().any(|a| a == "--apply");
    let report = match take_opt(&rest, "--set")? {
        Some(arg) => scope::set_state(&opts.root, &arg, apply, cluster.as_deref())?,
        None => scope::hold_scope(&opts.root, apply, cluster.as_deref())?,
    };
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    }
    Ok(ExitCode::SUCCESS)
}

/// `epr flow ledger <path|cid>` — the FORWARD read, whose human output is markdown a caller
/// pastes into a document. One positional argument for the same reason `context` has one.
fn run_ledger(args: &[String]) -> FlowResult<ExitCode> {
    let Some(target) = args.first().filter(|a| !a.starts_with("--")) else {
        return Err(FlowError::InvalidArguments(
            "usage: epr flow ledger <path|cid> [--json] [--root DIR]".into(),
        ));
    };
    let target = target.clone();
    let (opts, rest) = parse_global(&args[1..])?;
    if let Some(other) = rest.first() {
        return Err(FlowError::InvalidArguments(format!(
            "unknown ledger argument `{other}`{}",
            flag_hint(other, &[])
        )));
    }
    let result = ledger::ledger(&opts.root, &target)?;
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&result)?);
    } else {
        result.render();
    }
    Ok(ExitCode::SUCCESS)
}

/// `epr flow context <path|cid>` — the READ verb. Its only argument is positional, because the
/// question it answers is "tell me about THIS", and a required flag on a one-argument read is
/// ceremony rather than precision.
fn run_context(args: &[String]) -> FlowResult<ExitCode> {
    let Some(target) = args.first().filter(|a| !a.starts_with("--")) else {
        return Err(FlowError::InvalidArguments(
            "usage: epr flow context <path|cid> [--notes N] [--section DOT_PATH --offset N --limit N] [--concerns --offset N --limit N --all-states] [--json] [--root DIR]\n       epr flow context <dir> --participate [--limit N] [--json] [--root DIR]".into(),
        ));
    };
    let target = target.clone();
    let (opts, rest) = parse_global(&args[1..])?;
    plane::notice_stranded(&opts.root);
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--notes" | "--offset" | "--limit" | "--section" => i += 2,
            "--concerns" | "--all-states" | "--participate" => i += 1,
            other => {
                return Err(FlowError::InvalidArguments(format!(
                    "unknown context argument `{other}`{}",
                    flag_hint(
                        other,
                        &[
                            "--notes",
                            "--offset",
                            "--limit",
                            "--section",
                            "--concerns",
                            "--all-states",
                            "--participate"
                        ]
                    )
                )))
            }
        }
    }
    if rest.iter().any(|a| a == "--participate") {
        // The participation read (spec 2026-11-22-participation-read-design, cut 1) is its own
        // screen: it takes a directory and none of the plain read's windows.
        let mut limit = participate::DEFAULT_LIMIT;
        let mut j = 0;
        while j < rest.len() {
            match rest[j].as_str() {
                "--participate" => j += 1,
                "--limit" => {
                    let raw = rest.get(j + 1).map(String::as_str).unwrap_or("");
                    limit = raw
                        .trim()
                        .parse::<usize>()
                        .ok()
                        .filter(|n| (1..=participate::MAX_LIMIT).contains(n))
                        .ok_or_else(|| {
                            FlowError::InvalidArguments(format!(
                                "--limit takes a count from 1 to {}, got `{raw}`",
                                participate::MAX_LIMIT
                            ))
                        })?;
                    j += 2;
                }
                other => {
                    return Err(FlowError::InvalidArguments(format!(
                        "--participate takes only --limit, --json and --root, not `{other}`"
                    )))
                }
            }
        }
        let result = participate::participate(&opts.root, &target, limit)?;
        if opts.json {
            println!("{}", serde_json::to_string_pretty(&result)?);
        } else {
            print!("{}", result.render_text());
        }
        return Ok(ExitCode::SUCCESS);
    }
    if let Some(section) = take_opt(&rest, "--section")? {
        if rest
            .iter()
            .any(|a| a == "--concerns" || a == "--all-states")
        {
            return Err(FlowError::InvalidArguments(
                "--section cannot combine with --concerns/--all-states".into(),
            ));
        }
        let count = |key: &str, default: usize| -> FlowResult<usize> {
            take_opt(&rest, key)?.map_or(Ok(default), |raw| {
                raw.parse().map_err(|_| {
                    FlowError::InvalidArguments(format!("{key} needs a nonnegative count"))
                })
            })
        };
        let result = context_sections::context_section(
            &opts.root,
            &target,
            &section,
            count("--notes", context::DEFAULT_NOTES)?,
            count("--offset", 0)?,
            count("--limit", 20)?,
        )?;
        if opts.json {
            println!("{}", serde_json::to_string_pretty(&result)?);
        } else {
            print!("{}", result.render_text());
        }
        return Ok(ExitCode::SUCCESS);
    }
    if rest.iter().any(|a| a == "--concerns") {
        let count = |key: &str, default: usize| -> FlowResult<usize> {
            take_opt(&rest, key)?.map_or(Ok(default), |raw| {
                raw.parse().map_err(|_| {
                    FlowError::InvalidArguments(format!("{key} needs a nonnegative count"))
                })
            })
        };
        let result = concerns::concerns_with(
            &opts.root,
            &target,
            count("--offset", 0)?,
            count("--limit", 20)?,
            rest.iter().any(|a| a == "--all-states"),
        )?;
        if opts.json {
            println!("{}", serde_json::to_string_pretty(&result)?);
        } else {
            print!("{}", result.render_text());
        }
        return Ok(ExitCode::SUCCESS);
    }
    if rest
        .iter()
        .any(|a| a == "--offset" || a == "--limit" || a == "--all-states")
    {
        return Err(FlowError::InvalidArguments(
            "--offset/--limit require --concerns or --section; --all-states requires --concerns"
                .into(),
        ));
    }
    let notes = match take_opt(&rest, "--notes")? {
        Some(raw) => raw.trim().parse::<usize>().map_err(|_| {
            FlowError::InvalidArguments(format!("--notes needs a count, got `{raw}`"))
        })?,
        None => context::DEFAULT_NOTES,
    };
    let result = context::context_with(&opts.root, &target, notes)?;
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&result)?);
    } else {
        result.render();
        if plane::flows_present(&opts.root) {
            if let Ok(view) =
                presence::read::snapshot(&opts.root, None, None, Some(&target), None, None, true)
            {
                if view["rows"].as_array().is_some_and(|rows| !rows.is_empty()) {
                    print!("{}", presence::read::render(&view));
                }
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// `epr flow claim` — the verb by which an actor TAKES one intent.
///
/// The whole tail is walked once before any value is read, the way `stocks` does it: `take_opt`
/// scans for a `--key value` pair and ignores what it does not recognise, so a mistyped
/// `--supercede` would otherwise read as "no supersede intended" and turn a deliberate takeover
/// into a duplicate refusal the caller never asked for.
/// Run a station verb, then cross its record when this command holds authority over the served
/// store (station-records-cross design §7). The verb's own outcome is never changed: a crossing
/// that fails is a warning, and the next verb, serve start or `epr flow station cross --repair`
/// repairs it.
fn crossing_after(
    args: &[String],
    verb: fn(&[String]) -> FlowResult<ExitCode>,
) -> FlowResult<ExitCode> {
    // A preview writes nothing, so it crosses nothing (review of 592cddbc25, finding 6). Nor does
    // a question about usage.
    if wants_help(args) || args.iter().any(|arg| arg == "--dry-run") {
        return verb(args);
    }
    let before = parse_global(args)
        .ok()
        .map(|(opts, _)| station_crossing::ledger_len(&opts.root));
    let result = verb(args);
    if let (true, Some(before), Ok((opts, _))) = (result.is_ok(), before, parse_global(args)) {
        station_crossing::after_verb(&opts.root, before);
    }
    result
}

const CLAIM_USAGE: &str =
    "usage: epr flow claim --on <habit/station|intent-cid|gap-id|path> [--brief <path>] \
     [--serves <habit-id|gitlink-path#habit-id>] [--supersede] [--session <id>] \
     [--as agent:<role>@<model>] [--json] [--root DIR]\n\n  \
     Takes one piece of work for this session. A standing claim on the same work is refused by \
     name unless --supersede. --serves checks that the habit is declared here, or in the named \
     submodule at its committed revision. An explicit --as names a provider without binding the \
     session's registered actor.";

fn run_claim(args: &[String]) -> FlowResult<ExitCode> {
    if wants_help(args) {
        println!("{CLAIM_USAGE}");
        return Ok(ExitCode::SUCCESS);
    }
    let (opts, rest) = parse_global(args)?;
    // Only `epr flow note` is relayed out of a sandbox; this write refuses there, first.
    if let Some(refusal) = plane::store_refusal(&opts.root) {
        return Err(FlowError::Io(refusal));
    }
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--supersede" => i += 1,
            "--on" | "--as" | "--brief" | "--serves" | "--session" => i += 2,
            other => {
                return Err(FlowError::InvalidArguments(format!(
                    "unknown claim argument `{other}`{}",
                    flag_hint(
                        other,
                        &[
                            "--supersede",
                            "--on",
                            "--as",
                            "--brief",
                            "--serves",
                            "--session"
                        ]
                    )
                )))
            }
        }
    }
    let on = take_opt(&rest, "--on")?.ok_or_else(|| {
        FlowError::InvalidArguments("claim needs --on <intent-cid|gap-id|path>".into())
    })?;
    let brief = take_opt(&rest, "--brief")?;
    let serves = take_opt(&rest, "--serves")?;
    let actor = note::NoteActor {
        as_ref: take_opt(&rest, "--as")?,
        session: resolve_session(take_opt(&rest, "--session")?),
    };
    let outcome = claim::claim(
        &opts.root,
        &claim::ClaimRequest {
            on: &on,
            brief: brief.as_deref(),
            serves: serves.as_deref(),
            supersede: rest.iter().any(|a| a == "--supersede"),
            actor: &actor,
        },
    )?;
    if !opts.json {
        for warning in &outcome.warnings {
            eprintln!("{warning}");
        }
        // A local claim over a bound crossed standing claim warns and is not refused (§8).
        if let Some(device) = station_crossing::claimed_elsewhere_at(&opts.root, &on) {
            eprintln!(
                "warning: {on} is claimed on {device} (a crossed record); this claim stands here \
                 beside it"
            );
        }
    }
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&outcome)?);
    } else {
        outcome.render();
    }
    Ok(ExitCode::SUCCESS)
}

const ADMIT_VERDICT_USAGE: &str = "epr flow carry admit-verdict --project P --closure K --commit C (--device <did> | --own) [--carry <claim CID>: a measurement's one run] [--json] [--root DIR]";
#[cfg(not(feature = "peer"))]
const ADMIT_UPDATE_USAGE: &str =
    "epr flow carry admit-update (absent: this epr was built without the `peer` feature)";
#[cfg(feature = "peer")]
const ADMIT_UPDATE_USAGE: &str = "epr flow carry admit-update --device <did> --grant <commitment-cid> --project P --closure K --commit C --ref refs/heads/NAME [--json] [--root DIR]";
const CARRY_RECORD_USAGE: &str = "epr flow carry record <carry-claim-commitment> --project P --closure K [--inputs-hash H] --commit C [--built-at T] [--agent-id A] --machinery candidate|exec-root [--exec-root-commit X] --exit-status N --exited-at T [--stopped yield|switch-off|deadline|supervision] [--not-published no-stage|end-check|publish-failed] [--acknowledged none] [--grant G] [--json] [--root DIR]";

/// `epr flow carry verify-grant` — read the complete local grant audit; effects require the
/// explicit failure-void flag and verifying session. `epr flow carry admit-verdict` — whether a
/// lander may reuse one recorded gate verdict; it writes nothing.
fn run_carry(args: &[String]) -> FlowResult<ExitCode> {
    if args.first().map(String::as_str) == Some("show") {
        return carry::proposal::run(&args[1..]);
    }
    if args.first().map(String::as_str) == Some("admit-verdict") {
        return run_carry_admit(&args[1..]);
    }
    if args.first().map(String::as_str) == Some("record") {
        return run_carry_record(&args[1..]);
    }
    match args.first().map(String::as_str) {
        #[cfg(feature = "peer")]
        Some("admit-update") => return carry::update::run(&args[1..]),
        Some("answerer") => return carry::watcher::run_answerer(&args[1..]),
        Some("observe") => return carry::watcher::run_observe(&args[1..]),
        Some("watch") => return carry::watcher::run_watch(&args[1..]),
        _ => {}
    }
    if args.first().map(String::as_str) != Some("verify-grant") {
        return Err(FlowError::InvalidArguments(format!(
            "usage: epr flow carry verify-grant <commitment-cid> [--void-on-failure --session S] [--json] [--root DIR]\n       epr flow carry verify-grant <commitment-cid> --jenkins-runner <did> --json [--root DIR]\n       epr flow carry verify-grant --clause <clause-cid> [--void-on-failure --session S] [--json] [--root DIR]\n       {CARRY_RECORD_USAGE}\n       {ADMIT_VERDICT_USAGE}\n       {ADMIT_UPDATE_USAGE}\n       {}\n       {}\n       {}\n       {}",
            carry::proposal::USAGE,
            carry::watcher::ANSWERER_USAGE,
            carry::watcher::OBSERVE_USAGE,
            carry::watcher::WATCH_USAGE
        )));
    }
    let (opts, rest) = parse_global(&args[1..])?;
    if let [grant, flag, runner] = rest.as_slice() {
        if flag == "--jenkins-runner" {
            if !opts.json {
                return Err(FlowError::InvalidArguments(
                    "verify-grant --jenkins-runner requires --json".into(),
                ));
            }
            let (audit, code) = carry::grant::jenkins_audit(&opts.root, grant, runner)?;
            println!("{audit}");
            return Ok(code);
        }
    }
    let void_on_failure = rest.iter().any(|arg| arg == "--void-on-failure");
    let session = take_opt(&rest, "--session")?;
    if !void_on_failure && session.is_some() {
        return Err(FlowError::InvalidArguments(
            "verify-grant --session applies only with --void-on-failure".into(),
        ));
    }
    let mut target_args = Vec::new();
    let mut index = 0;
    while index < rest.len() {
        match rest[index].as_str() {
            "--void-on-failure" => index += 1,
            "--session" => index += 2,
            _ => {
                target_args.push(rest[index].clone());
                index += 1;
            }
        }
    }
    let target = if target_args.first().map(String::as_str) == Some("--clause") {
        if target_args.len() != 2 {
            return Err(FlowError::InvalidArguments(
                "verify-grant --clause needs exactly one clause CID".into(),
            ));
        }
        carry::grant::VerifyTarget::Clause(&target_args[1])
    } else {
        if target_args.len() != 1 || target_args[0].starts_with("--") {
            return Err(FlowError::InvalidArguments(
                "verify-grant needs one Commitment CID or --clause <clause-cid>".into(),
            ));
        }
        carry::grant::VerifyTarget::Commitment(&target_args[0])
    };
    let result = if void_on_failure {
        let session = session
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| {
                FlowError::InvalidArguments(
                    "verify-grant --void-on-failure requires an explicit --session <S>".into(),
                )
            })?;
        carry::grant::verify_grant_voiding_failure(&opts.root, target, session)?
    } else {
        carry::grant::verify_grant(&opts.root, target)?
    };
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&result)?);
    } else {
        result.render();
    }
    Ok(result.exit_code())
}

/// `epr flow carry record`: append the trusted carrier's statement after a carried gate exits.
fn run_carry_record(args: &[String]) -> FlowResult<ExitCode> {
    let value_flags = [
        "--project",
        "--closure",
        "--inputs-hash",
        "--commit",
        "--built-at",
        "--agent-id",
        "--machinery",
        "--exec-root-commit",
        "--exit-status",
        "--exited-at",
        "--stopped",
        "--not-published",
        "--acknowledged",
        "--grant",
        "--root",
    ];
    for flag in value_flags.into_iter().chain(["--json"]) {
        if args.iter().filter(|arg| arg.as_str() == flag).count() > 1 {
            return Err(FlowError::InvalidArguments(format!(
                "carry record accepts {flag} at most once"
            )));
        }
    }
    let carry_raw = args
        .first()
        .filter(|arg| !arg.starts_with("--"))
        .ok_or_else(|| {
            FlowError::InvalidArguments("carry record needs one carry-claim Commitment CID".into())
        })?;
    let mut index = 1;
    while index < args.len() {
        match args[index].as_str() {
            "--json" => index += 1,
            flag if value_flags.contains(&flag) => {
                if args
                    .get(index + 1)
                    .is_none_or(|value| value.starts_with("--"))
                {
                    return Err(FlowError::InvalidArguments(format!(
                        "carry record {flag} needs a value"
                    )));
                }
                index += 2;
            }
            other => {
                return Err(FlowError::InvalidArguments(format!(
                    "unknown carry record argument `{other}`{}",
                    flag_hint(other, &value_flags)
                )))
            }
        }
    }
    let (opts, rest) = parse_global(args)?;
    let need = |flag: &str| -> FlowResult<String> {
        take_opt(&rest, flag)?
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| FlowError::InvalidArguments(format!("carry record needs {flag}")))
    };
    let carry: Cid = carry_raw.parse().map_err(|_| {
        FlowError::InvalidArguments(format!(
            "carry record resource `{carry_raw}` is not a content identifier"
        ))
    })?;
    let grant = take_opt(&rest, "--grant")?
        .map(|raw| {
            raw.parse::<Cid>().map_err(|_| {
                FlowError::InvalidArguments(format!(
                    "carry record --grant `{raw}` is not a content identifier"
                ))
            })
        })
        .transpose()?;
    let machinery = match need("--machinery")?.as_str() {
        "candidate" if take_opt(&rest, "--exec-root-commit")?.is_none() => {
            carry::admit::carrier::Machinery::Candidate
        }
        "candidate" => {
            return Err(FlowError::InvalidArguments(
                "carry record --exec-root-commit applies only to --machinery exec-root".into(),
            ))
        }
        "exec-root" => carry::admit::carrier::Machinery::ExecRoot(need("--exec-root-commit")?),
        other => {
            return Err(FlowError::InvalidArguments(format!(
                "carry record --machinery needs candidate|exec-root, got `{other}`"
            )))
        }
    };
    let parse_time = |flag: &str, raw: &str| -> FlowResult<chrono::DateTime<chrono::Utc>> {
        chrono::DateTime::parse_from_rfc3339(raw)
            .map(|time| time.with_timezone(&chrono::Utc))
            .map_err(|_| FlowError::InvalidArguments(format!("carry record {flag} is RFC3339")))
    };
    let exit_status = need("--exit-status")?.parse::<i32>().map_err(|_| {
        FlowError::InvalidArguments("carry record --exit-status is an integer".into())
    })?;
    let stopped = take_opt(&rest, "--stopped")?
        .map(|raw| {
            carry::admit::carrier::Stopped::parse(&raw).ok_or_else(|| {
                FlowError::InvalidArguments(format!(
                    "carry record --stopped needs yield|switch-off|deadline|supervision, got `{raw}`"
                ))
            })
        })
        .transpose()?;
    let not_published = take_opt(&rest, "--not-published")?
        .map(|raw| {
            carry::admit::carrier::NotPublished::parse(&raw).ok_or_else(|| {
                FlowError::InvalidArguments(format!(
                    "carry record --not-published needs no-stage|end-check|publish-failed, got `{raw}`"
                ))
            })
        })
        .transpose()?;
    let unacknowledged = match take_opt(&rest, "--acknowledged")?.as_deref() {
        None => false,
        Some(carry::admit::carrier::ACKNOWLEDGED_NONE) => true,
        Some(raw) => {
            return Err(FlowError::InvalidArguments(format!(
                "carry record --acknowledged takes only none (no session acknowledged the run), got `{raw}`"
            )))
        }
    };
    let owed = carry::admit::carrier::attestation_owed(exit_status, stopped, not_published);
    let attested = |flag: &str| -> FlowResult<Option<String>> {
        match take_opt(&rest, flag)? {
            Some(value) if value.trim().is_empty() => Err(FlowError::InvalidArguments(format!(
                "carry record needs {flag}"
            ))),
            None if owed => Err(FlowError::InvalidArguments(format!(
                "carry record needs {flag}"
            ))),
            value => Ok(value),
        }
    };
    let inputs_hash = attested("--inputs-hash")?;
    let built_at = attested("--built-at")?
        .map(|raw| parse_time("--built-at", &raw))
        .transpose()?;
    let agent_id = attested("--agent-id")?;
    let exited_at_raw = need("--exited-at")?;
    let record = carry::admit::carrier::CarrierRecord {
        carry,
        grant,
        project: need("--project")?,
        closure: need("--closure")?,
        inputs_hash,
        commit: need("--commit")?,
        built_at,
        agent_id,
        machinery,
        exit_status,
        exited_at: parse_time("--exited-at", &exited_at_raw)?,
        stopped,
        not_published,
        unacknowledged,
    };
    let runner = carry::grant::current_device().map_err(FlowError::InvalidArguments)?;
    let event = carry::admit::carrier::build_event(&opts.root, &record, &runner)?;
    let event_cid = event.cid()?;
    let elohim_epr_rea::FlowRecord::Event(event_data) = &event else {
        unreachable!("carrier builder returned a non-event")
    };
    carry::admit::carrier::CarrierRecord::parse(event_data)
        .map_err(|why| FlowError::InvalidArguments(format!("carry record is malformed: {why}")))?;
    let written = carry::admit::carrier::write_record_once(&opts.root, &record, &runner)?;
    if opts.json {
        println!(
            "{}",
            serde_json::json!({"written": written, "event": event_cid.to_string()})
        );
    } else if written {
        println!("recorded carrier event {event_cid}");
    } else {
        println!("carrier event {event_cid} already recorded (replay)");
    }
    Ok(ExitCode::SUCCESS)
}

/// `epr flow carry admit-verdict`: read-only, so it opens no store and writes no record under any
/// outcome. Exit 0 only when it admits; 1 on a decided refusal (its answer still prints, with
/// `admit: false`), as `verify-grant` exits 1 when a grant fails; 2 on a usage error or an
/// unreadable flow log (every `epr flow` error exits 2).
fn run_carry_admit(args: &[String]) -> FlowResult<ExitCode> {
    let (opts, rest) = parse_global(args)?;
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--project" | "--closure" | "--commit" | "--device" | "--carry" => {
                if rest.get(i + 1).is_none_or(|value| value.starts_with("--")) {
                    return Err(FlowError::InvalidArguments(format!(
                        "{} needs a value\nusage: {ADMIT_VERDICT_USAGE}",
                        rest[i]
                    )));
                }
                i += 2;
            }
            "--own" => i += 1,
            other => {
                return Err(FlowError::InvalidArguments(format!(
                    "unknown admit-verdict argument `{other}`{}\nusage: {ADMIT_VERDICT_USAGE}",
                    flag_hint(
                        other,
                        &[
                            "--project",
                            "--closure",
                            "--commit",
                            "--device",
                            "--own",
                            "--carry"
                        ]
                    )
                )))
            }
        }
    }
    let need = |flag: &str| -> FlowResult<String> {
        take_opt(&rest, flag)?
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| {
                FlowError::InvalidArguments(format!(
                    "admit-verdict needs {flag}\nusage: {ADMIT_VERDICT_USAGE}"
                ))
            })
    };
    let project = need("--project")?;
    let closure = need("--closure")?;
    let commit = need("--commit")?;
    let device = take_opt(&rest, "--device")?;
    let carry = take_opt(&rest, "--carry")?;
    if carry.is_some() && !misses::is_measure(&project) {
        return Err(FlowError::InvalidArguments(format!(
            "--carry asks about one run of a measurement; every verdict of the gate `{project}` must stand\nusage: {ADMIT_VERDICT_USAGE}"
        )));
    }
    let own = rest.iter().any(|arg| arg == "--own");
    let source = match (device.as_deref(), own) {
        (Some(device), false) if !device.trim().is_empty() => {
            carry::admit::VerdictSource::Device(device)
        }
        (None, true) => carry::admit::VerdictSource::Own,
        _ => {
            return Err(FlowError::InvalidArguments(format!(
                "admit-verdict needs exactly one of --device <did> or --own\nusage: {ADMIT_VERDICT_USAGE}"
            )))
        }
    };
    #[cfg(feature = "peer")]
    let fold = carry::DeviceFold::read(&opts.root);
    #[cfg(feature = "peer")]
    let (root, me) = (fold.root.as_path(), fold.me.as_deref());
    #[cfg(feature = "peer")]
    let admits: Box<carry::Admits<'_>> = Box::new(|device: &str| fold.admits(device));
    #[cfg(not(feature = "peer"))]
    let (root, me): (&Path, Option<&str>) = (opts.root.as_path(), None);
    #[cfg(not(feature = "peer"))]
    let admits: Box<carry::Admits<'_>> = Box::new(|_: &str| false);
    let decision = carry::admit::admit_verdict(
        root,
        &carry::admit::AdmitRequest {
            project: &project,
            closure: &closure,
            commit: &commit,
            source,
            carry: carry.as_deref(),
            me,
            admits: &*admits,
        },
    )?;
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&decision)?);
    } else {
        decision.render();
    }
    Ok(if decision.admit {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// `epr flow intend` — author one landing-queue act.
fn run_intend(args: &[String]) -> FlowResult<ExitCode> {
    let (opts, rest) = parse_global(args)?;
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--change" | "--tree" | "--base" | "--class" | "--closure" | "--predicted-base"
            | "--chain-len" | "--supersedes" | "--session" | "--verified" | "--gate-s"
            | "--rebased-from" | "--misses" | "--ref" | "--miss" | "--p90" | "--wait-until"
            | "--land" | "--tip" | "--commit" | "--landed-as" | "--regated-s" | "--withdraw"
            | "--why" | "--dismiss" | "--capsule" | "--measures" | "--as" | "--carry"
            | "--release-carry" | "--project" | "--valid-for" | "--carry-decision" | "--role"
            | "--freshness-s" | "--max-wait-s" | "--grant" | "--exec-root" | "--declined"
            | "--missing" => i += 2,
            other => {
                return Err(FlowError::InvalidArguments(format!(
                    "unknown intend argument `{other}`{}",
                    flag_hint(
                        other,
                        &[
                            "--change",
                            "--tree",
                            "--base",
                            "--class",
                            "--closure",
                            "--predicted-base",
                            "--chain-len",
                            "--supersedes",
                            "--session",
                            "--verified",
                            "--rebased-from",
                            "--gate-s",
                            "--misses",
                            "--ref",
                            "--miss",
                            "--p90",
                            "--wait-until",
                            "--land",
                            "--tip",
                            "--commit",
                            "--landed-as",
                            "--regated-s",
                            "--withdraw",
                            "--why",
                            "--dismiss",
                            "--capsule",
                            "--measures",
                            "--as",
                            "--carry",
                            "--release-carry",
                            "--project",
                            "--miss",
                            "--valid-for",
                            "--carry-decision",
                            "--role",
                            "--freshness-s",
                            "--wait-until",
                            "--max-wait-s",
                            "--grant",
                            "--exec-root",
                            "--declined",
                            "--missing"
                        ]
                    )
                )))
            }
        }
    }
    let parse_u64 = |flag: &str| -> FlowResult<Option<u64>> {
        take_opt(&rest, flag)?.map_or(Ok(None), |raw| {
            raw.parse::<u64>().map(Some).map_err(|_| {
                FlowError::InvalidArguments(format!("{flag} needs a nonnegative integer"))
            })
        })
    };
    if let Some(carry_mode) = ["--carry", "--release-carry", "--carry-decision"]
        .into_iter()
        .find(|flag| rest.iter().any(|arg| arg == flag))
    {
        return run_intend_carry(&opts, &rest, carry_mode);
    }
    let explicit_modes = [
        "--verified",
        "--misses",
        "--land",
        "--withdraw",
        "--dismiss",
    ]
    .into_iter()
    .filter(|flag| rest.iter().any(|arg| arg == flag))
    .count();
    let raise = rest.iter().any(|arg| {
        matches!(
            arg.as_str(),
            "--change"
                | "--tree"
                | "--base"
                | "--class"
                | "--closure"
                | "--predicted-base"
                | "--chain-len"
                | "--supersedes"
        )
    });
    if explicit_modes + usize::from(raise) != 1 {
        return Err(FlowError::InvalidArguments(
            "intend needs exactly one mode: raise flags, --verified, --misses, --land, --withdraw or --dismiss"
                .to_string(),
        ));
    }
    let (mode_name, mode_flags): (&str, &[&str]) = if raise {
        (
            "raise",
            &[
                "--change",
                "--tree",
                "--base",
                "--class",
                "--closure",
                "--predicted-base",
                "--chain-len",
                "--supersedes",
                "--rebased-from",
                "--commit",
                "--regated-s",
                "--session",
                "--measures",
                "--as",
            ],
        )
    } else if rest.iter().any(|arg| arg == "--verified") {
        (
            "verified",
            &["--verified", "--gate-s", "--measures", "--as"],
        )
    } else if rest.iter().any(|arg| arg == "--misses") {
        (
            "misses",
            &[
                "--misses",
                "--commit",
                "--ref",
                "--miss",
                "--p90",
                "--wait-until",
                "--measures",
                "--as",
            ],
        )
    } else if rest.iter().any(|arg| arg == "--land") {
        (
            "land",
            &[
                "--land",
                "--tip",
                "--commit",
                "--landed-as",
                "--regated-s",
                "--measures",
                "--as",
            ],
        )
    } else if rest.iter().any(|arg| arg == "--withdraw") {
        ("withdraw", &["--withdraw", "--why", "--measures", "--as"])
    } else {
        ("dismiss", &["--dismiss", "--capsule", "--measures", "--as"])
    };
    for flag in rest.iter().step_by(2) {
        if !mode_flags.contains(&flag.as_str()) {
            return Err(FlowError::InvalidArguments(format!(
                "{flag} is not valid in intend {mode_name} mode"
            )));
        }
    }
    let closures = take_opts_all(&rest, "--closure")?;
    let misses = take_opts_all(&rest, "--miss")?;
    let p90 = take_opts_all(&rest, "--p90")?;
    let capsules = take_opts_all(&rest, "--capsule")?;
    let session = resolve_session(take_opt(&rest, "--session")?);
    let change = take_opt(&rest, "--change")?;
    let tree = take_opt(&rest, "--tree")?;
    let base = take_opt(&rest, "--base")?;
    let class = take_opt(&rest, "--class")?;
    let predicted_base = take_opt(&rest, "--predicted-base")?;
    let supersedes = take_opt(&rest, "--supersedes")?;
    let verified_intent = take_opt(&rest, "--verified")?;
    let misses_intent = take_opt(&rest, "--misses")?;
    let land_intent = take_opt(&rest, "--land")?;
    let tip = take_opt(&rest, "--tip")?;
    let commit = take_opt(&rest, "--commit")?;
    let git_ref = take_opt(&rest, "--ref")?;
    let landed_as = take_opt(&rest, "--landed-as")?;
    let withdraw_intent = take_opt(&rest, "--withdraw")?;
    let why = take_opt(&rest, "--why")?;
    let dismiss_intent = take_opt(&rest, "--dismiss")?;
    fn need<'a>(value: Option<&'a str>, flag: &str) -> FlowResult<&'a str> {
        value.ok_or_else(|| FlowError::InvalidArguments(format!("intend needs {flag} <value>")))
    }
    let mode = if raise {
        intend::IntendMode::Raise(intend::RaiseRequest {
            change: need(change.as_deref(), "--change")?,
            tree: need(tree.as_deref(), "--tree")?,
            base: need(base.as_deref(), "--base")?,
            class: need(class.as_deref(), "--class")?,
            closures: &closures,
            predicted_base: predicted_base.as_deref(),
            chain_len: parse_u64("--chain-len")?,
            supersedes: supersedes.as_deref(),
            session: session.as_deref(),
            rebase: intend::VerifiedRebase::parse(
                take_opt(&rest, "--rebased-from")?,
                commit,
                parse_u64("--regated-s")?,
            )?,
        })
    } else if let Some(intent) = verified_intent.as_deref() {
        intend::IntendMode::Verified(intend::VerifiedRequest {
            intent,
            gate_s: parse_u64("--gate-s")?,
            rebase: None,
        })
    } else if let Some(intent) = misses_intent.as_deref() {
        intend::IntendMode::Misses(intend::MissesRequest {
            intent,
            commit: need(commit.as_deref(), "--commit")?,
            git_ref: need(git_ref.as_deref(), "--ref")?,
            misses: &misses,
            p90: &p90,
            wait_until: parse_u64("--wait-until")?,
        })
    } else if let Some(intent) = land_intent.as_deref() {
        intend::IntendMode::Land(intend::LandRequest {
            intent,
            tip: need(tip.as_deref(), "--tip")?,
            commit: need(commit.as_deref(), "--commit")?,
            landed_as: need(landed_as.as_deref(), "--landed-as")?,
            regated_s: parse_u64("--regated-s")?,
        })
    } else if let Some(intent) = withdraw_intent.as_deref() {
        intend::IntendMode::Withdraw(intend::WithdrawRequest {
            intent,
            why: why.as_deref(),
        })
    } else {
        intend::IntendMode::Dismiss(intend::DismissRequest {
            intent: need(dismiss_intent.as_deref(), "--dismiss")?,
            capsule: &capsules,
        })
    };
    let measures = take_opt(&rest, "--measures")?.map(PathBuf::from);
    let actor = note::NoteActor {
        as_ref: take_opt(&rest, "--as")?,
        session: session.clone(),
    };
    let outcome = intend::intend(
        &opts.root,
        &intend::IntendRequest {
            mode,
            measures: measures.as_deref(),
            actor: &actor,
        },
    )?;
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&outcome)?);
    } else {
        outcome.render();
    }
    Ok(ExitCode::SUCCESS)
}

/// `epr flow intend --carry …` (write), `--release-carry …` (end it), and
/// `--carry-decision …` (read one answer).
///
/// Both are their own modes: `--closure` here is one closure key for `--project`, not the
/// raise form's `project=key` pairs, so the carry modes are dispatched before raise detection.
fn run_intend_carry(opts: &GlobalOpts, rest: &[String], mode: &str) -> FlowResult<ExitCode> {
    let (mode_name, mode_flags): (&str, &[&str]) = match mode {
        "--carry" => (
            "carry",
            &[
                "--carry",
                "--project",
                "--closure",
                "--miss",
                "--valid-for",
                "--change",
                "--session",
                "--measures",
                "--as",
                "--grant",
                "--exec-root",
                "--declined",
                "--missing",
            ],
        ),
        "--release-carry" => (
            "release-carry",
            &[
                "--release-carry",
                "--session",
                "--measures",
                "--as",
                "--grant",
            ],
        ),
        _ => (
            "carry-decision",
            &[
                "--carry-decision",
                "--project",
                "--closure",
                "--role",
                "--freshness-s",
                "--wait-until",
                "--max-wait-s",
            ],
        ),
    };
    for flag in rest.iter().step_by(2) {
        if !mode_flags.contains(&flag.as_str()) {
            return Err(FlowError::InvalidArguments(format!(
                "{flag} is not valid in intend {mode_name} mode"
            )));
        }
    }
    fn need(value: Option<String>, flag: &str) -> FlowResult<String> {
        value.ok_or_else(|| FlowError::InvalidArguments(format!("intend needs {flag} <value>")))
    }
    let parse_u64 = |flag: &str| -> FlowResult<Option<u64>> {
        take_opt(rest, flag)?.map_or(Ok(None), |raw| {
            raw.parse::<u64>().map(Some).map_err(|_| {
                FlowError::InvalidArguments(format!("{flag} needs a nonnegative integer"))
            })
        })
    };
    #[cfg(feature = "peer")]
    let fold = carry::DeviceFold::read(&opts.root);
    #[cfg(feature = "peer")]
    let (root, me) = (fold.root.as_path(), fold.me.as_deref());
    #[cfg(feature = "peer")]
    let admits: Box<carry::Admits<'_>> = Box::new(|device: &str| fold.admits(device));
    #[cfg(not(feature = "peer"))]
    let (root, me): (&Path, Option<&str>) = (opts.root.as_path(), None);
    #[cfg(not(feature = "peer"))]
    let admits: Box<carry::Admits<'_>> = Box::new(|_: &str| false);
    let landing = misses::landing_probe(root);
    // A granted act is the runner's (ruling R4 of the C1 cut): no session, no named actor, and no
    // session variable or process ancestry is read.
    let grant = take_opt(rest, "--grant")?;
    if grant.is_some() && rest.iter().any(|arg| arg == "--session" || arg == "--as") {
        return Err(FlowError::InvalidArguments(
            "--session and --as are refused beside --grant: a granted carry is the runner's act"
                .to_string(),
        ));
    }
    let runner = match &grant {
        Some(_) => Some(carry::grant::current_device().map_err(FlowError::InvalidArguments)?),
        None => None,
    };
    let actor = if grant.is_some() {
        note::NoteActor::default()
    } else {
        note::NoteActor {
            as_ref: take_opt(rest, "--as")?,
            session: resolve_session(take_opt(rest, "--session")?),
        }
    };

    if mode_name == "release-carry" {
        let measures = take_opt(rest, "--measures")?.map(PathBuf::from);
        let commitment = need(take_opt(rest, "--release-carry")?, "--release-carry")?;
        let receipt = carry::write_release(
            &opts.root,
            &carry::ReleaseRequest {
                commitment: &commitment,
                measures: measures.as_deref(),
                actor: &actor,
                me,
                admits: admits.as_ref(),
                landing: &landing,
                grant: grant
                    .as_deref()
                    .zip(runner.as_deref())
                    .map(|(grant, runner)| carry::RunnerGrant { grant, runner }),
            },
        )?;
        if opts.json {
            println!("{}", serde_json::to_string_pretty(&receipt)?);
        } else {
            receipt.render();
        }
        return Ok(ExitCode::SUCCESS);
    }

    let project = need(take_opt(rest, "--project")?, "--project")?;
    let closure = need(take_opt(rest, "--closure")?, "--closure")?;

    if mode_name == "carry" {
        let measures = take_opt(rest, "--measures")?.map(PathBuf::from);
        let intent = need(take_opt(rest, "--carry")?, "--carry")?;
        let miss = need(take_opt(rest, "--miss")?, "--miss")?;
        let change = take_opt(rest, "--change")?;
        let exec_root = take_opt(rest, "--exec-root")?;
        let missing = take_opt(rest, "--missing")?;
        if missing.is_some() && !rest.iter().any(|arg| arg == "--declined") {
            return Err(FlowError::InvalidArguments(
                "missing-token: --missing applies only beside --declined capacity".to_string(),
            ));
        }
        if let Some(reason) = take_opt(rest, "--declined")? {
            // A declined claim records a refusal: it holds nothing, so it has no bound and names
            // no execution root, and it is always the runner's act under a grant.
            let (Some(grant), Some(runner)) = (grant.as_deref(), runner.as_deref()) else {
                return Err(FlowError::InvalidArguments(
                    "--declined needs --grant <commitment-cid>: a decline is recorded under a grant"
                        .to_string(),
                ));
            };
            if rest
                .iter()
                .any(|arg| arg == "--valid-for" || arg == "--exec-root")
            {
                return Err(FlowError::InvalidArguments(
                    "--declined takes no --valid-for or --exec-root: a decline holds nothing"
                        .to_string(),
                ));
            }
            let receipt = carry::write_decline(
                &opts.root,
                &carry::DeclineRequest {
                    intent: &intent,
                    project: &project,
                    closure: &closure,
                    miss: &miss,
                    reason: &reason,
                    missing: missing.as_deref(),
                    grant: carry::RunnerGrant { grant, runner },
                    change: change.as_deref(),
                    measures: measures.as_deref(),
                    me,
                    admits: admits.as_ref(),
                },
            )?;
            if opts.json {
                println!("{}", serde_json::to_string_pretty(&receipt)?);
            } else {
                receipt.render();
            }
            return Ok(ExitCode::SUCCESS);
        }
        let valid_for_s = parse_u64("--valid-for")?.ok_or_else(|| {
            FlowError::InvalidArguments("intend needs --valid-for <seconds>".to_string())
        })?;
        let granted = match (grant.as_deref(), runner.as_deref(), exec_root.as_deref()) {
            (Some(grant), Some(runner), Some(exec_root)) => Some(carry::Granted {
                grant,
                exec_root,
                runner,
            }),
            (Some(_), _, None) => return Err(FlowError::InvalidArguments(
                "a granted carry needs --exec-root <commit>: the claim names its execution root"
                    .to_string(),
            )),
            (None, _, Some(_)) => {
                return Err(FlowError::InvalidArguments(
                    "--exec-root applies only beside --grant".to_string(),
                ))
            }
            _ => None,
        };
        // A write lands in the store this device's peer serves, or is refused there.
        let receipt = carry::write_carry(
            &opts.root,
            &carry::CarryRequest {
                intent: &intent,
                project: &project,
                closure: &closure,
                miss: &miss,
                valid_for_s,
                change: change.as_deref(),
                bound: None,
                measures: measures.as_deref(),
                actor: &actor,
                me,
                admits: admits.as_ref(),
                landing: &landing,
                granted,
            },
        )?;
        if opts.json {
            println!("{}", serde_json::to_string_pretty(&receipt)?);
        } else {
            receipt.render();
        }
        return Ok(ExitCode::SUCCESS);
    }

    let intent_raw = need(take_opt(rest, "--carry-decision")?, "--carry-decision")?;
    let intent: Cid = intent_raw.parse().map_err(|_| {
        FlowError::InvalidArguments(format!(
            "--carry-decision `{intent_raw}` is not a content identifier"
        ))
    })?;
    let role = need(take_opt(rest, "--role")?, "--role")?;
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| {
            u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
        });
    let freshness_flag = parse_u64("--freshness-s")?;
    let wait_until = parse_u64("--wait-until")?;
    let max_wait_s = parse_u64("--max-wait-s")?;
    #[cfg(feature = "peer")]
    let (freshness_s, max_skew_s) = (freshness_flag.or(fold.freshness_s), fold.max_skew_s);
    #[cfg(not(feature = "peer"))]
    let (freshness_s, max_skew_s) = (freshness_flag, None);
    #[cfg(feature = "peer")]
    let last_seen = |device: &str| fold.last_seen_ms(device);
    #[cfg(not(feature = "peer"))]
    let last_seen = |_: &str| None;
    let records = carry::fold_records(root)?;
    // A lander's own stop-waiting time is the one its misses event carries, unless given here.
    let wait_until = wait_until.or_else(|| {
        carry::own_wait_until(&records, admits.as_ref(), me, &intent, &project, &closure)
    });
    let role = match role.as_str() {
        "carrier" => carry::CarryRole::Carrier,
        "lander" => carry::CarryRole::Lander(carry::LanderBounds {
            freshness_s,
            max_skew_s,
            last_seen_ms: &last_seen,
            wait_until,
            // Without a caller's deadline the lander waits for nothing: zero runs it here.
            max_wait_s: max_wait_s.unwrap_or(0),
        }),
        other => {
            return Err(FlowError::InvalidArguments(format!(
                "--role needs carrier|lander, got `{other}`"
            )))
        }
    };
    let decision = carry::decide(
        &records,
        &carry::CarryQuery {
            intent: &intent,
            project: &project,
            closure: &closure,
            admits: admits.as_ref(),
            me,
            now_unix_s: now_ms / 1000,
            role,
            landing: &landing,
        },
    );
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&decision)?);
    } else {
        decision.render();
    }
    Ok(ExitCode::SUCCESS)
}

const FULFILL_USAGE: &str =
    "usage: epr flow fulfill --on <habit/station|commitment-cid|gap-id> --report <path> \
     --status DONE|DONE_WITH_CONCERNS [--commit <sha>]... [--session <id>] \
     [--as agent:<role>@<model>] [--defer-planning-tick] [--json] [--root DIR]\n       \
     epr flow fulfill <report.json> [--dry-run] [--surface-prefix genesis/a2o] [--json] \
     [--root DIR]\n\n  \
     The first form finishes work that was claimed, from its written report. NEEDS_CONTEXT, \
     BLOCKED and HOLD are refused: record those with `epr flow note --kind observation`. The \
     second form reads an a2o sprint report.";

/// `epr flow fulfill` — ONE verb, two arms, branched on whether the first argument is a flag.
///
/// The positional arm (`fulfill <report.json>`) reads an a2o sprint report and is byte-compatible
/// with what it has always done. The flag arm (`fulfill --on …`) discharges one claimed gap-item
/// commitment from an authored task report. Branching on the argument SHAPE rather than adding a
/// second subcommand keeps "discharge a promise" one word in the surface, which is what it is in
/// the ledger.
fn run_fulfill(args: &[String]) -> FlowResult<ExitCode> {
    if wants_help(args) {
        println!("{FULFILL_USAGE}");
        return Ok(ExitCode::SUCCESS);
    }
    if args.first().is_some_and(|first| first.starts_with("--")) {
        return run_fulfill_on(args);
    }
    let (file, tail) = positional_file(args)?;
    let (opts, rest) = parse_global(tail)?;
    let mut fulfill_opts = fulfill::FulfillOptions::default();
    // Only `epr flow note` is relayed out of a sandbox; this write refuses there, first. A
    // preview writes nothing and is left to run.
    if !rest.iter().any(|arg| arg == "--dry-run") {
        if let Some(refusal) = plane::store_refusal(&opts.root) {
            return Err(FlowError::Io(refusal));
        }
    }
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--dry-run" => {
                fulfill_opts.dry_run = true;
                i += 1;
            }
            "--surface-prefix" => {
                let value = rest.get(i + 1).ok_or_else(|| {
                    FlowError::InvalidArguments("--surface-prefix needs a value".into())
                })?;
                fulfill_opts.surface_prefix = value.clone();
                i += 2;
            }
            other => {
                return Err(FlowError::InvalidArguments(format!(
                    "unknown fulfill argument `{other}`{}",
                    flag_hint(
                        other,
                        &[
                            "--dry-run",
                            "--surface-prefix",
                            "--commit",
                            "--on",
                            "--report",
                            "--status",
                            "--as",
                            "--session"
                        ]
                    )
                )))
            }
        }
    }
    let report_path = resolve_under(&opts.root, file);
    let summary = fulfill::fulfill(&opts.root, &report_path, &fulfill_opts)?;
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&summary)?);
    } else {
        summary.render();
    }
    Ok(ExitCode::SUCCESS)
}

/// The task-report arm of `fulfill`. Repeatable `--commit` is walked positionally rather than
/// through `take_opt`, which returns only the FIRST match — a second SHA silently dropped is
/// evidence silently dropped.
fn run_fulfill_on(args: &[String]) -> FlowResult<ExitCode> {
    let (opts, rest) = parse_global(args)?;
    // Only `epr flow note` is relayed out of a sandbox; this write refuses there, first.
    if let Some(refusal) = plane::store_refusal(&opts.root) {
        return Err(FlowError::Io(refusal));
    }
    let mut commits = Vec::new();
    let mut defer_tick = false;
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--defer-planning-tick" if !defer_tick => {
                defer_tick = true;
                i += 1;
            }
            "--commit" => {
                let value = rest
                    .get(i + 1)
                    .ok_or_else(|| FlowError::InvalidArguments("--commit needs a sha".into()))?;
                commits.push(value.clone());
                i += 2;
            }
            "--on" | "--report" | "--status" | "--as" | "--session" => i += 2,
            other => {
                return Err(FlowError::InvalidArguments(format!(
                    "unknown fulfill argument `{other}`{}",
                    flag_hint(
                        other,
                        &[
                            "--dry-run",
                            "--surface-prefix",
                            "--commit",
                            "--on",
                            "--report",
                            "--status",
                            "--as",
                            "--session"
                        ]
                    )
                )))
            }
        }
    }
    let on = take_opt(&rest, "--on")?.ok_or_else(|| {
        FlowError::InvalidArguments("fulfill needs --on <commitment-cid|gap-id>".into())
    })?;
    let report = take_opt(&rest, "--report")?
        .ok_or_else(|| FlowError::InvalidArguments("fulfill needs --report <path>".into()))?;
    let status = take_opt(&rest, "--status")?.ok_or_else(|| {
        FlowError::InvalidArguments("fulfill needs --status DONE|DONE_WITH_CONCERNS".into())
    })?;
    let actor = note::NoteActor {
        as_ref: take_opt(&rest, "--as")?,
        session: resolve_session(take_opt(&rest, "--session")?),
    };
    let outcome = fulfill::fulfill_with_projection(
        &opts.root,
        defer_tick,
        &fulfill::FulfillOnRequest {
            on: &on,
            report: &report,
            status: &status,
            commits: &commits,
            actor: &actor,
            argv: args,
        },
    )?;
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&outcome)?);
    } else {
        outcome.render();
    }
    Ok(ExitCode::SUCCESS)
}

/// `epr flow note` — the only leg that takes an AUTHORED observation rather than deriving one
/// from the tree, so all four of its flags are required-or-optional by name and none is
/// positional. Every one of them is refused when absent or blank rather than defaulted: a note
/// whose kind, target, or body was guessed is a record that reads as evidence and is not.
///
/// The two attribution flags are the exception to "nothing is inferred": `--session` falls back
/// to the environment, because the harness that runs an agent knows the session id and the agent
/// writing a mid-run note should not have to repeat it. The fallback lives HERE, in the shell,
/// and never in [`note::note`] — a projection whose record changed with an ambient variable would
/// be neither testable nor reproducible.
/// Every occurrence of a repeatable `--key <value>` option, in argument order.
///
/// [`take_opt`] returns the FIRST match only, which is right for the single-valued flags but wrong
/// for `--env`: an environment is a set, and silently keeping one pair of several would mint a
/// fold keyed by an env the caller never claimed.
fn take_opts_all(rest: &[String], key: &str) -> FlowResult<Vec<String>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < rest.len() {
        if rest[i] == key {
            let value = rest
                .get(i + 1)
                .ok_or_else(|| FlowError::InvalidArguments(format!("{key} needs a value")))?;
            out.push(value.clone());
            i += 2;
        } else {
            i += 1;
        }
    }
    Ok(out)
}

/// Resolve the recipe list for `report`, in the order they were declared.
///
/// Three arms, in precedence order, and the FIRST resolved recipe is always the primary:
///   1. `--recipe <name-or-dir>` (repeatable) — each names one measures+policies pair.
///   2. `--measures PATH` / `--policies PATH` (repeatable) — zipped by position, the shorter list
///      padded from the declared default. This is the low-ceremony arm for a one-off comparison.
///   3. Neither — the declared default alone (`.epr-meta/manifest.md`'s `policy-recipe:`, else the
///      `.claude/epr-meta` pair).
///
/// Explicit recipes REPLACE the default rather than adding to it: a caller who names the lenses is
/// stating the whole reading, and silently appending a lens they did not ask for would put outcomes
/// in their report that no argument of theirs accounts for.
fn resolve_recipes(root: &Path, rest: &[String]) -> FlowResult<Vec<report::Recipe>> {
    let named = take_opts_all(rest, "--recipe")?;
    if !named.is_empty() {
        return Ok(named
            .iter()
            .map(|value| report::Recipe::at_dir(root, Path::new(value)))
            .collect());
    }

    let measures = take_opts_all(rest, "--measures")?;
    let policies = take_opts_all(rest, "--policies")?;
    if measures.is_empty() && policies.is_empty() {
        // EVERY declared recipe, not just the primary: a second lens in `policy-recipes:` is
        // evaluated with no flag, which is the whole point of declaring it there.
        return Ok(report::declared_recipes(root));
    }

    let default = report::declared_default(root);
    let pairs = measures.len().max(policies.len());
    Ok((0..pairs)
        .map(|i| {
            let measures_path = measures
                .get(i)
                .map(|p| resolve_under(root, p))
                .unwrap_or_else(|| default.measures.clone());
            let policies_path = policies
                .get(i)
                .map(|p| resolve_under(root, p))
                .unwrap_or_else(|| default.policies.clone());
            // Named for the directory the measures file sits in — the same handle `--recipe` would
            // have used, so the two arms describe one recipe the same way.
            let name = measures_path
                .parent()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| default.name.clone());
            report::Recipe {
                name,
                measures: measures_path,
                policies: policies_path,
            }
        })
        .collect())
}

/// `epr flow report [placement|scope] …` — one verb, three readings of the repository.
///
/// The bare arm evaluates declared bounds against their folds (station one). The two positional
/// arms are the document-placement and substrate-scope readings (station two). They share a verb
/// rather than each getting one because all three answer the same question — *what does the
/// repository currently say about itself* — and a caller who learns `epr flow report` should not
/// then have to learn two more command names to finish the sentence.
///
/// Always exits SUCCESS, including with failed bounds and pending moves: a report projects state,
/// and the enforcement class that decides what a failure costs is declared on the row, never
/// inferred from this process's exit status.
/// `epr flow cites <verb> …` — the native cite writer (station 3b of the memory-kit replacement).
///
/// The verb family replaces `.claude/scripts/memory-kit/{cite-gen,cite-describe,cite-propagate,
/// cites-migrate}.py`. Exit codes are the oracle's: `seal` and `verify` exit 1 when the dissolution
/// gate finds an unresolved cite, `stamp` exits 1 when it refused a document, everything else
/// exits 0 because "did the command run" is a different question from "what did it find".
fn run_cites(args: &[String]) -> FlowResult<ExitCode> {
    let (opts, rest) = parse_global(args)?;
    cites::run(&opts.root, opts.json, &rest)
}

/// `epr flow retract <edge-record-cid> --reason <text>` — the sidecar-slot WITHDRAWAL leg.
///
/// A sibling of `hold` rather than a flag on it: `hold` declares that a live edge deviates on
/// purpose and must stay readable; `retract` says the declaration itself no longer stands, which
/// is why it is the only verb admissible against a slot whose endpoints are already gone. See
/// [`retract`] for the four refusals.
fn run_retract(args: &[String]) -> FlowResult<ExitCode> {
    let (opts, rest) = parse_global(args)?;
    retract::run(&opts.root, opts.json, &rest)
}

fn run_report(args: &[String]) -> FlowResult<ExitCode> {
    match args.first().map(String::as_str) {
        Some("placement") => return run_report_placement(&args[1..]),
        Some("scope") => return run_report_scope(&args[1..]),
        Some("parity") => return run_report_parity(&args[1..]),
        Some("reading") => return run_report_reading(&args[1..]),
        _ => {}
    }
    let (opts, rest) = parse_global(args)?;
    let mut options = report::ReportOptions::new(&opts.root);
    options.headline = rest.iter().any(|a| a == "--headline");
    options.bound = take_opt(&rest, "--bound")?;
    options.recipes = resolve_recipes(&opts.root, &rest)?;

    // `--breaches`: the primary recipe's FAILED bounds joined to their row's concern and
    // dispatch — the one reader a hook, a gate runner or a shift asks "what is breaching, and who
    // should look", instead of each re-parsing the registry and re-judging the watermark.
    if rest.iter().any(|a| a == "--breaches") {
        let breaches = report::breaches(&opts.root, &options)?;
        if opts.json {
            println!("{}", serde_json::to_string_pretty(&breaches)?);
        } else if breaches.is_empty() {
            println!("breaches: none");
        } else {
            for breach in &breaches {
                println!("breach  {}  — {}", breach.bound, breach.summary);
                if let Some(concern) = &breach.concern {
                    println!("  prices    {concern}");
                }
                for subject in &breach.subjects {
                    println!("  subject   {subject}");
                }
                if let Some(agent) = &breach.dispatch_agent {
                    println!(
                        "  DISPATCH  {agent}: {}",
                        breach
                            .dispatch_prompt
                            .as_deref()
                            .unwrap_or("(no prompt declared)")
                    );
                }
            }
        }
        return Ok(ExitCode::SUCCESS);
    }

    // The shared headline pass also writes the arrival rows each arriving session selects from
    // (`epr flow stations --arrival`): the pass runs before any session exists, so it is keyed by
    // claimant session rather than naming one. It runs before the report, so a report that cannot
    // read its registry still leaves rows; its own failure is said on stderr and never fails the
    // headline.
    if options.headline {
        arrival::pass_and_write(&opts.root);
    }
    let payload = report::report(&opts.root, &options)?;
    // The scope slot's number is a measurement like any other: fold it onto its declared bound here,
    // at the CLI edge, so the SessionStart headline run is also the producer. The pure `report()`
    // stays side-effect-free, which is what lets a test evaluate it without writing to a sidecar.
    if let Some(pending) = payload.scope_pending_moves {
        report::fold_scope(&opts.root, pending);
    }
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&payload)?);
    } else if options.headline {
        payload.render_headline();
    } else {
        payload.render();
    }
    Ok(ExitCode::SUCCESS)
}

/// `epr flow report reading [--since RFC3339] [--last N] [--crate-shadow [--run ID]] [--json]`.
///
/// A shadow reading over `gate-step-reading@1` observations. It always exits successfully: the
/// report names duplicated verification and missing key reasons, but deciding what either costs
/// belongs to a later declared policy, never to this read.
fn run_report_reading(args: &[String]) -> FlowResult<ExitCode> {
    let (opts, rest) = parse_global(args)?;
    if wants_help(&rest) {
        println!(
            "usage: epr flow report reading [--since RFC3339] [--last N] [--crate-shadow [--run ID]] [--json] [--root DIR]\n  \
             Folds gate-step-reading@1 observations. Default: the last 10 runs; --since reads all \
             rows ending at or after the instant unless --last also caps the run count. \
             --crate-shadow prints only the newest (or --run ID) per-crate advisory."
        );
        return Ok(ExitCode::SUCCESS);
    }
    let mut options = reading::ReadingOptions::default();
    let mut explicit_last = false;
    let mut crate_shadow = false;
    let mut run_id = None;
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--since" => {
                let raw = rest.get(i + 1).ok_or_else(|| {
                    FlowError::InvalidArguments("--since needs an RFC3339 instant".into())
                })?;
                options.since = Some(reading::parse_since(raw)?);
                i += 2;
            }
            "--last" => {
                let raw = rest.get(i + 1).ok_or_else(|| {
                    FlowError::InvalidArguments("--last needs a positive run count".into())
                })?;
                let last = raw
                    .parse::<usize>()
                    .ok()
                    .filter(|value| *value > 0)
                    .ok_or_else(|| {
                        FlowError::InvalidArguments(format!(
                            "--last `{raw}` is not a positive run count"
                        ))
                    })?;
                options.last_runs = Some(last);
                explicit_last = true;
                i += 2;
            }
            "--crate-shadow" => {
                crate_shadow = true;
                i += 1;
            }
            "--run" => {
                let run = rest
                    .get(i + 1)
                    .filter(|value| !value.trim().is_empty())
                    .ok_or_else(|| {
                        FlowError::InvalidArguments("--run needs a non-empty run id".into())
                    })?;
                run_id = Some(run.clone());
                i += 2;
            }
            other => {
                return Err(FlowError::InvalidArguments(format!(
                    "unknown report reading argument `{other}`{}",
                    flag_hint(other, &["--since", "--last", "--crate-shadow", "--run"])
                )))
            }
        }
    }
    if run_id.is_some() && !crate_shadow {
        return Err(FlowError::InvalidArguments(
            "--run is only valid with --crate-shadow".into(),
        ));
    }
    if crate_shadow {
        for line in reading::crate_shadow(&opts.root, run_id.as_deref())? {
            println!("{line}");
        }
        return Ok(ExitCode::SUCCESS);
    }
    if options.since.is_some() && !explicit_last {
        options.last_runs = None;
    }
    let report = reading::report(&opts.root, &options)?;
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        report.render();
    }
    Ok(ExitCode::SUCCESS)
}

/// Exit status of `epr flow reading append` when a valid batch was dropped (store lock busy).
const READING_APPEND_DROPPED: u8 = 3;

/// `epr flow reading append --from <jsonl>` — the one native reading-store writer.
fn run_reading(args: &[String]) -> FlowResult<ExitCode> {
    let Some("append") = args.first().map(String::as_str) else {
        return Err(FlowError::InvalidArguments(
            "usage: epr flow reading append --from <jsonl> [--json] [--root DIR]".into(),
        ));
    };
    let (opts, rest) = parse_global(&args[1..])?;
    if wants_help(&rest) {
        println!("usage: epr flow reading append --from <jsonl> [--json] [--root DIR]");
        return Ok(ExitCode::SUCCESS);
    }
    let from = take_opt(&rest, "--from")?.ok_or_else(|| {
        FlowError::InvalidArguments("flow reading append needs --from <jsonl>".into())
    })?;
    let mut i = 0;
    while i < rest.len() {
        if rest[i] == "--from" {
            i += 2;
        } else {
            let other = &rest[i];
            return Err(FlowError::InvalidArguments(format!(
                "unknown reading append argument `{other}`{}",
                flag_hint(other, &["--from"])
            )));
        }
    }
    let from = resolve_under(&opts.root, &from);
    let summary = reading::append(&opts.root, &from)?;
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&summary)?);
    } else {
        println!(
            "reading append: accepted={} rejected={} dropped={} trimmed={} path={}",
            summary.accepted,
            summary.rejected,
            summary.dropped,
            summary.trimmed,
            summary.path.display()
        );
    }
    if summary.dropped > 0 {
        // One line, and a distinct exit, so a caller that discards stdout still reports the drop.
        eprintln!(
            "reading append dropped {} row(s): the device-local reading lock stayed busy",
            summary.dropped
        );
        return Ok(ExitCode::from(READING_APPEND_DROPPED));
    }
    Ok(ExitCode::SUCCESS)
}

/// `epr flow fold` in a build without the steward channel (the bridges' library build).
#[cfg(not(feature = "peer"))]
fn run_fold(_args: &[String]) -> FlowResult<ExitCode> {
    Err(FlowError::Fold(
        "this epr was built without the `peer` feature".into(),
    ))
}

/// `epr flow fold --from <device> --root <cid>` — the import path for another device's flow
/// events (spec §3.3). `--root` names the channel root, so the checkout is `--repo`.
#[cfg(feature = "peer")]
fn run_fold(args: &[String]) -> FlowResult<ExitCode> {
    let mut options = crate::peer::Options {
        root: PathBuf::from("."),
        ..crate::peer::Options::default()
    };
    let (mut from, mut channel_root) = (None, None);
    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        if flag == "--json" {
            options.json = true;
            i += 1;
            continue;
        }
        let value = args
            .get(i + 1)
            .cloned()
            .ok_or_else(|| FlowError::InvalidArguments(format!("{flag} needs a value")))?;
        match flag {
            "--from" => from = Some(value),
            "--root" => channel_root = Some(value),
            "--repo" => options.root = PathBuf::from(value),
            "--handle" => options.handle = Some(value),
            "--peer" => options.peers.push(value),
            "--policy" => options.policy = Some(PathBuf::from(value)),
            other => {
                return Err(FlowError::InvalidArguments(format!(
                    "unknown fold argument `{other}`{}",
                    flag_hint(
                        other,
                        &[
                            "--from", "--root", "--repo", "--handle", "--peer", "--policy",
                            "--json"
                        ]
                    )
                )))
            }
        }
        i += 2;
    }
    let (Some(from), Some(channel_root)) = (from, channel_root) else {
        return Err(FlowError::InvalidArguments(
            "fold needs --from <device-did> and --root <channel-root-cid>".into(),
        ));
    };
    options.root = std::fs::canonicalize(&options.root).unwrap_or(options.root);
    let report = crate::peer::fold(&options, &from, &channel_root)
        .map_err(|e| FlowError::Fold(e.to_string()))?;
    let (outcome, complete) = (report.outcome, report.complete);
    if options.json {
        println!(
            "{}",
            serde_json::json!({
                "from": from,
                "root": channel_root,
                "appended": outcome.appended,
                "already": outcome.already,
                "refused": outcome.refused,
                "complete": complete,
            })
        );
    } else {
        println!(
            "fold  {from} {channel_root}: {} appended, {} already folded, {} refused{}",
            outcome.appended,
            outcome.already,
            outcome.refused,
            if complete {
                ""
            } else {
                " — more remain; fold again"
            }
        );
    }
    Ok(ExitCode::SUCCESS)
}

/// `epr flow sense [--measure <id@v>]... [--family <f>] [--due <d>] [--dry-run] [--measures PATH]`
/// and `epr flow sense rule --measure <id@v> --subject <path> --class <c> --why <text>`.
///
/// Exit 1 when any selected probe was REFUSED: a detector that could not run is an instrument
/// failure, and a zero exit would let a caller read the silence as "nothing found".
fn run_sense(args: &[String]) -> FlowResult<ExitCode> {
    let (opts, rest) = parse_global(args)?;
    if wants_help(&rest) {
        println!("{}", sense_usage());
        return Ok(ExitCode::SUCCESS);
    }
    let measures = match take_opt(&rest, "--measures")? {
        Some(path) => resolve_under(&opts.root, &path),
        None => measures::default_measures(&opts.root),
    };
    let actor = note::NoteActor {
        as_ref: take_opt(&rest, "--as")?,
        session: resolve_session(take_opt(&rest, "--session")?),
    };

    if rest.first().map(String::as_str) == Some("observation") {
        let observation = &rest[1..];
        let measure = take_opt(observation, "--measure")?.ok_or_else(|| {
            FlowError::InvalidArguments(format!(
                "sense observation needs --measure <id@version>\n{}",
                sense_usage()
            ))
        })?;
        return run_observation(&opts, observation, &measure, ObservationWriter::Sense);
    }

    if rest.first().map(String::as_str) == Some("rule") {
        let need = |key: &str| -> FlowResult<String> {
            take_opt(&rest, key)?.ok_or_else(|| {
                FlowError::InvalidArguments(format!("sense rule needs {key}\n{}", sense_usage()))
            })
        };
        let measure = need("--measure")?;
        let subject = need("--subject")?;
        let raw_class = need("--class")?;
        let class = sense::Classification::parse(&raw_class).ok_or_else(|| {
            FlowError::InvalidArguments(format!(
                "unknown class `{raw_class}` — duplication|intentional|canonical|unresolved|\
                 false-positive"
            ))
        })?;
        let why = need("--why")?;
        let outcome = sense::rule(
            &opts.root, &measures, &measure, &subject, class, &why, &actor,
        )?;
        if opts.json {
            println!("{}", serde_json::to_string_pretty(&outcome)?);
        } else {
            outcome.render();
        }
        return Ok(ExitCode::SUCCESS);
    }

    let selection = sense::Selection {
        measures: take_opts_all(&rest, "--measure")?,
        family: take_opt(&rest, "--family")?,
        due: take_opt(&rest, "--due")?,
    };
    let dry_run = rest.iter().any(|a| a == "--dry-run");
    let outcomes = sense::sense(&opts.root, &measures, &selection, dry_run, &actor)?;
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&outcomes)?);
    } else if outcomes.is_empty() {
        println!("sense: no declared probe matches the selection");
    } else {
        for outcome in &outcomes {
            outcome.render();
        }
    }
    let refused = outcomes
        .iter()
        .any(|o| o.status == sense::SenseStatus::Refused);
    Ok(if refused {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    })
}

/// `epr flow sense --help`.
pub fn sense_usage() -> String {
    "usage: epr flow sense [--measure <id@version>]... [--family <family>] [--due <cadence>] \
     [--dry-run] [--measures PATH] [--as agent:<role>@<model>] [--session <id>] [--json] \
     [--root DIR]\n  \
     Runs the `probe:` block declared on each selected measure row and folds what it reports \
     through the native observation writer. A `count` probe folds one value on subject `.`; a \
     `candidates` probe folds 1 for each newly reported subject and 0 for each that disappeared, \
     so `distinct-subjects-since-reset` reads the open set. Exit 1 when any probe was refused.\n\n\
     usage: epr flow sense rule --measure <id@version> --subject <path> \
     --class duplication|intentional|canonical|unresolved|false-positive --why <text> \
     [--as …] [--session <id>] [--json] [--root DIR]\n  \
     Records a contract inspection's answer as a `ruling` note on the candidate's own file. \
     intentional, canonical and false-positive EXCEPT the subject (closed, counted, named); \
     duplication and unresolved keep it open.\n\n\
     usage: epr flow sense observation --measure <id@version> --subject <path-or-cid> \
     --value <number> [--unit <u>] [--env k=v]... [--json] [--root DIR]\n  \
     Appends one caller-supplied structured observation through the same declared-measure writer \
     used by probes. This is the thin adapter for native emitters such as gate-runner; it creates \
     no second observation format or store.\n"
        .to_string()
}

/// `epr flow report placement [--ledger] [--focus [<subject>]] [--json] [--cluster-state PATH]`.
///
/// The native replacement for `placement-audit.py --ledger` / `--focus`. `--focus` is deliberately
/// an OPTIONAL-value flag: `--focus` alone renders the whole subject baseline and `--focus <name>`
/// renders one, which is the same pair `focus-baseline.py` offers through its bare invocation and
/// its `--subject`.
fn run_report_placement(args: &[String]) -> FlowResult<ExitCode> {
    let (opts, rest) = parse_global(args)?;
    let cluster =
        placement::cluster_state_arg(&opts.root, take_opt(&rest, "--cluster-state")?.as_deref())?;
    let coverage = rest.iter().any(|a| a == "--coverage");
    let stasis = rest.iter().any(|a| a == "--stasis");
    let fold = rest.iter().any(|a| a == "--fold");
    if coverage && stasis {
        return Err(FlowError::InvalidArguments(
            "--coverage and --stasis are two different readings; name one. --coverage is the \
             un-reviewed workload, --stasis is the composite that includes it"
                .into(),
        ));
    }
    if fold && !stasis {
        return Err(FlowError::InvalidArguments(
            "--fold belongs to --stasis: it appends this run's dimension ratios as the ratchet \
             baseline, and there are no dimensions to fold without it"
                .into(),
        ));
    }
    let mut options = placement::PlacementOptions {
        ledger: rest.iter().any(|a| a == "--ledger"),
        coverage,
        stasis,
        fold,
        focus: None,
        brief: rest.iter().any(|a| a == "--brief"),
    };
    if let Some(index) = rest.iter().position(|a| a == "--focus") {
        let subject = rest
            .get(index + 1)
            .filter(|v| !v.starts_with("--"))
            .cloned();
        options.focus = Some(subject);
    }
    placement::run(&opts.root, opts.json, &options, cluster.as_deref())?;
    Ok(ExitCode::SUCCESS)
}

/// `epr flow report parity --inventory <path> [--json]` — the retirement ledger against the tree.
///
/// The station-six fold of the memory-kit replacement. It reads the parity inventory's two
/// markdown tables and renders one three-valued outcome per row, so "is the kit retirable" is a
/// derivation over the tree rather than a claim in a summary line. See [`parity`].
fn run_report_parity(args: &[String]) -> FlowResult<ExitCode> {
    let (opts, rest) = parse_global(args)?;
    if wants_help(&rest) {
        println!("{}", parity::usage());
        return Ok(ExitCode::SUCCESS);
    }
    let inventory = take_opt(&rest, "--inventory")?.ok_or_else(|| {
        FlowError::InvalidArguments(
            "report parity needs --inventory <path> — the inventory bytes ARE the method pin, so \
             there is no default ledger to fall back on"
                .into(),
        )
    })?;
    let payload = parity::parity(&opts.root, Path::new(&inventory))?;
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&payload)?);
    } else {
        payload.render();
    }
    // Always SUCCESS, exactly like the bounds report it is a sibling of: this is a projection of
    // what the tree says, and the decision a failed row costs belongs to station six's integration
    // seat, not to this process's exit status.
    Ok(ExitCode::SUCCESS)
}

/// `epr flow report scope [--json] [--cluster-state PATH]` — the plate against the substrate.
///
/// Prints the SessionStart headline line by default. `--json` carries the whole derivation,
/// including the `pendingMoves` count the observation bridge folds as `scope-pending-moves@1`, so
/// the bridge can stop parsing prose out of a printed line.
fn run_report_scope(args: &[String]) -> FlowResult<ExitCode> {
    let (opts, rest) = parse_global(args)?;
    let cluster =
        placement::cluster_state_arg(&opts.root, take_opt(&rest, "--cluster-state")?.as_deref())?;
    // `--docs` is the OTHER env-scope reading: which documents declare a `requires_env` and
    // whether their capabilities are up (the kit spelled this `placement-audit.py --focus`, one of
    // two unrelated `--focus` flags). It lives on `report scope` because it is an environment
    // question about documents, not a placement question about files.
    if rest.iter().any(|a| a == "--docs") {
        let docs = scope::doc_scope(&opts.root, cluster.as_deref())?;
        if opts.json {
            println!("{}", serde_json::to_string_pretty(&docs)?);
        } else {
            docs.render();
        }
        return Ok(ExitCode::SUCCESS);
    }
    let report = scope::scope_report(&opts.root, cluster.as_deref())?;
    // The reading is also a MEASUREMENT: fold the pending-move count onto its declared bound, so the
    // number lives in the ledger rather than only in a printed line somebody else has to re-parse.
    // `--cluster-state` runs are deliberately NOT folded — a fold taken against an overridden
    // manifest is evidence of a different question than the one the bound asks.
    if cluster.is_none() {
        scope::fold_pending_moves(&opts.root, report.pending_moves);
    }
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!("{}", report.headline());
    }
    Ok(ExitCode::SUCCESS)
}

/// `epr flow note --help` — the note leg's own usage, on STDOUT.
///
/// A dedicated help arm rather than the argument error this leg used to answer `--help` with.
/// Two readers depend on it. A person typing `--help` is asking a question, and answering a
/// question with "note needs --on" is answering a different one. And `.claude/hooks/_observation.py`
/// probes THIS output to decide whether the running binary can append a structured observation at
/// all — a probe that misses falls back silently, so every hook in the drift-signal family would
/// conclude the verb is absent and write nothing. The flag list here is a capability contract, not
/// documentation.
pub fn note_usage() -> String {
    "usage: epr flow note --on <target> --kind <kind> \
     [--measure <id@version> --subject <path> --value <n> [--unit <u>] [--env k=v]...]\n\n  \
     <kind> is failed-approach|correction|observation|ruling|verdict.\n\n  \
     PROSE arm (--on names the target):\n    \
     --on <commitment-cid|gap-id|<habit>/<station>|path>\n                                        what the note is about\n    \
     --reason <text>                     the authored body (required)\n    \
     --bind-actor <actor-claim-cid>       attribution-only ruling on an exact commitment CID;\n                                        requires explicit --session and original provider identity\n    \
     --wording <digest>                   ruling on an exact station commitment that clears its stale\n                                        reading: the work was checked against these words; requires\n                                        a registered --session\n    \
     --switched-to <text>                the consequence, on --kind failed-approach\n    \
     --closes <correction-cid>           the correction this note discharges; refused on\n                                        \
     --kind failed-approach\n    \
     --verdict approved|changes-requested  required by --kind verdict, refused on every other kind\n\n  \
     MAPPING arm (--kind ruling --station; main checkout only):\n    \
     --station <habit>/<name>            the declared station an old positional intent continues\n    \
     --covenant <clause-cid>             the declaresPurpose clause whose write-set covers the plan\n                                        \
     and lists .eprfs/status/flows.jsonl; requires --session, refuses --as\n\n  \
     STRUCTURED-OBSERVATION arm (--measure; --kind must be observation):\n    \
     --measure <id@version>  a measure declared in .claude/epr-meta/measures.yaml; an undeclared\n                            \
     id or a bare id with no version pin is REFUSED naming that registry\n    \
     --subject <path-or-cid> what was measured; `.` names the repository itself, for a\n                            \
     repository-wide bound (cleanup pressure, report-tier size, pending moves)\n    \
     --value <number>        the observed magnitude\n    \
     --unit <u>              defaults to the measure row's declared unit\n    \
     --env k=v               repeatable; part of the fold's memoization key\n    \
     --reason <text>         optional here — derived from the measurement when omitted\n    \
     --measures <path>       override the registry location\n\n    \
     --subject IS the target on this arm, so --on is refused alongside --measure. Two identical\n    \
     observations mint one CID and one row.\n\n  \
     Shared:\n    \
     --dated-by <commit-oid> date occurredAt by that commit's author date; the commit must\n                            \
     resolve in --root, and author attribution remains HEAD's\n    \
     [--as agent:<role>@<model>] [--session <id>] [--json] [--root DIR]\n"
        .to_string()
}

/// `epr flow note --on <old-intent> --kind ruling --station <habit>/<name> --covenant <clause>
/// --session <id> --reason …`: one station mapping (station-identity design §7.2).
#[allow(
    clippy::too_many_arguments,
    reason = "The mapping arm receives the note arguments run_note already parsed plus its own two flags"
)]
fn run_mapping(
    opts: &GlobalOpts,
    rest: &[String],
    on: &str,
    kind: &str,
    reason: &str,
    station: Option<String>,
    covenant: Option<String>,
    session: Option<String>,
) -> FlowResult<ExitCode> {
    if kind != "ruling" {
        return Err(FlowError::InvalidArguments(format!(
            "--station and --covenant make a mapping, which is a ruling; --kind {kind} cannot carry one"
        )));
    }
    for flag in [
        "--switched-to",
        "--closes",
        "--verdict",
        "--dated-by",
        "--bind-actor",
        "--appoint",
        "--purpose",
        "--appointment",
        "--fulfillment",
        "--review",
        "--report",
        "--supersedes",
    ] {
        if take_opt(rest, flag)?.is_some() {
            return Err(FlowError::InvalidArguments(format!(
                "{flag} cannot be combined with a mapping (--station)"
            )));
        }
    }
    let (Some(station), Some(covenant)) = (station, covenant) else {
        return Err(FlowError::InvalidArguments(
            "a mapping needs both --station <habit>/<name> and --covenant <clause-cid>".into(),
        ));
    };
    let rows = [mapping::MapRow {
        on: on.to_string(),
        station,
        reason: reason.to_string(),
    }];
    let named = take_opt(rest, "--as")?;
    let outcomes = mapping::map(
        &opts.root,
        &rows,
        &covenant,
        session.as_deref(),
        named.as_deref(),
    )?;
    render_mappings(opts, &outcomes)
}

/// `epr flow reconcile --map <file> --covenant <clause> --session <id>`: one mapping per row of a
/// tab-separated file, all admitted before any is appended (station-identity design §7.2).
fn run_reconcile(args: &[String]) -> FlowResult<ExitCode> {
    let (opts, rest) = parse_global(args)?;
    if wants_help(&rest) {
        println!("{}", reconcile_usage());
        return Ok(ExitCode::SUCCESS);
    }
    let file =
        take_opt(&rest, "--map")?.ok_or_else(|| FlowError::InvalidArguments(reconcile_usage()))?;
    let covenant = take_opt(&rest, "--covenant")?
        .ok_or_else(|| FlowError::InvalidArguments(reconcile_usage()))?;
    let session = take_opt(&rest, "--session")?;
    let named = take_opt(&rest, "--as")?;
    let path = if Path::new(&file).exists() {
        PathBuf::from(&file)
    } else {
        resolve_under(&opts.root, &file)
    };
    let text = std::fs::read_to_string(&path).map_err(|source| FlowError::Read {
        path: path.clone(),
        source,
    })?;
    let name = path
        .file_name()
        .map_or_else(|| file.clone(), |n| n.to_string_lossy().to_string());
    let rows = mapping::parse_map(&text, &name)?;
    let outcomes = mapping::map(
        &opts.root,
        &rows,
        &covenant,
        session.as_deref(),
        named.as_deref(),
    )?;
    render_mappings(&opts, &outcomes)
}

fn render_mappings(opts: &GlobalOpts, outcomes: &[mapping::MapOutcome]) -> FlowResult<ExitCode> {
    if opts.json {
        println!("{}", serde_json::to_string_pretty(outcomes)?);
    } else {
        for outcome in outcomes {
            outcome.render();
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn reconcile_usage() -> String {
    "usage: epr flow reconcile --map <file> --covenant <clause-cid> --session <id> [--json] [--root DIR]\n\n  \
     One station mapping per row of a tab-separated file: the old positional intent (CID or \
     <slug>#n) and the station <habit>/<name> that continues it, with an optional reason. A header \
     naming `old_intent_cid` and `proposed_station` selects those columns. Every row is admitted \
     before any is appended; one refused row refuses the file. Main checkout only.\n"
        .to_string()
}

/// Whether the caller asked for usage rather than an action.
fn wants_help(args: &[String]) -> bool {
    args.iter().any(|a| a == "--help" || a == "-h")
}

/// `epr flow station check <base>..<tip>`: the ten refusals of §5 of the stations design, over
/// the first-parent revisions of the range. Exit 0 when nothing is refused, 3 when something is.
/// `epr flow station add`, `adopt [--seal]`, `rename`, `split`, `merge` and `retire` edit stations
/// files (§7, §8).
fn run_station(args: &[String]) -> FlowResult<ExitCode> {
    const USAGE: &str =
        "usage: epr flow station check <base>..<tip> [--json] [--root DIR]\n       \
         epr flow station add <habit>/<name> --title <text> [--requires <cap>]... \
         [--checks <id,…>] [--after <name,…>] [--verify <text>] [--json] [--root DIR]\n       \
         epr flow station satisfy <habit>/<name> backlog:<slug>[/row-<N>]... [--json] [--root DIR]\n       \
         epr flow station adopt <plan> [--json]\n       \
         epr flow station adopt <plan> --seal --session <id> [--json] [--root <ledger checkout>]\n       \
         epr flow station rename <habit>/<name> <new-name | other-habit/new-name> [--json] [--root DIR]\n       \
         epr flow station split <habit>/<name> <new-name> <new-name>... --title <text>... \
         [--requires <cap>]... [--checks <id,…>]... [--after <name,…>]... [--verify <text>]... \
         [--json] [--root DIR]\n       \
         epr flow station merge <habit>/<name> <habit>/<name>... --into <new-name | habit/new-name> \
         --title <text> [--requires <cap>]... [--checks <id,…>] [--after <name,…>] \
         [--verify <text>] [--json] [--root DIR]\n       \
         epr flow station retire <habit>/<name> --reason <text> [--into <name | habit/name>] \
         [--json] [--root DIR]\n\n\
         rename, split, merge and retire run only when every stations file equals HEAD. A rename \
         to another habit, or a merge across habits, writes the file that gains the station \
         first: if the run is killed between the two files, the station stands in both; restore \
         both files from HEAD and run the verb again.";
    let (opts, rest) = parse_global(args)?;
    if wants_help(&rest) {
        println!("{USAGE}");
        return Ok(ExitCode::SUCCESS);
    }
    match rest.first().map(String::as_str) {
        Some("cross") => return run_station_cross(&opts, &rest[1..]),
        Some("add") => return run_station_add(&opts, &rest[1..], USAGE),
        Some("satisfy") => {
            let [_, address, targets @ ..] = rest.as_slice() else {
                return Err(FlowError::InvalidArguments(USAGE.into()));
            };
            let result = station_verbs::satisfy(&opts.root, address, targets)?;
            if opts.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "{} satisfies {} ({}, version {}, {})",
                    result.address,
                    result.satisfies.join(", "),
                    result.file,
                    result.version,
                    if result.written {
                        "written"
                    } else {
                        "unchanged"
                    }
                );
            }
            return Ok(ExitCode::SUCCESS);
        }
        Some("adopt") => return run_station_adopt(&opts, &rest[1..], USAGE),
        Some(verb @ ("rename" | "split" | "merge" | "retire")) => {
            return run_station_lineage(&opts, verb, &rest[1..], USAGE)
        }
        _ => {}
    }
    let [verb, range] = rest.as_slice() else {
        return Err(FlowError::InvalidArguments(USAGE.into()));
    };
    if verb != "check" || range.starts_with("--") {
        return Err(FlowError::InvalidArguments(USAGE.into()));
    }
    let report = station_check::check(&opts.root, range)?;
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        print!("{}", report.render());
    }
    Ok(if report.refused() {
        ExitCode::from(station_check::EXIT_REFUSED)
    } else {
        ExitCode::SUCCESS
    })
}

/// The DID that signs a crossing pass, empty for a check; refused where `root` has no authority.
#[cfg(feature = "peer")]
fn crossing_device(root: &Path, mode: station_crossing::Mode) -> FlowResult<String> {
    station_crossing::served_store_authority(root)?;
    if mode == station_crossing::Mode::Check {
        return Ok(String::new());
    }
    Ok(crate::device_key::DeviceKey::open()
        .map_err(|e| FlowError::Unavailable(format!("this device's key: {e}")))?
        .did_key())
}

/// Without the peer stack no station record crosses, so every mode is refused.
#[cfg(not(feature = "peer"))]
fn crossing_device(_root: &Path, _mode: station_crossing::Mode) -> FlowResult<String> {
    Err(FlowError::Unavailable(
        "station records cross only in a build with the peer stack".into(),
    ))
}

/// `epr flow station cross --repair|--backfill|--check [--root DIR] [--json]`: the one repair
/// pass over the served store (station-records-cross design §5, §7).
fn run_station_cross(opts: &GlobalOpts, rest: &[String]) -> FlowResult<ExitCode> {
    const USAGE: &str =
        "usage: epr flow station cross --repair|--backfill|--check [--json] [--root DIR]";
    let mode = match rest {
        [flag] if flag == "--check" => station_crossing::Mode::Check,
        [flag] if flag == "--repair" => station_crossing::Mode::Write,
        // The backfill runs once, in the incarnation pass; after it a second root would read
        // contested on every sibling (§5). The pass refuses it under the store's lock.
        [flag] if flag == "--backfill" => station_crossing::Mode::Backfill,
        _ => return Err(FlowError::InvalidArguments(USAGE.into())),
    };
    // Every mode, a check too, is asked for authority before the store is opened: `--root` never
    // carries it to another checkout (review of 592cddbc25, finding 3). A check needs no key.
    let device = crossing_device(&opts.root, mode)?;
    let repair = station_crossing::repair_at(&opts.root, &device, mode)?;
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&repair)?);
    } else {
        println!(
            "station crossings: incarnation {}{}; {} crossed, {} missing, {} appended, {} \
             backfilled, {} divergent",
            repair
                .incarnation
                .as_deref()
                .unwrap_or(if repair.unassessed {
                    "none yet (backfill unassessed)"
                } else {
                    "none yet"
                }),
            if repair.incarnated {
                " (written now)"
            } else {
                ""
            },
            repair.crossed,
            repair.missing,
            repair.appended,
            repair.backfill,
            repair.divergent
        );
    }
    Ok(ExitCode::SUCCESS)
}

fn comma_list(value: Option<String>) -> Vec<String> {
    value
        .map(|v| {
            v.split(',')
                .map(|e| e.trim().to_string())
                .filter(|e| !e.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn run_station_add(opts: &GlobalOpts, rest: &[String], usage: &str) -> FlowResult<ExitCode> {
    let Some(address) = rest.first().filter(|a| !a.starts_with("--")) else {
        return Err(FlowError::InvalidArguments(usage.into()));
    };
    let rest = &rest[1..];
    let station = station_verbs::NewStation {
        line: None,
        continuation: Vec::new(),
        name: String::new(),
        title: take_opt(rest, "--title")?.unwrap_or_default(),
        requires: take_opts_all(rest, "--requires")?,
        after: comma_list(take_opt(rest, "--after")?),
        was: Vec::new(),
        checks: comma_list(take_opt(rest, "--checks")?),
        verify: take_opt(rest, "--verify")?
            .map(|v| vec![format!("Verify: {v}")])
            .unwrap_or_default(),
    };
    let outcome = station_verbs::add(&opts.root, address, station)?;
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&outcome)?);
    } else {
        println!(
            "declared {} in {} ({}, version {}); commit the file before claiming it",
            outcome.address,
            outcome.file,
            if outcome.created {
                "created"
            } else {
                "extended"
            },
            outcome.version
        );
    }
    Ok(ExitCode::SUCCESS)
}

/// The arguments of `rest` that are neither an option nor an option's value.
fn station_positionals(rest: &[String]) -> Vec<String> {
    const VALUED: [&str; 7] = [
        "--title",
        "--requires",
        "--checks",
        "--after",
        "--verify",
        "--into",
        "--reason",
    ];
    let mut out = Vec::new();
    let mut i = 0;
    while i < rest.len() {
        if VALUED.contains(&rest[i].as_str()) {
            i += 2;
            continue;
        }
        out.push(rest[i].clone());
        i += 1;
    }
    out
}

/// `epr flow station rename | split | merge | retire` (§7, §15 landing 5): edit stations files
/// and print the lineage declared.
fn run_station_lineage(
    opts: &GlobalOpts,
    verb: &str,
    rest: &[String],
    usage: &str,
) -> FlowResult<ExitCode> {
    let args = station_positionals(rest);
    if let Some(unknown) = args.iter().find(|a| a.starts_with("--")) {
        return Err(FlowError::InvalidArguments(format!(
            "unknown option {unknown}\n{usage}"
        )));
    }
    let options = station_lineage::NewOptions {
        titles: take_opts_all(rest, "--title")?,
        requires: take_opts_all(rest, "--requires")?,
        after: take_opts_all(rest, "--after")?
            .into_iter()
            .map(|v| comma_list(Some(v)))
            .collect(),
        checks: take_opts_all(rest, "--checks")?
            .into_iter()
            .map(|v| comma_list(Some(v)))
            .collect(),
        verify: take_opts_all(rest, "--verify")?,
    };
    let usage_error = || FlowError::InvalidArguments(usage.into());
    let outcome = match verb {
        "rename" => {
            let [source, target] = args.as_slice() else {
                return Err(usage_error());
            };
            station_lineage::rename(&opts.root, source, target)?
        }
        "split" => {
            let Some((source, names)) = args.split_first() else {
                return Err(usage_error());
            };
            station_lineage::split(&opts.root, source, names, &options)?
        }
        "merge" => {
            let into = take_opt(rest, "--into")?.ok_or_else(usage_error)?;
            station_lineage::merge(&opts.root, &args, &into, &options)?
        }
        _ => {
            let [source] = args.as_slice() else {
                return Err(usage_error());
            };
            let reason = take_opt(rest, "--reason")?.ok_or_else(|| {
                FlowError::InvalidArguments(
                    "retiring a station needs a --reason: what became of its work".into(),
                )
            })?;
            let into = take_opt(rest, "--into")?;
            station_lineage::retire(&opts.root, source, &reason, into.as_deref())?
        }
    };
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&outcome)?);
    } else {
        print!("{}", outcome.render());
    }
    Ok(ExitCode::SUCCESS)
}

fn run_station_adopt(opts: &GlobalOpts, rest: &[String], usage: &str) -> FlowResult<ExitCode> {
    let Some(plan) = rest.first().filter(|a| !a.starts_with("--")) else {
        return Err(FlowError::InvalidArguments(usage.into()));
    };
    let rest = &rest[1..];
    let seal = rest.iter().any(|a| a == "--seal");
    let checkout = station_verbs::checkout_here(&opts.root);
    if seal {
        let session = take_opt(rest, "--session")?.ok_or_else(|| {
            FlowError::InvalidArguments(
                "adopt --seal records rulings, which need a registered --session".into(),
            )
        })?;
        let outcome = station_verbs::seal(&checkout, &opts.root, plan, &session)?;
        if opts.json {
            println!("{}", serde_json::to_string_pretty(&outcome)?);
        } else {
            print!("{}", outcome.render());
        }
        return Ok(ExitCode::SUCCESS);
    }
    let outcome = station_verbs::adopt(&checkout, plan)?;
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&outcome)?);
    } else {
        print!("{}", outcome.render());
    }
    Ok(if outcome.refused() {
        ExitCode::from(station_check::EXIT_REFUSED)
    } else {
        ExitCode::SUCCESS
    })
}

/// `epr flow habit spend --habit <id> --hours <h> --meter <pipeline|gate|session|other>
/// --evidence <ref> [--as …] [--session …]` — record hours spent on a habit.
///
/// The one authored write the habit plane has: progress is read from the atoms' history and
/// needs no verb, but time spent leaves no trace in a tree unless someone records it. It names no
/// promise, so it can never discharge one (`habits::spend`).
fn run_habit(args: &[String]) -> FlowResult<ExitCode> {
    const USAGE: &str = "usage: epr flow habit spend --habit <id> --hours <h> \
        --meter <pipeline|gate|session|other> --evidence <ref> [--as agent:<role>@<model>] \
        [--session <id>] [--json] [--root DIR]";
    let (opts, rest) = parse_global(args)?;
    if wants_help(&rest) {
        println!("{USAGE}");
        return Ok(ExitCode::SUCCESS);
    }
    let Some(("spend", tail)) = rest.split_first().map(|(verb, tail)| (verb.as_str(), tail)) else {
        return Err(FlowError::InvalidArguments(USAGE.into()));
    };
    let tail = tail.to_vec();
    let mut i = 0;
    while i < tail.len() {
        match tail[i].as_str() {
            "--habit" | "--hours" | "--meter" | "--evidence" | "--as" | "--session" => i += 2,
            other => {
                return Err(FlowError::InvalidArguments(format!(
                    "unknown habit spend argument `{other}`{}\n{USAGE}",
                    flag_hint(
                        other,
                        &[
                            "--habit",
                            "--hours",
                            "--meter",
                            "--evidence",
                            "--as",
                            "--session"
                        ]
                    )
                )))
            }
        }
    }
    let required = |flag: &str| -> FlowResult<String> {
        take_opt(&tail, flag)?.ok_or_else(|| {
            FlowError::InvalidArguments(format!("habit spend needs {flag}\n{USAGE}"))
        })
    };
    let habit = required("--habit")?;
    let hours_raw = required("--hours")?;
    let hours: f64 = hours_raw.trim().parse().map_err(|_| {
        FlowError::InvalidArguments(format!("--hours `{hours_raw}` is not a number"))
    })?;
    let meter = required("--meter")?;
    let evidence = required("--evidence")?;
    let actor = note::NoteActor {
        as_ref: take_opt(&tail, "--as")?,
        session: resolve_session(take_opt(&tail, "--session")?),
    };
    let outcome = habits::spend(&opts.root, &habit, hours, &meter, &evidence, &actor)?;
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&outcome)?);
    } else {
        println!(
            "epr flow habit spend — {} h on {} ({}, {}) at {} {}",
            outcome.hours,
            outcome.habit,
            outcome.meter,
            serde_json::to_value(outcome.claim)?.as_str().unwrap_or("?"),
            outcome.occurred_at,
            if outcome.appended {
                "recorded"
            } else {
                "already recorded"
            }
        );
    }
    Ok(ExitCode::SUCCESS)
}

fn run_note(args: &[String]) -> FlowResult<ExitCode> {
    let (opts, rest) = parse_global(args)?;
    if wants_help(&rest) {
        println!("{}", note_usage());
        return Ok(ExitCode::SUCCESS);
    }
    let bind_actor = take_opt(&rest, "--bind-actor")?;
    let explicit_session = take_opt(&rest, "--session")?;
    if bind_actor.is_some() && explicit_session.is_none() {
        return Err(FlowError::InvalidArguments(
            "actor binding requires an explicit registered --session".into(),
        ));
    }
    // A sandboxed step in a linked worktree cannot write the device store: asked first, before
    // any lock, so the refusal (or the relay) is the store's, not a lock file's.
    let refused = plane::store_refusal(&opts.root);
    if let Some(measure) = take_opt(&rest, "--measure")? {
        if bind_actor.is_some() {
            return Err(FlowError::InvalidArguments(
                "actor binding cannot be combined with a measurement".into(),
            ));
        }
        if let Some(refusal) = &refused {
            return Err(FlowError::Io(plane::refusal_because(
                refusal,
                "the relay carries a prose note (--on, --kind, --reason), never a measurement",
            )));
        }
        return run_observation(&opts, &rest, &measure, ObservationWriter::Note);
    }
    let on = take_opt(&rest, "--on")?.ok_or_else(|| {
        FlowError::InvalidArguments(
            "note needs --on <commitment-cid|gap-id|<habit>/<station>|path>".into(),
        )
    })?;
    let kind = take_opt(&rest, "--kind")?.ok_or_else(|| {
        FlowError::InvalidArguments(
            "note needs --kind failed-approach|correction|observation|ruling|verdict".into(),
        )
    })?;
    let reason = take_opt(&rest, "--reason")?
        .ok_or_else(|| FlowError::InvalidArguments("note needs --reason <text>".into()))?;
    let station = take_opt(&rest, "--station")?;
    let covenant = take_opt(&rest, "--covenant")?;
    if station.is_some() || covenant.is_some() {
        if let Some(refusal) = &refused {
            return Err(FlowError::Io(plane::refusal_because(
                refusal,
                "the relay carries a prose note (--on, --kind, --reason), never a mapping",
            )));
        }
        return run_mapping(
            &opts,
            &rest,
            &on,
            &kind,
            &reason,
            station,
            covenant,
            explicit_session,
        );
    }
    let switched_to = take_opt(&rest, "--switched-to")?;
    // `--closes <correction-cid>` makes closure an explicit act: `epr flow concerns --corrections`
    // reads it by identity rather than inferring resolution from a later date.
    let closes = take_opt(&rest, "--closes")?;
    let verdict = take_opt(&rest, "--verdict")?;
    let dated_by = take_opt(&rest, "--dated-by")?;
    let actor = note::NoteActor {
        as_ref: take_opt(&rest, "--as")?,
        session: resolve_session(explicit_session),
    };
    let acceptance = acceptance::AcceptanceOptions {
        bind_actor,
        appoint: take_opt(&rest, "--appoint")?,
        purpose: take_opt(&rest, "--purpose")?,
        appointment: take_opt(&rest, "--appointment")?,
        fulfillment: take_opt(&rest, "--fulfillment")?,
        review: take_opt(&rest, "--review")?,
        report: take_opt(&rest, "--report")?,
        supersedes: take_opt(&rest, "--supersedes")?,
        wording: take_opt(&rest, "--wording")?,
    };
    // Acceptance and appointment are the main ledger's (§7.1). The core refuses them in a linked
    // worktree; here, where the arguments are known, the refusal prints the exact command.
    if acceptance.appoint.is_some() || acceptance.purpose.as_deref() == Some("acceptance") {
        if let Some(main) =
            acceptance::linked_worktree_main(&opts.root).map_err(FlowError::InvalidArguments)?
        {
            let mut form = vec![
                "epr".to_string(),
                "flow".into(),
                "note".into(),
                "--root".into(),
                shell_quote(&main.display().to_string()),
            ];
            let mut i = 0;
            while i < args.len() {
                if args[i] == "--root" {
                    i += 2;
                    continue;
                }
                form.push(shell_quote(&args[i]));
                i += 1;
            }
            return Err(FlowError::InvalidArguments(format!(
                "{} is judged against the main checkout's tree, never a branch's bytes, and `{}` \
                 is a linked worktree; run it from the main checkout:\n  {}",
                if acceptance.appoint.is_some() {
                    "an appointment"
                } else {
                    "an acceptance"
                },
                opts.root.display(),
                form.join(" ")
            )));
        }
    }
    if let Some(refusal) = &refused {
        return relay_note(&opts, args, refusal, actor.session.as_deref(), || {
            note::check_note_dated(
                &opts.root,
                &on,
                &kind,
                &reason,
                switched_to.as_deref(),
                closes.as_deref(),
                verdict.as_deref(),
                &actor,
                &acceptance,
                dated_by.as_deref(),
            )
        });
    }
    let outcome = note::note_with_options_closing_dated(
        &opts.root,
        &on,
        &kind,
        &reason,
        switched_to.as_deref(),
        closes.as_deref(),
        verdict.as_deref(),
        &actor,
        &acceptance,
        dated_by.as_deref(),
    )?;
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&outcome)?);
    } else {
        outcome.render();
    }
    Ok(ExitCode::SUCCESS)
}

/// A prose note the device store refused from a linked worktree (contract `flow-note-relay@1`,
/// [`note_relay`]): with a relay declared inside the worktree, run every check the note makes
/// without the write, leave a request for the shift launcher and exit 0; with none, refuse.
fn relay_note(
    opts: &GlobalOpts,
    args: &[String],
    refusal: &std::io::Error,
    session: Option<&str>,
    check: impl FnOnce() -> FlowResult<note::NoteOutcome>,
) -> FlowResult<ExitCode> {
    let refuse = |why: &str| FlowError::Io(plane::refusal_because(refusal, why));
    let relay = match note_relay::declared(&opts.root) {
        Ok(Some(relay)) => relay,
        Ok(None) => return Err(refuse("no relay is declared")),
        Err(why) => return Err(refuse(&format!("the relay was not used: {why}"))),
    };
    // The launcher relays a finding or a correction and nothing else; say so now, at ask time,
    // rather than let the drain refuse the step's operation.
    if let Err(why) = note_relay::relayable(args) {
        return Err(refuse(&format!(
            "the relay does not carry this note: {why}"
        )));
    }
    let Some(session) = session else {
        return Err(refuse(
            "a relayed note carries its session for attribution, and no session resolved",
        ));
    };
    check()?;
    let request = note_relay::Request::new(args, session, &opts.root);
    let path = note_relay::write_request(&relay, &request)?;
    if opts.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "deferred": true,
                "contract": plane::RELAY_CONTRACT,
                "request": path.display().to_string(),
                "recordCid": serde_json::Value::Null,
            }))?
        );
    } else {
        println!("{}", note_relay::deferred_line(&path));
    }
    Ok(ExitCode::SUCCESS)
}

/// `epr flow enrich` — record a re-execution against an immutable gate verdict.
fn run_enrich(args: &[String]) -> FlowResult<ExitCode> {
    const USAGE: &str = "usage: epr flow enrich (--verdict <cid> | --project <p> --closure <key> \
        [--from-device <did>]) [--resolve-only | --kind re-executed \
        --outcome green|red|not-comparable --method <text> [--reason <text>] \
        [--run <cid>] [--seconds <n>]] \
        [--json] [--root DIR]\n       epr flow enrich --verify [--json] [--root DIR] \
        (read every enrichment here and check its signature; exit 1 when one is invalid or orphaned)";
    let (opts, rest) = parse_global(args)?;
    if wants_help(&rest) {
        println!("{USAGE}");
        return Ok(ExitCode::SUCCESS);
    }
    if rest.iter().any(|arg| arg == "--verify") {
        if rest.len() > 1 {
            return Err(FlowError::InvalidArguments(format!(
                "--verify takes no other argument\n{USAGE}"
            )));
        }
        let reading = enrich::read_enrichments(&opts.root)?;
        if opts.json {
            println!("{}", serde_json::to_string_pretty(&reading)?);
        } else {
            reading.render();
        }
        return Ok(if reading.is_clean() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        });
    }
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--verdict" | "--project" | "--closure" | "--from-device" | "--kind" | "--outcome"
            | "--method" | "--reason" | "--run" | "--seconds" => {
                if rest.get(i + 1).is_none() {
                    return Err(FlowError::InvalidArguments(format!(
                        "{} needs a value\n{USAGE}",
                        rest[i]
                    )));
                }
                i += 2;
            }
            "--resolve-only" => i += 1,
            other => {
                return Err(FlowError::InvalidArguments(format!(
                    "unknown enrich argument `{other}`{}\n{USAGE}",
                    flag_hint(
                        other,
                        &[
                            "--verdict",
                            "--project",
                            "--closure",
                            "--from-device",
                            "--kind",
                            "--outcome",
                            "--method",
                            "--reason",
                            "--run",
                            "--seconds",
                            "--resolve-only",
                            "--verify"
                        ]
                    )
                )))
            }
        }
    }
    let required = |flag: &str| -> FlowResult<String> {
        take_opt(&rest, flag)?.ok_or_else(|| {
            FlowError::InvalidArguments(format!("enrich needs {flag} <value>\n{USAGE}"))
        })
    };
    let verdict = take_opt(&rest, "--verdict")?;
    let project = take_opt(&rest, "--project")?;
    let closure = take_opt(&rest, "--closure")?;
    let from_device = take_opt(&rest, "--from-device")?;
    let resolve_only = rest.iter().any(|arg| arg == "--resolve-only");
    if resolve_only {
        for flag in [
            "--kind",
            "--outcome",
            "--method",
            "--reason",
            "--run",
            "--seconds",
        ] {
            if take_opt(&rest, flag)?.is_some() {
                return Err(FlowError::InvalidArguments(format!(
                    "--resolve-only cannot be combined with {flag}\n{USAGE}"
                )));
            }
        }
        let receipt = enrich::resolve_target(
            &opts.root,
            &enrich::EnrichmentTargetRequest {
                verdict: verdict.as_deref(),
                project: project.as_deref(),
                closure: closure.as_deref(),
                from_device: from_device.as_deref(),
            },
        )?;
        if opts.json {
            println!("{}", serde_json::to_string_pretty(&receipt)?);
        } else {
            receipt.render();
        }
        return Ok(ExitCode::SUCCESS);
    }
    let kind = required("--kind")?;
    let outcome = required("--outcome")?;
    let method = required("--method")?;
    let reason = take_opt(&rest, "--reason")?;
    let run = take_opt(&rest, "--run")?;
    let seconds = take_opt(&rest, "--seconds")?
        .map(|raw| {
            raw.parse::<f64>().map_err(|_| {
                FlowError::InvalidArguments(format!("--seconds `{raw}` is not a number"))
            })
        })
        .transpose()?;
    let receipt = enrich::enrich(
        &opts.root,
        &enrich::EnrichmentRequest {
            verdict: verdict.as_deref(),
            project: project.as_deref(),
            closure: closure.as_deref(),
            from_device: from_device.as_deref(),
            kind: &kind,
            outcome: &outcome,
            method: &method,
            reason: reason.as_deref(),
            run: run.as_deref(),
            seconds,
        },
    )?;
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&receipt)?);
    } else {
        receipt.render();
    }
    Ok(ExitCode::SUCCESS)
}

/// The structured-observation arm of `note`: `--measure <id@version> --subject <path-or-cid>
/// --value <n> [--unit <u>] [--env k=v]…`.
///
/// `--subject` IS the target here, so `--on` is REFUSED alongside `--measure` rather than
/// silently preferred: a measurement of one thing recorded against another is a fold that lies
/// about its own key, and the key is the only thing the report indexes by.
#[derive(Clone, Copy)]
enum ObservationWriter {
    Note,
    Sense,
}

fn run_observation(
    opts: &GlobalOpts,
    rest: &[String],
    measure: &str,
    writer: ObservationWriter,
) -> FlowResult<ExitCode> {
    if take_opt(rest, "--on")?.is_some() {
        return Err(FlowError::InvalidArguments(
            "--measure takes --subject, not --on — a structured observation's subject IS its target"
                .into(),
        ));
    }
    let subject = take_opt(rest, "--subject")?.ok_or_else(|| {
        FlowError::InvalidArguments(
            "note --measure needs --subject <path-or-cid> — a measurement is OF something".into(),
        )
    })?;
    let raw_value = take_opt(rest, "--value")?.ok_or_else(|| {
        FlowError::InvalidArguments("note --measure needs --value <number>".into())
    })?;
    let value: f64 = raw_value.trim().parse().map_err(|_| {
        FlowError::InvalidArguments(format!(
            "--value `{raw_value}` is not a number — a fold's magnitude is arithmetic, not prose"
        ))
    })?;
    let kind = take_opt(rest, "--kind")?.unwrap_or_else(|| "observation".to_string());
    let unit = take_opt(rest, "--unit")?;

    let mut env = std::collections::BTreeMap::new();
    for pair in take_opts_all(rest, "--env")? {
        let Some((key, value)) = pair.split_once('=') else {
            return Err(FlowError::InvalidArguments(format!(
                "--env `{pair}` is not a k=v pair"
            )));
        };
        let (key, value) = (key.trim(), value.trim());
        if key.is_empty() {
            return Err(FlowError::InvalidArguments(format!(
                "--env `{pair}` has an empty key"
            )));
        }
        env.insert(key.to_string(), value.to_string());
    }

    let measures = match take_opt(rest, "--measures")? {
        Some(path) => resolve_under(&opts.root, &path),
        None => measures::default_measures(&opts.root),
    };
    let actor = note::NoteActor {
        as_ref: take_opt(rest, "--as")?,
        session: resolve_session(take_opt(rest, "--session")?),
    };

    let reason = take_opt(rest, "--reason")?;
    let outcome = match writer {
        ObservationWriter::Note => note::observe_dated(
            &opts.root,
            &kind,
            measure,
            &subject,
            value,
            unit.as_deref(),
            &env,
            reason.as_deref(),
            &actor,
            &measures,
            take_opt(rest, "--dated-by")?.as_deref(),
        )?,
        ObservationWriter::Sense => {
            if kind != "observation" {
                return Err(FlowError::InvalidArguments(
                    "sense observation has exactly one kind: observation".into(),
                ));
            }
            sense::observe(
                &opts.root,
                &measures,
                &sense::ObservationRequest {
                    measure,
                    subject: &subject,
                    value,
                    unit: unit.as_deref(),
                    env: &env,
                    reason: reason.as_deref(),
                    actor: &actor,
                },
            )?
        }
    };
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&outcome)?);
    } else {
        outcome.render();
    }
    Ok(ExitCode::SUCCESS)
}

thread_local! {
    /// The session this command resolved from the ENVIRONMENT rather than `--session`, if any —
    /// set by [`resolve_session`], read by the note leg to stamp `source:session-env`. A command
    /// is one thread's one act, so this is the resolution the act's attribution was built from;
    /// library callers that construct a `NoteActor` by hand never set it.
    static SESSION_FROM_ENV: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
}

/// Whether `session` is the one this command inferred from the environment.
pub(crate) fn session_came_from_env(session: &str) -> bool {
    SESSION_FROM_ENV.with(|cell| cell.borrow().as_deref() == Some(session))
}

/// The session id a run is acting under: the explicit flag first, then the native session primitive.
///
/// A BLANK value at any position is absence, never a session named by the empty string. An
/// exported-but-empty variable is exactly what an un-sessioned harness looks like, and taking it
/// literally would send every such run asking the actor sidecar who claimed session `""` — a
/// question that has one answer for everybody.
fn resolve_session(explicit: Option<String>) -> Option<String> {
    let (session, from_env) =
        resolve_session_origin(explicit, || crate::session_envelope::current_id().ok());
    SESSION_FROM_ENV.with(|cell| {
        *cell.borrow_mut() = if from_env { session.clone() } else { None };
    });
    session
}

/// The resolved session and whether it came from the environment (`true`) or the flag.
fn resolve_session_origin(
    explicit: Option<String>,
    infer: impl FnOnce() -> Option<String>,
) -> (Option<String>, bool) {
    if let Some(flag) = explicit
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
    {
        return (Some(flag), false);
    }
    let from_env = infer();
    let inferred = from_env.is_some();
    (from_env, inferred)
}

/// `epr flow backlog [--all] [--item backlog:<slug>[/row-<N>]] [--json]` — every backlog item and
/// ledger row with the state the card fold reads from this checkout's ledger (design 2026-12-12).
/// The declared `status:` is printed beside it and never folded.
fn run_backlog(args: &[String]) -> FlowResult<ExitCode> {
    let (opts, rest) = parse_global(args)?;
    let mut all = false;
    let mut unplaced = false;
    let mut item: Option<String> = None;
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--unplaced" => {
                unplaced = true;
                i += 1;
            }
            "--all" => {
                all = true;
                i += 1;
            }
            "--item" => {
                let value = rest.get(i + 1).ok_or_else(|| {
                    FlowError::InvalidArguments("--item needs backlog:<slug>[/row-<N>]".into())
                })?;
                if backlog::parse_address(value).is_none() {
                    return Err(FlowError::InvalidArguments(format!(
                        "`{value}` is not a backlog address; write backlog:<slug> or \
                         backlog:<slug>/row-<N>"
                    )));
                }
                item = Some(value.trim().to_string());
                i += 2;
            }
            other => {
                return Err(FlowError::InvalidArguments(format!(
                    "unknown backlog argument `{other}`{}",
                    flag_hint(other, &["--all", "--item", "--unplaced"])
                )))
            }
        }
    }
    if unplaced && item.is_some() {
        return Err(FlowError::InvalidArguments(
            "choose --item or --unplaced".into(),
        ));
    }
    let mut report = backlog::report(&opts.root)?;
    if let Some(address) = &item {
        // Every count is taken over the one item, not the whole tree (review S4).
        report = report.only(address).ok_or_else(|| {
            FlowError::InvalidArguments(format!(
                "no backlog item `{address}` in this tree or its ledger"
            ))
        })?;
        all = true;
    }
    if all || unplaced || opts.json {
        report.place(&opts.root, unplaced)?;
    }
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        if unplaced && !all {
            println!("{} unplaced · ledger {}", report.items.len(), report.ledger);
            for item in report.items.iter().take(5) {
                println!("  {} · {}", item.address, item.state);
            }
            if report.items.len() > 5 {
                println!(
                    "  {} omitted · use --unplaced --all to list them",
                    report.items.len() - 5
                );
            }
            println!(
                "{} duplicate row numbers · {} missing addresses",
                report.duplicated_rows.len(),
                report.unaddressed.len()
            );
        } else {
            report.render(all);
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// `epr flow stocks` — the only leg whose EXIT CODE is a verdict rather than a status.
///
/// Two things about the argument handling are deliberate. First, `--window` and `--per` are
/// **refused when absent** rather than defaulted: `Window` declares its denominator on purpose
/// (`stock.rs:70-73`), and any default this leg invented would either be a wall-clock read — on
/// a path whose whole discipline is history-derived time — or a hidden claim about what counts
/// as "now". Second, `--check` is the only flag that can make this leg exit non-zero, and when
/// it does, it does so **fail-closed**: a refused fold, an empty window, or a filling stock all
/// exit non-zero, because "we cannot see the drain" and "the drain is adequate" must never share
/// an exit code.
fn run_stocks(args: &[String]) -> FlowResult<ExitCode> {
    let (opts, rest) = parse_global(args)?;
    let check = rest.iter().any(|a| a == "--check");
    // Walk the whole tail once before reading any value: `take_opt` scans for a `--key value`
    // pair and ignores everything it does not recognise, so a typo'd flag would otherwise be
    // silently dropped — on a leg whose exit code is a verdict, a mis-typed `--windwo` reading
    // as "no window declared" is the honest outcome only because this loop refuses it first.
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--check" => i += 1,
            "--window" | "--per" | "--stock" => i += 2,
            other => {
                return Err(FlowError::InvalidArguments(format!(
                    "unknown stocks argument `{other}`{}",
                    flag_hint(other, &["--check", "--window", "--per", "--stock"])
                )))
            }
        }
    }
    let window_spec = take_opt(&rest, "--window")?.ok_or_else(|| {
        FlowError::InvalidArguments(
            "stocks needs --window START..END — a rate whose window is implicit is not a claim"
                .into(),
        )
    })?;
    let per_raw = take_opt(&rest, "--per")?.ok_or_else(|| {
        FlowError::InvalidArguments(
            "stocks needs --per <second|minute|hour|day|week> — the denominator every rate here \
             carries is declared, never inherited from a subtraction"
                .into(),
        )
    })?;
    let per = stocks::parse_period(&per_raw)?;
    let window = stocks::parse_window(&window_spec, per)?;
    let names = vec![stocks::StockName::parse(
        take_opt(&rest, "--stock")?
            .as_deref()
            .unwrap_or("commitments"),
    )?];

    let outcome = stocks::stocks(&opts.root, &window, &names)?;
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&outcome)?);
    } else {
        outcome.render();
    }
    if check && !outcome.equilibrium {
        return Ok(ExitCode::FAILURE);
    }
    Ok(ExitCode::SUCCESS)
}

/// Pull `--root` and `--json` out of `args`, returning the remainder untouched.
fn parse_global(args: &[String]) -> FlowResult<(GlobalOpts, Vec<String>)> {
    let mut root = PathBuf::from(".");
    let mut json = false;
    let mut rest = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => {
                json = true;
                i += 1;
            }
            "--root" => {
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| FlowError::InvalidArguments("--root needs a path".into()))?;
                root = PathBuf::from(value);
                i += 2;
            }
            _ => {
                rest.push(args[i].clone());
                i += 1;
            }
        }
    }
    let root = std::fs::canonicalize(&root).unwrap_or(root);
    Ok((GlobalOpts { root, json }, rest))
}

pub fn default_recipes(root: &Path) -> PathBuf {
    root.join(".claude/epr-meta/recipes.yaml")
}

fn resolve_under(root: &Path, value: &str) -> PathBuf {
    let p = PathBuf::from(value);
    if p.is_absolute() {
        p
    } else {
        root.join(p)
    }
}

/// The `epr flow` usage string.
///
/// Public so a test can assert the capability contract `.claude/hooks/_observation.py` probes for
/// without spawning a subprocess against a binary whose freshness the test cannot control — which
/// is exactly how a stale installed `epr` hid the flag's presence from the hooks once already.
pub fn usage_text() -> String {
    usage()
}

fn usage() -> String {
    "usage: epr flow <\n  \
     project [--root DIR] [--recipes PATH]\n  \
     | project --adopt-gap-items [<dir>] [--json] [--root DIR] \
     (one-shot: copy every gap-items record whose document still exists into \
     .eprfs/status/gap-items/ byte-identically, recording each file's raw CID. The fallback store \
     reads the native home FIRST and the kit path second, so an adopted record is read from its \
     new home while the old copy is still on disk. Idempotent; orphans whose doc is gone are \
     reported and NOT adopted)\n  \
     | changelog <intent-cid>|--all <base>..<tip> [--json] [--root DIR]\n  \
     | walk <path> [--json] [--root DIR]\n  \
     | status [--root DIR] [--json]\n  \
     | seal <file> --on <upstream> \
     [--governor compiler:<unit>|codegen:<pipeline>|schema-contract:<test>|test:<id>|cite-seal] \
     [--desc <text>] [--json] [--root DIR] \
     (omit --governor to auto-derive from .claude/epr-meta/governors.yaml)\n  \
     | reseal <file> [--on <upstream>] [--all-stale] [--json] [--root DIR]\n  \
     | hold <file> --on <upstream> --reason <text> [--valid-from <iso8601>] [--json] [--root DIR]\n  \
     | hold --scope [--apply] [--set <resource>=<on|off|degraded>] [--env] [--json] [--root DIR] \
     [--cluster-state PATH] \
     (the SUBSTRATE-scope mover: git mv the live<->held set `report scope` proposes, write the \
     held/ STOP markers, reconcile deployments.json `suspended` flags and refresh \
     .claude/subject-focus.md. Default is a DRY RUN. --set flips a capability in the durable home \
     and prints the coherent ELOHIM_REMOTE_COMPUTE_STATUS export; --env prints only that export \
     and moves nothing)\n  \
     | concerns --corrections [--since YYYY-MM-DD] [--json] [--root DIR] \
     | reconcile --map <file> --covenant <clause-cid> --session <id> [--json] [--root DIR] \
     (one station mapping per row; main checkout only) \
     | retract <edge-record-cid> --reason <text> [--as agent:<role>@<model>] [--session <id>] \
     [--json] [--root DIR] \
     (withdraw ONE sidecar DepEdge/cite-seal slot whose declaration no longer stands: appends a \
     `run:retraction` run-note naming the record, so every edge reader stops offering the slot \
     while the record itself stays in the append-only sidecar. Refused for a non-DepEdge record, \
     for a record already superseded in its own slot, and for a second retraction carrying a \
     different reason)\n  \
     | context <path|cid> [--notes N] [--section DOT_PATH --offset N --limit N] [--concerns --offset N --limit N --all-states] [--json] [--root DIR] \
     (identity · intents · commitments · notes · seals · habit · gate · governance on one screen; \
     a bare cid skips the path-only sections and says so)\n  \
     | context <dir> --participate [--limit N] [--json] [--root DIR] \
     (the participation read: open stations, commitments, habits, landing intents and notes under \
     <dir>, from this device's own stores, opening nothing that creates)\n  \
     | graduate propose --result-action <uhCkk…> --method <cid> --input-form projected|raw \
     --input <cid> --output <cid> --target-reach <reach> [--json] [--root DIR] \
     (judge whether a reproduced result may reach further, and write nothing unless it may; exit 3 \
     when refused, 4 when something could not be read whole)\n  \
     | graduate witness|mint --decision <cid> [--json] \
     (judge a proposed decision again with one's own reading and sign it; mint is refused on every \
     network until its graduations count)\n  \
     | station check <base>..<tip> [--json] [--root DIR] \
     (the ten refusals of a stations file's history, over the range's first-parent revisions; \
     exit 3 when something is refused)\n  \
     | stations --sprint [--json] | stations --presence [--on habit/station] [--json] | stations --arrival [--session <id>] [--root DIR] \
     (an arriving session's stations, its predecessor's, and the next unclaimed station under an \
     active habit, from the rows the SessionStart headline pass wrote on this device)\n  \
     | ledger <path|cid> [--json] [--root DIR] \
     (the FORWARD read — claims, fulfilments and notes oldest first, rendered as markdown a \
     status section is pasted from rather than retyped)\n  \
     | carry show --miss <folded-event-cid> --project P --closure K --commit C --grant <commitment-cid> [--json] [--root DIR] (inspect one pre-claim proposal on the carrying device; a refusal names its reasonCode)\n  \
     | carry answerer --session S [--json] [--root DIR] (whether that session may answer a carry \
     proposal on this device: exit 0 eligible, 1 not, with one closed reason)\n  \
     | carry observe --measure carry-unanswered@1|carry-grant-expired@1 --grant G --subject S \
     [--json] [--root DIR] (one runner-attributed carrier exception, once per measure and subject)\n  \
     | carry watch --grant G [--every SECONDS] [--code-root DIR] (exec the served checkout's carry \
     watcher pass, or DIR's pass run in DIR and told the served store, with only HOME, PATH, \
     XDG_*, CARGO_HOME, RUSTUP_HOME and CARGO_TARGET_POOL_ROOT kept)\n  \
     | carry verify-grant <commitment-cid> [--void-on-failure --session S] [--json] [--root DIR]\n  \
     | carry verify-grant --clause <clause-cid> [--void-on-failure --session S] [--json] [--root DIR] \
     (audits the local Commitment, signed covenant clause, session envelope and runtime, device, \
     coverage, validity, revocation and voids; read-only unless --void-on-failure is explicit)\n  \
     | carry record <carry-claim-commitment> --project P --closure K [--inputs-hash H] --commit C \
     [--built-at T] [--agent-id A] --machinery candidate|exec-root [--exec-root-commit X] \
     --exit-status N --exited-at T [--stopped yield|switch-off|deadline|supervision] \
     [--not-published no-stage|end-check|publish-failed] [--acknowledged none] [--grant G] [--json] \
     [--root DIR] (appends this device's post-exit carrier Cite once; an identical replay is a no-op and any \
     other record on the same carry claim is refused; the three attestation flags are required \
     only for an unstopped, published zero exit, and are independently optional otherwise)\n  \
     | carry admit-verdict --project P --closure K --commit C (--device <did> | --own) [--json] \
     [--root DIR] (whether a lander may reuse that recorded gate verdict: own-device, steward-device \
     or granted, a carried verdict's grant judged as of its carrier record's exitedAt, the record \
     matching the verdict's closure, observedAt (the attestation's builtAt, to the second) and \
     agentId when it carries one; else a \
     closed refusal reason; writes nothing; exit 0 admitted, 1 refused, 2 usage or unreadable \
     flow log)\n  \
     | halt --why <line> [--json] | halts [--json] | unhalt <halt-cid> --why <line> [--json] \
     | accept-doubt <device> --why <line> [--json] | grant-end <grant-cid> --why <line> [--json] \
     (stop peer landing on every device of yours, read whether a stop stands, lift one; accept what `halts` says this device \
     may lack from another; end one landing grant for good. halt, \
     unhalt and grant-end: exit 0 taken by epr peer serve to announce, 3 recorded here and not sent, 2 not \
     recorded; halts: 0 clear, 3 halted, 1 unknown; accept-doubt: 0 accepted, 2 not, 1 no answer. Ordinary pushes never ask. unhalt and accept-doubt ask at a \
     terminal, which does not prove that a person acted)\n  \
     | landing grant --lander <did> --ref <ref> --for <hours>h|<days>d [--json] | landing offer \
     --grant <cid> --ref <ref> --predecessor <hex> --candidate <hex> [--json] | landing admit|move|stands --lander <did> \
     --grant <cid> --ref <ref> --predecessor <hex> --candidate <hex> [--json] | landing mode [--json] (let another device of \
     yours land without the forge, offer one landing there, ask whether one landing may be accepted, accept it, \
     ask whether an accepted one still stands, or read whether landing on dev is on here; `epr flow landing --help` gives the exits)\n  \
     | claim --on <intent-cid|gap-id|path> [--as agent:<role>@<model>] [--brief <path>] \
     [--serves <habit-id|gitlink-path#habit-id>] [--session <id>] [--supersede] [--json] [--root DIR] \
     (--serves checks the local declaration or the explicitly named committed gitlink's pinned \
     declaration; a standing claim on the same intent is refused by name unless --supersede)\n  \
     | intend --change <I…> --tree <oid> --base <oid> --class <0|low|channel|governance|high> \
     [--closure <project>=<key>]... [--predicted-base <oid>] [--chain-len N] \
     [--supersedes <cid>] [--session <id>] [--as <actor>] [--measures PATH] [--json] [--root DIR]\n  \
     | intend --verified <intent-cid> [--gate-s N] [--as <actor>] [--measures PATH] [--json] [--root DIR]\n  \
     | intend --misses <intent-cid> --commit <oid> --ref <refs/heads/self/NAME> \
     --miss <project>=<closure> [--miss <project>=<closure>]... \
     [--p90 <project>=<seconds>]... [--wait-until <unix-seconds>] \
     [--as <actor>] [--measures PATH] [--json] [--root DIR]\n  \
     | intend --land <intent-cid> --tip <sha> --commit <oid> --landed-as ff|moved \
     [--regated-s N] [--as <actor>] [--measures PATH] [--json] [--root DIR]\n  \
     | intend --withdraw <intent-cid> [--why <text>] [--as <actor>] [--measures PATH] [--json] [--root DIR]\n  \
     | intend --dismiss <intent-cid> --capsule <k=v>... [--as <actor>] [--measures PATH] [--json] [--root DIR]\n  \
     | fulfill <report.json> [--dry-run] [--surface-prefix genesis/a2o] [--json] [--root DIR]\n  \
     | fulfill --on <commitment-cid|gap-id> [--defer-planning-tick] --report <path> --status DONE|DONE_WITH_CONCERNS \
     [--commit <sha>]... [--as agent:<role>@<model>] [--session <id>] [--json] [--root DIR] \
     (NEEDS_CONTEXT|BLOCKED|HOLD are refused — record those as note --kind observation)\n  \
     | note --on <commitment-cid|gap-id|<habit>/<station>|path> \
     --kind failed-approach|correction|observation|ruling|verdict \
     --reason <text> [--switched-to <text>] [--closes <correction-cid>] \
     [--verdict approved|changes-requested (required by --kind verdict, refused on every other kind)] \
     [--appoint <actor-claim-cid> (ruling only)] \
     [--bind-actor <actor-claim-cid> --session <id> (attribution ruling only)] \
     [--purpose acceptance --appointment <ruling-cid> --fulfillment <event-cid> \
     --review <technical-verdict-cid> --report <json-path> [--supersedes <acceptance-cid>]] \
     [--dated-by <commit-oid>] \
     [--as agent:<role>@<model>] [--session <id>] [--json] [--root DIR] \
     (omit --session to use the native session identity, \
     stamped source:session-env; an agent-attributed note carries steward:<standing human or \
     collective> as its last slot, never an email)\n  \
     | note --on <target> --kind <kind> \
     [--measure <id@version> --subject <path> --value <n> [--unit <u>] [--env k=v]...] \
     [--reason <text>] [--measures PATH] [--dated-by <commit-oid>] \
     [--as agent:<role>@<model>] [--session <id>] [--json] [--root DIR] \
     (the STRUCTURED-OBSERVATION arm — the measure pin must be declared in \
     .claude/epr-meta/measures.yaml or it is refused naming that file; --subject IS the target, \
     so --on is refused alongside --measure; --subject . names the repository itself for a \
     repository-wide bound. `epr flow note --help` prints the full per-flag contract)\n  \
     | gate-produce [--root DIR] (record a verified native gate receipt from stdin)\n  \
     | gate-use [--root DIR] (record one draw on a verified sibling gate Produce, from stdin)\n  \
     | gate-fence --candidate <commit> --destination <commit> --ref <refs/heads/...> \
     --reader-commit <commit> --reader-cid <cid> [--root DIR] --json \
     (whether a push or this checkout changed the code that judges its gates, read from Git \
     objects; writes nothing; exit 0 when it answered, 2 when it could not)\n  \
     | enrich (--verdict <cid> | --project <p> --closure <key> [--from-device <did>]) \
     [--resolve-only | --kind re-executed --outcome green|red|not-comparable --method <text> \
     [--reason <text>] [--run <cid>] [--seconds <n>]] [--json] [--root DIR] \
     (append a local attestation-enrichment@1 Cite, and this device's signature over it, without \
     changing the verdict; `enrich --verify` reads them back and checks each signature)\n  \
     | cites seal|assign-id|describe|verify|refresh|stamp|migrate [<doc>…] [--json] [--root DIR] \
     (the native cite WRITER: `seal <doc>` assigns id:, converts legacy doc path-cites to \
     slug|desc|fingerprint envelopes and refreshes the path: locator cache, then gates on \
     resolvability; `stamp` fans each target's verdict onto every citing edge as inline \
     status:/path: — dry run unless --write, and the verdict is the same derive_verdict the \
     concern view shows; `migrate [--apply]` is the corpus sweep. `epr flow cites --help` prints \
     the per-verb contract)\n  \
     | store fold [--apply] [--accept-inversions] [--json] [--root DIR] \
     (dry by default: count the records linked worktrees stranded in their own flow logs before \
     one store served every checkout, and --apply append them to the device store)\n  \
     | fold --from <device-did> --root <channel-root-cid> [--repo DIR] [--handle H] \
     [--peer NODE_ID@IP:PORT]... [--policy PATH] [--json] \
     (fold one channel root from one admitted device into this device's flow store: each \
     crossing event is read from that device's tier, checked against its CID and this device's \
     own allow-list, and appended once with via:<device>; `epr peer serve` does this for every \
     newer head. --root here is the channel root; the checkout is --repo, default .)\n  \
     | sense [--measure <id@version>]... [--family <f>] [--due <d>] [--dry-run] [--json] \
     [--root DIR] | sense rule --measure <id@version> --subject <path> --class <c> --why <text> \
     | sense observation --measure <id@version> --subject <path-or-cid> --value <n> [--env k=v]... \
     (runs the declared `probe:` on each measure row and folds what it reports; `epr flow sense \
     --help` prints the contract)\n  \
     | report [--headline] [--breaches] [--bound <id>] [--recipe DIR]... [--measures PATH]... \
     [--policies PATH]... [--json] [--root DIR] \
     (evaluates every declared lens/ceiling bound against the latest matching fold: \
     passed | failed | skipped, where a bound with NO fold is skipped naming its missing measure, \
     never zero. The policy set is ONE LENS: --recipe is repeatable and each recipe is a \
     measures+policies pair read over the same folds, grouped side by side and never merged; the \
     first is primary. The default recipe is DECLARED — .epr-meta/manifest.md `policy-recipe:` if \
     present, else the .claude/epr-meta pair. --headline prints the primary's \
     recall:/index:/cleanup:/scope:/memory-budget: lines, a trailing recipe: <name>@<short-cid>, \
     then one alt: count line per extra recipe. \
     Never exits non-zero — enforcement class lives on the row, not on this process)\n  \
     | report reading [--since RFC3339] [--last N] [--json] [--root DIR] \
     (the shadow per-gate reading: seconds split by key movement, ran-with-unchanged-key, per-run \
     wall clock versus summed steps, waiting versus executing, and steps with no key reason; \
     defaults to the last ten runs and never decides selection, reuse or a gate verdict)\n  \
     | reading append --from <jsonl> [--json] [--root DIR] \
     (validates gate-step-reading@1 rows and appends them once under the device-local reading \
     store's lock; malformed rows are counted and dropped, and bounded retention is native)\n  \
     | report placement [--ledger] [--coverage] [--stasis [--fold]] \
     [--focus [<subject>] [--brief]] [--json] [--root DIR] [--cluster-state PATH] \
     (every file's placement state derived from the surfaces, frontmatter status, .claude/memory \
     link state and cluster-state: ACTIVE | LINKED | MEM-UNLINKED | NEEDS-TRIAGE | CLAIMED-ONLY | \
     SETTLED | SUPERSEDED | VERIFIED-STABLE | UNKNOWN-STATUS | REGRESSED | BLOCKED-BY-ENV. \
     --ledger adds the pressure queue and the station roll-up; a corpus with no extractable \
     station reports unknown, never zero. --focus renders the subject focus baseline. \
     --coverage is the un-reviewed workload the memory-stasis loop drains (`uncaptured`); \
     --stasis is the composite context-coverage readout the loop and the context ratchet read, \
     and --fold appends its per-dimension ratios as the ratchet baseline — folds, not a private \
     JSON file. A dimension with no prior fold is `unbaselined`, never a pass)\n  \
     | report parity --inventory <path> [--json] [--root DIR] \
     (the RETIREMENT ledger: reads a parity inventory's markdown tables and renders one \
     three-valued outcome per row — passed when the named replacement resolves, the named tests \
     exist and no executable consumer still references the kit path; failed when a leg is \
     checkable and fails; skipped when the row names nothing checkable, never a pass. \
     Method-pinned to the inventory bytes' raw CID)\n  \
     | report scope [--docs] [--json] [--root DIR] [--cluster-state PATH] \
     (the plate against the substrate: every live/held doc's requires_env and every .feature's \
     @requires: tags evaluated gap-granularly against cluster-state.yaml. Prints the SessionStart \
     scope: line; --json carries pendingMoves, the scope-pending-moves@1 fold value. --docs is the \
     document reading instead: every .md declaring requires_env, split into in-scope and \
     BLOCKED-BY-ENV against the same manifest)\n  \
     | memory collective|pin|contribute|project|feedback|graduate [--input PATH] [--session ID] [--json] [--root DIR] \
     (collective explains local declaration and strict input contracts; no network publication)\n  \
     | planning (--on <plan-or-habit-path> | --inventory) [--perspective focus|declaration] [--explain] [--dependencies|--impact] [--station ADDRESS] [--depth N] [--limit 1..20] [--offset N] [--json] [--root DIR]\n  \
     | backlog [--unplaced] [--all] [--item backlog:<slug>[/row-<N>]] [--json] [--root DIR] \
     (every backlog file and ledger row with its folded state; declared status shown, never folded)\n  \
     | stocks --window START..END --per <second|minute|hour|day|week> \
     [--stock commitments|active-habits|red-mass] [--check] [--json] [--root DIR] \
     (--check exits non-zero when a stock is filling, when a bounded stock is over its limit, \
     OR when nothing could be measured; active-habits is a PROJECTED level read from \
     genesis/manifests/habits.yaml and judged against the WIP fence commitment's Bound; \
     red-mass folds every non-green habit's distance from green from the habit atoms' \
     first-parent history, with per-habit progress, hours spent and hours returned)\n  \
     | habit spend --habit <id> --hours <h> --meter <pipeline|gate|session|other> \
     --evidence <ref> [--as …] [--session …] [--json] [--root DIR] \
     (one Consume of the time resource scoped to the habit; names no promise)\n>"
        .to_string()
}

// ---------------------------------------------------------------------------
// Canonical body → CID (the cite-oracle-parity encoder)
// ---------------------------------------------------------------------------

/// Extract the canonical BODY of a document exactly as the Python cite oracle does
/// (`_lib/cite_graph.body_of` + `_body_digest`): frontmatter excluded when a `---`
/// fenced block opens the file, then `.strip()`-equivalent trimming. A file with no
/// frontmatter (`.feature`, `.json`) canonicalizes to its whole, trimmed contents.
pub fn canonical_body(text: &str) -> String {
    let body = strip_frontmatter(text);
    body.trim().to_string()
}

/// Split the frontmatter from a document body, mirroring `_lib.frontmatter.parse`.
fn strip_frontmatter(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    if lines.first().map(|l| l.trim()) != Some("---") {
        return text.to_string();
    }
    let mut end = None;
    for (i, line) in lines.iter().enumerate().skip(1) {
        if line.trim() == "---" {
            end = Some(i);
            break;
        }
    }
    match end {
        Some(e) => lines[e + 1..].join("\n"),
        None => text.to_string(),
    }
}

/// The canonical body CID (`CIDv1 · raw codec 0x55 · sha2-256`) of a document — the same
/// content-address whose short form is the doc's cite fingerprint (2026-07-12 convergence).
pub fn body_cid(text: &str) -> Cid {
    *BlobCid::compute_raw(canonical_body(text).as_bytes()).as_cid()
}

/// Read a file and return its canonical body CID, or `None` if the file cannot be read.
pub fn body_cid_of_file(path: &Path) -> Option<Cid> {
    let text = std::fs::read_to_string(path).ok()?;
    Some(body_cid(&text))
}

/// Historical Elohim scope CID. New operations use [`repository_scope`].
pub fn repo_scope_atom() -> FlowResult<Cid> {
    Ok(atom_cid(&PinnedRef {
        id: REPO_AGENT.to_string(),
        version: 1,
    })?)
}

/// Historical Elohim repository agent. New operations use [`repository_agent`].
pub fn repo_agent() -> AgentRef {
    AgentRef(REPO_AGENT.to_string())
}

// ---------------------------------------------------------------------------
// Frontmatter (Rust reader — scalar + string-list subset, matching the oracle)
// ---------------------------------------------------------------------------

/// A parsed frontmatter block: scalar fields and string-list fields.
#[derive(Debug, Default)]
pub struct Frontmatter {
    scalars: BTreeMap<String, String>,
    lists: BTreeMap<String, Vec<String>>,
}

impl Frontmatter {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.scalars.get(key).map(String::as_str)
    }

    pub fn list(&self, key: &str) -> &[String] {
        self.lists.get(key).map(Vec::as_slice).unwrap_or(&[])
    }
}

/// Parse the `---`-fenced frontmatter of a document (subset: `key: value` scalars and
/// `key:` followed by `- item` lists — the shape spec/plan frontmatter uses).
pub fn parse_frontmatter(text: &str) -> Frontmatter {
    let mut fm = Frontmatter::default();
    let lines: Vec<&str> = text.lines().collect();
    if lines.first().map(|l| l.trim()) != Some("---") {
        return fm;
    }
    let mut end = None;
    for (i, line) in lines.iter().enumerate().skip(1) {
        if line.trim() == "---" {
            end = Some(i);
            break;
        }
    }
    let Some(end) = end else {
        return fm;
    };

    let mut pending: Option<String> = None;
    for line in &lines[1..end] {
        let trimmed = line.trim_end();
        // A blank line or a `#` comment INSIDE a block list is skipped without closing the list.
        // Closing it truncates: every `- item` after the interruption is silently dropped, and the
        // three frontmatter keys the placement reading depends on (`cites`, `verified_by`,
        // `requires_env`) each change a document's state when they lose entries. Both the kit's
        // parser and YAML itself read straight through, so this reads through too.
        if trimmed.trim().is_empty() || trimmed.trim_start().starts_with('#') {
            continue;
        }
        // List continuation `  - item`
        if let Some(key) = &pending {
            let l = trimmed.trim_start();
            if let Some(item) = l.strip_prefix("- ") {
                // The SAME quote stripping the scalar arm below does. A cite envelope is
                // quoted in YAML nearly every time (it contains `:` and `|`), and an item kept
                // verbatim carried its wrapper into `cite_path`/`cite_slug` — so every quoted
                // cite-seal edge resolved to a path no file has and rendered `dangling`.
                fm.lists
                    .entry(key.clone())
                    .or_default()
                    .push(item.trim().trim_matches('"').trim_matches('\'').to_string());
                continue;
            }
        }
        // `key: value` / `key:`
        if let Some((key, val)) = split_kv(trimmed) {
            if val.is_empty() {
                fm.lists.entry(key.clone()).or_default();
                pending = Some(key);
            } else if val.starts_with('[') {
                if let Ok(items) = serde_yaml::from_str::<Vec<String>>(&val) {
                    fm.lists.insert(key, items);
                } else {
                    fm.scalars.insert(key, val);
                }
                pending = None;
            } else {
                fm.scalars
                    .insert(key, val.trim_matches('"').trim_matches('\'').to_string());
                pending = None;
            }
        } else {
            pending = None;
        }
    }
    fm
}

fn split_kv(line: &str) -> Option<(String, String)> {
    // Only treat as a top-level key when there is no leading indentation.
    if line.starts_with(char::is_whitespace) {
        return None;
    }
    let (key, val) = line.split_once(':')?;
    let key = key.trim();
    if key.is_empty()
        || !key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return None;
    }
    Some((key.to_string(), val.trim().to_string()))
}

/// Extract the `path:` locator from a single cite envelope line, if present.
/// Envelope: `<slug> | <desc> | <fingerprint> [| status: …] [| path: <locator>]`.
pub fn cite_path(entry: &str) -> Option<String> {
    for segment in entry.split('|') {
        let seg = segment.trim();
        if let Some(rest) = seg.strip_prefix("path:") {
            return Some(rest.trim().to_string());
        }
    }
    None
}

/// Extract the `sha256:hex16` fingerprint token from a cite envelope line, if present.
pub fn cite_fingerprint(entry: &str) -> Option<String> {
    for segment in entry.split('|') {
        let seg = segment.trim();
        if seg.starts_with("sha256:") {
            return Some(seg.to_string());
        }
    }
    None
}

/// The `slug` (ref) of a cite envelope — the first `|`-delimited segment. `None` for an
/// empty entry. Mirrors `_lib/cite_graph.parse_cite`'s `parts[0]`.
pub fn cite_slug(entry: &str) -> Option<String> {
    let slug = entry.split('|').next()?.trim();
    if slug.is_empty() {
        None
    } else {
        Some(slug.to_string())
    }
}

/// Extract the tool-managed `status:` hint from a cite envelope line, if present.
pub fn cite_status(entry: &str) -> Option<String> {
    for segment in entry.split('|') {
        let seg = segment.trim();
        if let Some(rest) = seg.strip_prefix("status:") {
            return Some(rest.trim().to_string());
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Git provenance
// ---------------------------------------------------------------------------

/// What one commit says about who made it: the signing author, when, and whom the author named
/// alongside themselves.
///
/// The three travel together because they come from one `git log` line and mean one thing —
/// *this act, by these people, at this instant*. Splitting them across helpers would let a caller
/// take the timestamp from one commit and the roster from another, which is a plural-authorship
/// claim nobody made.
///
/// `co_authors` holds trailer values **verbatim** (`Claude Fable 5 <noreply@anthropic.com>`).
/// This layer reads git; it does not interpret it. Turning a raw trailer into projection
/// vocabulary is the caller's decision and lives where that vocabulary is minted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provenance {
    pub author: String,
    pub occurred_at: String,
    pub co_authors: Vec<String>,
}

/// The provenance of the commit that ADDED `rel_path`, falling back to the most recent commit
/// touching it. `None` when git has no history for the path.
///
/// The add-commit is the one that answers "who produced this", which is why the fallback is a
/// fallback: a doc's most recent toucher is its latest editor, and attributing production to them
/// would credit whoever fixed the last typo.
pub fn producing_commit(root: &Path, rel_path: &str) -> Option<Provenance> {
    // Oldest add is the last line of the reverse-chronological add-filtered log.
    if let Some(found) = git_log_provenance(root, &["--diff-filter=A"], rel_path)
        .into_iter()
        .last()
    {
        return Some(found);
    }
    git_log_provenance(root, &["-1"], rel_path)
        .into_iter()
        .next()
}

/// The committer-date Unix timestamp of `HEAD` — the git-derived clock the flow family
/// uses for seal/hold records (`%ct`), never a wall-clock read. `None` when git has no
/// history (a fresh, uncommitted tree). Reuses the same `git log` provenance source as
/// [`producing_commit`].
pub fn head_commit_epoch(root: &Path) -> Option<i64> {
    let out = crate::process::build_command("git", &["log", "-1", "--format=%ct"], root, &[])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

/// The `(author-email, RFC3339 author-date)` of `HEAD` — the whole-tree analogue of
/// [`producing_commit`], for a record that is about the tree rather than about one path.
///
/// One `git log -1` yields both halves, so a caller needing provenance AND a timestamp spawns a
/// single child process rather than two. `None` when git has no history (a fresh, uncommitted
/// tree) or when either half comes back empty — an unattributed record is refused by the caller,
/// never filled in with a placeholder.
/// Canonical UTC spelling for a git `%aI` timestamp.
///
/// Git's strict-ISO output is a moving target across versions: 2.47 prints a UTC author date
/// as `+00:00`, 2.52 prints `Z`. These bytes reach content-addressed records, so left raw the
/// SAME commit mints a DIFFERENT CID depending on which git binary ran the projection — caught
/// live by `flow_coauthors::a_solo_produce_event_keeps_the_cid_…` (green on a 2.52 workstation,
/// red on a 2.47 CI pod, one commit). Parseable RFC3339 re-encodes as UTC with `Z` at second
/// precision: the instant is untouched, only the spelling is pinned. Unparseable input passes
/// through verbatim — a strange date is still provenance, and refusing it would drop the record.
pub(crate) fn normalize_git_timestamp(ts: &str) -> String {
    match chrono::DateTime::parse_from_rfc3339(ts) {
        Ok(dt) => dt
            .with_timezone(&chrono::Utc)
            .to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        Err(_) => ts.to_string(),
    }
}

pub fn head_commit_provenance(root: &Path) -> Option<(String, String)> {
    let out =
        crate::process::build_command("git", &["log", "-1", "--format=%ae%x1f%aI"], root, &[])
            .output()
            .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let (email, ts) = text.lines().next()?.split_once('\u{1f}')?;
    if email.is_empty() || ts.is_empty() {
        return None;
    }
    Some((email.to_string(), normalize_git_timestamp(ts)))
}

/// The canonical RFC3339 author date of a named commit in `root`'s repository.
///
/// The revision must resolve specifically to a commit. A missing, ambiguous, option-shaped, or
/// non-commit revision is `None`; callers that request this clock must refuse rather than fall
/// back to HEAD or wall time. Resolution happens in `root`, so linked worktrees naturally share
/// the same object store while retaining their own checkout state.
pub(crate) fn commit_author_date(root: &Path, commit: &str) -> Option<String> {
    let commit = commit.trim();
    if commit.is_empty() || commit.starts_with('-') {
        return None;
    }
    let commit_spec = format!("{commit}^{{commit}}");
    let resolved = crate::process::build_command(
        "git",
        &["rev-parse", "--verify", "--quiet", &commit_spec],
        root,
        &[],
    )
    .output()
    .ok()?;
    if !resolved.status.success() {
        return None;
    }
    let oid = String::from_utf8_lossy(&resolved.stdout)
        .lines()
        .next()?
        .trim()
        .to_string();
    if oid.is_empty() {
        return None;
    }
    let out =
        crate::process::build_command("git", &["show", "-s", "--format=%aI", &oid], root, &[])
            .output()
            .ok()?;
    if !out.status.success() {
        return None;
    }
    let timestamp = String::from_utf8_lossy(&out.stdout)
        .lines()
        .next()?
        .trim()
        .to_string();
    (!timestamp.is_empty()).then(|| normalize_git_timestamp(&timestamp))
}

/// Field separator inside one commit's line; record separator between trailer values.
///
/// Both are control characters no commit message or address carries, so the line is parseable
/// without quoting rules. `%(trailers:…)` does the RFC-822-shaped work — folded continuations,
/// case-insensitive key match, the `Key: value` split — which is why nothing here re-implements
/// trailer grammar.
const FIELD_SEP: char = '\u{1f}';
const TRAILER_SEP: char = '\u{1e}';

/// A git too old to know `%(trailers)` prints the specifier **verbatim** rather than failing, so
/// the third field arrives as literal format text instead of a roster. Detected by its own
/// opening token and read as "this git cannot tell us" — an empty roster, which is honest
/// absence. Inventing a co-author out of a format string would be worse than seeing none.
const UNEXPANDED_TRAILERS: &str = "%(trailers";

fn git_log_provenance(root: &Path, extra: &[&str], rel_path: &str) -> Vec<Provenance> {
    let mut args: Vec<&str> = vec!["log"];
    args.extend_from_slice(extra);
    args.extend_from_slice(&[
        "--format=%ae%x1f%aI%x1f%(trailers:key=Co-Authored-By,valueonly,separator=%x1e)",
        "--",
        rel_path,
    ]);
    let Ok(out) = crate::process::build_command("git", &args, root, &[]).output() else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(parse_provenance_line)
        .collect()
}

/// One `git log` line → one [`Provenance`]. Pure, so the shapes that are awkward to provoke from
/// a real repository — an ancient git, a commit with no trailers at all — are testable directly.
fn parse_provenance_line(line: &str) -> Option<Provenance> {
    // `splitn(3)` so a trailer value that itself contained a field separator would land whole in
    // the roster rather than truncating the line into a different commit.
    let mut fields = line.splitn(3, FIELD_SEP);
    let email = fields.next()?;
    let ts = fields.next()?;
    let trailers = fields.next().unwrap_or_default();
    if email.is_empty() {
        return None;
    }
    let co_authors = if trailers.contains(UNEXPANDED_TRAILERS) {
        Vec::new()
    } else {
        trailers
            .split(TRAILER_SEP)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .collect()
    };
    Some(Provenance {
        author: email.to_string(),
        occurred_at: normalize_git_timestamp(ts),
        co_authors,
    })
}

// ---------------------------------------------------------------------------
// Path helpers
// ---------------------------------------------------------------------------

/// Turn an absolute path under `root` into a `/`-joined repo-relative string.
pub fn rel_to_root(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// Confine `path` under an already-canonical `root` — the gate for CLI-supplied
/// `<file>`/`--on` arguments (`epr flow seal|reseal|hold`). Canonicalizes `path`; when it
/// doesn't exist yet (a `--on` upstream being sealed for the first time, or a `<file>` not
/// yet on disk), canonicalizes its parent directory instead and rejoins the file name, so a
/// legitimately fresh target under the tree is still accepted. Errors — never silently
/// truncates or writes outside the tree — when the canonical result does not fall under
/// `root` (`--on ../outside.md`, an absolute path elsewhere, a `..`-laden argument).
pub fn confine_under(root: &Path, path: &Path) -> FlowResult<PathBuf> {
    let canonical = if path.exists() {
        std::fs::canonicalize(path).map_err(|source| FlowError::Read {
            path: path.to_path_buf(),
            source,
        })?
    } else {
        let parent = match path.parent() {
            Some(p) if !p.as_os_str().is_empty() => p,
            _ => Path::new("."),
        };
        let canonical_parent = std::fs::canonicalize(parent).map_err(|source| FlowError::Read {
            path: parent.to_path_buf(),
            source,
        })?;
        match path.file_name() {
            Some(name) => canonical_parent.join(name),
            None => canonical_parent,
        }
    };
    if !canonical.starts_with(root) {
        return Err(FlowError::InvalidArguments(format!(
            "path `{}` escapes the repo root `{}`",
            path.display(),
            root.display()
        )));
    }
    Ok(canonical)
}

/// A short, human-glanceable rendering of a CID for fallback labels.
pub fn short_cid(cid: &Cid) -> String {
    let s = cid.to_string();
    if s.len() > 12 {
        format!("{}…{}", &s[..8], &s[s.len() - 4..])
    } else {
        s
    }
}

/// One argument as a POSIX shell would need it typed: bare when it is plainly safe, otherwise in
/// single quotes with any single quote closed, escaped and reopened.
pub(crate) fn shell_quote(arg: &str) -> String {
    if !arg.is_empty()
        && arg
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:@#=+,".contains(c))
    {
        return arg.to_string();
    }
    format!("'{}'", arg.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_flag_precedes_native_inference_and_preserves_stamp() {
        assert_eq!(
            resolve_session_origin(Some(" flag ".into()), || panic!(
                "explicit flag must not resolve"
            )),
            (Some("flag".into()), false)
        );
        assert_eq!(
            resolve_session_origin(Some(" ".into()), || Some("native".into())),
            (Some("native".into()), true)
        );
        assert_eq!(resolve_session_origin(None, || None), (None, false));
    }

    fn line(email: &str, ts: &str, trailers: &str) -> String {
        format!("{email}{FIELD_SEP}{ts}{FIELD_SEP}{trailers}")
    }

    /// The defect: a cite list item is quoted in YAML almost every time, and the LIST arm of
    /// `parse_frontmatter` pushed it verbatim while the SCALAR arm stripped its quotes. Every
    /// consumer downstream — `cite_path`, `cite_slug`, `edges::resolve_target` — therefore saw
    /// a path ending in `"`, which no file has, so every quoted cite-seal edge resolved to a
    /// target that does not exist and rendered `dangling`.
    #[test]
    fn a_quoted_cite_list_item_yields_a_clean_path_and_slug() {
        let doc = concat!(
            "---\n",
            "id: fixture\n",
            "cites:\n",
            "  - \"the-slug | why it is cited | sha256:0123456789abcdef | path: genesis/docs/x.md\"\n",
            "  - 'single-quoted | why | sha256:fedcba9876543210 | path: genesis/docs/y.md'\n",
            "  - bare-slug | why | sha256:00112233445566aa | path: genesis/docs/z.md\n",
            "---\n\nbody\n",
        );
        let fm = parse_frontmatter(doc);
        let cites = fm.list("cites");
        assert_eq!(cites.len(), 3);

        let paths: Vec<String> = cites.iter().filter_map(|c| cite_path(c)).collect();
        assert_eq!(
            paths,
            vec![
                "genesis/docs/x.md".to_string(),
                "genesis/docs/y.md".to_string(),
                "genesis/docs/z.md".to_string(),
            ],
            "a path may not carry the YAML quote that wrapped its envelope"
        );
        assert_eq!(
            cite_slug(&cites[0]).as_deref(),
            Some("the-slug"),
            "nor may the slug carry the opening quote"
        );
        assert_eq!(
            cite_fingerprint(&cites[0]).as_deref(),
            Some("sha256:0123456789abcdef")
        );
    }

    #[test]
    fn a_roster_splits_on_the_record_separator_and_keeps_values_verbatim() {
        let raw = line(
            "author@example.test",
            "2026-08-15T12:00:00Z",
            "Claude Fable 5 <noreply@anthropic.com>\u{1e}ethosengine <noreply@ethosengine.com>",
        );
        let p = parse_provenance_line(&raw).expect("a well-formed line parses");
        assert_eq!(p.author, "author@example.test");
        assert_eq!(p.occurred_at, "2026-08-15T12:00:00Z");
        assert_eq!(
            p.co_authors,
            vec![
                "Claude Fable 5 <noreply@anthropic.com>".to_string(),
                "ethosengine <noreply@ethosengine.com>".to_string(),
            ],
            "trailer values reach the caller exactly as the author wrote them"
        );
    }

    #[test]
    fn a_commit_with_no_trailers_yields_an_empty_roster_not_one_blank_co_author() {
        // The format leaves a trailing separator with nothing after it, and an empty string is
        // absence — a roster of one nameless person would classify every solo commit as plural.
        let p = parse_provenance_line(&line("solo@example.test", "2026-08-15T12:00:00Z", ""))
            .expect("a trailer-less line still carries provenance");
        assert!(p.co_authors.is_empty());
    }

    #[test]
    fn an_old_git_that_prints_the_format_specifier_is_read_as_no_roster() {
        // Older git does not fail on an unknown placeholder; it echoes it. Parsed naively, every
        // commit in such a repository would gain a co-author named after a format string.
        let raw = line(
            "author@example.test",
            "2026-08-15T12:00:00Z",
            "%(trailers:key=Co-Authored-By,valueonly,separator=%x1e)",
        );
        let p = parse_provenance_line(&raw).expect("the first two fields are still usable");
        assert!(p.co_authors.is_empty());
        assert_eq!(p.author, "author@example.test");
    }

    #[test]
    fn an_authorless_line_is_refused_rather_than_attributed_to_nobody() {
        assert!(parse_provenance_line(&line("", "2026-08-15T12:00:00Z", "")).is_none());
    }

    #[test]
    fn the_same_instant_spells_identically_whichever_git_printed_it() {
        // git 2.47 prints a UTC author date as `+00:00`; 2.52 prints `Z`. Both must reach the
        // record as the SAME bytes or the same commit mints two different CIDs (the live
        // local-green/CI-red split behind flow_coauthors' solo-CID golden).
        assert_eq!(
            normalize_git_timestamp("2026-08-15T12:00:00+00:00"),
            "2026-08-15T12:00:00Z"
        );
        assert_eq!(
            normalize_git_timestamp("2026-08-15T12:00:00Z"),
            "2026-08-15T12:00:00Z"
        );
    }

    #[test]
    fn a_non_utc_offset_is_converted_to_the_instant_not_the_spelling() {
        // The author's own offset is provenance about their clock, but the ADDRESS must be
        // offset-independent: same instant, same bytes, same CID.
        assert_eq!(
            normalize_git_timestamp("2026-08-15T14:00:00+02:00"),
            "2026-08-15T12:00:00Z"
        );
    }

    #[test]
    fn an_unparseable_timestamp_passes_through_verbatim() {
        // A strange date is still provenance; refusing it would drop the record entirely.
        assert_eq!(normalize_git_timestamp("not-a-date"), "not-a-date");
        assert_eq!(normalize_git_timestamp(""), "");
    }
}
