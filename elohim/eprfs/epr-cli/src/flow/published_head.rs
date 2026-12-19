//! Which tree `epr flow project` is about to read, and whether it is the device's published head.
//!
//! The projector reads documents from the working tree under `--root` and appends to the store
//! under the same root. A minted intent has no withdrawal, so minting from a tree that is not the
//! published head (a main checkout sprints never fast-forward, a branch with unlanded documents,
//! uncommitted edits) raises promises dev may never have made or may since have withdrawn.
//! Station `ledgers-fold-once/Flow-root`: mint only from a tree at the device's published head,
//! or say which commit was read.
//!
//! The published head is read the way `epr device status` reads publication: the remote-tracking
//! refs among the epr tool's `source.publishedRef`, as of the last fetch. Nothing is fetched here.

use std::path::Path;

use serde::Serialize;

use super::registry::Registry;

/// How the commit read stands against the published head.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Standing {
    /// The commit read is the published head.
    AtHead,
    /// The commit read is an ancestor of the published head.
    Behind,
    /// The published head is an ancestor of the commit read (unlanded local commits).
    Ahead,
    /// Neither contains the other.
    Diverged,
    /// The commit under `--root` could not be read (no repository, no commit yet).
    NoCommit,
    /// No declared published ref names a commit here, so the published head is unknown.
    HeadUnreadable,
}

/// The tree a projection reads, as one fact every run prints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TreeRead {
    /// The commit at `HEAD` under `--root`, when it could be read.
    pub commit: Option<String>,
    /// The published ref whose commit was compared against, when one could be read.
    pub published_ref: Option<String>,
    /// That ref's commit, as of the last fetch.
    pub published_head: Option<String>,
    pub standing: Standing,
    /// For `behind` and `ahead`: how many commits lie between the two.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub distance: Option<u64>,
    /// Paths the projector reads that differ from the commit read (modified, staged or untracked).
    pub uncommitted: Vec<String>,
    /// A file the projection reads from outside `--root` (a `--recipes` path), whose bytes no
    /// commit here holds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outside: Option<String>,
    /// Why the commit or the published head could not be read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

/// The exit status of a refused projection, the same value `station check` refuses with.
pub const EXIT_REFUSED: u8 = super::station_check::EXIT_REFUSED;

/// The paths the projector derives records from: every recipe's resource-stage globs, the habit
/// atoms and stations files, the habits covenant, the backlog directory, the repository
/// declaration and the recipes file itself. An edit elsewhere (a hook's ledger, a memory
/// contribution) mints nothing, so it never refuses a projection.
pub struct ReadSet {
    patterns: Vec<glob::Pattern>,
    /// Exact repository-relative paths read whatever the recipes say.
    files: Vec<String>,
}

impl ReadSet {
    /// The read set the registry's recipes declare, with the repository declaration every
    /// minted record is scoped by.
    pub fn of(registry: &Registry) -> Self {
        let patterns = registry
            .recipes
            .iter()
            .flat_map(super::project::resource_stage_patterns)
            .collect();
        Self {
            patterns,
            files: vec![super::repository::DECLARATION.to_owned()],
        }
    }

    /// The same read set, also reading the repository-relative file `rel` (the recipes file).
    fn with_file(mut self, rel: String) -> Self {
        self.files.push(rel);
        self
    }

    fn reads(&self, rel: &str) -> bool {
        self.files.iter().any(|f| f == rel)
            || self
                .patterns
                .iter()
                .any(|p| p.matches_with(rel, super::project::SEGMENT_WISE))
            || rel.ends_with(".habit.md")
            || rel.ends_with(".stations.md")
            || rel == ".epr-meta/habits-covenant.md"
            || rel
                .strip_prefix(super::backlog::BACKLOG_DIR)
                .is_some_and(|rest| rest.starts_with('/'))
    }
}

impl TreeRead {
    /// Whether a projection may append from this tree without being told to.
    pub fn mintable(&self) -> bool {
        self.standing == Standing::AtHead && self.uncommitted.is_empty() && self.outside.is_none()
    }

