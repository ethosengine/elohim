//! Checkbox-station extraction — the native port of `decompose.py`'s `checkbox-tasks` method.
//!
//! A spec or plan's `- [ ]` / `- [x]` stations ARE its gap list. The memory kit extracted them with
//! `decompose.py` and parked the result in `.claude/memory-kit/gap-items/<slug>.json`, which the
//! projector then read back. That indirection is the thing station two removes: the doc is the
//! source, so `epr flow project` reads the doc.
//!
//! **CHECKED ≠ VERIFIED.** A ticked box is never evidence of done. [`decompose`] still reads `[x]` as
//! `CLAIMED` for the working list the scope reconciler and placement budget count, but nothing is
//! minted from a tick any more: a station's state is computed from the ledger (station-identity
//! design §6), and [`stations`] reads the box as display only.
//!
//! **Two readings of one document.** [`decompose`] is the positional working list (`<slug>#n`).
//! [`stations`] returns only the NAMED lines, `- [ ] **<Name>** — <title> (serves <habit>)`, whose
//! identity is `(habit, name)` and survives every edit to the plan; that is what `epr flow project`
//! mints and every reader joins on (`super::stations`).
//!
//! Extraction is heading-agnostic on purpose: every checkbox in the document is a station, wherever
//! it sits. The `## Delivery stations` heading this repository's plans use is a convention, not a
//! parser input — a plan that names its stations under a different heading still decomposes, and a
//! plan that grows a second station list does not silently lose half of it. The requirement-bullet
//! FALLBACK is the arm that reads headings, and only when a doc has no checkboxes at all.
//!
//! Regex-free by construction. Every matcher below is a hand-written scan against the exact Python
//! pattern quoted above it, because adding a regex dependency to buy back six patterns would put a
//! new crate in the resolution path of a tool the SessionStart hooks shell out to.

use std::path::Path;

use super::env_scope;

/// The gap-count above which a doc is a runaway — `decompose.py`'s `THRESHOLD`. A doc past it should
/// be SPLIT, never silently truncated: the count is reported, every item is kept.
pub const THRESHOLD: usize = 40;

/// Which extraction arm produced the items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// `- [ ]` / `- [x]` stations anywhere in the doc.
    CheckboxTasks,
    /// Bullets under a requirement-style heading — the fallback when there are no checkboxes.
    RequirementBullets,
    /// No machine-extractable structure. Honest absence: this doc needs agent decomposition.
    None,
}

impl Method {
    pub fn as_str(self) -> &'static str {
        match self {
            Method::CheckboxTasks => "checkbox-tasks",
            Method::RequirementBullets => "requirement-bullets",
            Method::None => "none",
        }
    }
}

/// One extracted station.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gap {
    /// `<parent-dir>__<stem>#<n>` — the same id the kit minted, so a native id and a gap-items id
    /// name the same station.
    pub id: String,
    pub text: String,
    /// 1-based source line, the `cites:` locator's `#L<n>`.
    pub line: usize,
    /// `OPEN` (unticked) or `CLAIMED` (ticked — a claim awaiting verification).
    pub state: GapState,
    /// Per-gap `@requires:<cap>` overrides. Empty means "inherit the doc default".
    pub requires_env: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GapState {
    Open,
    Claimed,
}

impl GapState {
    pub fn as_str(self) -> &'static str {
        match self {
            GapState::Open => "OPEN",
            GapState::Claimed => "CLAIMED",
        }
    }
}

/// One document's decomposition.
#[derive(Debug, Clone)]
pub struct Decomposition {
    pub slug: String,
    pub method: Method,
    pub items: Vec<Gap>,
    /// The doc-level `requires_env` — the inheritance default for every gap.
    pub doc_requires_env: Vec<String>,
}

impl Decomposition {
    pub fn open(&self) -> usize {
        self.items
            .iter()
            .filter(|g| g.state == GapState::Open)
            .count()
    }

    pub fn claimed(&self) -> usize {
        self.items.len() - self.open()
    }

