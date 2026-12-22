//! The four check kinds that report a place in the text (the fifth, `style-benchmark`, judges a
//! whole document: [`super::style`]). Each reads a parsed [`Document`] under one rule and returns findings in
//! the contract's shape; nothing here reads a file or the clock.
//!
//! - `substitution`: every word-bounded occurrence of a listed phrase, longest first where two
//!   overlap.
//! - `term-needs-gloss`: a listed term's FIRST use in the document (headings are not uses),
//!   unless that use is explained where it stands (a gloss marker within three words after the
//!   term, the term in parentheses after a plain phrase, or the term after "called", "known as"
//!   or "named"; see `glossed`) or is the text of a link
//!   (`[steward](epr:glossary)`), or stands in the text of a link within the page. The finding
//!   carries the entry's own gloss apart from its advice, marked reviewed or not. An inline code span that is exactly the term is a use of it (in
//!   markdown, where code is otherwise masked for every check).
//! - `rare-word`: the first use of a word below the frequency floor, at least `min_len`
//!   characters long, unless it is capitalised mid-sentence, an acronym, carries a digit or an
//!   inner apostrophe, is (or inflects) a word a substitution or gloss rule lists, or is a
//!   simple inflection (`-s`, `-es`, `-ies`, `-ed`, `-ied`, `-ing`, `'s`) of a known word. A
//!   hyphenated compound is known when each part is.
//! - `sentence-shape`: a sentence over `max_sentence_words` words (`sentence-words`; weight is
//!   the rule's per started eight words over the limit) and a paragraph over
//!   `max_paragraph_sentences` sentences (`paragraph-sentences`; Gherkin lines are single-line
//!   paragraphs and never count). A heading is not a sentence and is never measured.

use std::collections::{BTreeSet, HashMap};

use super::extract::{find_bounded, Document, Flat};
use super::report::{Finding, SuggestedGloss};
use super::rules::{Compiled, LoadedRule, Phrase, RuleSet};

/// The check names a finding carries.
pub const SUBSTITUTION: &str = "substitution";
pub const TERM_NEEDS_GLOSS: &str = "term-needs-gloss";
pub const RARE_WORD: &str = "rare-word";
pub const SENTENCE_WORDS: &str = "sentence-words";
pub const PARAGRAPH_SENTENCES: &str = "paragraph-sentences";
/// What a substitution entry marked `omit` suggests in addition to its replacements.
pub const OMIT: &str = "(omit)";
/// What a term without an explanation is told to do.
pub const EXPLAIN: &str = "explain it where it first appears, or link its home";
/// The longest paragraph excerpt a finding carries.
const PARAGRAPH_EXCERPT_CHARS: usize = 160;

/// Every finding of every rule in `rules`, sorted by position, then rule and check.
pub fn check(doc: &Document, rules: &RuleSet) -> Vec<Finding> {
    let listed = rules.listed_words();
    let mut out = Vec::new();
    for rule in &rules.rules {
        match &rule.compiled {
            Compiled::Substitution { entries } => substitution(doc, rule, entries, &mut out),
            Compiled::Gloss { entries, markers } => gloss(doc, rule, entries, markers, &mut out),
            Compiled::Rare {
                words,
                floor,
                min_len,
            } => {
                let list = Rare {
                    words: words.as_ref(),
                    floor: *floor,
                    min_len: *min_len,
                };
                rare(doc, rule, &list, &listed, &mut out);
            }
            Compiled::Shape {
                max_words,
                max_sentences,
            } => shape(doc, rule, *max_words, *max_sentences, &mut out),
            // A rate belongs to the document: `Engine::check_text` reports it apart.
            Compiled::Style { .. } => {}
        }
    }
    out.sort_by(|a, b| {
        (a.start, a.end, &a.rule_id, &a.check).cmp(&(b.start, b.end, &b.rule_id, &b.check))
    });
    out
}

fn finding(
    doc: &Document,
    rule: &LoadedRule,
    check: &str,
    span: (usize, usize),
    text: String,
    suggest: Vec<String>,
    weight: u32,
) -> Finding {
    Finding {
        rule_id: rule.atom.id.clone(),
        rule_ref: rule.cid.to_string(),
        check: check.to_string(),
        start: span.0,
        end: span.1,
        line: doc.line_of(span.0),
        text,
        suggest,
        suggested_gloss: None,
        weight,
    }
}