    /// One line naming the commit read and where it stands.
    pub fn describe(&self) -> String {
        let commit = self.commit.as_deref().map_or("no commit", short);
        let head = match (&self.published_ref, &self.published_head) {
            (Some(reference), Some(head)) => format!("{} at {}", short_ref(reference), short(head)),
            _ => "the published head".to_owned(),
        };
        let mut line = match self.standing {
            Standing::AtHead => format!("read {commit}, at {head}"),
            Standing::Behind => format!("read {commit}, {} behind {head}", commits(self.distance)),
            Standing::Ahead => format!(
                "read {commit}, {} ahead of {head} (not landed)",
                commits(self.distance)
            ),
            Standing::Diverged => format!("read {commit}, diverged from {head}"),
            Standing::NoCommit | Standing::HeadUnreadable => format!(
                "read {commit}; {}",
                self.why
                    .as_deref()
                    .unwrap_or("the published head is unknown")
            ),
        };
        if !self.uncommitted.is_empty() {
            let shown: Vec<&str> = self
                .uncommitted
                .iter()
                .take(5)
                .map(String::as_str)
                .collect();
            let more = self.uncommitted.len().saturating_sub(shown.len());
            line.push_str(&format!(
                "; {} read path(s) differ from {commit}: {}{}",
                self.uncommitted.len(),
                shown.join(", "),
                if more > 0 {
                    format!(" and {more} more")
                } else {
                    String::new()
                }
            ));
        }
        if let Some(outside) = &self.outside {
            line.push_str(&format!(
                "; it reads {outside}, which is outside the checkout, so no commit here holds it"
            ));
        }
        line.push_str(" (as of the last fetch)");
        line
    }

    /// The refusal, with its cure, when the tree is not mintable.
    pub fn refusal(&self) -> String {
        // Each fault names its own cure; a tree off the head is cured first, since its
        // uncommitted paths are read against the wrong commit.
        let mut cures = Vec::new();
        if self.standing != Standing::AtHead {
            cures.push(
                "bring this checkout to the published head (brit fetch -r origin, then \
                 fast-forward), or run the projection from a checkout that is",
            );
        } else if !self.uncommitted.is_empty() {
            cures.push("land or discard the uncommitted edits first");
        }
        if self.outside.is_some() {
            cures.push("name a --recipes file inside --root, committed at the published head");
        }
        if cures.is_empty() {
            cures.push(
                "bring this checkout to the published head (brit fetch -r origin, then \
                 fast-forward), or run the projection from a checkout that is",
            );
        }
        let cure = cures.join(", and ");
        format!(
            "REFUSED: epr flow project {}. A minted intent has no withdrawal, so this tree mints \
             nothing. Cure: {cure}; `--dry-run` reads without minting; `--any-commit` mints from \
             this tree and the summary names the commit it read.",
            self.describe()
        )
    }
}

/// What a guarded projection did.
#[derive(Debug)]
pub enum Outcome {
    /// The tree may not mint and no override was given: nothing was derived or written.
    Refused(TreeRead),
    /// The projection ran (appending, or as a dry run); its summary names the tree it read.
    Ran(Box<super::project::ProjectSummary>),
}

/// `epr flow project` as the verb runs it: read the tree, refuse a tree that may not mint unless
/// this is a dry run or `any_commit` says to mint anyway, and name the commit read in the summary.
///
/// # Errors
///
/// When the recipes cannot be loaded or the projection itself fails.
pub fn guarded_project(
    root: &Path,
    recipes: &Path,
    published_refs: &[String],
    mint: super::project::Mint,
    any_commit: bool,
) -> super::FlowResult<Outcome> {
    let mut read_set = ReadSet::of(&Registry::load(recipes)?);
    let recipes_rel = within(root, recipes);
    if let Some(rel) = &recipes_rel {
        read_set = read_set.with_file(rel.clone());
    }
    let mut tree = read(root, published_refs, &read_set);
    match recipes_rel {
        // An ignored recipes file inside the root is in no commit either; `git status` does not
        // list it, so ask HEAD directly.
        Some(rel) if tree.commit.is_some() && !in_head(root, &rel) => {
            if !tree.uncommitted.contains(&rel) {
                tree.uncommitted.push(rel);
                tree.uncommitted.sort();
            }
        }
        Some(_) => {}
        None => tree.outside = Some(recipes.display().to_string()),
    }
    if !tree.mintable() && mint == super::project::Mint::Append && !any_commit {
        return Ok(Outcome::Refused(tree));
    }
    let mut summary = super::project::project_with(root, recipes, mint)?;
    summary.tree = Some(tree);
    Ok(Outcome::Ran(Box::new(summary)))
}

