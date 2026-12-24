//! A **way** — an authored lens over records that already exist — and the **reading** it gives.
//!
//! Spec: `genesis/docs/superpowers/specs/2026-12-24-ways-and-means-lens-design.md`.
//!
//! This is a fold, not a new primitive. Two independent frameworks need the same one: Ostrom asks
//! of a commons who may take part, who watches and how a dispute is settled; Beer asks of a viable
//! system what it is for, what it keeps doing and who hears when it hurts. Both are lists of
//! questions over records someone else keeps, so the questions are authored ([`WayDeclaration`])
//! and the answers are computed ([`read`]) and never stored.
//!
//! What the fold holds itself to:
//!
//! - every line carries the CID of the record it repeats, by type;
//! - `open` (nobody answered) and `unread` (this reader could not look) are different answers;
//! - a line says what the evidence supports ([`Standing`]) apart from whose word it is ([`Word`]).
//!   A device or a signer speaks for itself. Being vouched for comes from someone else who tends
//!   the same network, so a line is [`Word::Tended`] only when a voucher other than its author is
//!   on record, and the fold works that out rather than being told;
//! - there is no total, score or grade.
//!
//! Pure: the caller gathers [`Evidence`], and decoding a document's YAML is the caller's.

use std::collections::{BTreeMap, BTreeSet};

use cid::Cid;
use serde::{Deserialize, Serialize, Serializer};

use crate::actor::{parse_acting_participant, ParticipantRef};
use crate::error::{FabricError, Result};
use crate::model::atom_cid;

/// The one declaration version this reader understands.
pub const WAY_VERSION: u32 = 1;
/// The schema key a signed way carries while it has no `EprKind` of its own.
pub const WAY_SCHEMA_KEY: &str = "way@1";

/// The kinds of record a question may be answered from. Closed on purpose: a way names what it
/// wants to know and never how to fetch it, so it can carry no query, path or code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source {
    Purpose,
    Charter,
    Collective,
    Steward,
    Offers,
    Needs,
    Bundles,
    Habits,
    Checks,
    Gate,
    Adoption,
    Bounds,
    Corrections,
    Governance,
    Stations,
    OfferTerms,
    Revocation,
    Follow,
    LocalFirst,
}

impl Source {
    pub const ALL: [Source; 19] = [
        Source::Purpose,
        Source::Charter,
        Source::Collective,
        Source::Steward,
        Source::Offers,
        Source::Needs,
        Source::Bundles,
        Source::Habits,
        Source::Checks,
        Source::Gate,
        Source::Adoption,
        Source::Bounds,
        Source::Corrections,
        Source::Governance,
        Source::Stations,
        Source::OfferTerms,
        Source::Revocation,
        Source::Follow,
        Source::LocalFirst,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Source::Purpose => "purpose",
            Source::Charter => "charter",
            Source::Collective => "collective",
            Source::Steward => "steward",
            Source::Offers => "offers",
            Source::Needs => "needs",
            Source::Bundles => "bundles",
            Source::Habits => "habits",
            Source::Checks => "checks",
            Source::Gate => "gate",
            Source::Adoption => "adoption",
            Source::Bounds => "bounds",
            Source::Corrections => "corrections",
            Source::Governance => "governance",
            Source::Stations => "stations",
            Source::OfferTerms => "offer-terms",
            Source::Revocation => "revocation",
            Source::Follow => "follow",
            Source::LocalFirst => "local-first",
        }
    }

    /// `None` for a name this reader does not know. The way stays readable; that source is unread.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.as_str() == name)
    }
}

/// One question. It names where an answer may come from, or says the answer is not this way's to
/// show; exactly one of the two.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Question {
    pub id: String,
    pub ask: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_ours: Option<String>,
}

