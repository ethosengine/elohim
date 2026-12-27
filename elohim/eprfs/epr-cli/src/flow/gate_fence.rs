//! `epr flow gate-fence`: did this push, or this checkout, change the code that judges its gates?
//!
//! Every JavaScript module of the fence runs from the pushed worktree, so a push can change its own
//! judge. This check runs from the device's landed epr, which the push cannot have changed. When it
//! answers `judge-unchanged`, the JavaScript in the checkout is the published one, and only then is its
//! answer for each gate worth reading. Every other answer is `whole-push`.
//!
//! The governance list, the bootstrap inventory and the comparison for each gate are not repeated here.
//! They live in files that the judge globs name, so an unchanged judge may read them.
//!
//! It reads no carry setting, no gate setting and no pool policy, so none of them can switch it off. It
//! writes nothing and fetches nothing. The design is
//! `genesis/docs/superpowers/specs/2026-12-18-fence-scope-per-gate-rule-design.md`.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};

use serde::Serialize;
use serde_json::Value;

use crate::process::build_command;

pub(super) const USAGE: &str = "epr flow gate-fence --candidate <commit> --destination <commit> \
     --ref <refs/heads/...> --reader-commit <commit> --reader-cid <cid> [--root DIR] --json";

const TABLE: &str = "genesis/orchestrator/gate-fence-scope.json";
/// Node looks here for a package before it looks at the top, and nothing installs one here.
const SHADOW: &str = "genesis/node_modules";
/// The files Node or a shell could load that nobody committed.
const LOADABLE: [&str; 5] = [".mjs", ".cjs", ".js", ".json", ".sh"];
/// Git is asked for the commits as they are. It fetches none of them, which an older Git learns only
/// from the empty list of protocols.
const AS_THEY_ARE: [(&str, &str); 4] = [
    ("GIT_NO_REPLACE_OBJECTS", "1"),
    ("GIT_GRAFT_FILE", "/dev/null"),
    ("GIT_NO_LAZY_FETCH", "1"),
    ("GIT_ALLOW_PROTOCOL", ""),
];

/// What decided. The order is the order in which one of several is reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Step {
    Destination,
    Table,
    SharedJudge,
    Verifier,
    Grant,
    Checkout,
    Reader,
    None,
}

/// The one object on stdout. A field that could not be read is null, and only beside `whole-push`.
#[derive(Debug, Serialize)]
pub(super) struct Finding {
    schema: &'static str,
    candidate: String,
    destination: String,
    #[serde(rename = "ref")]
    git_ref: String,
    base: Option<String>,
    table: TableName,
    reader: Reader,
    answer: &'static str,
    step: Step,
    why: String,
    judge: Vec<String>,
    verifier: Vec<String>,
    grant: Vec<String>,
    substrate: Vec<String>,
    checkout: Vec<String>,
}

#[derive(Debug, Serialize)]
struct TableName {
    path: &'static str,
    blob: Option<String>,
    version: Option<u64>,
}

/// The epr the caller says it ran. The CID is repeated and never checked here: a reader cannot vouch
/// for itself, so the JavaScript compares it with the release it started.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Reader {
    cid: String,
    commit: String,
    on_destination: bool,
}

/// One push, as the hook names it.
#[derive(Debug, Clone)]
pub(super) struct Ask {
    candidate: String,
    destination: String,
    git_ref: String,
    reader_commit: String,
    reader_cid: String,
}

