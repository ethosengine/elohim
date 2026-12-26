//! The stations file: a habit's stations, declared beside its atom as
//! `<dir>/.epr-meta/<id>.stations.md`, and the `ProcessSpec` derived from it (design
//! `genesis/docs/superpowers/specs/2026-12-10-station-is-a-stage-of-its-habits-process-design.md`,
//! §3 and §4, with the landing-1 grammar addendum of 2026-12-10).
//!
//! [`parse`] is a pure function of the habit id read from the file name and the file's bytes. It
//! returns the whole declaration, or every parse error in file order, each with a 1-based line
//! number counted from the file's first line, and no partial result. [`load`] reads a file from
//! disk and adds the caller's check that `<id>.habit.md` sits in the same directory.
//!
//! [`recipe`] builds the registry's existing [`Recipe`] with §4's ordering already applied, and
//! [`process_spec`] calls the existing [`Recipe::to_process_spec`] on it, which copies stages and
//! edges in the order given. Format version 1 is fixed by the derived CIDs the test
//! `tests/flow_stations_file.rs` pins: a change that moves those bytes is a new
//! `epr-stations-version`.
//!
//! The check of §5 (`flow/station_check.rs`) reads it through [`load_from`]. Format 2 adds
//! `Satisfies:` outside the process and wording. A v1 reader still treats it as prose.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::path::Path;

use cid::Cid;
use elohim_epr_rea::{atom_cid, ProcessSpec};
use serde::Serialize;

use super::env_scope::{parse_requires_env_list, parse_requires_env_scalar};
use super::gaps::{is_heading, wording_digest};
use super::registry::{Recipe, RecipeEdge, RecipeStage};
use super::{parse_frontmatter, FlowResult};

/// Default format for newly created files without backlog links.
pub const FORMAT_VERSION: u32 = 1;
/// First format where `Satisfies:` is a typed paragraph.
pub const BACKLOG_FORMAT: u32 = 2;
/// The file name suffix after the habit id.
pub const FILE_SUFFIX: &str = ".stations.md";
/// The reserved stage every habit's process starts from (§4).
pub const RED: &str = "red";
/// The reserved stage every habit's process ends at (§4).
pub const GREEN: &str = "green";
/// The `artifact_kind` of a declared station's stage.
pub const STATION_ARTIFACT_KIND: &str = "station-evidence";
/// The `artifact_kind` of the reserved `red` and `green` stages.
pub const HABIT_STATUS_ARTIFACT_KIND: &str = "habit-status";
/// The heading that opens the retired list, exactly.
pub const RETIRED_HEADING: &str = "## Retired";

/// Every rule a stations file can break. The kebab-case spelling is stable: the concern canon
/// and the seam registry name the parse verdict by these codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Rule {
    /// The path is not `<id>.stations.md` (the caller's check).
    NotAStationsFile,
    /// The file could not be read (the caller's check).
    Unreadable,
    /// No `<id>.habit.md` beside the file (the caller's check).
    HabitAtomMissing,
    /// A line ends in `\r`.
    CarriageReturn,
    /// The file does not open with a `---` frontmatter fence.
    FrontmatterMissing,
    /// The frontmatter fence is never closed.
    FrontmatterUnclosed,
    /// No `epr-stations-version`.
    FormatVersionMissing,
    /// An `epr-stations-version` other than 1 or 2.
    FormatVersionUnknown,
    /// No `habit`.
    HabitMissing,
    /// A `habit` that is not a habit id.
    HabitInvalid,
    /// A `habit` different from the id in the file name.
    HabitMismatch,
    /// No `version`.
    VersionMissing,
    /// A `version` that is not a whole number in `1..=u32::MAX`, written as bare digits.
    VersionInvalid,
    /// `## Retired` appears more than once.
    RetiredHeadingRepeated,
    /// A heading other than exactly `## Retired` whose text is "retired".
    RetiredHeadingMisspelt,
    /// A column-0 `- **` line that is not `- **<Name>** — <title>`.
    StationLineMalformed,
    /// A column-0 item with marker `*` or `+`, then spaces or tabs, whose text starts with `**`.
    StationMarker,
    /// A column-0 checkbox item (`- [ ]`, `- [x]`, `- [X]`) whose text starts with `**`: a plan
    /// line, and a declaration carries no state.
    CheckboxInDeclaration,
    /// Inside a station's block, an `After:`, `Checks:` or `Was:` line that does not open its
    /// paragraph. A `Verify:` line is exempt.
    TypedInsideParagraph,
    /// A trailing `@requires:` tag whose capability is not `[a-z0-9][a-z0-9-]*`.
    RequiresMalformed,
    /// A `@requires:` anywhere on a station line but at its end.
    RequiresMisplaced,
    /// A trailing `(serves …)` suffix: the file names the habit.
    ServesSuffix,
    /// A name used twice, in the live list or across it and `## Retired`.
    NameDuplicate,
    /// `red` or `green` used as a station name.
    NameReserved,
    /// A retired item that is not `- **<Name>** — <reason>` with a reason and no tags.
    RetiredItemMalformed,
    /// A typed paragraph in a retired item's block.
    RetiredTypedParagraph,
    /// A kind of typed paragraph repeated for one station.
    TypedRepeated,
    /// An empty entry in a typed list.
    EntryEmpty,
    /// An entry listed twice in one typed paragraph.
    EntryDuplicate,
    /// An `After:` entry that is not a live station of this file.
    AfterUnknown,
    /// `After:` entries that make a cycle.
    AfterCycle,
    /// A `Was:` entry that names the station itself.
    WasSelf,
    /// A `Was:` entry that is neither a name nor `<habit>/<name>`.
    WasMalformed,
    /// A `Checks:` entry in neither spelling of §6.
    ChecksMalformed,
    /// A `Checks:` entry spelt `habit:…`, which only the derivation writes.
    ChecksReserved,
    /// A noncanonical or malformed backlog address in `Satisfies:`.
    SatisfiesMalformed,
    /// A commitment to repair planning cannot discharge a product intent.
    RemediationBinding,
}

