//! `epr flow station add` and `epr flow station adopt [--seal]` (design
//! `genesis/docs/superpowers/specs/2026-12-10-station-is-a-stage-of-its-habits-process-design.md`,
//! §7 "Verbs do the bookkeeping" and §8 "Adopting a plan's stations").
//!
//! Both verbs edit stations files in the checkout they run in, and write each file whole only
//! after the edited text parses. `adopt` is whole or nothing per habit: a habit with any refused
//! station has nothing written, and every reason is printed. `adopt --seal` writes no file: it
//! reads the committed files and records one clearing ruling per standing claim the adoption
//! left stale, in the ledger of the checkout `--root` names. Both verbs refuse to write through a
//! symbolic link, and refuse a file whose version has no successor.
//!
//! Decisions where the design is silent, each fixed by a test in `tests/flow_station_switch.rs`:
//!
//! - V1. `adopt` compares words as §8 sets it: the `(serves …)` suffix, each line's leading
//!   whitespace and the tags it added from the plan's frontmatter are set aside. A declaring
//!   paragraph's continuation lines are copied into the file's declaring paragraph.
//! - D-adopt-label (§8 as amended 2026-12-11). `adopt` writes one canonical rewriting of the
//!   plan line's declaring line, after §8's set-asides (the `(serves …)` suffix, leading
//!   whitespace, the tags it added): `**A** — X` and `A — X` become `**A** — X`; `**A — X**`, with
//!   nothing but whitespace and tags after the close, becomes `**A** — X`; `**A — X** Y`, with Y
//!   not empty, becomes `**A** — **X** Y`, the name's pair closing after the name and the title
//!   part taking its own pair where the old one closed. Every other byte of the line is copied:
//!   the suffix goes with the whitespace before it, the line's own tags and trailing whitespace
//!   stay as written (trailing whitespace is words, §3 and the 2026-12-09 ruling), and tags `adopt`
//!   adds from the frontmatter go before the trailing whitespace, each after one space. The name's
//!   close is read as §8's author set it: the first line's `**` tokens (runs of exactly two `*`
//!   outside a code span; a run of any other length is copied) left to right, an opener
//!   (left-flanking) pushed, a closer (right-flanking) pairing with the nearest unpaired opener
//!   before it; the token that pairs with the opener before the name is its close, and every other
//!   token is copied where it stands (`**A — a **b** c** d` is `**A** — **a **b** c** d`). "Same
//!   words" is one test: `file_words` of the file's line equals `plan_words` of the plan's, byte
//!   for byte. A name whose bold never closes has no rewriting and its habit is refused. This rests
//!   on §3: the grammar agrees
//!   with the plan scanners "so that a station moved from a plan keeps its words". Every file
//!   `adopt` writes is parsed first, and a parse error refuses the habit with nothing written (a
//!   title left ending in a second `(serves …)` group, for one).
//! - V2. `--seal` clears a claim only when the words it was sealed against are the words the
//!   adoption moved, and those are still the committed declaration's under §8's comparison. The
//!   moved words are the plan line's span in the parent of the commit at which the station was
//!   born in its stations file, read from the plans that refer to it now and the named plan. A
//!   claim that was already stale before adoption, or whose station was reworded in the file
//!   before the commit, is listed and left stale. `--seal` covers every station of each habit the
//!   named plan's lines reach, since `adopt` moved them all, and refuses while any of those
//!   habits' files differs from HEAD, whether or not it would seal anything.
//! - V3. `add` and `adopt` raise a file's `version` by one per run, and a file they create is at
//!   version 1, whatever else the run declares.
//! - V4 (landing 5, the coordinator's correction 1 of 2026-12-12). `add` writes through
//!   [`write_all`], the writer `adopt` and the lineage verbs use, and no longer writes directly.
//! - V5 (landing 5, review fixes 2 and 3). `add` and `adopt` place a station before the
//!   `## Retired` the parser read, never a line that only looks like it (one inside a fence would
//!   have swallowed the station as prose), and `add` refuses a newline or another control
//!   character in any of its options.

use crate::flow::ledger_view::LocalFlowStore;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use cid::Cid;
use elohim_epr_rea::{FlowRecord, FlowStore};
use serde::Serialize;

use super::station_files::LineClass;
use super::stations::{self, Declared, Station};
use super::stations_file::{self, FILE_SUFFIX};
use super::{env_scope, gaps};
use super::{FlowError, FlowResult};

/// The reason every clearing ruling `--seal` records carries (§8).
pub const SEAL_REASON: &str = "adopted: declaration moved, words unchanged";

pub(crate) fn refuse(message: impl Into<String>) -> FlowError {
    FlowError::InvalidArguments(message.into())
}

// ---------------------------------------------------------------------------
// writing a stations file
// ---------------------------------------------------------------------------

/// One station as a verb writes it.
#[derive(Debug, Clone, Default)]
pub struct NewStation {
    /// The declaring line as `adopt` writes it after `- ` (§8's rewriting, every other byte of the
    /// plan's line copied); `None` builds it from the name, title and tags.
    pub line: Option<String>,
    pub name: String,
    pub title: String,
    pub requires: Vec<String>,
    /// The declaring paragraph's lines after the first, as written in the plan.
    pub continuation: Vec<String>,
    pub after: Vec<String>,
    /// `Was:` entries, written as given (another habit's as `<habit>/<name>`); only the lineage
    /// verbs set them (`flow/station_lineage.rs`).
    pub was: Vec<String>,
    pub checks: Vec<String>,
    /// The `Verify:` paragraph's lines, as written in the plan.
    pub verify: Vec<String>,
}

impl NewStation {
    pub(crate) fn block(&self) -> String {
        let line = match &self.line {
            Some(line) => format!("- {line}"),
            None => {
                let mut line = format!("- **{}** — {}", self.name, self.title.trim());
                for cap in &self.requires {
                    line.push_str(&format!(" @requires:{cap}"));
                }
                line
            }
        };
        let mut out = vec![line];
        out.extend(
            self.continuation
                .iter()
                .map(|l| format!("  {}", l.trim_start())),
        );
        for (keyword, entries) in [
            ("After:", &self.after),
            ("Was:", &self.was),
            ("Checks:", &self.checks),
        ] {
            if !entries.is_empty() {
                out.push(String::new());
                out.push(format!("  {keyword} {}", entries.join(", ")));
            }
        }
        if !self.verify.is_empty() {
            out.push(String::new());
            out.extend(self.verify.iter().map(|l| format!("  {}", l.trim_start())));
        }
        out.join("\n") + "\n"
    }
}

/// The text of a new stations file at version 1 holding `stations`.
fn new_file(habit: &str, stations: &[NewStation]) -> String {
    let body: Vec<String> = stations.iter().map(NewStation::block).collect();
    format!(
        "---\nepr-stations-version: {}\nhabit: {habit}\nversion: 1\n---\n\n{}",
        stations_file::FORMAT_VERSION,
        body.join("\n")
    )
}

