//! What a landing asks here while the forge is away.
//!
//! Then nobody can ask the forge whether its ref is still at the commit that the landing builds on. Two
//! things stand in for it: the tip that the forge had when it was last read, and that every landing this
//! device knows of lies in that commit. Neither is proof. A landing on a sibling that has not crossed yet is
//! not known here, and the forge finds it when both come to it.
//!
//! The last tip of each ref is one document, `<git common dir>/landing/forge-tips/<ref>.json`. Only
//! [`read_forge`] writes it, with the lock beside it held from before the forge is asked until the answer is
//! on disk, so that an older answer never comes after a newer one. A move holds the same lock until the ref
//! has moved. The state is `known`, `reading` or `conflict`, and only `known` lets a landing go on. What the
//! forge said is written down before anything is asked about it. A reader that dies between hearing it and
//! that leaves `reading`, and what it heard is lost.
//!
//! A landing without the forge asks it here too, and nowhere else, so that what one try hears is known to the
//! next. It goes on only when not one word came back. Why does not matter: with a cable, a password or an ssh
//! that is broken this device knows equally little of the forge, and what stands in for it is the same. The
//! cause is told, for a person to see. The address is asked for before and after; one that a person changes
//! and changes back while the forge is read is not noticed.
//!
//! When a run is killed its locks end with it, and a move that it started may go on. The word of that move
//! stays, and no landing without the forge goes past it until the forge has what it was to land.

