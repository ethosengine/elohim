//! `epr way`: read a directory through an authored list of questions.
//!
//! - `show <dir>` answers the Way's questions from records this device already holds.
//! - `check <file>` says whether a `.way.md` file is one, and which of its sources this reader
//!   knows.
//! - `sign <file>` signs a way as this device and keeps it here. A signature is not standing.
//! - `diff <dir>` compares what the directory makes with what this device follows and runs, and
//!   prints the command a person would run. It runs none.
//!
//! Only `sign` writes, and nothing here connects or decides. A reading is computed each time, says what this
//! device can see, and opens to the record behind each line. The fold is
//! [`elohim_epr_rea::way::read`]; `evidence` gathers what it folds.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

use elohim_epr_rea::way::{self, Drift, Reading, Source, Standing, State, Word};
use elohim_epr_rea::{WayDeclaration, WayDocument};

mod evidence;
mod sign;

use crate::printable::misleads;
use evidence::{Gatherer, Scope};

const USAGE: &str = "usage: epr way show <dir> [--way <id|file>] [--json]\n       \
                     epr way check <file.way.md | signed file>\n       \
                     epr way sign <file.way.md>\n       \
                     epr way diff <dir> [--json]\n       \
                     (each takes --root <checkout> and --ledger <checkout>)\n\
                     A reading covers one directory. How far a plan has come, across all it touches: \
                     epr flow stations --sprint --on <plan>";
const WAYS: &str = ".epr-meta/ways";
const SUFFIX: &str = ".way.md";
/// The way read when a directory holds several and the reader names none. A starting place only:
/// the reading names the others.
const FIRST: &str = "common-life";

/// The shape of the JSON a reading is printed in. It moves when a field changes meaning.
const READING_VERSION: u32 = 1;
const FOR_WHOM: &str = "It is for the person reading it, not a statement to pass on.";

type Outcome<T> = Result<T, String>;

#[derive(Default)]
struct Args {
    verb: String,
    target: Option<String>,
    way: Option<String>,
    root: Option<PathBuf>,
    ledger: Option<PathBuf>,
    json: bool,
}

fn parse(raw: &[String]) -> Outcome<Args> {
    let mut args = Args::default();
    let mut rest = raw.iter();
    args.verb = rest.next().ok_or(USAGE)?.clone();
    while let Some(arg) = rest.next() {
        let mut value = || {
            rest.next()
                .cloned()
                .ok_or_else(|| format!("{arg} needs a value\n{USAGE}"))
        };
        match arg.as_str() {
            "--way" => args.way = Some(value()?),
            "--root" => args.root = Some(value()?.into()),
            "--ledger" => args.ledger = Some(value()?.into()),
            "--json" => args.json = true,
            flag if flag.starts_with("--") => {
                return Err(format!("unknown argument {flag}\n{USAGE}"))
            }
            target if args.target.is_none() => args.target = Some(target.into()),
            extra => return Err(format!("unexpected argument {extra}\n{USAGE}")),
        }
    }
    Ok(args)
}

pub fn run(raw: &[String]) -> Outcome<ExitCode> {
    let args = parse(raw)?;
    match args.verb.as_str() {
        "show" => show(&args),
        "check" => check(&args),
        "sign" => sign_way(&args),
        "diff" => diff(&args),
        "help" | "--help" | "-h" => {
            println!("{USAGE}");
            Ok(ExitCode::SUCCESS)
        }
        other => Err(format!("unknown verb {other}\n{USAGE}")),
    }
}

fn root_of(args: &Args) -> Outcome<PathBuf> {
    let root = match &args.root {
        Some(root) => root.clone(),
        None => crate::git::discover_root(Path::new(".")).map_err(|e| e.to_string())?,
    };
    let root = root
        .canonicalize()
        .map_err(|e| format!("{}: {e}", root.display()))?;
    // Changed files are listed from the top, so a root further down would compare nothing.
    if !root.join(".git").exists() {
        return Err(format!("{} is not the top of a checkout", root.display()));
    }
    Ok(root)
}

