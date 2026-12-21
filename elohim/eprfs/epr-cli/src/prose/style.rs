//! A document's style measured against a benchmark set of good writing.
//!
//! The other rule kinds name a fault in advance. This one names almost none: it measures how
//! often a document uses each sentence mark, each kind of emphasis, each function word and each
//! word-shape pattern, and compares the rates with those of a sample set someone chose as good
//! writing. A habit nobody has listed yet shows up as a rate outside that set's own spread.
//!
//! A [`Measure`] is one text's occurrences; a [`Fingerprint`] pools any number of them into
//! counts and rates. A [`Benchmark`] splits each source of a sample set into chunks and keeps,
//! per feature, the mean, the standard deviation and the highest chunk ([`Spread`]). Every
//! source weighs the same in the mean, however long it is. The file cites its samples
//! (`epr prose fingerprint --manifest M --benchmark-out FILE --id ID`), so anyone holding them
//! can rebuild it byte for byte. [`judge`] compares.
//!
//! What is measured is the prose the checks read (masked text is not), without headings. A word
//! shape is a run of two to four tokens in which the rule's function words and the punctuation
//! are kept and every other word is `_` (`not _ but _`); masked text such as inline code ends a
//! run. Whether a feature is over is integer arithmetic on counts and the stored thousandths.
//! Sentence and paragraph lengths, sentence openings and the function-word distance (the mean
//! absolute z-score of Burrows's Delta) are reported and never judged.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Write},
    path::Path,
};

use eprfs_core::BlobCid;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::extract::{DocKind, Document, Paragraph, Sentence};
use crate::frames::atom_cid;

/// The measuring method: a change to what is counted, or how, moves its version, and a benchmark
/// built by another method is refused.
pub const METHOD: &str = "epr-prose-fingerprint@2";
/// A pattern seen fewer times than this in a sample set is left out of its fingerprint.
const PATTERN_FLOOR: usize = 2;
/// The most patterns a fingerprint stores, by frequency.
const PATTERNS_STORED: usize = 4000;
/// How many sentence openings a fingerprint lists.
const OPENINGS: usize = 10;
/// How many over-represented word shapes and function words one document reports.
const SHAPES_REPORTED: usize = 5;
/// The words a benchmark chunk aims for; a source with fewer is one chunk.
const CHUNK_WORDS: usize = 3000;
/// How many of the benchmark's most frequent function words the distance averages over.
const DISTANCE_WORDS: usize = 100;
/// How many instances a finding quotes.
const INSTANCES: usize = 3;
/// Characters of context on each side of a quoted mark.
const CONTEXT_CHARS: usize = 32;
/// The longest quotation an instance carries.
const QUOTE_CHARS: usize = 120;

/// The single features measured, each with the name a report gives it when the rule names none.
/// `em-dash` counts the em dash and the en dash with a space on each side; `hyphen-chain` three
/// or more words joined by hyphens; `candour` the rule's phrases that announce honesty.
pub const MARKS: [(&str, &str); 10] = [
    ("em-dash", "em dashes"),
    ("semicolon", "semicolons"),
    ("colon", "colons inside a sentence"),
    ("parentheses", "parentheses"),
    ("exclamation-mark", "exclamation marks"),
    ("question-mark", "question marks"),
    ("italic", "italic spans"),
    ("bold", "bold spans"),
    ("hyphen-chain", "chains of three or more hyphenated words"),
    ("candour", "phrases announcing candour"),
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

    /// The nearest thousandth of a value computed in floating point (IEEE operations in a fixed
    /// order, so the same on every device).
    fn nearest(value: f64) -> Self {
        Self((value * 1000.0).round() as u64)
    }

    fn as_f64(self) -> f64 {
        self.0 as f64 / 1000.0
    }

    fn per_1k(count: usize, words: usize) -> Self {
        Self::ratio(count as u64, 1_000_000, words as u64)
    }

    /// The decimal with one place, as the human reading prints a rate.
    pub fn short(self) -> String {
        self.places(1)
    }

    pub fn places(self, places: usize) -> String {
        format!("{:.places$}", self.as_f64())
    }

    /// A share as a whole percentage.
    fn percent(self) -> u64 {
        self.0.saturating_add(5) / 10
    }
}

impl Serialize for Milli {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_f64(self.as_f64())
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

/// The sizes and lengths of a sample set: reported, never judged.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Summary {
    /// Words of prose outside headings: the denominator of every rate but emphasis.
    pub words: usize,
    /// Words in samples whose format carries emphasis (Markdown): the denominator of the italic
    /// and bold rates. At 0 those two are unmeasured, which is not the same as unused.
    pub emphasis_words: usize,
    pub sentences: usize,
    pub paragraphs: usize,
    pub sentence_words: Lengths,
    pub paragraph_words_mean: Milli,
    pub paragraph_sentences_mean: Milli,
    pub openings: Vec<Opening>,
}

/// The style of a sample set, pooled into counts and rates.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Fingerprint {
    pub summary: Summary,
    /// Every feature of [`MARKS`] by id, zeros included.
    pub marks: BTreeMap<String, Rate>,
    /// Every function word of the rule, zeros included.
    pub function_words: BTreeMap<String, Rate>,
    /// The most frequent word-shape patterns, with their counts.
    pub patterns: BTreeMap<String, usize>,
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

/// How a feature's rate per 1,000 words varies over a benchmark's chunks.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spread {
    /// The mean of the source means, so a long source counts no more than a short one.
    pub mean: Milli,
    /// The standard deviation about `mean`, weighted the same way.
    pub sd: Milli,
    /// The highest chunk.
    pub max: Milli,
    /// Each source's mean, in the order of the benchmark's `sources` (`null` where a source's
    /// format cannot show the feature). Left out for patterns.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub by_source: Vec<Option<Milli>>,
}

