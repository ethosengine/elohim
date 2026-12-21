//! A document's style measured against a benchmark set of good writing.
//!
//! The other rule kinds name a fault in advance. This one names none: it measures how often a
//! document uses each sentence mark, each kind of emphasis and each word-shape pattern, and
//! compares the rates with the same measurements of a sample set someone chose as good writing.
//! A habit nobody has listed yet shows up as a rate far above the benchmark's.
//!
//! A [`Measure`] is one document's occurrences; a [`Fingerprint`] pools any number of them into
//! counts and rates; a [`Benchmark`] is a pinned fingerprint with citations of the samples it
//! came from (`epr prose fingerprint --manifest M --benchmark-out FILE --id ID`), so anyone
//! holding the same samples can rebuild it byte for byte. [`judge`] compares.
//!
//! What is measured is the prose the checks read (masked text is not), without headings. A word
//! shape is a run of two to four tokens in which the rule's function words and the punctuation
//! are kept and every other word is `_` (`not _ but _`); masked text such as inline code ends a
//! run. All comparisons are integer arithmetic on counts, so equal bytes give equal reports.
//! Sentence and paragraph lengths and sentence openings are reported and never judged: length is
//! the sentence-shape rule's, and a top-ten list does not say how rare an unlisted opening is.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

use eprfs_core::BlobCid;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::extract::{DocKind, Document, Paragraph, Sentence};
use crate::frames::atom_cid;

/// The measuring method: a change to what is counted, or how, moves its version, and a benchmark
/// built by another method is refused.
pub const METHOD: &str = "epr-prose-fingerprint@1";
/// A pattern seen fewer times than this in a sample set is left out of its fingerprint.
const PATTERN_FLOOR: usize = 2;
/// The most patterns a fingerprint stores, by frequency.
const PATTERNS_STORED: usize = 4000;
/// How many sentence openings a fingerprint lists.
const OPENINGS: usize = 10;
/// How many over-represented patterns one document reports.
const PATTERNS_REPORTED: usize = 5;
/// How many instances a finding quotes.
const INSTANCES: usize = 3;
/// Characters of context on each side of a quoted mark.
const CONTEXT_CHARS: usize = 32;
/// The longest quotation an instance carries.
const QUOTE_CHARS: usize = 120;

/// The single marks measured, each with the name a report gives it when the rule names none.
/// `em-dash` counts the em dash and the en dash with a space on each side.
pub const MARKS: [(&str, &str); 8] = [
    ("em-dash", "em dashes"),
    ("semicolon", "semicolons"),
    ("colon", "colons inside a sentence"),
    ("parentheses", "parentheses"),
    ("exclamation-mark", "exclamation marks"),
    ("question-mark", "question marks"),
    ("italic", "italic spans"),
    ("bold", "bold spans"),
];

/// Whether a mark exists only in a format that carries emphasis.
fn is_emphasis(mark: &str) -> bool {
    matches!(mark, "italic" | "bold")
}

/// A non-negative decimal with at most three places, held as thousandths.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Milli(pub u64);

/// The largest value a [`Milli`] accepts.
const MILLI_MOST: f64 = 1_000_000.0;

impl Milli {
    /// `num * scale / den`, rounded half up, where `scale` already carries the thousandths.
    fn ratio(num: u64, scale: u64, den: u64) -> Self {
        if den == 0 {
            return Self(0);
        }
        let (num, scale, den) = (u128::from(num), u128::from(scale), u128::from(den));
        let value = (2 * num * scale + den) / (2 * den);
        Self(u64::try_from(value).unwrap_or(u64::MAX))
    }

    fn per_1k(count: usize, words: usize) -> Self {
        Self::ratio(count as u64, 1_000_000, words as u64)
    }

    /// The decimal with one place, as the human reading prints it.
    pub fn short(self) -> String {
        let tenths = self.0.saturating_add(50) / 100;
        format!("{}.{}", tenths / 10, tenths % 10)
    }

    /// A share as a whole percentage.
    fn percent(self) -> u64 {
        self.0.saturating_add(5) / 10
    }
}

impl Serialize for Milli {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_f64(self.0 as f64 / 1000.0)
    }
}

impl<'de> Deserialize<'de> for Milli {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = f64::deserialize(deserializer)?;
        if !(0.0..=MILLI_MOST).contains(&value) {
            return Err(serde::de::Error::custom(format!(
                "{value} must lie in 0..{MILLI_MOST}"
            )));
        }
        let scaled = value * 1000.0;
        if (scaled - scaled.round()).abs() > 1e-6 {
            return Err(serde::de::Error::custom(format!(
                "{value} carries more than three decimal places"
            )));
        }
        Ok(Self(scaled.round() as u64))
    }
}

/// How often something occurs: the count, and its rate per 1,000 words.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rate {
    pub count: usize,
    pub per_1k: Milli,
}

/// Sentence lengths in words.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lengths {
    pub mean: Milli,
    pub median: Milli,
    pub p90: usize,
}

/// One opening word and the share of sentences it opens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Opening {
    pub word: String,
    pub count: usize,
    pub share: Milli,
}

