//! Prose-only extraction: which bytes of a `.md`, `.feature` or `.txt` document a reader reads as
//! prose, how they group into paragraphs and sentences, and the folded, word-bounded view the
//! checks scan.
//!
//! The masking follows `.claude/scripts/_lib/absolutes.py` (`_mask_md`, `_mask_feature`): a
//! per-byte keep map, so every offset a check reports indexes the bytes the author wrote. Not
//! prose in Markdown: frontmatter, fenced blocks, inline code, blockquotes (testimony), quoted
//! speech, link targets and bare URLs, HTML tags and comments, tables, rules and link
//! definitions. In a Gherkin feature: tags, tables, doc strings, the language pragma and curly
//! quoted speech (a `#` comment is the story's narrative and is read). A `.txt` is all prose.
//!
//! Each kept sentence is folded by the frame ontology's [`Folder`] (lowercase, NFKC,
//! confusables) into a [`Flat`] string whose whitespace runs collapse to one space; a run that
//! crosses non-prose bytes collapses to [`GAP`], so no phrase matches across a code span. Every
//! folded byte remembers the original byte span it came from. A word is a run of letters, digits
//! and hyphens (a hyphen is part of a word), with an apostrophe allowed between two letters.

use std::path::Path;

use crate::frames::{lines_with_offsets, Folder};

/// Stands in a [`Flat`] for whitespace that crosses non-prose bytes.
pub const GAP: &str = " \u{1} ";

/// Abbreviations whose closing period never ends a sentence.
const ABBREVIATIONS: &[&str] = &[
    "e.g", "i.e", "eg", "ie", "vs", "cf", "mr", "mrs", "ms", "dr", "st", "no", "fig", "al",
    "approx",
];

/// The document kinds the checker reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocKind {
    Markdown,
    Feature,
    Text,
}

impl DocKind {
    /// The kind of a path by its extension, or `None` for a file the checker does not read.
    pub fn of(path: &Path) -> Option<Self> {
        match path.extension().and_then(|ext| ext.to_str()) {
            Some("md") => Some(Self::Markdown),
            Some("feature") => Some(Self::Feature),
            Some("txt") => Some(Self::Text),
            _ => None,
        }
    }
}

/// How a line takes part in paragraph grouping.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    /// Continues the current paragraph, or starts one.
    Prose,
    /// A paragraph of its own (a Gherkin line).
    Alone,
    /// A Markdown heading: a paragraph of its own, and never a term's first use.
    Heading,
    /// Starts a new paragraph (a list item).
    Item,
    /// Ends the current paragraph and is not prose (a fence, a table row, a quote).
    Break,
}

/// The folded, whitespace-collapsed text of one sentence, with the original byte span of every
/// folded byte.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Flat {
    pub text: String,
    pub origin: Vec<(usize, usize)>,
}

impl Flat {
    fn push(&mut self, piece: &str, origin: (usize, usize)) {
        self.text.push_str(piece);
        for _ in 0..piece.len() {
            self.origin.push(origin);
        }
    }

    /// The original byte span of the folded range `[at, at + len)`.
    pub fn span(&self, at: usize, len: usize) -> (usize, usize) {
        (self.origin[at].0, self.origin[at + len - 1].1)
    }
}

/// One word of a sentence: its folded form is `flat.text[at..at + len]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    pub at: usize,
    pub len: usize,
    pub start: usize,
    pub end: usize,
    /// The original word begins with an uppercase letter.
    pub capitalised: bool,
    /// The original word carries two or more uppercase letters (an acronym such as `EPR`).
    pub acronym: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sentence {
    pub start: usize,
    pub end: usize,
    pub flat: Flat,
    pub words: Vec<Word>,
}

impl Sentence {
    pub fn word<'a>(&'a self, word: &Word) -> &'a str {
        &self.flat.text[word.at..word.at + word.len]
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paragraph {
    /// Where the paragraph's block begins: before its first sentence when the block opens with
    /// masked text (a list item's leading code span).
    pub block_start: usize,
    pub start: usize,
    pub end: usize,
    /// A heading or a Gherkin line: a paragraph of one line.
    pub alone: bool,
    /// A Markdown heading.
    pub heading: bool,
    pub sentences: Vec<Sentence>,
}

/// A document split into prose paragraphs and sentences.
#[derive(Debug, Clone)]
pub struct Document {
    pub kind: DocKind,
    pub text: String,
    pub keep: Vec<bool>,
    pub line_starts: Vec<usize>,
    pub paragraphs: Vec<Paragraph>,
    /// Markdown link labels: a term that is one points at its own explanation.
    pub links: Vec<LinkLabel>,
    /// Inline code spans (markdown): masked for every check, but the gloss rule counts a span
    /// that is exactly a listed term as a use of it.
    pub code: Vec<CodeSpan>,
}

