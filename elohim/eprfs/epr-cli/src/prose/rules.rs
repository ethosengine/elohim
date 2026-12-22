//! Prose-rule atoms: strict loading, validation, content addresses and compilation.
//!
//! A rule atom is one JSON file under [`PROSE_RULES_DIR`] (the shared contract:
//! `genesis/local-dev/prose-checker/CONTRACT.md`). Unknown keys refuse; each kind's own keys are
//! required and the other kinds' keys refused. An atom's CID is the frame recipe
//! ([`crate::frames::atom_cid`]), so a finding's `ruleRef` names exactly the bytes that produced
//! it. Phrases are folded at load by the frame ontology's [`Folder`], the same fold the text gets.
//!
//! A directory that is absent or holds no atom loads as an empty set with a note: there is
//! nothing to check, which is said, never an error. A `rare-word` rule whose frequency list is
//! absent, malformed or not the bytes its `frequency_ref.cid` names is skipped with the reason;
//! a CID of [`PENDING_CID`] skips only the comparison. A `style-benchmark` rule whose benchmark
//! cannot be used is skipped the same way, and its CID is always compared.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use cid::Cid;
use eprfs_core::BlobCid;
use serde::Deserialize;
use serde_json::Value;

use super::extract::fold_phrase;
use super::style::{load_benchmark, Benchmark, Limits, Lists, MARKS};
use crate::frames::{atom_cid, Folder};

/// Where the rule atoms live, relative to the repository root.
pub const PROSE_RULES_DIR: &str = "elohim/sdk/schemas/v1/prose-rules";
/// The atom schema beside the atoms — not a rule.
pub const SCHEMA_FILE: &str = "prose-rule.schema.json";
/// A `frequency_ref.cid` that is not yet pinned: the list is read without a comparison.
pub const PENDING_CID: &str = "PENDING-ORCHESTRATOR";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RuleKind {
    Substitution,
    TermNeedsGloss,
    RareWord,
    SentenceShape,
    StyleBenchmark,
}

impl RuleKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Substitution => "substitution",
            Self::TermNeedsGloss => "term-needs-gloss",
            Self::RareWord => "rare-word",
            Self::SentenceShape => "sentence-shape",
            Self::StyleBenchmark => "style-benchmark",
        }
    }
}

/// One rule atom, exactly as the contract states it; unknown keys refuse.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleAtom {
    pub id: String,
    pub version: u64,
    pub kind: RuleKind,
    pub title: String,
    pub reason_clause: String,
    pub weight: u32,
    pub sources: Vec<RuleSource>,
    pub established_by: String,
    #[serde(default)]
    pub entries: Option<Vec<RuleEntry>>,
    #[serde(default)]
    pub gloss_markers: Option<Vec<String>>,
    #[serde(default)]
    pub frequency_ref: Option<PinnedRef>,
    #[serde(default)]
    pub floor_permille: Option<u32>,
    #[serde(default)]
    pub min_len: Option<usize>,
    #[serde(default)]
    pub max_sentence_words: Option<usize>,
    #[serde(default)]
    pub max_paragraph_sentences: Option<usize>,
    #[serde(default)]
    pub benchmark_ref: Option<PinnedRef>,
    #[serde(default)]
    pub z: Option<u32>,
    #[serde(default)]
    pub slack_per_1k: Option<u32>,
    #[serde(default)]
    pub min_count: Option<usize>,
    #[serde(default)]
    pub min_words: Option<usize>,
    #[serde(default)]
    pub min_shape_words: Option<usize>,
    #[serde(default)]
    pub min_benchmark_words: Option<usize>,
    #[serde(default)]
    pub function_words: Option<Vec<String>>,
    #[serde(default)]
    pub candour_phrases: Option<Vec<String>>,
    /// How to read what the rule reports, printed once above it.
    #[serde(default)]
    pub note: Option<String>,
    /// Plain names for features, by mark id, function word or pattern. The one optional key of its kind.
    #[serde(default)]
    pub named: Option<BTreeMap<String, String>>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleSource {
    pub name: String,
    pub licence: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleEntry {
    pub phrase: String,
    pub suggest: Vec<String>,
    /// The phrase can usually be dropped rather than replaced. Absent reads as `false`.
    #[serde(default)]
    pub omit: bool,
    /// A gloss someone has reviewed, which text output may then show. Glosses only.
    #[serde(default)]
    pub reviewed: Option<bool>,
}

/// A data file a rule reads: its path in the repository and the CID its bytes must have.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PinnedRef {
    pub path: String,
    pub cid: String,
}