/// The style of a sample set, as counts and rates.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fingerprint {
    /// Words of prose outside headings: every rate's denominator.
    pub words: usize,
    pub sentences: usize,
    pub paragraphs: usize,
    pub sentence_words: Lengths,
    pub paragraph_words_mean: Milli,
    pub paragraph_sentences_mean: Milli,
    /// Words in samples whose format carries emphasis (Markdown): the denominator of the italic
    /// and bold rates. At 0 those two are unmeasured, which is not the same as unused.
    pub emphasis_words: usize,
    /// Every mark of [`MARKS`] by id, zeros included.
    pub marks: BTreeMap<String, Rate>,
    pub openings: Vec<Opening>,
    /// The most frequent word-shape patterns, with their counts.
    pub patterns: BTreeMap<String, usize>,
    /// The most times any pattern left out of `patterns` was seen (at least 1): a document's
    /// pattern the benchmark does not list is compared as if seen this often.
    pub unlisted_pattern_max: usize,
}

/// One text of a benchmark's sample set, cited and never stored: many good samples are not
/// ours to copy. `sha256` names the exact bytes measured, so whoever holds them can check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub title: String,
    pub source: String,
    pub url: String,
    pub licence: String,
    pub sha256: String,
    /// Words of prose measured in it, headings left out.
    pub words: usize,
}

/// A benchmark file: the numbers a style-benchmark rule compares with, how they were measured
/// and what was measured. Checking needs this file alone, never the samples.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Benchmark {
    pub id: String,
    /// The measuring method ([`METHOD`]).
    pub built_with: String,
    pub note: String,
    /// The CID of the function-word list the patterns were shaped with.
    pub function_words_cid: String,
    pub samples: Vec<Sample>,
    pub fingerprint: Fingerprint,
}

impl Benchmark {
    /// The benchmark file's exact text.
    pub fn file_text(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self)
            .map(|text| text + "\n")
            .map_err(|e| e.to_string())
    }
}

/// The CID naming a function-word list (order does not matter).
pub fn function_words_cid(words: &BTreeSet<String>) -> Result<String, String> {
    atom_cid(&serde_json::json!({ "function_words": words })).map(|cid| cid.to_string())
}

type Span = (usize, usize);

/// One document's occurrences: every mark and pattern with where it stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Measure {
    /// The format carries emphasis, so its absence is a choice and not a limit of the file.
    pub emphasis: bool,
    pub sentence_words: Vec<usize>,
    /// Per paragraph: its words and its sentences.
    pub paragraphs: Vec<(usize, usize)>,
    pub openings: BTreeMap<String, usize>,
    pub marks: BTreeMap<&'static str, Vec<Span>>,
    pub patterns: BTreeMap<String, Vec<Span>>,
}

impl Measure {
    pub fn words(&self) -> usize {
        self.sentence_words.iter().sum()
    }

    fn mark(&mut self, id: &'static str, span: Span) {
        self.marks.entry(id).or_default().push(span);
    }
}

/// Measure one document under a function-word list.
pub fn measure(doc: &Document, function_words: &BTreeSet<String>) -> Measure {
    let mut out = Measure {
        emphasis: doc.kind == DocKind::Markdown,
        ..Measure::default()
    };
    for paragraph in doc.paragraphs.iter().filter(|p| !p.heading) {
        sentence_marks(doc, paragraph, &mut out);
        if out.emphasis {
            emphasis(doc, paragraph, &mut out);
        }
        let mut words = 0;
        for sentence in &paragraph.sentences {
            words += sentence.words.len();
            out.sentence_words.push(sentence.words.len());
            if let Some(first) = sentence.words.first() {
                *out.openings
                    .entry(sentence.word(first).to_string())
                    .or_default() += 1;
            }
            patterns(doc, sentence, function_words, &mut out);
        }
        out.paragraphs.push((words, paragraph.sentences.len()));
    }
    for spans in out.marks.values_mut() {
        spans.sort_unstable();
    }
    out
}

fn char_before(text: &str, at: usize) -> Option<char> {
    text[..at].chars().next_back()
}

fn char_at(text: &str, at: usize) -> Option<char> {
    text[at..].chars().next()
}

fn is_space(c: Option<char>) -> bool {
    c.is_none_or(char::is_whitespace)
}

/// An em dash, or an en dash standing between spaces (a range such as `4–6` is not one).
fn is_dash(text: &str, at: usize, c: char) -> bool {
    c == '\u{2014}'
        || (c == '\u{2013}'
            && is_space(char_before(text, at))
            && is_space(char_at(text, at + c.len_utf8())))
}

/// Whether the semicolon at `at` closes an HTML entity (`&nbsp;`).
fn closes_entity(text: &str, at: usize) -> bool {
    let name = text[..at].trim_end_matches(|c: char| c.is_ascii_alphanumeric() || c == '#');
    name.len() < at && name.ends_with('&')
}

/// Whether the colon at `at` stands inside a sentence: space follows it (past any emphasis
/// marker) and the same sentence goes on.
fn colon_inside(text: &str, paragraph: &Paragraph, at: usize) -> bool {
    let after = text[at + 1..].trim_start_matches(['*', '_']);
    is_space(after.chars().next())
        && paragraph
            .sentences
            .iter()
            .find(|s| s.start <= at && at < s.end)
            .is_some_and(|s| s.words.iter().any(|w| w.start > at))
}

