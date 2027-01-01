//! Repository commands and the device-local, exact-checkout trust declaration.
//!
//! # The checkout-trust declaration (format contract)
//!
//! `epr device trust <path>` appends one line to `trusted-checkouts`, the file beside the device
//! key (`<dir of resolve_path()>/trusted-checkouts`). It never changes global git configuration.
//! Every reader of that file — this module, and ark's own reader
//! (`elohim/ark/cli/src/declared_trust.rs`), kept identical by the shared vector file
//! `tests/fixtures/declared-trust-vectors.json` which this module's tests mint — holds to:
//!
//! - **Location.** The device key path as `device_key::resolve_path_with` resolves it (an
//!   absolute `ELOHIM_DEVICE_KEY_FILE` outside every repository, else
//!   `$XDG_CONFIG_HOME/elohim/device/ed25519.seed` when absolute, else
//!   `$HOME/.config/elohim/device/ed25519.seed`); the declaration is its sibling. An
//!   unresolvable key path declares nothing, for reason class `unresolved`.
//! - **Custody.** Before reading, the key directory is held to `device_key::check_key_dir` and
//!   the file itself, stat'ed through the descriptor it is read from, to the same predicate: not
//!   writable by everyone, nor by a group this process does not hold. Ownership is not checked.
//!   A refusal declares nothing, class `custody`. The file is opened without blocking (so a FIFO
//!   in its place cannot hang the reader), must be a regular file by the descriptor's own
//!   metadata, must hold at most 1 MiB, and must be UTF-8; anything else — or any other open or
//!   stat failure — declares nothing, class `unreadable`, worded `<path>: not a regular file`,
//!   `<path>: larger than 1048576 bytes`, `<path>: not UTF-8` or `<path>: <io error>`. An absent
//!   file (or device directory) declares nothing and is not a reason.
//! - **Matching.** The working directory is canonicalized and its checkout is the nearest
//!   ancestor holding a `.git` entry (a file is a boundary, so a parent never trusts a nested
//!   repository). Trust applies when that root equals, as a `Path`, one line of the file (so a
//!   trailing `\r` or `/` names the same root; `*` and a parent path never match).
//! - **Rendering.** For a git command line, `-c safe.directory=<root>`. For a child that runs git
//!   itself, `GIT_CONFIG_KEY_<n>=safe.directory`, `GIT_CONFIG_VALUE_<n>=<root>` and
//!   `GIT_CONFIG_COUNT=<n+1>`, where `n` is the inherited `GIT_CONFIG_COUNT` (0 when unset); an
//!   inherited count that is not a UTF-8 decimal, or would overflow, adds nothing.
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{
    error::{Error, Result},
    process,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    Untracked,
    Conflicted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangedPath {
    pub path: String,
    pub kind: ChangeKind,
}

impl ChangedPath {
    pub fn is_new(&self) -> bool {
        matches!(
            self.kind,
            ChangeKind::Added | ChangeKind::Untracked | ChangeKind::Renamed
        )
    }

    pub fn is_deleted(&self) -> bool {
        self.kind == ChangeKind::Deleted
    }
}

pub fn discover_root(start: &Path) -> Result<PathBuf> {
    let start = if start.is_file() {
        start.parent().unwrap_or(start)
    } else {
        start
    };
    let output = process::run("git", &["rev-parse", "--show-toplevel"], start)?;
    if !output.success || output.stdout.is_empty() {
        return Err(Error::RepositoryNotFound(start.to_path_buf()));
    }
    Ok(PathBuf::from(output.stdout))
}

/// Use Git's stable porcelain wire format as a replaceable repository adapter.
/// All governance semantics remain in Rust; this module can later swap to
/// brit/gix without changing the library or CLI contracts.
pub fn working_tree_changes(root: &Path) -> Result<Vec<ChangedPath>> {
    let output = crate::process::build_command(
        "git",
        &["status", "--porcelain=v1", "-z", "--untracked-files=all"],
        root,
        &[],
    )
    .output()
    .map_err(|source| Error::Spawn {
        program: "git".into(),
        source,
    })?;
    if !output.status.success() {
        return Err(Error::Command {
            program: "git status".into(),
            stderr: String::from_utf8_lossy(&output.stderr).trim().into(),
        });
    }

    let records: Vec<&[u8]> = output.stdout.split(|byte| *byte == 0).collect();
    let mut changes = BTreeMap::new();
    let mut index = 0;
    while index < records.len() {
        let record = records[index];
        index += 1;
        if record.len() < 4 {
            continue;
        }
        let x = record[0] as char;
        let y = record[1] as char;
        let path = String::from_utf8_lossy(&record[3..]).replace('\\', "/");
        let kind = classify(x, y);
        if matches!(x, 'R' | 'C') || matches!(y, 'R' | 'C') {
            // Porcelain -z emits the source path as the next NUL record. The
            // destination above is the path callers must evaluate.
            index += usize::from(index < records.len());
        }
        changes.insert(path.clone(), ChangedPath { path, kind });
    }
    Ok(changes.into_values().collect())
}

/// Return the committed paths that would gain reach relative to `target`.
/// The three-dot range uses the merge-base, matching the branch-shaped change
/// set a developer normally intends to push or merge.
pub fn changes_against(root: &Path, target: &str) -> Result<Vec<ChangedPath>> {
    let range = format!("{target}...HEAD");
    let output = crate::process::build_command(
        "git",
        &["diff", "--name-status", "-z", "--find-renames", &range],
        root,
        &[],
    )
    .output()
    .map_err(|source| Error::Spawn {
        program: "git".into(),
        source,
    })?;
    if !output.status.success() {
        return Err(Error::Command {
            program: format!("git diff {range}"),
            stderr: String::from_utf8_lossy(&output.stderr).trim().into(),
        });
    }

    parse_name_status(&output.stdout)
}

pub fn default_target(root: &Path) -> String {
    process::run(
        "git",
        &[
            "rev-parse",
            "--abbrev-ref",
            "--symbolic-full-name",
            "@{upstream}",
        ],
        root,
    )
    .ok()
    .filter(|output| output.success && !output.stdout.is_empty())
    .map(|output| output.stdout)
    .unwrap_or_else(|| "origin/dev".into())
}

pub fn content_at(root: &Path, revision: &str, path: &str) -> Option<String> {
    let object = format!("{revision}:{path}");
    let output = crate::process::build_command("git", &["show", &object], root, &[])
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

pub fn merge_base(root: &Path, target: &str) -> Result<String> {
    let output = process::require("git", &["merge-base", target, "HEAD"], root)?;
    if output.stdout.is_empty() {
        return Err(Error::Command {
            program: "git merge-base".into(),
            stderr: format!("`{target}` and HEAD have no merge base"),
        });
    }
    Ok(output.stdout)
}

pub fn prior_content(root: &Path, path: &str) -> Option<String> {
    content_at(root, "HEAD", path)
}

pub fn parent_is_new(root: &Path, path: &str) -> bool {
    parent_is_new_at(root, "HEAD", path)
}

pub fn parent_is_new_at(root: &Path, revision: &str, path: &str) -> bool {
    let Some((parent, _)) = path.rsplit_once('/') else {
        return false;
    };
    let object = format!("{revision}:{parent}");
    process::run("git", &["cat-file", "-e", &object], root)
        .map(|output| !output.success)
        .unwrap_or(false)
}

fn parse_name_status(bytes: &[u8]) -> Result<Vec<ChangedPath>> {
    let records: Vec<&[u8]> = bytes
        .split(|byte| *byte == 0)
        .filter(|record| !record.is_empty())
        .collect();
    let mut changes = BTreeMap::new();
    let mut index = 0;
    while index < records.len() {
        let status = String::from_utf8_lossy(records[index]);
        index += 1;
        let code = status.chars().next().unwrap_or('M');
        let kind = match code {
            'A' => ChangeKind::Added,
            'D' => ChangeKind::Deleted,
            'R' | 'C' => ChangeKind::Renamed,
            'U' => ChangeKind::Conflicted,
            _ => ChangeKind::Modified,
        };
        if matches!(code, 'R' | 'C') {
            // Rename/copy records contain old path then new path. Reach
            // evaluation is performed on the destination.
            index += 1;
        }
        let Some(path) = records.get(index) else {
            return Err(Error::Command {
                program: "git diff --name-status".into(),
                stderr: "malformed NUL-delimited name-status output".into(),
            });
        };
        index += 1;
        let path = String::from_utf8_lossy(path).replace('\\', "/");
        changes.insert(path.clone(), ChangedPath { path, kind });
    }
    Ok(changes.into_values().collect())
}

fn classify(x: char, y: char) -> ChangeKind {
    if x == '?' && y == '?' {
        ChangeKind::Untracked
    } else if x == 'U' || y == 'U' || (x == 'A' && y == 'A') || (x == 'D' && y == 'D') {
        ChangeKind::Conflicted
    } else if x == 'R' || y == 'R' || x == 'C' || y == 'C' {
        ChangeKind::Renamed
    } else if x == 'D' || y == 'D' {
        ChangeKind::Deleted
    } else if x == 'A' || y == 'A' {
        ChangeKind::Added
    } else {
        ChangeKind::Modified
    }
}

/// Construct a git command rooted in `cwd`, granting only explicitly declared checkout trust.
/// A nested repository has its own boundary; trusting a parent never trusts its submodules.
pub fn command(cwd: &Path) -> std::process::Command {
    let mut command = native_command(cwd);
    command.args(trust_args(cwd));
    command
}

/// Why a declaration could not be applied: the format contract's reason classes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Unapplied {
    /// The device key path did not resolve.
    Unresolved(String),
    /// The declaration exists but could not be read.
    Unreadable(String),
    /// The declaration or its directory is refused by the custody rule.
    Custody(String),
}

impl Unapplied {
    /// The contract's name for this class.
    #[cfg(test)]
    pub(crate) fn class(&self) -> &'static str {
        match self {
            Self::Unresolved(_) => "unresolved",
            Self::Unreadable(_) => "unreadable",
            Self::Custody(_) => "custody",
        }
    }

    /// The reason, for a failure message.
    pub(crate) fn reason(&self) -> &str {
        match self {
            Self::Unresolved(why) | Self::Unreadable(why) | Self::Custody(why) => why,
        }
    }
}