/// Why the rule atoms could not be read. The checker reports nothing rather than guess.
#[derive(Debug, thiserror::Error)]
pub enum RuleError {
    #[error("cannot read {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path} is not a valid prose-rule atom: {message}")]
    Invalid { path: PathBuf, message: String },
    #[error("two prose-rule atoms carry id `{0}`")]
    DuplicateId(String),
}

/// A phrase entry folded for matching.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phrase {
    pub phrase: String,
    pub folded: String,
    pub suggest: Vec<String>,
    pub omit: bool,
    /// Its suggestion is a reviewed gloss.
    pub reviewed: bool,
}

/// A rule ready to check: its kind-specific data, compiled.
#[derive(Debug, Clone, PartialEq)]
pub enum Compiled {
    Substitution {
        entries: Vec<Phrase>,
    },
    Gloss {
        entries: Vec<Phrase>,
        markers: Vec<String>,
    },
    Rare {
        /// Shared: a profile applied per document clones the rule, never the list.
        words: Arc<HashMap<String, u32>>,
        floor: u32,
        min_len: usize,
    },
    Shape {
        max_words: usize,
        max_sentences: usize,
    },
    /// Judged per document ([`super::style::judge`]), never per sentence.
    Style {
        benchmark: Arc<Benchmark>,
        benchmark_cid: String,
        lists: Arc<Lists>,
        limits: Limits,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct LoadedRule {
    pub atom: RuleAtom,
    pub cid: Cid,
    pub compiled: Compiled,
}

/// A rule that loaded but cannot run here, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    pub rule_id: String,
    pub version: u64,
    pub reason: String,
}

/// Every rule under one directory, in file-name order.
#[derive(Debug, Clone, Default)]
pub struct RuleSet {
    pub dir: PathBuf,
    pub rules: Vec<LoadedRule>,
    pub skipped: Vec<Skipped>,
    /// Set when the directory held nothing to run (absent, or no atom).
    pub note: Option<String>,
    /// Folded words a profile exempts: never reported as rare.
    pub allowed: BTreeSet<String>,
}

fn invalid(path: &Path, message: impl Into<String>) -> RuleError {
    RuleError::Invalid {
        path: path.to_path_buf(),
        message: message.into(),
    }
}

fn require<T: Copy>(value: Option<T>, key: &str) -> Result<T, String> {
    value.ok_or_else(|| format!("`{key}` is required for this kind"))
}

/// The constraints the contract states beyond the shape serde enforces.
pub fn validate_atom(atom: &RuleAtom) -> Result<(), String> {
    let id_ok = atom.id.strip_prefix("prose-").is_some_and(|rest| {
        !rest.is_empty()
            && rest
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    });
    if !id_ok {
        return Err(format!("`id` `{}` must match ^prose-[a-z0-9-]+$", atom.id));
    }
    if atom.version < 1 {
        return Err("`version` must be at least 1".into());
    }
    if !(1..=10).contains(&atom.weight) {
        return Err(format!("`weight` {} must lie in 1..10", atom.weight));
    }
    for (key, value) in [
        ("title", &atom.title),
        ("reason_clause", &atom.reason_clause),
        ("established_by", &atom.established_by),
    ] {
        if value.trim().is_empty() {
            return Err(format!("`{key}` must not be empty"));
        }
    }
    for source in &atom.sources {
        if source.name.trim().is_empty() || source.licence.trim().is_empty() {
            return Err("every source needs a `name` and a `licence`".into());
        }
    }
    let present = [
        ("entries", atom.entries.is_some()),
        ("gloss_markers", atom.gloss_markers.is_some()),
        ("frequency_ref", atom.frequency_ref.is_some()),
        ("floor_permille", atom.floor_permille.is_some()),
        ("min_len", atom.min_len.is_some()),
        ("max_sentence_words", atom.max_sentence_words.is_some()),
        (
            "max_paragraph_sentences",
            atom.max_paragraph_sentences.is_some(),
        ),
        ("benchmark_ref", atom.benchmark_ref.is_some()),
        ("z", atom.z.is_some()),
        ("slack_per_1k", atom.slack_per_1k.is_some()),
        ("min_count", atom.min_count.is_some()),
        ("min_words", atom.min_words.is_some()),
        ("min_shape_words", atom.min_shape_words.is_some()),
        ("min_benchmark_words", atom.min_benchmark_words.is_some()),
        ("function_words", atom.function_words.is_some()),
        ("candour_phrases", atom.candour_phrases.is_some()),
        ("note", atom.note.is_some()),
    ];
    if atom.named.is_some() && atom.kind != RuleKind::StyleBenchmark {
        return Err(format!(
            "`named` does not belong to a `{}` rule",
            atom.kind.name()
        ));
    }
    let allowed: &[&str] = match atom.kind {
        RuleKind::Substitution => &["entries"],
        RuleKind::TermNeedsGloss => &["entries", "gloss_markers"],
        RuleKind::RareWord => &["frequency_ref", "floor_permille", "min_len"],
        RuleKind::SentenceShape => &["max_sentence_words", "max_paragraph_sentences"],
        RuleKind::StyleBenchmark => &[
            "benchmark_ref",
            "z",
            "slack_per_1k",
            "min_count",
            "min_words",
            "min_shape_words",
            "min_benchmark_words",
            "function_words",
            "candour_phrases",
            "note",
        ],
    };
    for (key, is_present) in present {
        if is_present && !allowed.contains(&key) {
            return Err(format!(
                "`{key}` does not belong to a `{}` rule",
                atom.kind.name()
            ));
        }
        if !is_present && allowed.contains(&key) {
            return Err(format!(
                "`{key}` is required for a `{}` rule",
                atom.kind.name()
            ));
        }
    }
    if let Some(entries) = &atom.entries {
        if entries.is_empty() {
            return Err("`entries` needs at least one entry".into());
        }
        let mut seen = BTreeSet::new();
        for entry in entries {
            let phrase = &entry.phrase;
            if phrase.trim().is_empty() || phrase.trim() != phrase {
                return Err(format!(
                    "phrase `{phrase}` must be non-empty with no outer whitespace"
                ));
            }
            if phrase.chars().any(char::is_uppercase) {
                return Err(format!("phrase `{phrase}` must be lowercase"));
            }
            if !seen.insert(phrase.as_str()) {
                return Err(format!("phrase `{phrase}` is listed twice"));
            }
            if atom.kind == RuleKind::TermNeedsGloss && entry.omit {
                return Err(format!("term `{phrase}` cannot be `omit: true`"));
            }
            if atom.kind != RuleKind::TermNeedsGloss && entry.reviewed.is_some() {
                return Err(format!(
                    "phrase `{phrase}` cannot be `reviewed`: only a term's gloss is"
                ));
            }
        }
    }
    if let Some(markers) = &atom.gloss_markers {
        if markers.is_empty() || markers.iter().any(String::is_empty) {
            return Err("`gloss_markers` needs at least one non-empty marker".into());
        }
    }
    match atom.kind {
        RuleKind::RareWord => {
            let floor = require(atom.floor_permille, "floor_permille")?;
            if !(1..=9000).contains(&floor) {
                return Err(format!("`floor_permille` {floor} must lie in 1..9000"));
            }
            if require(atom.min_len, "min_len")? < 1 {
                return Err("`min_len` must be at least 1".into());
            }
            let reference = atom
                .frequency_ref
                .as_ref()
                .ok_or("`frequency_ref` is required")?;
            if reference.path.trim().is_empty() || reference.cid.trim().is_empty() {
                return Err("`frequency_ref` needs a `path` and a `cid`".into());
            }
        }
        RuleKind::SentenceShape => {
            if require(atom.max_sentence_words, "max_sentence_words")? < 1
                || require(atom.max_paragraph_sentences, "max_paragraph_sentences")? < 1
            {
                return Err("sentence-shape limits must be at least 1".into());
            }
        }
        RuleKind::StyleBenchmark => validate_style(atom)?,
        RuleKind::Substitution | RuleKind::TermNeedsGloss => {}
    }
    Ok(())
}

/// The longest function-word list a style-benchmark rule may carry.
const MAX_FUNCTION_WORDS: usize = 150;

fn validate_style(atom: &RuleAtom) -> Result<(), String> {
    if require(atom.z, "z")? > 100 || require(atom.slack_per_1k, "slack_per_1k")? > 1000 {
        return Err("`z` must lie in 0..100 and `slack_per_1k` in 0..1000".into());
    }
    if atom.note.as_ref().is_some_and(|n| n.trim().is_empty()) {
        return Err("`note` is empty".into());
    }
    for (key, value) in [
        ("min_count", atom.min_count),
        ("min_words", atom.min_words),
        ("min_shape_words", atom.min_shape_words),
        ("min_benchmark_words", atom.min_benchmark_words),
    ] {
        if require(value, key)? < 1 {
            return Err(format!("`{key}` must be at least 1"));
        }
    }
    let words = atom
        .function_words
        .as_ref()
        .ok_or("`function_words` is required")?;
    if words.is_empty() || words.len() > MAX_FUNCTION_WORDS {
        return Err(format!(
            "`function_words` holds {} words; it needs 1 to {MAX_FUNCTION_WORDS}",
            words.len()
        ));
    }
    let mut seen = BTreeSet::new();
    for word in words {
        let shape_ok = word.starts_with(|c: char| c.is_ascii_lowercase())
            && word.bytes().all(|b| b.is_ascii_lowercase() || b == b'\'');
        if !shape_ok || MARKS.iter().any(|(id, _)| id == word) {
            return Err(format!(
                "function word `{word}` must be lowercase a-z and apostrophe, and no mark's id"
            ));
        }
        if !seen.insert(word) {
            return Err(format!("function word `{word}` is listed twice"));
        }
    }
    let phrases = atom.candour_phrases.iter().flatten();
    let mut seen_phrases = BTreeSet::new();
    for phrase in phrases {
        let words_ok = phrase.split(' ').all(|word| {
            word.starts_with(|c: char| c.is_ascii_lowercase())
                && word
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b == b'\'' || b == b'-')
        });
        if !words_ok || !seen_phrases.insert(phrase) {
            return Err(format!(
                "candour phrase `{phrase}` must be lowercase words with one space between them, \
                 listed once"
            ));
        }
    }
    for (feature, name) in atom.named.iter().flatten() {
        let known = MARKS.iter().any(|(id, _)| id == feature);
        if !known && !seen.contains(feature) && !feature.contains(' ') {
            return Err(format!(
                "`named` key `{feature}` is neither a measured mark, a function word nor a word shape"
            ));
        }
        if name.trim().is_empty() {
            return Err(format!("`named` gives `{feature}` an empty name"));
        }
    }
    let reference = atom
        .benchmark_ref
        .as_ref()
        .ok_or("`benchmark_ref` is required")?;
    if reference.path.trim().is_empty() || reference.cid.trim().is_empty() {
        return Err("`benchmark_ref` needs a `path` and a `cid`".into());
    }
    Ok(())
}