fn sentence_marks(doc: &Document, paragraph: &Paragraph, out: &mut Measure) {
    let text = doc.text.as_str();
    let mut open = Vec::new();
    for (offset, c) in text[paragraph.start..paragraph.end].char_indices() {
        let at = paragraph.start + offset;
        if !doc.keep[at] {
            continue;
        }
        let span = (at, at + c.len_utf8());
        match c {
            '\u{2014}' | '\u{2013}' if is_dash(text, at, c) => out.mark("em-dash", span),
            ';' if !closes_entity(text, at) => out.mark("semicolon", span),
            ':' if colon_inside(text, paragraph, at) => out.mark("colon", span),
            '(' => open.push(at),
            ')' => {
                if let Some(from) = open.pop() {
                    out.mark("parentheses", (from, span.1));
                }
            }
            // `![` opens an image, not an exclamation.
            '!' if char_at(text, span.1) != Some('[') => out.mark("exclamation-mark", span),
            '?' => out.mark("question-mark", span),
            _ => {}
        }
    }
}

/// Markdown emphasis spans in one paragraph: `*x*` and `_x_` are italic, `**x**` and `__x__`
/// bold, three marks both.
fn emphasis(doc: &Document, paragraph: &Paragraph, out: &mut Measure) {
    let text = doc.text.as_str();
    let mut open: Vec<(char, usize, usize)> = Vec::new();
    let mut at = paragraph.start;
    while let Some(c) = char_at(&text[..paragraph.end], at) {
        if !matches!(c, '*' | '_') || !doc.keep[at] || char_before(text, at) == Some('\\') {
            at += c.len_utf8();
            continue;
        }
        let run = text[at..paragraph.end]
            .chars()
            .take_while(|next| *next == c)
            .count();
        let end = at + run;
        let (before, after) = (char_before(text, at), char_at(text, end));
        let joins = |near: Option<char>| c == '_' && near.is_some_and(char::is_alphanumeric);
        let can_open = !is_space(after) && !joins(before);
        let can_close = !is_space(before) && !joins(after);
        let mut left = run;
        while let Some((_, len, from)) = open
            .last()
            .copied()
            .filter(|(mark, len, _)| can_close && *mark == c && *len <= left)
        {
            open.pop();
            left -= len;
            if len != 2 {
                out.mark("italic", (from, end));
            }
            if len != 1 {
                out.mark("bold", (from, end));
            }
        }
        if left > 0 && can_open {
            open.push((c, left.min(3), at));
        }
        at = end;
    }
}

/// The punctuation a word-shape pattern keeps.
fn pattern_mark(text: &str, at: usize, c: char) -> Option<&'static str> {
    if is_dash(text, at, c) {
        return Some("\u{2014}");
    }
    Some(match c {
        ',' => ",",
        ';' => ";",
        ':' => ":",
        '.' => ".",
        '!' => "!",
        '?' => "?",
        '(' => "(",
        ')' => ")",
        '\u{2026}' => "\u{2026}",
        _ => return None,
    })
}

/// Any word that is not a function word, and any number.
const ANY: &str = "_";

/// One sentence as pattern tokens; `None` is a break no pattern crosses (masked text).
fn tokens<'a>(
    doc: &Document,
    sentence: &'a Sentence,
    function_words: &BTreeSet<String>,
) -> Vec<Option<(&'a str, Span)>> {
    let text = doc.text.as_str();
    let mut out: Vec<Option<(&str, Span)>> = Vec::new();
    let mut words = sentence.words.iter().peekable();
    let mut at = sentence.start;
    while let Some(c) = char_at(&text[..sentence.end], at) {
        while words.peek().is_some_and(|w| w.start < at) {
            words.next();
        }
        if let Some(word) = words.peek().filter(|w| w.start == at && w.end > at) {
            let folded = sentence.word(word);
            let shape = if function_words.contains(folded) {
                folded
            } else {
                ANY
            };
            out.push(Some((shape, (word.start, word.end))));
            at = word.end;
            continue;
        }
        let next = at + c.len_utf8();
        if !doc.keep[at] {
            if out.last().is_some_and(Option::is_some) {
                out.push(None);
            }
        } else if c.is_alphanumeric() {
            let mut end = next;
            while let Some(d) = char_at(&text[..sentence.end], end) {
                let joins = matches!(d, '.' | ',')
                    && char_at(&text[..sentence.end], end + 1).is_some_and(|n| n.is_ascii_digit());
                if !(d.is_alphanumeric() || joins) {
                    break;
                }
                end += d.len_utf8();
            }
            out.push(Some((ANY, (at, end))));
            at = end;
            continue;
        } else if let Some(mark) = pattern_mark(text, at, c) {
            out.push(Some((mark, (at, next))));
        }
        at = next;
    }
    out
}

fn patterns(
    doc: &Document,
    sentence: &Sentence,
    function_words: &BTreeSet<String>,
    out: &mut Measure,
) {
    if function_words.is_empty() {
        return;
    }
    let tokens = tokens(doc, sentence, function_words);
    for run in tokens.split(Option::is_none) {
        let run: Vec<(&str, Span)> = run.iter().flatten().copied().collect();
        for len in 2..=4 {
            for window in run.windows(len) {
                // A run of plain words is a topic, not a shape.
                if window.iter().all(|(token, _)| *token == ANY) {
                    continue;
                }
                let key: Vec<&str> = window.iter().map(|(token, _)| *token).collect();
                let span = (window[0].1 .0, window[len - 1].1 .1);
                out.patterns.entry(key.join(" ")).or_default().push(span);
            }
        }
    }
}