/// How one look-up of the declaration came out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Declaration {
    /// This device declared the checkout holding the working directory.
    Trusted(PathBuf),
    /// Nothing applies: no file yet, another checkout declared, or not a checkout.
    Undeclared,
    /// A declaration could not be used.
    Unapplied(Unapplied),
}

/// The declaration for `cwd`, with the device key path resolved from `lookup`.
pub(crate) fn declaration_with(
    cwd: &Path,
    lookup: &dyn Fn(&str) -> Option<std::ffi::OsString>,
) -> Declaration {
    let file = match crate::device_key::resolve_path_with(lookup)
        .and_then(|key| trust_file_beside(&key))
    {
        Ok(file) => file,
        Err(error) => {
            return Declaration::Unapplied(Unapplied::Unresolved(format!(
                "device trust file not located: {error}"
            )))
        }
    };
    let text = match read_in_custody(&file) {
        Ok(Some(text)) => text,
        Ok(None) => return Declaration::Undeclared,
        Err(why) => return Declaration::Unapplied(why),
    };
    match checkout(cwd) {
        Some(root) if lists(&text, &root) => Declaration::Trusted(root),
        _ => Declaration::Undeclared,
    }
}

fn declaration(cwd: &Path) -> Declaration {
    declaration_with(cwd, &|name| std::env::var_os(name))
}

