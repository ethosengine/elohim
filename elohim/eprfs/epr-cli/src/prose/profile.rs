//! Style profiles: a kind of writing as a composition of rule atoms, never a built-in.
//!
//! A profile atom is one JSON file under `<rules dir>/`[`PROFILES_DIR`] (the shared contract's
//! "Profiles" section, `genesis/local-dev/prose-checker/CONTRACT.md`). It names the rule atoms
//! that run for one audience, each by `id@version`, and per rule may turn it `off`, override its
//! `weight`, override its kind's numeric `params`, or `allow` phrases the profile exempts. A
//! profile may `extends` another (`id@version`): the base resolves first, then this profile's
//! rows replace the base's row for the same rule id. A rule the resolved profile does not name
//! does not run. Strict keys; the CID is the frame recipe ([`crate::frames::atom_cid`]), the same
//! as a rule atom's, so a report names exactly the composition that produced it.
//!
//! The engine knows no audience by name. Which profile applies is chosen, most specific first:
//! `--profile <id>` on the command line, then `prose-profile: <id>` in the document's
//! frontmatter, then [`DEFAULT_PROFILE`].
//!
//! GAP (marked, not built): the contract's third leg, the nearest `.epr-meta` binding
//! `prose-profile: <id>` above the path. The `.epr-meta` resolver (`eprfs-meta`) carries no such
//! key: its authored schema drops unknown top-level keys, and a `policy:` rule binding to a
//! profile id reads as an unknown policy (an `Ask` verdict) unless the policy registry holds a
//! row for it. Reading the key here would be a second cascade beside the resolver's. It waits
//! for the resolver to carry the binding.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use cid::Cid;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::extract::{fold_phrase, DocKind};
use super::rules::{Compiled, RuleKind, RuleSet};
use crate::frames::{atom_cid, Folder};

/// Where profile atoms live, inside the rules directory.
pub const PROFILES_DIR: &str = "profiles";
/// The profile that applies when nothing more specific selects one.
pub const DEFAULT_PROFILE: &str = "prose-profile-public-plain";
/// The frontmatter key that selects a profile for one document.
pub const FRONTMATTER_KEY: &str = "prose-profile";

/// One row of a profile: what happens to one rule atom.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileRow {
    /// The rule atom, as `id@version`.
    pub rule: String,
    #[serde(default)]
    pub off: bool,
    #[serde(default)]
    pub weight: Option<u32>,
    #[serde(default)]
    pub params: BTreeMap<String, u32>,
    #[serde(default)]
    pub allow: Vec<String>,
}

/// One profile atom file.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileAtom {
    pub id: String,
    pub version: u64,
    pub title: String,
    pub audience: String,
    #[serde(default)]
    pub guide: Option<String>,
    #[serde(default)]
    pub extends: Option<String>,
    pub rules: Vec<ProfileRow>,
    pub established_by: String,
}

/// How the profile for a document was chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SelectedBy {
    Cli,
    Frontmatter,
    Default,
}

impl SelectedBy {
    pub fn name(self) -> &'static str {
        match self {
            Self::Cli => "cli",
            Self::Frontmatter => "frontmatter",
            Self::Default => "default",
        }
    }
}

/// The profile a report names: which composition ran, and how it was chosen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileRef {
    pub id: String,
    pub version: u64,
    #[serde(rename = "ref")]
    pub cid: String,
    pub selected_by: SelectedBy,
}

/// A profile with its `extends` chain applied: one row per rule id.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    pub id: String,
    pub version: u64,
    pub cid: Cid,
    pub rows: BTreeMap<String, (u64, ProfileRow)>,
}

/// Every profile atom under one directory.
#[derive(Debug, Clone, Default)]
pub struct ProfileSet {
    pub dir: PathBuf,
    atoms: BTreeMap<String, (ProfileAtom, Cid)>,
}

/// `id@version`, split. The version is a positive integer.
pub fn split_ref(reference: &str) -> Result<(&str, u64), String> {
    let (id, version) = reference
        .rsplit_once('@')
        .ok_or_else(|| format!("`{reference}` must be `id@version`"))?;
    let version: u64 = version
        .parse()
        .ok()
        .filter(|v| *v >= 1)
        .ok_or_else(|| format!("`{reference}` must end in a version of at least 1"))?;
    if id.is_empty() {
        return Err(format!("`{reference}` names no id"));
    }
    Ok((id, version))
}