/// One chunk of a benchmark, and its own distance from the benchmark's mean.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chunk {
    pub source: String,
    pub words: usize,
    pub distance: Option<Milli>,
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
    /// The CID of the word lists measured with ([`Lists::cid`]).
    pub lists_cid: String,
    pub samples: Vec<Sample>,
    pub summary: Summary,
    pub sources: Vec<String>,
    pub chunks: Vec<Chunk>,
    /// Each feature of [`MARKS`]; one no sample's format can show is absent.
    pub marks: BTreeMap<String, Spread>,
    pub function_words: BTreeMap<String, Spread>,
    /// The most frequent word-shape patterns.
    pub patterns: BTreeMap<String, Spread>,
    /// The highest rate any chunk gives a pattern left out of `patterns`.
    pub unlisted_pattern_max: Milli,
}

impl Benchmark {
    /// Measure a benchmark from each source's paragraphs, in sample order.
    pub fn build(
        id: String,
        note: String,
        samples: Vec<Sample>,
        sources: &BTreeMap<String, Vec<&Measure>>,
        lists: &Lists,
    ) -> Result<Self, String> {
        let pooled = Fingerprint::of(sources.values().flatten().copied(), lists);
        let mut names = Vec::new();
        let mut counted: Vec<Vec<Counts>> = Vec::new();
        for (name, paragraphs) in sources {
            let chunks = chunked(paragraphs);
            if !chunks.is_empty() {
                names.push(name.clone());
                counted.push(chunks);
            }
        }
        let spread = |count: &dyn Fn(&Counts) -> usize, emphasis: bool, by_source: bool| {
            let rates: Vec<Vec<f64>> = counted
                .iter()
                .map(|chunks| {
                    chunks
                        .iter()
                        .filter_map(|c| {
                            let of = if emphasis { c.emphasis_words } else { c.words };
                            (of > 0).then(|| rate(count(c), of))
                        })
                        .collect()
                })
                .collect();
            Spread::of(&rates, by_source)
        };
        let marks = MARKS
            .iter()
            .filter_map(|(id, _)| {
                let count = |c: &Counts| c.marks.get(*id).copied().unwrap_or(0);
                Some((id.to_string(), spread(&count, is_emphasis(id), true)?))
            })
            .collect();
        let function_words: BTreeMap<String, Spread> = lists
            .function_words
            .iter()
            .filter_map(|word| {
                let count = |c: &Counts| c.function_words.get(word).copied().unwrap_or(0);
                Some((word.clone(), spread(&count, false, true)?))
            })
            .collect();
        let patterns: BTreeMap<String, Spread> = pooled
            .patterns
            .keys()
            .filter_map(|pattern| {
                let count = |c: &Counts| c.patterns.get(pattern).copied().unwrap_or(0);
                Some((pattern.clone(), spread(&count, false, false)?))
            })
            .collect();
        let unlisted_pattern_max = counted
            .iter()
            .flatten()
            .flat_map(|c| {
                c.patterns
                    .iter()
                    .filter(|(pattern, _)| !patterns.contains_key(*pattern))
                    .map(|(_, count)| Milli::per_1k(*count, c.words))
            })
            .max()
            .unwrap_or_default();
        let chunks = names
            .iter()
            .zip(&counted)
            .flat_map(|(name, chunks)| chunks.iter().map(move |c| (name, c)))
            .map(|(name, c)| Chunk {
                source: name.clone(),
                words: c.words,
                distance: distance(&function_words, |word| {
                    rate(c.function_words.get(word).copied().unwrap_or(0), c.words)
                }),
            })
            .collect();
        Ok(Self {
            id,
            built_with: METHOD.to_string(),
            note,
            lists_cid: lists.cid()?,
            samples,
            summary: pooled.summary,
            sources: names,
            chunks,
            marks,
            function_words,
            patterns,
            unlisted_pattern_max,
        })
    }

    /// The benchmark file's exact text: one sample, chunk or feature per line.
    pub fn file_text(&self) -> Result<String, String> {
        let mut out = Vec::new();
        let mut serializer = serde_json::Serializer::with_formatter(&mut out, Lines::default());
        self.serialize(&mut serializer).map_err(|e| e.to_string())?;
        out.push(b'\n');
        String::from_utf8(out).map_err(|e| e.to_string())
    }
}

/// JSON with the outer two levels on their own lines and everything deeper on one line.
#[derive(Default)]
struct Lines {
    depth: usize,
    filled: bool,
}

impl Lines {
    const BROKEN: usize = 2;

    fn open<W: ?Sized + Write>(&mut self, writer: &mut W, bracket: &[u8]) -> io::Result<()> {
        self.depth += 1;
        self.filled = false;
        writer.write_all(bracket)
    }

    fn close<W: ?Sized + Write>(&mut self, writer: &mut W, bracket: &[u8]) -> io::Result<()> {
        self.depth -= 1;
        if self.filled && self.depth < Self::BROKEN {
            self.line(writer)?;
        }
        self.filled = true;
        writer.write_all(bracket)
    }

    fn line<W: ?Sized + Write>(&self, writer: &mut W) -> io::Result<()> {
        writer.write_all(b"\n")?;
        (0..self.depth).try_for_each(|_| writer.write_all(b"  "))
    }

    fn item<W: ?Sized + Write>(&mut self, writer: &mut W, first: bool) -> io::Result<()> {
        if !first {
            writer.write_all(b",")?;
        }
        if self.depth <= Self::BROKEN {
            self.line(writer)
        } else if first {
            Ok(())
        } else {
            writer.write_all(b" ")
        }
    }
}