/// The checkout holding `cwd`, when this device declared it trusted.
fn declared_root(cwd: &Path) -> Option<PathBuf> {
    match declaration(cwd) {
        Declaration::Trusted(root) => Some(root),
        Declaration::Undeclared | Declaration::Unapplied(_) => None,
    }
}

/// Why this device's declaration could not be applied to `cwd`, for a failure message; `None`
/// when it applies and in the ordinary undeclared states.
pub(crate) fn trust_unapplied(cwd: &Path) -> Option<String> {
    match declaration(cwd) {
        Declaration::Unapplied(why) => Some(why.reason().to_owned()),
        Declaration::Trusted(_) | Declaration::Undeclared => None,
    }
}

/// The declaration file's text, read only when its directory and the file itself hold the
/// device key directory's custody rule (the directory exactly as `device_key::check_key_dir`
/// judges it). `Ok(None)`: no file yet. The file is stat'ed through the descriptor it is read
/// from, so the mode judged is the mode of the bytes read.
fn read_in_custody(file: &Path) -> std::result::Result<Option<String>, Unapplied> {
    use std::io::Read;
    let unreadable =
        |why: &dyn std::fmt::Display| Unapplied::Unreadable(format!("{}: {why}", file.display()));
    #[cfg(unix)]
    if let Some(dir) = file.parent().filter(|p| !p.as_os_str().is_empty()) {
        match std::fs::metadata(dir) {
            Ok(meta) => {
                if let Some(refused) = crate::device_key::custody_refusal(
                    "the device key directory",
                    dir,
                    &meta,
                    "can swap the key",
                ) {
                    return Err(Unapplied::Custody(refused.to_string()));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(unreadable(&error)),
        }
    }
    let mut handle = match open_nonblocking(file) {
        Ok(handle) => handle,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(unreadable(&error)),
    };
    let meta = handle.metadata().map_err(|error| unreadable(&error))?;
    if !meta.is_file() {
        return Err(unreadable(&"not a regular file"));
    }
    #[cfg(unix)]
    if let Some(refused) = crate::device_key::custody_refusal(
        "the checkout-trust declaration",
        file,
        &meta,
        "can grant git trust to a checkout they plant",
    ) {
        return Err(Unapplied::Custody(refused.to_string()));
    }
    let mut bytes = Vec::new();
    handle
        .by_ref()
        .take(DECLARATION_CAP + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| unreadable(&error))?;
    if bytes.len() as u64 > DECLARATION_CAP {
        return Err(unreadable(&format_args!(
            "larger than {DECLARATION_CAP} bytes"
        )));
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| unreadable(&"not UTF-8"))
}

/// The most bytes a declaration may hold: one path per line, so 1 MiB is ample, and a larger
/// file (or a device that never ends) is refused rather than read.
const DECLARATION_CAP: u64 = 1 << 20;

/// Open for reading without blocking on a FIFO planted in the declaration's place. `O_NONBLOCK`
/// changes nothing for the regular file the caller then requires.
fn open_nonblocking(file: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    options.open(file)
}

/// Whether `text` lists `root` as a whole line (`str::lines` strips a trailing `\r`; `Path`
/// equality ignores a trailing `/`).
fn lists(text: &str, root: &Path) -> bool {
    text.lines().any(|line| Path::new(line) == root)
}

/// The `-c safe.directory=<root>` pair for a declared root.
fn args_for(root: &Path) -> Vec<String> {
    vec![
        "-c".to_owned(),
        format!("safe.directory={}", root.display()),
    ]
}

/// The arguments `command` adds, for a git spawned through another runner.
pub(crate) fn trust_args(cwd: &Path) -> Vec<String> {
    declared_root(cwd)
        .map(|root| args_for(&root))
        .unwrap_or_default()
}

/// The same trust as `GIT_CONFIG_*` variables, for a child that runs git itself (brit).
pub(crate) fn trust_env(cwd: &Path) -> Vec<(String, String)> {
    let existing = std::env::var_os("GIT_CONFIG_COUNT");
    declared_root(cwd)
        .map(|root| config_env_os(existing.as_deref(), &root))
        .unwrap_or_default()
}

/// [`config_env`] after a count read as bytes: one that is not UTF-8 is malformed, so nothing
/// is added rather than entry 0 written over the caller's own.
fn config_env_os(existing: Option<&std::ffi::OsStr>, root: &Path) -> Vec<(String, String)> {
    match existing.map(std::ffi::OsStr::to_str) {
        None => config_env(None, root),
        Some(Some(count)) => config_env(Some(count), root),
        Some(None) => Vec::new(),
    }
}

/// Append one `safe.directory` entry after any the caller already passes. A malformed count is
/// left for git to refuse, never repaired over the caller's own entries.
fn config_env(existing: Option<&str>, root: &Path) -> Vec<(String, String)> {
    let index = match existing.map(|count| count.trim().parse::<usize>()) {
        None => 0,
        Some(Ok(count)) => count,
        Some(Err(_)) => return Vec::new(),
    };
    let Some(count) = index.checked_add(1) else {
        return Vec::new();
    };
    vec![
        (
            format!("GIT_CONFIG_KEY_{index}"),
            "safe.directory".to_owned(),
        ),
        (
            format!("GIT_CONFIG_VALUE_{index}"),
            root.display().to_string(),
        ),
        ("GIT_CONFIG_COUNT".to_owned(), count.to_string()),
    ]
}

/// A git command with no declared checkout trust: for reads that must see what git itself (and
/// gitoxide, which never sees this device's declaration) sees.
pub(crate) fn native_command(cwd: &Path) -> std::process::Command {
    let mut command = std::process::Command::new("git");
    command.current_dir(cwd);
    for key in crate::process::GIT_LOCATION_ENV {
        command.env_remove(key);
    }
    command
}

/// Locate a checkout without asking git to trust it first. Worktree `.git` files are boundaries.
pub(crate) fn checkout(start: &Path) -> Option<PathBuf> {
    let path = start.canonicalize().ok()?;
    path.ancestors()
        .find(|p| p.join(".git").exists())
        .map(Path::to_owned)
}

/// The main checkout of the repository `root` is a checkout of, read from files alone: no git
/// process, so it answers when a restart has dropped git's trust, and on every governed call
/// without a spawn's latency. This is the one resolver; every "which checkout holds the device's
/// stores" question delegates here.
///
/// - There is no `.git` entry at all (a plain directory, a fixture), or `.git` is a real
///   directory (a main checkout): `root` itself.
/// - `.git` is a `gitdir:` file whose git directory has a `commondir` that canonicalizes to a
///   directory named `.git`: that directory's parent, the main checkout.
/// - The same, but the common directory has another name (a linked worktree of a submodule, whose
///   common directory is `<super>/.git/modules/<name>`): the checkout its `core.worktree` names,
///   once that checkout's own `.git` file names the common directory back.
/// - `.git` is a `gitdir:` file whose git directory has no `commondir` entry at all (a submodule,
///   or a checkout with a separate git directory): `root` itself.
///
/// # Errors
///
/// Everything else fails closed, naming `root`: a `.git` or `commondir` that cannot be read, a
/// dangling `.git` or `commondir` symlink (absence is told apart from a link to nothing), a
/// symlinked `.git` directory, a `gitdir:` that is empty or missing or names something that is
/// not a directory, and a `commondir` that is empty, does not canonicalize, or is neither a
/// checkout's `.git` nor the git directory of a checkout that points back to it (a worktree of a
/// bare repository has no main checkout). A caller that stores records must refuse rather than
/// fall back to `root`.
pub(crate) fn main_checkout(root: &Path) -> std::result::Result<PathBuf, String> {
    use std::io::ErrorKind::NotFound;
    let cannot = |why: String| {
        format!(
            "cannot establish the main checkout from `{}`: {why}",
            root.display()
        )
    };
    let dot_git = root.join(".git");
    // `symlink_metadata` first, so a link to nothing is an error and only a missing entry is "no
    // checkout here".
    let entry = match std::fs::symlink_metadata(&dot_git) {
        Ok(entry) => entry,
        Err(error) if error.kind() == NotFound => return Ok(root.to_path_buf()),
        Err(error) => return Err(cannot(format!(".git could not be read ({error})"))),
    };
    if entry.is_dir() {
        return Ok(root.to_path_buf());
    }
    let target = std::fs::metadata(&dot_git)
        .map_err(|error| cannot(format!(".git does not resolve ({error})")))?;
    if target.is_dir() {
        return Err(cannot(".git is a symlinked directory".into()));
    }
    let text = std::fs::read_to_string(&dot_git)
        .map_err(|error| cannot(format!(".git could not be read ({error})")))?;
    let gitdir = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("gitdir:"))
        .map(str::trim)
        .ok_or_else(|| cannot(".git names no gitdir".into()))?;
    if gitdir.is_empty() {
        return Err(cannot(".git names an empty gitdir".into()));
    }
    let gitdir = PathBuf::from(gitdir);
    let gitdir = if gitdir.is_absolute() {
        gitdir
    } else {
        root.join(gitdir)
    };
    if !gitdir.is_dir() {
        return Err(cannot(format!(
            "its gitdir {} is not a directory",
            gitdir.display()
        )));
    }
    let commondir = gitdir.join("commondir");
    match std::fs::symlink_metadata(&commondir) {
        Err(error) if error.kind() == NotFound => return Ok(root.to_path_buf()),
        Err(error) => return Err(cannot(format!("its commondir could not be read ({error})"))),
        Ok(_) => {}
    }
    let common = std::fs::read_to_string(&commondir)
        .map_err(|error| cannot(format!("its commondir could not be read ({error})")))?;
    let common = common.trim();
    if common.is_empty() {
        return Err(cannot("its commondir is empty".into()));
    }
    let common = PathBuf::from(common);
    let common = if common.is_absolute() {
        common
    } else {
        gitdir.join(common)
    };
    let common = common
        .canonicalize()
        .map_err(|error| cannot(format!("its common directory does not resolve ({error})")))?;
    if !common.is_dir() {
        return Err(cannot(format!(
            "its common directory {} is not a directory",
            common.display()
        )));
    }
    if common.file_name().is_none_or(|name| name != ".git") {
        return checkout_naming_back(&common).map_err(|why| {
            cannot(format!(
                "its common directory {} is not a checkout's .git, and {why}",
                common.display()
            ))
        });
    }
    common
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| cannot("its common directory has no parent".into()))
}

