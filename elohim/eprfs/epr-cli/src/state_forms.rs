//! The forms of the files that two releases of epr share on one device.
//!
//! A device tries a new epr beside the installed one, and both use the same stored files. **A
//! release writes only forms the installed release reads.** `epr state forms --json` states what
//! this release reads and writes. `epr state compare` asks two releases and names every form the
//! candidate writes and the installed one does not read.
//!
//! A form is `<store>/<version>`: one file's record shape, as a reader of it needs it. To change
//! what is written to a store:
//!
//! 1. Give the new shape a new name in [`READS`], teach the reader both shapes, and commit a
//!    sample of the new one as `tests/fixtures/state-forms/<store>/<version>.sample`.
//! 2. Release that. Other devices install it.
//! 3. In a later release, move the name in [`WRITES`] to the new form and write it.
//!
//! A sample is never edited to follow the code. A form leaves [`READS`] only when no device can
//! still hold it. A new store that a running `epr peer serve` and an installed epr both use gets
//! its own form when an unknown field or a newer version in it makes the other release fail.
//!
//! Two such files have no form yet, so a compatible answer says nothing about them: the feedback
//! store's `transaction.json`, which only an interrupted write leaves behind, and the supervised
//! runtime's `manifest.json` and passport, whose shapes ark owns.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::ExitCode;

use serde::{Deserialize, Serialize};

use crate::payload::PayloadFormat;
use crate::private_probe;

#[cfg(test)]
mod tests;

/// The forms this release reads, besides the payload store's.
const READS: &[&str] = &[
    // `<device config dir>/layout.json`: the saved device locations.
    "device-layout/v1",
    // `<device config dir>/device-offer.json`: what this device offers to carried work.
    "device-offer/v1",
    // `.eprfs/status/feedback/state.json`, the generation it names, and the line that stops
    // writers of the older layout.
    "feedback-checkpoint/v2",
    // `.eprfs/status/feedback.jsonl` or a feedback generation: one retained record per line.
    "feedback-log/v1",
    // `<peer dir>/fetch-queue/*.done.json`: what the daemon answers a queued fetch.
    "fetch-answer/v1",
    // `<peer dir>/fetch-queue/*.json`: a fetch the CLI queues for the daemon.
    "fetch-request/v1",
    // `.eprfs/status/flows.jsonl`: one flow record and its CID per line.
    "flow-log/v1",
    // `<peer dir>/heads.json`.
    "head-table/v1",
    // `<peer dir>/live-hosts-v1.json`: the signed hosting agreement.
    "live-host-agreement/v1",
    // `<peer dir>/live-contribution.json`: this device's signed consent.
    "live-host-consent/v1",
    // `.eprfs/status/participants/<handle>.jsonl`: one roster row and its CID per line.
    "participant-roster/v1",
    // The same file with `signerBinding` rows. One such row fails the whole roster for a release
    // that does not list this form, so none is written until every admitted device reads it: the
    // name in `WRITES` is what lets `epr actor device signer --append` write to a checkout.
    "participant-roster/v2",
    // The signed statement at `channel/binding`, in `lane-freeze-v1.json` and
    // `lane-stage-v1.json`, and inside each row of the statement cache.
    "serve-statement/v1",
    // `<peer dir>/served-stores.json`.
    "served-stores/v1",
    // `.eprfs/status/crossing-binding.json`.
    "statement-cache/v1",
    // `<peer dir>/storage-<key>.json`: the signed set of storage builds accepted for one key.
    "storage-variant-set/v1",
];

/// The forms this release writes, besides the payload store's.
const WRITES: &[&str] = &[
    "device-layout/v1",
    "device-offer/v1",
    "feedback-checkpoint/v2",
    "feedback-log/v1",
    "fetch-answer/v1",
    "fetch-request/v1",
    "flow-log/v1",
    "head-table/v1",
    "live-host-agreement/v1",
    "live-host-consent/v1",
    "participant-roster/v1",
    "serve-statement/v1",
    "served-stores/v1",
    "statement-cache/v1",
    "storage-variant-set/v1",
];