fn lengths(mut words: Vec<usize>) -> Lengths {
    if words.is_empty() {
        return Lengths::default();
    }
    words.sort_unstable();
    let n = words.len();
    let total: usize = words.iter().sum();
    let middle = words[(n - 1) / 2] + words[n / 2];
    Lengths {
        mean: Milli::ratio(total as u64, 1000, n as u64),
        median: Milli::ratio(middle as u64, 1000, 2),
        // Nearest rank: the smallest length at least nine sentences in ten do not exceed.
        p90: words[(9 * n).div_ceil(10) - 1],
    }
}

impl Fingerprint {
    /// Pool any number of documents' measures.
    pub fn of<'a>(measures: impl Iterator<Item = &'a Measure>) -> Self {
        let measures: Vec<&Measure> = measures.collect();
        let words: usize = measures.iter().map(|m| m.words()).sum();
        let emphasis_words: usize = measures
            .iter()
            .filter(|m| m.emphasis)
            .map(|m| m.words())
            .sum();
        let sentence_words: Vec<usize> = measures
            .iter()
            .flat_map(|m| m.sentence_words.iter().copied())
            .collect();
        let sentences = sentence_words.len();
        let paragraphs: usize = measures.iter().map(|m| m.paragraphs.len()).sum();
        let mut openings: BTreeMap<&str, usize> = BTreeMap::new();
        let mut patterns: BTreeMap<&str, usize> = BTreeMap::new();
        for m in &measures {
            for (word, count) in &m.openings {
                *openings.entry(word).or_default() += count;
            }
            for (pattern, spans) in &m.patterns {
                *patterns.entry(pattern).or_default() += spans.len();
            }
        }
        let mut openings: Vec<(&str, usize)> = openings.into_iter().collect();
        openings.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        openings.truncate(OPENINGS);
        let mut patterns: Vec<(&str, usize)> = patterns.into_iter().collect();
        patterns.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        let stored = patterns
            .iter()
            .take(PATTERNS_STORED)
            .take_while(|(_, count)| *count >= PATTERN_FLOOR)
            .count();
        let unlisted_pattern_max = patterns.get(stored).map_or(1, |(_, count)| *count);
        patterns.truncate(stored);
        Self {
            words,
            sentences,
            paragraphs,
            sentence_words: lengths(sentence_words),
            paragraph_words_mean: Milli::ratio(words as u64, 1000, paragraphs as u64),
            paragraph_sentences_mean: Milli::ratio(sentences as u64, 1000, paragraphs as u64),
            emphasis_words,
            marks: MARKS
                .iter()
                .map(|(id, _)| {
                    let count = measures
                        .iter()
                        .filter_map(|m| m.marks.get(id))
                        .map(Vec::len)
                        .sum();
                    let of = if is_emphasis(id) {
                        emphasis_words
                    } else {
                        words
                    };
                    let per_1k = Milli::per_1k(count, of);
                    (id.to_string(), Rate { count, per_1k })
                })
                .collect(),
            openings: openings
                .into_iter()
                .map(|(word, count)| Opening {
                    word: word.to_string(),
                    count,
                    share: Milli::ratio(count as u64, 1000, sentences as u64),
                })
                .collect(),
            patterns: patterns
                .into_iter()
                .map(|(pattern, count)| (pattern.to_string(), count))
                .collect(),
            unlisted_pattern_max,
        }
    }

    /// The human reading `epr prose fingerprint` prints: the measures, then the `top` patterns.
    pub fn text(&self, top: usize) -> String {
        let mut out = format!(
            "{} words, {} sentences, {} paragraphs (headings left out)\n\
             sentence length in words: mean {}, median {}, p90 {}\n\
             paragraph length: mean {} words, {} sentences\n\
             per 1,000 words:\n",
            self.words,
            self.sentences,
            self.paragraphs,
            self.sentence_words.mean.short(),
            self.sentence_words.median.short(),
            self.sentence_words.p90,
            self.paragraph_words_mean.short(),
            self.paragraph_sentences_mean.short(),
        );
        for (id, name) in MARKS {
            if is_emphasis(id) && self.emphasis_words == 0 {
                out.push_str(&format!("  {name}: not measured (plain text)\n"));
                continue;
            }
            let rate = self.marks.get(id).copied().unwrap_or_default();
            out.push_str(&format!(
                "  {name}: {} ({} times)\n",
                rate.per_1k.short(),
                rate.count
            ));
        }
        let openings: Vec<String> = self
            .openings
            .iter()
            .map(|o| format!("{} {}%", o.word, o.share.percent()))
            .collect();
        out.push_str(&format!("sentences open with: {}\n", openings.join(", ")));
        let mut patterns: Vec<(&String, &usize)> = self.patterns.iter().collect();
        patterns.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        out.push_str(&format!(
            "word shapes kept: {} (the {top} most frequent, per 1,000 words)\n",
            patterns.len()
        ));
        for (pattern, count) in patterns.into_iter().take(top) {
            out.push_str(&format!(
                "  \"{pattern}\": {} ({count} times)\n",
                Milli::per_1k(*count, self.words).short()
            ));
        }
        out
    }
}

