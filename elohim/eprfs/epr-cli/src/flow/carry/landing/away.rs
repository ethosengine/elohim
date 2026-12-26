//! What a landing asks here while the forge is away.
//!
//! Then nobody can ask the forge whether its ref is still at the commit that the landing builds on. Two
//! things stand in for it: the tip that the forge had when it was last read, and that every landing this
//! device knows of lies in that commit. Neither is proof. A landing on a sibling that has not crossed yet is
//! not known here, and the forge finds it when both come to it.
//!
//! The last tip of each ref is one document, `<git common dir>/landing/forge-tips/<ref>.json`. Only
//! [`read_forge`] writes it, with the lock beside it held from before the forge is asked until the answer is
//! on disk, so that an older answer never comes after a newer one. Its state is `known`, `reading` or
//! `conflict`, and only `known` lets a landing go on.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{Error, ErrorKind, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use elohim_device_runtime::flock::Flock;
use serde::{Deserialize, Serialize};

use crate::process::build_command;

/// How long the forge has for its answer.
const FORGE_S: &str = "15";
/// Longer than one read of the forge takes with the questions about its answer.
pub(super) const TIP_PATIENCE: Duration = Duration::from_secs(25);
const POLL: Duration = Duration::from_millis(20);
/// How long Git has for one question about commits that are here.
const GIT_LIMIT: Duration = Duration::from_secs(20);
/// What such a question is asked with: the commits as they are, and none fetched to answer it.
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

/// The one place there is for a landing on `git_ref` while the forge is away; `None` when another run has
/// it. It says nothing about the programs that a run has started: the word of the move does that, by staying.
pub(super) fn one_at_a_time(common: &Path, git_ref: &str) -> std::io::Result<Option<Flock>> {
    let file = lock_file(&file_of(common, "away", git_ref, ".lock"))?;
    Ok(Flock::try_exclusive(file)?.ok())
}

/// Whether the forge was at `predecessor` when it was last read, and why a landing may not rely on it. It
/// waits for a reader of the forge for `patience`.
pub(super) fn last_known(
    root: &Path,
    common: &Path,
    git_ref: &str,
    predecessor: &str,
    patience: Duration,
) -> Result<(), String> {
    let _lock = tip_lock(common, git_ref, patience)?;
    let path = file_of(common, "forge-tips", git_ref, ".json");
    let (last, _) = read_last(&path)?;
    let last = last.ok_or("this device has not read the forge's tip of this ref before")?;
    let address = address_of(root)?;
    if last.address != address {
        return Err(format!(
            "the forge was last read at {}, and it is now at {address}",
            last.address
        ));
    }
    match (last.state, last.tip.as_deref()) {
        (State::Known, Some(tip)) if tip == predecessor => Ok(()),
        (State::Known, Some(tip)) => Err(format!(
            "the forge was at {tip} at {}, and this landing builds on {predecessor}. While the forge \
             is away one landing can be made; the next one waits until the forge has it",
            last.read_at
        )),
        (State::Conflict, _) => Err(in_conflict(&path)),
        _ => Err(format!(
            "the last read of the forge, at {}, is not confirmed: read it again when it is back",
            last.read_at
        )),
    }
}

fn in_conflict(path: &Path) -> String {
    format!(
        "the forge was read at a tip that does not contain an earlier one, or it is another forge. A \
         person looks at both and then removes {}",
        path.display()
    )
}

/// Ask the forge for its tip of `git_ref`, and write down what that says. A read that fails leaves the
/// document as it was.
pub(super) fn read_forge(
    root: &Path,
    common: &Path,
    git_ref: &str,
    now: &str,
) -> Result<(Option<String>, State), String> {
    let _lock = tip_lock(common, git_ref, TIP_PATIENCE)?;
    let path = file_of(common, "forge-tips", git_ref, ".json");
    let (last, bytes) = read_last(&path)?;
    let address = address_of(root)?;
    let mut next = last.clone().unwrap_or_else(|| LastTip {
        address: address.clone(),
        state: State::Reading,
        tip: None,
        unconfirmed: BTreeSet::new(),
        read_at: now.into(),
    });
    if last.as_ref().is_none_or(|last| last.state == State::Known) {
        next.state = State::Reading;
        write(&path, &next)?;
    }
    let tip = match ask_forge(root, git_ref) {
        Ok(tip) => tip,
        Err(why) => {
            restore(&path, bytes.as_deref())?;
            return Err(why);
        }
    };
    let Some(tip) = tip else {
        if last.is_none() {
            restore(&path, None)?;
            return Ok((None, State::Reading));
        }
        next.state = State::Conflict;
        next.read_at = now.into();
        write(&path, &next)?;
        return Ok((None, State::Conflict));
    };
    if next.state != State::Conflict {
        next.state = if next.address == address {
            let earlier: BTreeSet<String> =
                next.unconfirmed.iter().chain(&next.tip).cloned().collect();
            match (is_here(root, &tip)?, outside(root, &tip, &earlier)) {
                (false, _) => State::Reading,
                (true, outside) => match outside? {
                    None => State::Known,
                    Some(_) => State::Conflict,
                },
            }
        } else {
            State::Conflict
        };
    }
    if next.state == State::Known {
        next.unconfirmed.clear();
        next.tip = Some(tip.clone());
    } else if next.tip.as_ref() != Some(&tip) {
        next.unconfirmed.insert(tip.clone());
    }
    next.read_at = now.into();
    write(&path, &next)?;
    Ok((Some(tip), next.state))
}