use rustix::process::{WaitId, WaitIdOptions};
use std::collections::BTreeSet;
use std::fs::File;
use std::io::{Error, ErrorKind, Read, Seek, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::time::{Duration, Instant};

use elohim_device_runtime::flock::Flock;
use serde::{Deserialize, Serialize};

use crate::process::build_command;

/// How long the forge has for its answer.
const FORGE_LIMIT: Duration = Duration::from_secs(15);
/// How long one read of the forge takes at most, with the questions about its answer.
const READ_LIMIT: Duration = Duration::from_secs(23);
/// Longer than [`READ_LIMIT`].
const TIP_PATIENCE: Duration = Duration::from_secs(25);
/// How long all questions together may take when nobody waits for them.
const CALM_LIMIT: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(20);
/// How many tips that are not here yet are kept.
const MOST_UNCONFIRMED: usize = 1000;
/// What Git is asked with: the commits as they are, and none fetched to answer.
const AS_THEY_ARE: [(&str, &str); 5] = [
    ("GIT_NO_REPLACE_OBJECTS", "1"),
    ("GIT_GRAFT_FILE", "/dev/null"),
    ("GIT_NO_LAZY_FETCH", "1"),
    ("GIT_ALLOW_PROTOCOL", ""),
    ("GIT_TERMINAL_PROMPT", "0"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum State {
    /// The forge was at the tip when it was last read, and that tip contains each one read before.
    Known,
    /// It was asked, and what it said is not confirmed: the reader died, or the commit is not here yet.
    Reading,
    /// It was at a tip that does not contain an earlier one, or it is another forge. A person decides.
    Conflict,
}

/// What is known of the forge's ref.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct LastTip {
    /// The forge's address, as Git resolves it.
    pub address: String,
    pub state: State,
    /// The last confirmed tip.
    pub tip: Option<String>,
    /// Tips that were read since and are not confirmed. The next confirmed one contains them all.
    pub unconfirmed: BTreeSet<String>,
    /// Why it is in conflict.
    pub why: Option<String>,
    pub read_at: String,
}

/// Where the file for `git_ref` with this ending is. The name of a landable ref has no sign that another
/// one could be mistaken for once its slashes are gone.
fn file_of(common: &Path, dir: &str, git_ref: &str, ending: &str) -> PathBuf {
    let name = git_ref.replace('/', ".");
    common.join("landing").join(dir).join(name + ending)
}

/// Open the lock file at `path`, which is made once and never replaced.
fn lock_file(path: &Path) -> std::io::Result<File> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
}

fn in_conflict(path: &Path, why: &str) -> String {
    format!(
        "the forge is not where it was: {why}. A person looks at both and then removes {}",
        path.display()
    )
}

/// What came of asking the forge for a ref.
enum Said {
    /// It is at this commit, or there is no such ref.
    Tip(Option<String>),
    /// Not one word, and why.
    Nothing(String),
    /// Nobody could ask, because Git did not run.
    Unasked(String),
    /// Something that is no whole answer, and why. Each commit in it counts as a tip that was seen.
    Cut(BTreeSet<String>, String),
}

/// What a read of the forge came to.
#[derive(Debug, PartialEq, Eq)]
enum Heard {
    Tip(Option<String>, State),
    Silent(String),
}

/// Ask the forge of the repository at `root` for its tip of `git_ref`, and write down what that says. A read
/// in which it says nothing leaves the document as it was.
pub(super) fn read_forge(
    root: &Path,
    git_ref: &str,
    now: &str,
) -> Result<(Option<String>, State), String> {
    match read_with(root, git_ref, now, |repo| repo.ask_forge(git_ref))? {
        Heard::Tip(tip, state) => Ok((tip, state)),
        Heard::Silent(why) => Err(why),
    }
}

/// The commit that `git_ref` is at here, and whether `tip`, which the forge just said it is at, contains it.
/// What cannot be told is `None`, as it is for a tip that was not fetched here or a commit that is lost here.
pub(super) fn beside(
    root: &Path,
    git_ref: &str,
    tip: Option<&str>,
) -> (Option<String>, Option<bool>) {
    let Ok(repo) = Repo::calm(root) else {
        return (None, None);
    };
    let Some(here) = repo.tip_of(git_ref) else {
        return (None, None);
    };
    let has_it = tip
        .filter(|_| repo.is_here(&here) == Ok(true))
        .and_then(|tip| repo.outside(tip, &BTreeSet::from([here.clone()])).ok())
        .map(|why| why.is_none());
    (Some(here), has_it)
}

/// [`read_forge`] for a landing that goes on without the forge: why it gave not one word now, and an error when
/// it did.
pub(super) fn gives_no_answer(root: &Path, git_ref: &str, now: &str) -> Result<String, String> {
    match read_with(root, git_ref, now, |repo| repo.ask_forge(git_ref))? {
        Heard::Silent(why) => Ok(why),
        Heard::Tip(tip, _) => Err(format!(
            "the forge answers: {}. Use the ordinary command, without --forge-away",
            tip.map_or_else(
                || format!("it has no {git_ref}"),
                |tip| format!("its {git_ref} is at {tip}")
            )
        )),
    }
}

/// [`read_forge`] with `ask` for the question.
fn read_with(
    root: &Path,
    git_ref: &str,
    now: &str,
    ask: impl FnOnce(&Repo<'_>) -> Said,
) -> Result<Heard, String> {
    let mut repo = Repo::calm(root)?;
    let _lock = repo.tip_lock(git_ref)?;
    repo.until = Instant::now() + READ_LIMIT;
    let path = file_of(&repo.common, "forge-tips", git_ref, ".json");
    let (last, bytes) = read_last(&path)?;
    let address = repo.address()?;
    let mut next = last.clone().unwrap_or_else(|| LastTip {
        address: address.clone(),
        state: State::Reading,
        tip: None,
        unconfirmed: BTreeSet::new(),
        why: None,
        read_at: now.into(),
    });
    if last.as_ref().is_none_or(|last| last.state == State::Known) {
        next.state = State::Reading;
        write(&path, &next)?;
    }
    let (tip, seen, cut) = match ask(&repo) {
        Said::Tip(None) if last.is_none() => {
            restore(&path, None)?;
            return Ok(Heard::Tip(None, State::Reading));
        }
        Said::Nothing(why) => {
            restore(&path, bytes.as_deref())?;
            let now_at = repo.address()?;
            // The silence of another forge says nothing about this one.
            return if now_at == address && next.address == address {
                Ok(Heard::Silent(why))
            } else {
                Err(format!(
                    "{address} was asked, the forge was last read at {}, and it is now at {now_at}",
                    next.address
                ))
            };
        }
        Said::Unasked(why) => {
            restore(&path, bytes.as_deref())?;
            return Err(why);
        }
        Said::Tip(tip) => (tip.clone(), tip.into_iter().collect(), None),
        Said::Cut(seen, why) => (None, seen, Some(why)),
    };
    let new = seen.into_iter().filter(|id| Some(id) != next.tip.as_ref());
    let new: BTreeSet<String> = new.collect();
    next.unconfirmed.extend(new);
    if next.state != State::Conflict {
        next.why = if next.address != address {
            Some(format!("it is now at {address}"))
        } else if tip.is_none() && cut.is_none() {
            Some(format!("it has no {git_ref} any more"))
        } else if next.unconfirmed.len() > MOST_UNCONFIRMED {
            Some("too many of its tips were never fetched here".into())
        } else {
            None
        };
        if next.why.is_some() {
            next.state = State::Conflict;
        }
    }
    next.read_at = now.into();
    write(&path, &next)?;
    if let Some(why) = cut {
        return Err(why);
    }
    let Some(tip) = tip else {
        return Ok(Heard::Tip(None, next.state));
    };
    if next.state == State::Conflict {
        return Ok(Heard::Tip(Some(tip), next.state));
    }
    if repo.address()? != address {
        return Err("the address of the forge was changed while it was read".into());
    }
    if !repo.is_here(&tip)? {
        return Ok(Heard::Tip(Some(tip), next.state));
    }
    let earlier = next.unconfirmed.iter().chain(&next.tip).cloned().collect();
    next.why = repo.outside(&tip, &earlier)?;
    if next.why.is_none() {
        next.state = State::Known;
        next.unconfirmed.clear();
        next.tip = Some(tip.clone());
    } else {
        next.state = State::Conflict;
    }
    write(&path, &next)?;
    Ok(Heard::Tip(Some(tip), next.state))
}

/// The document at `path`, and its bytes.
fn read_last(path: &Path) -> Result<(Option<LastTip>, Option<Vec<u8>>), String> {
    let bytes = match std::fs::read(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok((None, None)),
        read => read.map_err(|error| format!("{} cannot be read: {error}", path.display()))?,
    };
    let odd = |why: String| {
        format!(
            "{} is no record of the forge's tip: {why}. A person looks at it and then removes it",
            path.display()
        )
    };
    let last: LastTip = serde_json::from_slice(&bytes).map_err(|error| odd(error.to_string()))?;
    let sure = last.tip.is_some() && last.unconfirmed.is_empty() && last.why.is_none();
    if last.state == State::Known && !sure {
        return Err(odd("it is said to be known and is not".into()));
    }
    Ok((Some(last), Some(bytes)))
}

fn write(path: &Path, last: &LastTip) -> Result<(), String> {
    serde_json::to_vec(last)
        .map_err(Error::from)
        .and_then(|bytes| replace(path, &bytes))
        .map_err(|error| format!("{} cannot be written: {error}", path.display()))
}

/// Put back what was at `path` before, or nothing.
fn restore(path: &Path, bytes: Option<&[u8]>) -> Result<(), String> {
    match bytes {
        Some(bytes) => replace(path, bytes),
        None => std::fs::remove_file(path).and_then(|()| sync_dir(path)),
    }
    .map_err(|error| format!("{} cannot be put back: {error}", path.display()))
}

fn replace(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().ok_or(ErrorKind::InvalidInput)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|error| error.error)?;
    sync_dir(path)
}

fn sync_dir(path: &Path) -> std::io::Result<()> {
    path.parent()
        .map_or(Ok(()), |dir| File::open(dir)?.sync_all())
}

/// What the forge said of `git_ref`, by how `git ls-remote` ended and what it printed. Without a status it was
/// ended here because the time was up.
fn heard(git_ref: &str, status: Option<ExitStatus>, text: &str, errors: &str) -> Said {
    let mut seen = BTreeSet::new();
    let mut odd = false;
    for line in text.split_inclusive('\n') {
        let whole = line.strip_suffix('\n');
        let Some((id, name)) = whole.unwrap_or(line).split_once('\t') else {
            odd = true;
            continue;
        };
        // Git gives every ref whose name ends in this one. A name that breaks off may have been this one.
        let is_it = name == git_ref || (whole.is_none() && git_ref.starts_with(name));
        let ends_in_it = name
            .strip_suffix(git_ref)
            .is_some_and(|before| before.ends_with('/'));
        odd |= whole.is_none() || !is_id(id) || !(is_it || ends_in_it);
        if is_it && is_id(id) {
            seen.insert(id.to_string());
        }
    }
    if status.is_some_and(|status| status.success()) && !odd && seen.len() < 2 {
        return Said::Tip(seen.pop_first());
    }
    let ended = status.map_or("it took too long".into(), |status| status.to_string());
    // A warning may come before the reason.
    let why = errors.lines().filter(|line| !line.trim().is_empty());
    let why = why.take(4).collect::<Vec<_>>().join("; ");
    let why = if why.is_empty() {
        "it gave no reason"
    } else {
        &why
    };
    let why = format!("the forge could not be read: {ended}: {why}");
    if text.is_empty() {
        Said::Nothing(why)
    } else {
        Said::Cut(seen, why)
    }
}

fn is_id(text: &str) -> bool {
    matches!(text.len(), 40 | 64)
        && text
            .bytes()
            .all(|sign| matches!(sign, b'0'..=b'9' | b'a'..=b'f'))
}

/// A repository that is asked until a moment which all questions share.
pub(super) struct Repo<'a> {
    root: &'a Path,
    /// The directory that all worktrees share.
    pub common: PathBuf,
    until: Instant,
    /// How long it waits for a reader of the forge.
    patience: Duration,
}

