//! Findings, per-file reports and the sentence ranking, in the contract's JSON shape and as the
//! human text the CLI prints. Same bytes in, same bytes out: nothing here reads a clock, a path
//! outside the report, or a hash map's iteration order.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{json, Value};

use super::checks::SENTENCE_WORDS;
use super::extract::Document;
use super::profile::ProfileRef;
use super::style::{StyleBlock, StyleFinding};
use crate::frames::short_cid;

/// One finding (contract shape). `start`/`end` are byte offsets in the original file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub rule_id: String,
    pub rule_ref: String,
    pub check: String,
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub text: String,
    pub suggest: Vec<String>,
    /// The rule's own wording for a term that needs explaining. It is a suggestion to check
    /// against the text, never a fact the text states.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggested_gloss: Option<SuggestedGloss>,
    pub weight: u32,
}

/// A listed term's gloss, and whether anyone has reviewed it. Text output shows only a reviewed
/// one: a writer who copies an unreviewed gloss adds a claim the source does not make.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SuggestedGloss {
    pub texts: Vec<String>,
    pub reviewed: bool,
}

/// One of a file's worst sentences: the summed weight of the findings inside it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Worst {
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub score: u32,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileReport {
    pub path: String,
    /// The style profile that composed the rules, and how it was chosen; `null` only when the
    /// rules directory holds no profile atom (every rule then runs as authored).
    pub profile: Option<ProfileRef>,
    pub words: usize,
    /// Sentences outside headings (the long-sentence share's denominator).
    pub sentences: usize,
    /// Headings, counted apart: a heading is not a sentence.
    pub headings: usize,
    /// The document's style against each benchmark rule. Its findings carry weight and belong to
    /// the document, so they rank no sentence and are not in `findings`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub style: Vec<StyleBlock>,
    pub findings: Vec<Finding>,
    pub worst: Vec<Worst>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleRef {
    pub id: String,
    pub version: u64,
    pub kind: String,
    #[serde(rename = "ref")]
    pub cid: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkippedRule {
    pub rule_id: String,
    pub reason: String,
}

/// The whole run: which atoms judged, which were skipped and why, and each file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub version: u32,
    pub ontology_ref: String,
    pub rules: Vec<RuleRef>,
    pub skipped: Vec<SkippedRule>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub net_new: Option<String>,
    pub files: Vec<FileReport>,
}

/// Keep only findings that touch an added line (`[start, end)` byte ranges of the post text).
pub fn only_added(findings: Vec<Finding>, added: &[(usize, usize)]) -> Vec<Finding> {
    findings
        .into_iter()
        .filter(|f| {
            added
                .iter()
                .any(|(start, end)| f.start <= *end && *start < f.end)
        })
        .collect()
}

/// The sentences carrying the most finding weight, worst first (ties by position), at most
/// `top`. A finding counts toward the sentence that contains its whole span, so a
/// paragraph-wide finding ranks no sentence.
pub fn rank(doc: &Document, findings: &[Finding], top: usize) -> Vec<Worst> {
    let mut worst: Vec<Worst> = doc
        .sentences()
        .filter_map(|sentence| {
            let score: u32 = findings
                .iter()
                .filter(|f| f.start >= sentence.start && f.end <= sentence.end)
                .map(|f| f.weight)
                .sum();
            (score > 0).then(|| Worst {
                start: sentence.start,
                end: sentence.end,
                line: doc.line_of(sentence.start),
                score,
                text: doc.excerpt(sentence.start, sentence.end),
            })
        })
        .collect();
    worst.sort_by(|a, b| b.score.cmp(&a.score).then(a.start.cmp(&b.start)));
    worst.truncate(top);
    worst
}

/// One finding in words that are all the policy's: the check, the replacements the rule offers
/// and the rule. The matched text is the document's, so it is not here ([`quoted`]).
fn finding_line(f: &Finding) -> String {
    let suggest = if f.suggest.is_empty() {
        String::new()
    } else {
        format!(" → {}", f.suggest.join(" | "))
    };
    let gloss = match &f.suggested_gloss {
        Some(gloss) if gloss.reviewed => format!(" (reviewed gloss: {})", gloss.texts.join(" | ")),
        _ => String::new(),
    };
    format!("{}{suggest}{gloss} [{}]", f.check, f.rule_id)
}

/// One document-wide finding: the feature, its rate beside the benchmark's, and the lines it is
/// on. The feature is a mark, or words and punctuation from the rule's own list.
fn style_line(f: &StyleFinding, rule_id: &str) -> String {
    let places: Vec<String> = f.instances.iter().map(|i| format!("L{}", i.line)).collect();
    let mean = match f.compared.benchmark_per_1k {
        Some(mean) => format!("mean {}", mean.short()),
        None => "does not list it".to_string(),
    };
    format!(
        "{}: {} per 1,000 words ({} times); benchmark {mean}, highest chunk {}, limit {}; {} \
         [{rule_id}]",
        f.compared.name,
        f.compared.per_1k.short(),
        f.compared.count,
        f.compared.benchmark_max_per_1k.short(),
        f.compared.limit_per_1k.short(),
        places.join(", "),
    )
}

/// The one line for a document with no style finding to show: clean, over only outside the edit,
/// or not judged, which is never reported as clean.
fn quiet(block: &StyleBlock) -> String {
    let left = block.skipped.join("; ");
    if !block.judged {
        return left;
    }
    let mut line = match block.over {
        0 => "within the benchmark".to_string(),
        n => format!("{n} over in the whole document, none added here"),
    };
    if !left.is_empty() {
        line.push_str(&format!(" ({left})"));
    }
    line
}

/// The findings inside one of a file's worst sentences.
fn inside<'a>(file: &'a FileReport, worst: &'a Worst) -> impl Iterator<Item = &'a Finding> {
    file.findings
        .iter()
        .filter(|f| f.start >= worst.start && f.end <= worst.end)
}

/// The short advice block for one file: at most `limit` of its worst sentences, then the
/// document-wide style findings (those the edit added to). Empty when nothing ranks, so a clean
/// edit says nothing.
///
/// It quotes nothing. A hook hands this to an agent, and a document's own words there would read
/// as the hook's: a sentence is its line, its score and its [`finding_line`]s, and a habit is its
/// [`style_line`]. [`quoted`] holds the words.
pub fn advice(file: &FileReport, limit: usize) -> String {
    let shown: Vec<&Worst> = file.worst.iter().take(limit).collect();
    let style: usize = file.style.iter().map(|b| b.findings.len()).sum();
    if shown.is_empty() && style == 0 {
        return String::new();
    }
    let total = file.findings.len() + style;
    let mut out = format!(
        "prose advice: {total} finding{}\n",
        if total == 1 { "" } else { "s" }
    );
    for worst in shown {
        let mut lines: BTreeMap<String, usize> = BTreeMap::new();
        for f in inside(file, worst) {
            *lines.entry(finding_line(f)).or_default() += 1;
        }
        let lines: Vec<String> = lines
            .into_iter()
            .map(|(line, n)| match n {
                1 => line,
                n => format!("{line} \u{d7}{n}"),
            })
            .collect();
        out.push_str(&format!(
            "  L{} score {}: {}\n",
            worst.line,
            worst.score,
            lines.join("; ")
        ));
    }
    for block in file.style.iter().filter(|b| !b.findings.is_empty()) {
        if !block.note.is_empty() {
            out.push_str(&format!("  {}\n", block.note));
        }
        for f in &block.findings {
            out.push_str(&format!("  {}\n", style_line(f, &block.rule_id)));
        }
    }
    out
}

/// What [`advice`] leaves out, for a reader that asks for evidence: the same worst sentences and
/// style findings, with the document's words and each finding's suggestions.
pub fn quoted(file: &FileReport, limit: usize) -> Value {
    let worst: Vec<Value> = file
        .worst
        .iter()
        .take(limit)
        .map(|w| json!({"sentence": w, "findings": inside(file, w).collect::<Vec<_>>()}))
        .collect();
    let style: Vec<Value> = file
        .style
        .iter()
        .filter(|b| !b.findings.is_empty())
        .map(|b| json!({"ruleId": b.rule_id, "findings": b.findings}))
        .collect();
    json!({"worst": worst, "style": style})
}

fn clip(text: &str, chars: usize) -> String {
    if text.chars().count() > chars {
        text.chars().take(chars).collect::<String>() + "…"
    } else {
        text.to_string()
    }
}

impl Report {
    pub fn json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".into())
    }

    /// The human reading: the atoms, then per file its counts and its worst sentences, each with
    /// the findings inside it.
    pub fn text(&self) -> String {
        let mut out = String::new();
        let rules: Vec<String> = self
            .rules
            .iter()
            .map(|r| format!("{}@{} {}", r.id, r.version, short_cid(&r.cid)))
            .collect();
        out.push_str(&format!(
            "rules: {}\n",
            if rules.is_empty() {
                "none".into()
            } else {
                rules.join(" · ")
            }
        ));
        for skipped in &self.skipped {
            out.push_str(&format!(
                "skipped: {} — {}\n",
                skipped.rule_id, skipped.reason
            ));
        }
        if let Some(note) = &self.note {
            out.push_str(&format!("note: {note}\n"));
        }
        let mut noted = std::collections::BTreeSet::new();
        for file in &self.files {
            let long = file
                .findings
                .iter()
                .filter(|f| f.check == SENTENCE_WORDS)
                .count();
            let percent = (long * 100).checked_div(file.sentences).unwrap_or(0);
            let scope = self
                .net_new
                .as_ref()
                .map(|rev| format!(" (net-new against {rev})"))
                .unwrap_or_default();
            out.push_str(&format!(
                "\n{}: {} words, {} sentences (+{} headings), {long} long ({percent}%), {} \
                 findings{scope}\n",
                file.path,
                file.words,
                file.sentences,
                file.headings,
                file.findings.len()
            ));
            out.push_str(&match &file.profile {
                Some(p) => format!(
                    "  profile: {}@{} {} (selected by {})\n",
                    p.id,
                    p.version,
                    short_cid(&p.cid),
                    p.selected_by.name()
                ),
                None => "  profile: none (no profile atom; every rule runs as authored)\n".into(),
            });
            for block in &file.style {
                if block.findings.is_empty() {
                    out.push_str(&format!("  style: {}\n", quiet(block)));
                    continue;
                }
                out.push_str(&format!(
                    "  style against {} ({} words in {} chunk{}): {} over\n",
                    block.benchmark,
                    block.benchmark_words,
                    block.benchmark_chunks,
                    if block.benchmark_chunks == 1 { "" } else { "s" },
                    block.findings.len()
                ));
                // How to read the counts, once in the whole report.
                if !block.note.is_empty() && noted.insert(&block.note) {
                    out.push_str(&format!("     {}\n", block.note));
                }
                if let Some(d) = &block.distance {
                    out.push_str(&format!(
                        "     function-word distance {} (the benchmark's own chunks: {} to {}, \
                         median {}); reported, not judged\n",
                        d.document.places(2),
                        d.chunk_min.places(2),
                        d.chunk_max.places(2),
                        d.chunk_median.places(2),
                    ));
                }
                for f in &block.findings {
                    out.push_str(&format!("     {}\n", style_line(f, &block.rule_id)));
                }
                for reason in &block.skipped {
                    out.push_str(&format!("     {reason}\n"));
                }
            }
            for (n, worst) in file.worst.iter().enumerate() {
                out.push_str(&format!(
                    "  {}. L{} score {}, quoted: \"{}\"\n",
                    n + 1,
                    worst.line,
                    worst.score,
                    clip(&worst.text, 240)
                ));
                for f in inside(file, worst) {
                    out.push_str(&format!("     {}\n", finding_line(f)));
                }
            }
        }
        out
    }
}