    /// Whether the doc is past the runaway threshold — reported, never acted on.
    pub fn runaway(&self) -> bool {
        self.items.len() > THRESHOLD
    }
}

/// `<parent-dir-name>__<file-stem>` — surface-prefixed so two docs with the same stem in different
/// directories (`plans/CLAUDE.md` vs `specs/CLAUDE.md`) do not collide on one id namespace.
pub fn slug_for(path: &Path) -> String {
    let parent = path
        .parent()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let stem = path
        .file_stem()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    format!("{parent}__{stem}")
}

/// Decompose one document's text. `slug` is normally [`slug_for`] of its path.
pub fn decompose(slug: &str, text: &str, doc_requires_env: Vec<String>) -> Decomposition {
    let mut items = Vec::new();
    let mut seen: Vec<String> = Vec::new();

    // 1) checkbox tasks — the primary arm, heading-agnostic.
    for (index, line) in text.lines().enumerate() {
        let Some((ticked, body)) = checkbox(line) else {
            continue;
        };
        push_item(
            &mut items,
            &mut seen,
            body,
            line,
            index + 1,
            if ticked {
                GapState::Claimed
            } else {
                GapState::Open
            },
            MetaOrder::BeforeTagStrip,
        );
    }
    let mut method = Method::CheckboxTasks;

    // 2) fallback: requirement bullets under a requirement-style heading.
    if items.is_empty() {
        method = Method::RequirementBullets;
        let mut in_req = false;
        for (index, line) in text.lines().enumerate() {
            if let Some(heading) = heading(line) {
                in_req = requirement_heading(heading);
                continue;
            }
            if !in_req {
                continue;
            }
            let Some(body) = bullet(line) else { continue };
            push_item(
                &mut items,
                &mut seen,
                body,
                line,
                index + 1,
                GapState::Open,
                MetaOrder::AfterTagStrip,
            );
        }
    }
    if items.is_empty() {
        method = Method::None;
    }

    for (n, item) in items.iter_mut().enumerate() {
        item.id = format!("{slug}#{}", n + 1);
    }

    Decomposition {
        slug: slug.to_string(),
        method,
        items,
        doc_requires_env,
    }
}

/// One NAMED checkbox line: a station declaration (station-identity design §5).
///
/// Unlike a [`Gap`], a station carries no position and no state in its identity: its address is
/// `<habit>/<name>`, read off the line itself, so appending, ticking, inserting or rewording
/// elsewhere in the document never moves it. `ticked` is the box as typed, kept for display and
/// the tick guard only; the state a reader shows is computed from the ledger.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StationLine {
    /// The token before the first ` — `, `**` stripped, in `[A-Za-z0-9][A-Za-z0-9.-]*`.
    pub name: String,
    /// The habit as written: the line's own `(serves …)` suffix, else the frontmatter's single
    /// `serves` habit. Not yet resolved against any declaration — [`super::stations`] does that.
    pub habit: String,
    /// 1-based source line.
    pub line: usize,
    /// The box as typed. Never state: a tick is display only.
    pub ticked: bool,
    /// The title after the dash, cleaned, without the `(serves …)` suffix.
    pub title: String,
    /// Per-line `@requires:<cap>` tags.
    pub requires_env: Vec<String>,
    /// The short digest of the station's declaration and check (its paragraph and the first
    /// following `Verify:` paragraph), the cite seal's short form over that span (§6).
    pub wording: String,
    /// The span the digest covers, kept so a reader can judge a sealed digest against it with
    /// the cite seal's own verdict rule.
    pub span: String,
}

/// A NAMED checkbox line that cannot be placed under exactly one habit. Reported by line, never
/// minted as a station; it keeps its positional working item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnplacedLine {
    pub line: usize,
    pub reason: String,
}

/// Every named station of one document, plus the checkbox lines that could not be placed.
#[derive(Debug, Clone, Default)]
pub struct StationLines {
    pub stations: Vec<StationLine>,
    pub unplaced: Vec<UnplacedLine>,
}