/// `text`, `habit`'s file, with `stations` added before `## Retired` (or at the end) and
/// `version` raised by one. The heading is the one the parser read (V5), never a line that only
/// looks like it, such as one inside a fence.
fn extended_file(
    habit: &str,
    text: &str,
    version: u32,
    stations: &[NewStation],
) -> FlowResult<String> {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    raise_version(&mut lines, "the stations file", version)?;
    let heading = stations_file::parse_layout(habit, text)
        .ok()
        .and_then(|(_, layout)| layout.retired_heading);
    let at = heading.map_or(lines.len(), |line| (line - 1).min(lines.len()));
    let mut insert: Vec<String> = Vec::new();
    if at > 0 && !lines[at - 1].trim().is_empty() {
        insert.push(String::new());
    }
    for station in stations {
        insert.extend(station.block().lines().map(str::to_string));
        insert.push(String::new());
    }
    if at == lines.len() {
        insert.pop();
    }
    lines.splice(at..at, insert);
    Ok(lines.join("\n") + "\n")
}

/// Every frontmatter `version:` line of `lines` set to the version after `version`, which it
/// returns; refused when there is none, or when `u32` has no successor.
pub(crate) fn raise_version(lines: &mut [String], rel: &str, version: u32) -> FlowResult<u32> {
    let next = next_version(rel, version)?;
    let mut fence = 0;
    let mut raised = false;
    for line in lines.iter_mut() {
        if line == "---" {
            fence += 1;
            if fence == 2 {
                break;
            }
            continue;
        }
        if fence == 1 && line.starts_with("version:") {
            *line = format!("version: {next}");
            raised = true;
        }
    }
    if raised {
        Ok(next)
    } else {
        Err(refuse(format!(
            "{rel}'s `version:` line could not be found"
        )))
    }
}

/// The habit's atom path and the stations file path beside it.
pub(crate) fn paths_of(root: &Path, habit: &str) -> FlowResult<(String, String)> {
    let atom = super::registers::read_habits(root)?
        .into_iter()
        .find(|h| h.id == habit)
        .and_then(|h| h.source)
        .ok_or_else(|| refuse(format!("habit `{habit}` has no atom in this tree")))?;
    let file = super::station_check::sibling(&atom, &format!("{habit}{FILE_SUFFIX}"));
    Ok((atom, file))
}

/// Parse `text` as `habit`'s file, so nothing that does not parse is ever written.
pub(crate) fn checked(habit: &str, rel: &str, text: &str) -> FlowResult<()> {
    stations_file::parse(habit, text)
        .map(|_| ())
        .map_err(|errors| {
            refuse(format!(
                "the edited {rel} would not parse, so nothing was written: {}",
                errors
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("; ")
            ))
        })
}

/// The path [`write_all`] would write `rel` to, or its refusal: a path that is not plain and
/// relative, or that passes through a symbolic link anywhere below `root`, since a verb writes
/// only inside its checkout. Nothing is written (item 6 of the confirmation review: a verb checks
/// every file it will touch before it writes any).
fn writable(root: &Path, rel: &str) -> FlowResult<PathBuf> {
    let mut path = root.to_path_buf();
    for component in Path::new(rel).components() {
        let std::path::Component::Normal(part) = component else {
            return Err(refuse(format!(
                "{rel} is not a plain path inside this checkout, so nothing was written"
            )));
        };
        path.push(part);
        if std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(refuse(format!(
                "{} is a symbolic link, so {rel} was not written; a verb writes only inside its \
                 checkout",
                path.display()
            )));
        }
    }
    Ok(path)
}

/// The version after `version`, or a refusal when `u32` has none.
fn next_version(rel: &str, version: u32) -> FlowResult<u32> {
    version.checked_add(1).ok_or_else(|| {
        refuse(format!(
            "{rel} is at version {version}, the highest a stations file can hold, so no station \
             can be added to it"
        ))
    })
}

// ---------------------------------------------------------------------------
// add
// ---------------------------------------------------------------------------

/// What `epr flow station add` did.
#[derive(Debug, Serialize)]
pub struct AddOutcome {
    pub address: String,
    pub file: String,
    pub created: bool,
    pub version: u32,
}

/// `epr flow station add <habit>/<name> --title <t> …`: declare one station in its habit's file,
/// creating the file at version 1, else raising its version by one.
pub fn add(root: &Path, address: &str, station: NewStation) -> FlowResult<AddOutcome> {
    let Some((habit, name)) = address.split_once('/') else {
        return Err(refuse(format!("`{address}` is not <habit>/<name>")));
    };
    if !stations_file::is_station_name(name) {
        return Err(refuse(format!("`{name}` is not a station name")));
    }
    if station.title.trim().is_empty() {
        return Err(refuse("a station needs a --title"));
    }
    station.refuse_control()?;
    let station = NewStation {
        name: name.to_string(),
        ..station
    };
    let (_, rel) = paths_of(root, habit)?;
    let existing = match std::fs::read_to_string(root.join(&rel)) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(source) => {
            return Err(FlowError::Read {
                path: root.join(&rel),
                source,
            })
        }
    };
    let (text, created, version) = match existing {
        None => (new_file(habit, std::slice::from_ref(&station)), true, 1),
        Some(text) => {
            let file = stations_file::parse(habit, &text).map_err(|errors| {
                refuse(format!(
                    "{rel} does not parse, so nothing is added to it: {}",
                    errors
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join("; ")
                ))
            })?;
            if file.station(name).is_some() || file.retired.iter().any(|r| r.name == name) {
                return Err(refuse(format!(
                    "{rel} already declares `{name}`; a name is never reused"
                )));
            }
            (
                extended_file(habit, &text, file.version, std::slice::from_ref(&station))?,
                false,
                next_version(&rel, file.version)?,
            )
        }
    };
    checked(habit, &rel, &text)?;
    write_all(root, &[(rel.clone(), text)])?;
    Ok(AddOutcome {
        address: address.to_string(),
        file: rel,
        created,
        version,
    })
}

/// Resolve the same file and row identities the backlog reader offers. In particular a
/// duplicated row has no identity and a file-level intent cannot stand in for it.
pub(crate) fn backlog_intents(
    root: &Path,
    addresses: &[String],
) -> FlowResult<Vec<(Cid, elohim_epr_rea::Intent)>> {
    if addresses.is_empty() {
        return Ok(Vec::new());
    }
    let files = super::backlog::files(root)?;
    addresses
        .iter()
        .map(|address| {
            let (slug, row) = stations_file::backlog_target(address)
                .ok_or_else(|| refuse(format!("invalid backlog address `{address}`")))?;
            let Some(file) = files.iter().find(|f| f.slug == slug) else {
                return Err(refuse(format!("no backlog item declares `{address}`")));
            };
            if let Some(number) = row {
                if !file.rows.rows.iter().any(|r| r.number == number) {
                    return Err(refuse(format!(
                        "missing or duplicated backlog row `{address}`"
                    )));
                }
            }
            super::backlog::intent_for(&slug, row)
        })
        .collect()
}