impl Ask {
    /// The question in `args`, or why it is none.
    pub(super) fn parse(args: &[String]) -> Result<Self, String> {
        const FLAGS: [&str; 5] = [
            "--candidate",
            "--destination",
            "--ref",
            "--reader-commit",
            "--reader-cid",
        ];
        let mut given: BTreeMap<&str, &str> = BTreeMap::new();
        let mut words = args.iter();
        while let Some(flag) = words.next() {
            if !FLAGS.contains(&flag.as_str()) {
                return Err(format!(
                    "unknown gate-fence argument `{flag}`\nusage: {USAGE}"
                ));
            }
            let value = words
                .next()
                .ok_or_else(|| format!("{flag} needs a value"))?;
            if given.insert(flag, value).is_some() {
                return Err(format!("gate-fence takes {flag} once"));
            }
        }
        let need = |flag: &str| match given.get(flag) {
            Some(value) if !value.is_empty() => Ok((*value).to_string()),
            _ => Err(format!("gate-fence needs {flag}\nusage: {USAGE}")),
        };
        let commit = |flag: &str| {
            let id = need(flag)?;
            if is_id(&id) && id.bytes().any(|byte| byte != b'0') {
                Ok(id)
            } else {
                Err(format!("{flag} needs a full commit id that is not zero"))
            }
        };
        let git_ref = need("--ref")?;
        let named = git_ref
            .strip_prefix("refs/heads/")
            .is_some_and(|name| !name.is_empty());
        if !named || git_ref.contains(|c: char| c.is_control() || c.is_whitespace()) {
            return Err("--ref needs a branch, refs/heads/<name>".into());
        }
        Ok(Self {
            candidate: commit("--candidate")?,
            destination: commit("--destination")?,
            git_ref,
            reader_commit: commit("--reader-commit")?,
            reader_cid: need("--reader-cid")?,
        })
    }

    /// The answer for the checkout that holds `root`. An error means that there is none.
    pub(super) fn answer(self, root: &Path) -> Result<Finding, String> {
        let git = Git::at(root)?;
        let mut found = Vec::new();
        let no_tip = git.not_a_commit(&self.destination)?;
        let no_candidate = git.not_a_commit(&self.candidate)?;
        for why in [&no_tip, &no_candidate].into_iter().flatten() {
            found.push((Step::Destination, why.clone()));
        }

        let range = if no_tip.is_none() && no_candidate.is_none() {
            git.range(&self.destination, &self.candidate, &mut found)?
        } else {
            Range::default()
        };

        let mut name = TableName {
            path: TABLE,
            blob: None,
            version: None,
        };
        let mut table = None;
        if no_tip.is_none() {
            match git.table(&self.destination, &mut name)? {
                Ok(read) => table = Some(read),
                Err(problem) => found.push(problem),
            }
        }

        let sort = |changes: Option<Vec<Change>>| match (&table, changes) {
            (Some(table), Some(changes)) => table.sort(changes),
            _ => BTreeMap::new(),
        };
        let mut lists = sort(range.pushed);
        let mut apart = sort(range.apart);
        // Crossing code is told of the push alone, which is what the JavaScript compares it with.
        apart.remove(&Class::Substrate);
        for (lists, says) in [
            (&lists, "the push changes the"),
            (&apart, "the candidate does not hold the destination's"),
        ] {
            for (class, step, what) in [
                (Class::Judge, Step::SharedJudge, "shared judge"),
                (Class::Verifier, Step::Verifier, "verifier code"),
                (Class::Grant, Step::Grant, "grant policy"),
            ] {
                if let Some(paths) = lists.get(&class) {
                    found.push((step, format!("{says} {what}: {}", brief(paths))));
                }
            }
        }
        for (class, paths) in apart {
            lists.entry(class).or_default().extend(paths);
        }

        let mut checkout = Vec::new();
        if let (Some(table), None) = (&table, &no_candidate) {
            match git.differing(&self.candidate, table)? {
                Ok(paths) => checkout = paths,
                Err(why) => found.push((Step::Destination, why)),
            }
            if !checkout.is_empty() {
                let why = "the checkout does not hold the candidate's judge";
                found.push((Step::Checkout, format!("{why}: {}", brief(&checkout))));
            }
        }

        let on_destination = no_tip.is_none()
            && git.not_a_commit(&self.reader_commit)?.is_none()
            && git.contains(&self.destination, &self.reader_commit)?;
        if !on_destination {
            let why =
                "the reader was built from a commit that is not known to be on the destination";
            found.push((Step::Reader, format!("{why}: {}", self.reader_commit)));
        }

        let first = found.into_iter().min_by_key(|(step, _)| *step);
        let answer = if first.is_none() {
            "judge-unchanged"
        } else {
            "whole-push"
        };
        let (step, why) = first.unwrap_or((Step::None, String::new()));
        let mut list = |class| {
            let paths: BTreeSet<String> = lists.remove(&class).into_iter().flatten().collect();
            paths.into_iter().collect()
        };
        Ok(Finding {
            schema: "gate-fence@1",
            candidate: self.candidate,
            destination: self.destination,
            git_ref: self.git_ref,
            base: range.base,
            table: name,
            reader: Reader {
                cid: self.reader_cid,
                commit: self.reader_commit,
                on_destination,
            },
            answer,
            step,
            why,
            judge: list(Class::Judge),
            verifier: list(Class::Verifier),
            grant: list(Class::Grant),
            substrate: list(Class::Substrate),
            checkout,
        })
    }
}