/// The named checkbox lines of one document (station-identity design §5).
///
/// [`decompose`] stays the working list the scope reconciler and the placement budget read; this
/// returns only the lines that DECLARE a station. The grammar is `- [ ] **?<Name>**? — <title>…`;
/// the habit is the line's `(serves <habit>)` suffix, else the frontmatter's `serves` when it names
/// exactly one habit. A named line with no habit, or more than one, is reported as unplaced. A line
/// with no name is not a station at all: it stays a positional working item (§5).
pub fn stations(text: &str, frontmatter: &super::Frontmatter) -> StationLines {
    let lines: Vec<&str> = text.lines().collect();
    let lent = lent_habit(frontmatter);
    let mut out = StationLines::default();
    for (index, raw) in lines.iter().enumerate() {
        let Some((ticked, body)) = checkbox(raw) else {
            continue;
        };
        let line = index + 1;
        // A checkbox with no name keeps today's behaviour (§5): it is a positional working item
        // read through `decompose`, never a station and never an unplaced station.
        let Some(name) = station_name(body) else {
            continue;
        };
        let habit = match serves_suffix(body) {
            Err(reason) => {
                out.unplaced.push(UnplacedLine { line, reason });
                continue;
            }
            Ok(Some(habit)) => habit,
            Ok(None) => match &lent {
                Ok(habit) => habit.clone(),
                Err(reason) => {
                    out.unplaced.push(UnplacedLine {
                        line,
                        reason: format!("station `{name}` has no `(serves …)` suffix and {reason}"),
                    });
                    continue;
                }
            },
        };
        let span = wording_span(&lines, index);
        out.stations.push(StationLine {
            title: station_title(body),
            requires_env: env_scope::requires_tags(raw),
            wording: wording_digest(&span),
            span,
            name,
            habit,
            line,
            ticked,
        });
    }
    out
}

/// The frontmatter's `serves`, lent to suffix-less lines only when it names exactly one habit.
fn lent_habit(frontmatter: &super::Frontmatter) -> Result<String, String> {
    let mut named: Vec<String> = frontmatter.list("serves").to_vec();
    if let Some(scalar) = frontmatter.get("serves") {
        named.push(scalar.to_string());
    }
    named.retain(|h| !h.trim().is_empty());
    match named.as_slice() {
        [one] => Ok(one.trim().to_string()),
        [] => Err("the frontmatter names no `serves` habit".into()),
        many => Err(format!(
            "the frontmatter `serves` names {} habits, so it lends none",
            many.len()
        )),
    }
}

/// The name: the token before the first ` — ` (space, em dash, space), `**` stripped.
fn station_name(body: &str) -> Option<String> {
    let (token, _) = body.split_once(" — ")?;
    let name = token.replace("**", "");
    let name = name.trim();
    let mut chars = name.chars();
    let first = chars.next()?;
    if !first.is_ascii_alphanumeric() {
        return None;
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') {
        return None;
    }
    Some(name.to_string())
}

/// The title after the dash, with the `(serves …)` suffix and markup removed. Display only.
fn station_title(body: &str) -> String {
    let rest = body.split_once(" — ").map_or(body, |(_, rest)| rest);
    let rest = match suffix_span(rest) {
        Some((at, _)) => &rest[..at],
        None => rest,
    };
    clean(&env_scope::strip_requires_tags(rest))
}

/// A declared station's title read as a plan line's title is read (markup, trailing tags and
/// whitespace runs set aside), so the two compare for `differs from the declaration` (design
/// 2026-12-10 §8).
pub fn title_words(title: &str) -> String {
    clean(&env_scope::strip_requires_tags(title))
}