impl serde_json::ser::Formatter for Lines {
    fn begin_array<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.open(writer, b"[")
    }

    fn end_array<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.close(writer, b"]")
    }

    fn begin_array_value<W: ?Sized + Write>(&mut self, w: &mut W, first: bool) -> io::Result<()> {
        self.item(w, first)
    }

    fn end_array_value<W: ?Sized + Write>(&mut self, _: &mut W) -> io::Result<()> {
        self.filled = true;
        Ok(())
    }

    fn begin_object<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.open(writer, b"{")
    }

    fn end_object<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.close(writer, b"}")
    }

    fn begin_object_key<W: ?Sized + Write>(&mut self, w: &mut W, first: bool) -> io::Result<()> {
        self.item(w, first)
    }

    fn begin_object_value<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        writer.write_all(b": ")
    }

    fn end_object_value<W: ?Sized + Write>(&mut self, _: &mut W) -> io::Result<()> {
        self.filled = true;
        Ok(())
    }
}

/// Occurrences per 1,000 words.
fn rate(count: usize, words: usize) -> f64 {
    count as f64 * 1000.0 / words as f64
}

impl Spread {
    /// The spread of one feature's chunk rates, grouped by source; `None` when no chunk has one.
    fn of(rates: &[Vec<f64>], by_source: bool) -> Option<Self> {
        let average = |values: &[f64]| values.iter().sum::<f64>() / values.len() as f64;
        let present: Vec<&Vec<f64>> = rates.iter().filter(|r| !r.is_empty()).collect();
        if present.is_empty() {
            return None;
        }
        let means: Vec<f64> = present.iter().map(|r| average(r)).collect();
        let mean = average(&means);
        let squares: Vec<f64> = present
            .iter()
            .map(|r| {
                average(
                    &r.iter()
                        .map(|x| (x - mean) * (x - mean))
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        Some(Self {
            mean: Milli::nearest(mean),
            sd: Milli::nearest(average(&squares).sqrt()),
            max: Milli::nearest(
                present
                    .iter()
                    .copied()
                    .flatten()
                    .copied()
                    .fold(0.0, f64::max),
            ),
            by_source: if by_source {
                rates
                    .iter()
                    .map(|r| (!r.is_empty()).then(|| Milli::nearest(average(r))))
                    .collect()
            } else {
                Vec::new()
            },
        })
    }
}

/// The mean absolute z-score of a text's rates over the benchmark's [`DISTANCE_WORDS`] most
/// frequent function words (Burrows's Delta against the benchmark's mean). A word whose rate
/// never varies is left out; `None` when that leaves none, as with a one-chunk benchmark.
fn distance(base: &BTreeMap<String, Spread>, rate: impl Fn(&str) -> f64) -> Option<Milli> {
    let mut words: Vec<(&String, &Spread)> = base.iter().filter(|(_, s)| s.sd.0 > 0).collect();
    words.sort_by(|a, b| b.1.mean.cmp(&a.1.mean).then(a.0.cmp(b.0)));
    words.truncate(DISTANCE_WORDS);
    if words.is_empty() {
        return None;
    }
    let total: f64 = words
        .iter()
        .map(|(word, s)| (rate(word) - s.mean.as_f64()).abs() / s.sd.as_f64())
        .sum();
    Some(Milli::nearest(total / words.len() as f64))
}

/// The word lists a rule measures with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lists {
    pub function_words: BTreeSet<String>,
    /// Phrases that announce candour, as words, longest first.
    candour: Vec<Vec<String>>,
}

impl Lists {
    pub fn new(function_words: BTreeSet<String>, candour_phrases: &BTreeSet<String>) -> Self {
        let mut candour: Vec<Vec<String>> = candour_phrases
            .iter()
            .map(|phrase| phrase.split(' ').map(str::to_string).collect())
            .collect();
        candour.sort_by(|a, b| b.len().cmp(&a.len()).then(a.cmp(b)));
        Self {
            function_words,
            candour,
        }
    }

    /// The CID naming both lists (order does not matter): a benchmark measured with others is
    /// refused.
    pub fn cid(&self) -> Result<String, String> {
        let phrases: BTreeSet<String> = self.candour.iter().map(|p| p.join(" ")).collect();
        atom_cid(&serde_json::json!({
            "candour_phrases": phrases,
            "function_words": self.function_words,
        }))
        .map(|cid| cid.to_string())
    }
}

type Span = (usize, usize);

/// One text's occurrences: every feature and pattern with where it stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Measure {
    /// Its words when its format carries emphasis, else 0: in plain text the absence of italics
    /// is a limit of the file and not a choice.
    pub emphasis_words: usize,
    pub sentence_words: Vec<usize>,
    /// Per paragraph: its words and its sentences.
    pub paragraphs: Vec<(usize, usize)>,
    pub openings: BTreeMap<String, usize>,
    pub marks: BTreeMap<&'static str, Vec<Span>>,
    pub function_words: BTreeMap<String, Vec<Span>>,
    pub patterns: BTreeMap<String, Vec<Span>>,
}

impl Measure {
    pub fn words(&self) -> usize {
        self.sentence_words.iter().sum()
    }

    fn mark(&mut self, id: &'static str, span: Span) {
        self.marks.entry(id).or_default().push(span);
    }