/// The constraints the contract states beyond the shape serde enforces.
pub fn validate_profile(atom: &ProfileAtom) -> Result<(), String> {
    let id_ok = atom.id.strip_prefix("prose-profile-").is_some_and(|rest| {
        !rest.is_empty()
            && rest
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    });
    if !id_ok {
        return Err(format!(
            "`id` `{}` must match ^prose-profile-[a-z0-9-]+$",
            atom.id
        ));
    }
    if atom.version < 1 {
        return Err("`version` must be at least 1".into());
    }
    for (key, value) in [
        ("title", &atom.title),
        ("audience", &atom.audience),
        ("established_by", &atom.established_by),
    ] {
        if value.trim().is_empty() {
            return Err(format!("`{key}` must not be empty"));
        }
    }
    if atom.guide.as_deref().is_some_and(|g| g.trim().is_empty()) {
        return Err("`guide`, when present, must not be empty".into());
    }
    if let Some(base) = &atom.extends {
        split_ref(base)?;
    }
    if atom.rules.is_empty() && atom.extends.is_none() {
        return Err("a profile that extends nothing needs at least one rule".into());
    }
    let mut seen = BTreeSet::new();
    for row in &atom.rules {
        let (id, _) = split_ref(&row.rule)?;
        if !seen.insert(id) {
            return Err(format!("rule `{id}` is named twice"));
        }
        if let Some(weight) = row.weight {
            if !(1..=10).contains(&weight) {
                return Err(format!("`{id}`: `weight` {weight} must lie in 1..10"));
            }
        }
        let mut phrases = BTreeSet::new();
        for phrase in &row.allow {
            if phrase.trim().is_empty() || phrase.trim() != phrase {
                return Err(format!(
                    "`{id}`: allowed phrase `{phrase}` must be non-empty with no outer whitespace"
                ));
            }
            if phrase.chars().any(char::is_uppercase) {
                return Err(format!(
                    "`{id}`: allowed phrase `{phrase}` must be lowercase"
                ));
            }
            if !phrases.insert(phrase.as_str()) {
                return Err(format!("`{id}`: allowed phrase `{phrase}` is listed twice"));
            }
        }
    }
    Ok(())
}

/// Read, check and address one profile atom.
pub fn load_profile(path: &Path) -> Result<(ProfileAtom, Cid), String> {
    let at = |m: String| format!("{}: {m}", path.display());
    let raw = fs::read_to_string(path).map_err(|e| at(e.to_string()))?;
    let raw: Value = serde_json::from_str(&raw).map_err(|e| at(e.to_string()))?;
    let atom: ProfileAtom = serde_json::from_value(raw.clone()).map_err(|e| at(e.to_string()))?;
    validate_profile(&atom).map_err(at)?;
    let cid = atom_cid(&raw).map_err(at)?;
    Ok((atom, cid))
}