/// Whether `rel` names a file in the commit at `HEAD` under `root`.
fn in_head(root: &Path, rel: &str) -> bool {
    crate::git::command(root)
        .args(["cat-file", "-e", &format!("HEAD:./{rel}")])
        .status()
        .is_ok_and(|status| status.success())
}

/// `path` relative to `root`, `/`-separated, when it resolves (links followed) to a file under
/// `root`; `None` when it lies outside or either cannot be resolved.
fn within(root: &Path, path: &Path) -> Option<String> {
    let root = root.canonicalize().ok()?;
    let path = path.canonicalize().ok()?;
    let rel = path.strip_prefix(&root).ok()?;
    let parts: Option<Vec<&str>> = rel.components().map(|c| c.as_os_str().to_str()).collect();
    Some(parts?.join("/"))
}

/// Read the commit under `root` and compare it with the first of `published_refs` that names a
/// commit here. `read_set` decides which uncommitted paths count. Reads only: no fetch, no write.
pub fn read(root: &Path, published_refs: &[String], read_set: &ReadSet) -> TreeRead {
    let mut tree = TreeRead {
        commit: None,
        published_ref: None,
        published_head: None,
        standing: Standing::NoCommit,
        distance: None,
        uncommitted: Vec::new(),
        outside: None,
        why: None,
    };
    let commit = match rev_parse(root, "HEAD") {
        Ok(Some(commit)) => commit,
        Ok(None) => {
            tree.why = Some(format!("{} has no commit at HEAD", root.display()));
            return tree;
        }
        Err(why) => {
            tree.why = Some(format!("git could not read {}: {why}", root.display()));
            return tree;
        }
    };
    tree.commit = Some(commit.clone());
    tree.uncommitted = uncommitted(root, read_set);

    let mut head = None;
    for reference in published_refs {
        if let Ok(Some(sha)) = rev_parse(root, reference) {
            head = Some((reference.clone(), sha));
            break;
        }
    }
    let Some((reference, head)) = head else {
        tree.standing = Standing::HeadUnreadable;
        tree.why = Some(if published_refs.is_empty() {
            "the device declares no published remote-tracking ref (the epr tool's \
             source.publishedRef), so the published head is unknown"
                .to_owned()
        } else {
            format!(
                "{} has never been fetched here, so the published head is unknown",
                published_refs
                    .iter()
                    .map(|r| short_ref(r))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        });
        return tree;
    };
    tree.standing = if commit == head {
        Standing::AtHead
    } else if is_ancestor(root, &commit, &head) {
        tree.distance = count(root, &commit, &head);
        Standing::Behind
    } else if is_ancestor(root, &head, &commit) {
        tree.distance = count(root, &head, &commit);
        Standing::Ahead
    } else {
        Standing::Diverged
    };
    tree.published_ref = Some(reference);
    tree.published_head = Some(head);
    tree
}

/// The commit `revision` names here: `Ok(None)` when it names none, `Err` when git refused.
fn rev_parse(root: &Path, revision: &str) -> Result<Option<String>, String> {
    let output = crate::git::command(root)
        .args(["rev-parse", "--verify", "--quiet"])
        .arg(format!("{revision}^{{commit}}"))
        .output()
        .map_err(|e| format!("git: {e}"))?;
    match output.status.code() {
        Some(0) => Ok(Some(
            String::from_utf8_lossy(&output.stdout).trim().to_owned(),
        )),
        Some(1) => Ok(None),
        _ => Err(String::from_utf8_lossy(&output.stderr).trim().to_owned()),
    }
}

fn is_ancestor(root: &Path, ancestor: &str, descendant: &str) -> bool {
    crate::git::command(root)
        .args(["merge-base", "--is-ancestor", ancestor, descendant])
        .status()
        .is_ok_and(|status| status.success())
}

fn count(root: &Path, from: &str, to: &str) -> Option<u64> {
    let output = crate::git::command(root)
        .args(["rev-list", "--count", &format!("{from}..{to}")])
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().parse().ok())
        .flatten()
}