/// Fingerprints side by side, one row each: how the sources of a sample set differ.
pub fn side_by_side(rows: &[(String, Fingerprint)]) -> String {
    const COLUMNS: [&str; 8] = [
        "em-dash", "semi", "colon", "parens", "!", "?", "italic", "bold",
    ];
    let mut out = format!("{:>7} {:>6} {:>5} {:>4}", "words", "sent", "mean", "p90");
    for column in COLUMNS {
        out.push_str(&format!(" {column:>7}"));
    }
    out.push_str("  source (marks per 1,000 words)\n");
    for (name, f) in rows {
        out.push_str(&format!(
            "{:>7} {:>6} {:>5} {:>4}",
            f.words,
            f.sentences,
            f.sentence_words.mean.short(),
            f.sentence_words.p90
        ));
        for (id, _) in MARKS {
            let rate = f.marks.get(id).copied().unwrap_or_default();
            let shown = if is_emphasis(id) && f.emphasis_words == 0 {
                "-".to_string()
            } else {
                rate.per_1k.short()
            };
            out.push_str(&format!(" {shown:>7}"));
        }
        out.push_str(&format!("  {name}\n"));
    }
    out
}

/// Read the benchmark a rule names, or say why it cannot be used: absent, not the pinned bytes,
/// malformed, empty, or measured another way than this checker measures.
pub fn load_benchmark(
    repo_root: &Path,
    path: &str,
    cid: &str,
    function_words: &BTreeSet<String>,
) -> Result<Benchmark, String> {
    let bytes = fs::read(repo_root.join(path))
        .map_err(|error| format!("benchmark {path} unreadable: {error}"))?;
    let actual = BlobCid::compute_bytes(&bytes).to_string();
    if actual != cid {
        return Err(format!(
            "benchmark {path} is {actual}, not the pinned {cid}"
        ));
    }
    let benchmark: Benchmark =
        serde_json::from_slice(&bytes).map_err(|error| format!("benchmark {path}: {error}"))?;
    if benchmark.built_with != METHOD {
        return Err(format!(
            "benchmark {path} was built with {}, and this checker measures with {METHOD}; \
             rebuild it with `epr prose fingerprint`",
            benchmark.built_with
        ));
    }
    if benchmark.function_words_cid != function_words_cid(function_words)? {
        return Err(format!(
            "benchmark {path} was built with another function-word list than the rule's; rebuild \
             it with `epr prose fingerprint`"
        ));
    }
    if benchmark.fingerprint.words == 0 {
        return Err(format!("benchmark {path} measured no words"));
    }
    Ok(benchmark)
}

/// A rule's limits: a feature is over when its rate exceeds `benchmark × factor + slack_per_1k`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    pub factor: u32,
    pub slack_per_1k: u32,
    /// Fewer occurrences than this in the document are never reported.
    pub min_count: usize,
    /// A document with fewer words is not judged.
    pub min_words: usize,
    /// Patterns are judged only against a benchmark of at least this many words.
    pub min_benchmark_words: usize,
    /// Plain names for features, by mark id or pattern.
    pub named: BTreeMap<String, String>,
    /// Features a profile exempts.
    pub allowed: BTreeSet<String>,
}

/// One feature of a document beside the benchmark's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Compared {
    pub feature: String,
    pub name: String,
    pub count: usize,
    #[serde(rename = "per1k")]
    pub per_1k: Milli,
    #[serde(rename = "benchmarkPer1k")]
    pub benchmark_per_1k: Milli,
    #[serde(rename = "limitPer1k")]
    pub limit_per_1k: Milli,
}

/// Where a feature stands in the document, quoted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Instance {
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub text: String,
}

/// A feature over its limit. It belongs to the document, never to one sentence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StyleFinding {
    #[serde(flatten)]
    pub compared: Compared,
    pub weight: u32,
    pub instances: Vec<Instance>,
}

/// One document judged by one style-benchmark rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StyleBlock {
    pub rule_id: String,
    pub rule_ref: String,
    pub benchmark: String,
    pub benchmark_ref: String,
    pub benchmark_words: usize,
    pub words: usize,
    pub sentence_words: Lengths,
    pub benchmark_sentence_words: Lengths,
    /// Every single mark beside the benchmark's, over or not.
    pub marks: Vec<Compared>,
    /// What a guard left unjudged, and why.
    pub skipped: Vec<String>,
    pub findings: Vec<StyleFinding>,
}

/// The rule a [`StyleBlock`] names.
pub struct RuleName<'a> {
    pub id: &'a str,
    pub cid: String,
    pub weight: u32,
    pub benchmark_cid: &'a str,
}

/// A document's count and words beside the benchmark's.
struct Comparison<'a> {
    count: usize,
    words: usize,
    base: usize,
    base_words: usize,
    limits: &'a Limits,
}

impl Comparison<'_> {
    /// The two sides of `count/words > base/base_words × factor + slack/1000`, cross-multiplied.
    fn sides(&self) -> (u128, u128) {
        let wide = |n: usize| n as u128;
        let left = wide(self.count) * wide(self.base_words) * 1_000_000;
        let right = wide(self.words)
            * (wide(self.base) * u128::from(self.limits.factor) * 1_000_000
                + u128::from(self.limits.slack_per_1k) * 1000 * wide(self.base_words));
        (left, right)
    }

    fn over(&self) -> bool {
        let (left, right) = self.sides();
        self.count >= self.limits.min_count && left > right
    }

    /// How far over the limit, in thousandths (the ranking of patterns).
    fn excess(&self) -> u128 {
        let (left, right) = self.sides();
        left * 1000 / right.max(1)
    }

    fn compared(&self, feature: &str, name: String) -> Compared {
        let base = Milli::per_1k(self.base, self.base_words);
        let limit = base
            .0
            .saturating_mul(u64::from(self.limits.factor))
            .saturating_add(u64::from(self.limits.slack_per_1k) * 1000);
        Compared {
            feature: feature.to_string(),
            name,
            count: self.count,
            per_1k: Milli::per_1k(self.count, self.words),
            benchmark_per_1k: base,
            limit_per_1k: Milli(limit),
        }
    }
}