/// The main checkout of a git directory that is kept apart from it, as a submodule's is:
/// `core.worktree` only proposes the checkout, and the checkout's own `.git` file naming `common`
/// back is the proof. A moved, copied or hand-edited setting therefore never selects another
/// checkout's stores.
fn checkout_naming_back(common: &Path) -> std::result::Result<PathBuf, String> {
    let named = core_worktree(common)?;
    let checkout = common.join(&named);
    let here = checkout.display();
    // A checkout that is itself a link is refused, as a symlinked `.git` directory is.
    if !std::fs::symlink_metadata(&checkout).is_ok_and(|entry| entry.is_dir()) {
        return Err(format!("its core.worktree {here} is not a directory"));
    }
    let dot_git = checkout.join(".git");
    if !std::fs::symlink_metadata(&dot_git).is_ok_and(|entry| entry.is_file()) {
        return Err(format!("the checkout {here} has no .git file of its own"));
    }
    let text = std::fs::read_to_string(&dot_git)
        .map_err(|error| format!("the .git of {here} could not be read ({error})"))?;
    let back = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("gitdir:"))
        .map(|gitdir| checkout.join(gitdir.trim()))
        .and_then(|gitdir| gitdir.canonicalize().ok());
    if back.as_deref() != Some(common) {
        return Err(format!("the checkout {here} does not point back to it"));
    }
    checkout
        .canonicalize()
        .map_err(|error| format!("its core.worktree {here} does not resolve ({error})"))
}