/// A checkbox body with its trailing `(serves …)` suffix removed, every other byte kept: the
/// form `epr flow station adopt` compares and copies (design 2026-12-10 §8).
pub fn without_serves(body: &str) -> String {
    let mut tags = String::new();
    let mut tail = body.trim_end();
    while let Some((head, last)) = tail.rsplit_once([' ', '\t']) {
        if !last.starts_with("@requires:") {
            break;
        }
        tags = format!(" {last}{tags}");
        tail = head.trim_end();
    }
    match suffix_span(body) {
        Some((at, _)) => format!("{}{tags}", body[..at].trim_end()),
        None => body.to_string(),
    }
}

/// The line range (0-based, end exclusive) of the `Verify:` paragraph [`wording_span`] reads for
/// the station at `station`, when there is one: the paragraph `epr flow station adopt` moves.
pub fn verify_paragraph(lines: &[&str], station: usize) -> Option<(usize, usize)> {
    let mut at = paragraph_end(lines, station);
    let mut paragraph_start = true;
    while at < lines.len() {
        let line = lines[at];
        if is_heading(line) {
            return None;
        }
        if let Some((_, body)) = checkbox(line) {
            if station_name(body).is_some() {
                return None;
            }
        }
        if line.trim().is_empty() {
            paragraph_start = true;
            at += 1;
            continue;
        }
        if paragraph_start && opens_verify(line) {
            return Some((at, paragraph_end(lines, at)));
        }
        paragraph_start = false;
        at += 1;
    }
    None
}

/// [`after_box`] for a caller outside this module: a checkbox line without its box prefix.
pub fn after_box_of(line: &str) -> &str {
    after_box(line)
}

/// The trailing `(serves …)` group of a checkbox body: its byte offset and its inner text.
///
/// Only the LAST token of the line counts, after the title and any closing `**` (ruled
/// 2026-12-09): a `(serves …)` anywhere else is title prose, so rewording a title can never move a
/// station to another habit. Trailing `@requires:` tags are line metadata, read by their own
/// parser and stripped from the title, so they may follow the suffix.
fn suffix_span(body: &str) -> Option<(usize, &str)> {
    let mut tail = body.trim_end();
    while let Some((head, last)) = tail.rsplit_once([' ', '\t']) {
        if !last.starts_with("@requires:") {
            break;
        }
        tail = head.trim_end();
    }
    let inner_and_close = tail.strip_suffix(')')?;
    let at = inner_and_close.rfind("(serves ")?;
    // The suffix opens a token of its own: preceded by whitespace or by the bold name's closing
    // `**` (P1d, finding 8). `explain(serves b)` is prose, not a suffix.
    let before = &inner_and_close[..at];
    if !(before.is_empty() || before.ends_with(char::is_whitespace) || before.ends_with("**")) {
        return None;
    }
    let inner = &inner_and_close[at + "(serves ".len()..];
    if inner.contains(['(', ')']) {
        return None;
    }
    Some((at, inner))
}

/// The line's own `(serves <habit>)` suffix. Its own parser, because `requires_tags` stops at `/`
/// and `#`, and both are significant in `<gitlink-path>#<id>`.
///
/// `Ok(None)` is no suffix; an `Err` names why the suffix cannot place the line under exactly one
/// habit (an empty one, or a list).
fn serves_suffix(body: &str) -> Result<Option<String>, String> {
    let Some((_, inner)) = suffix_span(body) else {
        return Ok(None);
    };
    let habit = inner.trim();
    if habit.is_empty() {
        return Err("the `(serves …)` suffix names no habit".into());
    }
    if habit.contains(|c: char| c == ',' || c.is_whitespace()) {
        return Err(format!(
            "the `(serves {habit})` suffix names more than one habit; a station serves exactly one"
        ));
    }
    if !habit
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "-_./#".contains(c))
    {
        return Err(format!(
            "the `(serves {habit})` suffix is not a habit id or `<gitlink-path>#<id>`"
        ));
    }
    Ok(Some(habit.to_string()))
}

