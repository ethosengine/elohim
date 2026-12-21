//! `epr prose`: the native prose checker's deterministic floor.
//!
//! Each purpose is a content-addressed rule atom under [`rules::PROSE_RULES_DIR`]; this module
//! reads them, extracts a document's prose ([`extract`]), runs the four check kinds that name a
//! place in it ([`checks`]), measures its style against a benchmark ([`style`]) and ranks
//! sentences by summed finding weight ([`report`]). The same text under
//! the same atoms and ontology gives the same bytes, in the human reading and in `--json`.
//! Which rules run, and with what weights and limits, is a style profile's composition
//! ([`profile`]): the engine knows no audience by name. Advice only: a finding never changes the
//! exit code.
//!
//! ```text
//! epr prose check <PATH>... [--json] [--net-new REV] [--top N] [--profile ID] [--rules DIR]
//!                            [--root DIR]
//! epr prose advise --path P [--prior-file F | --net-new REV] [--profile ID] [--rules DIR]
//!                           [--root DIR]
//! epr prose fingerprint <PATH>... | --manifest M [--json] [--top N] [--rules DIR] [--root DIR]
//!                       [--benchmark-out FILE --id ID [--note TEXT] [--pin-rule ATOM]]
//! ```
//!
//! `advise` is the hook's form: at most [`ADVICE_LIMIT`] net-new worst sentences of one file as
//! a short block, nothing when the edit adds no finding, and exit 0 whatever happens (a reason
//! it could not run goes to stderr). `fingerprint` measures the pooled style of a sample set;
//! with a manifest of cited samples it writes the benchmark file a rule pins ([`corpus`]).

pub mod checks;
mod corpus;
pub mod extract;
pub mod profile;
pub mod report;
pub mod rules;
pub mod style;

#[cfg(test)]
mod tests;