/// The `core.worktree` a git directory's own config names: from `config`, and from
/// `config.worktree` too when `extensions.worktreeConfig` is on, where git then keeps the setting.
///
/// This reads the plain forms git itself writes; a value with an escape is an error, and includes
/// are not followed. The caller checks the answer against the checkout, so a form missed here
/// refuses, or at most names another copy of the same repository's checkout that points back.
fn core_worktree(common: &Path) -> std::result::Result<String, String> {
    let on = |value: &str| {
        plain_value(value).is_ok_and(|value| {
            ["true", "yes", "on", "1"].contains(&value.to_ascii_lowercase().as_str())
        })
    };
    let mut found = settings(common, "config")?;
    if found
        .iter()
        .rfind(|(name, _)| name == "extensions.worktreeconfig")
        .is_some_and(|(_, value)| on(value))
    {
        found.extend(settings(common, "config.worktree")?);
    }
    if found
        .iter()
        .any(|(name, value)| name == "core.bare" && on(value))
    {
        return Err("it is a bare repository".into());
    }
    let named = found.iter().rfind(|(name, _)| name == "core.worktree");
    match named.map(|(_, value)| plain_value(value)).transpose()? {
        Some(value) if !value.is_empty() => Ok(value.to_owned()),
        _ => Err("its config names no core.worktree".into()),
    }
}

/// Each `section.key` (lower case) of a git config file and its value as written, in file order. An
/// absent file holds none; a subsection keeps its quoted name, so it never reads as its section.
fn settings(common: &Path, name: &str) -> std::result::Result<Vec<(String, String)>, String> {
    let file = common.join(name);
    match std::fs::symlink_metadata(&file) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("its {name} could not be read ({error})")),
        Ok(entry) if !entry.is_file() => return Err(format!("its {name} is not a regular file")),
        Ok(_) => {}
    }
    let text = std::fs::read_to_string(&file)
        .map_err(|error| format!("its {name} could not be read ({error})"))?;
    let mut found = Vec::new();
    let mut section = String::new();
    for line in text.lines() {
        let mut line = line.trim();
        if let Some(header) = line.strip_prefix('[') {
            let (named, rest) = header.split_once(']').unwrap_or((header, ""));
            section = named.trim().to_ascii_lowercase();
            line = rest.trim();
        }
        if line.is_empty() || line.starts_with(['#', ';']) {
            continue;
        }
        let (key, value) = line.split_once('=').unwrap_or((line, "true"));
        let key = key.trim().to_ascii_lowercase();
        found.push((format!("{section}.{key}"), value.trim().to_owned()));
    }
    Ok(found)
}

/// Where the repository whose main checkout is `main` registers its linked worktrees: under its
/// `.git` directory, or for a submodule under the git directory its `.git` file names.
pub(crate) fn worktrees_dir(main: &Path) -> PathBuf {
    let dot_git = main.join(".git");
    std::fs::read_to_string(&dot_git)
        .ok()
        .and_then(|text| {
            text.lines()
                .find_map(|line| line.trim().strip_prefix("gitdir:"))
                .map(|gitdir| main.join(gitdir.trim()))
        })
        // A git directory that is gone must read as an error to the caller, never as no worktrees.
        .filter(|gitdir| gitdir.is_dir())
        .unwrap_or(dot_git)
        .join("worktrees")
}

/// A git config value written plainly or in one pair of quotes, without its trailing comment.
fn plain_value(value: &str) -> std::result::Result<&str, String> {
    let quoted = value
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'));
    let plain = quoted.unwrap_or_else(|| value.split(['#', ';']).next().unwrap_or("").trim_end());
    if plain.contains(['"', '\\']) {
        return Err(format!("its core.worktree {value} is not a plain path"));
    }
    Ok(plain)
}

fn trust_file() -> std::io::Result<PathBuf> {
    trust_file_beside(&crate::device_key::resolve_path()?)
}

/// The declaration beside a device key at `key`: `<key dir>/trusted-checkouts`.
fn trust_file_beside(key: &Path) -> std::io::Result<PathBuf> {
    key.parent()
        .map(|p| p.join("trusted-checkouts"))
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "device key has no directory",
            )
        })
}

/// The writer's duplicate check (under the file's lock); readers deciding trust use
/// [`declaration_with`], which also applies the custody rule.
fn declared_at(root: &Path, file: &Path) -> bool {
    std::fs::read_to_string(file)
        .ok()
        .is_some_and(|text| lists(&text, root))
}