/// Whether a line is a heading (any ATX depth) — a paragraph and a span both stop at one. The
/// stations file reads headings by this same rule (`stations_file`).
pub(crate) fn is_heading(line: &str) -> bool {
    let trimmed = line.trim_start();
    let hashes = trimmed.chars().take_while(|c| *c == '#').count();
    hashes > 0 && trimmed[hashes..].starts_with([' ', '\t'])
}

/// Whether a line opens a `Verify:` paragraph, bold or not, at any indent.
fn opens_verify(line: &str) -> bool {
    let trimmed = line.trim_start();
    let trimmed = trimmed.strip_prefix("**").unwrap_or(trimmed);
    trimmed.starts_with("Verify:") || trimmed.starts_with("Verify**:")
}

/// The paragraph that starts at `start` (inclusive): it runs to the first blank line, the next
/// checkbox line, or the next heading.
fn paragraph_end(lines: &[&str], start: usize) -> usize {
    let mut end = start + 1;
    while end < lines.len() {
        let line = lines[end];
        if line.trim().is_empty() || checkbox(line).is_some() || is_heading(line) {
            break;
        }
        end += 1;
    }
    end
}

/// The span the wording digest covers (§6): the station's own paragraph, from just after the
/// box, plus the first paragraph after it that opens with `Verify:` and lies before the next
/// station declaration or heading. Nothing else — `State:` paragraphs, journals and neighbouring
/// stations are outside it, and so is the box character.
pub fn wording_span(lines: &[&str], station: usize) -> String {
    // The span's bytes as written, minus the box prefix: no line is trimmed, so a Markdown hard
    // break (two trailing spaces) is part of the wording it changes (ruled 2026-12-09).
    let mut span: Vec<String> = Vec::new();
    span.push(after_box(lines[station]).to_string());
    let end = paragraph_end(lines, station);
    span.extend(lines[station + 1..end].iter().map(|l| (*l).to_string()));
    let mut at = end;
    let mut paragraph_start = true;
    while at < lines.len() {
        let line = lines[at];
        if is_heading(line) {
            break;
        }
        if let Some((_, body)) = checkbox(line) {
            if station_name(body).is_some() {
                break;
            }
        }
        if line.trim().is_empty() {
            paragraph_start = true;
            at += 1;
            continue;
        }
        if paragraph_start && opens_verify(line) {
            let verify_end = paragraph_end(lines, at);
            span.push(String::new());
            span.extend(lines[at..verify_end].iter().map(|l| (*l).to_string()));
            break;
        }
        paragraph_start = false;
        at += 1;
    }
    span.join("\n")
}

/// A checkbox line without its box prefix (`- [ ] `), every other byte kept.
fn after_box(line: &str) -> &str {
    let Some(close) = line.find(']') else {
        return line;
    };
    line[close + 1..].trim_start_matches([' ', '\t'])
}

/// The cite seal's short form over a span: `BlobCid::compute_raw(canonical_body(span))`, short.
pub fn wording_digest(span: &str) -> String {
    eprfs_core::BlobCid::compute_raw(super::canonical_body(span).as_bytes())
        .short_fingerprint()
        .unwrap_or_default()
}

/// Where the meta filter sits relative to the `@requires:` tag strip.
///
/// The two extraction arms differ, and the difference is the kit's, not a tidy-up opportunity. The
/// checkbox arm tests META on the text WITH its tag still attached; the bullet arm strips the tag
/// first and tests what remains. It matters exactly when a tag's own characters would trip a meta
/// phrase, and transcribing one ordering onto both arms would silently admit or drop items the kit
/// does the opposite with. Named as an enum rather than a bool so a reader learns which is which
/// from the call site.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MetaOrder {
    /// `decompose.py` checkbox arm: `clean` → META → strip tags.
    BeforeTagStrip,
    /// `decompose.py` requirement-bullet arm: `clean` → strip tags → META.
    AfterTagStrip,
}