/// An authored way. An unknown field is refused, so a term nobody reads never looks honoured.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WayDeclaration {
    pub way_version: u32,
    pub id: String,
    /// Whom the author learned from. A lineage, never a claim to speak for them.
    pub speaks_from: Vec<String>,
    pub questions: Vec<Question>,
}

fn way_err(why: impl Into<String>) -> FabricError {
    FabricError::InvalidWay(why.into())
}

fn is_slug(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

impl WayDeclaration {
    /// Refuse a declaration that could not be read honestly. An unknown source is not refused:
    /// see [`Self::unknown_sources`].
    pub fn validate(&self) -> Result<()> {
        if self.way_version != WAY_VERSION {
            return Err(way_err(format!(
                "wayVersion {} is not one this reader knows ({WAY_VERSION})",
                self.way_version
            )));
        }
        if !is_slug(&self.id) {
            return Err(way_err(format!("id `{}` is not a slug", self.id)));
        }
        if self.speaks_from.iter().any(|s| s.trim().is_empty()) {
            return Err(way_err("speaksFrom names an empty source"));
        }
        if self.questions.is_empty() {
            return Err(way_err("a way asks at least one question"));
        }
        let mut ids = BTreeSet::new();
        for q in &self.questions {
            if !is_slug(&q.id) {
                return Err(way_err(format!("question id `{}` is not a slug", q.id)));
            }
            if !ids.insert(q.id.as_str()) {
                return Err(way_err(format!("question `{}` is asked twice", q.id)));
            }
            if q.ask.trim().is_empty() {
                return Err(way_err(format!("question `{}` asks nothing", q.id)));
            }
            match (&q.from, &q.not_ours) {
                (Some(_), Some(_)) => {
                    return Err(way_err(format!(
                        "question `{}` has both `from` and `notOurs`; it is one or the other",
                        q.id
                    )))
                }
                (None, None) => {
                    return Err(way_err(format!(
                        "question `{}` needs `from`, or `notOurs` with a reason",
                        q.id
                    )))
                }
                (Some(from), None) => {
                    let distinct: BTreeSet<&String> = from.iter().collect();
                    if from.is_empty() || distinct.len() != from.len() {
                        return Err(way_err(format!(
                            "question `{}` must name its sources, each once",
                            q.id
                        )));
                    }
                }
                (None, Some(reason)) if reason.trim().is_empty() => {
                    return Err(way_err(format!(
                        "question `{}` says `notOurs` without a reason",
                        q.id
                    )))
                }
                (None, Some(_)) => {}
            }
        }
        Ok(())
    }

    /// The sources this reader does not know, each once, in the order asked.
    pub fn unknown_sources(&self) -> Vec<&str> {
        let mut seen = BTreeSet::new();
        self.questions
            .iter()
            .flat_map(|q| q.from.iter().flatten())
            .map(String::as_str)
            .filter(|name| Source::parse(name).is_none() && seen.insert(*name))
            .collect()
    }

    /// The address of what this way asks. The author's prose and signature are not part of it.
    pub fn identity_cid(&self) -> Result<Cid> {
        atom_cid(self)
    }
}

/// A way document: the exact text and its validated declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WayDocument {
    path: String,
    text: String,
    declaration: WayDeclaration,
}

impl WayDocument {
    /// The frontmatter between the opening `---` and the next one.
    pub fn frontmatter<'a>(path: &str, text: &'a str) -> Result<&'a str> {
        text.strip_prefix("---\n")
            .and_then(|rest| rest.split_once("\n---\n"))
            .map(|(front, _)| front)
            .ok_or_else(|| way_err(format!("{path}: a way opens with `---` frontmatter")))
    }

    pub fn new(path: &str, text: &str, declaration: WayDeclaration) -> Result<Self> {
        declaration.validate().map_err(|e| match e {
            FabricError::InvalidWay(why) => way_err(format!("{path}: {why}")),
            other => other,
        })?;
        Ok(Self {
            path: path.to_string(),
            text: text.to_string(),
            declaration,
        })
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn declaration(&self) -> &WayDeclaration {
        &self.declaration
    }
}

