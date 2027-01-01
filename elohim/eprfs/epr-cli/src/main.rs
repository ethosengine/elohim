use std::{env, path::PathBuf, process::ExitCode};

use elohim_epr_cli::{
    actor, canon_lift, check, covenant, device, doctor,
    error::{Error, Result},
    explain, flow, git,
    git::{ChangeKind, ChangedPath},
    govern, ready,
    report::{FindingStatus, Report},
    setup,
};

fn main() -> ExitCode {
    // `flow` is its own command family (value-chain projection + walk); it renders its own
    // output rather than a Report, so it is dispatched before the Report-shaped commands.
    let raw: Vec<String> = env::args().skip(1).collect();
    if raw.first().map(String::as_str) == Some("feedback") {
        return match elohim_epr_cli::feedback::run(&raw[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("epr feedback: {error}");
                ExitCode::from(2)
            }
        };
    }
    // `--help` is a QUESTION, not a malformed command. It is answered on stdout with a zero exit
    // at every layer of this CLI, because an agent discovering the surface should not pay a
    // refusal per layer to find out what the layer offers.
    if matches!(
        raw.first().map(String::as_str),
        Some("--help" | "-h" | "help")
    ) {
        println!("{TASKS}");
        #[cfg(not(feature = "peer"))]
        println!("{WITHOUT_PEER}");
        println!("{}", usage());
        return ExitCode::SUCCESS;
    }
    // Before any session or checkout work, like the question above.
    if let Some(usage) = check_usage(&raw) {
        println!("{usage}");
        return ExitCode::SUCCESS;
    }
    // A producer asks the binary being published what its bytes link. This answers before
    // checkout discovery or session setup so staging an epr cannot mutate or depend on this
    // device's state.
    #[cfg(feature = "peer")]
    if raw.first().map(String::as_str) == Some("payload") {
        if raw.get(1).map(String::as_str) == Some("formats")
            && raw.get(2).map(String::as_str) == Some("--json")
            && raw.len() == 3
        {
            println!(
                "{}",
                elohim_epr_cli::payload::PayloadFormat::supported_json()
            );
            return ExitCode::SUCCESS;
        }
        eprintln!("usage: epr payload formats --json");
        return ExitCode::from(2);
    }
    // The same rule for the forms of the files two releases share: an updater asks both releases
    // from an empty environment, so nothing here may need a checkout or a home.
    #[cfg(feature = "peer")]
    if raw.first().map(String::as_str) == Some("state") {
        return elohim_epr_cli::state_forms::run(&raw[1..]);
    }
    // Identity must be answerable outside a worktree: launchers and artifact stores use this
    // before deciding whether the binary may become a committed head.
    if raw.first().map(String::as_str) == Some("bin") {
        std::process::exit(elohim_epr_cli::bin::run(&raw[1..]));
    }
    // `doctor --exercise` runs the C code this release links, in process, before any session or
    // checkout work: a device judges a release it did not build by how this exits, from wherever
    // the bytes are staged, so it must need nothing but itself.
    if raw.len() == 2 && raw[0] == "doctor" && raw[1] == "--exercise" {
        #[cfg(feature = "peer")]
        return elohim_epr_cli::exercise::main();
        #[cfg(not(feature = "peer"))]
        {
            eprintln!("epr doctor --exercise: this epr was built without the `peer` feature");
            return ExitCode::from(2);
        }
    }
    // `lsp` is the editor's stdio endpoint and its daemon: it must answer before any session
    // envelope work, renders its own output, and never lets a missing server fail an edit.
    #[cfg(feature = "lsp")]
    if raw.first().map(String::as_str) == Some("lsp") {
        return match elohim_epr_cli::lsp::run(&raw[1..]) {
            Ok(code) => code,
            Err(error) => {
                eprintln!("epr lsp: {error}");
                ExitCode::from(2)
            }
        };
    }
    if matches!(raw.first().map(String::as_str), Some("--version" | "-V")) {
        println!("{}", govern::evaluator_identity());
        return ExitCode::SUCCESS;
    }
    if raw.first().map(String::as_str) == Some("session") {
        if raw.get(1).map(String::as_str) != Some("id") {
            return match elohim_epr_cli::session_envelope::run(&raw[1..]) {
                Ok(code) => code,
                Err(error) => {
                    eprintln!("epr session: {error}");
                    ExitCode::from(2)
                }
            };
        }
        let identity = elohim_epr_cli::session::resolve();
        if raw.iter().any(|arg| arg == "--json") {
            println!(
                "{}",
                serde_json::to_string(&identity).expect("session identity is serializable")
            );
        } else {
            let source = serde_json::to_value(identity.source).expect("source is serializable");
            println!(
                "session={} runtime={} source={} owner={}",
                identity.session.as_deref().unwrap_or("none"),
                identity.runtime,
                source.as_str().unwrap_or("none"),
                identity
                    .owner_pid
                    .map_or_else(|| "-".into(), |pid| pid.to_string())
            );
        }
        return ExitCode::SUCCESS;
    }
    if env::var_os("EPR_SESSION_LAZY").is_some() {
        if let Err(error) = elohim_epr_cli::session_envelope::open_lazily() {
            eprintln!("epr session: {error}");
            return ExitCode::from(2);
        }
    }
    if raw.first().map(String::as_str) == Some("view") {
        return match elohim_epr_cli::view::run(&raw[1..]) {
            Ok(code) => code,
            Err(error) => {
                if raw.iter().any(|a| a == "--json") {
                    println!(
                        "{}",
                        serde_json::json!({"version": 1, "diagnostics": [error]})
                    );
                } else {
                    eprintln!("epr view: {error}");
                }
                ExitCode::from(2)
            }
        };
    }
    if raw.first().map(String::as_str) == Some("flow") {
        return match flow::run(&raw[1..]) {
            Ok(code) => code,
            Err(error) => {
                eprintln!("epr flow: {error}");
                ExitCode::from(2)
            }
        };
    }
    // `way` reads a directory through an authored list of questions. It renders its own lines.
    if raw.first().map(String::as_str) == Some("way") {
        return match elohim_epr_cli::way::run(&raw[1..]) {
            Ok(code) => code,
            Err(error) => {
                eprintln!("epr way: {}", elohim_epr_cli::way::complaint(&error));
                ExitCode::from(2)
            }
        };
    }
    // `peer` is this device on its person's steward channel: `id`, the long-running `serve`, and
    // `status`. It renders its own lines, not a Report.
    #[cfg(feature = "peer")]
    if raw.first().map(String::as_str) == Some("peer") {
        return match elohim_epr_cli::peer::run(&raw[1..]) {
            Ok(code) => code,
            Err(error) => {
                eprintln!("epr peer: {error}");
                ExitCode::from(error.exit_code())
            }
        };
    }
    // `artifact` records the artifacts this device builds and draws its siblings' (artifact-store
    // design §3); a typed refusal (unrecorded, a fetch gap) exits 3 and the caller proceeds.
    #[cfg(feature = "peer")]
    if raw.first().map(String::as_str) == Some("artifact") {
        return match elohim_epr_cli::artifact::run(&raw[1..]) {
            Ok(code) => code,
            Err(error) => {
                eprintln!("epr artifact: {error}");
                ExitCode::from(2)
            }
        };
    }
    if raw.first().map(String::as_str) == Some("integrate") {
        return match elohim_epr_cli::integrate::run(&raw[1..]) {
            Ok(code) => code,
            Err(error) => {
                eprintln!("epr integrate: {error}");
                ExitCode::from(2)
            }
        };
    }
    // `actor` likewise renders its own payload rather than a Report. Its exit code means "did
    // the command run", never "is there a claim": `current` exits 0 with `claim: null` when a
    // session registered nothing, because "nobody claimed" is an answer and "I could not find
    // out" is an absence, and a caller must be able to tell them apart.
    if raw.first().map(String::as_str) == Some("actor") {
        return match actor::run(&raw[1..]) {
            Ok(code) => code,
            Err(error) => {
                eprintln!("epr actor: {error}");
                ExitCode::from(2)
            }
        };
    }
    // `covenant` is the session covenant's authority half: it renders its own JSON payload. Its
    // exit code means "could the covenant be read", never "was a clause held": a non-zero exit
    // tells every caller to apply the full rule.
    if raw.first().map(String::as_str) == Some("covenant") {
        return match covenant::run(&raw[1..]) {
            Ok(code) => code,
            Err(error) => {
                eprintln!("epr covenant: {error}");
                ExitCode::from(2)
            }
        };
    }
    // `device` is a person's own act on the device that asks to be recognized:
    // it talks to nodes and renders its own lines, not a Report.
    if raw.first().map(String::as_str) == Some("device") {
        return match device::run(&raw[1..]) {
            Ok(code) => code,
            Err(error) => {
                eprintln!("epr device: {error}");
                ExitCode::from(2)
            }
        };
    }
    // `identity` is the steward's own act on the node that holds their key.
    if raw.first().map(String::as_str) == Some("identity") {
        return match elohim_epr_cli::approver::run_identity(&raw[1..]) {
            Ok(code) => code,
            Err(error) => {
                eprintln!("epr identity: {error}");
                ExitCode::from(2)
            }
        };
    }
    // `canon-lift` likewise: it renders a generated artifact set (and a freshness verdict over
    // it), not a Report, so it is dispatched before the Report-shaped commands.
    if raw.first().map(String::as_str) == Some("canon-lift") {
        return match canon_lift::run(&raw[1..]) {
            Ok(code) => code,
            Err(error) => {
                eprintln!("epr canon-lift: {error}");
                ExitCode::from(2)
            }
        };
    }

    // `govern` evaluates ONE prospective write and prints a decision payload,
    // not a Report — so it is dispatched here, before the Report-shaped commands.
    // Its exit code means "did the evaluator run", never "what did it decide":
    // a client must be able to tell a refusal from an absence.
    if raw.first().map(String::as_str) == Some("govern") {
        return match govern_main(&raw[1..]) {
            Ok(value) => {
                println!("{value}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("epr govern: {error}");
                ExitCode::from(2)
            }
        };
    }

    match run() {
        Ok((report, exit_on_not_ready)) => {
            let json = env::args().any(|arg| arg == "--json");
            if json {
                match serde_json::to_string_pretty(&report) {
                    Ok(value) => println!("{value}"),
                    Err(error) => {
                        eprintln!("epr: cannot serialize report: {error}");
                        return ExitCode::from(2);
                    }
                }
            } else {
                print_human(&report);
            }
            if exit_on_not_ready && !report.ready {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(error) => {
            eprintln!("epr: {error}");
            ExitCode::from(2)
        }
    }
}

fn govern_main(args: &[String]) -> Result<String> {
    let (repo, retained) = global_args(args.to_vec())?;
    let start = repo.unwrap_or(env::current_dir().map_err(|source| Error::Read {
        path: PathBuf::from("."),
        source,
    })?);
    let root = git::discover_root(&start)?;
    let value = govern::evaluate(&root, &retained)?;
    serde_json::to_string_pretty(&value)
        .map_err(|error| Error::InvalidArguments(format!("cannot serialize decision: {error}")))
}

fn run() -> Result<(Report, bool)> {
    let (repo, args) = global_args(env::args().skip(1).collect())?;
    let start = repo.unwrap_or(env::current_dir().map_err(|source| Error::Read {
        path: PathBuf::from("."),
        source,
    })?);
    let root = git::discover_root(&start)?;
    let Some(command) = args.first().map(String::as_str) else {
        return Err(Error::InvalidArguments(usage().into()));
    };

    match command {
        "setup" if args.len() == 1 => Ok((setup::run(&root)?, true)),
        "doctor" if args.len() == 1 => Ok((doctor::run(&root)?, true)),
        "explain" if args.len() == 2 => {
            let path = PathBuf::from(&args[1]);
            let path = if path.is_absolute() {
                path
            } else {
                root.join(path)
            };
            Ok((explain::run(&root, &path)?, false))
        }
        "check" => {
            let changes = if args.len() == 1 {
                git::working_tree_changes(&root)?
            } else {
                args[1..]
                    .iter()
                    .map(|path| ChangedPath {
                        path: path.clone(),
                        kind: if root.join(path).exists() {
                            ChangeKind::Modified
                        } else {
                            ChangeKind::Deleted
                        },
                    })
                    .collect()
            };
            Ok((check::run(&root, &changes)?.report, false))
        }
        "ready" => {
            let (target, deep) = ready_args(&args[1..])?;
            let target = target.unwrap_or_else(|| git::default_target(&root));
            let changes = git::changes_against(&root, &target)?;
            Ok((ready::run(&root, &target, &changes, deep)?, true))
        }
        // A command that exists was given arguments it does not take.
        known if COMMANDS.contains(&known) => Err(Error::InvalidArguments(usage().into())),
        other => Err(Error::InvalidArguments(format!(
            "unknown command `{other}`{}\n{}",
            elohim_epr_cli::hint::did_you_mean(other, "epr", &COMMANDS),
            usage()
        ))),
    }
}

/// Every top-level command, as a person types it.
const COMMANDS: [&str; 17] = [
    "setup",
    "doctor",
    "explain",
    "check",
    "govern",
    "ready",
    "flow",
    "actor",
    "canon-lift",
    "device",
    "identity",
    "covenant",
    "peer",
    "artifact",
    "payload",
    "state",
    "lsp",
];

fn global_args(args: Vec<String>) -> Result<(Option<PathBuf>, Vec<String>)> {
    let mut repo = None;
    let mut retained = Vec::new();
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--json" => index += 1,
            "--repo" => {
                let Some(path) = args.get(index + 1) else {
                    return Err(Error::InvalidArguments("--repo needs a path".into()));
                };
                repo = Some(PathBuf::from(path));
                index += 2;
            }
            value => {
                retained.push(value.to_string());
                index += 1;
            }
        }
    }
    Ok((repo, retained))
}

/// The usage of a verb that checks work before a push, when `raw` asks for it. Without this, `check`
/// takes `--help` for a path and reports on that.
fn check_usage(raw: &[String]) -> Option<&'static str> {
    let (command, rest) = raw.split_first()?;
    if !rest.iter().any(|arg| arg == "--help" || arg == "-h") {
        return None;
    }
    match command.as_str() {
        "check" => Some(
            "usage: epr check [PATH...] [--repo PATH] [--json]\n\n  \
             Reports what governance says about the changed files, or about the paths given. \
             Advisory: it exits 0 with findings.",
        ),
        "ready" => Some(
            "usage: epr ready [--target REF] [--deep] [--repo PATH] [--json]\n\n  \
             Checks everything changed since REF: this branch's upstream, or origin/dev without one. \
             --deep also runs the EPRFS tests when the change touches EPRFS. It exits 1 when a \
             finding stops the push.",
        ),
        "doctor" => Some(
            "usage: epr doctor [--repo PATH] [--json]\n       epr doctor --exercise\n\n  \
             Checks that this checkout has what governance needs. It exits 1 when something \
             required is missing. --exercise instead tries the C code this epr links, and needs \
             no checkout.",
        ),
        _ => None,
    }
}