fn tip_lock(common: &Path, git_ref: &str, patience: Duration) -> Result<Flock, String> {
    let path = file_of(common, "forge-tips", git_ref, ".lock");
    let said = |error: Error| format!("{} cannot be locked: {error}", path.display());
    let file = lock_file(&path).map_err(said)?;
    Flock::exclusive_within(file, patience, POLL)
        .map_err(said)?
        .map_err(|_| "another run is reading the forge's tip; ask again".to_string())
}

/// The document at `path`, and its bytes.
fn read_last(path: &Path) -> Result<(Option<LastTip>, Option<Vec<u8>>), String> {
    let bytes = match std::fs::read(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok((None, None)),
        read => read.map_err(|error| format!("{} cannot be read: {error}", path.display()))?,
    };
    let last = serde_json::from_slice(&bytes).map_err(|error| {
        format!(
            "{} is no record of the forge's tip: {error}. A person looks at it and then removes it",
            path.display()
        )
    })?;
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

/// Where `origin` is. Without such a remote Git would take the name for a directory.
fn address_of(root: &Path) -> Result<String, String> {
    let said = |args: &[&str]| {
        let output = build_command("git", args, root, &[]).output().ok()?;
        let text = String::from_utf8(output.stdout).ok()?;
        (output.status.success() && !text.trim().is_empty()).then(|| text.trim().to_string())
    };
    said(&["config", "--get", "remote.origin.url"])
        .and_then(|_| said(&["ls-remote", "--get-url", "origin"]))
        .ok_or_else(|| "this repository has no remote named origin".into())
}

/// The tip of `git_ref` on the forge, read now; `None` when it has no such ref.
fn ask_forge(root: &Path, git_ref: &str) -> Result<Option<String>, String> {
    // `timeout` ends the helpers that Git starts too, and takes the terminal away from them.
    let args = ["-k", "2", FORGE_S, "git", "ls-remote", "origin", git_ref];
    let mut command = build_command("timeout", &args, root, &[]);
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("GIT_") {
            command.env_remove(name);
        }
    }
    let output = command
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("the forge could not be asked: {error}"))?;
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stderr);
        let said = said.lines().find(|line| !line.trim().is_empty());
        return Err(format!(
            "the forge could not be read: {}: {}",
            output.status,
            said.unwrap_or("it said nothing")
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut tip = None;
    for line in text.lines() {
        match line.split_once('\t') {
            Some((id, name)) if is_id(id) => {
                // Git gives every ref whose name ends in this one.
                if name == git_ref {
                    tip = Some(id.to_string());
                }
            }
            _ => return Err("the forge could not be read: Git printed no list of refs".into()),
        }
    }
    Ok(tip)
}

fn is_id(text: &str) -> bool {
    matches!(text.len(), 40 | 64)
        && text
            .bytes()
            .all(|sign| matches!(sign, b'0'..=b'9' | b'a'..=b'f'))
}

fn is_here(root: &Path, commit: &str) -> Result<bool, String> {
    Ok(kinds(root, &BTreeSet::from([commit.to_string()]))? == ["commit"])
}

/// The first of `commits` that `inside` does not contain, with why; `None` when it contains them all.
///
/// An error says that this could not be told, as in a repository that does not hold its whole history.
pub(super) fn outside(
    root: &Path,
    inside: &str,
    commits: &BTreeSet<String>,
) -> Result<Option<String>, String> {
    let shallow = git(root, &["rev-parse", "--is-shallow-repository"], "")?;
    if shallow.trim() != "false" {
        return Err("this repository does not hold its whole history".into());
    }
    let length = match git(root, &["rev-parse", "--show-object-format"], "")?.trim() {
        "sha1" => 40,
        "sha256" => 64,
        other => return Err(format!("this repository names commits by {other}")),
    };
    if let Some(odd) = commits
        .iter()
        .map(String::as_str)
        .chain([inside])
        .find(|id| id.len() != length || !is_id(id))
    {
        return Err(format!("{odd:?} is no full name of a commit"));
    }
    if !is_here(root, inside)? {
        return Err(format!("{inside} is no commit that is here"));
    }
    for (commit, kind) in commits.iter().zip(kinds(root, commits)?) {
        if kind != "commit" {
            return Ok(Some(format!("{commit} is no commit that is here")));
        }
    }
    if commits.is_empty() {
        return Ok(None);
    }
    let asked: String = commits.iter().map(|commit| format!("{commit}\n")).collect();
    let args = ["rev-list", "--max-count=1", "--stdin"];
    let left = git(root, &args, &format!("{asked}^{inside}\n"))?;
    Ok((!left.is_empty()).then(|| format!("{} is not in {inside}", left.trim())))
}

/// What each of `ids` is here, in their order.
fn kinds(root: &Path, ids: &BTreeSet<String>) -> Result<Vec<String>, String> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let asked: String = ids.iter().map(|id| format!("{id}\n")).collect();
    let said = git(root, &["cat-file", "--batch-check=%(objecttype)"], &asked)?;
    let kinds: Vec<String> = said.lines().map(str::to_string).collect();
    if kinds.len() == ids.len() {
        Ok(kinds)
    } else {
        Err("Git answered for another number of commits than it was asked about".into())
    }
}