/// What a record's own evidence supports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Standing {
    /// Declared, and its record carries evidence.
    Shown,
    /// Declared only.
    Said,
    /// Its own record says it does not hold.
    Contrary,
}

/// Someone who vouches: a participant, never a device. A device is a thing a steward acts through
/// and holds no trust of its own, so a key (`did:key:…`) is refused here, as is a service. That
/// this participant holds a Steward affiliation is the caller's to have read.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct Steward(String);

impl Steward {
    /// # Errors
    ///
    /// When `name` is not a participant who can act.
    pub fn named(name: &str) -> Result<Self> {
        parse_acting_participant(name)?;
        Ok(Self(name.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether this is known to be someone other than `author`. Two builds of one agent role are
    /// one author, and an author that names no participant (a bare key) could be this steward's
    /// own device, so it is not known to be someone else.
    fn is_other_than(&self, author: &str) -> bool {
        match (
            parse_acting_participant(&self.0),
            parse_acting_participant(author),
        ) {
            (
                Ok(ParticipantRef::Agent { role: a, .. }),
                Ok(ParticipantRef::Agent { role: b, .. }),
            ) => a != b,
            (Ok(a), Ok(b)) => a != b,
            _ => false,
        }
    }
}

/// Whose word a line is. Never an input: [`Line::word`] derives it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "word")]
pub enum Word {
    /// The word of whoever made the record, a device's attestation about itself included.
    Own,
    /// Vouched for by a steward other than its author.
    Tended { by: Vec<Steward> },
}

fn cid_string<S: Serializer>(cid: &Cid, s: S) -> std::result::Result<S::Ok, S::Error> {
    s.collect_str(cid)
}

/// One thing a record says, and the record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub standing: Standing,
    pub statement: String,
    #[serde(serialize_with = "cid_string")]
    pub record: Cid,
    /// Where the record is found, for a person who wants to open it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    /// When the evidence was made, as the record states it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub as_of: Option<String>,
    /// The wider scope this was declared for, when it is not the one being read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inherited_from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// Stewards who vouched on record and have not withdrawn. One steward acting through several
    /// devices is one voucher.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub vouched_by: Vec<Steward>,
}

impl Line {
    pub fn new(standing: Standing, statement: impl Into<String>, record: Cid) -> Self {
        Self {
            standing,
            statement: statement.into(),
            record,
            at: None,
            as_of: None,
            inherited_from: None,
            author: None,
            vouched_by: Vec::new(),
        }
    }

    #[must_use]
    pub fn at(mut self, path: impl Into<String>) -> Self {
        self.at = Some(path.into());
        self
    }

    /// Whose word this is. With no author on record nobody can be shown to be someone else, so
    /// the line stays its own word whoever vouched.
    pub fn word(&self) -> Word {
        let Some(author) = &self.author else {
            return Word::Own;
        };
        let by: BTreeSet<&Steward> = self
            .vouched_by
            .iter()
            .filter(|v| v.is_other_than(author))
            .collect();
        if by.is_empty() {
            Word::Own
        } else {
            Word::Tended {
                by: by.into_iter().cloned().collect(),
            }
        }
    }
}

/// What looking at one source gave. No lines is "read, and nothing there".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceReading {
    Read {
        lines: Vec<Line>,
        /// Why nothing was found, when the caller can say more than "no record": a wider scope's
        /// promises, for one, which do not count as this scope's own.
        note: Option<String>,
    },
    Unread(String),
}

impl SourceReading {
    pub fn lines(lines: Vec<Line>) -> Self {
        Self::Read { lines, note: None }
    }