impl Rule {
    /// The rule's stable kebab-case code.
    pub fn as_str(self) -> &'static str {
        match self {
            Rule::NotAStationsFile => "not-a-stations-file",
            Rule::Unreadable => "unreadable",
            Rule::HabitAtomMissing => "habit-atom-missing",
            Rule::CarriageReturn => "carriage-return",
            Rule::FrontmatterMissing => "frontmatter-missing",
            Rule::FrontmatterUnclosed => "frontmatter-unclosed",
            Rule::FormatVersionMissing => "format-version-missing",
            Rule::FormatVersionUnknown => "format-version-unknown",
            Rule::HabitMissing => "habit-missing",
            Rule::HabitInvalid => "habit-invalid",
            Rule::HabitMismatch => "habit-mismatch",
            Rule::VersionMissing => "version-missing",
            Rule::VersionInvalid => "version-invalid",
            Rule::RetiredHeadingRepeated => "retired-heading-repeated",
            Rule::RetiredHeadingMisspelt => "retired-heading-misspelt",
            Rule::StationLineMalformed => "station-line-malformed",
            Rule::StationMarker => "station-marker",
            Rule::CheckboxInDeclaration => "checkbox-in-declaration",
            Rule::TypedInsideParagraph => "typed-inside-paragraph",
            Rule::RequiresMalformed => "requires-malformed",
            Rule::RequiresMisplaced => "requires-misplaced",
            Rule::ServesSuffix => "serves-suffix",
            Rule::NameDuplicate => "name-duplicate",
            Rule::NameReserved => "name-reserved",
            Rule::RetiredItemMalformed => "retired-item-malformed",
            Rule::RetiredTypedParagraph => "retired-typed-paragraph",
            Rule::TypedRepeated => "typed-repeated",
            Rule::EntryEmpty => "entry-empty",
            Rule::EntryDuplicate => "entry-duplicate",
            Rule::AfterUnknown => "after-unknown",
            Rule::AfterCycle => "after-cycle",
            Rule::WasSelf => "was-self",
            Rule::WasMalformed => "was-malformed",
            Rule::ChecksMalformed => "checks-malformed",
            Rule::ChecksReserved => "checks-reserved",
            Rule::SatisfiesMalformed => "satisfies-malformed",
            Rule::RemediationBinding => "remediation-binding",
        }
    }
}

impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One parse error: the 1-based line it is reported at, the rule, and a message that names any
/// other lines involved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ParseError {
    pub line: usize,
    pub rule: Rule,
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}: {}", self.line, self.rule, self.message)
    }
}

/// The kinds of typed paragraph (§3), in the order this module names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Typed {
    After,
    Checks,
    Was,
    Satisfies,
    Verify,
}

impl Typed {
    const ALL: [Typed; 5] = [
        Typed::After,
        Typed::Checks,
        Typed::Was,
        Typed::Satisfies,
        Typed::Verify,
    ];

    /// The keyword as written, without its colon.
    pub fn keyword(self) -> &'static str {
        match self {
            Typed::After => "After",
            Typed::Checks => "Checks",
            Typed::Was => "Was",
            Typed::Satisfies => "Satisfies",
            Typed::Verify => "Verify",
        }
    }
}

/// One live station of a stations file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DeclaredStation {
    pub name: String,
    /// The 1-based line of the station line.
    pub line: usize,
    /// The title after the separator, trimmed, without its trailing tags.
    pub title: String,
    /// The trailing `@requires:<cap>` tags, in the order written.
    pub requires_env: Vec<String>,
    /// `After:` entries as written (trimmed), in the order written.
    pub after: Vec<String>,
    /// `Checks:` entries as written (trimmed), in the order written.
    pub checks: Vec<String>,
    /// `Was:` entries, normalized: `<own-habit>/<Name>` reads as `<Name>`.
    pub was: Vec<String>,
    /// Backlog addresses, outside the process spec and wording digest.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub satisfies: Vec<String>,
    /// The `Verify:` paragraph as written, when there is one.
    pub verify: Option<String>,
    /// The wording span (addendum, "Wording span"): the declaring paragraph without its leading
    /// `- `, then the `Checks:` paragraph, then the `Verify:` paragraph, each after an empty line.
    pub span: String,
}

impl DeclaredStation {
    /// The cite seal's short form over [`DeclaredStation::span`], the same digest a plan-declared
    /// station carries.
    pub fn wording(&self) -> String {
        wording_digest(&self.span)
    }
}

/// One retired station.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RetiredStation {
    pub name: String,
    pub line: usize,
    pub reason: String,
}

/// A stations file that parsed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StationsFile {
    pub habit: String,
    /// `epr-stations-version`.
    pub format_version: u32,
    /// The version of the habit's process spec.
    pub version: u32,
    /// The frontmatter `requires_env`, outside the spec and every wording digest.
    pub requires_env: Vec<String>,
    /// Live stations, in file order.
    pub stations: Vec<DeclaredStation>,
    /// Retired stations, in file order.
    pub retired: Vec<RetiredStation>,
}

impl StationsFile {
    /// The live station with this name.
    pub fn station(&self, name: &str) -> Option<&DeclaredStation> {
        self.stations.iter().find(|s| s.name == name)
    }
}

/// The habit id a stations file's name carries, when the name is `<id>.stations.md`.
pub fn habit_of_file_name(file_name: &str) -> Option<&str> {
    file_name
        .strip_suffix(FILE_SUFFIX)
        .filter(|id| !id.is_empty())
}

/// `[a-z0-9][a-z0-9-]*`: a habit id as habit atoms spell it, and a `@requires:` capability.
pub fn is_habit_id(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_lowercase() || c.is_ascii_digit())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// `[A-Za-z0-9][A-Za-z0-9.-]*`: a station name, the first slice's grammar.
pub fn is_station_name(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

/// `[A-Za-z0-9][A-Za-z0-9._-]*`: the part after `concern:` or `gate:` in a check id.
fn is_check_tail(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
}

/// The byte ranges of `text`'s code-span contents, as CommonMark binds them before emphasis (§3,
/// §8): a backtick run is closed by the next run of the same length, left to right on the one
/// line; a run that no later run matches is literal text. Inside a range a `**` is not a
/// delimiter and a `@requires:` is words.
pub(crate) fn code_spans(text: &str) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'`' {
            let start = at;
            while at < bytes.len() && bytes[at] == b'`' {
                at += 1;
            }
            runs.push((start, at - start));
        } else {
            at += 1;
        }
    }
    let mut spans = Vec::new();
    let mut next = 0;
    while next < runs.len() {
        let (start, len) = runs[next];
        match (next + 1..runs.len()).find(|&j| runs[j].1 == len) {
            Some(close) => {
                spans.push((start + len, runs[close].0));
                next = close + 1;
            }
            None => next += 1,
        }
    }
    spans
}