/// Read-set paths that differ from `HEAD`: modified, staged, deleted or untracked (not ignored).
/// When git cannot answer, nothing is listed: the commit comparison still stands.
fn uncommitted(root: &Path, read_set: &ReadSet) -> Vec<String> {
    let Ok(output) = crate::git::command(root)
        .args([
            "status",
            "--porcelain=v1",
            "-z",
            "--no-renames",
            "--untracked-files=all",
        ])
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut paths: Vec<String> = text
        .split('\0')
        .filter_map(|entry| entry.get(3..))
        .filter(|rel| read_set.reads(rel))
        .map(str::to_owned)
        .collect();
    paths.sort();
    paths.dedup();
    paths
}

fn short(sha: &str) -> &str {
    sha.get(..12).unwrap_or(sha)
}

/// `refs/remotes/origin/dev` → `origin/dev`.
fn short_ref(reference: &str) -> &str {
    reference.strip_prefix("refs/remotes/").unwrap_or(reference)
}

fn commits(distance: Option<u64>) -> String {
    match distance {
        Some(1) => "1 commit".to_owned(),
        Some(n) => format!("{n} commits"),
        None => "some commits".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const DEV: &str = "refs/remotes/origin/dev";

    fn git(root: &Path, args: &[&str]) -> String {
        let output = crate::process::build_command(
            "git",
            args,
            root,
            &[
                ("GIT_AUTHOR_NAME", "Fixture Author"),
                ("GIT_AUTHOR_EMAIL", "author@example.test"),
                ("GIT_COMMITTER_NAME", "Fixture Author"),
                ("GIT_COMMITTER_EMAIL", "author@example.test"),
            ],
        )
        .output()
        .expect("git runs");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout)
            .expect("git stdout is UTF-8")
            .trim()
            .to_owned()
    }

    fn commit(root: &Path, rel: &str, body: &str) -> String {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        fs::write(&path, body).expect("write");
        git(root, &["add", rel]);
        git(root, &["commit", "-q", "-m", rel]);
        git(root, &["rev-parse", "HEAD"])
    }

    fn plans() -> ReadSet {
        ReadSet {
            patterns: vec![glob::Pattern::new("plans/*.md").expect("glob")],
            files: Vec::new(),
        }
    }

    fn refs() -> Vec<String> {
        vec![DEV.to_owned()]
    }

    #[test]
    fn a_tree_at_the_published_head_is_mintable_and_names_its_commit() {
        let repo = tempfile::tempdir().expect("repo");
        git(repo.path(), &["init", "-q"]);
        let head = commit(repo.path(), "plans/a.md", "- [ ] one\n");
        git(repo.path(), &["update-ref", DEV, &head]);

        let tree = read(repo.path(), &refs(), &plans());
        assert_eq!(tree.standing, Standing::AtHead);
        assert!(tree.mintable(), "{tree:?}");
        assert_eq!(tree.commit.as_deref(), Some(head.as_str()));
        assert_eq!(tree.published_head.as_deref(), Some(head.as_str()));
        assert!(tree.describe().contains(&head[..12]), "{}", tree.describe());
    }

    #[test]
    fn a_tree_behind_the_published_head_refuses_and_names_both_commits() {
        let repo = tempfile::tempdir().expect("repo");
        git(repo.path(), &["init", "-q"]);
        let old = commit(repo.path(), "plans/a.md", "- [ ] one\n");
        commit(repo.path(), "plans/b.md", "- [ ] two\n");
        let head = commit(repo.path(), "plans/c.md", "- [ ] three\n");
        git(repo.path(), &["update-ref", DEV, &head]);
        git(repo.path(), &["checkout", "-q", "--detach", &old]);

        let tree = read(repo.path(), &refs(), &plans());
        assert_eq!(tree.standing, Standing::Behind);
        assert_eq!(tree.distance, Some(2));
        assert!(!tree.mintable());
        let refusal = tree.refusal();
        assert!(refusal.contains(&old[..12]), "{refusal}");
        assert!(refusal.contains(&head[..12]), "{refusal}");
        assert!(refusal.contains("2 commits behind origin/dev"), "{refusal}");
        assert!(refusal.contains("--dry-run"), "{refusal}");
    }

    #[test]
    fn a_tree_ahead_of_the_published_head_refuses_as_not_landed() {
        let repo = tempfile::tempdir().expect("repo");
        git(repo.path(), &["init", "-q"]);
        let head = commit(repo.path(), "plans/a.md", "- [ ] one\n");
        git(repo.path(), &["update-ref", DEV, &head]);
        commit(repo.path(), "plans/b.md", "- [ ] unlanded\n");

        let tree = read(repo.path(), &refs(), &plans());
        assert_eq!(tree.standing, Standing::Ahead);
        assert!(!tree.mintable());
        assert!(tree.refusal().contains("not landed"), "{}", tree.refusal());
    }

    #[test]
    fn an_unreadable_published_head_refuses_and_still_names_the_commit_read() {
        let repo = tempfile::tempdir().expect("repo");
        git(repo.path(), &["init", "-q"]);
        let head = commit(repo.path(), "plans/a.md", "- [ ] one\n");

        let never_fetched = read(repo.path(), &refs(), &plans());
        assert_eq!(never_fetched.standing, Standing::HeadUnreadable);
        assert!(!never_fetched.mintable());
        let refusal = never_fetched.refusal();
        assert!(refusal.contains(&head[..12]), "{refusal}");
        assert!(refusal.contains("never been fetched"), "{refusal}");

        let undeclared = read(repo.path(), &[], &plans());
        assert_eq!(undeclared.standing, Standing::HeadUnreadable);
        assert!(undeclared.refusal().contains("declares no published"));
    }

    #[test]
    fn a_root_with_no_commit_refuses() {
        let repo = tempfile::tempdir().expect("repo");
        git(repo.path(), &["init", "-q"]);
        let tree = read(repo.path(), &refs(), &plans());
        assert_eq!(tree.standing, Standing::NoCommit);
        assert_eq!(tree.commit, None);
        assert!(!tree.mintable());
    }

    #[test]
    fn only_uncommitted_paths_the_projector_reads_refuse_a_tree_at_head() {
        let repo = tempfile::tempdir().expect("repo");
        git(repo.path(), &["init", "-q"]);
        commit(repo.path(), "notes/ledger.jsonl", "{}\n");
        let head = commit(repo.path(), "plans/a.md", "- [ ] one\n");
        git(repo.path(), &["update-ref", DEV, &head]);

        // An edit the projector never reads leaves the tree mintable.
        fs::write(repo.path().join("notes/ledger.jsonl"), "{}\n{}\n").expect("edit");
        assert!(read(repo.path(), &refs(), &plans()).mintable());

        // An uncommitted plan, and an edited one, would mint from bytes dev does not hold.
        fs::write(repo.path().join("plans/new.md"), "- [ ] new\n").expect("new plan");
        fs::write(repo.path().join("plans/a.md"), "- [ ] edited\n").expect("edit plan");
        let tree = read(repo.path(), &refs(), &plans());
        assert_eq!(tree.standing, Standing::AtHead);
        assert_eq!(tree.uncommitted, ["plans/a.md", "plans/new.md"]);
        assert!(!tree.mintable());
        let refusal = tree.refusal();
        assert!(refusal.contains("2 read path(s) differ"), "{refusal}");
        assert!(refusal.contains("uncommitted edits"), "{refusal}");
    }

    /// A repository the projector can mint from: one recipe over `plans/*.md` and `*.feature`.
    fn projectable(root: &Path) -> std::path::PathBuf {
        git(root, &["init", "-q"]);
        let recipes = "version: 1\nrecipes:\n  - id: fixture\n    version: 1\n    \
                       description: Flow-root fixture\n    stages:\n      - name: plan\n        \
                       artifactKind: doc:plan\n        paths: ['plans/*.md']\n      - name: \
                       scenario\n        artifactKind: a2o:feature\n        paths: ['*.feature']\n    \
                       edges: []\n";
        commit(
            root,
            ".epr-meta/repository.yaml",
            "version: 1\nagent: repo:fixture/flow-root\n",
        );
        commit(root, "recipes.yaml", recipes);
        commit(
            root,
            "work.feature",
            "Feature: Work\n  Scenario: Delivery\n    Then the habit holds\n",
        );
        root.join("recipes.yaml")
    }

    fn log(root: &Path) -> std::path::PathBuf {
        root.join(".eprfs/status/flows.jsonl")
    }

    #[test]
    fn the_verb_mints_at_the_published_head_and_names_the_commit() {
        use crate::flow::project::Mint;
        let repo = tempfile::tempdir().expect("repo");
        let recipes = projectable(repo.path());
        let head = git(repo.path(), &["rev-parse", "HEAD"]);
        git(repo.path(), &["update-ref", DEV, &head]);

        let Outcome::Ran(summary) =
            guarded_project(repo.path(), &recipes, &refs(), Mint::Append, false).expect("runs")
        else {
            panic!("a tree at the published head mints");
        };
        assert!(!summary.dry_run);
        let tree = summary.tree.as_ref().expect("the run names its tree");
        assert_eq!(tree.commit.as_deref(), Some(head.as_str()));
        let json = serde_json::to_value(&*summary).expect("json");
        assert_eq!(json["tree"]["commit"], head.as_str());
        assert_eq!(json["tree"]["standing"], "at-head");
        assert!(summary.counts.values().any(|c| c.new > 0), "{summary:?}");
        assert!(log(repo.path()).is_file());
    }

    #[test]
    fn the_verb_refuses_behind_the_head_and_a_dry_run_names_the_commit_without_writing() {
        use crate::flow::project::Mint;
        let repo = tempfile::tempdir().expect("repo");
        let recipes = projectable(repo.path());
        let old = git(repo.path(), &["rev-parse", "HEAD"]);
        let head = commit(repo.path(), "plans/withdrawn-later.md", "- [ ] one\n");
        git(repo.path(), &["update-ref", DEV, &head]);
        git(repo.path(), &["checkout", "-q", "--detach", &old]);

        let Outcome::Refused(tree) =
            guarded_project(repo.path(), &recipes, &refs(), Mint::Append, false).expect("reads")
        else {
            panic!("a tree behind the published head refuses");
        };
        assert_eq!(tree.standing, Standing::Behind);
        assert!(!log(repo.path()).exists(), "a refusal writes nothing");

        let Outcome::Ran(dry) =
            guarded_project(repo.path(), &recipes, &refs(), Mint::DryRun, false).expect("runs")
        else {
            panic!("a dry run reads any tree");
        };
        assert!(dry.dry_run);
        let tree = dry.tree.as_ref().expect("the dry run names its tree");
        assert_eq!(tree.commit.as_deref(), Some(old.as_str()));
        assert_eq!(tree.published_head.as_deref(), Some(head.as_str()));
        assert!(dry.counts.values().any(|c| c.new > 0), "{dry:?}");
        assert!(!log(repo.path()).exists(), "a dry run appends nothing");
        assert!(!repo.path().join(".eprfs/status/labels.json").exists());

        // Told to, it mints from the stale tree, and the summary says which commit that was.
        let Outcome::Ran(forced) =
            guarded_project(repo.path(), &recipes, &refs(), Mint::Append, true).expect("runs")
        else {
            panic!("--any-commit mints");
        };
        assert_eq!(
            forced.tree.as_ref().and_then(|t| t.commit.as_deref()),
            Some(old.as_str())
        );
        assert!(log(repo.path()).is_file());
    }

    #[test]
    fn the_verb_refuses_when_the_published_head_is_unreadable() {
        use crate::flow::project::Mint;
        let repo = tempfile::tempdir().expect("repo");
        let recipes = projectable(repo.path());
        let outcome =
            guarded_project(repo.path(), &recipes, &refs(), Mint::Append, false).expect("reads");
        assert!(
            matches!(&outcome, Outcome::Refused(tree) if tree.standing == Standing::HeadUnreadable),
            "{outcome:?}"
        );
        assert!(!log(repo.path()).exists());
    }

    /// An uncommitted edit to `rel` at the published head refuses and names it; restored, the
    /// tree mints.
    fn an_uncommitted_edit_refuses_at_head(rel: &str) {
        use crate::flow::project::Mint;
        let repo = tempfile::tempdir().expect("repo");
        let recipes = projectable(repo.path());
        let head = git(repo.path(), &["rev-parse", "HEAD"]);
        git(repo.path(), &["update-ref", DEV, &head]);

        let path = repo.path().join(rel);
        let committed = fs::read_to_string(&path).expect("read");
        fs::write(&path, format!("{committed}# edited, not committed\n")).expect("edit");
        let Outcome::Refused(tree) =
            guarded_project(repo.path(), &recipes, &refs(), Mint::Append, false).expect("reads")
        else {
            panic!("an uncommitted {rel} mints from bytes the published head does not hold");
        };
        assert_eq!(tree.standing, Standing::AtHead);
        assert_eq!(tree.uncommitted, [rel], "{tree:?}");
        assert!(tree.refusal().contains(rel), "{}", tree.refusal());
        assert!(!log(repo.path()).exists(), "a refusal writes nothing");

        fs::write(&path, committed).expect("restore");
        let Outcome::Ran(_) =
            guarded_project(repo.path(), &recipes, &refs(), Mint::Append, false).expect("runs")
        else {
            panic!("restored, the tree at the head mints");
        };
    }

    /// Review of Flow-root-head, finding 1: the projector reads the recipes file, so an
    /// uncommitted edit to it refuses a tree at the head.
    #[test]
    fn an_uncommitted_recipes_file_refuses_a_tree_at_head() {
        an_uncommitted_edit_refuses_at_head("recipes.yaml");
    }

    /// Review of Flow-root-head, finding 1: the projector reads the repository declaration (the
    /// agent every minted record is scoped by), so an uncommitted edit to it refuses too.
    #[test]
    fn an_uncommitted_repository_declaration_refuses_a_tree_at_head() {
        an_uncommitted_edit_refuses_at_head(".epr-meta/repository.yaml");
    }

    /// A recipes file inside the root that git ignores is in no commit either, and `git status`
    /// does not list it: it refuses as an uncommitted read path.
    #[test]
    fn an_ignored_recipes_file_inside_the_root_refuses() {
        use crate::flow::project::Mint;
        let repo = tempfile::tempdir().expect("repo");
        let recipes = projectable(repo.path());
        commit(repo.path(), ".gitignore", "local-recipes.yaml\n");
        let head = git(repo.path(), &["rev-parse", "HEAD"]);
        git(repo.path(), &["update-ref", DEV, &head]);
        let ignored = repo.path().join("local-recipes.yaml");
        fs::copy(&recipes, &ignored).expect("copy");

        let Outcome::Refused(tree) =
            guarded_project(repo.path(), &ignored, &refs(), Mint::Append, false).expect("reads")
        else {
            panic!("an ignored recipes file mints from bytes no commit holds");
        };
        assert_eq!(tree.uncommitted, ["local-recipes.yaml"], "{tree:?}");
        assert!(!log(repo.path()).exists(), "a refusal writes nothing");
    }

    /// Review of Flow-root-head, finding 1: a `--recipes` file outside `--root` is held by no
    /// commit here, so it refuses and names its path; `--any-commit` and a dry run still read it.
    #[test]
    fn a_recipes_file_outside_the_root_refuses_and_names_its_path() {
        use crate::flow::project::Mint;
        let repo = tempfile::tempdir().expect("repo");
        let recipes = projectable(repo.path());
        let head = git(repo.path(), &["rev-parse", "HEAD"]);
        git(repo.path(), &["update-ref", DEV, &head]);
        let elsewhere = tempfile::tempdir().expect("elsewhere");
        let outside = elsewhere.path().join("recipes.yaml");
        fs::copy(&recipes, &outside).expect("copy");

        let Outcome::Refused(tree) =
            guarded_project(repo.path(), &outside, &refs(), Mint::Append, false).expect("reads")
        else {
            panic!("recipes outside the root mint from bytes no commit here holds");
        };
        let refusal = tree.refusal();
        assert!(
            refusal.contains(&outside.display().to_string()),
            "{refusal}"
        );
        assert!(refusal.contains("--any-commit"), "{refusal}");
        assert!(!log(repo.path()).exists(), "a refusal writes nothing");

        let Outcome::Ran(dry) =
            guarded_project(repo.path(), &outside, &refs(), Mint::DryRun, false).expect("runs")
        else {
            panic!("a dry run reads any recipes");
        };
        assert!(dry.dry_run);
        let Outcome::Ran(_) =
            guarded_project(repo.path(), &outside, &refs(), Mint::Append, true).expect("runs")
        else {
            panic!("--any-commit mints");
        };
        assert!(log(repo.path()).is_file());
    }

    /// Review of Flow-root-retire, M3: recipes outside the root and an uncommitted read path at
    /// once each need their own cure, and the refusal names both.
    #[test]
    fn recipes_outside_the_root_and_an_uncommitted_edit_name_both_cures() {
        use crate::flow::project::Mint;
        let repo = tempfile::tempdir().expect("repo");
        let recipes = projectable(repo.path());
        let head = git(repo.path(), &["rev-parse", "HEAD"]);
        git(repo.path(), &["update-ref", DEV, &head]);
        let elsewhere = tempfile::tempdir().expect("elsewhere");
        let outside = elsewhere.path().join("recipes.yaml");
        fs::copy(&recipes, &outside).expect("copy");
        let declaration = repo.path().join(".epr-meta/repository.yaml");
        let committed = fs::read_to_string(&declaration).expect("read");
        fs::write(
            &declaration,
            format!("{committed}# edited, not committed\n"),
        )
        .expect("edit");

        let Outcome::Refused(tree) =
            guarded_project(repo.path(), &outside, &refs(), Mint::Append, false).expect("reads")
        else {
            panic!("both faults mint");
        };
        let refusal = tree.refusal();
        assert!(
            refusal.contains("name a --recipes file inside --root"),
            "{refusal}"
        );
        assert!(
            refusal.contains("land or discard the uncommitted edits"),
            "{refusal}"
        );
    }

    #[test]
    fn the_read_set_covers_habits_stations_and_backlog() {
        let set = plans();
        assert!(set.reads("plans/a.md"));
        assert!(!set.reads("plans/held/a.md"));
        assert!(set.reads("genesis/orchestrator/.epr-meta/x.habit.md"));
        assert!(set.reads(".epr-meta/x.stations.md"));
        assert!(set.reads(".epr-meta/habits-covenant.md"));
        assert!(set.reads("genesis/data/timeline/backlog/row.md"));
        assert!(!set.reads("genesis/data/timeline/backlogs.md"));
        assert!(!set.reads(".claude/data/ci-findings.jsonl"));
    }
}