/// Clean → (META and tag strip, in the arm's order) → dedupe → push.
fn push_item(
    items: &mut Vec<Gap>,
    seen: &mut Vec<String>,
    body: &str,
    raw_line: &str,
    line: usize,
    state: GapState,
    meta_order: MetaOrder,
) {
    let text = clean(body);
    if text.is_empty() {
        return;
    }
    // The tags are read from the WHOLE raw line, matching `_es.requires_tags(line)`.
    let tags = env_scope::requires_tags(raw_line);
    let strip = |text: &str| {
        if tags.is_empty() {
            text.to_string()
        } else {
            env_scope::strip_requires_tags(text)
        }
    };
    let text = match meta_order {
        MetaOrder::BeforeTagStrip => {
            if is_meta(&text) {
                return;
            }
            strip(&text)
        }
        MetaOrder::AfterTagStrip => {
            let stripped = strip(&text);
            if stripped.is_empty() || is_meta(&stripped) {
                return;
            }
            stripped
        }
    };
    if text.is_empty() {
        return;
    }
    // Dedupe by the first 80 chars of the lowercased text — a doc that restates a station in its
    // summary yields one gap, not two.
    let key: String = text.to_lowercase().chars().take(80).collect();
    if seen.contains(&key) {
        return;
    }
    seen.push(key);
    items.push(Gap {
        id: String::new(), // assigned after the whole list is known
        text,
        line,
        state,
        requires_env: tags,
    });
}

/// `^\s*[-*]\s*\[([ xX])\]\s+(.*\S)\s*$` → `(ticked, body)`.
fn checkbox(line: &str) -> Option<(bool, &str)> {
    let rest = line.trim_start();
    let rest = rest.strip_prefix('-').or_else(|| rest.strip_prefix('*'))?;
    let rest = rest.trim_start_matches([' ', '\t']);
    let rest = rest.strip_prefix('[')?;
    let mark = rest.chars().next()?;
    if mark != ' ' && mark != 'x' && mark != 'X' {
        return None;
    }
    let rest = rest[mark.len_utf8()..].strip_prefix(']')?;
    // `\s+` — at least one space must follow the bracket.
    if !rest.starts_with([' ', '\t']) {
        return None;
    }
    let body = rest.trim();
    if body.is_empty() {
        return None;
    }
    Some((mark != ' ', body))
}

/// `^#{1,4}\s+(.*\S)\s*$` — an ATX heading, one to four hashes.
fn heading(line: &str) -> Option<&str> {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    if !(1..=4).contains(&hashes) {
        return None;
    }
    let rest = &line[hashes..];
    if !rest.starts_with([' ', '\t']) {
        return None;
    }
    let body = rest.trim();
    if body.is_empty() {
        None
    } else {
        Some(body)
    }
}

/// `^\s*[-*]\s+(.*\S)\s*$` — a plain bullet.
fn bullet(line: &str) -> Option<&str> {
    let rest = line.trim_start();
    let rest = rest.strip_prefix('-').or_else(|| rest.strip_prefix('*'))?;
    if !rest.starts_with([' ', '\t']) {
        return None;
    }
    let body = rest.trim();
    if body.is_empty() {
        None
    } else {
        Some(body)
    }
}

/// `re.sub(r"\s+", " ", re.sub(r"`|\*\*|__", "", s)).strip().rstrip(".")`.
fn clean(value: &str) -> String {
    let mut stripped = String::with_capacity(value.len());
    let bytes = value.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            i += 1;
            continue;
        }
        if i + 1 < bytes.len() && (bytes[i] == b'*' || bytes[i] == b'_') && bytes[i + 1] == bytes[i]
        {
            i += 2;
            continue;
        }
        // Copy one whole UTF-8 char.
        let ch_len = utf8_len(bytes[i]);
        stripped.push_str(&value[i..i + ch_len]);
        i += ch_len;
    }
    let collapsed = stripped.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.trim().trim_end_matches('.').to_string()
}

fn utf8_len(first: u8) -> usize {
    match first {
        0x00..=0x7F => 1,
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        _ => 4,
    }
}