/// Parse one atom strictly, validate it and mint its CID (the frame recipe).
pub fn load_atom(path: &Path) -> Result<(RuleAtom, Cid), RuleError> {
    let raw = fs::read_to_string(path).map_err(|source| RuleError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let raw: Value = serde_json::from_str(&raw).map_err(|e| invalid(path, e.to_string()))?;
    let atom: RuleAtom =
        serde_json::from_value(raw.clone()).map_err(|e| invalid(path, e.to_string()))?;
    validate_atom(&atom).map_err(|m| invalid(path, m))?;
    let cid = atom_cid(&raw).map_err(|m| invalid(path, m))?;
    Ok((atom, cid))
}

fn fold_entries(entries: &[RuleEntry], folder: &Folder) -> Vec<Phrase> {
    entries
        .iter()
        .map(|entry| Phrase {
            phrase: entry.phrase.clone(),
            folded: fold_phrase(&entry.phrase, folder),
            suggest: entry.suggest.clone(),
            omit: entry.omit,
            reviewed: entry.reviewed.unwrap_or(false),
        })
        .collect()
}

/// Read a `word<TAB>zipf_permille` list, refusing any malformed line.
pub fn parse_frequency_list(text: &str) -> Result<HashMap<String, u32>, String> {
    let mut words = HashMap::new();
    for (idx, line) in text.lines().enumerate() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let parsed = line.split_once('\t').and_then(|(word, value)| {
            let value: u32 = value.trim().parse().ok()?;
            (!word.is_empty()).then(|| (word.to_lowercase(), value))
        });
        let Some((word, value)) = parsed else {
            return Err(format!(
                "line {} is not `word<TAB>zipf_permille`: `{line}`",
                idx + 1
            ));
        };
        let slot = words.entry(word).or_insert(0);
        *slot = (*slot).max(value);
    }
    Ok(words)
}