/// The words a link label may add to a term and still be that term's own link.
const ARTICLES: [&str; 3] = ["a", "an", "the"];

/// The label of one Markdown link: its byte range, and whether the target is on the same page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkLabel {
    pub start: usize,
    pub end: usize,
    pub in_page: bool,
}

/// One inline code span: the byte range of its content (inside the backticks), folded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeSpan {
    pub start: usize,
    pub end: usize,
    pub folded: String,
}

impl Document {
    pub(crate) fn parse(text: &str, kind: DocKind, folder: &Folder) -> Self {
        let mut spans = Vec::new();
        let (keep, roles) = match kind {
            DocKind::Markdown => mask_markdown(text, &mut spans),
            DocKind::Feature => mask_feature(text),
            DocKind::Text => mask_text(text),
        };
        let code = spans
            .into_iter()
            .map(|(start, end)| CodeSpan {
                start,
                end,
                folded: fold_phrase(&text[start..end], folder),
            })
            .collect();
        let mut keep = keep;
        blank_urls_and_paths(text, &mut keep);
        let links = match kind {
            DocKind::Markdown => link_labels(text),
            DocKind::Feature | DocKind::Text => Vec::new(),
        };
        let masked = apply(text, &keep);
        let lines = lines_with_offsets(text);
        let mut blocks: Vec<(usize, usize, bool, bool)> = Vec::new();
        let mut open: Option<(usize, usize)> = None;
        for ((start, line), role) in lines.iter().zip(&roles) {
            let end = start + line.len();
            let blank = masked[*start..end].trim().is_empty();
            if blank || *role == Role::Break {
                blocks.extend(open.take().map(|(s, e)| (s, e, false, false)));
                continue;
            }
            match role {
                Role::Alone | Role::Heading => {
                    blocks.extend(open.take().map(|(s, e)| (s, e, false, false)));
                    blocks.push((*start, end, true, *role == Role::Heading));
                }
                Role::Item => {
                    blocks.extend(open.take().map(|(s, e)| (s, e, false, false)));
                    open = Some((*start, end));
                }
                Role::Prose | Role::Break => match open.as_mut() {
                    Some((_, e)) => *e = end,
                    None => open = Some((*start, end)),
                },
            }
        }
        blocks.extend(open.take().map(|(s, e)| (s, e, false, false)));

        let mut paragraphs = Vec::new();
        for (start, end, alone, heading) in blocks {
            let sentences: Vec<Sentence> = split_sentences(&masked, start, end)
                .into_iter()
                .map(|(s, e)| {
                    let flat = flatten(&masked, &keep, folder, s, e);
                    let words = words(&flat, text);
                    Sentence {
                        start: s,
                        end: e,
                        flat,
                        words,
                    }
                })
                .filter(|sentence| !sentence.words.is_empty())
                .collect();
            if let (Some(first), Some(last)) = (sentences.first(), sentences.last()) {
                paragraphs.push(Paragraph {
                    block_start: start,
                    start: first.start,
                    end: last.end,
                    alone,
                    heading,
                    sentences,
                });
            }
        }
        Self {
            kind,
            text: text.to_string(),
            keep,
            line_starts: lines.iter().map(|(offset, _)| *offset).collect(),
            paragraphs,
            links,
            code,
        }
    }

    /// The 1-based line holding byte `at`.
    pub fn line_of(&self, at: usize) -> usize {
        self.line_starts.partition_point(|start| *start <= at)
    }

    /// The original bytes `[start, end)` with every whitespace run collapsed to one space.
    pub fn excerpt(&self, start: usize, end: usize) -> String {
        self.text[start..end]
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Sentences outside headings: the denominator of the long-sentence share.
    pub fn prose_sentences(&self) -> impl Iterator<Item = &Sentence> {
        self.paragraphs
            .iter()
            .filter(|p| !p.heading)
            .flat_map(|p| p.sentences.iter())
    }

    /// Whether a term at `[start, end)` links to its explanation: it is the whole text of a link
    /// (an article and emphasis or code marks aside), or it stands anywhere in the text of a link
    /// within the page.
    pub fn links_term(&self, start: usize, end: usize) -> bool {
        let around = |link: &LinkLabel| [&self.text[link.start..start], &self.text[end..link.end]];
        self.links
            .iter()
            .filter(|link| link.start <= start && end <= link.end)
            .any(|link| {
                let whole = around(link).iter().all(|rest| {
                    rest.split(|c: char| c.is_whitespace() || "*_`".contains(c))
                        .all(|w| w.is_empty() || ARTICLES.contains(&w.to_lowercase().as_str()))
                });
                link.in_page || whole
            })
    }

    pub fn sentences(&self) -> impl Iterator<Item = &Sentence> {
        self.paragraphs.iter().flat_map(|p| p.sentences.iter())
    }

    pub fn word_count(&self) -> usize {
        self.sentences().map(|s| s.words.len()).sum()
    }
}

/// Fold `phrase` exactly as a sentence is folded (every byte prose).
pub(crate) fn fold_phrase(phrase: &str, folder: &Folder) -> String {
    let keep = vec![true; phrase.len()];
    flatten(phrase, &keep, folder, 0, phrase.len()).text
}

/// A word character: a letter, a digit or a hyphen.
pub fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '-'
}

