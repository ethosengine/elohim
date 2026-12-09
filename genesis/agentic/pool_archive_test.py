"""Pool cleanup archives a worktree's flow store before it removes the worktree.

Station-identity design §7.1 ("Archiving at removal") and §11 ("Other stores and archiving"):
pool-lib.sh steward_worktree renames a cleaned worktree to a tombstone, renames its
`.eprfs/status/` into the main checkout's `.eprfs/status/retired/<worktree>-<time>/`, copies the
report and evidence files its records name into the archive's `files/`, then deletes the tombstone
and prunes the registration. Every pass also archives an orphan store recreated at a removed path.
`bin/worktree-retire` runs the same archiving for one linked worktree anywhere else (`.worktrees/`,
a hand prune) and refuses the main checkout, an unregistered path, tracked changes and a tree a
running process works in. Scratch repositories only; nothing here reads a real store.

Run: python3 -m unittest genesis.agentic.pool_archive_test
"""
import base64
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
POOL_LIB = HERE / 'bin' / 'pool-lib.sh'
RETIRE = HERE / 'bin' / 'worktree-retire'
REPORT = '---\ngap: h/A\n---\n# Report\n\nDone, with evidence.\n'


def body_cid(text):
    # The CID `epr flow fulfill` records as `evidence:` (flow/mod.rs body_cid): the body after the
    # frontmatter, trimmed, as a raw sha2-256 CIDv1.
    body = text.split('\n---\n', 1)[1] if text.startswith('---\n') else text
    digest = hashlib.sha256(body.strip().encode()).digest()
    return 'b' + base64.b32encode(bytes([1, 0x55, 0x12, 0x20]) + digest).decode().lower().rstrip('=')


def row(slots, fulfills=False):
    record = {'kind': 'event', 'action': 'produce', 'classifiedAs': slots, 'fulfills': [[1]] if fulfills else []}
    return json.dumps({'cid': 'bafyfixture', 'record': record}) + '\n'