impl<'a> Repo<'a> {
    /// The one at `root`, for questions that keep nobody waiting.
    pub(super) fn calm(root: &'a Path) -> Result<Self, String> {
        Self::open(root, Instant::now() + CALM_LIMIT, TIP_PATIENCE)
    }

    /// The one at `root`, for questions that have to be answered `until` then.
    pub(super) fn brief(root: &'a Path, until: Instant) -> Result<Self, String> {
        Self::open(root, until, POLL)
    }

    fn open(root: &'a Path, until: Instant, patience: Duration) -> Result<Self, String> {
        let mut repo = Self {
            root,
            common: PathBuf::new(),
            until,
            patience,
        };
        let common = repo.git(&["rev-parse", "--git-common-dir"], "")?;
        repo.common = root.join(common.trim_end());
        Ok(repo)
    }

    /// The one place there is for a landing on `git_ref` while the forge is away; `None` when another run
    /// has it. It says nothing about the programs that a run has started: the word of the move does that, by
    /// staying.
    pub(super) fn one_at_a_time(&self, git_ref: &str) -> std::io::Result<Option<Flock>> {
        let file = lock_file(&file_of(&self.common, "away", git_ref, ".lock"))?;
        Ok(Flock::try_exclusive(file)?.ok())
    }

    fn tip_lock(&self, git_ref: &str) -> Result<Flock, String> {
        let path = file_of(&self.common, "forge-tips", git_ref, ".lock");
        let said = |error: Error| format!("{} cannot be locked: {error}", path.display());
        let file = lock_file(&path).map_err(said)?;
        Flock::exclusive_within(file, self.patience, POLL)
            .map_err(said)?
            .map_err(|_| "another run is reading the forge's tip; ask again".to_string())
    }

    /// Whether the forge was at `predecessor` when it was last read, and why a landing may not rely on it.
    /// It is so for as long as the lock is kept: nobody reads the forge meanwhile.
    pub(super) fn last_known(&self, git_ref: &str, predecessor: &str) -> Result<Flock, String> {
        let lock = self.tip_lock(git_ref)?;
        let path = file_of(&self.common, "forge-tips", git_ref, ".json");
        let (last, _) = read_last(&path)?;
        let last = last.ok_or("this device has not read the forge's tip of this ref before")?;
        let address = self.address()?;
        if last.address != address {
            return Err(format!(
                "the forge was last read at {}, and it is now at {address}",
                last.address
            ));
        }
        match (last.state, last.tip.as_deref()) {
            (State::Known, Some(tip)) if tip == predecessor => Ok(lock),
            (State::Known, Some(tip)) => Err(format!(
                "the forge was at {tip} at {}, and this landing builds on {predecessor}. While the forge \
                 is away one landing can be made; the next one waits until the forge has it",
                last.read_at
            )),
            (State::Conflict, _) => Err(in_conflict(&path, last.why.as_deref().unwrap_or("nobody noted why"))),
            _ => Err(format!(
                "the last read of the forge, at {}, is not confirmed: read it again when it is back",
                last.read_at
            )),
        }
    }

    /// The commit that `git_ref` is at here, or `None` when that cannot be read.
    pub(super) fn tip_of(&self, git_ref: &str) -> Option<String> {
        let tip = self.git(&["rev-parse", "--verify", "-q", git_ref], "");
        tip.ok().map(|tip| tip.trim_end().to_string())
    }

    /// Where `origin` is. Without such a remote Git would take the name for a directory.
    fn address(&self) -> Result<String, String> {
        self.git(&["config", "--get", "remote.origin.url"], "")
            .map_err(|_| "this repository has no remote named origin")?;
        let address = self.git(&["ls-remote", "--get-url", "origin"], "")?;
        // A blank at its end is part of it, and what cannot be read cannot be compared.
        let address = address.strip_suffix('\n').unwrap_or(&address);
        if address.contains(char::REPLACEMENT_CHARACTER) {
            return Err(format!("the address of origin is no plain text: {address}"));
        }
        Ok(address.to_string())
    }

    fn ask_forge(&self, git_ref: &str) -> Said {
        // The questions about its answer need some of the time.
        let until = (Instant::now() + FORGE_LIMIT).min(self.until - Duration::from_secs(4));
        let mut command = self.bare("git", &["ls-remote", "origin", git_ref]);
        command.env("GIT_TERMINAL_PROMPT", "0");
        let ended = match run(command, "", until) {
            Ok(ended) => ended,
            Err(why) => return Said::Unasked(format!("the forge was not asked: {why}")),
        };
        match ended.text {
            Ok(text) => heard(git_ref, ended.status, &text, &ended.errors),
            Err(why) => Said::Cut(BTreeSet::new(), format!("its answer is lost: {why}")),
        }
    }