/// The first path and how many more there are, on one line whatever the name holds.
fn brief(paths: &[String]) -> String {
    let first = paths
        .first()
        .map_or_default(|path| path.escape_debug().to_string());
    match paths.len() {
        0 | 1 => first,
        many => format!("{first} and {} more", many - 1),
    }
}

/// A full object id, as Git writes one.
fn is_id(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// An id in hexadecimal is ASCII, so a byte that is none becomes text that `is_id` refuses.
fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Class {
    Judge,
    Verifier,
    Grant,
    Substrate,
}

/// The shapes that `matches` (gate-fence-scope.mjs) and `globCovers` (gate-input-audit.mjs) define,
/// with their meaning there. A `*` elsewhere would be a literal star to them and a wildcard to whoever
/// wrote it, so it is no glob here.
#[derive(Debug, PartialEq, Eq)]
enum Glob {
    /// `**`
    All,
    /// `<dir>/**`: the directory's own name and everything below it.
    Under(String),
    /// `<dir>/**/*<suffix>`: the files below it with that ending.
    Ending(String, String),
    Exact(String),
}

impl Glob {
    fn parse(glob: &str) -> Option<Self> {
        if glob == "**" {
            return Some(Self::All);
        }
        let (name, shape) = if let Some((dir, suffix)) = glob.split_once("/**/*") {
            if suffix.contains('*') {
                return None;
            }
            (dir, Self::Ending(dir.into(), suffix.into()))
        } else if let Some(dir) = glob.strip_suffix("/**") {
            (dir, Self::Under(dir.into()))
        } else {
            (glob, Self::Exact(glob.into()))
        };
        // No path in a tree has such a part, so the glob would cover nothing and hide that.
        let names_nothing = name.split('/').any(|part| matches!(part, "" | "." | ".."));
        (!name.contains('*') && !names_nothing).then_some(shape)
    }

    fn covers(&self, path: &[u8]) -> bool {
        let below = |dir: &str| {
            path.strip_prefix(dir.as_bytes())
                .is_some_and(|rest| rest.first() == Some(&b'/'))
        };
        match self {
            Self::All => true,
            Self::Under(dir) => path == dir.as_bytes() || below(dir),
            Self::Ending(dir, suffix) => below(dir) && path.ends_with(suffix.as_bytes()),
            Self::Exact(name) => path == name.as_bytes(),
        }
    }

    /// The one path that holds everything the glob can cover; `None` for the whole tree.
    fn top(&self) -> Option<&str> {
        match self {
            Self::All => None,
            Self::Under(name) | Self::Ending(name, _) | Self::Exact(name) => Some(name),
        }
    }
}

/// The ruled classes, version 2.
#[derive(Debug)]
struct Table {
    judge: Vec<Glob>,
    except: Vec<Glob>,
    verifier: Vec<Glob>,
    grant: Vec<Glob>,
    substrate: Vec<Glob>,
    per_gate: Vec<Glob>,
}

impl Table {
    fn parse(value: &Value) -> Result<Self, String> {
        if value.get("version").and_then(Value::as_u64) != Some(2) {
            return Err("the fence table is not version 2".into());
        }
        let globs = |section: &str, list: &str| {
            let named = format!("{section}.{list}");
            let entries = value
                .get(section)
                .and_then(|section| section.get(list))
                .and_then(Value::as_array)
                .ok_or_else(|| format!("the fence table has no list {named}"))?;
            entries
                .iter()
                .map(|entry| {
                    entry.as_str().and_then(Glob::parse).ok_or_else(|| {
                        format!("the fence table's {named} holds a glob of unknown shape: {entry}")
                    })
                })
                .collect::<Result<Vec<_>, String>>()
        };
        let roots = value
            .get("judge")
            .and_then(|judge| judge.get("importRoots"));
        // To follow an import one has to read JavaScript as the JavaScript reader does.
        if !matches!(roots, None | Some(Value::Null))
            && roots
                .and_then(Value::as_array)
                .is_none_or(|roots| !roots.is_empty())
        {
            return Err("the fence table's judge.importRoots cannot be honoured natively".into());
        }
        let table = Self {
            judge: globs("judge", "globs")?,
            except: globs("judge", "except")?,
            verifier: globs("verifier", "globs")?,
            grant: globs("grant", "globs")?,
            substrate: globs("substrate", "globs")?,
            per_gate: globs("perGate", "globs")?,
        };
        if table.class(TABLE.as_bytes()) == Some(Class::Judge) {
            Ok(table)
        } else {
            Err("the fence table does not class itself as the judge".into())
        }
    }

    /// The class of one path, first match first, as in `fenceClass`. `None` is a path that the
    /// JavaScript classes by the governance list and the certified paths, or a path one gate runs.
    ///
    /// A package is the judge wherever it lies. The judge imports some by their bare names, and which
    /// directory answers is for Node to find, so no table can list the places.
    fn class(&self, path: &[u8]) -> Option<Class> {
        let any = |globs: &[Glob]| globs.iter().any(|glob| glob.covers(path));
        if path
            .split(|byte| *byte == b'/')
            .any(|part| part == b"node_modules")
        {
            Some(Class::Judge)
        } else if any(&self.verifier) {
            Some(Class::Verifier)
        } else if any(&self.grant) {
            Some(Class::Grant)
        } else if any(&self.substrate) {
            Some(Class::Substrate)
        } else {
            (any(&self.judge) && !any(&self.except) && !any(&self.per_gate)).then_some(Class::Judge)
        }
    }

    /// The changed paths of each class.
    fn sort(&self, changes: Vec<Change>) -> BTreeMap<Class, Vec<String>> {
        let mut lists: BTreeMap<Class, Vec<String>> = BTreeMap::new();
        for change in changes {
            // A link or a submodule pin puts other bytes behind a name, so its name says nothing.
            let class = if change.plain {
                self.class(change.path.as_bytes())
            } else {
                Some(Class::Judge)
            };
            if let Some(class) = class {
                lists.entry(class).or_default().push(change.path);
            }
        }
        lists
    }
}

/// One changed path. `plain` is whether it was and is an ordinary file, or absent.
#[derive(Debug, PartialEq, Eq)]
struct Change {
    path: String,
    plain: bool,
}

/// What the candidate holds against the destination. A list that could not be read is `None`.
#[derive(Debug, Default)]
struct Range {
    base: Option<String>,
    /// Since the merge base.
    pushed: Option<Vec<Change>>,
    /// Between the two commits themselves, when the candidate does not hold the destination.
    apart: Option<Vec<Change>>,
}

fn is_plain(mode: &str) -> bool {
    matches!(mode, "100644" | "100755")
}

/// The two modes of a raw record's head, or `None` for a head Git does not write.
fn raw_head(head: &[u8]) -> Option<(&str, &str)> {
    let fields: Vec<&str> = std::str::from_utf8(head)
        .ok()?
        .strip_prefix(':')?
        .split(' ')
        .collect();
    let [old, new, before, after, kind] = fields[..] else {
        return None;
    };
    let file = |mode| is_plain(mode) || matches!(mode, "100664" | "120000" | "160000");
    let whole = match kind {
        "A" => old == "000000" && file(new),
        "D" => file(old) && new == "000000",
        "M" | "T" => file(old) && file(new),
        _ => false,
    };
    (whole && is_id(before) && is_id(after)).then_some((old, new))
}

/// The changes in the NUL-separated raw text. Anything odd in it refuses the whole range: a name that
/// was dropped or merged with another could be the judge's.
fn parse_range(raw: &[u8]) -> Result<Vec<Change>, String> {
    let mut fields: Vec<&[u8]> = raw.split(|byte| *byte == 0).collect();
    if fields.pop() != Some(b"".as_slice()) || !fields.len().is_multiple_of(2) {
        return Err("the range is cut".into());
    }
    let mut seen = BTreeSet::new();
    let mut changes = Vec::new();
    for [head, path] in fields.as_chunks().0 {
        let (old, new) = raw_head(head).ok_or("the range holds a malformed record")?;
        let path = std::str::from_utf8(path)
            .map_err(|_| "the range holds a path that is not UTF-8")?
            .to_string();
        if path.is_empty() {
            return Err("the range holds a malformed record".into());
        }
        if !seen.insert(path.clone()) {
            return Err(format!(
                "the range names a path twice: {}",
                path.escape_debug()
            ));
        }
        let plain = [old, new]
            .iter()
            .all(|mode| is_plain(mode) || *mode == "000000");
        changes.push(Change { path, plain });
    }
    Ok(changes)
}

/// One entry of a tree.
struct Entry<'a> {
    mode: &'a [u8],
    id: &'a [u8],
    path: &'a [u8],
}