/// Declare one canonical checkout beside the device key. No global git configuration changes.
pub fn trust(path: &Path) -> std::io::Result<PathBuf> {
    let root = checkout(path).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "path is not inside a checkout",
        )
    })?;
    declare_at(&root, &trust_file()?)?;
    Ok(root)
}

fn declare_at(root: &Path, file: &Path) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    let text = root
        .to_str()
        .filter(|s| !s.contains(['\n', '\r']))
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "checkout path must be UTF-8 without newlines",
            )
        })?;
    if let Some(parent) = file.parent() {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)?;
    }
    let mut output = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(file)?;
    rustix::fs::flock(&output, rustix::fs::FlockOperation::LockExclusive)?;
    if !declared_at(root, file) {
        writeln!(output, "{text}")?;
        output.sync_all()?;
    }
    Ok(())
}

/// Check native git acceptance or the exact device declaration, without minting trust.
pub(crate) fn accepted(root: &Path) -> std::io::Result<bool> {
    Ok(command(root)
        .args(["rev-parse", "--show-toplevel"])
        .output()?
        .status
        .success())
}

/// Supply the same git policy to bin-store's bounded subprocess runner.
pub(crate) struct DeviceRunner;
impl elohim_device_runtime::bin_store::Runner for DeviceRunner {
    fn run(
        &self,
        spec: &elohim_device_runtime::bin_store::CommandSpec,
    ) -> std::result::Result<
        elohim_device_runtime::bin_store::CommandOutput,
        elohim_device_runtime::bin_store::Refusal,
    > {
        use elohim_device_runtime::bin_store::SystemRunner;
        SystemRunner.run(&device_command_spec(spec))
    }

    fn run_with_spawn_error(
        &self,
        spec: &elohim_device_runtime::bin_store::CommandSpec,
    ) -> std::result::Result<
        elohim_device_runtime::bin_store::CommandOutput,
        elohim_device_runtime::bin_store::CommandError,
    > {
        use elohim_device_runtime::bin_store::SystemRunner;
        SystemRunner.run_with_spawn_error(&device_command_spec(spec))
    }
}

fn device_command_spec(
    spec: &elohim_device_runtime::bin_store::CommandSpec,
) -> elohim_device_runtime::bin_store::CommandSpec {
    let mut spec = spec.clone();
    if spec.program == "git" {
        let cwd = spec.cwd.clone().unwrap_or_else(|| PathBuf::from("."));
        let command = command(&cwd);
        let mut args: Vec<_> = command
            .get_args()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        args.append(&mut spec.args);
        spec.args = args;
        for (key, value) in command.get_envs() {
            spec.env.insert(
                key.to_string_lossy().into_owned(),
                value.map(|s| s.to_string_lossy().into_owned()),
            );
        }
    }
    spec
}

