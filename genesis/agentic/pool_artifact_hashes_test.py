"""Both Cargo layouts: python3 genesis/agentic/pool_artifact_hashes_test.py."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
import unittest

LIB = Path(__file__).resolve().parent / 'bin/pool-lib.sh'


class PoolArtifactHashesTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix='pool hashes ')
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.serial = 0

    def age(self, path, hours):
        stamp = time.time() - hours * 3600
        for child in [*path.rglob('*'), path] if path.is_dir() else [path]:
            os.utime(child, (stamp, stamp))

    def unit(self, kind='lib-widget', hours=20, size=2**20 + 1,
             package='widget', profile=1, features='[]', target=1, source=1):
        self.serial += 1
        unit = self.root / 'slot/debug/build' / package / f'{self.serial:016x}'
        (unit / 'fingerprint').mkdir(parents=True)
        (unit / 'out').mkdir()
        (unit / 'fingerprint' / f'{kind}.json').write_text(json.dumps({
            'target': target, 'path': source, 'features': features, 'profile': profile}))
        (unit / 'fingerprint' / kind).write_text('0123456789abcdef')
        artifact = unit / 'out' / f'widget-{self.serial:016x}'
        with artifact.open('wb') as stream:
            stream.truncate(size)
        self.age(unit, hours)
        return unit

    def legacy(self, stem='libwidget', ext='.rlib', hours=20, source=None):
        self.serial += 1
        deps = self.root / 'old slot/debug/deps'
        deps.mkdir(parents=True, exist_ok=True)
        artifact = deps / f'{stem}-{self.serial:016x}{ext}'
        with artifact.open('wb') as stream:
            stream.truncate(2**20 + 1)
        if source:
            artifact.with_name(artifact.name + '.d').write_text(f'{artifact}: {source}\n')
        self.age(artifact, hours)
        return artifact

    def invoke(self, function='list_stale_artifact_hashes', keep=1, min_mb=1, apply=0):
        result = subprocess.run([
            'bash', '-c', 'source "$1"; "$2" "$3" "$4" "$5" 6 "$6"',
            '_', str(LIB), function, str(self.root), str(keep), str(min_mb), str(apply)],
            capture_output=True, text=True, check=True)
        return result.stdout.splitlines()

    def listed(self, **kwargs):
        return {Path(line.split('\t')[1]) for line in self.invoke(**kwargs)}

    def test_both_layouts_keep_newest_and_dry_run_is_read_only(self):
        old = self.unit(hours=30)
        middle = self.unit(hours=20)
        newest = self.unit(hours=10)
        legacy_old = self.legacy(hours=30)
        self.legacy(hours=10)
        self.assertEqual(self.listed(), {old, middle, legacy_old})
        self.assertEqual(self.listed(keep=2), {old})
        lines = self.invoke('prune_stale_artifact_hashes')
        self.assertEqual({Path(line.split('\t')[2]) for line in lines},
                         {old, middle, legacy_old})
        self.assertTrue(all(line.startswith('would-remove\t') for line in lines))
        self.assertTrue(all(p.exists() for p in (old, middle, newest, legacy_old)))
        expected_bytes = sum(int(line.split('\t')[0]) for line in self.invoke())
        self.assertEqual(int(self.invoke('stale_artifact_hash_bytes')[0]), expected_bytes)

    def test_target_feature_profile_and_package_groups_are_independent(self):
        variants = [
            {}, {'kind': 'test-lib-widget'}, {'kind': 'test-bin-widget'},
            {'kind': 'build-script-build-script-build'}, {'kind': 'lib-macro'},
            {'kind': 'test-integration-test-widget'}, {'features': '["extra"]'},
            {'profile': 2}, {'package': 'other'}, {'target': 2}, {'source': 2},
        ]
        originals = [self.unit(**variant) for variant in variants]
        self.assertEqual(self.listed(keep=0), set())
        self.unit(hours=10)
        self.assertEqual(self.listed(), {originals[0]})

    def test_age_size_hardlinks_and_unclassifiable_units_are_protected(self):
        old = self.unit(hours=30)
        young = self.unit(hours=1)
        self.unit(hours=0)
        small = self.unit(package='small', size=1)
        self.unit(package='small', hours=10)
        linked = self.unit(package='linked')
        os.link(next((linked / 'out').iterdir()), self.root / 'uplifted')
        self.unit(package='linked', hours=10)
        incomplete = self.unit(package='incomplete')
        next((incomplete / 'fingerprint').glob('*.json')).write_text('{')
        self.age(incomplete, 20)
        self.unit(package='incomplete', hours=10)
        run = self.unit(kind='run-build-script-build-script-build')
        self.unit(kind='run-build-script-build-script-build', hours=10)
        self.assertEqual(self.listed(), {old})
        self.assertTrue(all(p.exists() for p in (young, small, linked, incomplete, run)))

    def test_recent_descendant_and_symlink_are_protected(self):
        old = self.unit()
        self.unit(hours=0)
        # A rebuild can refresh contents without changing the hash directory mtime.
        self.age(next((old / 'out').iterdir()), 1)
        linked = self.unit(package='symlink')
        (linked / 'out/elsewhere').symlink_to(self.root / 'slot', target_is_directory=True)
        self.age(linked, 20)
        self.unit(package='symlink', hours=10)
        self.assertEqual(self.listed(), set())

    def test_legacy_executable_source_and_hardlink_rules_survive(self):
        old = self.legacy('widget', '', source='src/main.rs')
        self.legacy('widget', '', hours=10, source='src/main.rs')
        self.legacy('widget', '', source='src/lib.rs')
        self.legacy('widget', '')  # No dep-info: unclassifiable.
        linked = self.legacy('liblinked')
        os.link(linked, self.root / 'uplifted')
        self.legacy('liblinked', hours=10)
        self.assertEqual(self.listed(), {old})

    def test_apply_removes_whole_new_unit_but_only_legacy_artifact(self):
        # This fixture is the only place apply=1 is exercised; never the real pool.
        old = self.unit()
        new = self.unit(hours=10)
        legacy_old = self.legacy()
        legacy_new = self.legacy(hours=10)
        self.invoke('prune_stale_artifact_hashes', apply=1)
        self.assertFalse(old.exists())
        self.assertFalse(legacy_old.exists())
        self.assertTrue(new.exists())
        self.assertTrue(legacy_new.exists())


class FamilyBusyTest(unittest.TestCase):
    """`family_busy` guards the hash sweep: `cargo test` holds no build lock while tests run
    (backlog row 13, 2026-11-17: a cozo unit was removed under a running storage gate)."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix='pool busy ')
        self.addCleanup(tmp.cleanup)
        self.pool = Path(tmp.name) / 'pool'
        self.elsewhere = Path(tmp.name) / 'elsewhere'
        self.elsewhere.mkdir()
        for family in ('fam', 'fam-b'):
            (self.pool / 'family' / family / 'elohim__eprfs' / 'dev' / 'debug').mkdir(parents=True)

    def slot(self, family):
        return self.pool / 'family' / family / 'elohim__eprfs' / 'dev'

    def live(self, **env):
        """A process outside the pool (cwd elsewhere) that runs until the test ends."""
        process = subprocess.Popen(['sleep', '60'], cwd=self.elsewhere,
                                   env={**os.environ, **env})
        self.addCleanup(process.wait)
        self.addCleanup(process.kill)
        return process

    def busy(self, family='fam'):
        env = {**os.environ, 'CARGO_TARGET_POOL_ROOT': str(self.pool)}
        env.pop('CARGO_TARGET_DIR', None)
        result = subprocess.run(
            ['bash', '-c', 'source "$1"; family_busy "$2"; echo "exit=$?"', '_', str(LIB), family],
            cwd=self.elsewhere, capture_output=True, text=True, env=env, check=True)
        return result.stdout.strip().splitlines()[-1] == 'exit=0'

    def test_idle_family_is_not_busy(self):
        self.assertFalse(self.busy())

    def test_live_process_targeting_the_family_is_busy(self):
        self.live(CARGO_TARGET_DIR=str(self.slot('fam')))
        self.assertTrue(self.busy())

    def test_process_in_another_family_leaves_this_one_idle(self):
        # `fam-b` shares the `fam` prefix: the match is on the family directory, not a prefix.
        self.live(CARGO_TARGET_DIR=str(self.slot('fam-b')))
        self.assertFalse(self.busy('fam'))
        self.assertTrue(self.busy('fam-b'))