fn ready_args(args: &[String]) -> Result<(Option<String>, bool)> {
    let mut target = None;
    let mut deep = false;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--target" => {
                target = Some(
                    args.get(index + 1)
                        .ok_or_else(|| Error::InvalidArguments("--target needs a ref".into()))?
                        .clone(),
                );
                index += 2;
            }
            "--deep" => {
                deep = true;
                index += 1;
            }
            other => {
                return Err(Error::InvalidArguments(format!(
                    "unknown ready argument `{other}`{}",
                    elohim_epr_cli::hint::did_you_mean(other, "", &["--target", "--deep"])
                )))
            }
        }
    }
    Ok((target, deep))
}

fn print_human(report: &Report) {
    println!(
        "EPR {} — {} [{}]",
        report.command, report.repository, report.scope
    );
    println!("  {}", report.local_agency);
    for finding in &report.findings {
        let marker = match finding.status {
            FindingStatus::Pass => "✓",
            FindingStatus::Info => "·",
            FindingStatus::Warn => "!",
            FindingStatus::Refer => "→",
            FindingStatus::Fail => "✗",
        };
        let reach = if finding.blocks_reach { " [reach]" } else { "" };
        println!("{marker} {}{reach}: {}", finding.code, finding.summary);
        if let Some(path) = &finding.path {
            println!("    path: {path}");
        }
        if let Some(remediation) = &finding.remediation {
            println!("    fix: {remediation}");
        }
    }
    let outcome = match report.command.as_str() {
        "explain" => "EXPLAINED: authority and directory governance resolved for this path",
        "check" if !report.ready => {
            "LOCAL: advisory findings exist; your working tree remains yours"
        }
        _ if report.ready => "READY: governance floor is coherent for requested reach",
        _ => "NOT READY: resolve reach-blocking findings before push",
    };
    println!("{outcome}");
    if report.command == "explain" && !report.data.is_null() {
        if let Ok(value) = serde_json::to_string_pretty(&report.data) {
            println!("{value}");
        }
    }
}