use std::{
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

use cid::Cid;

use crate::frames::{line_delta, load_ontology, Folder};
use extract::{DocKind, Document};
use profile::{ProfileRef, ProfileSet};
use report::{FileReport, Report, RuleRef, SkippedRule};
use rules::{Compiled, RuleSet, PROSE_RULES_DIR};
use style::{RuleName, StyleBlock};

/// The usage line `epr prose --help` prints.
pub const USAGE: &str = "usage: epr prose check <PATH>... [--json] [--net-new REV] [--top N] \
[--profile ID] [--rules DIR] [--root DIR]\n\n\
Checks .md, .feature and .txt prose (a directory is walked) against the prose-rule atoms under \
elohim/sdk/schemas/v1/prose-rules (or --rules DIR), composed by a style profile, and ranks the \
worst sentences.\n  \
--json         the report as JSON (contract shape)\n  \
--net-new REV  count only findings on lines added since REV (multiset line delta)\n  \
--top N        worst sentences per file (default 5)\n  \
--profile ID   the style profile under <rules>/profiles (default: the document's \
`prose-profile:` frontmatter, else prose-profile-public-plain)\n  \
--rules DIR    read rule atoms from DIR instead\n  \
--root DIR     the repository root (default: discovered from the working directory)\n\
Advice only: findings never change the exit code (2 means the command could not run).\n\n\
usage: epr prose advise --path P [--prior-file F | --net-new REV] [--profile ID] [--rules DIR] \
[--root DIR]\n\n\
For a hook after an edit: prints at most five of P's worst sentences among the findings on \
lines added over F's bytes (a missing F is an empty prior; without F, over REV, default HEAD), \
with their suggestions, and nothing when there are none. Always exits 0.\n\n\
A term that needs explaining is named, not explained: the rule's own gloss is in the JSON of \
`check` as `suggestedGloss`, and in text only once its atom marks it `reviewed`.\n\n\
usage: epr prose fingerprint <PATH>... | --manifest M [--json] [--top N] [--rules DIR] \
[--root DIR] [--benchmark-out FILE --id ID [--note TEXT] [--pin-rule ATOM]]\n\n\
Measures the style of the given files as one sample set: how often they use each sentence mark, \
each kind of emphasis, each function word and each word shape, and how long their sentences run.\n  \
--manifest M       read the samples from M, one JSON object per line (path relative to M, title, \
source, url, licence, sha256, words), refuse one whose bytes are not its sha256, and show the \
sources side by side\n  \
--benchmark-out F  split each source into chunks of about 3,000 words, write the spread of every \
rate over them (numbers and citations, no sample text) to F and print its CID\n  \
--pin-rule ATOM    then write that CID into the rule atom's benchmark_ref\n  \
--top N            word shapes listed in the human reading (default 20)";

/// The most worst sentences `epr prose advise` prints.
pub const ADVICE_LIMIT: usize = 5;

/// Default number of worst sentences per file.
pub const DEFAULT_TOP: usize = 5;

/// The rule atoms and the fold they are matched under.
pub struct Engine {
    folder: Folder,
    ontology_ref: Cid,
    rules: RuleSet,
    profiles: ProfileSet,
}

impl Engine {
    /// The frame ontology under `repo_root`, the rule atoms under `rules_dir` and the profile
    /// atoms under its [`profile::PROFILES_DIR`].
    pub fn load(repo_root: &Path, rules_dir: &Path) -> Result<Self, String> {
        let (ontology, ontology_ref) = load_ontology(repo_root).map_err(|e| e.to_string())?;
        let folder = Folder::new(&ontology);
        let rules = RuleSet::load(repo_root, rules_dir, &folder).map_err(|e| e.to_string())?;
        let profiles = ProfileSet::load(&rules_dir.join(profile::PROFILES_DIR))?;
        Ok(Self {
            folder,
            ontology_ref,
            rules,
            profiles,
        })
    }

    #[cfg(test)]
    pub(crate) fn from_parts(
        folder: Folder,
        ontology_ref: Cid,
        rules: RuleSet,
        profiles: ProfileSet,
    ) -> Self {
        Self {
            folder,
            ontology_ref,
            rules,
            profiles,
        }
    }

    /// The rules one document runs under, and the profile that composed them. With no profile
    /// atom at all, every loaded rule runs as authored and no profile is named.
    fn rules_for(
        &self,
        text: &str,
        kind: DocKind,
        profile: Option<&str>,
    ) -> Result<(RuleSet, Option<ProfileRef>), String> {
        if self.profiles.is_empty() && profile.is_none() {
            return Ok((self.rules.clone(), None));
        }
        let (resolved, selected_by) = self.profiles.select(profile, text, kind)?;
        let rules = profile::apply(&resolved, &self.rules, &self.folder)?;
        let named = ProfileRef {
            id: resolved.id,
            version: resolved.version,
            cid: resolved.cid.to_string(),
            selected_by,
        };
        Ok((rules, Some(named)))
    }

    pub fn rules(&self) -> &RuleSet {
        &self.rules
    }

    /// Check one document under `profile` (else its frontmatter's, else the default). With
    /// `prior`, only findings touching a line `text` adds over it count (the frame classifier's
    /// multiset line delta). A profile that cannot be found or applied refuses.
    pub fn check_text(
        &self,
        label: &str,
        text: &str,
        kind: DocKind,
        prior: Option<&str>,
        top: usize,
        profile: Option<&str>,
    ) -> Result<FileReport, String> {
        let (rules, profile) = self.rules_for(text, kind, profile)?;
        let doc = Document::parse(text, kind, &self.folder);
        let mut findings = checks::check(&doc, &rules);
        let added: Option<Vec<(usize, usize)>> = prior.map(|prior| {
            let (added, _) = line_delta(prior, text);
            added
                .iter()
                .map(|(offset, line)| (*offset, offset + line.len()))
                .collect()
        });
        if let Some(ranges) = &added {
            findings = report::only_added(findings, ranges);
        }
        let style = style_blocks(&doc, &rules, added.as_deref());
        let worst = report::rank(&doc, &findings, top);
        Ok(FileReport {
            path: label.to_string(),
            profile,
            words: doc.word_count(),
            sentences: doc.prose_sentences().count(),
            headings: doc.paragraphs.iter().filter(|p| p.heading).count(),
            style,
            findings,
            worst,
        })
    }

    /// The run's report around its file reports.
    pub fn report(&self, files: Vec<FileReport>, net_new: Option<String>) -> Report {
        Report {
            version: 1,
            ontology_ref: self.ontology_ref.to_string(),
            rules: self
                .rules
                .rules
                .iter()
                .map(|rule| RuleRef {
                    id: rule.atom.id.clone(),
                    version: rule.atom.version,
                    kind: rule.atom.kind.name().to_string(),
                    cid: rule.cid.to_string(),
                })
                .collect(),
            skipped: self
                .rules
                .skipped
                .iter()
                .map(|s| SkippedRule {
                    rule_id: s.rule_id.clone(),
                    reason: s.reason.clone(),
                })
                .collect(),
            note: self.rules.note.clone(),
            net_new,
            files,
        }
    }
}

/// The document judged by every style-benchmark rule in `rules`.
fn style_blocks(
    doc: &Document,
    rules: &RuleSet,
    added: Option<&[(usize, usize)]>,
) -> Vec<StyleBlock> {
    let mut out = Vec::new();
    for rule in &rules.rules {
        let Compiled::Style {
            benchmark,
            benchmark_cid,
            lists,
            limits,
        } = &rule.compiled
        else {
            continue;
        };
        let name = RuleName {
            id: &rule.atom.id,
            cid: rule.cid.to_string(),
            weight: rule.atom.weight,
            note: rule.atom.note.as_deref().unwrap_or(""),
            benchmark_cid,
        };
        out.push(style::judge(doc, &name, benchmark, lists, limits, added));
    }
    out
}

struct Args {
    paths: Vec<PathBuf>,
    json: bool,
    net_new: Option<String>,
    top: usize,
    rules: Option<PathBuf>,
    root: Option<PathBuf>,
    profile: Option<String>,
}

fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut parsed = Args {
        paths: Vec::new(),
        json: false,
        net_new: None,
        top: DEFAULT_TOP,
        rules: None,
        root: None,
        profile: None,
    };
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let mut value = |flag: &str| {
            iter.next()
                .cloned()
                .ok_or_else(|| format!("{flag} needs a value\n{USAGE}"))
        };
        match arg.as_str() {
            "--json" => parsed.json = true,
            "--net-new" => parsed.net_new = Some(value("--net-new")?),
            "--top" => {
                let raw = value("--top")?;
                parsed.top = raw
                    .parse()
                    .map_err(|_| format!("--top expects a number, not `{raw}`"))?;
            }
            "--rules" => parsed.rules = Some(PathBuf::from(value("--rules")?)),
            "--root" => parsed.root = Some(PathBuf::from(value("--root")?)),
            "--profile" => parsed.profile = Some(value("--profile")?),
            flag if flag.starts_with("--") => {
                return Err(format!("unknown option `{flag}`\n{USAGE}"));
            }
            path => parsed.paths.push(PathBuf::from(path)),
        }
    }
    if parsed.paths.is_empty() {
        return Err(format!("name at least one path\n{USAGE}"));
    }
    Ok(parsed)
}