/// The entries of a NUL-separated tree listing.
fn entries(listing: &[u8]) -> Result<Vec<Entry<'_>>, String> {
    let mut records: Vec<&[u8]> = listing.split(|byte| *byte == 0).collect();
    if records.pop() != Some(b"".as_slice()) {
        return Err("git ls-tree gave a cut listing".into());
    }
    records
        .into_iter()
        .map(|record| {
            let tab = record.iter().position(|byte| *byte == b'\t')?;
            let head: Vec<&[u8]> = record[..tab].split(|byte| *byte == b' ').collect();
            let [mode, _, id] = head[..] else { return None };
            Some(Entry {
                mode,
                id,
                path: &record[tab + 1..],
            })
        })
        .collect::<Option<_>>()
        .ok_or_else(|| "git ls-tree gave a malformed listing".into())
}

/// What Git said, once it ended by itself.
struct Said {
    code: i32,
    out: Vec<u8>,
    complaint: String,
}

impl Said {
    fn of(verb: &str, output: Output) -> Result<Self, String> {
        let complaint = text(&output.stderr);
        let complaint = complaint.lines().next().unwrap_or_default();
        Ok(Self {
            code: output
                .status
                .code()
                .ok_or_else(|| format!("git {verb} was cut"))?,
            complaint: format!("git {verb}: {}", complaint.escape_debug()),
            out: output.stdout,
        })
    }