/// Only a file gaining a backlog link needs the new grammar. Existing v1 prose that would
/// acquire meaning during the upgrade is caught by the writer's readback.
pub(crate) fn upgrade_for_links(lines: &mut [String]) -> FlowResult<()> {
    let mut found = false;
    for line in lines.iter_mut().skip(1).take_while(|l| l.trim() != "---") {
        if line.starts_with("epr-stations-version:") {
            *line = format!("epr-stations-version: {}", stations_file::BACKLOG_FORMAT);
            found = true;
        }
    }
    if !found {
        return Err(refuse("no epr-stations-version line in the frontmatter"));
    }
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct Satisfaction {
    pub address: String,
    pub file: String,
    pub version: u32,
    pub satisfies: Vec<String>,
    pub written: bool,
}

/// Append bindings to a live station. Existing commitments and the station's wording stay put.
pub fn satisfy(root: &Path, address: &str, targets: &[String]) -> FlowResult<Satisfaction> {
    let (habit, name) = address
        .split_once('/')
        .ok_or_else(|| refuse("expected <habit>/<name>"))?;
    if targets.is_empty() {
        return Err(refuse("expected at least one backlog address"));
    }
    let (_, rel) = paths_of(root, habit)?;
    let text = std::fs::read_to_string(writable(root, &rel)?)?;
    let (file, layout) = stations_file::parse_layout(habit, &text)
        .map_err(|errors| refuse(format!("{rel}: {}", errors[0])))?;
    let station = file
        .station(name)
        .ok_or_else(|| refuse(format!("no live station `{address}`")))?;
    let mut satisfies = station.satisfies.clone();
    for target in targets {
        if !satisfies.contains(target) {
            satisfies.push(target.clone());
        }
    }
    backlog_intents(root, &satisfies)?;
    let written = satisfies != station.satisfies;
    let mut version = file.version;
    if written {
        let mut lines: Vec<_> = text.lines().map(str::to_owned).collect();
        if file.format_version == stations_file::FORMAT_VERSION {
            upgrade_for_links(&mut lines)?;
            version = raise_version(&mut lines, &rel, version)?;
        }
        let at = layout.station(name).expect("parsed live station");
        let paragraph = format!("  Satisfies: {}", satisfies.join(", "));
        if let Some(&(first, end)) = at.typed.get(&stations_file::Typed::Satisfies) {
            lines.splice(first - 1..end - 1, [paragraph]);
        } else {
            let pos = at.declaring_end - 1;
            lines.splice(pos..pos, [String::new(), paragraph]);
        }
        let edited = lines.join("\n") + if text.ends_with('\n') { "\n" } else { "" };
        let parsed = stations_file::parse(habit, &edited)
            .map_err(|errors| refuse(format!("{rel}: {}", errors[0])))?;
        for old in &file.stations {
            let want = if old.name == name {
                &satisfies
            } else {
                &old.satisfies
            };
            if !parsed
                .station(&old.name)
                .is_some_and(|s| s.span == old.span && &s.satisfies == want)
            {
                return Err(refuse(format!(
                    "upgrading {rel} would reinterpret existing prose on `{}`",
                    old.name
                )));
            }
        }
        write_all(root, &[(rel.clone(), edited)])?;
    }
    Ok(Satisfaction {
        address: address.into(),
        file: rel,
        version,
        satisfies,
        written,
    })
}

// ---------------------------------------------------------------------------
// adopt
// ---------------------------------------------------------------------------

/// One habit's part of an adoption.
#[derive(Debug, Serialize)]
pub struct AdoptedHabit {
    pub habit: String,
    pub file: String,
    /// Written: the file was created or extended.
    pub written: bool,
    pub created: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<u32>,
    /// Stations declared by this run.
    pub declared: Vec<String>,
    /// Names the file already declared with the same words, left as they were.
    pub left: Vec<String>,
    /// Every reason the habit was refused; nothing was written for it then.
    pub refused: Vec<String>,
    /// Each `@requires:` tag this run wrote because the plan grammar read it from inside a code
    /// span of the station's line (§8): `` `<address>` (<path>:<line>): @requires:<cap> ``.
    pub from_code_spans: Vec<String>,
}

/// What `epr flow station adopt <plan>` did.
#[derive(Debug, Serialize)]
pub struct AdoptOutcome {
    pub plan: String,
    pub habits: Vec<AdoptedHabit>,
    /// Plans whose `Verify:` paragraphs moved into a stations file.
    pub plans_edited: Vec<String>,
}

impl AdoptOutcome {
    pub fn refused(&self) -> bool {
        self.habits.iter().any(|h| !h.refused.is_empty())
    }

    pub fn render(&self) -> String {
        let mut out = String::new();
        for h in &self.habits {
            if !h.refused.is_empty() {
                out.push_str(&format!("refused {} — nothing written for it:\n", h.habit));
                for why in &h.refused {
                    out.push_str(&format!("  {why}\n"));
                }
                continue;
            }
            out.push_str(&format!(
                "{} {} (version {}): declared {}; left as declared {}\n",
                if h.created {
                    "created"
                } else if h.written {
                    "extended"
                } else {
                    "unchanged"
                },
                h.file,
                h.version.map_or("?".into(), |v| v.to_string()),
                list(&h.declared),
                list(&h.left)
            ));
            if !h.from_code_spans.is_empty() {
                out.push_str(
                    "  tags read from inside a code span by the plan grammar (remove one from the \
                     file if the station does not need it):\n",
                );
                for tag in &h.from_code_spans {
                    out.push_str(&format!("    {tag}\n"));
                }
            }
        }
        for plan in &self.plans_edited {
            out.push_str(&format!("moved Verify: paragraphs out of {plan}\n"));
        }
        if !self.refused() {
            out.push_str(&format!(
                "commit the files, then run `epr flow station adopt {} --seal --session <id>` \
                 to clear the claims this left stale\n",
                self.plan
            ));
        }
        out
    }
}

fn list(names: &[String]) -> String {
    if names.is_empty() {
        "none".into()
    } else {
        names.join(", ")
    }
}

/// One plan line to adopt.
#[derive(Debug, Clone)]
struct Source {
    path: String,
    /// 1-based.
    line: usize,
    name: String,
    span: String,
    own_tags: Vec<String>,
    plan_tags: Vec<String>,
    held: bool,
}

/// A plan line's words as `adopt` writes them (§8, V1, D-adopt-label): each line's leading
/// whitespace set aside, and on the declaring line the `(serves …)` suffix removed with the
/// whitespace before it ([`without_suffix`]) and the label rewritten ([`canonical_line`]). Every
/// other byte is kept, trailing whitespace included. "Same words" is [`file_words`] of the file's
/// station equal to this, byte for byte.
pub fn plan_words(span: &str) -> String {
    let mut out = Vec::new();
    for (i, line) in span.split('\n').enumerate() {
        let mut line = line.trim_start().to_string();
        if i == 0 {
            line = without_suffix(&line);
            line = canonical_line(&line).unwrap_or(line);
        }
        out.push(line);
    }
    out.join("\n")
}

/// A file station's words, with each line's leading whitespace and the `@requires:` tags `adopt`
/// added from the plan's frontmatter (`added`, before the line's trailing whitespace) set aside,
/// and nothing else.
pub fn file_words(span: &str, added: &[String]) -> String {
    let mut out = Vec::new();
    for (i, line) in span.split('\n').enumerate() {
        let mut line = line.trim_start().to_string();
        if i == 0 {
            let end = line.trim_end().len();
            let trailing = line[end..].to_string();
            line.truncate(end);
            let mut added: Vec<String> = added
                .iter()
                .map(|cap| format!(" @requires:{cap}"))
                .collect();
            // Only the tags at the end of the line that `adopt` wrote, last first.
            while let Some(at) = added.iter().position(|tag| line.ends_with(tag.as_str())) {
                let tag = added.remove(at);
                line.truncate(line.len() - tag.len());
            }
            line.push_str(&trailing);
        }
        out.push(line);
    }
    out.join("\n")
}

/// `line` without its own `(serves …)` suffix and the whitespace between it and what precedes
/// it; every other byte copied, the tags and trailing whitespace after the suffix included (§8).
pub(crate) fn without_suffix(line: &str) -> String {
    match gaps::suffix_span(line) {
        Some((at, inner)) => {
            let end = at + "(serves ".len() + inner.len() + 1;
            let start = line[..at].trim_end().len();
            format!("{}{}", &line[..start], &line[end..])
        }
        None => line.to_string(),
    }
}

/// The title the canonical rewriting of a plan line gives (§8): after the separator, before the
/// line's own trailing tags and whitespace. What `differs from the declaration` compares with the
/// declared title, byte for byte.
pub(crate) fn canonical_title(body: &str) -> String {
    let line = without_suffix(body);
    let line = canonical_line(&line).unwrap_or(line);
    let (head, _) = split_tags(&line);
    head.split_once(" — ")
        .map_or(head, |(_, rest)| rest)
        .trim()
        .to_string()
}

/// The canonical rewriting of a declaring line (D-adopt-label), its trailing `@requires:` tags
/// kept after it: `**A** — X` for `**A** — X`, `A — X` and `**A — X**`, and `**A** — **X** Y` for
/// `**A — X** Y`. `None` for a line that is not `name — title`, or whose name's bold never
/// closes.
pub(crate) fn canonical_line(line: &str) -> Option<String> {
    let (head, tags) = split_tags(line);
    let (token, rest) = head.split_once(" — ")?;
    let canonical = if let Some(name) = token.strip_prefix("**").and_then(|t| t.strip_suffix("**"))
    {
        stations_file::is_station_name(name).then(|| format!("**{name}** — {rest}"))?
    } else if let Some(name) = token.strip_prefix("**") {
        if name.contains("**") || !stations_file::is_station_name(name) {
            return None;
        }
        let close = name_bold_close(rest)?;
        let (title, after) = (&rest[..close], &rest[close + 2..]);
        if after.trim().is_empty() {
            format!("**{name}** — {title}")
        } else {
            format!("**{name}** — **{title}**{after}")
        }
    } else {
        stations_file::is_station_name(token).then(|| format!("**{token}** — {rest}"))?
    };
    Some(format!("{canonical}{tags}"))
}

/// `line` and its trailing ` @requires:<cap>` tags, apart, as the declaration parser reads them
/// ([`stations_file::trailing_tags`]: runs of spaces or tabs between tags, whitespace at the end
/// passed over, a token inside a code span read as words); the bytes after the head are returned
/// as they are.
fn split_tags(line: &str) -> (&str, &str) {
    let (head, _) = stations_file::trailing_tags(line);
    (head, &line[head.len()..])
}

/// The byte offset in `rest` of the `**` that closes the name's bold (D-adopt-label), the rule
/// §8's author set: the line's `**` tokens (runs of exactly two `*` outside a code span, landing 4;
/// a run of any other length is not a token) are read left to right, the bold opened before the name
/// first on the stack; a token that can close (right-flanking) pairs with the nearest unpaired
/// opener before it, else one that can open (left-flanking) is pushed. The name's close is the
/// token that pairs with the opener before the name; every other token is copied where it stands,
/// an opener left unpaired on the line included (it may close on a continuation line). `None` when
/// the name's opener has no partner on its own line.
fn name_bold_close(rest: &str) -> Option<usize> {
    let spans = stations_file::code_spans(rest);
    // Openers not yet paired, as byte offsets; `None` is the one before the name.
    let mut open: Vec<Option<usize>> = vec![None];
    for at in star_pairs(rest) {
        if stations_file::in_code_span(&spans, at) {
            continue;
        }
        if right_flanking(rest, at) && !open.is_empty() {
            if open.pop() == Some(None) {
                return Some(at);
            }
        } else if left_flanking(rest, at) {
            open.push(Some(at));
        }
    }
    None
}

/// The byte offset of each run of exactly two `*` in `text` (§8, "Which `**` closes the name"): a
/// token. A run of any other length is not a token, and is copied where it stands.
fn star_pairs(text: &str) -> Vec<usize> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] != b'*' {
            at += 1;
            continue;
        }
        let start = at;
        while at < bytes.len() && bytes[at] == b'*' {
            at += 1;
        }
        if at - start == 2 {
            out.push(start);
        }
    }
    out
}