fn substitution(doc: &Document, rule: &LoadedRule, entries: &[Phrase], out: &mut Vec<Finding>) {
    for sentence in doc.sentences() {
        let mut hits: Vec<(usize, usize, usize)> = Vec::new();
        for (idx, entry) in entries.iter().enumerate() {
            for at in find_bounded(&sentence.flat.text, &entry.folded) {
                hits.push((at, entry.folded.len(), idx));
            }
        }
        hits.sort_by(|a, b| {
            (a.0, std::cmp::Reverse(a.1), a.2).cmp(&(b.0, std::cmp::Reverse(b.1), b.2))
        });
        let mut taken_to = 0;
        for (at, len, idx) in hits {
            if at < taken_to {
                continue;
            }
            taken_to = at + len;
            let entry = &entries[idx];
            let span = sentence.flat.span(at, len);
            let mut suggest = entry.suggest.clone();
            if entry.omit {
                suggest.push(OMIT.to_string());
            }
            let text = doc.excerpt(span.0, span.1);
            out.push(finding(
                doc,
                rule,
                SUBSTITUTION,
                span,
                text,
                suggest,
                rule.atom.weight,
            ));
        }
    }
}

/// Words that name the term they directly precede: "a layer called the substrate".
const NAMING: [&str; 3] = ["called ", "known as ", "named "];
/// The most words that may stand between a term and the gloss marker that explains it.
const MARKER_REACH: usize = 2;

/// Whether a term's use at `flat[at..at + len]` carries its explanation. Three shapes pass, and
/// nothing else in the sentence counts:
/// - a gloss marker starts within three words after the term, with no punctuation between
///   ("X is …", "X layer means …", "X, a …", "X (…)"); "X, which is …" does not pass;
/// - the term sits in parentheses directly after a plain phrase ("a shared lookup system (DHT)");
/// - the term directly follows "called ", "known as " or "named ".
fn glossed(flat: &str, at: usize, len: usize, markers: &[String]) -> bool {
    glossed_between(&flat[..at], &flat[at + len..], markers)
}

/// [`glossed`] over the sentence text before and after the use.
fn glossed_between(before: &str, after: &str, markers: &[String]) -> bool {
    let after_marker = markers.iter().any(|marker| {
        after.match_indices(marker.as_str()).any(|(p, _)| {
            let between = &after[..p];
            let words = between
                .split_whitespace()
                .filter(|w| w.chars().any(char::is_alphanumeric))
                .count();
            words <= MARKER_REACH
                && !between.contains(|c: char| ",;:()[]\u{2014}\u{2013}\u{1}".contains(c))
        })
    });
    // A masked stretch (a code span's own backticks) before the use is no word between.
    let before = before.trim_end_matches([' ', '\u{1}']);
    let parenthesised = before.strip_suffix('(').is_some_and(|phrase| {
        phrase
            .trim_end()
            .chars()
            .last()
            .is_some_and(char::is_alphanumeric)
    }) && after.trim_start().starts_with(')');
    let named = NAMING.iter().any(|naming| {
        let naming = naming.trim_end();
        before
            .strip_suffix(naming)
            .is_some_and(|rest| rest.is_empty() || rest.ends_with(' '))
    });
    after_marker || parenthesised || named
}

/// The sentence's folded text before and after the original byte range `span`.
fn around(flat: &Flat, span: (usize, usize)) -> (&str, &str) {
    let before = flat.origin.partition_point(|o| o.0 < span.0);
    let after = flat.origin.partition_point(|o| o.0 < span.1);
    (&flat.text[..before], &flat.text[after..])
}