/// Whether byte `at` lies inside one of `spans` ([`code_spans`]).
pub(crate) fn in_code_span(spans: &[(usize, usize)], at: usize) -> bool {
    spans.iter().any(|&(start, end)| start <= at && at < end)
}

/// A station line's trailing `@requires:` tags (§3): the line before them, its whitespace at the
/// end passed over, and each tag's capability as written (not yet checked), in the order written.
///
/// Whitespace at the end of the line is passed over; tags split off the end on runs of spaces or
/// tabs, as the plan scanners split them, and the bytes between them stay in the line. A token
/// that opens inside a code span is words, so it ends the tags. The line before the tags is a
/// prefix of `line`, so a byte offset in it is one in `line`.
pub(crate) fn trailing_tags(line: &str) -> (&str, Vec<&str>) {
    let spans = code_spans(line);
    let mut head = line.trim_end();
    let mut caps = Vec::new();
    loop {
        let start = head.rfind([' ', '\t']).map_or(0, |at| at + 1);
        let Some(cap) = head[start..].strip_prefix("@requires:") else {
            break;
        };
        if in_code_span(&spans, start) {
            break;
        }
        caps.push(cap);
        head = head[..start].trim_end_matches([' ', '\t']);
        if start == 0 {
            break;
        }
    }
    caps.reverse();
    (head, caps)
}

/// Whether `text` mentions `@requires:` outside a code span (§3): what the file's grammar reads
/// as a tag in the wrong place. A mention inside a code span is words.
pub(crate) fn mentions_requires(text: &str) -> bool {
    let spans = code_spans(text);
    text.match_indices("@requires:")
        .any(|(at, _)| !in_code_span(&spans, at))
}

/// Read a stations file from disk: the file-name and habit-atom checks, then [`parse`]. Errors
/// from both are returned together, in line order.
pub fn load(path: &Path) -> Result<StationsFile, Vec<ParseError>> {
    let atom_present = path
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(habit_of_file_name)
        .is_some_and(|habit| path.with_file_name(format!("{habit}.habit.md")).is_file());
    let read = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()));
    load_from(path, read, atom_present)
}

/// [`load`] over bytes already read, for a reader with no checkout of the tree (the check of §5
/// reads a revision's blobs): `read` is the file's text or why it could not be read, and
/// `atom_present` says whether `<id>.habit.md` sits in the same directory in that tree.
pub fn load_from(
    path: &Path,
    read: Result<String, String>,
    atom_present: bool,
) -> Result<StationsFile, Vec<ParseError>> {
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let Some(habit) = habit_of_file_name(file_name) else {
        return Err(vec![ParseError {
            line: 1,
            rule: Rule::NotAStationsFile,
            message: format!("`{file_name}` is not named `<habit-id>{FILE_SUFFIX}`"),
        }]);
    };
    let text = match read {
        Ok(text) => text,
        Err(why) => {
            return Err(vec![ParseError {
                line: 1,
                rule: Rule::Unreadable,
                message: why,
            }])
        }
    };
    let caller = if atom_present {
        None
    } else {
        Some(ParseError {
            line: 1,
            rule: Rule::HabitAtomMissing,
            message: format!("no `{habit}.habit.md` in the same directory"),
        })
    };
    match (parse(habit, &text), caller) {
        (Ok(file), None) => Ok(file),
        (Ok(_), Some(e)) => Err(vec![e]),
        (Err(errors), None) => Err(errors),
        (Err(mut errors), Some(e)) => {
            errors.insert(0, e);
            errors.sort_by_key(|e| e.line);
            Err(errors)
        }
    }
}

/// Parse a stations file's bytes, given the habit id read from its file name (§3 and the
/// landing-1 addendum). Returns the declaration, or every error in file order.
pub fn parse(habit_from_name: &str, text: &str) -> Result<StationsFile, Vec<ParseError>> {
    parse_layout(habit_from_name, text).map(|(file, _)| file)
}

/// Where one live station's block and paragraphs sit in the file, as [`parse`] read them: the
/// lineage verbs (`flow/station_lineage.rs`) edit these exact lines and copy every other byte.
/// Lines are 1-based, counted as [`parse`] counts them (the text split on `\n`); every range is
/// `[first, end)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StationLayout {
    pub name: String,
    /// The station line.
    pub line: usize,
    /// The line after the declaring paragraph.
    pub declaring_end: usize,
    /// The line after the block: the next station line, heading, or one past the last line.
    pub end: usize,
    /// Each typed paragraph's lines.
    pub typed: BTreeMap<Typed, (usize, usize)>,
}

/// [`parse`], with each live station's [`StationLayout`] in file order and the line of
/// `## Retired` when there is one.
pub fn parse_layout(
    habit_from_name: &str,
    text: &str,
) -> Result<(StationsFile, Layout), Vec<ParseError>> {
    let mut p = Parser::new(habit_from_name, text);
    p.carriage_returns(text);
    let (header, body_start) = p.frontmatter(text);
    p.backlog_links = header.format_version == Some(BACKLOG_FORMAT);
    p.body(body_start);
    p.finish();
    let mut errors = p.errors;
    if !errors.is_empty() {
        errors.sort_by_key(|e| e.line);
        return Err(errors);
    }
    // No error, so the frontmatter yielded every value.
    let (Some(format_version), Some(version)) = (header.format_version, header.version) else {
        return Err(vec![ParseError {
            line: 1,
            rule: Rule::FrontmatterMissing,
            message: "the frontmatter yielded no version".into(),
        }]);
    };
    let layout = Layout {
        stations: p
            .live
            .iter()
            .map(|block| StationLayout {
                name: block.station.name.clone(),
                line: block.station.line,
                declaring_end: block.station.line + block.declaring.len(),
                end: block.end,
                typed: block
                    .typed
                    .iter()
                    .map(|(kind, (first, lines))| (*kind, (*first, first + lines.len())))
                    .collect(),
            })
            .collect(),
        retired_heading: p.retired_at,
    };
    let file = StationsFile {
        habit: habit_from_name.to_string(),
        format_version,
        version,
        requires_env: header.requires_env,
        stations: p.live.into_iter().map(LiveBlock::finish).collect(),
        retired: p.retired,
    };
    Ok((file, layout))
}

/// The layout [`parse_layout`] returns beside the declaration.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Layout {
    pub stations: Vec<StationLayout>,
    /// The line of `## Retired`.
    pub retired_heading: Option<usize>,
}