    /// Read, and nothing there, for a reason worth telling.
    pub fn nothing(note: impl Into<String>) -> Self {
        Self::Read {
            lines: Vec::new(),
            note: Some(note.into()),
        }
    }
}

/// Everything the caller could gather for one scope. A source it did not look at is absent, and
/// absent reads as unread.
pub type Evidence = BTreeMap<Source, SourceReading>;

/// A question's answer, as strong as its weakest line (the rule `Composition::Min` names).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    /// Every line is shown and every source could be read.
    Shown,
    /// There is an answer, and some of it is only declared or unread.
    Said,
    /// Some line's own record says it does not hold. The weakest answer there is, so it is never
    /// folded into "only said": a promise known not to hold is not one that nobody checked.
    Contrary,
    /// Every source was read and none had a record.
    Open,
    /// Nothing was found, and something could not be read.
    Unread,
    /// The way says this is not its to show.
    NA,
}

/// A source that gave no line, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Gap {
    pub source: String,
    /// `true` when the source could not be read, `false` when it was read and held nothing.
    pub unread: bool,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnswerLine {
    pub source: &'static str,
    #[serde(flatten)]
    pub line: Line,
    #[serde(flatten)]
    pub word: Word,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    pub id: String,
    pub ask: String,
    pub state: State,
    /// Every line is vouched for by someone other than its author. `false` with no lines.
    pub tended: bool,
    pub lines: Vec<AnswerLine>,
    pub gaps: Vec<Gap>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_ours: Option<String>,
}

/// What one way says of one scope, from the records one device holds. Computed, never stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reading {
    pub way: String,
    #[serde(serialize_with = "cid_string")]
    pub way_cid: Cid,
    pub answers: Vec<Answer>,
}

/// Read `evidence` through `way`.
///
/// # Errors
///
/// When the declaration does not validate or cannot be addressed.
pub fn read(way: &WayDeclaration, evidence: &Evidence) -> Result<Reading> {
    way.validate()?;
    Ok(Reading {
        way: way.id.clone(),
        way_cid: way.identity_cid()?,
        answers: way.questions.iter().map(|q| answer(q, evidence)).collect(),
    })
}

fn answer(q: &Question, evidence: &Evidence) -> Answer {
    let mut lines = Vec::new();
    let mut gaps = Vec::new();
    for name in q.from.iter().flatten() {
        let gap = |unread, reason: String| Gap {
            source: name.clone(),
            unread,
            reason,
        };
        let Some(source) = Source::parse(name) else {
            gaps.push(gap(true, "this reader does not know this source".into()));
            continue;
        };
        match evidence.get(&source) {
            None => gaps.push(gap(true, "this reader did not look".into())),
            Some(SourceReading::Unread(why)) => gaps.push(gap(true, why.clone())),
            Some(SourceReading::Read { lines: found, note }) => {
                if found.is_empty() {
                    gaps.push(gap(
                        false,
                        note.clone().unwrap_or_else(|| "no record".into()),
                    ));
                }
                lines.extend(found.iter().map(|line| AnswerLine {
                    source: source.as_str(),
                    word: line.word(),
                    line: line.clone(),
                }));
            }
        }
    }
    // What does not hold is read first; the rest keeps the order the way asked in.
    lines.sort_by_key(|l| l.line.standing != Standing::Contrary);
    let unread = gaps.iter().any(|g| g.unread);
    let state = if q.not_ours.is_some() {
        State::NA
    } else if lines.is_empty() {
        if unread {
            State::Unread
        } else {
            State::Open
        }
    } else if lines.iter().any(|l| l.line.standing == Standing::Contrary) {
        State::Contrary
    } else if !unread && lines.iter().all(|l| l.line.standing == Standing::Shown) {
        State::Shown
    } else {
        State::Said
    };
    Answer {
        id: q.id.clone(),
        ask: q.ask.clone(),
        state,
        tended: !lines.is_empty() && lines.iter().all(|l| l.word != Word::Own),
        lines,
        gaps,
        not_ours: q.not_ours.clone(),
    }
}