/// A linked worktree has no ledger of its own, so its main checkout's is read. The reading names
/// the checkout it used.
fn ledger_of(args: &Args, root: &Path) -> Outcome<PathBuf> {
    if let Some(named) = &args.ledger {
        return named
            .canonicalize()
            .map_err(|e| format!("{}: {e}", named.display()));
    }
    crate::flow::plane::store_root(root).map_err(|e| e.to_string())
}

fn scope_of(args: &Args) -> Outcome<Scope> {
    let root = root_of(args)?;
    let ledger = ledger_of(args, &root)?;
    let target = args.target.as_deref().ok_or(USAGE)?;
    // `.` and `..` are said from where the person stands; any other path is the repository's.
    let from_here = args.root.is_none()
        && matches!(
            Path::new(target).components().next(),
            Some(Component::CurDir | Component::ParentDir)
        );
    let named = if from_here {
        PathBuf::from(target)
    } else {
        root.join(target)
    };
    let dir = named.canonicalize().map_err(|e| format!("{target}: {e}"))?;
    let rel = dir
        .strip_prefix(&root)
        .map_err(|_| format!("{target} is outside {}", root.display()))?
        .to_string_lossy()
        .into_owned();
    if !dir.is_dir() {
        return Err(format!(
            "{target} is a file; a way reads a directory, and `epr flow context {target}` reads a \
             file"
        ));
    }
    Ok(Scope { root, ledger, rel })
}

fn load(root: &Path, path: &Path) -> Outcome<WayDocument> {
    let shown = path.strip_prefix(root).unwrap_or(path).to_string_lossy();
    let text = sign::bounded(path, sign::MAX_BYTES)
        .and_then(|bytes| String::from_utf8(bytes).map_err(|e| e.to_string()))
        .map_err(|e| format!("{shown}: {e}"))?;
    document(&shown, &text)
}

fn document(shown: &str, text: &str) -> Outcome<WayDocument> {
    let front = WayDocument::frontmatter(shown, text).map_err(|e| e.to_string())?;
    let declared: WayDeclaration =
        serde_yaml::from_str(front).map_err(|e| format!("{shown}: {e}"))?;
    WayDocument::new(shown, text, declared).map_err(|e| e.to_string())
}

/// The ways one directory holds, by id.
fn ways_in(dir: &Path) -> Vec<String> {
    let mut ids: Vec<String> = std::fs::read_dir(dir.join(WAYS))
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter_map(|name| name.strip_suffix(SUFFIX).map(str::to_string))
        .collect();
    ids.sort();
    ids
}

/// The way to read with, and what else a reader could have chosen.
struct Chosen {
    way: WayDocument,
    /// Ids of the other ways kept here or above.
    others: Vec<String>,
    /// Ways of the same name further up that ask something else.
    eclipsed: Vec<String>,
}

fn choose(scope: &Scope, named: Option<&str>) -> Outcome<Chosen> {
    if let Some(file) = named.filter(|n| n.ends_with(SUFFIX)) {
        let here = Path::new(file);
        let path = if here.is_file() {
            here.canonicalize().map_err(|e| format!("{file}: {e}"))?
        } else {
            scope.root.join(file)
        };
        return Ok(Chosen {
            way: load(&scope.root, &path)?,
            others: Vec::new(),
            eclipsed: Vec::new(),
        });
    }
    let start = scope.root.join(&scope.rel);
    let kept: Vec<(PathBuf, Vec<String>)> = start
        .ancestors()
        .take_while(|dir| dir.starts_with(&scope.root))
        .map(|dir| (dir.join(WAYS), ways_in(dir)))
        .filter(|(_, ids)| !ids.is_empty())
        .collect();
    let id = match (named, kept.first()) {
        (Some(id), _)
            if kept
                .iter()
                .any(|(_, ids)| ids.iter().any(|have| have == id)) =>
        {
            id
        }
        (Some(id), _) => return Err(format!("no way `{id}` in this directory or above it")),
        (None, Some((_, ids))) if ids.iter().any(|have| have == FIRST) => FIRST,
        (None, Some((_, ids))) => &ids[0],
        (None, None) => {
            return Err(format!(
                "no way in this directory or above it ({WAYS}/<id>{SUFFIX})"
            ))
        }
    };
    let mut same_name = kept
        .iter()
        .filter(|(_, ids)| ids.iter().any(|have| have == id))
        .map(|(dir, _)| dir.join(format!("{id}{SUFFIX}")));
    let nearest = same_name.next().ok_or("the way chosen is gone")?;
    let way = load(&scope.root, &nearest)?;
    let eclipsed = same_name
        .filter(|path| std::fs::read_to_string(path).ok().as_deref() != Some(way.text()))
        .map(|path| {
            let path = path.strip_prefix(&scope.root).unwrap_or(&path);
            path.to_string_lossy().into_owned()
        })
        .collect();
    let others: BTreeSet<&String> = kept.iter().flat_map(|(_, ids)| ids).collect();
    let others = others.into_iter().filter(|have| *have != id).cloned();
    Ok(Chosen {
        others: others.collect(),
        way,
        eclipsed,
    })
}