impl Layout {
    pub fn station(&self, name: &str) -> Option<&StationLayout> {
        self.stations.iter().find(|s| s.name == name)
    }
}

#[derive(Default)]
struct Header {
    format_version: Option<u32>,
    version: Option<u32>,
    requires_env: Vec<String>,
}

/// A live station while its block is being read.
struct LiveBlock {
    station: DeclaredStation,
    /// The declaring paragraph's lines, the first without its `- `.
    declaring: Vec<String>,
    /// The line each typed kind was first seen at, and its lines as written.
    typed: BTreeMap<Typed, (usize, Vec<String>)>,
    /// The line after the block, once it has ended.
    end: usize,
}

impl LiveBlock {
    fn finish(self) -> DeclaredStation {
        let mut station = self.station;
        let mut span = self.declaring;
        for kind in [Typed::Checks, Typed::Verify] {
            if let Some((_, lines)) = self.typed.get(&kind) {
                span.push(String::new());
                span.extend(lines.iter().cloned());
            }
        }
        station.span = span.join("\n");
        station.verify = self
            .typed
            .get(&Typed::Verify)
            .map(|(_, lines)| lines.join("\n"));
        station
    }
}

/// Which block the line being read belongs to.
#[derive(Clone, Copy)]
enum Block {
    /// Before the first station item, or after a heading: prose only.
    None,
    Live(usize),
    Retired(usize),
    /// An item that did not parse: its paragraphs are read as nothing.
    Broken,
}

/// The paragraph being read inside a block.
enum Paragraph {
    /// Between paragraphs: the next non-blank line opens one.
    Between,
    Declaring,
    Typed(Typed, usize, Vec<String>),
    Prose,
}

struct Parser<'a> {
    habit: &'a str,
    lines: Vec<&'a str>,
    errors: Vec<ParseError>,
    live: Vec<LiveBlock>,
    retired: Vec<RetiredStation>,
    /// The line of `## Retired`, once seen.
    retired_at: Option<usize>,
    block: Block,
    paragraph: Paragraph,
    backlog_links: bool,
    /// Per live station: the line of its `After:` paragraph, for cycle errors.
    after_line: HashMap<usize, usize>,
}

impl<'a> Parser<'a> {
    fn new(habit: &'a str, text: &'a str) -> Self {
        let lines = text
            .split('\n')
            .map(|l| l.strip_suffix('\r').unwrap_or(l))
            .collect();
        Parser {
            habit,
            lines,
            errors: Vec::new(),
            live: Vec::new(),
            retired: Vec::new(),
            retired_at: None,
            block: Block::None,
            paragraph: Paragraph::Between,
            backlog_links: false,
            after_line: HashMap::new(),
        }
    }

    fn error(&mut self, line: usize, rule: Rule, message: impl Into<String>) {
        self.errors.push(ParseError {
            line,
            rule,
            message: message.into(),
        });
    }

    /// A line ending in `\r` is an error. `self.lines` has the `\r` stripped so that one error
    /// does not cascade into others; the source is read again for the rule itself.
    fn carriage_returns(&mut self, text: &str) {
        for (i, raw) in text.split('\n').enumerate() {
            if raw.ends_with('\r') {
                self.error(
                    i + 1,
                    Rule::CarriageReturn,
                    "the line ends in `\\r`; a stations file splits lines on `\\n` alone",
                );
            }
        }
    }

    /// The frontmatter's values and the index of the first body line.
    fn frontmatter(&mut self, text: &str) -> (Header, usize) {
        let mut header = Header::default();
        if self.lines.first().map(|l| l.trim()) != Some("---") {
            self.error(
                1,
                Rule::FrontmatterMissing,
                "a stations file opens with a `---` frontmatter fence",
            );
            return (header, 0);
        }
        let Some(close) = self
            .lines
            .iter()
            .enumerate()
            .skip(1)
            .find(|(_, l)| l.trim() == "---")
            .map(|(i, _)| i)
        else {
            self.error(
                1,
                Rule::FrontmatterUnclosed,
                "the frontmatter fence opened here is never closed",
            );
            return (header, self.lines.len());
        };

        // The repository's frontmatter reader gives the values; the raw lines give where each key
        // is and how its value is written (the reader strips quotes, which `version` refuses).
        let fm = parse_frontmatter(text);
        let mut raw: HashMap<&str, (usize, &str)> = HashMap::new();
        for (i, line) in self.lines[1..close].iter().enumerate() {
            if line.starts_with(char::is_whitespace) {
                continue;
            }
            if let Some((key, value)) = line.split_once(':') {
                raw.insert(key.trim(), (i + 2, value.trim()));
            }
        }

        match raw.get("epr-stations-version").copied() {
            None => self.error(
                1,
                Rule::FormatVersionMissing,
                "the frontmatter has no `epr-stations-version`",
            ),
            Some((line, value)) => match whole_number(value) {
                Some(version @ (FORMAT_VERSION | BACKLOG_FORMAT)) => header.format_version = Some(version),
                _ => self.error(
                    line,
                    Rule::FormatVersionUnknown,
                    format!(
                        "`epr-stations-version: {value}` is not a format this reader knows; it knows {FORMAT_VERSION} and {BACKLOG_FORMAT}"
                    ),
                ),
            },
        }

        match (raw.get("habit").copied(), fm.get("habit")) {
            (Some((line, _)), Some(habit)) => {
                if !is_habit_id(habit) {
                    self.error(
                        line,
                        Rule::HabitInvalid,
                        format!("`habit: {habit}` is not a habit id (`[a-z0-9][a-z0-9-]*`)"),
                    );
                } else if habit != self.habit {
                    self.error(
                        line,
                        Rule::HabitMismatch,
                        format!(
                            "`habit: {habit}` differs from `{}` in the file name",
                            self.habit
                        ),
                    );
                }
            }
            (Some((line, _)), None) => {
                self.error(line, Rule::HabitMissing, "`habit:` has no value");
            }
            (None, _) => self.error(1, Rule::HabitMissing, "the frontmatter has no `habit`"),
        }

        match raw.get("version").copied() {
            None => self.error(1, Rule::VersionMissing, "the frontmatter has no `version`"),
            Some((line, value)) => match whole_number(value) {
                Some(n) => header.version = Some(n),
                None => self.error(
                    line,
                    Rule::VersionInvalid,
                    format!(
                        "`version: {value}` is not a whole number from 1 to {} written as bare digits",
                        u32::MAX
                    ),
                ),
            },
        }

        header.requires_env = match fm.get("requires_env") {
            Some(scalar) => parse_requires_env_scalar(scalar),
            None => parse_requires_env_list(fm.list("requires_env")),
        };
        (header, close + 1)
    }