/// `\b(atomic commit|tdd|self-review|no tbd|no placeholder|cargo fmt|clippy|run the|spec coverage|
/// scenario shapes?|definition of done|rustflags)\b`, case-insensitive.
///
/// `scenario shapes?` is spelled as two literals here — checking `scenario shape` alone with a right
/// word boundary would REFUSE the plural, so the alternation is the honest transcription.
const META_PHRASES: [&str; 13] = [
    "atomic commit",
    "tdd",
    "self-review",
    "no tbd",
    "no placeholder",
    "cargo fmt",
    "clippy",
    "run the",
    "spec coverage",
    "scenario shapes",
    "scenario shape",
    "definition of done",
    "rustflags",
];

fn is_meta(text: &str) -> bool {
    let lower = text.to_lowercase();
    META_PHRASES
        .iter()
        .any(|phrase| contains_word(&lower, phrase))
}

/// `\b(requirement|acceptance|task|gate|component|deliverable|criteria|must)\b`, case-insensitive.
///
/// The word boundaries are the kit's, and they are narrower than they look: `\brequirement\b` does
/// NOT match "Requirements", nor `\btask\b` "Tasks", because the trailing `s` is a word character.
/// That is transcribed rather than corrected — this arm exists only as a fallback for docs with no
/// checkboxes, and "widening" it here would make the native gap set diverge from every id already
/// minted under the kit's reading.
const REQ_WORDS: [&str; 8] = [
    "requirement",
    "acceptance",
    "task",
    "gate",
    "component",
    "deliverable",
    "criteria",
    "must",
];

fn requirement_heading(text: &str) -> bool {
    let lower = text.to_lowercase();
    REQ_WORDS.iter().any(|word| contains_word(&lower, word))
}