/// Whether the folded `phrase` may match at `[at, at + len)` of `flat`: no word character (or an
/// apostrophe joining one) touches it on either side.
pub fn bounded(flat: &str, at: usize, len: usize) -> bool {
    let before: Vec<char> = flat[..at].chars().rev().take(2).collect();
    let after: Vec<char> = flat[at + len..].chars().take(2).collect();
    let joins = |near: &[char]| match near {
        [c, ..] if is_word_char(*c) => true,
        ['\'', c, ..] => c.is_alphanumeric(),
        _ => false,
    };
    !joins(&before) && !joins(&after)
}

/// Every word-bounded occurrence of the folded `phrase` in `flat`, as folded byte offsets.
pub fn find_bounded(flat: &str, phrase: &str) -> Vec<usize> {
    if phrase.is_empty() {
        return Vec::new();
    }
    flat.match_indices(phrase)
        .map(|(at, _)| at)
        .filter(|at| bounded(flat, *at, phrase.len()))
        .collect()
}

fn blank(keep: &mut [bool], start: usize, end: usize) {
    let end = end.min(keep.len());
    for slot in keep.iter_mut().take(end).skip(start) {
        *slot = false;
    }
}

/// `text` with every non-prose byte (other than a newline) replaced by a space. Masks only ever
/// cover whole characters, so the result is valid UTF-8 of the same byte length.
fn apply(text: &str, keep: &[bool]) -> String {
    let mut out = String::with_capacity(text.len());
    for (at, c) in text.char_indices() {
        if keep[at] || c == '\n' {
            out.push(c);
        } else {
            out.extend(std::iter::repeat_n(' ', c.len_utf8()));
        }
    }
    out
}

/// Blank `open … close` pairs within one line (`[start, end)` of `text`).
fn blank_pairs(text: &str, keep: &mut [bool], start: usize, end: usize, open: &str, close: &str) {
    let line = &text[start..end];
    let mut from = 0;
    while let Some(at) = line[from..].find(open) {
        let opened = from + at;
        let inner = opened + open.len();
        match line[inner..].find(close) {
            Some(len) => {
                let closed = inner + len + close.len();
                blank(keep, start + opened, start + closed);
                from = closed;
            }
            None => break,
        }
    }
}

/// Blank inline code (a run of N backticks up to the next run of exactly N) in `[start, end)`,
/// recording each span's trimmed content range.
fn blank_code_spans(
    text: &str,
    keep: &mut [bool],
    start: usize,
    end: usize,
    spans: &mut Vec<(usize, usize)>,
) {
    let bytes = text.as_bytes();
    let mut i = start;
    while i < end {
        if bytes[i] != b'`' {
            i += 1;
            continue;
        }
        let mut run = i;
        while run < end && bytes[run] == b'`' {
            run += 1;
        }
        let width = run - i;
        let mut j = run;
        let mut closed = None;
        while j < end {
            if bytes[j] == b'`' {
                let mut k = j;
                while k < end && bytes[k] == b'`' {
                    k += 1;
                }
                if k - j == width {
                    closed = Some(k);
                    break;
                }
                j = k;
            } else {
                j += 1;
            }
        }
        match closed {
            Some(k) => {
                blank(keep, i, k);
                let inner = &text[run..k - width];
                let lead = inner.len() - inner.trim_start().len();
                let content = inner.trim();
                if !content.is_empty() {
                    spans.push((run + lead, run + lead + content.len()));
                }
                i = k;
            }
            None => i = run,
        }
    }
}