/// Whitespace, or the end of the text.
fn blank(c: Option<char>) -> bool {
    c.is_none_or(char::is_whitespace)
}

/// A CommonMark punctuation character, as far as this crate can tell without a Unicode
/// general-category table (none is in the eprfs lockfile, and adding one is not this landing's to
/// do): ASCII punctuation, and an explicit list of the common Unicode punctuation (P) and symbol
/// (S) characters. Everything else, a combining mark included, is not punctuation (Decision P1).
fn punct(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_ascii_punctuation() || UNICODE_PUNCTUATION.contains(c))
}

/// The common non-ASCII characters of Unicode's P and S categories that [`punct`] recognises.
const UNICODE_PUNCTUATION: &str = "\
    ‐‑‒–—―‖‗‘’‚‛“”„‟†‡•‣․‥…‧‰‱′″‴‵‶‷‸‹›※‼‽‾⁁⁂⁃⁄⁅⁆⁇⁈⁉⁊⁋⁌⁍⁎⁏⁐⁑⁒⁓⁔⁕⁖⁗⁘⁙⁚⁛⁜⁝⁞\
    ¡¢£¤¥¦§¨©«¬®¯°±´¶·¸»¿×÷\
    ←↑→↓↔⇐⇒⇔∀∂∃∅∈∉∑−∓∗√∝∞∧∨∩∪∫≈≠≡≤≥⊂⊃⊆⊇⊕⊗\
    ✓✔✗✘★☆■□▲△▶▷▼▽◆◇○●€₹™℃№\
    、。〃〈〉《》「」『』【】〔〕〖〗〘〙〚〛〜〝〞〟・";