fn gloss(
    doc: &Document,
    rule: &LoadedRule,
    entries: &[Phrase],
    markers: &[String],
    out: &mut Vec<Finding>,
) {
    let mut used = vec![false; entries.len()];
    for paragraph in doc.paragraphs.iter().filter(|p| !p.heading) {
        // A code span belongs to the sentence it sits in, or to the next one when it sits in
        // the masked stretch before it (a list item that opens with `term`).
        let mut from = paragraph.block_start;
        for sentence in &paragraph.sentences {
            let window = (from, sentence.end);
            from = sentence.end;
            for (idx, entry) in entries.iter().enumerate() {
                if used[idx] {
                    continue;
                }
                let len = entry.folded.len();
                let plain = find_bounded(&sentence.flat.text, &entry.folded)
                    .first()
                    .map(|at| (sentence.flat.span(*at, len), Some(*at)));
                let code = doc
                    .code
                    .iter()
                    .find(|c| c.start >= window.0 && c.start < window.1 && c.folded == entry.folded)
                    .map(|c| ((c.start, c.end), None));
                let Some((span, at)) = [plain, code]
                    .into_iter()
                    .flatten()
                    .min_by_key(|(span, _)| span.0)
                else {
                    continue;
                };
                used[idx] = true;
                let explained = match at {
                    Some(at) => glossed(&sentence.flat.text, at, len, markers),
                    None => {
                        let (before, after) = around(&sentence.flat, span);
                        glossed_between(before, after, markers)
                    }
                };
                if explained || doc.links_term(span.0, span.1) {
                    continue;
                }
                let text = doc.excerpt(span.0, span.1);
                let suggest = vec![EXPLAIN.to_string()];
                let weight = rule.atom.weight;
                out.push(Finding {
                    suggested_gloss: Some(SuggestedGloss {
                        texts: entry.suggest.clone(),
                        reviewed: entry.reviewed,
                    }),
                    ..finding(doc, rule, TERM_NEEDS_GLOSS, span, text, suggest, weight)
                });
            }
        }
    }
}

struct Rare<'a> {
    words: &'a HashMap<String, u32>,
    floor: u32,
    min_len: usize,
}

impl Rare<'_> {
    fn frequent(&self, word: &str) -> bool {
        self.words.get(word).is_some_and(|zipf| *zipf >= self.floor)
    }

    /// Known: frequent itself, or a simple inflection of a frequent word.
    fn known(&self, word: &str) -> bool {
        self.frequent(word) || stems(word).iter().any(|stem| self.frequent(stem))
    }

    /// A word to report: long enough and unknown, each hyphenated part judged alone.
    fn rare(&self, word: &str) -> bool {
        word.split('-')
            .any(|part| part.chars().count() >= self.min_len && !self.known(part))
    }
}

/// `word` with one simple inflection undone, every way it might have been made.
fn stems(word: &str) -> Vec<String> {
    let mut out = Vec::new();
    let undouble = |base: &str, out: &mut Vec<String>| {
        let chars: Vec<char> = base.chars().collect();
        if let [.., a, b] = chars.as_slice() {
            if a == b && !"aeiou".contains(*a) {
                out.push(chars[..chars.len() - 1].iter().collect());
            }
        }
    };
    if let Some(base) = word.strip_suffix("ies") {
        out.push(format!("{base}y"));
    }
    if let Some(base) = word.strip_suffix("es") {
        out.push(base.to_string());
    }
    if let Some(base) = word.strip_suffix('s') {
        out.push(base.to_string());
    }
    if let Some(base) = word.strip_suffix("ied") {
        out.push(format!("{base}y"));
    }
    for suffix in ["ed", "ing"] {
        if let Some(base) = word.strip_suffix(suffix) {
            out.push(base.to_string());
            out.push(format!("{base}e"));
            undouble(base, &mut out);
        }
    }
    out.retain(|stem| !stem.is_empty());
    out
}

fn rare(
    doc: &Document,
    rule: &LoadedRule,
    list: &Rare<'_>,
    listed: &BTreeSet<String>,
    out: &mut Vec<Finding>,
) {
    let mut seen = BTreeSet::new();
    for sentence in doc.sentences() {
        for (idx, word) in sentence.words.iter().enumerate() {
            if (word.capitalised && idx > 0) || word.acronym {
                continue;
            }
            let folded = sentence.word(word);
            let bare = folded.strip_suffix("'s").unwrap_or(folded);
            let is_listed = listed.contains(bare) || stems(bare).iter().any(|s| listed.contains(s));
            if bare.chars().any(|c| c.is_numeric() || c == '\'') || is_listed {
                continue;
            }
            if bare.chars().count() < list.min_len || !list.rare(bare) {
                continue;
            }
            if !seen.insert(bare.to_string()) {
                continue;
            }
            let span = (word.start, word.end);
            let text = doc.text[span.0..span.1].to_string();
            out.push(finding(
                doc,
                rule,
                RARE_WORD,
                span,
                text,
                Vec::new(),
                rule.atom.weight,
            ));
        }
    }
}