/// Blank link targets (`](…)`), bare URLs and HTML tags (`<a …>`, `</a>`, `<!…>`) in one line.
fn blank_links_and_tags(text: &str, keep: &mut [bool], start: usize, end: usize) {
    blank_pairs(text, keep, start, end, "](", ")");
    let line = &text[start..end];
    for scheme in ["https://", "http://"] {
        let mut from = 0;
        while let Some(at) = line[from..].find(scheme) {
            let s = from + at;
            let e = line[s..]
                .find(char::is_whitespace)
                .map_or(line.len(), |len| s + len);
            blank(keep, start + s, start + e);
            from = e;
        }
    }
    let bytes = line.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        let next = bytes[i + 1];
        if bytes[i] == b'<' && (next.is_ascii_alphabetic() || next == b'/' || next == b'!') {
            if let Some(len) = line[i..].find('>') {
                blank(keep, start + i, start + i + len + 1);
                i += len + 1;
                continue;
            }
        }
        i += 1;
    }
}

/// Characters stripped from the front of a token before it is judged as a URL or a path.
const TOKEN_LEAD: &[char] = &[
    '(', '[', '{', '<', '"', '\'', '\u{201c}', '\u{2018}', '*', '_',
];
/// Characters stripped from the end of a token before it is judged.
const TOKEN_TRAIL: &[char] = &[
    ')', ']', '}', '>', '"', '\'', '\u{201d}', '\u{2019}', '*', '_', '.', ',', ';', ':', '!', '?',
];