    fn is_here(&self, commit: &str) -> Result<bool, String> {
        Ok(self.kinds(&BTreeSet::from([commit.to_string()]))? == ["commit"])
    }

    /// How long the name of a commit is, in a repository that holds its whole history. In another one a
    /// commit can seem to be outside, or inside, because of what is missing.
    fn id_length(&self) -> Result<usize, String> {
        let shallow = self.git(&["rev-parse", "--is-shallow-repository"], "")?;
        let partial = r"^(remote\..*\.(promisor|partialclonefilter)|extensions\.partialclone)$";
        let partial = self.bare("git", &["config", "--get-regexp", partial]);
        // Git ends with 1 when there is no such setting.
        let partial = run(partial, "", self.until)?.status;
        if shallow.trim() != "false" || partial.and_then(|status| status.code()) != Some(1) {
            return Err("this repository may not hold its whole history".into());
        }
        match self.git(&["rev-parse", "--show-object-format"], "")?.trim() {
            "sha1" => Ok(40),
            "sha256" => Ok(64),
            other => Err(format!("this repository names commits by {other}")),
        }
    }

    /// The first of `commits` that `inside` does not contain, with why; `None` when it contains them all.
    /// An error says that this could not be told, which is so for none of them too.
    pub(super) fn outside(
        &self,
        inside: &str,
        commits: &BTreeSet<String>,
    ) -> Result<Option<String>, String> {
        let length = self.id_length()?;
        if let Some(odd) = commits
            .iter()
            .map(String::as_str)
            .chain([inside])
            .find(|id| id.len() != length || !is_id(id))
        {
            return Err(format!("{odd:?} is no full name of a commit"));
        }
        if !self.is_here(inside)? {
            return Err(format!("{inside} is no commit that is here"));
        }
        if commits.is_empty() {
            return Ok(None);
        }
        for (commit, kind) in commits.iter().zip(self.kinds(commits)?) {
            if kind != "commit" {
                return Ok(Some(format!("{commit} is no commit that is here")));
            }
        }
        let asked: String = commits.iter().map(|commit| format!("{commit}\n")).collect();
        let args = ["rev-list", "--max-count=1", "--stdin"];
        let left = self.git(&args, &format!("{asked}^{inside}\n"))?;
        Ok((!left.is_empty()).then(|| format!("{} is not in {inside}", left.trim())))
    }

    /// What each of `ids` is here, in their order.
    fn kinds(&self, ids: &BTreeSet<String>) -> Result<Vec<String>, String> {
        let asked: String = ids.iter().map(|id| format!("{id}\n")).collect();
        let said = self.git(&["cat-file", "--batch-check=%(objecttype)"], &asked)?;
        let kinds: Vec<String> = said.lines().map(str::to_string).collect();
        if kinds.len() == ids.len() {
            Ok(kinds)
        } else {
            Err("Git answered for another number of commits than it was asked about".into())
        }
    }

    /// `program` with no variable that tells Git something, so that each question means the same forge.
    fn bare(&self, program: &str, args: &[&str]) -> Command {
        let mut command = build_command(program, args, self.root, &[]);
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("GIT_") {
                command.env_remove(name);
            }
        }
        command
    }

    /// What Git answers to `args` with `input`, about the commits as they are.
    fn git(&self, args: &[&str], input: &str) -> Result<String, String> {
        // The commit graph can still name a commit that is gone.
        let all: Vec<&str> = ["-c", "core.commitGraph=false"]
            .iter()
            .chain(args)
            .copied()
            .collect();
        let mut command = self.bare("git", &all);
        command.envs(AS_THEY_ARE);
        let failed = |why: String| format!("git {}: {why}", args[0]);
        let ended = run(command, input, self.until).map_err(failed)?;
        match ended.status {
            Some(status) if Instant::now() < self.until => {
                if status.success() {
                    ended.text.map_err(failed)
                } else {
                    Err(format!("git {} ended with {status}", args[0]))
                }
            }
            _ => Err(failed("it took too long".into())),
        }
    }
}

/// How `command` ended with `input` by `until`, and what it printed. An error says that it did not run. Unless
/// it went well, nothing that it started goes on.
fn run(mut command: Command, input: &str, until: Instant) -> Result<Ended, String> {
    let failed = |error: Error| format!("it did not run: {error}");
    if Instant::now() >= until {
        return Err("no time was left for it".into());
    }
    // Files and no pipes: Git answers while it still reads, and either side could then wait for the other.
    let mut asked = tempfile::tempfile().map_err(failed)?;
    asked.write_all(input.as_bytes()).map_err(failed)?;
    asked.rewind().map_err(failed)?;
    let said = tempfile::tempfile().map_err(failed)?;
    let errors = tempfile::tempfile().map_err(failed)?;
    let mut child = command
        .stdin(asked)
        .stdout(said.try_clone().map_err(failed)?)
        .stderr(errors.try_clone().map_err(failed)?)
        // With what it starts, so that all of it can be ended.
        .process_group(0)
        .spawn()
        .map_err(failed)?;
    let group = rustix::process::Pid::from_child(&child);
    // Seen without being taken away: until `wait` its number is no one else's, nor that of its group.
    let look = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
    let ended = loop {
        let ended = rustix::process::waitid(WaitId::Pid(group), look);
        match ended {
            // Too late is too late, also for one that went well in the end.
            _ if Instant::now() >= until => break None,
            Ok(Some(ended)) => break Some(ended),
            Ok(None) => std::thread::sleep(Duration::from_millis(2)),
            Err(_) => break None,
        }
    };
    if ended.as_ref().and_then(|ended| ended.exit_status()) != Some(0) {
        // It only reads, so nothing is left half done.
        let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
    }
    let status = child.wait().map_err(failed)?;
    let status = ended.map(|_| status);
    let read = |mut file: File| -> std::io::Result<String> {
        let mut bytes = Vec::new();
        file.rewind()?;
        file.read_to_end(&mut bytes)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    };
    Ok(Ended {
        status,
        text: read(said).map_err(|error| error.to_string()),
        errors: read(errors).unwrap_or_default(),
    })
}