    fn body(&mut self, start: usize) {
        let mut in_fence = false;
        let lines = self.lines.clone();
        for (index, &raw) in lines.iter().enumerate().skip(start) {
            let line_no = index + 1;
            let lead = raw.trim_start();
            let fence_marker = lead.starts_with("```") || lead.starts_with("~~~");
            if in_fence || fence_marker {
                if fence_marker {
                    in_fence = !in_fence;
                }
                self.prose_line(raw);
                continue;
            }
            if is_heading(raw) {
                self.heading(line_no, raw);
                continue;
            }
            if raw.starts_with("- **") {
                self.item(line_no, raw);
                continue;
            }
            let misdeclared = if other_marker_item(raw) {
                Some((
                    Rule::StationMarker,
                    "a station item uses the marker `-`; this line uses another",
                ))
            } else if wide_dash_item(raw) {
                // The same rule as a `- **` line that does not fit the form.
                Some(if self.retired_at.is_some() {
                    (
                        Rule::RetiredItemMalformed,
                        "a retired item's marker is `-` and exactly one space",
                    )
                } else {
                    (
                        Rule::StationLineMalformed,
                        "a station line's marker is `-` and exactly one space",
                    )
                })
            } else if checkbox_item(raw) {
                Some((
                    Rule::CheckboxInDeclaration,
                    "a station item carries no checkbox: a declaration has no state",
                ))
            } else {
                None
            };
            if let Some((rule, message)) = misdeclared {
                self.close_paragraph();
                self.end_block(line_no);
                self.error(line_no, rule, message);
                self.block = Block::Broken;
                self.paragraph = Paragraph::Declaring;
                continue;
            }
            self.text_line(line_no, raw);
        }
        self.close_paragraph();
        self.end_block(lines.len() + 1);
    }

    /// A line inside a fence, or a fence marker: prose that can open no typed paragraph.
    fn prose_line(&mut self, raw: &str) {
        if raw.trim().is_empty() {
            self.close_paragraph();
            return;
        }
        match &mut self.paragraph {
            Paragraph::Between => self.paragraph = Paragraph::Prose,
            Paragraph::Declaring => {
                if let Block::Live(i) = self.block {
                    self.live[i].declaring.push(raw.to_string());
                }
            }
            Paragraph::Typed(_, _, lines) => lines.push(raw.to_string()),
            Paragraph::Prose => {}
        }
    }

    fn text_line(&mut self, line_no: usize, raw: &str) {
        if raw.trim().is_empty() {
            self.close_paragraph();
            return;
        }
        if matches!(self.paragraph, Paragraph::Between) {
            if !matches!(self.block, Block::None) {
                if let Some(kind) = opens_typed(raw, self.backlog_links) {
                    self.paragraph = Paragraph::Typed(kind, line_no, vec![raw.to_string()]);
                    return;
                }
            }
            self.paragraph = Paragraph::Prose;
            return;
        }
        // Not the first line of its paragraph. Inside a station's block an `After:`, `Checks:` or
        // `Was:` line here would be read as nothing, so it is refused; `Verify:` stays part of the
        // paragraph it continues.
        if matches!(self.block, Block::Live(_) | Block::Retired(_)) {
            if let Some(kind) = opens_typed(raw, self.backlog_links).filter(|k| *k != Typed::Verify)
            {
                self.error(
                    line_no,
                    Rule::TypedInsideParagraph,
                    format!(
                        "`{}:` opens no paragraph here; put a blank line before it",
                        kind.keyword()
                    ),
                );
            }
        }
        self.prose_line(raw);
    }

    /// The block being read ends before `line_no`.
    fn end_block(&mut self, line_no: usize) {
        if let Block::Live(i) = self.block {
            self.live[i].end = line_no;
        }
    }

    fn heading(&mut self, line_no: usize, raw: &str) {
        self.close_paragraph();
        self.end_block(line_no);
        self.block = Block::None;
        if raw.trim_end() == RETIRED_HEADING {
            if let Some(first) = self.retired_at {
                self.error(
                    line_no,
                    Rule::RetiredHeadingRepeated,
                    format!("`{RETIRED_HEADING}` already opened the retired list at line {first}"),
                );
            } else {
                self.retired_at = Some(line_no);
            }
            return;
        }
        let text = raw
            .trim()
            .trim_start_matches('#')
            .trim()
            .trim_end_matches('#')
            .trim();
        if text.eq_ignore_ascii_case("retired") {
            self.error(
                line_no,
                Rule::RetiredHeadingMisspelt,
                format!("the retired list opens with exactly `{RETIRED_HEADING}`"),
            );
        }
    }

    fn item(&mut self, line_no: usize, raw: &str) {
        self.close_paragraph();
        self.end_block(line_no);
        self.paragraph = Paragraph::Declaring;
        if self.retired_at.is_some() {
            match retired_item(raw) {
                Ok((name, reason)) => {
                    self.retired.push(RetiredStation {
                        name,
                        line: line_no,
                        reason,
                    });
                    self.block = Block::Retired(self.retired.len() - 1);
                }
                Err((rule, message)) => {
                    self.error(line_no, rule, message);
                    self.block = Block::Broken;
                }
            }
            return;
        }
        match station_line(raw) {
            Ok((name, title, requires_env)) => {
                self.live.push(LiveBlock {
                    declaring: vec![raw[2..].to_string()],
                    station: DeclaredStation {
                        name,
                        line: line_no,
                        title,
                        requires_env,
                        after: Vec::new(),
                        checks: Vec::new(),
                        was: Vec::new(),
                        satisfies: Vec::new(),
                        verify: None,
                        span: String::new(),
                    },
                    typed: BTreeMap::new(),
                    end: 0,
                });
                self.block = Block::Live(self.live.len() - 1);
            }
            Err((rule, message)) => {
                self.error(line_no, rule, message);
                self.block = Block::Broken;
            }
        }
    }