/// CommonMark's left-flanking delimiter run, for the `**` at `at`.
fn left_flanking(text: &str, at: usize) -> bool {
    let before = text[..at].chars().next_back();
    let after = text[at + 2..].chars().next();
    !blank(after) && (!punct(after) || blank(before) || punct(before))
}

/// CommonMark's right-flanking delimiter run, for the `**` at `at`.
fn right_flanking(text: &str, at: usize) -> bool {
    let before = text[..at].chars().next_back();
    let after = text[at + 2..].chars().next();
    !blank(before) && (!punct(before) || blank(after) || punct(after))
}

/// The plan's text with each moved `Verify:` paragraph removed.
fn without_verify(text: &str, stations: &[usize]) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut drop: BTreeSet<usize> = BTreeSet::new();
    for &line in stations {
        if let Some((start, end)) = gaps::verify_paragraph(&lines, line - 1) {
            drop.extend(start..end);
            if start > 0 && lines[start - 1].trim().is_empty() {
                drop.insert(start - 1);
            }
        }
    }
    let kept: Vec<&str> = lines
        .iter()
        .enumerate()
        .filter(|(i, _)| !drop.contains(i))
        .map(|(_, l)| *l)
        .collect();
    let mut out = kept.join("\n");
    if text.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// What a plan line moves into the file.
fn new_station(root: &Path, source: &Source) -> NewStation {
    let text = std::fs::read_to_string(root.join(&source.path)).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    let first = source.span.split('\n').next().unwrap_or_default();
    // §8's rewriting of the declaring line, every byte not named copied; the tags `adopt` adds
    // from the frontmatter go before the line's trailing whitespace, each after a single space.
    let line = canonical_line(&without_suffix(first.trim_start())).map(|line| {
        let end = line.trim_end().len();
        let added: String = added_tags(source)
            .iter()
            .map(|cap| format!(" @requires:{cap}"))
            .collect();
        format!("{}{added}{}", &line[..end], &line[end..])
    });
    let title = canonical_title(first.trim_start());
    let continuation: Vec<String> = source
        .span
        .split('\n')
        .skip(1)
        .take_while(|l| !l.trim().is_empty())
        .map(str::to_string)
        .collect();
    let verify = gaps::verify_paragraph(&lines, source.line - 1)
        .map(|(start, end)| lines[start..end].iter().map(|l| l.to_string()).collect())
        .unwrap_or_default();
    NewStation {
        line,
        name: source.name.clone(),
        title,
        requires: if source.own_tags.is_empty() {
            source.plan_tags.clone()
        } else {
            source.own_tags.clone()
        },
        continuation,
        verify,
        ..NewStation::default()
    }
}

fn plan_tags(root: &Path, rel: &str) -> Vec<String> {
    std::fs::read_to_string(root.join(rel))
        .map(|text| super::placement::requires_env_of(&super::parse_frontmatter(&text)))
        .unwrap_or_default()
}

fn held(rel: &str) -> bool {
    super::scope::ZONES
        .iter()
        .any(|(_, held)| rel.starts_with(&format!("{held}/")))
}

/// `epr flow station adopt <plan>` in the checkout `root` (§8): per habit the plan names, whole
/// or nothing.
pub fn adopt(root: &Path, plan: &str) -> FlowResult<AdoptOutcome> {
    if !root.join(plan).is_file() {
        return Err(refuse(format!("{plan} is not a file in this checkout")));
    }
    let declared = stations::declared(root);
    stations::require_complete(&declared)?;
    let mut habits: BTreeSet<String> = declared
        .stations
        .iter()
        .filter(|s| s.path == plan && s.declaration.is_none())
        .map(|s| s.habit.clone())
        .collect();
    habits.extend(
        declared
            .lines
            .iter()
            .filter(|l| l.path == plan)
            .map(|l| l.habit.clone()),
    );
    habits.extend(
        declared
            .collisions
            .iter()
            .filter(|c| c.at.iter().any(|at| at.starts_with(&format!("{plan}:"))))
            .filter_map(|c| c.address.split_once('/').map(|(h, _)| h.to_string())),
    );
    let mut out = AdoptOutcome {
        plan: plan.to_string(),
        habits: Vec::new(),
        plans_edited: Vec::new(),
    };
    let mut plan_edits: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut writes: Vec<(String, String)> = Vec::new();
    for habit in habits {
        let (row, edits) = adopt_habit(root, plan, &habit, &declared)?;
        if row.refused.is_empty() {
            if let Some(text) = edits.file_text {
                writes.push((row.file.clone(), text));
            }
            for (path, line) in edits.moved {
                plan_edits.entry(path).or_default().push(line);
            }
        }
        out.habits.push(row);
    }
    for (path, lines) in plan_edits {
        let text = std::fs::read_to_string(root.join(&path)).map_err(|source| FlowError::Read {
            path: root.join(&path),
            source,
        })?;
        let edited = without_verify(&text, &lines);
        if edited != text {
            writes.push((path.clone(), edited));
            out.plans_edited.push(path);
        }
    }
    write_all(root, &writes)?;
    Ok(out)
}