impl ProfileSet {
    /// Every `*.json` profile atom under `dir` other than a schema. An absent directory is an
    /// empty set: the default profile is then absent, which [`ProfileSet::select`] says.
    pub(crate) fn load(dir: &Path) -> Result<Self, String> {
        let mut set = Self {
            dir: dir.to_path_buf(),
            atoms: BTreeMap::new(),
        };
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(set),
            Err(e) => return Err(format!("cannot read {}: {e}", dir.display())),
        };
        let mut paths: Vec<PathBuf> = entries
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .filter(|path| {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                path.is_file() && name.ends_with(".json") && !name.ends_with(".schema.json")
            })
            .collect();
        paths.sort();
        for path in paths {
            let (atom, cid) = load_profile(&path)?;
            if set.atoms.contains_key(&atom.id) {
                return Err(format!("profile `{}` is defined twice", atom.id));
            }
            set.atoms.insert(atom.id.clone(), (atom, cid));
        }
        Ok(set)
    }

    /// Whether the directory held no profile atom.
    pub fn is_empty(&self) -> bool {
        self.atoms.is_empty()
    }

    /// The profile `id` (optionally pinned `id@version`) with its `extends` chain applied. A
    /// cycle, an absent base or a version that does not match refuses.
    pub fn resolve(&self, reference: &str) -> Result<Resolved, String> {
        let (id, pin) = match reference.rsplit_once('@') {
            Some(_) => {
                let (id, version) = split_ref(reference)?;
                (id, Some(version))
            }
            None => (reference, None),
        };
        self.resolve_chain(id, pin, &mut Vec::new())
    }

    fn resolve_chain(
        &self,
        id: &str,
        pin: Option<u64>,
        path: &mut Vec<String>,
    ) -> Result<Resolved, String> {
        if path.iter().any(|seen| seen == id) {
            path.push(id.to_string());
            return Err(format!("profile `extends` cycle: {}", path.join(" → ")));
        }
        let (atom, cid) = self.atoms.get(id).ok_or_else(|| {
            format!(
                "no profile `{id}` under {} (known: {})",
                self.dir.display(),
                self.known()
            )
        })?;
        if let Some(pin) = pin.filter(|pin| *pin != atom.version) {
            return Err(format!(
                "profile `{id}` is version {}, not the {pin} asked for",
                atom.version
            ));
        }
        path.push(id.to_string());
        let mut rows = match &atom.extends {
            Some(base) => {
                let (base_id, base_version) = split_ref(base)?;
                self.resolve_chain(base_id, Some(base_version), path)?.rows
            }
            None => BTreeMap::new(),
        };
        for row in &atom.rules {
            let (rule_id, version) = split_ref(&row.rule)?;
            rows.insert(rule_id.to_string(), (version, row.clone()));
        }
        path.pop();
        Ok(Resolved {
            id: atom.id.clone(),
            version: atom.version,
            cid: *cid,
            rows,
        })
    }

    fn known(&self) -> String {
        if self.atoms.is_empty() {
            "none".into()
        } else {
            self.atoms.keys().cloned().collect::<Vec<_>>().join(", ")
        }
    }

    /// The profile for one document: `cli`, else its frontmatter, else [`DEFAULT_PROFILE`].
    pub fn select(
        &self,
        cli: Option<&str>,
        text: &str,
        kind: DocKind,
    ) -> Result<(Resolved, SelectedBy), String> {
        if let Some(reference) = cli {
            return Ok((self.resolve(reference)?, SelectedBy::Cli));
        }
        if let Some(reference) = frontmatter_profile(text, kind) {
            return Ok((self.resolve(&reference)?, SelectedBy::Frontmatter));
        }
        Ok((self.resolve(DEFAULT_PROFILE)?, SelectedBy::Default))
    }
}

/// `prose-profile: <id>` in a markdown document's leading `---` block, unquoted.
pub fn frontmatter_profile(text: &str, kind: DocKind) -> Option<String> {
    if kind != DocKind::Markdown {
        return None;
    }
    let body = text.strip_prefix("---\n")?;
    let end = body.find("\n---")?;
    body[..end].lines().find_map(|line| {
        let value = line
            .strip_prefix(FRONTMATTER_KEY)?
            .trim_start()
            .strip_prefix(':')?;
        let value = value.trim().trim_matches(|c| c == '"' || c == '\'');
        (!value.is_empty()).then(|| value.to_string())
    })
}

/// The numeric params a kind accepts, each with its least and greatest value. All are whole
/// numbers: the CID recipe refuses a float in an atom.
fn params_of(kind: RuleKind) -> &'static [(&'static str, u32, u32)] {
    match kind {
        RuleKind::RareWord => &[("floor_permille", 1, 9000), ("min_len", 1, u32::MAX)],
        RuleKind::SentenceShape => &[
            ("max_sentence_words", 1, u32::MAX),
            ("max_paragraph_sentences", 1, u32::MAX),
        ],
        RuleKind::StyleBenchmark => &[
            ("z", 0, 100),
            ("slack_per_1k", 0, 1000),
            ("min_count", 1, u32::MAX),
            ("min_words", 1, u32::MAX),
            ("min_shape_words", 1, u32::MAX),
            ("min_benchmark_words", 1, u32::MAX),
        ],
        RuleKind::Substitution | RuleKind::TermNeedsGloss => &[],
    }
}

fn to_usize(value: u32) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