/// How one followed thing stands on this device: what it declares beside what runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case", tag = "drift")]
pub enum Drift {
    /// The scope makes this and the device does not follow it.
    NotFollowed { name: String },
    /// Followed, and nothing of it has been observed on the device.
    NotObserved { name: String },
    /// Followed, and the version the device has is not the one it chose.
    Behind {
        name: String,
        chosen: String,
        applied: String,
    },
    /// Followed, and the device has what it chose.
    Settled { name: String, applied: String },
}

/// What a device follows and runs of one thing. `chosen` is the version it settled on, if known.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Observed {
    pub chosen: Option<String>,
    pub applied: Option<String>,
}

/// Compare what a scope makes with what this device follows. Pure, and it decides nothing.
pub fn drift(makes: &[String], follows: &BTreeMap<String, Observed>) -> Vec<Drift> {
    let distinct: BTreeSet<&String> = makes.iter().collect();
    distinct
        .into_iter()
        .map(|name| {
            let name = name.clone();
            match follows.get(&name) {
                None => Drift::NotFollowed { name },
                Some(Observed { applied: None, .. }) => Drift::NotObserved { name },
                Some(Observed {
                    chosen: Some(chosen),
                    applied: Some(applied),
                }) if chosen != applied => Drift::Behind {
                    name,
                    chosen: chosen.clone(),
                    applied: applied.clone(),
                },
                Some(Observed {
                    applied: Some(applied),
                    ..
                }) => Drift::Settled {
                    name,
                    applied: applied.clone(),
                },
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cid(text: &str) -> Cid {
        elohim_epr::cid::compute_cid(text.as_bytes())
    }

    fn steward(name: &str) -> Steward {
        Steward::named(name).unwrap()
    }

    fn question(id: &str, from: &[&str]) -> Question {
        Question {
            id: id.into(),
            ask: format!("{id}?"),
            from: Some(from.iter().map(|s| (*s).to_string()).collect()),
            not_ours: None,
        }
    }

    fn way(questions: Vec<Question>) -> WayDeclaration {
        WayDeclaration {
            way_version: WAY_VERSION,
            id: "test".into(),
            speaks_from: vec![],
            questions,
        }
    }

    fn line(standing: Standing) -> Line {
        Line::new(standing, "it keeps this", cid("r"))
    }

    fn one(from: &[&str], evidence: Evidence) -> Answer {
        read(&way(vec![question("q", from)]), &evidence)
            .unwrap()
            .answers
            .remove(0)
    }

    fn habits(lines: Vec<Line>) -> Evidence {
        Evidence::from([(Source::Habits, SourceReading::lines(lines))])
    }

    #[test]
    fn every_source_name_round_trips() {
        for s in Source::ALL {
            assert_eq!(Source::parse(s.as_str()), Some(s));
        }
        let names: BTreeSet<_> = Source::ALL.iter().map(|s| s.as_str()).collect();
        assert_eq!(names.len(), Source::ALL.len());
    }

    #[test]
    fn an_answer_is_as_strong_as_its_weakest_line() {
        let shown = one(&["habits"], habits(vec![line(Standing::Shown)]));
        assert_eq!(shown.state, State::Shown);
        let a = one(
            &["habits"],
            habits(vec![line(Standing::Shown), line(Standing::Said)]),
        );
        assert_eq!(a.state, State::Said);
    }

    #[test]
    fn what_does_not_hold_is_never_folded_into_only_said() {
        let mixed = vec![
            line(Standing::Shown),
            line(Standing::Said),
            line(Standing::Contrary),
        ];
        // An unread source beside it does not soften it either.
        let a = one(&["habits", "songs"], habits(mixed));
        assert_eq!(a.state, State::Contrary);
        let order: Vec<Standing> = a.lines.iter().map(|l| l.line.standing).collect();
        assert_eq!(
            order,
            [Standing::Contrary, Standing::Shown, Standing::Said],
            "read first, the rest in order"
        );
    }

    #[test]
    fn nothing_there_is_open_and_not_looking_is_unread() {
        assert_eq!(one(&["habits"], habits(vec![])).state, State::Open);
        assert_eq!(one(&["habits"], Evidence::new()).state, State::Unread);
        let refused = Evidence::from([(Source::Habits, SourceReading::Unread("no ledger".into()))]);
        let a = one(&["habits"], refused);
        assert_eq!(a.state, State::Unread);
        assert_eq!(a.gaps[0].reason, "no ledger");
    }

    #[test]
    fn an_unknown_source_is_kept_and_reads_unread() {
        let w = way(vec![question("q", &["songs", "habits"])]);
        assert_eq!(w.unknown_sources(), ["songs"]);
        let a = one(&["songs"], habits(vec![]));
        assert_eq!(a.state, State::Unread);
        // Beside a shown line it still keeps the whole question from reading as shown.
        let a = one(&["habits", "songs"], habits(vec![line(Standing::Shown)]));
        assert_eq!(a.state, State::Said);
    }

    #[test]
    fn an_empty_source_is_named_even_when_another_answered() {
        let mut e = habits(vec![line(Standing::Shown)]);
        e.insert(
            Source::Checks,
            SourceReading::Read {
                lines: vec![],
                note: Some("3 of the wider scope".into()),
            },
        );
        let a = one(&["habits", "checks"], e);
        assert_eq!(a.state, State::Shown);
        assert_eq!(a.gaps.len(), 1);
        assert_eq!(a.gaps[0].reason, "3 of the wider scope");
        assert!(!a.gaps[0].unread);
    }

    #[test]
    fn not_ours_is_a_complete_answer() {
        let mut q = question("rest", &[]);
        q.from = None;
        q.not_ours = Some("held by the elders".into());
        let r = read(&way(vec![q]), &Evidence::new()).unwrap();
        assert_eq!(r.answers[0].state, State::NA);
        assert!(r.answers[0].gaps.is_empty());
    }

    #[test]
    fn a_device_is_not_a_steward() {
        for not_one in [
            "did:key:z6MkpZRh",
            "z6MkpZRh",
            "service:jenkins",
            "device:laptop",
        ] {
            assert!(Steward::named(not_one).is_err(), "{not_one}");
        }
        // A line a device made stays its own word: the steward may be the one who holds it.
        let mut l = line(Standing::Shown);
        l.author = Some("did:key:z6MkpZRh".into());
        l.vouched_by = vec![steward("human:a")];
        assert_eq!(l.word(), Word::Own);
    }

    #[test]
    fn nobody_vouches_for_themselves() {
        let mut l = line(Standing::Shown);
        assert_eq!(l.word(), Word::Own);
        l.vouched_by = vec![steward("human:a")];
        assert_eq!(l.word(), Word::Own, "no author on record");
        l.author = Some("human:a".into());
        assert_eq!(l.word(), Word::Own, "its own author");
        l.vouched_by
            .extend([steward("human:b"), steward("human:b")]);
        let by = vec![steward("human:b")];
        assert_eq!(l.word(), Word::Tended { by }, "one steward, once");
        l.author = Some("agent:scribe@claude-opus-5-6".into());
        l.vouched_by = vec![steward("agent:scribe@claude-sonnet-5-6")];
        assert_eq!(l.word(), Word::Own, "another build of the same role");
    }

    #[test]
    fn evidence_does_not_buy_standing_and_one_untended_line_is_enough() {
        let mut vouched = line(Standing::Said);
        vouched.author = Some("human:a".into());
        vouched.vouched_by = vec![steward("human:b")];
        let a = one(&["habits"], habits(vec![vouched.clone()]));
        assert_eq!((a.state, a.tended), (State::Said, true));
        let a = one(&["habits"], habits(vec![vouched, line(Standing::Shown)]));
        assert!(!a.tended);
        let a = one(&["habits"], habits(vec![line(Standing::Shown)]));
        assert_eq!((a.state, a.tended), (State::Shown, false));
        assert!(!one(&["habits"], habits(vec![])).tended);
    }

    #[test]
    fn two_ways_open_the_same_record() {
        let e = habits(vec![line(Standing::Shown)]);
        let mut other = way(vec![question("watch", &["habits"])]);
        other.id = "other".into();
        let a = read(&way(vec![question("keeps", &["habits"])]), &e).unwrap();
        let b = read(&other, &e).unwrap();
        assert_ne!(a.way_cid, b.way_cid);
        assert_eq!(
            a.answers[0].lines[0].line.record,
            b.answers[0].lines[0].line.record
        );
    }

    #[test]
    fn a_reading_serialises_with_its_record_and_word_and_no_score() {
        let r = read(
            &way(vec![question("q", &["habits"])]),
            &habits(vec![line(Standing::Shown)]),
        )
        .unwrap();
        let v = serde_json::to_value(&r).unwrap();
        let l = &v["answers"][0]["lines"][0];
        assert_eq!(l["record"], cid("r").to_string());
        assert_eq!(l["word"], "own");
        assert_eq!(l["standing"], "shown");
        let keys: Vec<_> = v.as_object().unwrap().keys().cloned().collect();
        assert_eq!(keys, ["answers", "way", "wayCid"]);
    }

    #[test]
    fn a_way_that_could_not_be_read_honestly_is_refused() {
        type Break = (&'static str, fn(&mut WayDeclaration));
        let breaks: [Break; 9] = [
            ("version", |w| w.way_version = 2),
            ("id", |w| w.id = "Not A Slug".into()),
            ("lineage", |w| w.speaks_from = vec![" ".into()]),
            ("no questions", |w| w.questions.clear()),
            ("twice", |w| {
                let q = w.questions[0].clone();
                w.questions.push(q);
            }),
            ("empty ask", |w| w.questions[0].ask = " ".into()),
            ("both", |w| w.questions[0].not_ours = Some("x".into())),
            ("neither", |w| w.questions[0].from = None),
            ("no sources", |w| w.questions[0].from = Some(vec![])),
        ];
        assert!(way(vec![question("q", &["habits"])]).validate().is_ok());
        for (name, spoil) in breaks {
            let mut w = way(vec![question("q", &["habits"])]);
            spoil(&mut w);
            assert!(w.validate().is_err(), "{name}");
            assert!(read(&w, &Evidence::new()).is_err(), "{name}");
        }
    }

    #[test]
    fn an_unknown_field_is_refused() {
        let json = serde_json::json!({
            "wayVersion": 1, "id": "x", "speaksFrom": [], "gates": true,
            "questions": [{"id": "q", "ask": "q?", "from": ["habits"]}]
        });
        assert!(serde_json::from_value::<WayDeclaration>(json).is_err());
    }

    #[test]
    fn drift_names_each_case_and_an_unknown_choice_is_not_called_behind() {
        let seen = |chosen: Option<&str>, applied: Option<&str>| Observed {
            chosen: chosen.map(Into::into),
            applied: applied.map(Into::into),
        };
        let follows = BTreeMap::from([
            ("b".to_string(), seen(Some("2"), None)),
            ("c".to_string(), seen(Some("2"), Some("1"))),
            ("d".to_string(), seen(None, Some("1"))),
        ]);
        let makes: Vec<String> = ["a", "b", "c", "d", "a"].map(Into::into).into();
        let found = drift(&makes, &follows);
        assert_eq!(found.len(), 4);
        assert!(matches!(found[0], Drift::NotFollowed { .. }));
        assert!(matches!(found[1], Drift::NotObserved { .. }));
        assert!(matches!(found[2], Drift::Behind { .. }));
        assert!(matches!(found[3], Drift::Settled { .. }));
    }
}