    /// The output of a question that has no `no`.
    fn whole(self) -> Result<Vec<u8>, String> {
        if self.code == 0 {
            Ok(self.out)
        } else {
            Err(self.complaint)
        }
    }
}

/// The checkout. In each answer the outer error is a Git that could not run or was cut, and the inner
/// one is a repository that does not hold what was asked for.
struct Git {
    root: PathBuf,
}

impl Git {
    fn at(root: &Path) -> Result<Self, String> {
        let given = Self { root: root.into() };
        // Git names paths from the top, whatever directory it was started in.
        let mut top = given.ask(&["rev-parse", "--show-toplevel"], b"")?.whole()?;
        if top.pop() != Some(b'\n') || top.is_empty() {
            return Err("git rev-parse named no checkout".into());
        }
        let top = PathBuf::from(OsString::from_vec(top));
        // The setting core.worktree lets Git name another directory than the one the gates run from.
        let real = |path: &Path| {
            path.canonicalize()
                .map_err(|error| format!("{} could not be read: {error}", path.display()))
        };
        let start = real(root)?;
        let own = start.ancestors().find(|dir| dir.join(".git").exists());
        if own != Some(real(&top)?.as_path()) {
            return Err(format!(
                "git names another checkout for {}: {}",
                start.display(),
                top.display()
            ));
        }
        Ok(Self { root: top })
    }