class RepoTreeCleanupTest(unittest.TestCase):
    """Step 3 of enforce: outdated node_modules and native targets in the checkouts (backlog row 292)."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix='pool trees ')
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.repo = self.root / 'repo'
        self.log = self.root / 'measured'
        self.env = {**os.environ, 'POOL_PARENT_REPO': str(self.repo), 'EPR_BIN': '/nonexistent',
                    'CARGO_TARGET_POOL_ROOT': str(self.root / 'pool'), 'MEASURED': str(self.log)}
        self.fresh = self.tree('a', lock_newer=False)
        self.stale = self.tree('b', lock_newer=True)

    def tree(self, name, lock_newer):
        project = self.repo / name
        modules = project / 'node_modules'
        (modules / 'dep/node_modules/inner').mkdir(parents=True)
        (modules / 'dep/index.js').write_text('x' * 100)
        (modules / '.modules.yaml').write_text('')
        lock = project / 'pnpm-lock.yaml'
        lock.write_text('')
        now = time.time()
        os.utime(modules / '.modules.yaml', (now - 100, now - 100))
        stamp = now - 50 if lock_newer else now - 200
        os.utime(lock, (stamp, stamp))
        return modules

    def bash(self, script, *args):
        """Run `script` with the library loaded and every measured directory logged."""
        prelude = ('source "$1"; shift\n'
                   'dir_disk_bytes() { printf "%s\\n" "$1" >>"$MEASURED"; echo 1000; }\n')
        return subprocess.run(['bash', '-c', prelude + script, '_', str(LIB), *map(str, args)],
                              env=self.env, capture_output=True, text=True, check=True).stdout

    def measured(self):
        return self.log.read_text().splitlines() if self.log.exists() else []

    def test_only_an_outdated_tree_is_measured(self):
        self.assertEqual(self.bash('node_modules_stale_bytes').strip(), '1000')
        self.assertEqual(self.measured(), [str(self.stale)])

    def test_running_processes_are_read_once_for_all_trees(self):
        self.bash('pool_cwds() { echo processes >>"$MEASURED"; }; list_node_modules')
        self.assertEqual(self.measured().count('processes'), 1)

    def test_every_class_is_still_listed_without_an_argument(self):
        rows = [line.split('\t') for line in self.bash('list_node_modules').splitlines()]
        self.assertEqual([(r[0], r[2]) for r in rows],
                         [('fresh', str(self.fresh)), ('stale', str(self.stale))])

    def test_a_held_listing_is_cleaned_without_a_second_walk(self):
        self.bash('l="$(list_node_modules stale)"; list_node_modules() { echo walked >>"$MEASURED"; }\n'
                  'clean_node_modules stale 0 "$l"')
        self.assertEqual(self.measured(), [str(self.stale)])
        self.assertFalse(self.stale.exists())
        self.assertTrue(self.fresh.exists())

    def test_a_tree_installed_after_the_listing_is_kept(self):
        self.bash('l="$(list_node_modules stale)"; touch "$1/.modules.yaml"\n'
                  'clean_node_modules stale 0 "$l"', self.stale)
        self.assertTrue(self.stale.exists())

    def test_a_tree_in_use_after_the_listing_is_kept(self):
        self.bash('l="$(list_node_modules stale)"; cd "$1"; clean_node_modules stale 0 "$l"\n'
                  'clean_node_modules all 0 "$l"', self.stale.parent)
        self.assertTrue(self.stale.exists())

    def test_an_empty_listing_removes_nothing(self):
        self.assertEqual(self.bash('clean_node_modules stale 0 ""; clean_legacy_native_targets 0 ""'), '')
        self.assertTrue(self.stale.exists())

    def test_the_walk_skips_what_it_must_not_touch(self):
        kept = [self.repo / d / 'node_modules' for d in ('sophia/x', '.git/x')]
        for path in kept:
            path.mkdir(parents=True)
            (path.parent / 'pnpm-lock.yaml').write_text('')
            os.utime(path, (0, 0))
        self.bash('clean_node_modules stale 0')
        self.assertTrue(all(path.exists() for path in kept))
        self.assertFalse(self.stale.exists())

    def test_only_a_native_target_is_measured_and_removed(self):
        native = self.repo / 'elohim/elohim-storage/target'
        wasm = self.repo / 'elohim/holochain/dna/x/target'
        for path in (native, wasm):
            path.mkdir(parents=True)
        self.assertEqual(self.bash('legacy_native_bytes').strip(), '1000')
        self.assertEqual(self.measured(), [str(native)])
        self.bash('clean_legacy_native_targets 0')
        self.assertFalse(native.exists())
        self.assertTrue(wasm.exists())

    def test_the_parent_repository_defaults_to_the_checkout_of_the_tool(self):
        home = self.root / 'home'
        tool = home / 'genesis/agentic/bin'
        tool.mkdir(parents=True)
        (tool / 'pool-lib.sh').write_text(LIB.read_text())
        env = {k: v for k, v in self.env.items()
               if k not in ('POOL_PARENT_REPO', 'CLAUDE_PROJECT_DIR') and not k.startswith('GIT_')}
        env['POOL_PARENT_DEFAULT'] = str(self.root / 'absent')
        subprocess.run(['git', 'init', '-q', str(home)], env=env, check=True)

        def parent(**extra):
            return subprocess.run(['bash', '-c', 'source "$1"; echo "$POOL_PARENT_REPO"', '_',
                                   str(tool / 'pool-lib.sh')], env={**env, **extra},
                                  capture_output=True, text=True, check=True).stdout.strip()
        self.assertEqual(parent(), str(home))
        self.assertEqual(parent(POOL_PARENT_DEFAULT=str(self.repo)), str(self.repo))
        self.assertEqual(parent(CLAUDE_PROJECT_DIR='/session'), '/session')


if __name__ == '__main__':
    unittest.main()