/// What Git answers to `args` with `input`, about the commits as they are.
fn git(root: &Path, args: &[&str], input: &str) -> Result<String, String> {
    let failed = |error: Error| format!("git {} did not run: {error}", args[0]);
    // Files and no pipes: Git answers while it still reads, and either side could then wait for the other.
    let mut asked = tempfile::tempfile().map_err(failed)?;
    asked.write_all(input.as_bytes()).map_err(failed)?;
    asked.rewind().map_err(failed)?;
    let mut said = tempfile::tempfile().map_err(failed)?;
    // The commit graph can still name a commit that is gone.
    let all: Vec<&str> = ["-c", "core.commitGraph=false"]
        .iter()
        .chain(args)
        .copied()
        .collect();
    let mut child = build_command("git", &all, root, &AS_THEY_ARE)
        .stdin(asked)
        .stdout(said.try_clone().map_err(failed)?)
        .stderr(Stdio::null())
        .spawn()
        .map_err(failed)?;
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(failed)? {
            break status;
        }
        if started.elapsed() > GIT_LIMIT {
            // It only reads, so nothing is left half done.
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("git {} took too long", args[0]));
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    if !status.success() {
        return Err(format!("git {} ended with {status}", args[0]));
    }
    let mut text = String::new();
    said.rewind().map_err(failed)?;
    said.read_to_string(&mut text).map_err(failed)?;
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEV: &str = "refs/heads/dev";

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
            let output = std::process::Command::new("git")
                .args(who)
                .args(args)
                .current_dir(self.root())
                .output()
                .unwrap();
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
            read_forge(&self.root(), &self.common(), DEV, "now")
        }

        fn relies_on(&self, predecessor: &str) -> Result<(), String> {
            last_known(&self.root(), &self.common(), DEV, predecessor, POLL)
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
        assert!(world.relies_on(&two).unwrap_err().contains("A person"));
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
            let output = std::process::Command::new("git")
                .args(["-c", "user.name=a", "-c", "user.email=a@example.org"])
                .args(args)
                .current_dir(other.path())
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
        let slow = world.dir.path().join("slow");
        let mark = world.dir.path().join("asked");
        std::fs::write(
            &slow,
            format!(
                "#!/bin/sh\nif mkdir '{}' 2>/dev/null; then git-upload-pack \"$@\"; sleep 1; else exec git-upload-pack \"$@\"; fi\n",
                mark.display()
            ),
        )
        .unwrap();
        let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        std::fs::set_permissions(&slow, mode).unwrap();
        world.run(&["config", "remote.origin.uploadpack", slow.to_str().unwrap()]);
        std::thread::scope(|scope| {
            let first = scope.spawn(|| world.read());
            while !mark.exists() {
                std::thread::sleep(Duration::from_millis(5));
            }
            world.push(&two);
            assert_eq!(world.read(), Ok((Some(two.clone()), State::Known)));
            first.join().unwrap().unwrap();
        });
        assert_eq!(world.last().tip, Some(two));
    }

    #[test]
    fn a_file_that_nobody_here_wrote_is_left_to_a_person() {
        let world = World::new();
        let one = world.commit(&[], "one");
        world.push(&one);
        world.read().unwrap();
        for text in ["", "{}", "null", "{\"state\":\"known\"}"] {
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
        let said = |inside: &str, commits: &[&str]| outside(&root, inside, &set(commits));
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
        assert_ne!(outside(&world.root(), &three, &set(&[&one])), Ok(None));
    }

    #[test]
    fn there_is_one_place_for_each_ref() {
        let world = World::new();
        let common = world.common();
        let held = one_at_a_time(&common, DEV).unwrap();
        assert!(held.is_some());
        assert!(one_at_a_time(&common, DEV).unwrap().is_none());
        assert!(one_at_a_time(&common, "refs/trial/dev").unwrap().is_some());
        drop(held);
        assert!(one_at_a_time(&common, DEV).unwrap().is_some());
    }
}