/// How a program ended.
struct Ended {
    /// `None` when it was ended because the time was up.
    status: Option<ExitStatus>,
    /// What it printed, also when it was ended.
    text: Result<String, String>,
    errors: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEV: &str = "refs/heads/dev";

    /// Git in `dir`, whatever the caller of the tests tells Git to use.
    fn git_in(dir: &Path) -> Command {
        let mut command = build_command("git", &[], dir, &[]);
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("GIT_") {
                command.env_remove(name);
            }
        }
        command
    }

    /// A repository with a forge beside it.
    struct World {
        dir: tempfile::TempDir,
    }

    impl World {
        fn new() -> Self {
            let world = Self {
                dir: tempfile::tempdir().unwrap(),
            };
            world.run(&["init", "-q", "--bare", "../forge.git"]);
            world.run(&["init", "-q"]);
            world.run(&["remote", "add", "origin", &world.forge()]);
            world
        }

        fn root(&self) -> PathBuf {
            let root = self.dir.path().join("here");
            std::fs::create_dir_all(&root).unwrap();
            root
        }

        fn common(&self) -> PathBuf {
            self.root().join(".git")
        }

        fn forge(&self) -> String {
            self.dir.path().join("forge.git").display().to_string()
        }

        fn run(&self, args: &[&str]) -> String {
            let who = ["-c", "user.name=a", "-c", "user.email=a@example.org"];
            let output = git_in(&self.root()).args(who).args(args).output().unwrap();
            assert!(output.status.success(), "{args:?}: {output:?}");
            String::from_utf8(output.stdout).unwrap().trim().into()
        }

        fn commit(&self, parents: &[&str], text: &str) -> String {
            let tree = self.run(&["write-tree"]);
            let mut args = vec!["commit-tree", &tree, "-m", text];
            args.extend(parents.iter().flat_map(|parent| ["-p", parent]));
            self.run(&args)
        }

        fn push(&self, commit: &str) {
            self.run(&[
                "push",
                "-q",
                "-f",
                &self.forge(),
                &format!("{commit}:{DEV}"),
            ]);
        }

        fn read(&self) -> Result<(Option<String>, State), String> {
            read_forge(&self.root(), DEV, "now")
        }

        /// What the forge does when it is read, with `$real` for what it does by itself.
        fn forge_does(&self, script: &str) {
            let program = self.dir.path().join("upload");
            let script = format!("#!/bin/sh\nreal() {{ git-upload-pack \"$@\"; }}\n{script}\n");
            std::fs::write(&program, script).unwrap();
            let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
            std::fs::set_permissions(&program, mode).unwrap();
            let program = program.display().to_string();
            self.run(&["config", "remote.origin.uploadpack", &program]);
        }

        fn silent(&self) -> Result<String, String> {
            gives_no_answer(&self.root(), DEV, "now")
        }

        fn relies_on(&self, predecessor: &str) -> Result<(), String> {
            let root = self.root();
            let repo = Repo::calm(&root)?;
            repo.last_known(DEV, predecessor).map(drop)
        }

        fn file(&self) -> PathBuf {
            file_of(&self.common(), "forge-tips", DEV, ".json")
        }

        fn last(&self) -> LastTip {
            read_last(&self.file()).unwrap().0.unwrap()
        }
    }

    fn set(commits: &[&str]) -> BTreeSet<String> {
        commits.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn only_a_confirmed_tip_at_the_predecessor_is_relied_on() {
        let world = World::new();
        let one = world.commit(&[], "one");
        let two = world.commit(&[&one], "two");
        assert!(world.relies_on(&one).unwrap_err().contains("not read"));
        // A forge without the ref says nothing that could be relied on.
        assert_eq!(world.read(), Ok((None, State::Reading)));
        assert!(!world.file().exists());
        world.push(&one);
        assert_eq!(world.read(), Ok((Some(one.clone()), State::Known)));
        world.relies_on(&one).unwrap();
        assert!(world
            .relies_on(&two)
            .unwrap_err()
            .contains("the next one waits"));
        world.push(&two);
        assert_eq!(world.read(), Ok((Some(two.clone()), State::Known)));
        world.relies_on(&two).unwrap();
        world.run(&["remote", "set-url", "origin", "/elsewhere"]);
        assert!(world.relies_on(&two).unwrap_err().contains("/elsewhere"));
    }

    #[test]
    fn a_commit_that_is_only_here_is_said_to_be() {
        let world = World::new();
        let one = world.commit(&[], "one");
        let two = world.commit(&[&one], "two");
        let aside = world.commit(&[&one], "aside");
        let ask = |tip: &str| beside(&world.root(), DEV, Some(tip));
        assert_eq!(ask(&one), (None, None), "there is no such ref here");
        for (here, tip, has) in [
            (&one, &one, Some(true)),
            (&one, &two, Some(true)),
            (&two, &one, Some(false)),
            (&aside, &two, Some(false)),
            (&one, &"0".repeat(40), None),
        ] {
            world.run(&["update-ref", DEV, here]);
            assert_eq!(ask(tip), (Some(here.clone()), has), "{here} {tip}");
        }
        let no_ref_there = beside(&world.root(), DEV, None);
        assert_eq!(no_ref_there, (Some(one.clone()), None));
        let lost = "1".repeat(40);
        std::fs::write(world.common().join(DEV), format!("{lost}\n")).unwrap();
        assert_eq!(ask(&one), (Some(lost), None));
    }

    #[test]
    fn a_read_that_fails_leaves_everything_as_it_was() {
        let world = World::new();
        let one = world.commit(&[], "one");
        let gone = self::World::forge(&world) + ".gone";
        std::fs::rename(world.forge(), &gone).unwrap();
        world.read().unwrap_err();
        assert!(!world.file().exists(), "nothing was known before");
        std::fs::rename(&gone, world.forge()).unwrap();
        world.push(&one);
        world.read().unwrap();
        std::fs::rename(world.forge(), &gone).unwrap();
        for state in [State::Known, State::Reading, State::Conflict] {
            let mut last = world.last();
            last.state = state;
            write(&world.file(), &last).unwrap();
            let before = std::fs::read(world.file()).unwrap();
            world.read().unwrap_err();
            world.silent().unwrap();
            assert_eq!(std::fs::read(world.file()).unwrap(), before, "{state:?}");
            assert_eq!(world.relies_on(&one).is_ok(), state == State::Known);
        }
    }

    #[test]
    fn a_tip_beside_the_old_one_stays_a_conflict_until_a_person_removes_it() {
        let world = World::new();
        let one = world.commit(&[], "one");
        let two = world.commit(&[&one], "two");
        let aside = world.commit(&[&one], "aside");
        world.push(&two);
        world.read().unwrap();
        world.push(&aside);
        assert_eq!(world.read(), Ok((Some(aside), State::Conflict)));
        // Back again is no way out, and neither is a forge without the ref.
        world.push(&two);
        assert_eq!(world.read(), Ok((Some(two.clone()), State::Conflict)));
        let why = world.relies_on(&two).unwrap_err();
        assert!(
            why.contains("A person") && why.contains(&format!("{two} is not in")),
            "{why}"
        );
        std::fs::remove_file(world.file()).unwrap();
        world.read().unwrap();
        world.relies_on(&two).unwrap();
        world.run(&["push", "-q", &world.forge(), &format!(":{DEV}")]);
        assert_eq!(world.read(), Ok((None, State::Conflict)));
        // And when it has the ref again, at the same tip.
        world.push(&two);
        assert_eq!(world.read(), Ok((Some(two), State::Conflict)));
    }

    /// The forge is often ahead of what was fetched. That is no conflict, and what was read is not forgotten.
    #[test]
    fn a_tip_that_is_not_here_yet_is_confirmed_by_a_later_one_that_contains_it() {
        let world = World::new();
        let one = world.commit(&[], "one");
        world.push(&one);
        world.read().unwrap();
        let other = tempfile::tempdir().unwrap();
        let there = |args: &[&str]| {
            let output = git_in(other.path())
                .args(["-c", "user.name=a", "-c", "user.email=a@example.org"])
                .args(args)
                .output()
                .unwrap();
            assert!(output.status.success(), "{args:?}: {output:?}");
            String::from_utf8(output.stdout).unwrap().trim().to_string()
        };
        there(&["clone", "-q", "-b", "dev", &world.forge(), "."]);
        there(&["commit", "-q", "--allow-empty", "-m", "theirs"]);
        there(&["push", "-q", "origin", "dev"]);
        let theirs = there(&["rev-parse", "HEAD"]);
        assert_eq!(world.read(), Ok((Some(theirs.clone()), State::Reading)));
        assert!(world.relies_on(&one).unwrap_err().contains("not confirmed"));
        assert_eq!(world.last().unconfirmed, set(&[&theirs]));
        // Back at the old tip: the one that was seen meanwhile is not in it.
        let mut before = world.last();
        world.push(&one);
        assert_eq!(world.read(), Ok((Some(one), State::Conflict)));
        before.state = State::Reading;
        write(&world.file(), &before).unwrap();
        there(&["push", "-q", "-f", "origin", "dev"]);
        world.run(&["fetch", "-q", "origin", DEV]);
        assert_eq!(world.read(), Ok((Some(theirs.clone()), State::Known)));
        assert!(world.last().unconfirmed.is_empty());
        world.relies_on(&theirs).unwrap();
    }

    /// Without the lock around the read, the slow one with the older answer would come last.
    #[test]
    fn the_file_never_goes_back_to_an_older_answer() {
        let world = World::new();
        let one = world.commit(&[], "one");
        let two = world.commit(&[&one], "two");
        world.push(&one);
        let (first, answered) = (
            world.dir.path().join("first"),
            world.dir.path().join("answered"),
        );
        world.forge_does(&format!(
            "if mkdir '{}' 2>/dev/null; then real \"$@\"; : > '{}'; sleep 1; else real \"$@\"; fi",
            first.display(),
            answered.display()
        ));
        std::thread::scope(|scope| {
            let slow = scope.spawn(|| world.read());
            let started = Instant::now();
            while !answered.exists() {
                assert!(started.elapsed() < READ_LIMIT);
                std::thread::sleep(Duration::from_millis(5));
            }
            world.push(&two);
            assert_eq!(world.read(), Ok((Some(two.clone()), State::Known)));
            assert_eq!(slow.join().unwrap(), Ok((Some(one), State::Known)));
        });
        assert_eq!(world.last().tip, Some(two));
    }

    fn ended(raw: i32) -> Option<ExitStatus> {
        Some(std::os::unix::process::ExitStatusExt::from_raw(raw))
    }

    #[test]
    fn only_a_read_without_one_word_is_silence() {
        let id = "a".repeat(40);
        let line = format!("{id}\t{DEV}\n");
        let other = format!("{id}\trefs/heads/x/{DEV}\n");
        let second = format!("{}\t{DEV}\n", "b".repeat(40));
        let said = |status, text: &str| match heard(DEV, status, text, "") {
            Said::Tip(tip) => ("tip", tip.into_iter().collect()),
            Said::Nothing(_) => ("nothing", BTreeSet::new()),
            Said::Unasked(_) => ("unasked", BTreeSet::new()),
            Said::Cut(seen, _) => ("cut", seen),
        };
        let none = BTreeSet::new;
        let one = set(&[&id]);
        assert_eq!(said(ended(0), ""), ("tip", none()));
        assert_eq!(said(ended(0), &other), ("tip", none()));
        assert_eq!(
            said(ended(0), &format!("{other}{line}")),
            ("tip", one.clone())
        );
        for status in [ended(124 << 8), ended(128 << 8), ended(9), None] {
            assert_eq!(said(status, ""), ("nothing", none()));
            assert_eq!(said(status, &line), ("cut", one.clone()));
            assert_eq!(said(status, &line[..20]), ("cut", none()));
        }
        // No whole answer, whatever Git says of it. A name that breaks off may have been this one.
        for (text, seen) in [
            ("hello\n".to_string(), none()),
            (format!("{line}hello\n"), one.clone()),
            (format!("{id}\trefs/heads/main\n"), none()),
            (line[..line.len() - 1].to_string(), one.clone()),
            (line[..line.len() - 3].to_string(), one),
            (format!("{line}{second}"), set(&[&id, &"b".repeat(40)])),
        ] {
            assert_eq!(said(ended(0), &text), ("cut", seen), "{text:?}");
        }
    }

    /// This device knows equally little of it whatever the cause is, and the cause is told.
    #[test]
    fn a_forge_that_gives_not_one_word_is_away() {
        let world = World::new();
        let one = world.commit(&[], "one");
        world.push(&one);
        world.read().unwrap();
        let before = std::fs::read(world.file()).unwrap();
        assert!(world.silent().unwrap_err().contains("the forge answers"));
        world.forge_does("echo a word first >&2; echo no luck today >&2; exit 1");
        assert!(world.silent().unwrap().contains("no luck today"));
        world.run(&["config", "protocol.file.allow", "never"]);
        assert!(world.silent().unwrap().contains("not allowed"));
        world.run(&["config", "--unset", "protocol.file.allow"]);
        assert_eq!(std::fs::read(world.file()).unwrap(), before);
        world.relies_on(&one).unwrap();

        // Another one that is away says nothing about this one, whether it was changed before or meanwhile.
        let here = world.forge();
        let moves_to = |address: &str| world.run(&["config", "remote.origin.url", address]);
        moves_to("elsewhere");
        assert!(world.silent().unwrap_err().contains("elsewhere"));
        moves_to(&format!("{here} "));
        world.silent().unwrap_err();
        moves_to(&here);
        read_with(&world.root(), DEV, "now", |_| {
            moves_to("elsewhere");
            Said::Nothing(String::new())
        })
        .unwrap_err();
        moves_to(&here);
        assert_eq!(std::fs::read(world.file()).unwrap(), before);
    }

    /// The forge is heard by one landing and is away for the next.
    #[test]
    fn what_one_landing_hears_the_next_one_knows() {
        let world = World::new();
        let one = world.commit(&[], "one");
        let aside = world.commit(&[], "aside");
        world.push(&one);
        world.read().unwrap();
        world.push(&aside);
        assert!(world.silent().unwrap_err().contains(&aside));
        world.forge_does("exit 1");
        world.silent().unwrap();
        world.relies_on(&one).unwrap_err();
    }

    /// Then the forge is not away, and what it said counts as seen.
    #[test]
    fn an_answer_that_is_cut_off_is_no_silence() {
        let world = World::new();
        let one = world.commit(&[], "one");
        let aside = world.commit(&[], "aside");
        world.push(&one);
        world.read().unwrap();
        world.push(&aside);
        let line = format!("{aside}\t{DEV}\n");
        let said = heard(DEV, ended(124 << 8), &line, "");
        read_with(&world.root(), DEV, "now", |_| said).unwrap_err();
        assert_eq!(world.last().state, State::Reading);
        assert_eq!(world.last().unconfirmed, set(&[&aside]));
        world.relies_on(&one).unwrap_err();
        // Silence after that puts nothing back, and the old tip again is no way out.
        world.forge_does("exit 1");
        world.read().unwrap_err();
        assert_eq!(world.last().unconfirmed, set(&[&aside]));
        world.push(&one);
        world.forge_does("real \"$@\"");
        assert_eq!(world.read(), Ok((Some(one), State::Conflict)));
    }

    #[test]
    fn what_the_forge_said_is_kept_when_it_cannot_be_judged_here() {
        let world = World::new();
        let one = world.commit(&[], "one");
        let aside = world.commit(&[], "aside");
        world.push(&one);
        world.read().unwrap();
        world.push(&aside);
        let shallow = world.common().join("shallow");
        std::fs::write(&shallow, format!("{one}\n")).unwrap();
        world.read().unwrap_err();
        std::fs::remove_file(shallow).unwrap();
        assert_eq!(world.last().unconfirmed, set(&[&aside]));
        world.push(&one);
        assert_eq!(world.read(), Ok((Some(one), State::Conflict)));
    }

    #[test]
    fn another_forge_or_too_many_tips_wait_for_a_person() {
        let world = World::new();
        let one = world.commit(&[], "one");
        world.push(&one);
        world.read().unwrap();
        let known = world.last();
        let path = file_of(&world.common(), "forge-tips", DEV, ".json");
        let here = known.address.clone();
        let moves_to = |address: &str| world.run(&["config", "remote.origin.url", address]);

        // It changes while the forge is read, so whose answer this is cannot be told.
        read_with(&world.root(), DEV, "now", |_| {
            moves_to("elsewhere");
            Said::Tip(Some(one.clone()))
        })
        .unwrap_err();
        assert_eq!(world.last().state, State::Reading);
        moves_to(&here);
        assert_eq!(world.read(), Ok((Some(one.clone()), State::Known)));

        moves_to("elsewhere");
        read_with(&world.root(), DEV, "now", |_| Said::Tip(Some(one.clone()))).unwrap();
        assert_eq!(world.last().state, State::Conflict);
        assert_eq!(world.last().why.unwrap(), "it is now at elsewhere");
        moves_to(&here);

        let many = |count: usize| (0..count).map(|id| format!("{id:040x}")).collect();
        let unfetched = "f".repeat(40);
        for (count, state) in [
            (MOST_UNCONFIRMED - 1, State::Reading),
            (MOST_UNCONFIRMED, State::Conflict),
        ] {
            let full = LastTip {
                state: State::Reading,
                unconfirmed: many(count),
                ..known.clone()
            };
            write(&path, &full).unwrap();
            let said = Said::Tip(Some(unfetched.clone()));
            read_with(&world.root(), DEV, "now", |_| said).unwrap();
            assert_eq!(world.last().state, state);
        }
    }

    #[test]
    fn nobody_reads_the_forge_while_a_landing_relies_on_it() {
        let world = World::new();
        let one = world.commit(&[], "one");
        world.push(&one);
        world.read().unwrap();
        let root = world.root();
        let repo = Repo::brief(&root, Instant::now() + READ_LIMIT).unwrap();
        let relied = repo.last_known(DEV, &one).unwrap();
        assert!(repo.tip_lock(DEV).unwrap_err().contains("ask again"));
        drop(relied);
        repo.tip_lock(DEV).unwrap();
    }

    #[test]
    fn a_question_ends_with_all_that_it_started() {
        let world = World::new();
        let root = world.root();
        let repo = Repo::calm(&root).unwrap();
        let soon = || Instant::now() + Duration::from_millis(300);
        // The time is up, and it ends by itself while what it started goes on. What it printed is kept.
        for (script, by_itself) in [
            ("sleep 20 & echo $!; wait", false),
            ("sleep 20 & echo $!; exit 1", true),
        ] {
            let started = Instant::now();
            let ended = run(repo.bare("sh", &["-c", script]), "", soon()).unwrap();
            assert!(started.elapsed() < Duration::from_secs(10));
            assert_eq!(ended.status.is_some(), by_itself);
            let child = PathBuf::from("/proc").join(ended.text.unwrap().trim());
            while std::fs::read_to_string(child.join("stat"))
                .is_ok_and(|stat| !stat.contains(") Z"))
            {
                assert!(started.elapsed() < Duration::from_secs(10), "it goes on");
                std::thread::sleep(POLL);
            }
        }
        // With no time left nothing is started.
        assert!(run(repo.bare("true", &[]), "", Instant::now()).is_err());
        assert!(Repo::brief(&root, Instant::now()).is_err());
    }

    #[test]
    fn a_file_that_nobody_here_wrote_is_left_to_a_person() {
        let world = World::new();
        let one = world.commit(&[], "one");
        world.push(&one);
        world.read().unwrap();
        // One that says it is known beside a tip that is not confirmed.
        let mut unsure = world.last();
        unsure.unconfirmed = set(&[&"c".repeat(40)]);
        let unsure = serde_json::to_string(&unsure).unwrap();
        for text in ["", "{}", "null", "{\"state\":\"known\"}", &unsure] {
            std::fs::write(world.file(), text).unwrap();
            assert!(world.read().unwrap_err().contains("A person"), "{text}");
            assert!(world.relies_on(&one).unwrap_err().contains("A person"));
            assert_eq!(std::fs::read_to_string(world.file()).unwrap(), text);
        }
    }

    #[test]
    fn a_commit_is_inside_only_when_the_commits_themselves_say_so() {
        let world = World::new();
        let root = world.root();
        let one = world.commit(&[], "one");
        let two = world.commit(&[&one], "two");
        let aside = world.commit(&[&one], "aside");
        let both = world.commit(&[&two, &aside], "both");
        let repo = Repo::calm(&root).unwrap();
        let said = |inside: &str, commits: &[&str]| repo.outside(inside, &set(commits));
        assert_eq!(said(&two, &[]), Ok(None));
        assert_eq!(said(&two, &[&one, &two]), Ok(None));
        assert_eq!(said(&both, &[&one, &two, &aside]), Ok(None));
        assert!(said(&two, &[&one, &aside])
            .unwrap()
            .unwrap()
            .starts_with(&aside));
        assert!(said(&one, &[&two]).unwrap().unwrap().starts_with(&two));
        let missing = "c".repeat(40);
        assert!(said(&two, &[&missing])
            .unwrap()
            .unwrap()
            .contains("no commit"));
        said(&missing, &[&one]).unwrap_err();
        let tree = world.run(&["write-tree"]);
        assert!(said(&two, &[&tree]).unwrap().is_some());
        world.run(&["tag", "-a", "-m", "x", "t", &one]);
        let tag = world.run(&["rev-parse", "refs/tags/t"]);
        assert!(said(&two, &[&tag]).unwrap().is_some());
        for odd in [
            "",
            "HEAD",
            &one[..12],
            &format!("{one}\n"),
            &one.to_uppercase(),
            &"c".repeat(64),
        ] {
            said(&two, &[odd]).unwrap_err();
        }
        // A replacement and a graft that would put it inside.
        world.run(&["replace", &two, &both]);
        assert!(said(&two, &[&aside]).unwrap().is_some(), "a replacement");
        world.run(&["replace", "-d", &two]);
        let info = root.join(".git/info");
        std::fs::create_dir_all(&info).unwrap();
        std::fs::write(info.join("grafts"), format!("{two} {one} {aside}\n")).unwrap();
        assert!(said(&two, &[&aside]).unwrap().is_some(), "a graft");
        std::fs::remove_file(info.join("grafts")).unwrap();
        std::fs::write(root.join(".git/shallow"), format!("{one}\n")).unwrap();
        assert!(said(&two, &[&one]).unwrap_err().contains("whole history"));
        said(&two, &[]).unwrap_err();
        std::fs::remove_file(root.join(".git/shallow")).unwrap();
        said(&two, &[]).unwrap();
        for (name, value) in [
            ("remote.origin.promisor", "true"),
            ("remote.origin.partialCloneFilter", "blob:none"),
            ("extensions.partialClone", "origin"),
        ] {
            world.run(&["config", name, value]);
            said(&two, &[]).unwrap_err();
            world.run(&["config", "--unset", name]);
        }
    }

    #[test]
    fn a_commit_in_the_middle_that_is_gone_is_not_passed_over() {
        let world = World::new();
        let one = world.commit(&[], "one");
        let two = world.commit(&[&one], "two");
        let three = world.commit(&[&two], "three");
        world.run(&["update-ref", "refs/heads/x", &three]);
        world.run(&["commit-graph", "write", "--reachable"]);
        let object = world
            .common()
            .join("objects")
            .join(&two[..2])
            .join(&two[2..]);
        std::fs::remove_file(object).unwrap();
        // Whether Git ends with an error or finds `one` outside is its own affair. It is never inside.
        assert_ne!(
            Repo::calm(&world.root())
                .unwrap()
                .outside(&three, &set(&[&one])),
            Ok(None)
        );
    }

    #[test]
    fn there_is_one_place_for_each_ref() {
        let world = World::new();
        let root = world.root();
        let repo = Repo::calm(&root).unwrap();
        let held = repo.one_at_a_time(DEV).unwrap();
        assert!(held.is_some());
        assert!(repo.one_at_a_time(DEV).unwrap().is_none());
        assert!(repo.one_at_a_time("refs/trial/dev").unwrap().is_some());
        drop(held);
        assert!(repo.one_at_a_time(DEV).unwrap().is_some());
    }
}