/// What a caller wants to do, and the verb for it. `epr --help` prints it above the full usage,
/// which alone hides the landing, stop and update verbs behind `flow ...` and `device ...` and
/// leaves out `bin`. Refusals print the usage without it.
const TASKS: &str = "\
by task (`...` needs more arguments):
  find your place         epr session id | epr device status | epr flow context <path>
  see who else works      epr flow presence | epr flow stations --sprint
  take and finish work    epr flow claim ... | epr flow fulfill ... | epr flow note ...
  may a landing go ahead  epr flow landing mode | epr flow halts | epr flow landing admit ...
  stop peer landings      epr flow halt --why <line>
  lift a stop (steward)   epr flow unhalt <halt-cid> --why <line>
  update this device      epr device arrive | epr device updates status | epr bin follow --tool epr
  check the peer daemon   epr peer status | epr device supervise --status
  what the steward said   epr covenant show
  check before a push     epr check | epr ready | epr doctor

From change to running release: the skill drive-ci-cd.
";

/// Follows the tasks in a build that lacks some of the verbs they name.
#[cfg(not(feature = "peer"))]
const WITHOUT_PEER: &str = "\
This epr was built without the peer. It cannot run `flow landing`, `flow halt`, `flow halts`,
`flow unhalt`, `peer` or `device updates`.
";

fn usage() -> &'static str {
    "epr session id|open [--model MODEL]|show|close|gc [--json]\n\nusage: epr [--repo PATH] [--json] <setup|doctor [--exercise]|payload formats --json|state <forms --json|compare --candidate PATH --installed PATH [--json]>|explain PATH|check [PATH...]|govern --path REL ...|ready [--target REF] [--deep]|integrate --acceptance CID [--root DIR]|view <declaration> --root DIR [--save STORE] [--json]|feedback <qualify|capacity|measure|reclaim|migrate|policy|record|capture|list|show|group|evidence|triage|propose|link|repair|ingest-genesis> ...|flow ...|way <show|check|diff> ...|actor <claim --as agent:<role>@<model> [--session ID]|current [--session ID]>|canon-lift [--check|--write]|device <ask|redeem|approve> ...|identity <begin|standing> ...|covenant <offer|show|check|record> [--session ID] ...|peer <id|serve|status> ...|artifact <describe|key|put|fetch> ...|lsp <attach|serve|show> ...>"
}
// Early-warning trial, not to be merged: this line only makes the change select eprfs.