fn shape(
    doc: &Document,
    rule: &LoadedRule,
    max_words: usize,
    max_sentences: usize,
    out: &mut Vec<Finding>,
) {
    for paragraph in doc.paragraphs.iter().filter(|p| !p.heading) {
        for sentence in &paragraph.sentences {
            let words = sentence.words.len();
            if words <= max_words {
                continue;
            }
            let over = u32::try_from(words - max_words).unwrap_or(u32::MAX);
            let weight = rule.atom.weight.saturating_mul(over.div_ceil(8));
            let span = (sentence.start, sentence.end);
            let suggest = vec![format!(
                "{words} words; split it into sentences of {max_words} words or fewer"
            )];
            let text = doc.excerpt(span.0, span.1);
            out.push(finding(
                doc,
                rule,
                SENTENCE_WORDS,
                span,
                text,
                suggest,
                weight,
            ));
        }
        let count = paragraph.sentences.len();
        if !paragraph.alone && count > max_sentences {
            let span = (paragraph.start, paragraph.end);
            let suggest = vec![format!(
                "{count} sentences; split it into paragraphs of {max_sentences} sentences or fewer"
            )];
            let mut text = doc.excerpt(span.0, span.1);
            if text.chars().count() > PARAGRAPH_EXCERPT_CHARS {
                text = text
                    .chars()
                    .take(PARAGRAPH_EXCERPT_CHARS)
                    .collect::<String>()
                    + "…";
            }
            out.push(finding(
                doc,
                rule,
                PARAGRAPH_SENTENCES,
                span,
                text,
                suggest,
                rule.atom.weight,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prose::extract::DocKind;
    use crate::prose::tests_support::{fixture_rules, folder};

    fn run(text: &str) -> Vec<Finding> {
        let doc = Document::parse(text, DocKind::Markdown, &folder());
        check(&doc, &fixture_rules())
    }

    fn of<'a>(findings: &'a [Finding], check: &str) -> Vec<&'a Finding> {
        findings.iter().filter(|f| f.check == check).collect()
    }

    #[test]
    fn substitution_finds_word_bounded_phrases_longest_first() {
        let text = "We utilize it in order to help. Utilized? A number of utilizers prior to that.";
        let findings = run(text);
        let subs = of(&findings, SUBSTITUTION);
        let got: Vec<&str> = subs.iter().map(|f| f.text.as_str()).collect();
        assert_eq!(got, ["utilize", "in order to", "A number of", "prior to"]);
        assert_eq!(subs[1].suggest, ["to"]);
        assert_eq!(&text[subs[1].start..subs[1].end], "in order to");
        // `very` is an omit entry: its suggestions end with the omit marker.
        let findings = run("It is very plain.");
        assert_eq!(of(&findings, SUBSTITUTION)[0].suggest.last().unwrap(), OMIT);
    }

    #[test]
    fn gloss_fires_only_on_an_unexplained_first_use() {
        let findings = run("The substrate holds it. The substrate is the floor.");
        let hits = of(&findings, TERM_NEEDS_GLOSS);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].start, 4);
        // Explained on first use (marker after), so the later bare use never fires.
        assert!(of(
            &run("The substrate is the floor. The substrate holds."),
            TERM_NEEDS_GLOSS
        )
        .is_empty());
        // A marker before the term is not a gloss: "the floor, the substrate" names, not explains.
        assert_eq!(
            of(
                &run("It rests on a floor, the substrate."),
                TERM_NEEDS_GLOSS
            )
            .len(),
            1
        );
        // A term that is a link's text points at its explanation: it passes, and it was the
        // first use, so the bare use after it passes too.
        let findings = run("Read about the [substrate](epr:glossary) first. The substrate holds.");
        assert!(of(&findings, TERM_NEEDS_GLOSS).is_empty());
        let findings = run("Read about the [substrate](#substrate) first. The substrate holds.");
        assert!(of(&findings, TERM_NEEDS_GLOSS).is_empty());
        // A heading is not a use.
        let findings = run("# Substrate\n\nThe substrate is the floor.\n");
        assert!(of(&findings, TERM_NEEDS_GLOSS).is_empty());
    }

    #[test]
    fn a_gloss_counts_only_where_the_term_stands() {
        let fires = |text: &str| -> Vec<String> {
            of(&run(text), TERM_NEEDS_GLOSS)
                .iter()
                .map(|f| f.text.to_lowercase())
                .collect()
        };
        // (a) A marker within three words after the term, with no punctuation between.
        assert!(fires("The substrate is the floor.").is_empty());
        assert!(fires("The substrate layer is the floor.").is_empty());
        assert!(fires("The substrate, a shared floor, holds.").is_empty());
        assert!(fires("The substrate (the shared floor) holds.").is_empty());
        assert_eq!(
            fires("The substrate holds what the floor is."),
            ["substrate"]
        );
        assert_eq!(fires("The substrate, which is old, holds."), ["substrate"]);
        // (b) The term in parentheses directly after a plain phrase.
        assert!(fires("A shared floor (substrate) holds.").is_empty());
        assert_eq!(fires("(substrate) holds."), ["substrate"]);
        // (c) The term directly after "called", "known as" or "named".
        assert!(fires("A floor called substrate holds.").is_empty());
        assert!(fires("A floor known as substrate holds.").is_empty());
        assert!(fires("A floor named substrate holds.").is_empty());
        assert_eq!(fires("A floor renamed substrate holds."), ["substrate"]);
        // "which is <term>" is not a gloss.
        assert_eq!(
            fires("The record, which is notarized, holds."),
            ["notarized"]
        );
    }

    #[test]
    fn a_term_in_inline_code_is_a_use_and_nothing_else() {
        let gloss = |text: &str| -> Vec<(usize, String)> {
            of(&run(text), TERM_NEEDS_GLOSS)
                .iter()
                .map(|f| (f.start, f.text.clone()))
                .collect()
        };
        // README L81's shape: the code span is the first use, explained right after it, and
        // later plain uses are silent.
        let text = "- [`substrate`](./floor.md) (Latin, \"under-layer\") is a shared floor.\n\n\
                    The substrate holds.\n";
        assert!(gloss(text).is_empty(), "{:?}", gloss(text));
        // Unexplained in code: it fires at the code span, and the plain use after it is silent.
        let text = "Use `substrate` here.\n\nThe substrate holds.\n";
        assert_eq!(gloss(text), [(5, "substrate".to_string())]);
        // A span that is more than the term (a command) is not a use of the term.
        let text = "Run `epr flow` now. The epr holds.\n";
        assert_eq!(gloss(text), [(24, "epr".to_string())]);
        // Code stays masked for every other check.
        assert!(of(&run("We `utilize` it.\n"), SUBSTITUTION).is_empty());
    }

    #[test]
    fn rare_words_skip_proper_nouns_inflections_glossed_terms_and_repeats() {
        let findings = run(
            "Peculiarly, Zarathustra walked. Everything happened. The peculiarly odd \
             substrate questions hyperbolic-looking things; hyperbolic-looking again.",
        );
        let got: Vec<&str> = of(&findings, RARE_WORD)
            .iter()
            .map(|f| f.text.as_str())
            .collect();
        assert_eq!(got, ["Peculiarly", "hyperbolic-looking"]);
        // A word a substitution rule lists is that rule's to report, never counted twice.
        let findings = run("Peculiarly, we utilize leverage and utilized everything.");
        let got: Vec<&str> = of(&findings, RARE_WORD)
            .iter()
            .map(|f| f.text.as_str())
            .collect();
        assert_eq!(got, ["Peculiarly"]);
        assert!(stems("happened").contains(&"happen".to_string()));
        assert!(stems("running").contains(&"run".to_string()));
        assert!(stems("studies").contains(&"study".to_string()));
    }

    #[test]
    fn sentence_shape_flags_long_sentences_and_paragraphs() {
        let long = std::iter::repeat_n("word", 34)
            .collect::<Vec<_>>()
            .join(" ")
            + ".";
        let findings = run(&long);
        let hits = of(&findings, SENTENCE_WORDS);
        assert_eq!(hits.len(), 1);
        // 34 words is 9 over 25: two started blocks of eight, at the fixture's weight 2.
        assert_eq!(hits[0].weight, 4);
        let paragraph = "One. Two. Three. Four. Five. Six.";
        assert_eq!(of(&run(paragraph), PARAGRAPH_SENTENCES).len(), 1);
        assert!(of(&run("One. Two. Three. Four. Five."), PARAGRAPH_SENTENCES).is_empty());
    }
}