/// A token that names a location, not a word: a URL (`scheme://…`, `www.…`), a path (a slash
/// with a dot, an underscore, a second slash, or a leading `/`, `./`, `../`, `~/` or trailing
/// `/`), or a dotted name ending in a 2–10 letter label (`elohim.host`, `README.md`). A single
/// slash between words (`and/or`) and an abbreviation (`e.g.`) are words.
fn is_location(core: &str) -> bool {
    if core.contains("://") || core.starts_with("www.") {
        return true;
    }
    if core.contains('/') {
        let slashes = core.matches('/').count();
        return slashes >= 2
            || core.contains('.')
            || core.contains('_')
            || core.starts_with('/')
            || core.starts_with('~')
            || core.ends_with('/');
    }
    let labels: Vec<&str> = core.split('.').collect();
    labels.len() >= 2
        && labels
            .iter()
            .all(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        && labels[0].len() >= 2
        && labels.last().is_some_and(|l| {
            (2..=10).contains(&l.len()) && l.chars().all(|c| c.is_ascii_alphabetic())
        })
}

/// Blank URLs, paths and dotted names in every document kind: each run of still-kept,
/// non-whitespace bytes is judged with its brackets and punctuation trimmed, so a term inside
/// `https://elohim.host/epr/…` or `elohim/eprfs/epr-cli` never fires.
fn blank_urls_and_paths(text: &str, keep: &mut [bool]) {
    let mut run: Option<usize> = None;
    let judge = |keep: &mut [bool], s: usize, e: usize| {
        let token = &text[s..e];
        let core = token.trim_start_matches(TOKEN_LEAD);
        let lead = token.len() - core.len();
        let core = core.trim_end_matches(TOKEN_TRAIL);
        if !core.is_empty() && is_location(core) {
            blank(keep, s + lead, s + lead + core.len());
        }
    };
    for (at, c) in text.char_indices() {
        let inside = keep[at] && !c.is_whitespace();
        match (inside, run) {
            (true, None) => run = Some(at),
            (false, Some(s)) => {
                judge(keep, s, at);
                run = None;
            }
            _ => {}
        }
    }
    if let Some(s) = run {
        judge(keep, s, text.len());
    }
}

/// The labels of `[label](target)` and `[label][reference]` links, line by line. An image's alt
/// text is not one.
fn link_labels(text: &str) -> Vec<LinkLabel> {
    let mut out = Vec::new();
    for (start, line) in lines_with_offsets(text) {
        let mut from = 0;
        while let Some(at) = line[from..].find(']') {
            let close = from + at;
            from = close + 1;
            let target = &line[from..];
            if !target.starts_with(['(', '[']) || target[1..].starts_with([')', ']']) {
                continue;
            }
            let Some(open) = line[..close].rfind('[') else {
                continue;
            };
            if line[..open].ends_with('!') {
                continue;
            }
            out.push(LinkLabel {
                start: start + open + 1,
                end: start + close,
                in_page: target.starts_with("(#"),
            });
        }
    }
    out
}

/// Blank `<!-- … -->` comments anywhere, across lines.
fn blank_comments(text: &str, keep: &mut [bool]) {
    let mut from = 0;
    while let Some(at) = text[from..].find("<!--") {
        let s = from + at;
        let e = text[s + 4..]
            .find("-->")
            .map_or(text.len(), |len| s + 4 + len + 3);
        blank(keep, s, e);
        from = e;
    }
}

/// The byte length of a list marker (`- `, `* `, `+ `, `1. `, `1) `, with an optional task box)
/// at the start of `stripped`, or `None`.
fn list_marker(stripped: &str) -> Option<usize> {
    let bytes = stripped.as_bytes();
    let mut len = if matches!(bytes, [b'-' | b'*' | b'+', b' ', ..]) {
        2
    } else {
        let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
        if digits == 0 || digits > 9 {
            return None;
        }
        match bytes.get(digits..digits + 2) {
            Some([b'.' | b')', b' ']) => digits + 2,
            _ => return None,
        }
    };
    let rest = &stripped[len..];
    if rest.starts_with("[ ] ") || rest.starts_with("[x] ") || rest.starts_with("[X] ") {
        len += 4;
    }
    Some(len)
}

/// A thematic break or a setext underline: three or more of one of `-=*_`, spaces allowed.
fn is_rule(stripped: &str) -> bool {
    let marks: Vec<char> = stripped.chars().filter(|c| !c.is_whitespace()).collect();
    marks.len() >= 3
        && matches!(marks[0], '-' | '=' | '*' | '_')
        && marks.iter().all(|c| *c == marks[0])
}

fn mask_markdown(text: &str, spans: &mut Vec<(usize, usize)>) -> (Vec<bool>, Vec<Role>) {
    let mut keep = vec![true; text.len()];
    let lines = lines_with_offsets(text);
    let mut roles = vec![Role::Prose; lines.len()];
    let mut frontmatter_end = 0;
    if text.starts_with("---\n") {
        frontmatter_end = text[3..]
            .find("\n---")
            .map_or(text.len(), |at| (3 + at + 4).min(text.len()));
        blank(&mut keep, 0, frontmatter_end);
    }
    let mut fence: Option<&str> = None;
    for (idx, (start, line)) in lines.iter().enumerate() {
        let (start, end) = (*start, start + line.len());
        if start < frontmatter_end {
            roles[idx] = Role::Break;
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        let stripped = line.trim_start();
        if let Some(marker) = fence {
            blank(&mut keep, start, end);
            roles[idx] = Role::Break;
            if stripped.starts_with(marker) {
                fence = None;
            }
            continue;
        }
        if let Some(marker) = ["```", "~~~"].into_iter().find(|m| stripped.starts_with(m)) {
            fence = Some(marker);
            blank(&mut keep, start, end);
            roles[idx] = Role::Break;
            continue;
        }
        let definition = stripped.starts_with('[') && stripped.contains("]: ");
        if stripped.starts_with('>') || stripped.starts_with('|') || is_rule(stripped) || definition
        {
            blank(&mut keep, start, end);
            roles[idx] = Role::Break;
            continue;
        }
        let hashes = stripped.bytes().take_while(|b| *b == b'#').count();
        if (1..=6).contains(&hashes) && matches!(stripped.as_bytes().get(hashes), None | Some(b' '))
        {
            blank(&mut keep, start + indent, start + indent + hashes);
            roles[idx] = Role::Heading;
        } else if let Some(len) = list_marker(stripped) {
            blank(&mut keep, start + indent, start + indent + len);
            roles[idx] = Role::Item;
        }
        blank_code_spans(text, &mut keep, start, end, spans);
        blank_links_and_tags(text, &mut keep, start, end);
        blank_pairs(text, &mut keep, start, end, "\u{201c}", "\u{201d}");
        blank_pairs(text, &mut keep, start, end, "\"", "\"");
    }
    blank_comments(text, &mut keep);
    (keep, roles)
}

fn mask_feature(text: &str) -> (Vec<bool>, Vec<Role>) {
    let mut keep = vec![true; text.len()];
    let lines = lines_with_offsets(text);
    let mut roles = vec![Role::Alone; lines.len()];
    let mut in_doc = false;
    for (idx, (start, line)) in lines.iter().enumerate() {
        let (start, end) = (*start, start + line.len());
        let stripped = line.trim();
        if stripped.starts_with("\"\"\"") || stripped.starts_with("```") {
            in_doc = !in_doc;
            blank(&mut keep, start, end);
            roles[idx] = Role::Break;
            continue;
        }
        if in_doc
            || stripped.starts_with('@')
            || stripped.starts_with('|')
            || stripped.starts_with("# language:")
        {
            blank(&mut keep, start, end);
            roles[idx] = Role::Break;
            continue;
        }
        if stripped.starts_with('#') {
            // A story's `#` comments are its narrative preamble: read, with the marker blanked.
            let hash = line.find('#').unwrap_or(0);
            blank(&mut keep, start + hash, start + hash + 1);
        }
        // Straight-quoted step arguments are UI copy under assertion (read); curly quotes are a
        // person's speech in the narrative (testimony, not read).
        blank_pairs(text, &mut keep, start, end, "\u{201c}", "\u{201d}");
    }
    (keep, roles)
}

fn mask_text(text: &str) -> (Vec<bool>, Vec<Role>) {
    let mut keep = vec![true; text.len()];
    let lines = lines_with_offsets(text);
    let mut roles = vec![Role::Prose; lines.len()];
    for (idx, (start, line)) in lines.iter().enumerate() {
        let indent = line.len() - line.trim_start().len();
        if let Some(len) = list_marker(line.trim_start()) {
            blank(&mut keep, start + indent, start + indent + len);
            roles[idx] = Role::Item;
        }
    }
    (keep, roles)
}

/// The word (letters and inner periods) that ends just before byte `at` of `masked`, lowercased.
fn word_before(masked: &str, at: usize) -> String {
    let word: String = masked[..at]
        .chars()
        .rev()
        .take_while(|c| c.is_alphanumeric() || *c == '.')
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    word.trim_matches('.').to_lowercase()
}

/// Sentence ranges in the paragraph `[start, end)` of `masked`. A sentence ends at `.`, `!` or
/// `?` (with any closing quotes or brackets) followed by whitespace, unless the period closes an
/// abbreviation or an initial. The next word may start lowercase (`… commitments. imagodei holds
/// …` is two sentences).
fn split_sentences(masked: &str, start: usize, end: usize) -> Vec<(usize, usize)> {
    let chars: Vec<(usize, char)> = masked[start..end]
        .char_indices()
        .map(|(i, c)| (start + i, c))
        .collect();
    let trimmed_end =
        |from: usize, to: usize| -> usize { masked[from..to].trim_end().len() + from };
    let mut out = Vec::new();
    let mut open: Option<usize> = None;
    let mut i = 0;
    while i < chars.len() {
        let (at, c) = chars[i];
        let Some(sentence) = open else {
            if !c.is_whitespace() {
                open = Some(at);
            } else {
                i += 1;
            }
            continue;
        };
        if !matches!(c, '.' | '!' | '?') {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < chars.len() && matches!(chars[j].1, '.' | '!' | '?') {
            j += 1;
        }
        while j < chars.len()
            && matches!(
                chars[j].1,
                '"' | '\'' | '\u{201d}' | '\u{2019}' | ')' | ']' | '*' | '_'
            )
        {
            j += 1;
        }
        if j < chars.len() && !chars[j].1.is_whitespace() {
            i = j;
            continue;
        }
        let close = chars.get(j).map_or(end, |(offset, _)| *offset);
        let next = chars[j..].iter().find(|(_, c)| !c.is_whitespace());
        let abbreviation = c == '.' && {
            let word = word_before(masked, at);
            ABBREVIATIONS.contains(&word.as_str())
                || (word.chars().count() == 1 && word.chars().all(char::is_alphabetic))
        };
        if next.is_none() || !abbreviation {
            out.push((sentence, close));
            open = None;
        }
        i = j;
    }
    if let Some(sentence) = open {
        let close = trimmed_end(sentence, end);
        if close > sentence {
            out.push((sentence, close));
        }
    }
    out
}

/// Fold `masked[start..end]` and collapse its whitespace.
fn flatten(masked: &str, keep: &[bool], folder: &Folder, start: usize, end: usize) -> Flat {
    let (shadow, _) = folder.shadow(&masked[start..end], start, usize::MAX);
    let mut flat = Flat::default();
    let mut gap: Option<(bool, (usize, usize))> = None;
    let mut buf = [0u8; 4];
    for (i, c) in shadow.folded.char_indices() {
        let origin = shadow.origin[i];
        let masked_here = !keep[origin.0];
        if c.is_whitespace() || masked_here {
            let pending = gap.get_or_insert((false, origin));
            pending.0 |= masked_here;
            continue;
        }
        if let Some((crossed, at)) = gap.take() {
            if !flat.text.is_empty() {
                flat.push(if crossed { GAP } else { " " }, at);
            }
        }
        let c = match c {
            '\u{2019}' | '\u{2018}' => '\'',
            other => other,
        };
        flat.push(c.encode_utf8(&mut buf), origin);
    }
    flat
}

/// The words of a folded sentence. `text` is the original document (for capitalisation).
fn words(flat: &Flat, text: &str) -> Vec<Word> {
    let chars: Vec<(usize, char)> = flat.text.char_indices().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let joined = |k: usize| {
            let c = chars[k].1;
            is_word_char(c)
                || (c == '\''
                    && k > 0
                    && chars[k - 1].1.is_alphanumeric()
                    && chars.get(k + 1).is_some_and(|(_, n)| n.is_alphanumeric()))
        };
        if !joined(i) {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < chars.len() && joined(j) {
            j += 1;
        }
        let (mut a, mut b) = (i, j);
        while a < b && matches!(chars[a].1, '-' | '\'') {
            a += 1;
        }
        while b > a && matches!(chars[b - 1].1, '-' | '\'') {
            b -= 1;
        }
        if a < b && chars[a..b].iter().any(|(_, c)| c.is_alphabetic()) {
            let at = chars[a].0;
            let len = chars.get(b).map_or(flat.text.len(), |(o, _)| *o) - at;
            let (start, end) = flat.span(at, len);
            let original = &text[start..end];
            out.push(Word {
                at,
                len,
                start,
                end,
                capitalised: original.chars().next().is_some_and(char::is_uppercase),
                acronym: original.chars().filter(|c| c.is_uppercase()).count() >= 2,
            });
        }
        i = j;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prose::tests_support::folder;

    fn doc(text: &str, kind: DocKind) -> Document {
        Document::parse(text, kind, &folder())
    }

    fn sentences(text: &str, kind: DocKind) -> Vec<String> {
        let d = doc(text, kind);
        d.sentences().map(|s| d.excerpt(s.start, s.end)).collect()
    }

    #[test]
    fn non_ascii_offsets_index_the_original_bytes() {
        let text = "Café naïve — the ﬁnal Ｗord, in\norder to go.";
        let d = doc(text, DocKind::Text);
        let s = d.sentences().next().unwrap();
        let hits = find_bounded(&s.flat.text, "in order to");
        assert_eq!(hits.len(), 1);
        let (start, end) = s.flat.span(hits[0], "in order to".len());
        assert_eq!(&text[start..end], "in\norder to");
        // NFKC folds the ligature and the fullwidth letter; the spans still index the original.
        let fin = find_bounded(&s.flat.text, "final");
        let (start, end) = s.flat.span(fin[0], "final".len());
        assert_eq!(&text[start..end], "ﬁnal");
        let word = find_bounded(&s.flat.text, "word");
        let (start, end) = s.flat.span(word[0], "word".len());
        assert_eq!(&text[start..end], "Ｗord");
        assert_eq!(d.line_of(start), 1);
        assert_eq!(d.line_of(text.find("order").unwrap()), 2);
    }

    #[test]
    fn code_spans_and_fences_are_not_prose() {
        let text = "Run `in order to` now.\n\n```\nin order to\n```\n\nPlain text here.\n";
        let d = doc(text, DocKind::Markdown);
        assert!(d
            .sentences()
            .all(|s| find_bounded(&s.flat.text, "in order to").is_empty()));
        assert_eq!(
            sentences(text, DocKind::Markdown),
            ["Run `in order to` now.", "Plain text here."]
        );
        // The masked span is a gap a phrase cannot cross.
        let d = doc("Say in `x` order to go.", DocKind::Markdown);
        let s = d.sentences().next().unwrap();
        assert!(s.flat.text.contains(GAP));
        assert!(find_bounded(&s.flat.text, "in order to").is_empty());
    }

    #[test]
    fn tables_frontmatter_quotes_comments_and_links_are_not_prose() {
        let text =
            "---\ntitle: in order to\n---\n# Heading words\n\n| in order to | x |\n|---|---|\n\
                    > in order to quote\n\nSee [the guide](https://x.example/in-order-to) and \
                    https://in.order.to <!-- in order to --> \"in order to\" \u{201c}in order \
                    to\u{201d}.\n";
        let d = doc(text, DocKind::Markdown);
        for s in d.sentences() {
            assert!(
                find_bounded(&s.flat.text, "in order to").is_empty(),
                "{}",
                s.flat.text
            );
        }
        let got = sentences(text, DocKind::Markdown);
        assert_eq!(got[0], "Heading words");
        assert!(d.paragraphs[0].alone && d.paragraphs[0].heading);
        assert!(got[1].starts_with("See [the guide]"));
        assert_eq!(d.paragraphs.len(), 2);
    }

    #[test]
    fn feature_files_skip_tags_tables_and_doc_strings() {
        let text = "@tag in order to\nFeature: Plain\n  # narrative in order to read\n  \
                    Scenario: one\n    Given a \"in order to\" label\n    \"\"\"\n    in order to\n    \
                    \"\"\"\n    | in order to |\n";
        let d = doc(text, DocKind::Feature);
        let hits: usize = d
            .sentences()
            .map(|s| find_bounded(&s.flat.text, "in order to").len())
            .sum();
        // The narrative comment and the straight-quoted UI copy are read; the rest is not.
        assert_eq!(hits, 2);
        assert!(d.paragraphs.iter().all(|p| p.alone));
    }

    #[test]
    fn words_are_hyphen_and_apostrophe_aware() {
        let d = doc(
            "The always-on node's EPR isn't never-ending -- right.",
            DocKind::Text,
        );
        let s = d.sentences().next().unwrap();
        let words: Vec<&str> = s.words.iter().map(|w| s.word(w)).collect();
        assert_eq!(
            words,
            [
                "the",
                "always-on",
                "node's",
                "epr",
                "isn't",
                "never-ending",
                "right"
            ]
        );
        assert!(s.words[3].acronym && s.words[3].capitalised);
        assert!(find_bounded(&s.flat.text, "never").is_empty());
        assert!(find_bounded(&s.flat.text, "always").is_empty());
        assert!(find_bounded(&s.flat.text, "node").is_empty());
        // An en dash folds to a hyphen through the ontology's confusables.
        let d = doc("A self\u{2013}hosted peer.", DocKind::Text);
        let s = d.sentences().next().unwrap();
        assert_eq!(s.word(&s.words[1]), "self-hosted");
    }

    #[test]
    fn sentences_split_on_terminal_punctuation_but_not_abbreviations() {
        assert_eq!(
            sentences(
                "It works, e.g. here. Dr. Smith said so! Did he? (Yes.) J. Doe agreed. end",
                DocKind::Text
            ),
            [
                "It works, e.g. here.",
                "Dr. Smith said so!",
                "Did he?",
                "(Yes.)",
                "J. Doe agreed.",
                "end",
            ]
        );
        assert_eq!(
            sentences("Version 1.5 ships. Next one.", DocKind::Text),
            ["Version 1.5 ships.", "Next one."]
        );
    }

    #[test]
    fn paragraphs_break_at_blank_lines_headings_and_list_items() {
        let text =
            "One line\ncontinues here.\n\n- item one\n- item two\n  continued.\n## Head\nAfter.";
        let d = doc(text, DocKind::Markdown);
        let paragraphs: Vec<String> = d
            .paragraphs
            .iter()
            .map(|p| d.excerpt(p.start, p.end))
            .collect();
        assert_eq!(
            paragraphs,
            [
                "One line continues here.",
                "item one",
                "item two continued.",
                "Head",
                "After."
            ]
        );
    }

    #[test]
    fn urls_paths_and_dotted_names_are_not_prose_in_every_kind() {
        let text =
            "See https://elohim.host/epr/evolution-of-trust and elohim/eprfs/epr-cli/src or \
                    (./epr/x), read README.md at elohim.host. Keep and/or epr, e.g. here.";
        for kind in [DocKind::Text, DocKind::Feature, DocKind::Markdown] {
            let d = doc(text, kind);
            let hits = |phrase: &str| -> usize {
                d.sentences()
                    .map(|s| find_bounded(&s.flat.text, phrase).len())
                    .sum()
            };
            assert_eq!(hits("epr"), 1, "{kind:?}: only the bare word");
            assert_eq!(
                hits("and/or"),
                1,
                "{kind:?}: a slash between words is prose"
            );
            assert_eq!(hits("readme"), 0, "{kind:?}");
            assert_eq!(hits("host"), 0, "{kind:?}");
            assert_eq!(hits("e.g"), 1, "{kind:?}: an abbreviation is prose");
        }
    }

    #[test]
    fn markdown_link_targets_are_masked_and_labels_recorded() {
        let text = "Read [the epr story](./docs/epr.md) or [why](https://x.example/epr) and \
                    [Steward](#steward).";
        let d = doc(text, DocKind::Markdown);
        let s = d.sentences().next().unwrap();
        assert_eq!(
            find_bounded(&s.flat.text, "epr").len(),
            1,
            "{}",
            s.flat.text
        );
        let label = text.find("Steward").unwrap();
        assert!(d.links_term(label, label + "Steward".len()));
        let story = text.find("epr story").unwrap();
        assert!(!d.links_term(story, story + 3));

        let links = |text: &str| {
            let at = text.find("epr").unwrap();
            doc(text, DocKind::Markdown).links_term(at, at + 3)
        };
        assert!(links("Read [epr](epr:glossary) now."));
        assert!(links("Read [the **epr**](./docs/x.md) now."));
        assert!(links("Read [`epr`][home] now."));
        assert!(links("Read [an epr story](#epr) now."));
        assert!(!links("See ![epr](./x.png) now."));
        assert!(!links("Read [epr] now."));
        assert!(!links("Read [epr]() now."));
    }
}
