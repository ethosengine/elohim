//! The word on disk that a landing is about to move a ref.
//!
//! The ref moves first and the landing is recorded after. A process that dies in between leaves a moved
//! ref that no record tells of, so the word is written before, and it goes once the record is there.
//! One that is left says: this landing may have been made here. The same command, run again, finds out and
//! takes the word away. Whoever finds one does not know whether the ref moved until it has looked, and
//! nothing is ever allowed because there is none.
//!
//! Each run has a file of its own, `<git common dir>/landing/moving/*.json`. It names the landing, and the
//! run: a process that is gone moves nothing any more, but the program that it had started may.

use std::fs::{File, ReadDir};
use std::io::{Error, ErrorKind, Write};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::device::supervise::proc_stat;
use crate::process::build_command;

/// Where the words of this repository are, for all of its worktrees.
pub(super) fn place(root: &Path) -> std::io::Result<PathBuf> {
    let output = build_command("git", &["rev-parse", "--git-common-dir"], root, &[]).output()?;
    let common = String::from_utf8_lossy(&output.stdout);
    let common = common.trim_end();
    if !output.status.success() || common.is_empty() {
        return Err(Error::other("git names no directory of its own"));
    }
    Ok(place_in(&root.join(common)))
}

/// Where they are in `common`, the directory that all worktrees share.
pub(super) fn place_in(common: &Path) -> PathBuf {
    common.join("landing/moving")
}

/// A word that another run left.
pub(super) struct Left {
    /// The commit that the ref was to move to, when the word names one.
    pub candidate: Option<String>,
    /// The whole of it, for a person.
    pub said: String,
}

/// Each word in `place` that is about a move of `git_ref`, but for `own`. One that cannot be read as a word
/// may be about any ref, so it is among them.
pub(super) fn left_for(
    place: &Path,
    git_ref: &str,
    own: Option<&Word>,
) -> std::io::Result<Vec<Left>> {
    let entries = match std::fs::read_dir(place) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries?,
    };
    let mut left = Vec::new();
    for entry in entries {
        let path = entry?.path();
        let mine = own.is_some_and(|own| own.path == path);
        if mine || path.extension().is_none_or(|kind| kind != "json") {
            continue;
        }
        let said = match std::fs::read(&path) {
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            said => serde_json::from_slice::<Value>(&said?).unwrap_or_default(),
        };
        let landing = &said["landing"];
        if landing["ref"].as_str().is_none_or(|about| about == git_ref) {
            left.push(Left {
                candidate: landing["candidate"].as_str().map(str::to_string),
                said: format!("{}: {landing} by {}", path.display(), said["by"]),
            });
        }
    }
    Ok(left)
}

/// The word of this run. It goes when this is dropped, unless the ref may have moved.
pub(super) struct Word {
    path: PathBuf,
    landing: Value,
    stays: bool,
}

impl Word {
    /// Write in `place` that `landing` is about to be made. It is on disk when this returns.
    pub(super) fn write(place: &Path, landing: Value) -> std::io::Result<Self> {
        make(place)?;
        // Under another name first: half a word could never be matched with its landing.
        let mut file = tempfile::Builder::new()
            .prefix("moving-")
            .suffix(".part")
            .tempfile_in(place)?;
        let said = json!({ "landing": &landing, "by": this_run() });
        file.write_all(&serde_json::to_vec(&said)?)?;
        file.as_file().sync_all()?;
        let path = file.path().with_extension("json");
        file.persist_noclobber(&path).map_err(|error| error.error)?;
        let word = Self {
            path,
            landing,
            stays: false,
        };
        File::open(place)?.sync_all()?;
        Ok(word)
    }

    /// From here on the ref may move, so the word outlives this process.
    pub(super) fn stay(&mut self) {
        self.stays = true;
    }

    /// Whether no other run of this landing has left a word. One that did may have moved the ref, and how it
    /// did is known to nobody else.
    pub(super) fn alone(&self) -> std::io::Result<bool> {
        let Some(place) = self.path.parent() else {
            return Ok(true);
        };
        let words = about(std::fs::read_dir(place)?, &self.landing)?;
        Ok(words.iter().all(|path| *path == self.path))
    }

    /// The move was refused, so nothing has moved: take this word away.
    pub(super) fn withdraw(self) -> std::io::Result<()> {
        remove(&self.path)
    }

    /// The landing is in `log`: take its words away, this one and those of runs that died.
    pub(super) fn close(self, log: &Path) -> std::io::Result<()> {
        match self.path.parent() {
            Some(place) => close(log, place, &self.landing),
            None => Ok(()),
        }
    }
}

impl Drop for Word {
    fn drop(&mut self) {
        if !self.stays {
            // One that cannot be removed, or that is there again after a power cut, only stops a later
            // landing.
            let _ = remove(&self.path);
        }
    }
}

/// Take away every word in `place` about `landing`, which is in `log`.
///
/// A record that can be read may still be on its way to the disk, when the run that wrote it died. It is
/// there before the first word goes.
pub(super) fn close(log: &Path, place: &Path, landing: &Value) -> std::io::Result<()> {
    File::open(log)?.sync_all()?;
    match std::fs::read_dir(place) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        entries => {
            let taken = take_away(entries?, landing);
            // Those that did go are gone for good, also when another could not be taken.
            File::open(place)?.sync_all().and(taken)
        }
    }
}