/// The frequency list a rare-word rule names, or why it cannot be used.
fn frequency_list(repo_root: &Path, reference: &PinnedRef) -> Result<HashMap<String, u32>, String> {
    let path = repo_root.join(&reference.path);
    let bytes = fs::read(&path)
        .map_err(|error| format!("frequency list {} unreadable: {error}", reference.path))?;
    if reference.cid != PENDING_CID {
        let actual = BlobCid::compute_bytes(&bytes).to_string();
        if actual != reference.cid {
            return Err(format!(
                "frequency list {} is {actual}, not the pinned {}",
                reference.path, reference.cid
            ));
        }
    }
    let text = String::from_utf8(bytes)
        .map_err(|_| format!("frequency list {} is not UTF-8", reference.path))?;
    parse_frequency_list(&text).map_err(|e| format!("frequency list {}: {e}", reference.path))
}

/// A style-benchmark rule compiled against its benchmark, or why that cannot be used.
fn compile_style(repo_root: &Path, atom: &RuleAtom) -> Result<Compiled, String> {
    let reference = atom
        .benchmark_ref
        .as_ref()
        .ok_or("`benchmark_ref` is required")?;
    let lists = lists_of(atom);
    let benchmark = load_benchmark(repo_root, &reference.path, &reference.cid, &lists)?;
    Ok(Compiled::Style {
        benchmark: Arc::new(benchmark),
        benchmark_cid: reference.cid.clone(),
        lists: Arc::new(lists),
        limits: Limits {
            z: atom.z.unwrap_or_default(),
            slack_per_1k: atom.slack_per_1k.unwrap_or_default(),
            min_count: atom.min_count.unwrap_or_default(),
            min_words: atom.min_words.unwrap_or_default(),
            min_shape_words: atom.min_shape_words.unwrap_or_default(),
            min_benchmark_words: atom.min_benchmark_words.unwrap_or_default(),
            named: atom.named.clone().unwrap_or_default(),
            allowed: BTreeSet::new(),
        },
    })
}