class ScratchRepo(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.main = self.root / 'main'
        self.worktrees = self.main / '.claude' / 'worktrees'
        self.env = {k: v for k, v in os.environ.items() if not k.startswith('GIT_')}
        self.env.update({
            'CARGO_TARGET_POOL_ROOT': str(self.root / 'pool'), 'POOL_HOST_DEFAULT': str(self.root / 'none'),
            'POOL_PARENT_REPO': str(self.main), 'POOL_WORKTREES_DIR': str(self.worktrees),
            'GIT_CONFIG_GLOBAL': os.devnull, 'GIT_CONFIG_NOSYSTEM': '1', 'EPR_BIN': '/nonexistent',
        })
        (self.root / 'pool').mkdir()
        self.main.mkdir()
        self.git(self.main, 'init', '-q', '-b', 'dev')
        (self.main / '.gitignore').write_text('.eprfs/\n.claude/\nlocal-dev/\ngenesis/a2o/reports/\n')
        self.git(self.main, 'add', '.gitignore')
        self.git(self.main, '-c', 'user.name=t', '-c', 'user.email=t@example.invalid', 'commit', '-q', '-m', 'root')
        self.worktrees.mkdir(parents=True)
        self.wt = self.worktrees / 'agent-one'
        # A branch at dev's tip is merged into dev: cleanup classifies the worktree `cleaned`.
        self.git(self.main, 'worktree', 'add', '-q', '-b', 'feat/one', str(self.wt))
        self.store = self.wt / '.eprfs' / 'status'
        self.store.mkdir(parents=True)
        (self.store / 'flows.jsonl').write_text(row(['report:DONE', 'h/A', f'evidence:{body_cid(REPORT)}'], fulfills=True))
        (self.wt / 'local-dev').mkdir()
        (self.wt / 'local-dev' / 'a-report.md').write_text(REPORT)

    def git(self, cwd, *args):
        return subprocess.run(['git', '-C', str(cwd), *args], env=self.env, check=True,
                              capture_output=True, text=True).stdout.strip()

    def archives(self):
        retired = self.main / '.eprfs' / 'status' / 'retired'
        return sorted(retired.iterdir()) if retired.is_dir() else []

    def plant_records(self, wt):
        # Campaign records in ignored folders: the durable homes CLAUDE.md names.
        records = {
            'genesis/local-dev/campaign/journal.md': 'journal\n',
            'app/sub/local-dev/notes.txt': 'notes\n',
            'genesis/a2o/reports/recovery/receipt.json': '{"ok": true}\n',
        }
        for rel, body in records.items():
            (wt / rel).parent.mkdir(parents=True, exist_ok=True)
            (wt / rel).write_text(body)
        return records

    def drop_store(self, wt):
        shutil.rmtree(wt / '.eprfs')


class PoolArchiveTest(ScratchRepo):
    def steward(self, prelude=''):
        out = subprocess.run(['bash', '-c', f'source "$1" && {prelude}\nsteward_all_worktrees 0', '_', str(POOL_LIB)],
                             env=self.env, capture_output=True, text=True, timeout=60)
        self.assertEqual(out.returncode, 0, out.stderr)
        return [line.split('\t') for line in out.stdout.splitlines()], out.stderr

    def registered(self):
        return str(self.wt) in self.git(self.main, 'worktree', 'list', '--porcelain')

    def test_removal_archives_the_store_and_copies_the_report_its_fulfilment_names(self):
        rows, _ = self.steward()
        self.assertIn(['cleaned', 'removed', str(self.wt), 'feat/one'], rows)
        self.assertFalse(self.wt.exists())
        self.assertFalse(self.registered(), 'the registration is pruned')
        self.assertEqual(list(self.worktrees.glob('.*tombstone*')), [], 'the tombstone is deleted')
        [archive] = self.archives()
        self.assertTrue(archive.name.startswith('agent-one-'), archive.name)
        self.assertIn('evidence:', (archive / 'flows.jsonl').read_text())
        self.assertEqual((archive / 'files' / 'local-dev' / 'a-report.md').read_text(), REPORT)

    def test_a_report_path_slot_is_copied_by_its_path(self):
        (self.wt / 'local-dev' / 'review.md').write_text('review body\n')
        with open(self.store / 'flows.jsonl', 'a') as flows:
            flows.write(row(['run:ruling', 'purpose:acceptance', 'report-path:local-dev/review.md', 'report-cid:bafkreinone']))
            flows.write('{"cid": "bafytorn", "record": {"kind": "ev')  # a torn last line is skipped
        self.steward()
        [archive] = self.archives()
        self.assertEqual((archive / 'files' / 'local-dev' / 'review.md').read_text(), 'review body\n')

    def test_a_failed_rename_to_the_tombstone_changes_nothing_and_leaves_the_worktree(self):
        prelude = f'pool_rename() {{ [ "$1" = "{self.wt}" ] && return 1; mv -n -T -- "$1" "$2"; }}'
        rows, err = self.steward(prelude)
        self.assertIn(['cleaned', 'left', str(self.wt), 'feat/one'], rows)
        self.assertIn('step 1', err)
        self.assertTrue((self.store / 'flows.jsonl').is_file())
        self.assertTrue(self.registered())
        self.assertEqual(self.archives(), [])

    def test_a_failed_store_rename_keeps_the_tombstone_whole_and_reports_it_every_pass(self):
        prelude = 'pool_rename() { case "$1" in */.eprfs/status) return 1 ;; esac; mv -n -T -- "$1" "$2"; }'
        rows, err = self.steward(prelude)
        self.assertIn(['cleaned', 'tombstone', str(self.wt), 'feat/one'], rows)
        self.assertIn('step 2', err)
        [tomb] = list(self.worktrees.glob('.agent-one.tombstone-*'))
        self.assertTrue((tomb / '.eprfs' / 'status' / 'flows.jsonl').is_file(), 'the store stays in the tombstone')
        self.assertTrue((tomb / 'local-dev' / 'a-report.md').is_file())
        self.assertEqual(self.archives(), [])
        rows, _ = self.steward()
        self.assertIn(['tombstone', 'left', str(tomb), '-'], rows)

    def test_an_append_batch_opened_before_the_rename_lands_in_the_archive(self):
        with open(self.store / 'flows.jsonl', 'a') as batch:
            self.steward()
            batch.write(row(['run:verdict', 'h/A', 'reason:late']))
        [archive] = self.archives()
        self.assertIn('reason:late', (archive / 'flows.jsonl').read_text())
        self.assertFalse(self.wt.exists(), 'the late batch did not recreate the old path')

    def test_a_store_recreated_at_the_old_path_is_archived_on_the_next_pass(self):
        self.steward()
        orphan = self.wt / '.eprfs' / 'status'
        orphan.mkdir(parents=True)  # a batch that reopened the old path after step 1
        (orphan / 'flows.jsonl').write_text(row(['run:verdict', 'h/A', 'reason:orphan']))
        rows, _ = self.steward()
        archived = [r for r in rows if r[0] == 'orphan-store']
        self.assertEqual([r[1] for r in archived], ['archived'], rows)
        self.assertFalse(orphan.exists())
        self.assertEqual(len(self.archives()), 2)
        self.assertTrue(any('reason:orphan' in (a / 'flows.jsonl').read_text() for a in self.archives()))

    def test_a_worktree_with_no_store_is_removed_as_before(self):
        self.drop_store(self.wt)
        shutil.rmtree(self.wt / 'local-dev')  # and no record folder
        rows, _ = self.steward()
        self.assertIn(['cleaned', 'removed', str(self.wt), 'feat/one'], rows)
        self.assertFalse(self.wt.exists())
        self.assertEqual(self.archives(), [])

    def test_record_folders_are_kept_in_the_archive(self):
        records = self.plant_records(self.wt)
        rows, err = self.steward()
        self.assertIn(['cleaned', 'removed', str(self.wt), 'feat/one'], rows, err)
        [archive] = self.archives()
        for rel, body in records.items():
            self.assertEqual((archive / 'kept' / rel).read_text(), body, rel)
        self.assertEqual((archive / 'kept' / 'local-dev' / 'a-report.md').read_text(), REPORT)
        self.assertIn('evidence:', (archive / 'flows.jsonl').read_text())

    def test_record_folders_of_a_worktree_with_no_store_are_archived_too(self):
        self.drop_store(self.wt)
        records = self.plant_records(self.wt)
        rows, err = self.steward()
        self.assertIn(['cleaned', 'removed', str(self.wt), 'feat/one'], rows, err)
        self.assertFalse(self.wt.exists())
        [archive] = self.archives()
        for rel, body in records.items():
            self.assertEqual((archive / 'kept' / rel).read_text(), body, rel)

    def test_a_failed_record_copy_changes_nothing(self):
        self.plant_records(self.wt)
        rows, err = self.steward('cp() { return 1; }')
        self.assertIn(['cleaned', 'left', str(self.wt), 'feat/one'], rows)
        self.assertIn('kept', err)
        self.assertTrue((self.store / 'flows.jsonl').is_file())
        self.assertTrue((self.wt / 'genesis' / 'local-dev' / 'campaign' / 'journal.md').is_file())
        self.assertTrue(self.registered())
        self.assertEqual(self.archives(), [])

    def test_the_orphan_pass_is_skipped_when_the_worktree_list_cannot_be_read(self):
        # After a workspace restart git refuses the repository as dubious ownership: `worktree list`
        # and `rev-parse --show-toplevel` fail, so every live worktree reads as unregistered.
        dubious = ('git() { case " $* " in *" worktree list "*|*" --show-toplevel "*) '
                   'echo "fatal: detected dubious ownership" >&2; return 128 ;; esac; command git "$@"; }')
        rows, _ = self.steward(dubious)
        self.assertTrue((self.store / 'flows.jsonl').is_file(), 'a live worktree keeps its store')
        self.assertTrue(self.registered())
        self.assertEqual(self.archives(), [])
        skipped = [r for r in rows if r[0] == 'orphan-store']
        self.assertEqual([r[1] for r in skipped], ['skipped'], rows)

    def test_the_orphan_pass_never_archives_a_directory_with_a_git_entry(self):
        stray = self.worktrees / 'half-gone'
        (stray / '.eprfs' / 'status').mkdir(parents=True)
        (stray / '.eprfs' / 'status' / 'flows.jsonl').write_text(row(['run:verdict', 'h/A', 'reason:x']))
        (stray / '.git').write_text('gitdir: /nonexistent/worktrees/half-gone\n')
        rows, _ = self.steward()
        self.assertIn(['orphan-store', 'left', str(stray), 'it has a .git entry'], rows)
        self.assertTrue((stray / '.eprfs' / 'status' / 'flows.jsonl').is_file())
        self.assertFalse(any('reason:x' in (a / 'flows.jsonl').read_text()
                             for a in self.archives() if (a / 'flows.jsonl').is_file()))

    def test_a_dry_run_moves_nothing(self):
        out = subprocess.run(['bash', '-c', 'source "$1" && steward_all_worktrees 1', '_', str(POOL_LIB)],
                             env=self.env, capture_output=True, text=True, timeout=60)
        self.assertEqual(out.returncode, 0, out.stderr)
        self.assertTrue((self.store / 'flows.jsonl').is_file())
        self.assertEqual(self.archives(), [])


class WorktreeRetireTest(ScratchRepo):
    """worktree-retire: the archiving path for a linked worktree outside the pool's directory."""

    def setUp(self):
        super().setUp()
        self.wt = self.main / '.worktrees' / 'landing-two'
        self.git(self.main, 'worktree', 'add', '-q', '-b', 'feat/two', str(self.wt))
        self.store = self.wt / '.eprfs' / 'status'
        self.store.mkdir(parents=True)
        (self.store / 'flows.jsonl').write_text(row(['report:DONE', 'h/A', f'evidence:{body_cid(REPORT)}'], fulfills=True))
        (self.wt / 'local-dev').mkdir()
        (self.wt / 'local-dev' / 'a-report.md').write_text(REPORT)

    def retire(self, path, *flags):
        return subprocess.run([str(RETIRE), str(path), *flags], env=self.env, capture_output=True, text=True, timeout=60)

    def registered(self, path=None):
        return str(path or self.wt) in self.git(self.main, 'worktree', 'list', '--porcelain')

    def assert_untouched(self):
        self.assertTrue((self.store / 'flows.jsonl').is_file())
        self.assertTrue(self.registered())
        self.assertEqual(self.archives(), [])
        self.assertEqual(list(self.wt.parent.glob('.*tombstone*')), [])

    def test_retire_archives_the_store_copies_the_report_and_removes_the_worktree(self):
        out = self.retire(self.wt)
        self.assertEqual(out.returncode, 0, out.stdout + out.stderr)
        [archive] = self.archives()
        self.assertEqual(out.stdout.strip(), f'retired {self.wt} archive={archive}')
        self.assertTrue(archive.name.startswith('landing-two-'), archive.name)
        self.assertIn('evidence:', (archive / 'flows.jsonl').read_text())
        self.assertEqual((archive / 'files' / 'local-dev' / 'a-report.md').read_text(), REPORT)
        self.assertFalse(self.wt.exists())
        self.assertFalse(self.registered(), 'the registration is pruned')
        self.assertEqual(list(self.wt.parent.glob('.*tombstone*')), [])

    def test_a_dry_run_names_the_archive_and_moves_nothing(self):
        out = self.retire(self.wt, '--dry-run')
        self.assertEqual(out.returncode, 0, out.stdout + out.stderr)
        self.assertRegex(out.stdout.strip(), rf'^would-retire {self.wt} archive={self.main}/\.eprfs/status/retired/landing-two-\d{{8}}T\d{{6}}Z kept=1$')
        self.assert_untouched()

    def test_the_main_checkout_is_refused(self):
        out = self.retire(self.main)
        self.assertEqual(out.returncode, 1)
        self.assertIn('main checkout', out.stdout)
        self.assertTrue(self.main.is_dir())

    def test_a_path_that_is_not_a_registered_worktree_is_refused(self):
        stray = self.main / '.worktrees' / 'stray'
        (stray / '.eprfs' / 'status').mkdir(parents=True)
        for path in (stray, self.wt / 'local-dev'):
            out = self.retire(path)
            self.assertEqual(out.returncode, 1, out.stdout)
            self.assertIn('refused', out.stdout)
        self.assertTrue((stray / '.eprfs' / 'status').is_dir())
        other = self.root / 'other'
        other.mkdir()
        self.git(other, 'init', '-q', '-b', 'dev')
        out = self.retire(other)
        self.assertEqual(out.returncode, 1)
        self.assertIn('not a worktree of this repository', out.stdout)
        self.assert_untouched()

    def test_a_locked_worktree_is_refused(self):
        self.git(self.main, 'worktree', 'lock', str(self.wt))
        out = self.retire(self.wt)
        self.assertEqual(out.returncode, 1)
        self.assertIn('locked', out.stdout)
        self.assertTrue((self.store / 'flows.jsonl').is_file())

    def test_tracked_changes_are_refused_staged_or_not(self):
        (self.wt / '.gitignore').write_text('changed\n')
        out = self.retire(self.wt)
        self.assertEqual(out.returncode, 1)
        self.assertIn('tracked changes', out.stdout)
        self.assertIn('.gitignore', out.stdout)
        self.git(self.wt, 'add', '.gitignore')
        out = self.retire(self.wt)
        self.assertEqual(out.returncode, 1)
        self.assertIn('tracked changes', out.stdout)
        self.assert_untouched()
        self.assertEqual((self.wt / '.gitignore').read_text(), 'changed\n')

    def test_untracked_files_that_are_not_ignored_are_refused(self):
        (self.wt / 'new-work.rs').write_text('fn main() {}\n')
        out = self.retire(self.wt)
        self.assertEqual(out.returncode, 1)
        self.assertIn('untracked files that are not ignored', out.stdout)
        self.assertIn('new-work.rs', out.stdout)
        self.assert_untouched()
        self.assertTrue((self.wt / 'new-work.rs').is_file())

    def test_a_detached_head_no_ref_holds_is_refused_and_one_a_branch_holds_is_not(self):
        self.git(self.wt, 'checkout', '-q', '--detach')
        self.git(self.wt, '-c', 'user.name=t', '-c', 'user.email=t@example.invalid',
                 'commit', '-q', '--allow-empty', '-m', 'only here')
        out = self.retire(self.wt, '--dry-run')
        self.assertEqual(out.returncode, 1)
        self.assertIn('detached', out.stdout)
        self.git(self.wt, 'checkout', '-q', '--detach', 'feat/two')
        out = self.retire(self.wt, '--dry-run')
        self.assertEqual(out.returncode, 0, out.stdout)
        self.assert_untouched()

    def test_a_running_process_inside_the_worktree_is_refused(self):
        holder = subprocess.Popen(['sleep', '30'], cwd=self.wt / 'local-dev')
        self.addCleanup(holder.wait)
        self.addCleanup(holder.kill)
        out = self.retire(self.wt)
        self.assertEqual(out.returncode, 1)
        self.assertIn('running process', out.stdout)
        self.assertIn(str(holder.pid), out.stdout)
        self.assert_untouched()

    def test_a_store_on_another_filesystem_is_refused_before_the_tombstone(self):
        shm = Path('/dev/shm')
        if not shm.is_dir() or os.stat(shm).st_dev == os.stat(self.main).st_dev:
            self.skipTest('no second filesystem to place a worktree on')
        far_root = Path(tempfile.mkdtemp(dir=shm))
        self.addCleanup(lambda: subprocess.run(['rm', '-rf', str(far_root)]))
        far = far_root / 'far'
        self.git(self.main, 'worktree', 'add', '-q', '-b', 'feat/far', str(far))
        (far / '.eprfs' / 'status').mkdir(parents=True)
        (far / '.eprfs' / 'status' / 'flows.jsonl').write_text(row(['run:verdict', 'h/A', 'reason:far']))
        out = self.retire(far)
        self.assertEqual(out.returncode, 1, out.stdout + out.stderr)
        self.assertIn('another filesystem', out.stdout)
        self.assertTrue((far / '.eprfs' / 'status' / 'flows.jsonl').is_file())
        self.assertEqual(list(far_root.glob('.*tombstone*')), [])
        self.assertTrue(self.registered(far))

    def test_retire_keeps_record_folders_with_or_without_a_store(self):
        records = self.plant_records(self.wt)
        out = self.retire(self.wt)
        self.assertEqual(out.returncode, 0, out.stdout + out.stderr)
        [archive] = self.archives()
        for rel, body in records.items():
            self.assertEqual((archive / 'kept' / rel).read_text(), body, rel)
        other = self.main / '.worktrees' / 'no-store'
        self.git(self.main, 'worktree', 'add', '-q', '-b', 'feat/three', str(other))
        self.plant_records(other)
        out = self.retire(other)
        self.assertEqual(out.returncode, 0, out.stdout + out.stderr)
        self.assertFalse(other.exists())
        kept = [a for a in self.archives() if a.name.startswith('no-store-')]
        self.assertEqual(len(kept), 1, self.archives())
        self.assertEqual(out.stdout.strip(), f'retired {other} archive={kept[0]}')
        self.assertEqual((kept[0] / 'kept' / 'genesis' / 'local-dev' / 'campaign' / 'journal.md').read_text(), 'journal\n')

    def test_retire_run_from_the_targets_own_copy_archives_into_the_main_checkout(self):
        own = self.wt / 'local-dev' / 'bin'
        own.mkdir(parents=True)
        shutil.copy2(RETIRE, own / 'worktree-retire')
        shutil.copy2(POOL_LIB, own / 'pool-lib.sh')
        env = {k: v for k, v in self.env.items() if k not in ('POOL_PARENT_REPO', 'CLAUDE_PROJECT_DIR')}
        out = subprocess.run([str(own / 'worktree-retire'), str(self.wt)], env=env,
                             capture_output=True, text=True, timeout=60)
        self.assertEqual(out.returncode, 0, out.stdout + out.stderr)
        self.assertFalse(self.wt.exists(), 'nothing is recreated at the removed path')
        [archive] = self.archives()
        self.assertEqual(out.stdout.strip(), f'retired {self.wt} archive={archive}')
        self.assertIn('evidence:', (archive / 'flows.jsonl').read_text())

    def test_a_worktree_with_no_store_is_still_removed(self):
        self.drop_store(self.wt)
        shutil.rmtree(self.wt / 'local-dev')  # and no record folder
        out = self.retire(self.wt)
        self.assertEqual(out.returncode, 0, out.stdout + out.stderr)
        self.assertEqual(out.stdout.strip(), f'retired {self.wt} archive=none')
        self.assertFalse(self.wt.exists())
        self.assertFalse(self.registered())
        self.assertEqual(self.archives(), [])


if __name__ == '__main__':
    unittest.main()
