//! `epr prose`: the native prose checker's deterministic floor.
//!
//! Each purpose is a content-addressed rule atom under [`rules::PROSE_RULES_DIR`]; this module
//! reads them, extracts a document's prose ([`extract`]), runs the four check kinds
//! ([`checks`]) and ranks sentences by summed finding weight ([`report`]). The same text under
//! the same atoms and ontology gives the same bytes, in the human reading and in `--json`.
//! Advice only: a finding never changes the exit code.
//!
//! ```text
//! epr prose check <PATH>... [--json] [--net-new REV] [--top N] [--rules DIR] [--root DIR]
//! ```

pub mod checks;
pub mod extract;
pub mod report;
pub mod rules;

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
use report::{FileReport, Report, RuleRef, SkippedRule};
use rules::{RuleSet, PROSE_RULES_DIR};

/// The usage line `epr prose --help` prints.
pub const USAGE: &str = "usage: epr prose check <PATH>... [--json] [--net-new REV] [--top N] \
[--rules DIR] [--root DIR]\n\n\
Checks .md, .feature and .txt prose (a directory is walked) against the prose-rule atoms under \
elohim/sdk/schemas/v1/prose-rules (or --rules DIR) and ranks the worst sentences.\n  \
--json         the report as JSON (contract shape)\n  \
--net-new REV  count only findings on lines added since REV (multiset line delta)\n  \
--top N        worst sentences per file (default 5)\n  \
--rules DIR    read rule atoms from DIR instead\n  \
--root DIR     the repository root (default: discovered from the working directory)\n\
Advice only: findings never change the exit code (2 means the command could not run).";

/// Default number of worst sentences per file.
pub const DEFAULT_TOP: usize = 5;

/// The rule atoms and the fold they are matched under.
pub struct Engine {
    folder: Folder,
    ontology_ref: Cid,
    rules: RuleSet,
}

impl Engine {
    /// The frame ontology under `repo_root` and the rule atoms under `rules_dir`.
    pub fn load(repo_root: &Path, rules_dir: &Path) -> Result<Self, String> {
        let (ontology, ontology_ref) = load_ontology(repo_root).map_err(|e| e.to_string())?;
        let folder = Folder::new(&ontology);
        let rules = RuleSet::load(repo_root, rules_dir, &folder).map_err(|e| e.to_string())?;
        Ok(Self {
            folder,
            ontology_ref,
            rules,
        })
    }

    #[cfg(test)]
    pub(crate) fn from_parts(folder: Folder, ontology_ref: Cid, rules: RuleSet) -> Self {
        Self {
            folder,
            ontology_ref,
            rules,
        }
    }

    pub fn rules(&self) -> &RuleSet {
        &self.rules
    }

    /// Check one document. With `prior`, only findings touching a line `text` adds over it
    /// count (the frame classifier's multiset line delta).
    pub fn check_text(
        &self,
        label: &str,
        text: &str,
        kind: DocKind,
        prior: Option<&str>,
        top: usize,
    ) -> FileReport {
        let doc = Document::parse(text, kind, &self.folder);
        let mut findings = checks::check(&doc, &self.rules);
        if let Some(prior) = prior {
            let (added, _) = line_delta(prior, text);
            let ranges: Vec<(usize, usize)> = added
                .iter()
                .map(|(offset, line)| (*offset, offset + line.len()))
                .collect();
            findings = report::only_added(findings, &ranges);
        }
        let worst = report::rank(&doc, &findings, top);
        FileReport {
            path: label.to_string(),
            words: doc.word_count(),
            sentences: doc.sentences().count(),
            findings,
            worst,
        }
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

struct Args {
    paths: Vec<PathBuf>,
    json: bool,
    net_new: Option<String>,
    top: usize,
    rules: Option<PathBuf>,
    root: Option<PathBuf>,
}

fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut parsed = Args {
        paths: Vec::new(),
        json: false,
        net_new: None,
        top: DEFAULT_TOP,
        rules: None,
        root: None,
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
        reports.push(engine.check_text(&label, &text, kind, prior.as_deref(), args.top));
    }
    let report = engine.report(reports, args.net_new.clone());
    if args.json {
        println!("{}", report.json());
    } else {
        print!("{}", report.text());
    }
    Ok(ExitCode::SUCCESS)
}

/// `epr prose …`.
pub fn run(args: &[String]) -> Result<ExitCode, String> {
    match args.first().map(String::as_str) {
        Some("check") => check(&args[1..]),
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
        RuleSet::load(&repo_root(), &fixture_dir(), &folder()).expect("the fixture atoms load")
    }
}