fn lists_of(atom: &RuleAtom) -> Lists {
    Lists::new(
        atom.function_words.iter().flatten().cloned().collect(),
        &atom.candour_phrases.iter().flatten().cloned().collect(),
    )
}

/// The word lists of the first style-benchmark rule under `dir`, whether or not its benchmark
/// can be used (`examples/prose_benchmark.rs` builds that benchmark). Empty when no such rule is there.
pub fn style_lists(dir: &Path) -> Result<Lists, RuleError> {
    for path in atom_paths(dir)?.unwrap_or_default() {
        let (atom, _) = load_atom(&path)?;
        if atom.kind == RuleKind::StyleBenchmark {
            return Ok(lists_of(&atom));
        }
    }
    Ok(Lists::default())
}

/// The atom files under `dir` in file-name order, or `None` when it does not exist.
pub(crate) fn atom_paths(dir: &Path) -> Result<Option<Vec<PathBuf>>, RuleError> {
    let io = |source| RuleError::Io {
        path: dir.to_path_buf(),
        source,
    };
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => return Err(io(source)),
    };
    let mut paths = Vec::new();
    for entry in entries {
        let path = entry.map_err(io)?.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if path.is_file() && name.ends_with(".json") && !name.ends_with(".schema.json") {
            paths.push(path);
        }
    }
    paths.sort();
    Ok(Some(paths))
}