/// Whether this release writes `form`. A writer that must wait for every device's reader asks here
/// before it writes.
pub(crate) fn writes(form: &str) -> bool {
    WRITES.contains(&form)
}

/// How another epr is asked for its forms.
const FORMS_QUESTION: [&str; 3] = ["state", "forms", "--json"];

/// The candidate writes only forms the installed release reads.
const COMPATIBLE: u8 = 0;
/// The candidate writes a form the installed release does not read.
const UNREADABLE: u8 = 1;
/// The command line is not one this verb takes.
const USAGE: u8 = 2;
/// One of the two releases did not answer.
const UNANSWERED: u8 = 3;

/// The forms one release reads and writes. Both lists serialize sorted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StateForms {
    reads: BTreeSet<String>,
    writes: BTreeSet<String>,
}

/// An answer as another release sends it. A key this release does not know is ignored, so a later
/// release can say more without becoming unreadable here.
#[derive(Deserialize)]
struct Answer {
    reads: Vec<String>,
    writes: Vec<String>,
}

impl StateForms {
    /// What this release reads and writes.
    ///
    /// The payload store's forms are the formats this binary links, and of those the ones it
    /// writes.
    pub fn of_this_release() -> Self {
        Self::with_payload(&PayloadFormat::supported(), PayloadFormat::written)
    }

    fn with_payload(opened: &[PayloadFormat], written: impl Fn(PayloadFormat) -> bool) -> Self {
        let named = |forms: &[&str], payload: &mut dyn Iterator<Item = PayloadFormat>| {
            forms
                .iter()
                .map(ToString::to_string)
                .chain(payload.map(|format| format!("payload-store/{format}")))
                .collect()
        };
        Self {
            reads: named(READS, &mut opened.iter().copied()),
            writes: named(
                WRITES,
                &mut opened.iter().copied().filter(|&format| written(format)),
            ),
        }
    }

    /// Read another release's `epr state forms --json` answer. A well-formed name this release
    /// does not know is kept: an installed epr meets newer names whenever a candidate is newer.
    ///
    /// # Errors
    ///
    /// A printable reason when the answer is not the declared JSON object, a list is empty, a
    /// name repeats within its list, a name is not `<store>/<version>`, or the release writes a
    /// form it does not read.
    pub fn parse(answer: &str) -> Result<Self, String> {
        let answer: Answer = serde_json::from_str(answer)
            .map_err(|error| format!("state forms answer is malformed: {error}"))?;
        let forms = Self {
            reads: named_once("reads", answer.reads)?,
            writes: named_once("writes", answer.writes)?,
        };
        if let Some(unread) = forms.writes.difference(&forms.reads).next() {
            return Err(format!(
                "state forms answer contradicts itself: it writes {unread} and does not read it"
            ));
        }
        Ok(forms)
    }

    /// Ask the epr at `path` for its forms, from a private copy in an empty environment.
    ///
    /// # Errors
    ///
    /// A printable reason when the file cannot be read or does not answer.
    pub fn ask(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        Self::parse(&private_probe::answer(&bytes, &FORMS_QUESTION)?)
    }
}

fn named_once(list: &str, names: Vec<String>) -> Result<BTreeSet<String>, String> {
    if names.is_empty() {
        return Err(format!("state forms answer has an empty `{list}` list"));
    }
    let mut seen = BTreeSet::new();
    for name in names {
        if !well_formed(&name) {
            return Err(format!(
                "state forms answer names {name:?} in `{list}`, which is not `<store>/<version>`"
            ));
        }
        if let Some(repeated) = seen.replace(name) {
            return Err(format!("state forms answer repeats {repeated} in `{list}`"));
        }
    }
    Ok(seen)
}

fn well_formed(name: &str) -> bool {
    let part = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    };
    name.split_once('/')
        .is_some_and(|(store, version)| part(store) && part(version))
}