fn show(args: &Args) -> Outcome<ExitCode> {
    let scope = scope_of(args)?;
    let chosen = choose(&scope, args.way.as_deref())?;
    let way = &chosen.way;
    let ledger = scope.ledger.clone();
    let rel = scope.rel.clone();
    let wanted: BTreeSet<Source> = way
        .declaration()
        .questions
        .iter()
        .flat_map(|q| q.from.iter().flatten())
        .filter_map(|name| Source::parse(name))
        .collect();
    let mut gatherer = Gatherer::new(scope);
    let evidence = gatherer.gather(&wanted);
    let reading = way::read(way.declaration(), &evidence).map_err(|e| e.to_string())?;
    if args.json {
        let out = serde_json::json!({
            "readingVersion": READING_VERSION,
            "reader": env!("CARGO_PKG_VERSION"),
            "note": format!("What one device can see in its own records. {FOR_WHOM}"),
            "scope": rel,
            "lookedAt": gatherer.looked_at(),
            // Where things lie on this device, which another device has no reason to share.
            "local": { "ledger": ledger },
            "wayAt": way.path(),
            "otherWays": chosen.others,
            "eclipsed": chosen.eclipsed,
            "reading": reading,
        });
        println!("{}", json_text(&out)?);
    } else {
        print!("{}", render(&rel, &ledger, &chosen, &reading));
    }
    Ok(ExitCode::SUCCESS)
}

/// Record text on one terminal line: a control character could start a line of its own, and a
/// bidirectional one could make a line read as another.
pub fn plain(text: &str) -> String {
    text.chars()
        .map(|c| if misleads(c) { ' ' } else { c })
        .collect()
}

/// JSON whose text cannot steer a terminal either. Such characters stand only inside strings,
/// where their escaped form means the same.
fn json_text(value: &serde_json::Value) -> Outcome<String> {
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c != '\n' && misleads(c) {
            for unit in c.encode_utf16(&mut [0; 2]) {
                let _ = write!(out, "\\u{unit:04x}");
            }
        } else {
            out.push(c);
        }
    }
    Ok(out)
}

/// An error on one line, and the usage beneath it when it asks for that.
pub fn complaint(error: &str) -> String {
    match error.strip_suffix(USAGE) {
        Some(why) => format!("{}\n{USAGE}", plain(why.trim_end())),
        None => plain(error),
    }
}

/// Record text as one run of words, so that no gap in it can pass for the end of a line.
fn words(text: &str) -> String {
    let text = plain(text);
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn state_words(state: State) -> &'static str {
    match state {
        State::Shown => "shown",
        State::Said => "only said",
        State::Contrary => "some of it does not hold",
        State::Open => "open: nobody has answered",
        State::Unread => "unread: this device could not read the record",
        State::NA => "not ours to answer",
    }
}