    /// Close the paragraph being read: a typed one is checked and stored on its station.
    fn close_paragraph(&mut self) {
        let paragraph = std::mem::replace(&mut self.paragraph, Paragraph::Between);
        let Paragraph::Typed(kind, line_no, lines) = paragraph else {
            return;
        };
        let index = match self.block {
            Block::Live(i) => i,
            Block::Retired(i) => {
                let name = self.retired[i].name.clone();
                self.error(
                    line_no,
                    Rule::RetiredTypedParagraph,
                    format!(
                        "retired station `{name}` takes no `{}:` paragraph",
                        kind.keyword()
                    ),
                );
                return;
            }
            Block::None | Block::Broken => return,
        };
        if kind == Typed::Satisfies && self.habit == "planning-converges" {
            self.error(line_no, Rule::RemediationBinding,
                "planning-converges repairs planning records. Put Satisfies: on the station delivering the backlog item.");
            return;
        }
        if let Some((first, _)) = self.live[index].typed.get(&kind) {
            let first = *first;
            let name = self.live[index].station.name.clone();
            self.error(
                line_no,
                Rule::TypedRepeated,
                format!(
                    "station `{name}` already has a `{}:` paragraph at line {first}",
                    kind.keyword()
                ),
            );
            return;
        }
        if kind != Typed::Verify {
            let entries = self.entries(kind, line_no, &lines, index);
            let station = &mut self.live[index].station;
            match kind {
                Typed::After => {
                    station.after = entries;
                    self.after_line.insert(index, line_no);
                }
                Typed::Checks => station.checks = entries,
                Typed::Was => station.was = entries,
                Typed::Satisfies => station.satisfies = entries,
                Typed::Verify => {}
            }
        }
        self.live[index].typed.insert(kind, (line_no, lines));
    }