/// `\b<needle>\b` over an already-lowercased haystack. A word character is `[A-Za-z0-9_]`, matching
/// Python's `\w` for the ASCII phrases above.
fn contains_word(haystack: &str, needle: &str) -> bool {
    let hb = haystack.as_bytes();
    let nb = needle.as_bytes();
    if nb.is_empty() || nb.len() > hb.len() {
        return false;
    }
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    // A boundary is only required on a side whose OWN edge character is a word character —
    // `\bself-review\b` opens on `s` and closes on `w`, but `\b-x\b` would not demand one on the left.
    let need_left = word(nb[0]);
    let need_right = word(nb[nb.len() - 1]);
    for start in 0..=(hb.len() - nb.len()) {
        if &hb[start..start + nb.len()] != nb {
            continue;
        }
        let left_ok = !need_left || start == 0 || !word(hb[start - 1]);
        let end = start + nb.len();
        let right_ok = !need_right || end == hb.len() || !word(hb[end]);
        if left_ok && right_ok {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checkbox_stations_mint_ids_and_states() {
        let doc = "## Delivery stations\n\n- [ ] first station\n- [x] second station\n";
        let d = decompose("plans__x", doc, vec![]);
        assert_eq!(d.method, Method::CheckboxTasks);
        assert_eq!(d.items.len(), 2);
        assert_eq!(d.items[0].id, "plans__x#1");
        assert_eq!(d.items[0].state, GapState::Open);
        assert_eq!(d.items[0].line, 3);
        assert_eq!(d.items[1].id, "plans__x#2");
        assert_eq!(d.items[1].state, GapState::Claimed);
    }

    #[test]
    fn a_checked_box_is_claimed_never_fulfilled() {
        let d = decompose("plans__x", "- [X] done, allegedly\n", vec![]);
        assert_eq!(d.items[0].state, GapState::Claimed);
        assert_eq!(d.claimed(), 1);
        assert_eq!(d.open(), 0);
    }

    #[test]
    fn extraction_is_heading_agnostic() {
        // No `## Delivery stations` heading at all — the stations still extract.
        let d = decompose("plans__x", "prose\n\n* [ ] a station\n", vec![]);
        assert_eq!(d.items.len(), 1);
        assert_eq!(d.method, Method::CheckboxTasks);
    }

    #[test]
    fn meta_chatter_is_filtered_before_the_tag_is_stripped() {
        let doc = "- [ ] cargo fmt and clippy\n- [ ] real work @requires:shem\n";
        let d = decompose("plans__x", doc, vec![]);
        assert_eq!(d.items.len(), 1);
        assert_eq!(d.items[0].text, "real work");
        assert_eq!(d.items[0].requires_env, vec!["shem"]);
    }

    #[test]
    fn duplicate_text_yields_one_gap() {
        let d = decompose("plans__x", "- [ ] same thing\n- [ ] same thing\n", vec![]);
        assert_eq!(d.items.len(), 1);
    }

    #[test]
    fn markup_is_cleaned_the_way_the_kit_cleans_it() {
        assert_eq!(
            clean("`code`  **bold**  __x__ trailing."),
            "code bold x trailing"
        );
        assert_eq!(clean("multi\tspaced   words"), "multi spaced words");
    }

    #[test]
    fn the_fallback_arm_reads_requirement_headings_with_the_kits_boundaries() {
        // "Acceptance criteria" matches; "Requirements" does NOT (the trailing `s` kills `\b`).
        let doc = "## Requirements\n- not extracted\n\n## Acceptance criteria\n- extracted\n";
        let d = decompose("specs__y", doc, vec![]);
        assert_eq!(d.method, Method::RequirementBullets);
        assert_eq!(d.items.len(), 1);
        assert_eq!(d.items[0].text, "extracted");
        assert_eq!(d.items[0].state, GapState::Open);
    }

    #[test]
    fn the_two_arms_order_the_meta_filter_differently_because_the_kit_does() {
        // The checkbox arm tests META on the text WITH its tag; the bullet arm strips first. Only
        // an item whose META phrase lives inside the tag can tell them apart, and both readings are
        // pinned so a future tidy-up cannot collapse them onto one.
        let checkbox = decompose(
            "plans__x",
            "- [ ] real work @requires:clippy-lane\n",
            vec![],
        );
        assert!(
            checkbox.items.is_empty(),
            "the checkbox arm sees `clippy` inside the tag and filters the item"
        );
        let bullet = decompose(
            "specs__y",
            "## Acceptance criteria\n- real work @requires:clippy-lane\n",
            vec![],
        );
        assert_eq!(
            bullet.items.len(),
            1,
            "the bullet arm strips the tag first, so the same item survives"
        );
        assert_eq!(bullet.items[0].text, "real work");
        assert_eq!(bullet.items[0].requires_env, vec!["clippy-lane"]);
    }

    #[test]
    fn a_doc_with_no_structure_decomposes_to_nothing_rather_than_a_guess() {
        let d = decompose("specs__y", "# Title\n\nJust prose.\n", vec![]);
        assert_eq!(d.method, Method::None);
        assert!(d.items.is_empty());
    }

    #[test]
    fn the_slug_is_surface_prefixed() {
        assert_eq!(
            slug_for(Path::new("genesis/docs/superpowers/plans/2026-09-10-x.md")),
            "plans__2026-09-10-x"
        );
        assert_eq!(
            slug_for(Path::new("genesis/docs/superpowers/specs/CLAUDE.md")),
            "specs__CLAUDE"
        );
    }

    #[test]
    fn word_boundaries_match_pythons() {
        assert!(contains_word("run the gate", "run the"));
        assert!(!contains_word("overrun there", "run the"));
        assert!(contains_word("acceptance criteria", "acceptance"));
        assert!(!contains_word("requirements", "requirement"));
        assert!(!contains_word("tasks", "task"));
    }

    #[test]
    fn the_runaway_threshold_is_reported_not_enforced() {
        let doc: String = (0..THRESHOLD + 1)
            .map(|n| format!("- [ ] station number {n}\n"))
            .collect();
        let d = decompose("plans__big", &doc, vec![]);
        assert_eq!(d.items.len(), THRESHOLD + 1);
        assert!(d.runaway());
    }
}