/// Up to [`INSTANCES`] quoted spans, each with a little of the text around it.
fn instances(doc: &Document, spans: &[Span]) -> Vec<Instance> {
    spans
        .iter()
        .take(INSTANCES)
        .map(|&(start, end)| {
            let (low, high) = doc
                .paragraphs
                .iter()
                .find(|p| p.start <= start && start < p.end)
                .map_or((start, end), |p| (p.start, p.end.max(end)));
            let from = doc.text[low..start]
                .char_indices()
                .rev()
                .nth(CONTEXT_CHARS - 1)
                .map_or(low, |(i, _)| low + i);
            let to = doc.text[end..high]
                .char_indices()
                .nth(CONTEXT_CHARS)
                .map_or(high, |(i, _)| end + i);
            let quote = doc.excerpt(from, to);
            let (head, cut) = match quote.char_indices().nth(QUOTE_CHARS) {
                Some((end, _)) => (&quote[..end], true),
                None => (quote.as_str(), to < high),
            };
            Instance {
                start,
                end,
                line: doc.line_of(start),
                text: format!(
                    "{}{head}{}",
                    if from > low { "…" } else { "" },
                    if cut { "…" } else { "" }
                ),
            }
        })
        .collect()
}

/// The mark a pattern token repeats, so one habit is not reported twice.
fn mark_of(token: &str) -> Option<&'static str> {
    Some(match token {
        "\u{2014}" => "em-dash",
        ";" => "semicolon",
        ":" => "colon",
        "(" | ")" => "parentheses",
        "!" => "exclamation-mark",
        "?" => "question-mark",
        _ => return None,
    })
}

/// Whether one pattern's tokens stand inside the other's.
fn nested(a: &str, b: &str) -> bool {
    let (a, b) = (format!(" {a} "), format!(" {b} "));
    a.contains(&b) || b.contains(&a)
}

