//! The prose checker's deterministic floor: a library the governance plane judges through.
//!
//! Each purpose is a content-addressed rule atom under [`rules::PROSE_RULES_DIR`]; this module
//! reads them, extracts a document's prose ([`extract`]), runs the four check kinds that name a
//! place in it ([`checks`]), measures its style against a benchmark ([`style`]) and ranks
//! sentences by summed finding weight ([`report`]). The same text under
//! the same atoms and ontology gives the same bytes.
//! Which rules run, and with what weights and limits, is a style profile's composition
//! ([`profile`]): the engine knows no audience by name.
//!
//! There is no command here. A writing style is a policy, so a directory binds one in its
//! `.epr-meta` through `epr:validator-prose-style` ([`crate::repository_validators`]), which
//! names a profile and answers with [`report::advice`]. Making a benchmark from cited samples is
//! authoring work: [`corpus`], driven by `examples/prose_benchmark.rs`.

pub mod checks;
pub mod corpus;
pub mod extract;
pub mod policy;
pub mod profile;
pub mod report;
pub mod rules;
pub mod style;

#[cfg(test)]
mod tests;

use std::path::Path;

use cid::Cid;

use crate::frames::{line_delta, load_ontology, Folder};
use extract::{DocKind, Document};
use profile::{ProfileRef, ProfileSet};
use report::{FileReport, Report, RuleRef, SkippedRule};
use rules::{Compiled, RuleSet};
use style::{RuleName, StyleBlock};

/// The most worst sentences an advice block names.
pub const ADVICE_LIMIT: usize = 5;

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
            extends: resolved.bases.iter().map(ToString::to_string).collect(),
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
        Ok(self.check_under((&rules, profile), label, text, kind, prior, top))
    }

    /// [`Engine::check_text`] under rules already composed.
    fn check_under(
        &self,
        (rules, profile): (&RuleSet, Option<ProfileRef>),
        label: &str,
        text: &str,
        kind: DocKind,
        prior: Option<&str>,
        top: usize,
    ) -> FileReport {
        let doc = Document::parse(text, kind, &self.folder);
        let mut findings = checks::check(&doc, rules);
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
        let style = style_blocks(&doc, rules, added.as_deref());
        let worst = report::rank(&doc, &findings, top);
        FileReport {
            path: label.to_string(),
            profile,
            words: doc.word_count(),
            sentences: doc.prose_sentences().count(),
            headings: doc.paragraphs.iter().filter(|p| p.heading).count(),
            style,
            findings,
            worst,
        }
    }

    /// The run's report around its file reports.
    pub fn report(&self, files: Vec<FileReport>, net_new: Option<String>) -> Report {
        Report {
            version: 1,
            ontology_ref: self.ontology_ref.to_string(),
            rules: rule_refs(&self.rules),
            skipped: skipped_rules(&self.rules),
            note: self.rules.note.clone(),
            net_new,
            files,
        }
    }
}

/// Every rule of `set` that runs, by id, version and CID.
fn rule_refs(set: &RuleSet) -> Vec<RuleRef> {
    set.rules
        .iter()
        .map(|rule| RuleRef {
            id: rule.atom.id.clone(),
            version: rule.atom.version,
            kind: rule.atom.kind.name().to_string(),
            cid: rule.cid.to_string(),
        })
        .collect()
}

/// Every rule of `set` that could not run here, and why.
fn skipped_rules(set: &RuleSet) -> Vec<SkippedRule> {
    set.skipped
        .iter()
        .map(|s| SkippedRule {
            rule_id: s.rule_id.clone(),
            reason: s.reason.clone(),
        })
        .collect()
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