    fn add(&mut self, doc: &Document, paragraph: &Paragraph, lists: &Lists) {
        sentence_marks(doc, paragraph, self);
        hyphen_chains(doc, paragraph, self);
        if doc.kind == DocKind::Markdown {
            emphasis(doc, paragraph, self);
        }
        let mut words = 0;
        for sentence in &paragraph.sentences {
            words += sentence.words.len();
            self.sentence_words.push(sentence.words.len());
            if let Some(first) = sentence.words.first() {
                *self
                    .openings
                    .entry(sentence.word(first).to_string())
                    .or_default() += 1;
            }
            for word in &sentence.words {
                let folded = sentence.word(word);
                if lists.function_words.contains(folded) {
                    let spans = self.function_words.entry(folded.to_string()).or_default();
                    spans.push((word.start, word.end));
                }
            }
            candour(sentence, &lists.candour, self);
            patterns(doc, sentence, &lists.function_words, self);
        }
        if doc.kind == DocKind::Markdown {
            self.emphasis_words += words;
        }
        self.paragraphs.push((words, paragraph.sentences.len()));
    }
}

fn prose(doc: &Document) -> impl Iterator<Item = &Paragraph> {
    doc.paragraphs.iter().filter(|p| !p.heading)
}

/// Measure one document whole.
pub fn measure(doc: &Document, lists: &Lists) -> Measure {
    let mut out = Measure::default();
    for paragraph in prose(doc) {
        out.add(doc, paragraph, lists);
    }
    for spans in out.marks.values_mut() {
        spans.sort_unstable();
    }
    out
}

/// Measure one document paragraph by paragraph, so a benchmark can cut its source into chunks.
pub fn measure_paragraphs(doc: &Document, lists: &Lists) -> Vec<Measure> {
    prose(doc)
        .map(|paragraph| {
            let mut out = Measure::default();
            out.add(doc, paragraph, lists);
            out
        })
        .collect()
}

/// Pooled counts of any number of measures.
#[derive(Debug, Default)]
struct Counts {
    words: usize,
    emphasis_words: usize,
    marks: BTreeMap<&'static str, usize>,
    function_words: BTreeMap<String, usize>,
    patterns: BTreeMap<String, usize>,
}

impl Counts {
    fn add(&mut self, m: &Measure) {
        fn tally(into: &mut BTreeMap<String, usize>, from: &BTreeMap<String, Vec<Span>>) {
            for (key, spans) in from {
                match into.get_mut(key) {
                    Some(count) => *count += spans.len(),
                    None => {
                        into.insert(key.clone(), spans.len());
                    }
                }
            }
        }
        self.words += m.words();
        self.emphasis_words += m.emphasis_words;
        for (id, spans) in &m.marks {
            *self.marks.entry(id).or_default() += spans.len();
        }
        tally(&mut self.function_words, &m.function_words);
        tally(&mut self.patterns, &m.patterns);
    }
}

/// One source's paragraphs in equal chunks of about [`CHUNK_WORDS`]; none when it has no words.
fn chunked(paragraphs: &[&Measure]) -> Vec<Counts> {
    let total: usize = paragraphs.iter().map(|m| m.words()).sum();
    if total == 0 {
        return Vec::new();
    }
    let chunks = ((total + CHUNK_WORDS / 2) / CHUNK_WORDS).max(1);
    let mut out: Vec<Counts> = (0..chunks).map(|_| Counts::default()).collect();
    let mut before = 0;
    for m in paragraphs {
        out[(before * chunks / total).min(chunks - 1)].add(m);
        before += m.words();
    }
    // One paragraph longer than a chunk can leave the next one empty.
    out.retain(|c| c.words > 0);
    out
}

/// Chains of three or more words joined by hyphens (`no-god-mode-read`). Every part needs a
/// letter, so a date is none, and a chain touching `/`, `_`, `@` or `#` is a name of some kind.
fn hyphen_chains(doc: &Document, paragraph: &Paragraph, out: &mut Measure) {
    let text = &doc.text[..paragraph.end];
    let within = |c: char| c.is_alphanumeric() || matches!(c, '\'' | '\u{2019}');
    let mut at = paragraph.start;
    while let Some(c) = char_at(text, at) {
        if !within(c) {
            at += c.len_utf8();
            continue;
        }
        let mut end = at;
        while let Some(next) = char_at(text, end) {
            let joins = next == '-' && char_at(text, end + 1).is_some_and(within);
            if !(within(next) || joins) {
                break;
            }
            end += next.len_utf8();
        }
        let parts: Vec<&str> = text[at..end].split('-').collect();
        let named = |c: Option<char>| matches!(c, Some('/' | '_' | '@' | '#'));
        if parts.len() >= 3
            && parts.iter().all(|p| p.contains(char::is_alphabetic))
            && doc.keep[at..end].iter().all(|kept| *kept)
            && !named(char_before(text, at))
            && !named(char_at(text, end))
        {
            out.mark("hyphen-chain", (at, end));
        }
        at = end;
    }
}

/// The candour phrases standing in one sentence, the longest at each place.
fn candour(sentence: &Sentence, phrases: &[Vec<String>], out: &mut Measure) {
    let mut at = 0;
    while at < sentence.words.len() {
        let rest = &sentence.words[at..];
        let found = phrases.iter().find(|phrase| {
            phrase.len() <= rest.len()
                && phrase
                    .iter()
                    .zip(rest)
                    .all(|(want, word)| want == sentence.word(word))
        });
        match found {
            Some(phrase) => {
                out.mark("candour", (rest[0].start, rest[phrase.len() - 1].end));
                at += phrase.len();
            }
            None => at += 1,
        }
    }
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
    /// Pool any number of measures.
    pub fn of<'a>(measures: impl Iterator<Item = &'a Measure>, lists: &Lists) -> Self {
        let mut counts = Counts::default();
        let mut sentence_words = Vec::new();
        let mut paragraphs = 0;
        let mut openings: BTreeMap<&str, usize> = BTreeMap::new();
        for m in measures {
            counts.add(m);
            sentence_words.extend_from_slice(&m.sentence_words);
            paragraphs += m.paragraphs.len();
            for (word, count) in &m.openings {
                *openings.entry(word).or_default() += count;
            }
        }
        let (words, sentences) = (counts.words, sentence_words.len());
        let mut openings: Vec<(&str, usize)> = openings.into_iter().collect();
        openings.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        openings.truncate(OPENINGS);
        let mut patterns: Vec<(String, usize)> = counts
            .patterns
            .into_iter()
            .filter(|(_, count)| *count >= PATTERN_FLOOR)
            .collect();
        patterns.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        patterns.truncate(PATTERNS_STORED);
        let rated = |count: Option<&usize>, of: usize| {
            let count = count.copied().unwrap_or(0);
            Rate {
                count,
                per_1k: Milli::per_1k(count, of),
            }
        };
        Self {
            summary: Summary {
                words,
                emphasis_words: counts.emphasis_words,
                sentences,
                paragraphs,
                sentence_words: lengths(sentence_words),
                paragraph_words_mean: Milli::ratio(words as u64, 1000, paragraphs as u64),
                paragraph_sentences_mean: Milli::ratio(sentences as u64, 1000, paragraphs as u64),
                openings: openings
                    .into_iter()
                    .map(|(word, count)| Opening {
                        word: word.to_string(),
                        count,
                        share: Milli::ratio(count as u64, 1000, sentences as u64),
                    })
                    .collect(),
            },
            marks: MARKS
                .iter()
                .map(|(id, _)| {
                    let of = if is_emphasis(id) {
                        counts.emphasis_words
                    } else {
                        words
                    };
                    (id.to_string(), rated(counts.marks.get(id), of))
                })
                .collect(),
            function_words: lists
                .function_words
                .iter()
                .map(|word| (word.clone(), rated(counts.function_words.get(word), words)))
                .collect(),
            patterns: patterns.into_iter().collect(),
        }
    }