/// Judge one document against a benchmark. With `added` (the byte ranges an edit added), a
/// feature over its limit is reported only when the edit added one of its occurrences, and the
/// instances quoted are those; the rate is always the whole document's.
pub fn judge(
    doc: &Document,
    rule: &RuleName,
    benchmark: &Benchmark,
    function_words: &BTreeSet<String>,
    limits: &Limits,
    added: Option<&[Span]>,
) -> StyleBlock {
    let measured = measure(doc, function_words);
    let base = &benchmark.fingerprint;
    let words = measured.words();
    let compare = |count: usize, base_count: usize, base_words: usize| Comparison {
        count,
        words,
        base: base_count,
        base_words,
        limits,
    };
    let quoted = |spans: &[Span]| -> Vec<Span> {
        match added {
            None => spans.to_vec(),
            Some(added) => spans
                .iter()
                .filter(|(start, end)| added.iter().any(|(s, e)| start <= e && s < end))
                .copied()
                .collect(),
        }
    };
    let named =
        |feature: &str, otherwise: String| limits.named.get(feature).cloned().unwrap_or(otherwise);
    let mut block = StyleBlock {
        rule_id: rule.id.to_string(),
        rule_ref: rule.cid.clone(),
        benchmark: benchmark.id.clone(),
        benchmark_ref: rule.benchmark_cid.to_string(),
        benchmark_words: base.words,
        words,
        sentence_words: lengths(measured.sentence_words.clone()),
        benchmark_sentence_words: base.sentence_words,
        marks: Vec::new(),
        skipped: Vec::new(),
        findings: Vec::new(),
    };
    let judged = words >= limits.min_words;
    if !judged {
        block.skipped.push(format!(
            "not judged: {words} words of prose, under the rule's {}",
            limits.min_words
        ));
    }
    let empty = Vec::new();
    let mut over_marks = BTreeSet::new();
    for (id, label) in MARKS {
        let spans = measured.marks.get(id).unwrap_or(&empty);
        let base_count = base.marks.get(id).map_or(0, |rate| rate.count);
        let base_words = if is_emphasis(id) {
            base.emphasis_words
        } else {
            base.words
        };
        if base_words == 0 {
            continue;
        }
        let comparison = compare(spans.len(), base_count, base_words);
        let compared = comparison.compared(id, named(id, label.to_string()));
        block.marks.push(compared.clone());
        if !judged || limits.allowed.contains(id) || !comparison.over() {
            continue;
        }
        over_marks.insert(id);
        let quoted = quoted(spans);
        if !quoted.is_empty() {
            block.findings.push(StyleFinding {
                compared,
                weight: rule.weight,
                instances: instances(doc, &quoted),
            });
        }
    }
    if !judged {
        return block;
    }
    if base.emphasis_words == 0 {
        block.skipped.push(
            "italics and bold not judged: no benchmark sample's format carries emphasis".into(),
        );
    }
    if base.words < limits.min_benchmark_words {
        block.skipped.push(format!(
            "word shapes not judged: the benchmark holds {} words, under the {} the rule asks for",
            base.words, limits.min_benchmark_words
        ));
        return block;
    }
    let mut over: Vec<(u128, &String, &Vec<Span>, Comparison)> = measured
        .patterns
        .iter()
        .filter(|(pattern, _)| {
            !limits.allowed.contains(*pattern)
                && !pattern
                    .split(' ')
                    .filter_map(mark_of)
                    .any(|mark| over_marks.contains(mark))
        })
        .filter_map(|(pattern, spans)| {
            let base_count = base
                .patterns
                .get(pattern)
                .copied()
                .unwrap_or(base.unlisted_pattern_max);
            let comparison = compare(spans.len(), base_count, base.words);
            comparison
                .over()
                .then(|| (comparison.excess(), pattern, spans, comparison))
        })
        .collect();
    // Furthest over first; between shapes of one habit equally far over, the longer says more.
    let tokens = |pattern: &str| pattern.split(' ').count();
    over.sort_by(|a, b| {
        (b.0, b.2.len(), tokens(b.1))
            .cmp(&(a.0, a.2.len(), tokens(a.1)))
            .then_with(|| a.1.cmp(b.1))
    });
    let mut shown: Vec<&str> = Vec::new();
    for (_, pattern, spans, comparison) in over {
        if shown.len() == PATTERNS_REPORTED {
            break;
        }
        if shown.iter().any(|seen| nested(seen, pattern)) {
            continue;
        }
        shown.push(pattern);
        let quoted = quoted(spans);
        if quoted.is_empty() {
            continue;
        }
        block.findings.push(StyleFinding {
            compared: comparison
                .compared(pattern, named(pattern, format!("word shape \"{pattern}\""))),
            weight: rule.weight,
            instances: instances(doc, &quoted),
        });
    }
    block
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prose::tests_support::folder;

    fn words() -> BTreeSet<String> {
        ["the", "a", "is", "not", "but", "it", "it's", "and"]
            .map(String::from)
            .into()
    }

    fn measured(text: &str) -> Measure {
        measure(
            &Document::parse(text, DocKind::Markdown, &folder()),
            &words(),
        )
    }

    fn count(m: &Measure, id: &str) -> usize {
        m.marks.get(id).map_or(0, Vec::len)
    }

    fn benchmark(text: &str) -> Benchmark {
        Benchmark {
            id: "prose-benchmark-t".into(),
            built_with: METHOD.into(),
            note: String::new(),
            function_words_cid: function_words_cid(&words()).unwrap(),
            samples: vec![],
            fingerprint: Fingerprint::of([measured(text)].iter()),
        }
    }

    fn limits() -> Limits {
        Limits {
            factor: 2,
            slack_per_1k: 2,
            min_count: 2,
            min_words: 1,
            min_benchmark_words: 1,
            named: BTreeMap::new(),
            allowed: BTreeSet::new(),
        }
    }

    fn judged(text: &str, base: &Benchmark, limits: &Limits) -> StyleBlock {
        let rule = RuleName {
            id: "prose-t",
            cid: "ref".into(),
            weight: 2,
            benchmark_cid: "bench",
        };
        let doc = Document::parse(text, DocKind::Markdown, &folder());
        judge(&doc, &rule, base, &words(), limits, None)
    }

    fn features(block: &StyleBlock) -> Vec<&str> {
        block
            .findings
            .iter()
            .map(|f| f.compared.feature.as_str())
            .collect()
    }

    #[test]
    fn a_fixed_text_has_golden_numbers() {
        let text = "# A heading — not measured; at all\n\n\
                    It's not a dog but a cat. The *old* cat \u{2014} **mine** \u{2014} sat \u{2013} still.\n\n\
                    The rule: sit (or stand). Is it 10:30? Go! See `a; b` and 4\u{2013}6 more; done.\n\n\
                    - ![picture](a.png) Tea &amp; bread:\n";
        let m = measured(text);
        let print = Fingerprint::of([m.clone()].iter());
        let counts: BTreeMap<&str, usize> = print
            .marks
            .iter()
            .map(|(id, r)| (id.as_str(), r.count))
            .collect();
        let want: BTreeMap<&str, usize> = [
            ("em-dash", 3),
            ("semicolon", 1),
            ("colon", 1),
            ("parentheses", 1),
            ("exclamation-mark", 1),
            ("question-mark", 1),
            ("italic", 1),
            ("bold", 1),
        ]
        .into();
        assert_eq!(counts, want);
        assert_eq!((print.words, print.sentences, print.paragraphs), (29, 7, 3));
        assert_eq!(m.sentence_words, [7, 6, 5, 2, 1, 4, 4]);
        assert_eq!(
            print.sentence_words,
            Lengths {
                mean: Milli(4143),
                median: Milli(4000),
                p90: 7
            }
        );
        assert_eq!(print.marks["em-dash"].per_1k, Milli(103_448));
        assert_eq!(
            (print.openings[0].word.as_str(), print.openings[0].count),
            ("the", 2)
        );
        assert_eq!(print.openings[0].share, Milli(286));
        // Function words and punctuation stay; every other word and any number is `_`.
        assert!(m.patterns.contains_key("not a _ but"));
        assert!(m.patterns.contains_key("the _ : _"));
        assert!(!m.patterns.contains_key("_ _"));
        // No shape crosses the inline code.
        assert!(!m.patterns.keys().any(|k| k.contains("_ and _")));
        assert_eq!(
            Fingerprint::of([measured(text)].iter()),
            print,
            "same bytes, same fingerprint"
        );
    }

    #[test]
    fn emphasis_nests_and_ignores_lone_markers() {
        let m = measured("**Bold and *both* here** and ***all*** of snake_case_name, 2 * 3 * 4.\n");
        assert_eq!((count(&m, "bold"), count(&m, "italic")), (2, 2));
        let m = measured("**Label:** some text goes here.\n");
        assert_eq!((count(&m, "bold"), count(&m, "colon")), (1, 1));
        let doc = Document::parse("2 *x* here\n", DocKind::Text, &folder());
        assert!(measure(&doc, &words()).marks.is_empty(), "markdown only");
    }

    #[test]
    fn a_feature_is_over_only_past_factor_and_slack() {
        // 10 dashes in 1,000 benchmark words: the limit is 10 x 2 + 2 = 22 per 1,000.
        let make = |dashes: usize, words: usize| {
            let mut text = "dog \u{2014} ".repeat(dashes);
            text.push_str(&"dog ".repeat(words - dashes));
            text.trim_end().to_string() + ".\n"
        };
        let base = benchmark(&make(10, 1000));
        let marks_only = || Limits {
            min_benchmark_words: 2000,
            ..limits()
        };
        assert_eq!(base.fingerprint.marks["em-dash"].per_1k, Milli(10_000));
        assert!(features(&judged(&make(22, 1000), &base, &marks_only())).is_empty());
        let block = judged(&make(23, 1000), &base, &marks_only());
        assert_eq!(features(&block), ["em-dash"]);
        let f = &block.findings[0];
        assert_eq!(f.compared.count, 23);
        assert_eq!(f.compared.per_1k, Milli(23_000));
        assert_eq!(f.compared.limit_per_1k, Milli(22_000));
        assert_eq!((f.weight, f.instances.len()), (2, 3));
        assert_eq!(f.instances[0].line, 1);
        // Exempted, or too few to mean anything.
        let mut exempt = marks_only();
        exempt.allowed.insert("em-dash".into());
        assert!(features(&judged(&make(23, 1000), &base, &exempt)).is_empty());
        let mut many = marks_only();
        many.min_count = 24;
        assert!(features(&judged(&make(23, 1000), &base, &many)).is_empty());
    }

    #[test]
    fn guards_say_what_they_left_unjudged() {
        let base = benchmark("A dog, a cat and a car. It is a hat and a coat.\n");
        let text = "Not a dog but a cat. Not a car but a bus. Not a hat but a coat.\n";
        let block = judged(text, &base, &limits());
        assert_eq!(features(&block)[0], "_ but a _", "{:?}", features(&block));
        assert_eq!(block.findings[0].compared.count, 3);
        assert!(block.findings[0].instances[0]
            .text
            .contains("dog but a cat"));
        assert!(block.skipped.is_empty());
        // Nested shapes of one habit are reported once.
        for (i, a) in features(&block).iter().enumerate() {
            for b in &features(&block)[i + 1..] {
                assert!(!nested(a, b), "{a} / {b}");
            }
        }

        let mut thin = limits();
        thin.min_benchmark_words = 1000;
        let block = judged(text, &base, &thin);
        assert!(block.findings.is_empty());
        assert!(
            block.skipped[0].contains("word shapes not judged"),
            "{:?}",
            block.skipped
        );

        let mut short = limits();
        short.min_words = 1000;
        let block = judged(text, &base, &short);
        assert!(block.findings.is_empty());
        assert!(
            block.skipped[0].contains("not judged: 18 words"),
            "{:?}",
            block.skipped
        );
    }

    #[test]
    fn plain_text_samples_say_nothing_about_emphasis() {
        let plain = Document::parse("The cat sat by it.\n", DocKind::Text, &folder());
        let mut base = benchmark("x\n");
        base.fingerprint = Fingerprint::of([measure(&plain, &words())].iter());
        assert_eq!(base.fingerprint.emphasis_words, 0);
        let text = "**One** dog. **Two** dogs. **Six** dogs.\n";
        let block = judged(text, &base, &limits());
        assert!(
            !features(&block).contains(&"bold"),
            "{:?}",
            features(&block)
        );
        assert!(block.marks.iter().all(|m| m.feature != "bold"));
        assert!(
            block.skipped[0].contains("bold not judged"),
            "{:?}",
            block.skipped
        );
        // A Markdown sample that uses none is evidence, and its own words are the denominator.
        base.fingerprint =
            Fingerprint::of([measure(&plain, &words()), measured("The dog ran.\n")].iter());
        assert_eq!(base.fingerprint.emphasis_words, 3);
        assert!(features(&judged(text, &base, &limits())).contains(&"bold"));
    }

    #[test]
    fn milli_accepts_three_places_and_no_more() {
        let read = |raw: &str| serde_json::from_str::<Milli>(raw);
        assert_eq!(read("2").unwrap(), Milli(2000));
        assert_eq!(read("1.125").unwrap(), Milli(1125));
        assert!(read("0.0001").is_err() && read("-1").is_err());
        assert_eq!(serde_json::to_string(&Milli(1125)).unwrap(), "1.125");
        assert_eq!(Milli(1960).short(), "2.0");
    }
}