    /// The checked entries of a list paragraph. An entry that breaks a
    /// rule is reported and left out.
    fn entries(
        &mut self,
        kind: Typed,
        line_no: usize,
        lines: &[String],
        index: usize,
    ) -> Vec<String> {
        let own = self.live[index].station.name.clone();
        let text = lines
            .iter()
            .enumerate()
            .map(|(i, l)| {
                if i == 0 {
                    typed_rest(l, kind)
                } else {
                    l.as_str()
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        let keyword = kind.keyword();
        let mut out: Vec<String> = Vec::new();
        for entry in text.split(',').map(str::trim) {
            if entry.is_empty() {
                self.error(
                    line_no,
                    Rule::EntryEmpty,
                    format!("station `{own}`'s `{keyword}:` has an empty entry"),
                );
                continue;
            }
            let entry = match kind {
                Typed::Checks => match check_id(entry) {
                    Ok(()) => entry.to_string(),
                    Err((rule, message)) => {
                        self.error(line_no, rule, format!("station `{own}`: {message}"));
                        continue;
                    }
                },
                Typed::Was => match self.was_entry(entry) {
                    Some(normal) if normal == own => {
                        self.error(
                            line_no,
                            Rule::WasSelf,
                            format!("station `{own}`'s `Was:` names the station itself"),
                        );
                        continue;
                    }
                    Some(normal) => normal,
                    None => {
                        self.error(
                            line_no,
                            Rule::WasMalformed,
                            format!(
                                "station `{own}`'s `Was:` entry `{entry}` is neither a name nor `<habit>/<name>`"
                            ),
                        );
                        continue;
                    }
                },
                Typed::Satisfies if backlog_target(entry).is_none() => {
                    self.error(line_no, Rule::SatisfiesMalformed,
                        format!("station `{own}` needs backlog:<slug> or backlog:<slug>/row-<N> in `Satisfies:`, got `{entry}`"));
                    continue;
                }
                Typed::After | Typed::Verify | Typed::Satisfies => entry.to_string(),
            };
            if out.contains(&entry) {
                self.error(
                    line_no,
                    Rule::EntryDuplicate,
                    format!("station `{own}`'s `{keyword}:` lists `{entry}` twice"),
                );
                continue;
            }
            out.push(entry);
        }
        out
    }

    /// A `Was:` entry normalized: `<own-habit>/<Name>` reads as `<Name>`.
    fn was_entry(&self, entry: &str) -> Option<String> {
        match entry.split_once('/') {
            Some((habit, name)) if is_habit_id(habit) && is_station_name(name) => {
                Some(if habit == self.habit {
                    name.to_string()
                } else {
                    entry.to_string()
                })
            }
            Some(_) => None,
            None => is_station_name(entry).then(|| entry.to_string()),
        }
    }

    /// The rules that need the whole file: names, `After:` resolution and cycles.
    fn finish(&mut self) {
        let mut first_seen: HashMap<String, usize> = HashMap::new();
        let mut named: Vec<(String, usize)> = self
            .live
            .iter()
            .map(|b| (b.station.name.clone(), b.station.line))
            .chain(self.retired.iter().map(|r| (r.name.clone(), r.line)))
            .collect();
        named.sort_by_key(|(_, line)| *line);
        for (name, line) in named {
            if name == RED || name == GREEN {
                self.error(
                    line,
                    Rule::NameReserved,
                    format!("`{name}` is a reserved stage of every habit's process"),
                );
            }
            if let Some(first) = first_seen.get(&name) {
                self.error(
                    line,
                    Rule::NameDuplicate,
                    format!("`{name}` is already declared at line {first}"),
                );
            } else {
                first_seen.insert(name, line);
            }
        }

        // `After:` names a live station of this file, by its first declaration.
        let mut live_index: HashMap<String, usize> = HashMap::new();
        for (i, block) in self.live.iter().enumerate() {
            live_index.entry(block.station.name.clone()).or_insert(i);
        }
        let retired: BTreeSet<String> = self.retired.iter().map(|r| r.name.clone()).collect();
        let mut graph: Vec<Vec<usize>> = vec![Vec::new(); self.live.len()];
        let mut unknown: Vec<(usize, String)> = Vec::new();
        for (i, block) in self.live.iter().enumerate() {
            for entry in &block.station.after {
                match live_index.get(entry) {
                    Some(&j) => graph[i].push(j),
                    None => {
                        let line = self
                            .after_line
                            .get(&i)
                            .copied()
                            .unwrap_or(block.station.line);
                        let why = if retired.contains(entry) {
                            "is retired".to_string()
                        } else {
                            "is not a live station of this file".to_string()
                        };
                        unknown.push((
                            line,
                            format!(
                                "station `{}`'s `After:` entry `{entry}` {why}",
                                block.station.name
                            ),
                        ));
                    }
                }
            }
        }
        for (line, message) in unknown {
            self.error(line, Rule::AfterUnknown, message);
        }
        for component in cycles(&graph) {
            let names: Vec<String> = component
                .iter()
                .map(|&i| self.live[i].station.name.clone())
                .collect();
            let first = component[0];
            let line = self
                .after_line
                .get(&first)
                .copied()
                .unwrap_or(self.live[first].station.line);
            self.error(
                line,
                Rule::AfterCycle,
                format!("`After:` makes a cycle through {}", names.join(", ")),
            );
        }
    }
}

/// A frontmatter number: decimal digits only, no sign, quotes, leading zero or fraction, in
/// `1..=u32::MAX`.
fn whole_number(value: &str) -> Option<u32> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) || value.starts_with('0') {
        return None;
    }
    value.parse::<u32>().ok().filter(|n| *n >= 1)
}

/// A column-0 list item with marker `*` or `+`, then one or more spaces or tabs, whose text
/// starts with `**`. A bold paragraph (`**A** …`) has no whitespace after its first `*`.
fn other_marker_item(raw: &str) -> bool {
    let Some(rest) = raw.strip_prefix('*').or_else(|| raw.strip_prefix('+')) else {
        return false;
    };
    let text = rest.trim_start_matches([' ', '\t']);
    text.len() < rest.len() && text.starts_with("**")
}

/// A column-0 `-`, then a run of spaces or tabs other than exactly one space, then `**`. A station
/// line's marker is `- ` exactly, so this line is neither one nor prose.
fn wide_dash_item(raw: &str) -> bool {
    let Some(rest) = raw.strip_prefix('-') else {
        return false;
    };
    let text = rest.trim_start_matches([' ', '\t']);
    let gap = &rest[..rest.len() - text.len()];
    !gap.is_empty() && gap != " " && text.starts_with("**")
}

/// A column-0 checkbox item, `- [ ]`, `- [x]` or `- [X]`, whose text after the box starts with
/// `**`, as a plan's station line does.
fn checkbox_item(raw: &str) -> bool {
    let Some(rest) = raw.strip_prefix("- [") else {
        return false;
    };
    let mut chars = rest.chars();
    matches!(chars.next(), Some(' ' | 'x' | 'X'))
        && chars
            .as_str()
            .strip_prefix(']')
            .is_some_and(|text| text.trim_start_matches([' ', '\t']).starts_with("**"))
}

/// The typed kind a paragraph's first line opens, if any: after `trim_start` and an optional
/// leading `**`, `<Keyword>:` or `<Keyword>**:`. Case-sensitive.
fn opens_typed(line: &str, backlog_links: bool) -> Option<Typed> {
    let lead = line.trim_start();
    let lead = lead.strip_prefix("**").unwrap_or(lead);
    Typed::ALL.into_iter().find(|kind| {
        if *kind == Typed::Satisfies && !backlog_links {
            return false;
        }
        let k = kind.keyword();
        lead.strip_prefix(k)
            .is_some_and(|rest| rest.starts_with(':') || rest.starts_with("**:"))
    })
}

/// The first line of a typed paragraph after its keyword's colon, and after the closing `**` of a
/// `**Keyword:**` opening.
pub(crate) fn typed_rest(line: &str, kind: Typed) -> &str {
    let lead = line.trim_start();
    let (bold, lead) = match lead.strip_prefix("**") {
        Some(rest) => (true, rest),
        None => (false, lead),
    };
    let rest = &lead[kind.keyword().len()..];
    if let Some(rest) = rest.strip_prefix("**:") {
        return rest;
    }
    let rest = rest.strip_prefix(':').unwrap_or(rest);
    if bold {
        rest.strip_prefix("**").unwrap_or(rest)
    } else {
        rest
    }
}

/// Require a single canonical spelling for each binding, including the row number.
pub(crate) fn backlog_target(entry: &str) -> Option<(String, Option<u32>)> {
    let (slug, row) = super::backlog::parse_address(entry)?;
    if slug.contains(['/', '\\', ',', ':'])
        || slug.chars().any(|c| c.is_whitespace() || c.is_control())
        || matches!(slug.as_str(), "." | "..")
        || format!("backlog:{}", super::backlog::address(&slug, row)) != entry
    {
        return None;
    }
    Some((slug, row))
}

/// A `Checks:` entry: `concern:<x>` or `gate:<x>`; `habit:<…>` is the derivation's own.
fn check_id(entry: &str) -> Result<(), (Rule, String)> {
    if entry.starts_with("habit:") {
        return Err((
            Rule::ChecksReserved,
            format!(
                "`{entry}`: `habit:` is the derivation's own check id, never written in `Checks:`"
            ),
        ));
    }
    match entry.split_once(':') {
        Some(("concern" | "gate", tail)) if is_check_tail(tail) => Ok(()),
        _ => Err((
            Rule::ChecksMalformed,
            format!("`{entry}` is neither `concern:<tag>` nor `gate:<project>`"),
        )),
    }
}

/// `- **<Name>** — <rest>`: the name and the rest after the separator, or why the line is not
/// that shape.
fn item_parts(raw: &str) -> Result<(String, &str), String> {
    let rest = raw.strip_prefix("- **").unwrap_or(raw);
    let Some(close) = rest.find("**") else {
        return Err("the name's closing `**` is missing".into());
    };
    let name = &rest[..close];
    if !is_station_name(name) {
        return Err(format!(
            "`{name}` is not a station name (`[A-Za-z0-9][A-Za-z0-9.-]*`)"
        ));
    }
    let Some(after) = rest[close + 2..].strip_prefix(" — ") else {
        return Err(format!(
            "`**{name}**` is not followed by the separator ` — ` (space, em dash, space)"
        ));
    };
    Ok((name.to_string(), after))
}

/// A live station line: its name, title and trailing `@requires:` tags.
fn station_line(raw: &str) -> Result<(String, String, Vec<String>), (Rule, String)> {
    let (name, rest) = item_parts(raw).map_err(|m| (Rule::StationLineMalformed, m))?;
    let (head, caps) = trailing_tags(rest);
    // Read from the end, as the tags are split, so the error names the last bad one as before.
    if let Some(cap) = caps.iter().rev().find(|cap| !is_habit_id(cap)) {
        return Err((
            Rule::RequiresMalformed,
            format!(
                "station `{name}`: `@requires:{cap}` names no capability (`[a-z0-9][a-z0-9-]*`)"
            ),
        ));
    }
    let tags: Vec<String> = caps.iter().map(|cap| cap.to_string()).collect();
    // A mention inside a code span is words (§3); the tags hold no backtick, so the head pairs
    // its backtick runs as the whole line does.
    let title = head.trim();
    if mentions_requires(head) {
        return Err((
            Rule::RequiresMisplaced,
            format!(
                "station `{name}`: a `@requires:` tag goes only at the end of the station line"
            ),
        ));
    }
    if title.is_empty() {
        return Err((
            Rule::StationLineMalformed,
            format!("station `{name}` has no title"),
        ));
    }
    if has_serves_suffix(title) {
        return Err((
            Rule::ServesSuffix,
            format!("station `{name}`: a stations file names its habit, so a line takes no `(serves …)` suffix"),
        ));
    }
    Ok((name, title.to_string(), tags))
}

/// A trailing `(serves …)` group that opens a token of its own, as the plan grammar reads one.
fn has_serves_suffix(title: &str) -> bool {
    let Some(inner) = title.strip_suffix(')') else {
        return false;
    };
    let Some(at) = inner.rfind("(serves ") else {
        return false;
    };
    let before = &inner[..at];
    (before.is_empty() || before.ends_with(char::is_whitespace) || before.ends_with("**"))
        && !inner[at + "(serves ".len()..].contains(['(', ')'])
}

/// A retired item: its name and reason.
fn retired_item(raw: &str) -> Result<(String, String), (Rule, String)> {
    let (name, rest) = item_parts(raw).map_err(|m| (Rule::RetiredItemMalformed, m))?;
    let reason = rest.trim();
    if reason.is_empty() {
        return Err((
            Rule::RetiredItemMalformed,
            format!("retired station `{name}` has no reason"),
        ));
    }
    if mentions_requires(reason) {
        return Err((
            Rule::RetiredItemMalformed,
            format!("retired station `{name}` takes no `@requires:` tag"),
        ));
    }
    Ok((name, reason.to_string()))
}

/// Every strongly connected component with more than one station, or one station that names
/// itself, each in file order, the components ordered by their first station.
fn cycles(graph: &[Vec<usize>]) -> Vec<Vec<usize>> {
    struct Tarjan<'g> {
        graph: &'g [Vec<usize>],
        index: Vec<Option<usize>>,
        low: Vec<usize>,
        on_stack: Vec<bool>,
        stack: Vec<usize>,
        next: usize,
        out: Vec<Vec<usize>>,
    }
    impl Tarjan<'_> {
        fn visit(&mut self, v: usize) {
            self.index[v] = Some(self.next);
            self.low[v] = self.next;
            self.next += 1;
            self.stack.push(v);
            self.on_stack[v] = true;
            let graph = self.graph;
            for &w in &graph[v] {
                match self.index[w] {
                    None => {
                        self.visit(w);
                        self.low[v] = self.low[v].min(self.low[w]);
                    }
                    Some(iw) if self.on_stack[w] => self.low[v] = self.low[v].min(iw),
                    Some(_) => {}
                }
            }
            if Some(self.low[v]) == self.index[v] {
                let mut component = Vec::new();
                while let Some(w) = self.stack.pop() {
                    self.on_stack[w] = false;
                    component.push(w);
                    if w == v {
                        break;
                    }
                }
                if component.len() > 1 || self.graph[v].contains(&v) {
                    component.sort_unstable();
                    self.out.push(component);
                }
            }
        }
    }
    let n = graph.len();
    let mut t = Tarjan {
        graph,
        index: vec![None; n],
        low: vec![0; n],
        on_stack: vec![false; n],
        stack: Vec::new(),
        next: 0,
        out: Vec::new(),
    };
    while let Some(v) = t.index.iter().position(Option::is_none) {
        t.visit(v);
    }
    t.out.sort_by_key(|c| c[0]);
    t.out
}