    fn ask(&self, args: &[&str], input: &[u8]) -> Result<Said, String> {
        let verb = args.first().copied().unwrap_or_default();
        let failed = |error: std::io::Error| format!("git {verb} could not run: {error}");
        // The commit graph and the file system monitor are second opinions on the objects and the
        // files. A Git that folds case would take one name for another.
        let calm = [
            "-c",
            "core.commitGraph=false",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.ignoreCase=false",
        ];
        let mut child = build_command("git", &[&calm, args].concat(), &self.root, &AS_THEY_ARE)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(failed)?;
        let stdin = child.stdin.take();
        // Git answers while it still reads, so both ends move at once. A Git that stops reading is
        // told by its exit and by the count of its answers, not by this write.
        let output = std::thread::scope(|scope| {
            scope.spawn(move || stdin.map(|mut pipe| pipe.write_all(input)));
            child.wait_with_output()
        });
        Said::of(verb, output.map_err(failed)?)
    }

    /// Why `id` is no commit of this repository, if it is none.
    fn not_a_commit(&self, id: &str) -> Result<Option<String>, String> {
        let said = self.ask(&["cat-file", "--batch-check"], format!("{id}\n").as_bytes())?;
        let line = text(&said.whole()?);
        if line.starts_with(&format!("{id} commit ")) {
            Ok(None)
        } else if line.starts_with(&format!("{id} ")) {
            Ok(Some(format!("this repository holds no commit {id}")))
        } else {
            Err("git cat-file gave no answer".into())
        }
    }

    /// What the candidate changed since the merge base, and what else it holds otherwise than the
    /// destination. The second is empty for a push that adds to the destination. Without it a candidate
    /// that lacks the destination's last change to the judge would run an older judge unseen, and of
    /// several merge bases Git names the one that its dates favour. What is missing is told in `found`.
    fn range(
        &self,
        tip: &str,
        candidate: &str,
        found: &mut Vec<(Step, String)>,
    ) -> Result<Range, String> {
        let base = match self.merge_base(tip, candidate)? {
            Ok(base) => base,
            Err(why) => {
                found.push((Step::Destination, why));
                return Ok(Range::default());
            }
        };
        let mut keep = |read: Result<Vec<Change>, String>| {
            read.map_err(|why| found.push((Step::Destination, why)))
                .ok()
        };
        Ok(Range {
            pushed: keep(self.changes(&base, candidate)?),
            apart: if base == tip {
                None
            } else {
                keep(self.changes(tip, candidate)?)
            },
            base: Some(base),
        })
    }

    fn merge_base(&self, tip: &str, candidate: &str) -> Result<Result<String, String>, String> {
        let said = self.ask(&["merge-base", tip, candidate], b"")?;
        let id = text(&said.out).trim_end().to_string();
        Ok(match said.code {
            0 if is_id(&id) => Ok(id),
            1 => Err("the candidate and the destination have no common commit".into()),
            _ => Err(format!("no merge base could be read. {}", said.complaint)),
        })
    }

    /// Whether `id` is in the history of `tip`. An unreadable history does not show that it is.
    fn contains(&self, tip: &str, id: &str) -> Result<bool, String> {
        let said = self.ask(&["merge-base", "--is-ancestor", id, tip], b"")?;
        Ok(said.code == 0)
    }

    fn changes(&self, base: &str, id: &str) -> Result<Result<Vec<Change>, String>, String> {
        let said = self.ask(
            &[
                "diff-tree",
                "-r",
                "--raw",
                "-z",
                "--no-abbrev",
                "--no-renames",
                "--ignore-submodules=none",
                "--no-ext-diff",
                "--no-textconv",
                base,
                id,
            ],
            b"",
        )?;
        Ok(said.whole().and_then(|raw| parse_range(&raw)))
    }