fn render(scope: &str, ledger: &Path, chosen: &Chosen, reading: &Reading) -> String {
    let mut out = String::new();
    let mut line = |text: String| {
        // Writing to a String cannot fail.
        let _ = writeln!(out, "{}", plain(&text));
    };
    let scope = if scope.is_empty() { "." } else { scope };
    line(format!(
        "{scope}, read with `{}` ({}, {})",
        reading.way,
        chosen.way.path(),
        reading.way_cid
    ));
    for path in &chosen.eclipsed {
        line(format!(
            "A way of the same name further up asks something else: {path}"
        ));
    }
    line(format!(
        "What this device can see in its own records ({}), not what the network holds. {FOR_WHOM}",
        ledger.display()
    ));
    line("A line is the word of whoever wrote it unless it says who vouched for it.".into());
    for answer in &reading.answers {
        line(String::new());
        // The answer's state comes first: nothing a way asks can stand where it stands.
        line(format!(
            "[{}]  {}",
            state_words(answer.state),
            words(&answer.ask)
        ));
        for found in &answer.lines {
            let standing = match found.line.standing {
                Standing::Shown => "shown",
                Standing::Said => "said",
                Standing::Contrary => "NOT HOLDING",
            };
            line(format!("  {standing}: {}", words(&found.line.statement)));
            let mut about = vec![found.source.to_string()];
            if let Word::Tended { by } = &found.word {
                let by: Vec<&str> = by.iter().map(|s| s.as_str()).collect();
                about.push(format!("vouched for by {}", by.join(", ")));
            } else if let Some(author) = &found.line.author {
                about.push(format!("the word of its author, {author}"));
            }
            about.extend(
                found
                    .line
                    .inherited_from
                    .iter()
                    .map(|wider| format!("from {wider}")),
            );
            about.extend(found.line.as_of.iter().map(|at| format!("as of {at}")));
            about.extend(found.line.at.clone());
            about.push(found.line.record.to_string());
            line(format!("      {}", about.join(" · ")));
        }
        for gap in &answer.gaps {
            let kind = if gap.unread { "unread" } else { "open" };
            line(format!("  {kind}: {}: {}", gap.source, words(&gap.reason)));
        }
        if let Some(reason) = &answer.not_ours {
            line(format!("  the way's author says: “{}”", words(reason)));
        }
    }
    if !chosen.others.is_empty() {
        line(String::new());
        line(format!(
            "Other ways to read it, none above another: {} (--way <id>)",
            chosen.others.join(", ")
        ));
    }
    out
}

/// A way named as a file, relative to where the person is or to the checkout.
fn named_file(root: &Path, target: &str) -> PathBuf {
    let here = PathBuf::from(target);
    if here.exists() {
        here.canonicalize().unwrap_or(here)
    } else {
        root.join(target)
    }
}

fn check(args: &Args) -> Outcome<ExitCode> {
    let target = args.target.as_deref().ok_or(USAGE)?;
    let root = root_of(args)?;
    let path = named_file(&root, target);
    if !target.ends_with(SUFFIX) {
        let signed = sign::read(&path)?;
        describe(&signed.way)?;
        println!("{}", plain(&signed_words(&signed)));
        return Ok(ExitCode::SUCCESS);
    }
    let way = load(&root, &path)?;
    describe(&way)?;
    let (signed, refused) = sign::kept_for(&ledger_of(args, &root)?, &way);
    for one in &signed {
        println!("{}", plain(&signed_words(one)));
    }
    for why in &refused {
        println!("  a kept signature does not verify: {}", plain(why));
    }
    if signed.is_empty() {
        println!("  this device keeps no signature over this text");
    }
    Ok(ExitCode::SUCCESS)
}

fn describe(way: &WayDocument) -> Outcome<()> {
    let declared = way.declaration();
    println!(
        "{}: a way with {} questions ({})",
        plain(&declared.id),
        declared.questions.len(),
        declared.identity_cid().map_err(|e| e.to_string())?
    );
    for source in declared.unknown_sources() {
        println!(
            "  {}: this reader does not know this source, so it will read as unread",
            plain(source)
        );
    }
    Ok(())
}

fn signed_words(signed: &sign::Signed) -> String {
    let ours = crate::device_key::resolve_path()
        .ok()
        .and_then(|at| crate::device_key::DeviceKey::load(&at).ok())
        .is_some_and(|key| key.did_key() == signed.device);
    format!(
        "  signed by {} {} ({}), and dated {} by its signer. That says which key spoke; it is not \
         a steward's word, nobody is bound by it, and the collective it names was not checked.",
        if ours {
            "this device's own key"
        } else {
            "a key that is not this device's"
        },
        signed.device,
        signed.cid,
        signed.at.to_rfc3339()
    )
}