/// The forms `candidate` writes that `installed` does not read, sorted. Empty means `installed`
/// can still read everything `candidate` leaves behind.
pub fn unreadable_by_installed(candidate: &StateForms, installed: &StateForms) -> Vec<String> {
    candidate
        .writes
        .difference(&installed.reads)
        .cloned()
        .collect()
}

/// The usage of `epr state`.
fn usage() -> &'static str {
    "usage: epr state forms --json\n       epr state compare --candidate PATH --installed PATH [--json]\n\n\
     forms    print the stored-file forms this epr reads and writes\n\
     compare  ask two epr binaries, and name each form the candidate writes that the installed\n         \
     one does not read\n\n\
     compare exits 0 when there is none, 1 when there is one, 2 on wrong arguments, and 3 when\n\
     either epr does not answer"
}

/// Run `epr state <args>`.
pub fn run(args: &[String]) -> ExitCode {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["--help" | "-h" | "help"] | [_, "--help" | "-h"] => {
            println!("{}", usage());
            ExitCode::SUCCESS
        }
        ["forms", "--json"] => {
            println!("{}", json(&StateForms::of_this_release()));
            ExitCode::SUCCESS
        }
        ["compare", rest @ ..] => match Comparison::parse(rest) {
            Ok(comparison) => ExitCode::from(comparison.run()),
            Err(reason) => {
                eprintln!("epr state compare: {reason}\n{}", usage());
                ExitCode::from(USAGE)
            }
        },
        _ => {
            eprintln!("{}", usage());
            ExitCode::from(USAGE)
        }
    }
}

fn json(value: &impl Serialize) -> String {
    serde_json::to_string(value).expect("form names always serialize")
}

/// One `epr state compare`: each role is named, because swapping them inverts the answer.
struct Comparison<'a> {
    candidate: &'a Path,
    installed: &'a Path,
    json: bool,
}

/// What `epr state compare --json` prints when both releases answered.
#[derive(Serialize)]
struct Outcome<'a> {
    compatible: bool,
    unreadable: &'a [String],
}

impl<'a> Comparison<'a> {
    fn parse(args: &[&'a str]) -> Result<Self, String> {
        let (mut candidate, mut installed, mut json) = (None, None, false);
        let mut rest = args.iter();
        while let Some(&flag) = rest.next() {
            let slot = match flag {
                "--json" => {
                    json = true;
                    continue;
                }
                "--candidate" => &mut candidate,
                "--installed" => &mut installed,
                other => return Err(format!("unknown argument `{other}`")),
            };
            let path = rest
                .next()
                .filter(|value| !value.starts_with("--"))
                .ok_or_else(|| format!("{flag} needs a path"))?;
            if slot.replace(Path::new(*path)).is_some() {
                return Err(format!("{flag} is given twice"));
            }
        }
        Ok(Self {
            candidate: candidate.ok_or("--candidate is missing")?,
            installed: installed.ok_or("--installed is missing")?,
            json,
        })
    }

    fn run(&self) -> u8 {
        let ask = |role: &str, path: &Path| {
            StateForms::ask(path).map_err(|reason| {
                eprintln!(
                    "epr state compare: the {role} epr ({}) did not answer: {reason}",
                    path.display()
                );
            })
        };
        let (Ok(candidate), Ok(installed)) = (
            ask("candidate", self.candidate),
            ask("installed", self.installed),
        ) else {
            return UNANSWERED;
        };
        let unreadable = unreadable_by_installed(&candidate, &installed);
        if self.json {
            println!(
                "{}",
                json(&Outcome {
                    compatible: unreadable.is_empty(),
                    unreadable: &unreadable,
                })
            );
        } else if unreadable.is_empty() {
            println!("compatible: the installed epr reads every form the candidate writes");
        } else {
            for form in &unreadable {
                println!(
                    "unreadable: the candidate writes {form}; the installed epr does not read it"
                );
            }
        }
        if unreadable.is_empty() {
            COMPATIBLE
        } else {
            UNREADABLE
        }
    }
}