    /// The table at `tip`; `name` takes what is known of it even when it cannot be used.
    fn table(
        &self,
        tip: &str,
        name: &mut TableName,
    ) -> Result<Result<Table, (Step, String)>, String> {
        let said = self.ask(&["ls-tree", "-z", "--full-tree", tip, "--", TABLE], b"")?;
        let listing = match said.whole() {
            Ok(listing) => listing,
            Err(why) => return Ok(Err((Step::Destination, why))),
        };
        let listed = entries(&listing)?;
        let Some(entry) = listed.first() else {
            return Ok(Err((
                Step::Table,
                "the destination has no fence table".into(),
            )));
        };
        let blob = text(entry.id);
        name.blob = Some(blob.clone());
        if !is_plain(&text(entry.mode)) {
            let why = "the fence table at the destination is no ordinary file";
            return Ok(Err((Step::Table, why.into())));
        }
        let bytes = match self.ask(&["cat-file", "blob", &blob], b"")?.whole() {
            Ok(bytes) => bytes,
            Err(why) => return Ok(Err((Step::Destination, why))),
        };
        let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
            return Ok(Err((Step::Table, "the fence table is not JSON".into())));
        };
        name.version = value.get("version").and_then(Value::as_u64);
        Ok(Table::parse(&value).map_err(|why| (Step::Table, why)))
    }

    /// The judge's files that are not on disk as `candidate` holds them, and those on disk that it does
    /// not hold. The index is not asked: with assume-unchanged it vouches for changed bytes, and with a
    /// submodule pin it hides whatever lies below that name.
    fn differing(
        &self,
        candidate: &str,
        table: &Table,
    ) -> Result<Result<Vec<String>, String>, String> {
        let said = self.ask(&["ls-tree", "-r", "-z", "--full-tree", candidate], b"")?;
        let listing = match said.whole() {
            Ok(listing) => listing,
            Err(why) => return Ok(Err(why)),
        };
        let judged = |path: &[u8]| table.class(path) == Some(Class::Judge);
        let mut held = BTreeSet::new();
        let mut asked = Vec::new();
        let mut names = Vec::new();
        let mut differing = BTreeSet::new();
        let mut parents = BTreeMap::new();
        for entry in entries(&listing)? {
            if !judged(entry.path) {
                continue;
            }
            held.insert(entry.path.to_vec());
            // Git reads one name a line and drops a carriage return before the line end, so it cannot be
            // asked about a name with either.
            let readable = is_plain(&text(entry.mode))
                && !entry.path.iter().any(|byte| matches!(byte, b'\n' | b'\r'))
                && self.is_file(entry.path, &mut parents);
            if readable {
                // Without the first two bytes a name that begins with a quote would be unquoted.
                names.extend_from_slice(b"./");
                names.extend_from_slice(entry.path);
                names.push(b'\n');
                asked.push(entry);
            } else {
                differing.insert(text(entry.path));
            }
        }
        let hashed = self
            .ask(&["hash-object", "--stdin-paths", "--no-filters"], &names)?
            .whole()?;
        let mut hashed = hashed.split(|byte| *byte == b'\n');
        for entry in asked {
            let id = hashed.next().unwrap_or_default();
            if !is_id(&text(id)) {
                return Err("git hash-object left a file out".into());
            }
            if id != entry.id {
                differing.insert(text(entry.path));
            }
        }
        let extra = |path: &[u8]| judged(path) && !held.contains(path);
        for path in self.extras(table, extra, &mut parents)? {
            differing.insert(text(&path));
        }
        if may_exist(&self.root.join(SHADOW)) {
            differing.insert(SHADOW.into());
        }
        Ok(Ok(differing.into_iter().collect()))
    }

    /// What lies on disk in the judge's directories, could be loaded and is `extra`, unless Git ignores
    /// it. Each round looks at one level, so that no ignored directory is read.
    fn extras(
        &self,
        table: &Table,
        extra: impl Fn(&[u8]) -> bool,
        parents: &mut BTreeMap<PathBuf, bool>,
    ) -> Result<Vec<Vec<u8>>, String> {
        let mut extras = Vec::new();
        let mut level = Vec::new();
        for top in table.judge.iter().map(Glob::top) {
            let top = top.unwrap_or_default().as_bytes();
            // Git does not look behind a link, so it cannot say that something there is ignored.
            if self.is_direct(top, parents) {
                level.push(top.to_vec());
            } else if may_exist(&self.on_disk(top)) {
                extras.push(top.to_vec());
            }
        }
        while !level.is_empty() {
            let mut dirs = BTreeSet::new();
            let mut suspects = BTreeSet::new();
            for path in level.drain(..) {
                let file = self.on_disk(&path);
                let Ok(found) = file.symlink_metadata() else {
                    // A name that cannot be looked at may still be a file that loads.
                    if may_exist(&file) && extra(&path) {
                        suspects.insert(path);
                    }
                    continue;
                };
                // A link says nothing of what is behind it, whatever its name ends in.
                let loads =
                    found.is_symlink() || LOADABLE.iter().any(|end| path.ends_with(end.as_bytes()));
                if found.is_dir() {
                    dirs.insert(path);
                } else if loads && extra(&path) {
                    suspects.insert(path);
                }
            }
            let ignored = self.ignored(dirs.iter().chain(&suspects))?;
            extras.extend(suspects.into_iter().filter(|path| !ignored.contains(path)));
            for dir in dirs.into_iter().filter(|dir| !ignored.contains(dir)) {
                let names = std::fs::read_dir(self.on_disk(&dir))
                    .and_then(Iterator::collect::<std::io::Result<Vec<_>>>);
                let Ok(names) = names else {
                    // Its files may still be loaded by name.
                    if extra(&dir) {
                        extras.push(dir);
                    }
                    continue;
                };
                for name in names {
                    let name = name.file_name();
                    // Git's own directory at the top is no part of the checkout.
                    if dir.is_empty() && name == ".git" {
                        continue;
                    }
                    let mut path = dir.clone();
                    if !path.is_empty() {
                        path.push(b'/');
                    }
                    path.extend_from_slice(name.as_bytes());
                    level.push(path);
                }
            }
        }
        Ok(extras)
    }

    /// Those of `paths` that the ignore files name. The index has no say in it.
    fn ignored<'a>(
        &self,
        paths: impl Iterator<Item = &'a Vec<u8>>,
    ) -> Result<BTreeSet<Vec<u8>>, String> {
        let mut names = Vec::new();
        for path in paths.filter(|path| !path.is_empty()) {
            // Without the first two bytes a name that begins with a colon would be a pattern.
            names.extend_from_slice(b"./");
            names.extend_from_slice(path);
            names.push(0);
        }
        if names.is_empty() {
            return Ok(BTreeSet::new());
        }
        let said = self.ask(&["check-ignore", "--no-index", "-z", "--stdin"], &names)?;
        // One is its word for none of them.
        if !matches!(said.code, 0 | 1) {
            return Err(said.complaint);
        }
        Ok(said
            .out
            .split(|byte| *byte == 0)
            .filter_map(|path| path.strip_prefix(b"./"))
            .map(<[u8]>::to_vec)
            .collect())
    }

    fn on_disk(&self, path: &[u8]) -> PathBuf {
        self.root.join(OsStr::from_bytes(path))
    }

    /// Whether `path` is a regular file that can be read and that no link stands before.
    fn is_file(&self, path: &[u8], parents: &mut BTreeMap<PathBuf, bool>) -> bool {
        let file = self.on_disk(path);
        self.is_direct(path, parents)
            && file.symlink_metadata().is_ok_and(|found| found.is_file())
            && std::fs::File::open(file).is_ok()
    }

    /// Whether everything above `path` is a directory and no link. `parents` keeps what each was.
    fn is_direct(&self, path: &[u8], parents: &mut BTreeMap<PathBuf, bool>) -> bool {
        Path::new(OsStr::from_bytes(path))
            .ancestors()
            .skip(1)
            .filter(|dir| !dir.as_os_str().is_empty())
            .all(|dir| {
                *parents.entry(dir.into()).or_insert_with(|| {
                    let found = self.root.join(dir).symlink_metadata();
                    found.is_ok_and(|found| found.is_dir())
                })
            })
    }
}

/// Whether something may lie at `path`. Only "not found" says that nothing does.
fn may_exist(path: &Path) -> bool {
    path.symlink_metadata()
        .map_or_else(|why| why.kind() != std::io::ErrorKind::NotFound, |_| true)
}

#[cfg(test)]
#[path = "gate_fence/tests.rs"]
mod tests;