/// Write every `(rel, text)` or none (confirmation reviews 2 and 3). Every target is checked
/// ([`writable`]) and every original is read before anything is written; a read that fails aborts
/// with nothing written. Each text goes to a new sibling created exclusively (`create_new`, which
/// refuses an existing path or symbolic link) under a name no other run predicts, with the
/// original's permissions; only then is each renamed into place. If a rename fails, each file
/// already put in place is restored the same way, from its original's bytes, and a restore that
/// fails is named: the error then says which files are left changed.
pub(crate) fn write_all(root: &Path, writes: &[(String, String)]) -> FlowResult<()> {
    let targets: Vec<PathBuf> = writes
        .iter()
        .map(|(rel, _)| writable(root, rel))
        .collect::<FlowResult<_>>()?;
    let mut originals: Vec<Option<(Vec<u8>, std::fs::Permissions)>> = Vec::new();
    for target in &targets {
        match std::fs::symlink_metadata(target) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => originals.push(None),
            Err(error) => {
                return Err(refuse(format!(
                    "{} could not be read ({error}), so nothing was written",
                    target.display()
                )))
            }
            Ok(meta) => {
                let bytes = std::fs::read(target).map_err(|error| {
                    refuse(format!(
                        "{} could not be read ({error}), so nothing was written",
                        target.display()
                    ))
                })?;
                originals.push(Some((bytes, meta.permissions())));
            }
        }
    }
    let mut staged: Vec<PathBuf> = Vec::new();
    let discard = |staged: &[PathBuf]| {
        for path in staged {
            let _ = std::fs::remove_file(path);
        }
    };
    for ((target, (_, text)), original) in targets.iter().zip(writes).zip(&originals) {
        let permissions = original.as_ref().map(|(_, p)| p.clone());
        match stage(target, text.as_bytes(), permissions) {
            Ok(temp) => staged.push(temp),
            Err(error) => {
                discard(&staged);
                return Err(refuse(format!(
                    "{} could not be written ({error}), so nothing was written",
                    target.display()
                )));
            }
        }
    }
    for (index, target) in targets.iter().enumerate() {
        let Err(error) = std::fs::rename(&staged[index], target) else {
            continue;
        };
        discard(&staged[index..]);
        let mut left: Vec<String> = Vec::new();
        for (done, original) in targets.iter().zip(&originals).take(index) {
            let restored = match original {
                Some((bytes, permissions)) => stage(done, bytes, Some(permissions.clone()))
                    .and_then(|temp| {
                        std::fs::rename(&temp, done).inspect_err(|_| {
                            let _ = std::fs::remove_file(&temp);
                        })
                    }),
                None => std::fs::remove_file(done),
            };
            if let Err(why) = restored {
                left.push(format!("{} ({why})", done.display()));
            }
        }
        return Err(refuse(if left.is_empty() {
            format!(
                "{} could not be put in place ({error}); every file put in place before it was \
                 restored, so nothing was written",
                target.display()
            )
        } else {
            format!(
                "{} could not be put in place ({error}), and these files are left changed: {}",
                target.display(),
                left.join(", ")
            )
        }));
    }
    Ok(())
}