fn take_away(entries: ReadDir, landing: &Value) -> std::io::Result<()> {
    about(entries, landing)?
        .iter()
        .try_for_each(|path| unlink(path))
}

/// Those of `entries` that are words about `landing`.
fn about(entries: ReadDir, landing: &Value) -> std::io::Result<Vec<PathBuf>> {
    let mut words = Vec::new();
    for entry in entries {
        let path = entry?.path();
        if path.extension().is_none_or(|kind| kind != "json") {
            continue;
        }
        let said = match std::fs::read(&path) {
            // Another run of the same landing took it away.
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            said => said?,
        };
        if serde_json::from_slice::<Value>(&said).is_ok_and(|said| said["landing"] == *landing) {
            words.push(path);
        }
    }
    Ok(words)
}

/// Make `place` and have the names of it and of its parent on disk. That is asked every time: whoever made
/// them may have died before they were.
fn make(place: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(place)?;
    for dir in place.ancestors().skip(1).take(2) {
        File::open(dir)?.sync_all()?;
    }
    Ok(())
}

fn remove(path: &Path) -> std::io::Result<()> {
    unlink(path)?;
    path.parent()
        .map_or(Ok(()), |place| File::open(place)?.sync_all())
}

/// One that another run of the same landing took away is gone too.
fn unlink(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// This process, so that nobody takes a later one with its number for it. What cannot be read is `null`.
fn this_run() -> Value {
    let pid = std::process::id();
    let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok();
    json!({
        "pid": pid,
        "startTicks": proc_stat(pid).map(|(_, ticks)| ticks),
        "boot": boot.as_deref().map(str::trim),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn left(place: &Path) -> Vec<Value> {
        let read = |entry: std::io::Result<std::fs::DirEntry>| {
            let said = std::fs::read(entry.unwrap().path()).unwrap();
            let mut said: Value = serde_json::from_slice(&said).unwrap();
            assert_eq!(said["by"], this_run());
            said["landing"].take()
        };
        std::fs::read_dir(place).unwrap().map(read).collect()
    }

    #[test]
    fn a_word_that_was_left_is_found_by_its_ref() {
        let dir = tempfile::tempdir().unwrap();
        let place = dir.path().join("landing/moving");
        let of = |git_ref: &str| left_for(&place, git_ref, None).unwrap().len();
        assert_eq!(of("one"), 0);
        let word = Word::write(&place, json!({"ref": "one", "candidate": "b"})).unwrap();
        assert_eq!((of("one"), of("two")), (1, 0));
        assert!(left_for(&place, "one", Some(&word)).unwrap().is_empty());
        let other = Word::write(&place, json!({"ref": "one", "candidate": "c"})).unwrap();
        let left = left_for(&place, "one", Some(&word)).unwrap();
        assert!(left.len() == 1 && left[0].candidate.as_deref() == Some("c"));
        assert!(left[0].said.contains("\"c\"") && left[0].said.contains("\"pid\""));
        drop((word, other));
        std::fs::write(place.join("odd.json"), "").unwrap();
        std::fs::write(place.join("half.part"), "").unwrap();
        assert_eq!((of("one"), of("two")), (1, 1), "it may be about either");
    }

    #[test]
    fn a_word_goes_with_its_run_until_the_ref_may_move() {
        let dir = tempfile::tempdir().unwrap();
        let place = dir.path().join("landing/moving");
        let one = json!({"candidate": "b"});
        drop(Word::write(&place, one.clone()).unwrap());
        assert!(left(&place).is_empty());

        let mut word = Word::write(&place, one.clone()).unwrap();
        word.stay();
        drop(word);
        assert_eq!(left(&place), std::slice::from_ref(&one));

        let mut word = Word::write(&place, one.clone()).unwrap();
        word.stay();
        word.withdraw().unwrap();
        assert_eq!(left(&place), [one], "only its own word is withdrawn");
    }

    #[test]
    fn a_recorded_landing_takes_the_words_of_its_dead_runs_and_no_others() {
        let dir = tempfile::tempdir().unwrap();
        let place = dir.path().join("landing/moving");
        let [one, other] = ["b", "c"].map(|candidate| json!({ "candidate": candidate }));
        for landing in [&one, &one, &other] {
            Word::write(&place, landing.clone()).unwrap().stay();
        }
        // A word that `stay` was called on and that was then dropped is one of a run that died.
        assert_eq!(left(&place).len(), 3);
        let mut word = Word::write(&place, one.clone()).unwrap();
        assert!(!word.alone().unwrap(), "two runs of it have died");
        word.stay();
        let log = dir.path().join("flows.jsonl");
        // This one can be opened and read, and not be synced.
        let unsynced = Path::new("/proc/version");
        close(unsynced, &place, &one).unwrap_err();
        assert_eq!(left(&place).len(), 4, "no record is on disk yet");

        std::fs::write(&log, "").unwrap();
        close(&log, &place, &one).unwrap();
        assert_eq!(left(&place), [other]);
        word.withdraw().unwrap();
        let word = Word::write(&place, one).unwrap();
        assert!(
            word.alone().unwrap(),
            "that of another landing is no matter"
        );
    }

    #[test]
    fn where_no_word_was_ever_written_there_is_none_to_take_away() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("flows.jsonl");
        std::fs::write(&log, "").unwrap();
        close(&log, &dir.path().join("absent"), &json!({})).unwrap();
    }
}