#[cfg(all(test, unix))]
mod trust_vectors;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_porcelain_statuses() {
        assert_eq!(classify('?', '?'), ChangeKind::Untracked);
        assert_eq!(classify('A', ' '), ChangeKind::Added);
        assert_eq!(classify(' ', 'D'), ChangeKind::Deleted);
        assert_eq!(classify('R', ' '), ChangeKind::Renamed);
        assert_eq!(classify('M', 'M'), ChangeKind::Modified);
    }

    #[test]
    fn trust_env_appends_after_the_callers_config_entries() {
        let root = Path::new("/projects/elohim");
        let fresh = config_env(None, root);
        assert_eq!(
            fresh[0],
            ("GIT_CONFIG_KEY_0".into(), "safe.directory".into())
        );
        assert_eq!(
            fresh[1],
            ("GIT_CONFIG_VALUE_0".into(), "/projects/elohim".into())
        );
        assert_eq!(fresh[2], ("GIT_CONFIG_COUNT".into(), "1".into()));
        let after_two = config_env(Some("2"), root);
        assert_eq!(after_two[0].0, "GIT_CONFIG_KEY_2");
        assert_eq!(after_two[2], ("GIT_CONFIG_COUNT".into(), "3".into()));
        assert!(config_env(Some("bogus"), root).is_empty());
        assert!(config_env(Some(&usize::MAX.to_string()), root).is_empty());
    }

    #[test]
    fn parses_nul_delimited_name_status_and_rename_destination() {
        let changes =
            parse_name_status(b"A\0new.md\0M\0src/lib.rs\0R100\0old.md\0new-name.md\0").unwrap();
        assert_eq!(changes.len(), 3);
        assert_eq!(changes[0].path, "new-name.md");
        assert_eq!(changes[0].kind, ChangeKind::Renamed);
        assert_eq!(changes[1].path, "new.md");
        assert_eq!(changes[1].kind, ChangeKind::Added);
    }

    /// A linked worktree's `.git` file names `<main>/.git/worktrees/<name>`, whose `commondir`
    /// names `../..`. Returns (main, worktree, the worktree's private git directory).
    fn linked(dir: &Path) -> (PathBuf, PathBuf, PathBuf) {
        let main = dir.join("main");
        let private = main.join(".git/worktrees/wt");
        std::fs::create_dir_all(&private).unwrap();
        std::fs::write(private.join("commondir"), "../..\n").unwrap();
        let worktree = dir.join("wt");
        std::fs::create_dir_all(&worktree).unwrap();
        std::fs::write(
            worktree.join(".git"),
            format!("gitdir: {}\n", private.display()),
        )
        .unwrap();
        (main.canonicalize().unwrap(), worktree, private)
    }

    #[test]
    fn a_linked_worktree_resolves_to_its_main_checkout() {
        let dir = tempfile::tempdir().unwrap();
        let (main, worktree, _) = linked(dir.path());
        assert_eq!(main_checkout(&worktree).unwrap(), main);
        assert_eq!(main_checkout(&main).unwrap(), main);
    }

    #[test]
    fn a_relative_gitdir_resolves_from_the_worktree() {
        let dir = tempfile::tempdir().unwrap();
        let (main, worktree, _) = linked(dir.path());
        std::fs::write(worktree.join(".git"), "gitdir: ../main/.git/worktrees/wt\n").unwrap();
        assert_eq!(main_checkout(&worktree).unwrap(), main);
    }

    #[test]
    fn a_plain_directory_and_a_submodule_keep_their_own_root() {
        let dir = tempfile::tempdir().unwrap();
        let plain = dir.path().join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        assert_eq!(main_checkout(&plain).unwrap(), plain);
        // A submodule's `.git` file names `<super>/.git/modules/<name>`, which has no commondir.
        let modules = dir.path().join("super/.git/modules/sub");
        std::fs::create_dir_all(&modules).unwrap();
        let sub = dir.path().join("super/sub");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join(".git"), format!("gitdir: {}\n", modules.display())).unwrap();
        assert_eq!(main_checkout(&sub).unwrap(), sub);
    }

    /// A worktree whose link fails in the named way: each is an error, never the worktree.
    fn refuses(worktree: &Path, case: &str) {
        let error = main_checkout(worktree).expect_err(case);
        assert!(
            error.contains("cannot establish the main checkout"),
            "{case}: {error}"
        );
    }

    #[test]
    fn a_dangling_or_empty_link_fails_closed() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();

        // A dangling `.git` symlink.
        let (_, worktree, _) = linked(&dir.path().join("a"));
        std::fs::remove_file(worktree.join(".git")).unwrap();
        symlink(dir.path().join("nowhere"), worktree.join(".git")).unwrap();
        refuses(&worktree, "a dangling .git symlink");

        // A dangling `commondir` symlink.
        let (_, worktree, private) = linked(&dir.path().join("b"));
        std::fs::remove_file(private.join("commondir")).unwrap();
        symlink(dir.path().join("nowhere"), private.join("commondir")).unwrap();
        refuses(&worktree, "a dangling commondir symlink");

        // A `gitdir:` naming a directory that does not exist (NotFound on the link's target).
        let (_, worktree, _) = linked(&dir.path().join("c"));
        std::fs::write(
            worktree.join(".git"),
            format!("gitdir: {}\n", dir.path().join("gone").display()),
        )
        .unwrap();
        refuses(&worktree, "a gitdir that does not exist");

        // An empty `gitdir:` value.
        let (_, worktree, _) = linked(&dir.path().join("d"));
        std::fs::write(worktree.join(".git"), "gitdir: \n").unwrap();
        refuses(&worktree, "an empty gitdir");

        // An empty `commondir`.
        let (_, worktree, private) = linked(&dir.path().join("e"));
        std::fs::write(private.join("commondir"), "\n").unwrap();
        refuses(&worktree, "an empty commondir");

        // A `.git` that is a symlink to a directory is not a real directory.
        let (main, worktree, _) = linked(&dir.path().join("f"));
        std::fs::remove_file(worktree.join(".git")).unwrap();
        symlink(main.join(".git"), worktree.join(".git")).unwrap();
        refuses(&worktree, "a symlinked .git directory");
    }

    #[test]
    fn an_unresolvable_link_fails_closed_naming_the_root() {
        let dir = tempfile::tempdir().unwrap();
        let (_, worktree, private) = linked(dir.path());
        // A commondir that is present but unreadable (here, a directory).
        std::fs::remove_file(private.join("commondir")).unwrap();
        std::fs::create_dir(private.join("commondir")).unwrap();
        let error = main_checkout(&worktree).unwrap_err();
        assert!(
            error.contains("cannot establish the main checkout"),
            "{error}"
        );
        assert!(error.contains(&worktree.display().to_string()), "{error}");
        // A commondir that names a directory which does not exist.
        std::fs::remove_dir(private.join("commondir")).unwrap();
        std::fs::write(private.join("commondir"), "../../../absent\n").unwrap();
        assert!(main_checkout(&worktree)
            .unwrap_err()
            .contains("does not resolve"));
        // A commondir that resolves to a directory not named `.git` (a bare repository).
        let bare = dir.path().join("bare.git");
        std::fs::create_dir_all(&bare).unwrap();
        std::fs::write(private.join("commondir"), format!("{}\n", bare.display())).unwrap();
        assert!(main_checkout(&worktree)
            .unwrap_err()
            .contains("is not a checkout's .git"));
        // A `.git` file naming a git directory that is gone.
        std::fs::write(worktree.join(".git"), "gitdir: /nonexistent/wt\n").unwrap();
        assert!(main_checkout(&worktree)
            .unwrap_err()
            .contains("is not a directory"));
        // A `.git` file naming nothing.
        std::fs::write(worktree.join(".git"), "garbage\n").unwrap();
        assert!(main_checkout(&worktree)
            .unwrap_err()
            .contains("names no gitdir"));
    }

    /// A submodule at `super/sub` and a linked worktree of it, as git lays them out. Returns
    /// (the submodule's checkout, its worktree, the common directory).
    fn linked_submodule(dir: &Path) -> (PathBuf, PathBuf, PathBuf) {
        let common = dir.join("super/.git/modules/sub");
        let private = common.join("worktrees/wt");
        let sub = dir.join("super/sub");
        let worktree = dir.join("wt");
        for made in [&private, &sub, &worktree] {
            std::fs::create_dir_all(made).unwrap();
        }
        std::fs::write(private.join("commondir"), "../..\n").unwrap();
        std::fs::write(
            common.join("config"),
            "[core]\n\tbare = false\n\tworktree = ../../../sub\n[remote \"origin\"]\n\turl = x\n",
        )
        .unwrap();
        std::fs::write(sub.join(".git"), "gitdir: ../.git/modules/sub\n").unwrap();
        std::fs::write(
            worktree.join(".git"),
            format!("gitdir: {}\n", private.display()),
        )
        .unwrap();
        (sub.canonicalize().unwrap(), worktree, common)
    }

    #[test]
    fn a_linked_worktree_of_a_submodule_resolves_to_the_submodules_checkout() {
        let dir = tempfile::tempdir().unwrap();
        let (sub, worktree, common) = linked_submodule(dir.path());
        assert_eq!(main_checkout(&worktree).unwrap(), sub);
        assert_eq!(main_checkout(&sub).unwrap(), sub);

        // The other forms git writes or accepts: an absolute path, quotes, a comment, another
        // case, the setting on the section's own line, and the last of two settings.
        let absolute = sub.display();
        for config in [
            format!("[core]\n\tworktree = {absolute}\n"),
            format!("[core]\n\tworktree = \"{absolute}\" \n"),
            "[Core]\n\tWorkTree = ../../../sub # moved\n".to_owned(),
            "[core] worktree = ../../../sub\n".to_owned(),
            "[core]\n\tworktree = ../../../gone\n\tworktree = ../../../sub\n".to_owned(),
        ] {
            std::fs::write(common.join("config"), &config).unwrap();
            assert_eq!(main_checkout(&worktree).unwrap(), sub, "{config}");
        }

        // `extensions.worktreeConfig` moves the setting into `config.worktree`, which git reads only
        // while the extension is on.
        let off = "[core]\n\tbare = false\n\tworktree = ../../../sub\n";
        std::fs::write(common.join("config"), off).unwrap();
        std::fs::write(
            common.join("config.worktree"),
            "[core]\n\tworktree = ../../../gone\n",
        )
        .unwrap();
        assert_eq!(main_checkout(&worktree).unwrap(), sub);
        let on = "[core]\n\tbare = false\n[extensions]\n\tworktreeConfig = true\n";
        std::fs::write(common.join("config"), on).unwrap();
        std::fs::write(
            common.join("config.worktree"),
            "[core]\n\tworktree = ../../../sub\n",
        )
        .unwrap();
        assert_eq!(main_checkout(&worktree).unwrap(), sub);
    }

    /// As [`refuses`], and the message gives the cause.
    fn refuses_because(worktree: &Path, cause: &str) {
        refuses(worktree, cause);
        let error = main_checkout(worktree).unwrap_err();
        assert!(error.contains(cause), "{cause}: {error}");
    }

    #[test]
    fn a_submodules_common_directory_that_names_no_checkout_fails_closed() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let (_, worktree, common) = linked_submodule(dir.path());
        let config = common.join("config");
        for (text, cause) in [
            ("[core]\n\tbare = false\n", "names no core.worktree"),
            ("[core]\n\tworktree =\n", "names no core.worktree"),
            (
                "[other]\n\tworktree = ../../../sub\n",
                "names no core.worktree",
            ),
            (
                "[core]\n\tworktree = ../../../sub\n\tbare = true\n",
                "is a bare repository",
            ),
            (
                "[core]\n\tbare\n\tworktree = ../../../sub\n",
                "is a bare repository",
            ),
            (
                "[core]\n\tbare = true # kept apart\n\tworktree = ../../../sub\n",
                "is a bare repository",
            ),
            (
                "[core]\n\tworktree = ../../../s\\tub\n",
                "is not a plain path",
            ),
            ("[core]\n\tworktree = ../../../gone\n", "is not a directory"),
        ] {
            std::fs::write(&config, text).unwrap();
            refuses_because(&worktree, cause);
        }
        std::fs::remove_file(&config).unwrap();
        refuses_because(&worktree, "names no core.worktree");
        symlink(dir.path().join("nowhere"), &config).unwrap();
        refuses_because(&worktree, "config is not a regular file");
    }

    #[test]
    fn a_submodules_checkout_that_does_not_point_back_fails_closed() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let (sub, worktree, common) = linked_submodule(dir.path());
        let point_at = |named: &Path| {
            std::fs::write(
                common.join("config"),
                format!("[core]\n\tworktree = {}\n", named.display()),
            )
            .unwrap();
        };

        // Another repository's checkout, a plain directory, and the submodule's own worktree.
        let (other, _, _) = linked_submodule(&dir.path().join("other"));
        let plain = dir.path().join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        for (named, cause) in [
            (&other, "does not point back"),
            (&plain, "has no .git file"),
            (&worktree, "does not point back"),
        ] {
            point_at(named);
            refuses_because(&worktree, cause);
        }

        // A link that leads to the right checkout is still not the checkout.
        let link = dir.path().join("link");
        symlink(&sub, &link).unwrap();
        point_at(&link);
        refuses_because(&worktree, "is not a directory");

        // The right checkout, whose own `.git` is dangling, empty, or a link to the directory.
        point_at(&sub);
        for text in ["gitdir: ../.git/modules/gone\n", "gitdir:\n", ""] {
            std::fs::write(sub.join(".git"), text).unwrap();
            refuses_because(&worktree, "does not point back");
        }
        std::fs::remove_file(sub.join(".git")).unwrap();
        symlink(&common, sub.join(".git")).unwrap();
        refuses_because(&worktree, "has no .git file");
    }
}