impl RuleSet {
    /// Every atom under `dir` (a `*.json` file other than a `*.schema.json`, such as
    /// [`SCHEMA_FILE`]), in file-name order; subdirectories (the profiles) are not atoms.
    /// `repo_root` resolves a rare-word rule's frequency list and a style rule's benchmark.
    pub(crate) fn load(repo_root: &Path, dir: &Path, folder: &Folder) -> Result<Self, RuleError> {
        let mut set = Self {
            dir: dir.to_path_buf(),
            ..Self::default()
        };
        let Some(paths) = atom_paths(dir)? else {
            set.note = Some(format!(
                "no prose rules: {} does not exist, so nothing is checked",
                dir.display()
            ));
            return Ok(set);
        };
        let mut ids = BTreeSet::new();
        for path in paths {
            let (atom, cid) = load_atom(&path)?;
            if !ids.insert(atom.id.clone()) {
                return Err(RuleError::DuplicateId(atom.id));
            }
            let compiled = match atom.kind {
                RuleKind::Substitution => Compiled::Substitution {
                    entries: fold_entries(atom.entries.as_deref().unwrap_or_default(), folder),
                },
                RuleKind::TermNeedsGloss => Compiled::Gloss {
                    entries: fold_entries(atom.entries.as_deref().unwrap_or_default(), folder),
                    markers: atom
                        .gloss_markers
                        .iter()
                        .flatten()
                        .map(|m| fold_marker(m, folder))
                        .collect(),
                },
                RuleKind::RareWord => {
                    let reference = atom
                        .frequency_ref
                        .as_ref()
                        .ok_or_else(|| invalid(&path, "`frequency_ref` is required"))?;
                    match frequency_list(repo_root, reference) {
                        Ok(words) => Compiled::Rare {
                            words: Arc::new(words),
                            floor: atom.floor_permille.unwrap_or_default(),
                            min_len: atom.min_len.unwrap_or_default(),
                        },
                        Err(reason) => {
                            set.skipped.push(Skipped {
                                rule_id: atom.id.clone(),
                                version: atom.version,
                                reason,
                            });
                            continue;
                        }
                    }
                }
                RuleKind::SentenceShape => Compiled::Shape {
                    max_words: atom.max_sentence_words.unwrap_or_default(),
                    max_sentences: atom.max_paragraph_sentences.unwrap_or_default(),
                },
                RuleKind::StyleBenchmark => match compile_style(repo_root, &atom) {
                    Ok(compiled) => compiled,
                    Err(reason) => {
                        set.skipped.push(Skipped {
                            rule_id: atom.id.clone(),
                            version: atom.version,
                            reason,
                        });
                        continue;
                    }
                },
            };
            set.rules.push(LoadedRule {
                atom,
                cid,
                compiled,
            });
        }
        if ids.is_empty() {
            set.note = Some(format!(
                "no prose rules: {} holds no rule atom, so nothing is checked",
                dir.display()
            ));
        }
        Ok(set)
    }

    /// The folded words every substitution and term-needs-gloss rule lists (each word of each
    /// phrase), and the words the profile allows: a rare-word rule leaves them to the rule that
    /// already names them (one word is never counted twice) or to the profile that exempts them.
    pub fn listed_words(&self) -> BTreeSet<String> {
        let mut words = self.allowed.clone();
        for rule in &self.rules {
            let (Compiled::Gloss { entries, .. } | Compiled::Substitution { entries }) =
                &rule.compiled
            else {
                continue;
            };
            for entry in entries {
                words.extend(entry.folded.split(' ').map(str::to_string));
            }
        }
        words
    }
}