/// `base` as `profile` composes it: rules it does not name, or turns off, are dropped; weights
/// and params are overridden; allowed phrases leave the rule's entries and are never a rare word.
/// A row naming a rule that is neither loaded nor skipped, or at another version, refuses, as
/// does a param the rule's kind does not take.
pub(crate) fn apply(
    profile: &Resolved,
    base: &RuleSet,
    folder: &Folder,
) -> Result<RuleSet, String> {
    let mut known: BTreeMap<&str, u64> = base
        .rules
        .iter()
        .map(|r| (r.atom.id.as_str(), r.atom.version))
        .collect();
    known.extend(base.skipped.iter().map(|s| (s.rule_id.as_str(), s.version)));
    for (rule_id, (version, row)) in &profile.rows {
        match known.get(rule_id.as_str()) {
            None => {
                return Err(format!(
                    "profile `{}` names rule `{}`, which {} does not hold",
                    profile.id,
                    row.rule,
                    base.dir.display()
                ))
            }
            Some(have) if have != version => {
                return Err(format!(
                    "profile `{}` names `{}`, but the rule atom is version {have}",
                    profile.id, row.rule
                ))
            }
            Some(_) => {}
        }
    }
    let mut set = RuleSet {
        dir: base.dir.clone(),
        rules: Vec::new(),
        skipped: base
            .skipped
            .iter()
            .filter(|s| {
                profile
                    .rows
                    .get(&s.rule_id)
                    .is_some_and(|(_, row)| !row.off)
            })
            .cloned()
            .collect(),
        note: base.note.clone(),
        allowed: BTreeSet::new(),
    };
    for rule in &base.rules {
        let Some((_, row)) = profile.rows.get(&rule.atom.id) else {
            continue;
        };
        if row.off {
            continue;
        }
        let mut rule = rule.clone();
        let accepted = params_of(rule.atom.kind);
        for (key, value) in &row.params {
            let Some((_, least, most)) = accepted.iter().find(|(name, _, _)| name == key) else {
                return Err(format!(
                    "profile `{}`: a `{}` rule takes no param `{key}`",
                    profile.id,
                    rule.atom.kind.name()
                ));
            };
            if value < least || value > most {
                return Err(format!(
                    "profile `{}`: `{key}` {value} must lie in {least}..{most}",
                    profile.id
                ));
            }
        }
        if let Some(weight) = row.weight {
            rule.atom.weight = weight;
        }
        let allowed: BTreeSet<String> = row
            .allow
            .iter()
            .map(|phrase| fold_phrase(phrase, folder))
            .collect();
        let param = |key: &str| row.params.get(key).copied();
        match &mut rule.compiled {
            Compiled::Substitution { entries } | Compiled::Gloss { entries, .. } => {
                entries.retain(|entry| !allowed.contains(&entry.folded));
            }
            Compiled::Rare { floor, min_len, .. } => {
                if let Some(value) = param("floor_permille") {
                    *floor = value;
                }
                if let Some(value) = param("min_len") {
                    *min_len = to_usize(value);
                }
            }
            Compiled::Shape {
                max_words,
                max_sentences,
            } => {
                if !row.allow.is_empty() {
                    return Err(format!(
                        "profile `{}`: a sentence-shape rule has no phrase to allow",
                        profile.id
                    ));
                }
                if let Some(value) = param("max_sentence_words") {
                    *max_words = to_usize(value);
                }
                if let Some(value) = param("max_paragraph_sentences") {
                    *max_sentences = to_usize(value);
                }
            }
            Compiled::Style { limits, .. } => {
                if let Some(value) = param("z") {
                    limits.z = value;
                }
                if let Some(value) = param("slack_per_1k") {
                    limits.slack_per_1k = value;
                }
                for (key, slot) in [
                    ("min_count", &mut limits.min_count),
                    ("min_words", &mut limits.min_words),
                    ("min_shape_words", &mut limits.min_shape_words),
                    ("min_benchmark_words", &mut limits.min_benchmark_words),
                ] {
                    if let Some(value) = param(key) {
                        *slot = to_usize(value);
                    }
                }
                // Features, not words: they exempt nothing from the rare-word rule.
                limits.allowed = row.allow.iter().cloned().collect();
                set.rules.push(rule);
                continue;
            }
        }
        set.allowed.extend(
            allowed
                .iter()
                .flat_map(|p| p.split(' ').map(str::to_string)),
        );
        set.rules.push(rule);
    }
    Ok(set)
}