    /// The human reading `epr prose fingerprint` prints: the measures, then the `top` patterns.
    pub fn text(&self, top: usize) -> String {
        let mut out = format!(
            "{} words, {} sentences, {} paragraphs (headings left out)\n\
             sentence length in words: mean {}, median {}, p90 {}\n\
             paragraph length: mean {} words, {} sentences\n\
             per 1,000 words:\n",
            self.summary.words,
            self.summary.sentences,
            self.summary.paragraphs,
            self.summary.sentence_words.mean.short(),
            self.summary.sentence_words.median.short(),
            self.summary.sentence_words.p90,
            self.summary.paragraph_words_mean.short(),
            self.summary.paragraph_sentences_mean.short(),
        );
        for (id, name) in MARKS {
            if is_emphasis(id) && self.summary.emphasis_words == 0 {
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
            .summary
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
                Milli::per_1k(*count, self.summary.words).short()
            ));
        }
        out
    }
}

/// Fingerprints side by side, one row each: how the sources of a sample set differ.
pub fn side_by_side(rows: &[(String, Fingerprint)]) -> String {
    const COLUMNS: [&str; 10] = [
        "em-dash", "semi", "colon", "parens", "!", "?", "italic", "bold", "chain", "candour",
    ];
    let mut out = format!("{:>7} {:>6} {:>5} {:>4}", "words", "sent", "mean", "p90");
    for column in COLUMNS {
        out.push_str(&format!(" {column:>7}"));
    }
    out.push_str("  source (marks per 1,000 words)\n");
    for (name, f) in rows {
        out.push_str(&format!(
            "{:>7} {:>6} {:>5} {:>4}",
            f.summary.words,
            f.summary.sentences,
            f.summary.sentence_words.mean.short(),
            f.summary.sentence_words.p90
        ));
        for (id, _) in MARKS {
            let rate = f.marks.get(id).copied().unwrap_or_default();
            let shown = if is_emphasis(id) && f.summary.emphasis_words == 0 {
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
    lists: &Lists,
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
    if benchmark.lists_cid != lists.cid()? {
        return Err(format!(
            "benchmark {path} was built with other word lists than the rule's; rebuild it with \
             `epr prose fingerprint`"
        ));
    }
    if benchmark.summary.words == 0 || benchmark.chunks.is_empty() {
        return Err(format!("benchmark {path} measured no words"));
    }
    Ok(benchmark)
}

/// A rule's limits: a feature is over when its rate exceeds the benchmark's highest chunk and
/// its mean plus `z` standard deviations, by more than `slack_per_1k`.
///
/// A word shape or function word needs more. There are thousands of them, so in any one text some
/// are high by chance, and the shorter the text the higher. Writing at the limit rate would show
/// `limit x words / 1000` of one, give or take the square root of that (counts of rare events), so
/// its count must also clear that expectation by `z` such steps. Measured per 1,000 words the
/// margin grows as the document shrinks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    pub z: u32,
    pub slack_per_1k: u32,
    /// Fewer occurrences than this in the document are never reported.
    pub min_count: usize,
    /// A document with fewer words is not judged.
    pub min_words: usize,
    /// A document with fewer words has its function words and patterns left unjudged.
    pub min_shape_words: usize,
    /// Function words and patterns are judged only against a benchmark of at least this many
    /// words.
    pub min_benchmark_words: usize,
    /// Plain names for features, by mark id, function word or pattern.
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
    /// The benchmark's mean; `null` for a word shape it does not list.
    #[serde(rename = "benchmarkPer1k")]
    pub benchmark_per_1k: Option<Milli>,
    /// The benchmark's highest chunk.
    #[serde(rename = "benchmarkMaxPer1k")]
    pub benchmark_max_per_1k: Milli,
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

/// A document's function-word distance beside those of the benchmark's own chunks. Reported,
/// never judged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Distance {
    pub document: Milli,
    pub chunk_min: Milli,
    pub chunk_median: Milli,
    pub chunk_max: Milli,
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
    pub benchmark_chunks: usize,
    /// The rule's word on how to read these counts.
    pub note: String,
    pub words: usize,
    /// `null` when a guard or a one-chunk benchmark leaves nothing to compare.
    pub distance: Option<Distance>,
    pub sentence_words: Lengths,
    pub benchmark_sentence_words: Lengths,
    /// Every feature of [`MARKS`] beside the benchmark's, over or not.
    pub marks: Vec<Compared>,
    /// The document is long enough to judge at all.
    pub judged: bool,
    /// How many features are over in the whole document: more than `findings` when only an
    /// edit's additions are reported. At 0 a judged document is within the benchmark.
    pub over: usize,
    /// What a guard left unjudged, and why.
    pub skipped: Vec<String>,
    pub findings: Vec<StyleFinding>,
}

/// The rule a [`StyleBlock`] names.
pub struct RuleName<'a> {
    pub id: &'a str,
    pub cid: String,
    pub weight: u32,
    pub note: &'a str,
    pub benchmark_cid: &'a str,
}

/// A document's count and words beside the benchmark's spread.
struct Comparison<'a> {
    count: usize,
    words: usize,
    base: &'a Spread,
    limits: &'a Limits,
    /// One of thousands of shapes and words, which must also clear chance.
    shape: bool,
}