/// A gloss marker folded like text, keeping its outer spaces (they are part of the marker).
fn fold_marker(marker: &str, folder: &Folder) -> String {
    let lead = if marker.starts_with(char::is_whitespace) {
        " "
    } else {
        ""
    };
    let trail = if marker.ends_with(char::is_whitespace) {
        " "
    } else {
        ""
    };
    format!("{lead}{}{trail}", fold_phrase(marker, folder))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prose::tests_support::folder;
    use serde_json::json;
    use tempfile::TempDir;

    fn atom(extra: Value) -> Value {
        let mut base = json!({
            "id": "prose-test",
            "version": 1,
            "kind": "substitution",
            "title": "Test",
            "reason_clause": "plain words read faster",
            "weight": 2,
            "sources": [{"name": "test", "licence": "MIT", "url": ""}],
            "established_by": "test",
            "entries": [{"phrase": "in order to", "suggest": ["to"], "omit": false}]
        });
        if let (Value::Object(base), Value::Object(extra)) = (&mut base, extra) {
            for (k, v) in extra {
                if v.is_null() {
                    base.remove(&k);
                } else {
                    base.insert(k, v);
                }
            }
        }
        base
    }

    fn parse(raw: Value) -> Result<RuleAtom, String> {
        let atom: RuleAtom = serde_json::from_value(raw).map_err(|e| e.to_string())?;
        validate_atom(&atom).map(|()| atom)
    }

    #[test]
    fn a_valid_substitution_atom_loads() {
        parse(atom(json!({}))).unwrap();
    }

    #[test]
    fn unknown_and_foreign_keys_refuse() {
        assert!(parse(atom(json!({"extra": 1})))
            .unwrap_err()
            .contains("unknown field"));
        assert!(parse(atom(json!({"min_len": 7})))
            .unwrap_err()
            .contains("does not belong"));
        assert!(parse(atom(json!({"entries": null})))
            .unwrap_err()
            .contains("required"));
        assert!(parse(atom(json!({"kind": "rare-word", "entries": null})))
            .unwrap_err()
            .contains("required"));
    }

    #[test]
    fn contract_constraints_refuse() {
        for (edit, want) in [
            (json!({"id": "plain"}), "must match"),
            (json!({"id": "prose-Upper"}), "must match"),
            (json!({"weight": 0}), "weight"),
            (json!({"weight": 11}), "weight"),
            (json!({"version": 0}), "version"),
            (json!({"title": " "}), "title"),
            (
                json!({"entries": [{"phrase": "In order", "suggest": []}]}),
                "lowercase",
            ),
            (
                json!({"entries": [{"phrase": "a", "suggest": []}, {"phrase": "a", "suggest": []}]}),
                "twice",
            ),
            (
                json!({"kind": "term-needs-gloss", "gloss_markers": [" is "],
                       "entries": [{"phrase": "x", "suggest": [], "omit": true}]}),
                "omit",
            ),
            (
                json!({"entries": [{"phrase": "x", "suggest": ["y"], "reviewed": true}]}),
                "cannot be `reviewed`",
            ),
            (
                json!({"kind": "sentence-shape", "entries": null,
                       "max_sentence_words": 0, "max_paragraph_sentences": 5}),
                "at least 1",
            ),
        ] {
            let err = parse(atom(edit.clone())).unwrap_err();
            assert!(err.contains(want), "{edit}: {err}");
        }
    }

    #[test]
    fn absent_or_empty_directory_loads_empty_with_a_note() {
        let dir = TempDir::new().unwrap();
        let missing = dir.path().join("nope");
        let set = RuleSet::load(dir.path(), &missing, &folder()).unwrap();
        assert!(set.rules.is_empty());
        assert!(set.note.unwrap().contains("does not exist"));
        let set = RuleSet::load(dir.path(), dir.path(), &folder()).unwrap();
        assert!(set.note.unwrap().contains("holds no rule atom"));
    }

    #[test]
    fn rare_word_frequency_list_is_checked_against_its_cid() {
        let dir = TempDir::new().unwrap();
        let list = "common\t5000\nordinary\t4000\n";
        fs::write(dir.path().join("freq.tsv"), list).unwrap();
        let good = BlobCid::compute_bytes(list.as_bytes()).to_string();
        let write = |cid: &str, file: &str| {
            let raw = atom(json!({
                "id": "prose-rare", "kind": "rare-word", "entries": null,
                "frequency_ref": {"path": file, "cid": cid},
                "floor_permille": 3300, "min_len": 7
            }));
            fs::write(dir.path().join("prose-rare.json"), raw.to_string()).unwrap();
            RuleSet::load(dir.path(), dir.path(), &folder()).unwrap()
        };
        let set = write(&good, "freq.tsv");
        assert_eq!(set.rules.len(), 1);
        assert!(set.skipped.is_empty());
        let set = write(PENDING_CID, "freq.tsv");
        assert_eq!(set.rules.len(), 1);
        let set = write("bafkr4iwrong", "freq.tsv");
        assert!(set.rules.is_empty());
        assert!(set.skipped[0].reason.contains("not the pinned"));
        let set = write(PENDING_CID, "absent.tsv");
        assert!(set.skipped[0].reason.contains("unreadable"));
        assert!(parse_frequency_list("word 12\n").is_err());
        assert_eq!(parse_frequency_list("# c\nWord\t12\n").unwrap()["word"], 12);
    }

    #[test]
    fn a_style_benchmark_that_is_not_the_pinned_one_never_judges() {
        let source = crate::prose::tests_support::fixture_dir();
        let dir = TempDir::new().unwrap();
        let raw: Value = serde_json::from_str(
            &fs::read_to_string(source.join("prose-style-benchmark.json")).unwrap(),
        )
        .unwrap();
        let benchmark =
            fs::read_to_string(source.join("benchmarks/prose-benchmark-fixture.json")).unwrap();
        let load = |text: &str, pin: Option<&str>, words: Option<Value>| {
            fs::write(dir.path().join("bench.txt"), text).unwrap();
            let mut raw = raw.clone();
            let actual = BlobCid::compute_bytes(text.as_bytes()).to_string();
            raw["benchmark_ref"] = json!({"path": "bench.txt", "cid": pin.unwrap_or(&actual)});
            if let Some(words) = words {
                raw["function_words"] = words;
            }
            fs::write(dir.path().join("prose-style.json"), raw.to_string()).unwrap();
            RuleSet::load(dir.path(), dir.path(), &folder()).unwrap()
        };
        assert_eq!(load(&benchmark, None, None).rules.len(), 1);
        for (set, want) in [
            (
                load(&benchmark, Some("bafkr4iwrong"), None),
                "not the pinned",
            ),
            (
                load(&benchmark, None, Some(json!(["the"]))),
                "other word lists",
            ),
            (
                load(
                    &benchmark.replace("fingerprint@2", "fingerprint@0"),
                    None,
                    None,
                ),
                "was built with",
            ),
            (load("{}", None, None), "missing field"),
        ] {
            assert!(set.rules.is_empty(), "{want}");
            assert!(set.skipped[0].reason.contains(want), "{:?}", set.skipped);
        }
    }

    #[test]
    fn a_style_atom_keeps_its_constraints() {
        let source = crate::prose::tests_support::fixture_dir();
        let raw: Value = serde_json::from_str(
            &fs::read_to_string(source.join("prose-style-benchmark.json")).unwrap(),
        )
        .unwrap();
        for (key, value, want) in [
            ("z", json!(101), "`z`"),
            ("z", json!(1.5), "invalid type"),
            ("note", json!(" "), "`note`"),
            ("candour_phrases", json!(["To be"]), "candour phrase"),
            ("candour_phrases", json!(["a", "a"]), "candour phrase"),
            ("function_words", json!(["colon"]), "no mark's id"),
            ("min_words", json!(0), "min_words"),
            ("function_words", json!(["The"]), "lowercase"),
            ("function_words", json!(["the", "the"]), "twice"),
            ("named", json!({"emdash": "x"}), "neither a measured mark"),
            ("entries", json!([]), "does not belong"),
        ] {
            let mut edited = raw.clone();
            edited[key] = value;
            let err = parse(edited).unwrap_err();
            assert!(err.contains(want), "{key}: {err}");
        }
        assert!(parse(atom(json!({"named": {}})))
            .unwrap_err()
            .contains("does not belong"));
    }

    #[test]
    fn duplicate_ids_and_invalid_atoms_refuse_the_set() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("a.json"), atom(json!({})).to_string()).unwrap();
        fs::write(dir.path().join("b.json"), atom(json!({})).to_string()).unwrap();
        assert!(matches!(
            RuleSet::load(dir.path(), dir.path(), &folder()),
            Err(RuleError::DuplicateId(_))
        ));
        fs::write(dir.path().join("b.json"), "{").unwrap();
        assert!(matches!(
            RuleSet::load(dir.path(), dir.path(), &folder()),
            Err(RuleError::Invalid { .. })
        ));
    }
}