fn sign_way(args: &Args) -> Outcome<ExitCode> {
    let target = args.target.as_deref().ok_or(USAGE)?;
    if !target.ends_with(SUFFIX) {
        return Err(format!("{target}: a way's file name ends in {SUFFIX}"));
    }
    let root = root_of(args)?;
    let home = ledger_of(args, &root)?;
    let way = load(&root, &named_file(&root, target))?;
    let place = Path::new(way.path())
        .parent()
        .unwrap_or_else(|| Path::new(""))
        .to_string_lossy();
    let collective = crate::flow::memory::offer::tending_collective(&root, &place)
        .map_err(|e| e.to_string())?
        .reference
        .cid;
    let collective = cid::Cid::try_from(collective.as_str()).map_err(|e| e.to_string())?;
    let at = crate::device_key::resolve_path().map_err(|e| e.to_string())?;
    // `load` and not `open`: signing with a key made this second would name a device nobody knows.
    let key = crate::device_key::DeviceKey::load(&at).map_err(|e| {
        format!(
            "this device has no key it can sign with ({}: {e}). Nothing was signed. If somebody \
             else holds your key, signing waits until they can be reached; the file is unchanged.",
            at.display()
        )
    })?;
    let epr = sign::sign(&way, collective, &key, chrono::Utc::now())?;
    // Read it back the way a stranger would before saying it is signed.
    sign::verify(&epr)?;
    let path = sign::keep(&home, &epr)?;
    let signed = sign::read(&path)?;
    println!(
        "{}: signed and kept on this device",
        plain(&way.declaration().id)
    );
    println!("{}", plain(&signed_words(&signed)));
    println!("  {}", plain(&path.to_string_lossy()));
    Ok(ExitCode::SUCCESS)
}

fn diff(args: &Args) -> Outcome<ExitCode> {
    let scope = scope_of(args)?;
    let rel = scope.rel.clone();
    let mut gatherer = Gatherer::new(scope);
    let makes = gatherer.makes()?;
    let device = gatherer.device()?;
    let mut follows = BTreeMap::new();
    let mut channels = BTreeMap::new();
    for made in &makes {
        if let Some(found) = device.follow_of(made) {
            follows.insert(made.name(), found.observed.clone());
            channels.insert(made.name(), found.channel.clone());
        }
    }
    let names: Vec<String> = makes.iter().map(evidence::Made::name).collect();
    let drift = way::drift(&names, &follows);
    if args.json {
        let out = serde_json::json!({
            "scope": rel, "device": device.manifest.to_string(), "drift": drift,
        });
        println!("{}", json_text(&out)?);
        return Ok(ExitCode::SUCCESS);
    }
    println!(
        "What this device follows of what is made here (its own manifest {}).",
        device.manifest
    );
    if drift.is_empty() {
        println!("No record names anything made here for a device to follow.");
    }
    for item in &drift {
        println!("{}", plain(&drift_words(item, &channels)));
    }
    Ok(ExitCode::SUCCESS)
}

fn drift_words(item: &Drift, channels: &BTreeMap<String, String>) -> String {
    let channel = |name: &str| {
        channels.get(name).cloned().unwrap_or_else(|| {
            if name.starts_with("app:") {
                format!("{}<name>", evidence::APP_CHANNEL)
            } else {
                name.to_string()
            }
        })
    };
    match item {
        Drift::NotFollowed { name } => format!(
            "{name}: not followed. To choose it: epr device follow {}",
            channel(name)
        ),
        Drift::NotObserved { name } => format!(
            "{name}: followed ({}); which version it has is not observed",
            channel(name)
        ),
        Drift::Behind {
            name,
            chosen,
            applied,
        } => format!("{name}: this device chose {chosen} and has {applied}"),
        Drift::Settled { name, applied } => format!("{name}: followed; this device has {applied}"),
    }
}

#[cfg(test)]
mod tests;