impl Comparison<'_> {
    fn limit(&self) -> Milli {
        let z = self.base.sd.0.saturating_mul(u64::from(self.limits.z));
        let spread = self.base.max.0.max(self.base.mean.0.saturating_add(z));
        let limit = Milli(spread.saturating_add(u64::from(self.limits.slack_per_1k) * 1000));
        if !self.shape || self.words == 0 {
            return limit;
        }
        let expected = limit.as_f64() * self.words as f64 / 1000.0;
        let least = expected + f64::from(self.limits.z) * expected.sqrt();
        Milli::nearest(least * 1000.0 / self.words as f64)
    }

    /// The two sides of `count / words > limit`, cross-multiplied.
    fn sides(&self) -> (u128, u128) {
        (
            self.count as u128 * 1_000_000,
            u128::from(self.limit().0) * self.words as u128,
        )
    }

    fn over(&self) -> bool {
        let (left, right) = self.sides();
        self.count >= self.limits.min_count && left > right
    }

    /// How far over the limit, in thousandths (the ranking of word shapes and function words).
    fn excess(&self) -> u128 {
        let (left, right) = self.sides();
        left * 1000 / right.max(1)
    }

    fn compared(&self, feature: &str, name: String, listed: bool) -> Compared {
        Compared {
            feature: feature.to_string(),
            name,
            count: self.count,
            per_1k: Milli::per_1k(self.count, self.words),
            benchmark_per_1k: listed.then_some(self.base.mean),
            benchmark_max_per_1k: self.base.max,
            limit_per_1k: self.limit(),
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

/// The document's function-word distance and the range of the benchmark's own.
fn distances(measured: &Measure, benchmark: &Benchmark) -> Option<Distance> {
    let words = measured.words();
    let document = distance(&benchmark.function_words, |word| {
        rate(measured.function_words.get(word).map_or(0, Vec::len), words)
    })?;
    let mut own: Vec<Milli> = benchmark.chunks.iter().filter_map(|c| c.distance).collect();
    own.sort_unstable();
    Some(Distance {
        document,
        chunk_min: *own.first()?,
        chunk_median: own[own.len() / 2],
        chunk_max: *own.last()?,
    })
}

/// Judge one document against a benchmark. With `added` (the byte ranges an edit added), a
/// feature over its limit is reported only when the edit added one of its occurrences, and the
/// instances quoted are those; the rate is always the whole document's.
pub fn judge(
    doc: &Document,
    rule: &RuleName,
    benchmark: &Benchmark,
    lists: &Lists,
    limits: &Limits,
    added: Option<&[Span]>,
) -> StyleBlock {
    let measured = measure(doc, lists);
    let words = measured.words();
    let compare = |count: usize, base, shape| Comparison {
        count,
        words,
        base,
        limits,
        shape,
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
        benchmark_words: benchmark.summary.words,
        benchmark_chunks: benchmark.chunks.len(),
        note: rule.note.to_string(),
        words,
        distance: None,
        sentence_words: lengths(measured.sentence_words.clone()),
        benchmark_sentence_words: benchmark.summary.sentence_words,
        marks: Vec::new(),
        judged: words >= limits.min_words,
        over: 0,
        skipped: Vec::new(),
        findings: Vec::new(),
    };
    let judged = block.judged;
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
        let Some(base) = benchmark.marks.get(id) else {
            continue;
        };
        let comparison = compare(spans.len(), base, false);
        let compared = comparison.compared(id, named(id, label.to_string()), true);
        block.marks.push(compared.clone());
        if !judged || limits.allowed.contains(id) || !comparison.over() {
            continue;
        }
        over_marks.insert(id);
        block.over += 1;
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
    if benchmark.summary.emphasis_words == 0 {
        block.skipped.push(
            "italics and bold not judged: no benchmark sample's format carries emphasis".into(),
        );
    }
    if benchmark.chunks.len() == 1 {
        block.skipped.push(
            "the benchmark is one chunk, so its spread is unknown and each limit is its own rate \
             plus the slack"
                .into(),
        );
    }
    if benchmark.summary.words < limits.min_benchmark_words {
        block.skipped.push(format!(
            "word shapes and function words not judged: the benchmark holds {} words, under the \
             {} the rule asks for",
            benchmark.summary.words, limits.min_benchmark_words
        ));
        return block;
    }
    block.distance = distances(&measured, benchmark);
    if words < limits.min_shape_words {
        block.skipped.push(format!(
            "word shapes and function words not judged: {words} words of prose, under the rule's {}",
            limits.min_shape_words
        ));
        return block;
    }
    let unlisted = Spread {
        max: benchmark.unlisted_pattern_max,
        ..Spread::default()
    };
    let shapes = measured
        .patterns
        .iter()
        .map(|(pattern, spans)| (pattern, spans, benchmark.patterns.get(pattern)));
    let single = measured
        .function_words
        .iter()
        .map(|(word, spans)| (word, spans, benchmark.function_words.get(word)));
    let mut over: Vec<(u128, &String, &Vec<Span>, Comparison, bool)> = shapes
        .chain(single)
        .filter(|(feature, _, _)| {
            !limits.allowed.contains(*feature)
                && !feature
                    .split(' ')
                    .filter_map(mark_of)
                    .any(|mark| over_marks.contains(mark))
        })
        .filter_map(|(feature, spans, base)| {
            let comparison = compare(spans.len(), base.unwrap_or(&unlisted), true);
            comparison.over().then(|| {
                let excess = comparison.excess();
                (excess, feature, spans, comparison, base.is_some())
            })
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
    for (_, feature, spans, comparison, listed) in over {
        if shown.len() == SHAPES_REPORTED {
            break;
        }
        if shown.iter().any(|seen| nested(seen, feature)) {
            continue;
        }
        shown.push(feature);
        block.over += 1;
        let quoted = quoted(spans);
        if quoted.is_empty() {
            continue;
        }
        let label = if feature.contains(' ') {
            format!("word shape \"{feature}\"")
        } else {
            format!("the word \"{feature}\"")
        };
        block.findings.push(StyleFinding {
            compared: comparison.compared(feature, named(feature, label), listed),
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

    fn lists() -> Lists {
        Lists::new(
            ["the", "a", "is", "not", "but", "it", "it's", "and"]
                .map(String::from)
                .into(),
            &["to be honest", "honest", "frankly"]
                .map(String::from)
                .into(),
        )
    }

    fn measured(text: &str) -> Measure {
        measure(
            &Document::parse(text, DocKind::Markdown, &folder()),
            &lists(),
        )
    }

    fn count(m: &Measure, id: &str) -> usize {
        m.marks.get(id).map_or(0, Vec::len)
    }

    /// A benchmark with one source per text.
    fn sources(texts: &[(&str, DocKind)]) -> Benchmark {
        let measured: Vec<Vec<Measure>> = texts
            .iter()
            .map(|(text, kind)| {
                measure_paragraphs(&Document::parse(text, *kind, &folder()), &lists())
            })
            .collect();
        let sources = measured
            .iter()
            .enumerate()
            .map(|(n, m)| (format!("s{n}"), m.iter().collect()))
            .collect();
        let id = "prose-benchmark-t".to_string();
        Benchmark::build(id, String::new(), vec![], &sources, &lists()).unwrap()
    }

    fn benchmark(text: &str) -> Benchmark {
        sources(&[(text, DocKind::Markdown)])
    }

    fn limits() -> Limits {
        Limits {
            z: 3,
            slack_per_1k: 2,
            min_count: 2,
            min_words: 1,
            min_shape_words: 1,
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
            note: "read with care",
            benchmark_cid: "bench",
        };
        let doc = Document::parse(text, DocKind::Markdown, &folder());
        judge(&doc, &rule, base, &lists(), limits, None)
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
        let print = Fingerprint::of([m.clone()].iter(), &lists());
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
            ("hyphen-chain", 0),
            ("candour", 0),
        ]
        .into();
        assert_eq!(counts, want);
        assert_eq!(
            (
                print.summary.words,
                print.summary.sentences,
                print.summary.paragraphs
            ),
            (29, 7, 3)
        );
        assert_eq!(m.sentence_words, [7, 6, 5, 2, 1, 4, 4]);
        assert_eq!(
            print.summary.sentence_words,
            Lengths {
                mean: Milli(4143),
                median: Milli(4000),
                p90: 7
            }
        );
        assert_eq!(print.marks["em-dash"].per_1k, Milli(103_448));
        assert_eq!(
            (
                print.summary.openings[0].word.as_str(),
                print.summary.openings[0].count
            ),
            ("the", 2)
        );
        assert_eq!(print.summary.openings[0].share, Milli(286));
        // Function words and punctuation stay; every other word and any number is `_`.
        assert!(m.patterns.contains_key("not a _ but"));
        assert!(m.patterns.contains_key("the _ : _"));
        assert!(!m.patterns.contains_key("_ _"));
        // No shape crosses the inline code.
        assert!(!m.patterns.keys().any(|k| k.contains("_ and _")));
        assert_eq!(
            Fingerprint::of([measured(text)].iter(), &lists()),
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
        assert!(measure(&doc, &lists()).marks.is_empty(), "markdown only");
    }

    #[test]
    fn hyphen_chains_and_candour_are_counted_once_each() {
        let m = measured(
            "A no-god-mode-read rule, a well-made one, on 2026-12-21 in a/b-c-d or `x-y-z`.\n\n\
             To be honest it is frankly late. Honest! We were honestly late.\n",
        );
        assert_eq!((count(&m, "hyphen-chain"), count(&m, "candour")), (1, 3));
    }

    /// `dashes` dashes in `words` words.
    fn dashed(dashes: usize, words: usize) -> String {
        let mut text = "dog \u{2014} ".repeat(dashes);
        text.push_str(&"dog ".repeat(words - dashes));
        text.trim_end().to_string() + ".\n"
    }

    #[test]
    fn a_benchmark_keeps_its_own_spread_and_weighs_sources_equally() {
        // The first source has six times the words of the second and is two chunks.
        let long = format!("{}\n{}", dashed(30, 3000), dashed(90, 3000));
        let base = sources(&[
            (&long, DocKind::Markdown),
            (&dashed(40, 1000), DocKind::Markdown),
        ]);
        let words: Vec<usize> = base.chunks.iter().map(|c| c.words).collect();
        assert_eq!(words, [3000, 3000, 1000]);
        let dash = &base.marks["em-dash"];
        // Chunks 10 and 30 (mean 20), and 40: the mean of the source means is 30.
        assert_eq!(dash.by_source, [Some(Milli(20_000)), Some(Milli(40_000))]);
        assert_eq!((dash.mean, dash.max), (Milli(30_000), Milli(40_000)));
        // Variance ((400 + 0) / 2 + 100) / 2 = 150.
        assert_eq!(dash.sd, Milli(12_247));
        let text = base.file_text().unwrap();
        assert_eq!(serde_json::from_str::<Benchmark>(&text).unwrap(), base);
        assert!(text.contains(
            "\n    \"em-dash\": {\"mean\": 30.0, \"sd\": 12.247, \"max\": 40.0, \
             \"by_source\": [20.0, 40.0]},\n"
        ));

        // Over needs more than the highest chunk (40) and than mean + z x sd (30 + z x 12.247),
        // each plus the slack of 2.
        let quiet = |z| Limits {
            z,
            min_benchmark_words: 1_000_000,
            ..limits()
        };
        let over = |dashes, z| features(&judged(&dashed(dashes, 1000), &base, &quiet(z))).len();
        assert_eq!((over(42, 0), over(43, 0)), (0, 1), "the highest chunk");
        assert_eq!((over(68, 3), over(69, 3)), (0, 1), "the spread");
    }

    #[test]
    fn a_feature_is_over_only_past_the_spread_and_the_slack() {
        // One chunk with 10 dashes in 1,000 words: the limit is 10 + 2 per 1,000.
        let base = benchmark(&dashed(10, 1000));
        let marks_only = || Limits {
            min_benchmark_words: 2000,
            ..limits()
        };
        assert!(features(&judged(&dashed(12, 1000), &base, &marks_only())).is_empty());
        let block = judged(&dashed(13, 1000), &base, &marks_only());
        assert_eq!(features(&block), ["em-dash"]);
        let f = &block.findings[0];
        assert_eq!(f.compared.count, 13);
        assert_eq!(f.compared.per_1k, Milli(13_000));
        assert_eq!(f.compared.benchmark_per_1k, Some(Milli(10_000)));
        assert_eq!(f.compared.benchmark_max_per_1k, Milli(10_000));
        assert_eq!(f.compared.limit_per_1k, Milli(12_000));
        assert_eq!((f.weight, f.instances.len()), (2, 3));
        assert_eq!(f.instances[0].line, 1);
        assert!(
            block.skipped[0].contains("one chunk"),
            "{:?}",
            block.skipped
        );
        // Exempted, or too few to mean anything.
        let mut exempt = marks_only();
        exempt.allowed.insert("em-dash".into());
        assert!(features(&judged(&dashed(13, 1000), &base, &exempt)).is_empty());
        let mut many = marks_only();
        many.min_count = 14;
        assert!(features(&judged(&dashed(13, 1000), &base, &many)).is_empty());
    }

    #[test]
    fn a_shape_must_clear_chance_and_a_mark_need_not() {
        // A limit of 4 per 1,000 words: at 1,000 words 4 are expected and the count must pass
        // 4 + 3 x 2 = 10; at 9,000 it is 36 + 3 x 6 = 54, or 6 per 1,000.
        let base = Spread {
            max: Milli(2000),
            ..Spread::default()
        };
        let limits = limits();
        let over = |count, words, shape| {
            Comparison {
                count,
                words,
                base: &base,
                limits: &limits,
                shape,
            }
            .over()
        };
        assert!(!over(10, 1000, true) && over(11, 1000, true));
        assert!(!over(54, 9000, true) && over(55, 9000, true));
        assert!(!over(4, 1000, false) && over(5, 1000, false));
    }

    #[test]
    fn the_distance_measures_function_words_and_judges_nothing() {
        let plain = "The dog sat. It is a cat and the hat is not here.\n";
        let base = sources(&[
            (plain, DocKind::Markdown),
            (
                "A dog and a cat. The hat is here but it is not mine.\n",
                DocKind::Markdown,
            ),
        ]);
        let block = judged(plain, &base, &limits());
        let near = block.distance.unwrap();
        assert_eq!(base.chunks[0].distance, Some(near.document));
        assert!(near.chunk_min <= near.chunk_median && near.chunk_median <= near.chunk_max);
        let far = judged("But but but but dog.\n", &base, &limits());
        assert!(far.distance.unwrap().document > near.chunk_max);
        assert!(
            judged(plain, &benchmark(plain), &limits())
                .distance
                .is_none(),
            "one chunk"
        );
    }

    #[test]
    fn guards_say_what_they_left_unjudged() {
        let base = benchmark("A dog, a cat and a car. It is a hat and a coat.\n");
        let text = "Not a dog but a cat. Not a car but a bus. Not a hat but a coat.\n";
        let block = judged(text, &base, &limits());
        assert_eq!(block.over, block.findings.len());
        // The benchmark lists neither word, so each stands for the shapes around it.
        assert_eq!(features(&block)[..2], ["but", "not"]);
        assert_eq!(block.findings[0].compared.count, 3);
        assert!(block.findings[0].instances[0]
            .text
            .contains("dog but a cat"));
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
            block.skipped[1].contains("word shapes and function words not judged"),
            "{:?}",
            block.skipped
        );

        let mut few = limits();
        few.min_shape_words = 19;
        let block = judged(text, &base, &few);
        assert!(block.judged && block.findings.is_empty());
        assert!(block.skipped[1].contains("18 words of prose, under the rule's 19"));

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
        let plain = ("The cat sat by it.\n", DocKind::Text);
        let base = sources(&[plain]);
        assert_eq!(base.summary.emphasis_words, 0);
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
        let base = sources(&[plain, ("The dog ran.\n", DocKind::Markdown)]);
        assert_eq!(base.summary.emphasis_words, 3);
        assert_eq!(base.marks["bold"].by_source, [None, Some(Milli(0))]);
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