/// `bytes` written to a new sibling of `target`, created exclusively under a name no other run
/// predicts, with `permissions` when given; the sibling's path. Nothing existing is opened.
fn stage(
    target: &Path,
    bytes: &[u8],
    permissions: Option<std::fs::Permissions>,
) -> std::io::Result<PathBuf> {
    use std::io::Write as _;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let mut name = std::ffi::OsString::from(".");
    name.push(target.file_name().unwrap_or_default());
    name.push(format!(
        ".epr-adopt-{}-{nanos:x}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let temp = target.with_file_name(name);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    let written = file
        .write_all(bytes)
        .and_then(|()| file.sync_all())
        .and_then(|()| match permissions {
            Some(p) => std::fs::set_permissions(&temp, p),
            None => Ok(()),
        });
    if let Err(error) = written {
        let _ = std::fs::remove_file(&temp);
        return Err(error);
    }
    Ok(temp)
}

struct HabitEdits {
    file_text: Option<String>,
    moved: Vec<(String, usize)>,
}

fn adopt_habit(
    root: &Path,
    plan: &str,
    habit: &str,
    declared: &Declared,
) -> FlowResult<(AdoptedHabit, HabitEdits)> {
    let (_, rel) = paths_of(root, habit)?;
    let mut row = AdoptedHabit {
        habit: habit.to_string(),
        file: rel.clone(),
        written: false,
        created: false,
        version: None,
        declared: Vec::new(),
        left: Vec::new(),
        refused: Vec::new(),
        from_code_spans: Vec::new(),
    };
    let mut edits = HabitEdits {
        file_text: None,
        moved: Vec::new(),
    };
    for collision in declared
        .collisions
        .iter()
        .filter(|c| c.address.starts_with(&format!("{habit}/")))
    {
        row.refused.push(format!(
            "two plan lines declare `{}` ({}); change one of them in the plans first",
            collision.address,
            collision.at.join(", ")
        ));
    }
    let file = declared.files.iter().find(|f| f.habit == habit);
    let mut sources: Vec<Source> = Vec::new();
    let mut existing: Option<(String, u32)> = None;
    match file {
        None => {
            // Every station any plan in the tree declares for the habit (refusal 10).
            for s in declared
                .stations
                .iter()
                .filter(|s| s.habit == habit && s.declaration.is_none())
            {
                sources.push(source_of(
                    root,
                    s.path.clone(),
                    s.line,
                    &s.name,
                    &s.span,
                    &s.requires_env,
                ));
            }
        }
        Some(file) => {
            if let Some(why) = &file.unreadable {
                row.refused.push(format!("{} {why}", file.path));
            }
            let Some(parsed) = &file.file else {
                return Ok((row, edits));
            };
            let text = std::fs::read_to_string(root.join(&file.path)).map_err(|source| {
                FlowError::Read {
                    path: root.join(&file.path),
                    source,
                }
            })?;
            existing = Some((text, parsed.version));
            let mut proposed: BTreeMap<&str, Vec<&super::station_files::PlanLine>> =
                BTreeMap::new();
            for line in declared
                .lines
                .iter()
                .filter(|l| l.path == plan && l.habit == habit)
            {
                match line.class {
                    LineClass::Proposal => proposed.entry(&line.name).or_default().push(line),
                    LineClass::Reference => {
                        let source = source_of(
                            root,
                            line.path.clone(),
                            line.line,
                            &line.name,
                            &line.span,
                            &line.requires_env,
                        );
                        let declared_station = parsed.station(&line.name);
                        let theirs = declared_station.map(|d| d.span.clone()).unwrap_or_default();
                        let set_aside = added_tags(&source);
                        if plan_words(&source.span) != file_words(&theirs, &set_aside) {
                            row.refused.push(format!(
                                "{} already declares `{}` with different words than {}:{}",
                                file.path, line.name, line.path, line.line
                            ));
                        } else if !row.left.contains(&line.name) {
                            row.left.push(line.name.clone());
                        }
                    }
                    _ => {}
                }
            }
            for (name, lines) in proposed {
                if lines.len() > 1 {
                    row.refused.push(format!(
                        "two plan lines declare `{habit}/{name}` ({}); change one of them first",
                        lines
                            .iter()
                            .map(|l| format!("{}:{}", l.path, l.line))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                    continue;
                }
                let l = lines[0];
                sources.push(source_of(
                    root,
                    l.path.clone(),
                    l.line,
                    &l.name,
                    &l.span,
                    &l.requires_env,
                ));
            }
        }
    }
    for source in &sources {
        if misplaced_tag(&source.span) {
            row.refused.push(format!(
                "`{habit}/{}` at {}:{} has a `@requires:` tag in the middle of the line, outside \
                 a code span; a stations file holds a tag only at the end of the line, so move it \
                 to the end of the plan line",
                source.name, source.path, source.line
            ));
        }
        if source.held && source.own_tags.is_empty() && source.plan_tags.is_empty() {
            row.refused.push(format!(
                "`{habit}/{}` comes from {}, a held plan, and resolves no requirement; declared \
                 as it stands it would come onto the plate",
                source.name, source.path
            ));
        }
    }
    if !row.refused.is_empty() {
        return Ok((row, edits));
    }
    let new: Vec<NewStation> = sources.iter().map(|s| new_station(root, s)).collect();
    // §8's comparison, for each station this run writes: the words in the file must be the plan's.
    for (source, station) in sources.iter().zip(&new) {
        if station.line.is_none() {
            row.refused.push(format!(
                "`{habit}/{}` at {}:{} cannot be written in the file's grammar with the same \
                 words: the bold opened before the name does not close on its own line",
                source.name, source.path, source.line
            ));
            continue;
        }
        let block = station.block();
        let theirs = block.strip_prefix("- ").unwrap_or(&block);
        let theirs = theirs.strip_suffix('\n').unwrap_or(theirs);
        if plan_words(&source.span) != file_words(theirs, &added_tags(source)) {
            row.refused.push(format!(
                "`{habit}/{}` at {}:{} cannot be written in the file's grammar with the same \
                 words",
                source.name, source.path, source.line
            ));
        }
    }
    if !row.refused.is_empty() || new.is_empty() {
        row.version = existing.as_ref().map(|(_, v)| *v);
        return Ok((row, edits));
    }
    let text = match &existing {
        None => {
            row.created = true;
            row.version = Some(1);
            new_file(habit, &new)
        }
        Some((text, version)) => {
            row.version = Some(next_version(&rel, *version)?);
            extended_file(habit, text, *version, &new)?
        }
    };
    if let Err(error) = checked(habit, &rel, &text) {
        row.refused.push(error.to_string());
        row.created = false;
        return Ok((row, edits));
    }
    row.written = true;
    row.declared = new.iter().map(|s| s.name.clone()).collect();
    for source in &sources {
        if source.own_tags.is_empty() {
            continue;
        }
        for cap in code_span_tags(&source.span) {
            row.from_code_spans.push(format!(
                "`{habit}/{}` ({}:{}): @requires:{cap}",
                source.name, source.path, source.line
            ));
        }
    }
    edits.file_text = Some(text);
    edits.moved = sources.iter().map(|s| (s.path.clone(), s.line)).collect();
    Ok((row, edits))
}

fn source_of(
    root: &Path,
    path: String,
    line: usize,
    name: &str,
    span: &str,
    own_tags: &[String],
) -> Source {
    Source {
        plan_tags: plan_tags(root, &path),
        held: held(&path),
        path,
        line,
        name: name.to_string(),
        span: span.to_string(),
        own_tags: own_tags.to_vec(),
    }
}

/// The tags `adopt` writes that the plan line does not carry at its end (§8).
fn added_tags(source: &Source) -> Vec<String> {
    added_tags_of(&source.span, &source.own_tags, &source.plan_tags)
}

/// The tags `adopt` adds to a station whose plan line has the span `span`, tags `own` as the plan
/// grammar reads them and plan requirement `plan` (§8): for a line with no tags, its plan's; else
/// those the plan grammar read from inside a code span ([`code_span_tags`]). Either way the
/// station's requirement is what the plan grammar resolved, and each added tag is set aside in the
/// same-words test and cleared by the seal.
fn added_tags_of(span: &str, own: &[String], plan: &[String]) -> Vec<String> {
    if own.is_empty() {
        plan.to_vec()
    } else {
        code_span_tags(span)
    }
}

/// The declaring line of `span` as the file's grammar reads it for tags: without leading
/// whitespace and the `(serves …)` suffix, apart from its trailing tags.
fn declaring_head(span: &str) -> (String, Vec<String>) {
    let first = span.split('\n').next().unwrap_or_default();
    let line = without_suffix(first.trim_start());
    let (head, caps) = stations_file::trailing_tags(&line);
    (
        head.to_string(),
        caps.into_iter().map(str::to_string).collect(),
    )
}

/// The capabilities the plan grammar reads from inside a code span of `span`'s declaring line and
/// the line's trailing tags do not already name, each once, in the order written (§8, "Adoption
/// changes no station's requirement"). `adopt` writes each as a trailing tag.
fn code_span_tags(span: &str) -> Vec<String> {
    let (head, trailing) = declaring_head(span);
    let mut out: Vec<String> = Vec::new();
    for (start, end) in stations_file::code_spans(&head) {
        for cap in env_scope::requires_tags(&head[start..end]) {
            if !trailing.contains(&cap) && !out.contains(&cap) {
                out.push(cap);
            }
        }
    }
    out
}

/// Whether `span`'s declaring line has a `@requires:` tag that is neither at its end nor inside a
/// code span: a tag the file cannot hold (§8).
fn misplaced_tag(span: &str) -> bool {
    stations_file::mentions_requires(&declaring_head(span).0)
}

// ---------------------------------------------------------------------------
// adopt --seal
// ---------------------------------------------------------------------------

/// One commitment `--seal` read.
#[derive(Debug, Serialize)]
pub struct SealRow {
    pub station: String,
    pub commitment: String,
    /// `cleared`, `accepted` (left for another session), `already fresh`, or why it stays stale.
    pub reading: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// What `epr flow station adopt <plan> --seal` did.
#[derive(Debug, Serialize)]
pub struct SealOutcome {
    pub plan: String,
    pub rows: Vec<SealRow>,
}

impl SealOutcome {
    pub fn render(&self) -> String {
        let mut out = String::new();
        for row in &self.rows {
            out.push_str(&format!(
                "{} {} — {}{}\n",
                row.station,
                row.commitment,
                row.reading,
                row.note
                    .as_deref()
                    .map(|n| format!(" (note {n})"))
                    .unwrap_or_default()
            ));
        }
        if self.rows.is_empty() {
            out.push_str("no claim on an adopted station reads stale\n");
        }
        out
    }
}

/// `--seal` (§8): in the checkout `checkout`, read every station of each habit the plan's
/// adoption reached (the habits of its named lines, now under a stations file) from the committed
/// file, and record a clearing ruling under `session` in `ledger_root`'s ledger for each standing
/// claim the adoption alone left stale. Refused, whatever it would seal, while any of those
/// habits' files differs from HEAD.
pub fn seal(
    checkout: &Path,
    ledger_root: &Path,
    plan: &str,
    session: &str,
) -> FlowResult<SealOutcome> {
    let declared = stations::declared(checkout);
    let habits: BTreeSet<String> = declared
        .lines
        .iter()
        .filter(|l| l.path == plan)
        .map(|l| l.habit.clone())
        .collect();
    for habit in &habits {
        let history = &declared.history;
        if history
            .current(habit)
            .is_some_and(|step| history.is_uncommitted(step.index))
        {
            let path = declared
                .files
                .iter()
                .find(|f| &f.habit == habit)
                .map_or_else(|| format!("{habit}'s stations file"), |f| f.path.clone());
            return Err(refuse(format!(
                "{path} differs from HEAD; commit it before --seal, which reads the committed \
                 declaration"
            )));
        }
    }
    stations::require_complete(&declared)?;
    let targets: Vec<&Station> = declared
        .stations
        .iter()
        .filter(|s| habits.contains(&s.habit) && s.declaration.is_some())
        .collect();
    let records = LocalFlowStore::open(ledger_root)?.records()?;
    let mut out = SealOutcome {
        plan: plan.to_string(),
        rows: Vec::new(),
    };
    for station in targets {
        let Ok(intent) = station.intent.parse::<Cid>() else {
            continue;
        };
        let moved = moved_words(checkout, &declared, station, plan);
        for (cid, record) in &records {
            let FlowRecord::Commitment(c) = record else {
                continue;
            };
            if !c.satisfies.contains(&intent) {
                continue;
            }
            let Some(sealed) =
                stations::slot(&c.resource_spec.classified_as, stations::WORDING_SLOT)
            else {
                continue;
            };
            if !super::reconciliation::commitment_stale(ledger_root, &records, station, cid, c) {
                continue;
            }
            let mut row = SealRow {
                station: station.address.clone(),
                commitment: cid.to_string(),
                reading: String::new(),
                note: None,
            };
            let state = super::reconciliation::commitment_state_of(ledger_root, &records, cid, c);
            let current = station.span.as_str();
            if state == "accepted" {
                row.reading = "accepted; nothing written — a session other than the adopting one \
                               clears it"
                    .into();
            } else if let Some(why) = match &moved {
                None => Some("left stale: the words the adoption moved could not be read".into()),
                Some(m) if m.digest != sealed => Some(format!(
                    "left stale: sealed {sealed}, which is not the words the adoption moved ({})",
                    m.digest
                )),
                Some(m) if plan_words(&m.span) != file_words(current, &m.added) => Some(
                    "left stale: the declaration's words are not the words the adoption moved"
                        .to_string(),
                ),
                Some(_) => None,
            } {
                row.reading = why;
            } else {
                let outcome = super::note::note_with_options(
                    ledger_root,
                    &cid.to_string(),
                    "ruling",
                    SEAL_REASON,
                    None,
                    None,
                    &super::note::NoteActor {
                        as_ref: None,
                        session: Some(session.to_string()),
                    },
                    &super::acceptance::AcceptanceOptions {
                        wording: Some(station.wording.clone()),
                        ..Default::default()
                    },
                )?;
                row.reading = "cleared".into();
                row.note = Some(outcome.record_cid);
            }
            out.rows.push(row);
        }
    }
    Ok(out)
}

/// The words a plan line declared for a station before the adoption moved it (V2): its digest,
/// its span, and the tags `adopt` added from that plan's frontmatter.
struct Moved {
    digest: String,
    span: String,
    added: Vec<String>,
}

/// [`Moved`], read in the parent of the commit at which the station was born in its stations
/// file, from the plans that refer to it now and `plan`.
fn moved_words(
    checkout: &Path,
    declared: &Declared,
    station: &Station,
    plan: &str,
) -> Option<Moved> {
    let history = &declared.history;
    let birth = history.born(&station.habit, &station.name)?;
    if history.is_uncommitted(birth) {
        return None;
    }
    let commit = history.timeline.get(birth)?;
    let mut paths: Vec<String> = station
        .declaration
        .as_ref()?
        .references
        .iter()
        .filter_map(|r| r.rsplit_once(':').map(|(p, _)| p.to_string()))
        .collect();
    paths.push(plan.to_string());
    paths.dedup();
    paths.into_iter().find_map(|path| {
        let text = git(checkout, &["show", &format!("{commit}^:{path}")])?;
        let fm = super::parse_frontmatter(&text);
        let line = gaps::stations(&text, &fm)
            .stations
            .into_iter()
            .find(|l| l.habit == station.habit && l.name == station.name)?;
        let added = added_tags_of(
            &line.span,
            &line.requires_env,
            &super::placement::requires_env_of(&fm),
        );
        Some(Moved {
            digest: line.wording,
            span: line.span,
            added,
        })
    })
}

fn git(root: &Path, args: &[&str]) -> Option<String> {
    git_bytes(root, args).and_then(|bytes| String::from_utf8(bytes).ok())
}

fn git_bytes(root: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let output = crate::process::build_command("git", args, root, &[])
        .output()
        .ok()?;
    output.status.success().then_some(output.stdout)
}

/// The checkout a verb edits: the repository holding the current directory, else `fallback`.
/// The path is taken byte for byte, without its one closing newline; nothing else is trimmed.
pub fn checkout_here(fallback: &Path) -> PathBuf {
    std::env::current_dir()
        .ok()
        .and_then(|cwd| git_bytes(&cwd, &["rev-parse", "--show-toplevel"]))
        .and_then(|bytes| toplevel_from(&bytes))
        .unwrap_or_else(|| fallback.to_path_buf())
}

/// The checkout root `git rev-parse --show-toplevel` printed: its bytes as they are, with only
/// Git's one terminating newline removed; `None` for empty or unterminated output.
fn toplevel_from(bytes: &[u8]) -> Option<PathBuf> {
    let bytes = bytes.strip_suffix(b"\n")?;
    (!bytes.is_empty())
        .then(|| path_from_bytes(bytes.to_vec()))
        .flatten()
}

#[cfg(unix)]
fn path_from_bytes(bytes: Vec<u8>) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    Some(PathBuf::from(std::ffi::OsString::from_vec(bytes)))
}

#[cfg(not(unix))]
fn path_from_bytes(bytes: Vec<u8>) -> Option<PathBuf> {
    String::from_utf8(bytes).ok().map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The checkout root is Git's bytes as printed, with only its one terminating newline removed:
    /// trailing spaces and bytes that are not UTF-8 are kept (confirmation review item 7).
    #[test]
    fn the_checkout_root_keeps_its_bytes_and_drops_only_gits_newline() {
        assert_eq!(toplevel_from(b"/w/a b \n"), Some(PathBuf::from("/w/a b ")));
        assert_eq!(toplevel_from(b"/w/x\n\n"), Some(PathBuf::from("/w/x\n")));
        assert_eq!(toplevel_from(b"\n"), None);
        assert_eq!(toplevel_from(b"/w/unterminated"), None);
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            let root = toplevel_from(b"/w/\xff\n").unwrap();
            assert_eq!(root.as_os_str().as_bytes(), b"/w/\xff");
        }
    }
}