/// Every checkable file under `path` (itself when a file), in sorted order.
fn collect(path: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if path.is_dir() {
        let mut entries: Vec<PathBuf> = fs::read_dir(path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .collect();
        entries.sort();
        for entry in entries {
            let name = entry.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name.starts_with('.') || name == "node_modules" || name == "target" {
                continue;
            }
            if entry.is_dir() || DocKind::of(&entry).is_some() {
                collect(&entry, out)?;
            }
        }
        return Ok(());
    }
    if DocKind::of(path).is_none() {
        return Err(format!(
            "{} is not a .md, .feature or .txt file",
            path.display()
        ));
    }
    out.push(path.to_path_buf());
    Ok(())
}

/// `path` relative to `root`, with `/` separators, for a revision lookup.
fn relative(root: &Path, path: &Path) -> Result<String, String> {
    let absolute = path
        .canonicalize()
        .map_err(|e| format!("cannot resolve {}: {e}", path.display()))?;
    let root = root
        .canonicalize()
        .map_err(|e| format!("cannot resolve {}: {e}", root.display()))?;
    let rel = absolute.strip_prefix(&root).map_err(|_| {
        format!(
            "{} lies outside the repository {}",
            path.display(),
            root.display()
        )
    })?;
    Ok(rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/"))
}

fn check(args: &[String]) -> Result<ExitCode, String> {
    if args.iter().any(|a| matches!(a.as_str(), "--help" | "-h")) {
        println!("{USAGE}");
        return Ok(ExitCode::SUCCESS);
    }
    let args = parse_args(args)?;
    let root = match &args.root {
        Some(root) => root.clone(),
        None => {
            let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
            crate::git::discover_root(&cwd).map_err(|e| e.to_string())?
        }
    };
    let rules_dir = args
        .rules
        .clone()
        .unwrap_or_else(|| root.join(PROSE_RULES_DIR));
    let engine = Engine::load(&root, &rules_dir)?;
    let mut files = Vec::new();
    for path in &args.paths {
        collect(path, &mut files)?;
    }
    let mut reports = Vec::new();
    for file in &files {
        let text =
            fs::read_to_string(file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
        let kind = DocKind::of(file).ok_or_else(|| format!("{} has no kind", file.display()))?;
        let prior = match &args.net_new {
            Some(rev) => {
                let rel = relative(&root, file)?;
                Some(crate::git::content_at(&root, rev, &rel).unwrap_or_default())
            }
            None => None,
        };
        let label = file.display().to_string();
        reports.push(engine.check_text(
            &label,
            &text,
            kind,
            prior.as_deref(),
            args.top,
            args.profile.as_deref(),
        )?);
    }
    let report = engine.report(reports, args.net_new.clone());
    if args.json {
        println!("{}", report.json());
    } else {
        print!("{}", report.text());
    }
    Ok(ExitCode::SUCCESS)
}

struct AdviseArgs {
    path: PathBuf,
    prior_file: Option<PathBuf>,
    rev: String,
    rules: Option<PathBuf>,
    root: Option<PathBuf>,
    profile: Option<String>,
}

fn parse_advise(args: &[String]) -> Result<AdviseArgs, String> {
    let (mut path, mut prior_file, mut rev, mut rules, mut root, mut profile) =
        (None, None, None, None, None, None);
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let mut value = |flag: &str| {
            iter.next()
                .cloned()
                .ok_or_else(|| format!("{flag} needs a value"))
        };
        match arg.as_str() {
            "--path" => path = Some(PathBuf::from(value("--path")?)),
            "--prior-file" => prior_file = Some(PathBuf::from(value("--prior-file")?)),
            "--net-new" => rev = Some(value("--net-new")?),
            "--rules" => rules = Some(PathBuf::from(value("--rules")?)),
            "--root" => root = Some(PathBuf::from(value("--root")?)),
            "--profile" => profile = Some(value("--profile")?),
            other => return Err(format!("unknown argument `{other}`")),
        }
    }
    let path = path.ok_or("--path is required")?;
    if prior_file.is_some() && rev.is_some() {
        return Err("give --prior-file or --net-new, not both".into());
    }
    Ok(AdviseArgs {
        path,
        prior_file,
        rev: rev.unwrap_or_else(|| "HEAD".into()),
        rules,
        root,
        profile,
    })
}

/// The advice block for one edited file, or `None` when the file is not prose.
fn advice_for(args: &AdviseArgs) -> Result<Option<String>, String> {
    let Some(kind) = DocKind::of(&args.path) else {
        return Ok(None);
    };
    let root = match &args.root {
        Some(root) => root.clone(),
        None => {
            let dir = args
                .path
                .parent()
                .filter(|d| !d.as_os_str().is_empty())
                .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
            crate::git::discover_root(&dir).map_err(|e| e.to_string())?
        }
    };
    let text = fs::read_to_string(&args.path)
        .map_err(|e| format!("cannot read {}: {e}", args.path.display()))?;
    let prior = match &args.prior_file {
        // A missing prior file is a file the edit created: every line is new.
        Some(file) => fs::read_to_string(file).unwrap_or_default(),
        None => {
            let rel = relative(&root, &args.path)?;
            crate::git::content_at(&root, &args.rev, &rel).unwrap_or_default()
        }
    };
    let rules_dir = args
        .rules
        .clone()
        .unwrap_or_else(|| root.join(PROSE_RULES_DIR));
    let engine = Engine::load(&root, &rules_dir)?;
    let label = args.path.display().to_string();
    let file = engine.check_text(
        &label,
        &text,
        kind,
        Some(&prior),
        ADVICE_LIMIT,
        args.profile.as_deref(),
    )?;
    Ok(Some(report::advice(&file, ADVICE_LIMIT)))
}

/// `epr prose advise`: never fails the caller. Advice goes to stdout, a reason it could not
/// run to stderr, and the exit is 0 either way.
fn advise(args: &[String]) -> ExitCode {
    if args.iter().any(|a| matches!(a.as_str(), "--help" | "-h")) {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match parse_advise(args).and_then(|args| advice_for(&args)) {
        Ok(Some(block)) => print!("{block}"),
        Ok(None) => {}
        Err(error) => eprintln!("epr prose advise: {error}"),
    }
    ExitCode::SUCCESS
}

/// `epr prose …`.
pub fn run(args: &[String]) -> Result<ExitCode, String> {
    match args.first().map(String::as_str) {
        Some("check") => check(&args[1..]),
        Some("advise") => Ok(advise(&args[1..])),
        Some("fingerprint") => corpus::fingerprint(&args[1..]),
        Some("--help" | "-h" | "help") => {
            println!("{USAGE}");
            Ok(ExitCode::SUCCESS)
        }
        Some(other) => Err(format!("unknown verb `{other}`\n{USAGE}")),
        None => Err(USAGE.to_string()),
    }
}

#[cfg(test)]
pub(crate) mod tests_support {
    use std::{collections::BTreeMap, path::PathBuf};

    use super::rules::RuleSet;
    use crate::frames::{Folder, FrameOntology, Normalization, TestimonyExempt};

    /// The fixture atoms' directory (inside this crate).
    pub(crate) fn fixture_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/prose-rules")
    }

    /// The repository root the fixture atoms' frequency path is relative to.
    pub(crate) fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../..")
            .canonicalize()
            .expect("the repository root resolves")
    }

    /// A hermetic fold: lowercase, NFKC, and two confusables (Cyrillic `а`, the en dash).
    pub(crate) fn folder() -> Folder {
        let mut confusables = BTreeMap::new();
        confusables.insert("\u{0430}".to_string(), "a".to_string());
        confusables.insert("\u{2013}".to_string(), "-".to_string());
        Folder::new(&FrameOntology {
            id: "frame-ontology".into(),
            version: 1,
            cites: vec![],
            normalization: Normalization {
                nfkc: true,
                lowercase: true,
                confusables,
            },
            testimony_exempt: TestimonyExempt {
                path_prefixes: vec![],
                frontmatter_key: "testimony".into(),
            },
        })
    }

    pub(crate) fn fixture_rules() -> RuleSet {
        // gate-reads: elohim/eprfs/epr-cli/tests/fixtures/prose-rules
        RuleSet::load(&repo_root(), &fixture_dir(), &folder()).expect("the fixture atoms load")
    }

    pub(crate) fn fixture_profiles() -> super::ProfileSet {
        super::ProfileSet::load(&fixture_dir().join(super::profile::PROFILES_DIR))
            .expect("the fixture profiles load")
    }
}