/// The spec id of a habit's process: `habit:<id>`, the id `habits::habit_resource` pins.
pub fn spec_id(habit: &str) -> String {
    format!("habit:{habit}")
}

/// The registry `Recipe` of a stations file, with §4's ordering applied: stages sorted by name in
/// byte order, `red` and `green` among them; edges sorted by `to` and then `from`, each
/// meaningful; each edge into a station carrying that station's `Checks:` ids sorted, and each
/// edge into `green` the single id `habit:<id>`.
pub fn recipe(file: &StationsFile) -> Recipe {
    let finish = spec_id(&file.habit);
    let stage = |name: &str, kind: &str| RecipeStage {
        name: name.to_string(),
        artifact_kind: kind.to_string(),
        paths: Vec::new(),
        exercises: Vec::new(),
    };
    let mut stages = vec![
        stage(RED, HABIT_STATUS_ARTIFACT_KIND),
        stage(GREEN, HABIT_STATUS_ARTIFACT_KIND),
    ];
    stages.extend(
        file.stations
            .iter()
            .map(|s| stage(&s.name, STATION_ARTIFACT_KIND)),
    );
    stages.sort_by(|a, b| a.name.cmp(&b.name));

    let edge = |from: &str, to: &str, validators: Vec<String>| RecipeEdge {
        from: from.to_string(),
        to: to.to_string(),
        meaningful: true,
        validators,
    };
    let named_in_after: BTreeSet<&str> = file
        .stations
        .iter()
        .flat_map(|s| s.after.iter().map(String::as_str))
        .collect();
    let mut edges = Vec::new();
    for station in &file.stations {
        let mut checks = station.checks.clone();
        checks.sort();
        if station.after.is_empty() {
            edges.push(edge(RED, &station.name, checks.clone()));
        }
        for from in &station.after {
            edges.push(edge(from, &station.name, checks.clone()));
        }
        if !named_in_after.contains(station.name.as_str()) {
            edges.push(edge(&station.name, GREEN, vec![finish.clone()]));
        }
    }
    if file.stations.is_empty() {
        edges.push(edge(RED, GREEN, vec![finish.clone()]));
    }
    edges.sort_by(|a, b| a.to.cmp(&b.to).then_with(|| a.from.cmp(&b.from)));

    Recipe {
        id: finish,
        version: file.version,
        description: String::new(),
        stages,
        edges,
    }
}

/// The `ProcessSpec` a stations file declares (§4): [`recipe`], then the registry's own
/// [`Recipe::to_process_spec`].
pub fn process_spec(file: &StationsFile) -> ProcessSpec {
    recipe(file).to_process_spec()
}

/// The CID of [`process_spec`]: the pin `habit:<id>@<version>` stands for.
pub fn spec_cid(file: &StationsFile) -> FlowResult<Cid> {
    Ok(atom_cid(&process_spec(file))?)
}
