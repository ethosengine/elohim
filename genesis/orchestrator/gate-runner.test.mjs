import { clearSiblingGovernanceCache, gateEvidence, gateKeyMaterial, gateKeyMaterials, recordEvidence, rustcHash } from './gate-evidence.mjs';
import { storeOf } from './device-epr.mjs';
import { openRun, readRun } from './gate-live.mjs';
import { after, describe, test } from 'node:test';
import { strict as assert } from 'node:assert';
import fs, { appendFileSync, chmodSync, constants, existsSync, mkdtempSync, mkdirSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { syncBuiltinESMExports } from 'node:module';
import { spawnSync } from 'node:child_process';
import { tmpdir } from 'node:os';
import { createHash } from 'node:crypto';
import { resolve, dirname, join } from 'path';
import { fileURLToPath } from 'url';
import { loadGateRegistry } from './pipeline-registry.mjs';
import { clearRecipeKeyCache, gateMachineryInventoryAt, recipeClosureFromText, recipeProgramInventoryAt } from './gate-recipe-key.mjs';
import { BASE, fixtureRepo } from './gate-recipe-fixtures.mjs';
import { pythonMatcher } from './gate-python.mjs';
import { recipeSelectBudgetExhausted, recipeSelectSpawn, resetRecipeSelectBudget } from './gate-recipe-select.mjs';
import { clearAdmitNote, prepareTask } from './gate-task.mjs';
import { discoverManifests, loadManifests } from './manifest-utils.mjs';
import {
  appendGateReadings,
  costLineAndDefer,
  emitGateReading,
  emitStepReadings,
  gateChildEnv,
  gateReadingRow,
  GATE_STOPPED_EXIT,
  GATE_SLOT_BUSY_EXIT,
  oracleMode,
  preflightRefuses,
  projectsForChanges,
  publishCarried,
  readShadowPushBudget,
  readShadowComparison,
  decisionAt,
  runProject,
  startEnrichSample,
  selectGateProjects,
  slotlessBlockReason,
  worktreeTargetDir,
  writeCarryStage,
  parseStepTimes,
  eprObservation,
  eprObservationRed,
  withHalves,
} from './gate-runner.mjs';
import {
  BOOTSTRAP_DECLARATION, FENCE_ROW_BYTES, FENCE_SCOPE_TABLE, certifiedPaths, fenceClass, keyedPath, parseFenceScopeTable, pushFenceReading, resetFenceScopeCache,
} from './gate-fence-scope.mjs';
import { LEGACY_ALL } from './gate-inputs.mjs';
import { parsePushRecord } from './gate-push-record.mjs';
import { conflictKey, readConflictLog } from './gate-conflicts.mjs';
import { suiteInventory } from './suite-inventory.mjs';

test('read-select shadow keeps the gate CLI result for mixed and all-ignored changes', t => {
  const root = mkdtempSync(resolve(tmpdir(), 'read-select-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const put = (path, text) => {
    mkdirSync(dirname(resolve(root, path)), { recursive: true });
    writeFileSync(resolve(root, path), text);
  };
  assert.equal(spawnSync('git', ['init', '-q', root]).status, 0);
  const policies = '.claude/epr-meta/policies.yaml';
  const scope = '.claude/walk/child.json';
  const run = { kind: 'root-just', recipe: 'gate', cargo: { workspace: 'rust' } };
  const rust = { dir: 'rust', steps: ['check'], run };
  const bridge = { ...rust, dir: 'bridge', run: { kind: 'just', recipe: 'gate', cargo: { workspace: 'bridge' } } };
  put('justfile', 'gate:\n    cd rust && cargo test --lib\n');
  put('bridge/Cargo.toml', '[package]\nname="bridge"\nversion="0.1.0"\n');
  put('bridge/src/lib.rs', '');
  put('bridge/justfile', 'gate:\n    cargo test --locked\n');
  const visible = { dir: 'app', inputs: { sources: ['app/**'] }, run: { kind: 'root-just', recipe: 'gate' } };
  put('build-manifest.json', JSON.stringify({
    pipeline: 'fixture', steps: { check: { depends: [], inputs: { sources: ['rust/**'] } } },
    gate: { projects: { eprfs: rust, 'eprfs-live-corpus': rust, bridge, visible,
      orchestrator: { ...visible, dir: 'genesis/orchestrator', run: { kind: 'just', recipe: 'gate' }, inputs: { sources: ['orchestrator/**'] } } } },
  }));
  const list = 'genesis/orchestrator/suite-reads.json';
  put('genesis/orchestrator/justfile', 'gate:\n    node suite-run.mjs named\n');
  put(list, JSON.stringify({ groups: [{ files: [{ file: 'named.mjs', reads: ['**/marker', 'shared/folder'] }] }] }));
  put('rust/Cargo.toml', '[package]\nname="fixture"\nversion="1.0.0"\n');
  // Same walk as the canon parity test at the cecab9d08 landing, with both a
  // common and a scoped declaration. An unrelated statement does not bind one.
  put('rust/src/lib.rs', `fn root() {
    // gate-reads: ${policies}
    // gate-reads(eprfs-live-corpus): .claude/walk
    let mut dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    if dir.join("${policies}").is_file() { return; }
    dir = dir.parent().unwrap();
  }
  fn copy_registry(root: &Path) {
    // gate-reads(eprfs): .claude/epr-meta/measures.yaml
    let registry = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.claude/epr-meta/measures.yaml");
    std::fs::copy(registry, measures_path(root)).unwrap();

    // gate-reads: .claude/wrong
    let different = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.claude/different");
    std::fs::copy(different, measures_path(root)).unwrap();

    // gate-reads: .claude/output
    let output = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.claude/output");
    std::fs::copy(measures_path(root), output).unwrap();
    let ordinary = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.claude/ordinary");
    std::fs::read(ordinary).unwrap();

    // gate-reads: .claude/named
    std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.claude/named")).unwrap();
  }
  // gate-reads(eprfs): .claude/vectors.json
  const VECTORS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../.claude/vectors.json");
  fn vectors() -> String { std::fs::read_to_string(VECTORS).unwrap() }
  #[test]
  fn checks_vectors() { vectors(); }
  #[test]
  fn checks_registry() { root(); copy_registry(Path::new(".")); }

  #[cfg(feature = "optional")]
  #[test]
  fn optional_registry() {
    // gate-reads(eprfs): .claude/optional
    std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.claude/optional")).unwrap();
  }

  // gate-reads(eprfs): .claude/unused-vectors
  const UNUSED: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../.claude/unused-vectors");

  fn unused() {
    // gate-reads: .claude/orphan
    let n = 42;
  }
  const SAMPLE: &str = r#"
    // gate-reads: .claude/string
    "#;`);
  const invoke = (mode, args, input, env = {}) => spawnSync(process.execPath, [
    resolve(ROOT, 'genesis/orchestrator/gate-runner.mjs'), ...args,
  ], {
    encoding: 'utf8', input, env: { ...process.env, GATE_ROOT: root,
      GATE_READ_SELECT: mode, GATE_ORACLE: 'path', GATE_INPUTS: 'off', ...env },
  });
  const compare = (args, input, env) => {
    const off = invoke('off', args, input, env);
    const shadow = invoke('shadow', args, input, env);
    assert.equal(off.status, 0, off.stderr);
    assert.equal(shadow.status, off.status, shadow.stderr);
    assert.equal(shadow.stdout, off.stdout);
    assert.doesNotMatch(off.stderr, /read-select/);
    return shadow;
  };
  const normal = ['--changed-file-list', '--names'];
  const ignored = compare(normal, policies);
  assert.equal(ignored.stdout, '');
  assert.match(ignored.stderr, /selected 0, .*eprfs \(\.claude\/epr-meta\/policies.yaml\)/);
  assert.match(ignored.stderr, /declared-read candidates before recipe verification: .*bridge \(\.claude\/epr-meta\/policies.yaml\)/);
  const early = compare(['--read-select-only'], scope);
  assert.equal(early.stdout, 'read-select-end 0\n', 'the early-return selector always ends with its count');
  assert.match(early.stderr, /before recipe verification: eprfs-live-corpus \(\.claude\/walk\/child.json\)/);
  assert.doesNotMatch(early.stderr, /eprfs \(/);

  const measures = compare(['--read-select-only'], '.claude/epr-meta/measures.yaml');
  assert.match(measures.stderr, /before recipe verification: eprfs \(\.claude\/epr-meta\/measures.yaml\)/);
  assert.doesNotMatch(measures.stderr, /(?:bridge|eprfs-live-corpus) \(/);
  assert.match(compare(normal, '.claude/named').stderr, /eprfs \(\.claude\/named\)/);
  const add = (path, args = normal, env) => {
    const r = invoke('add', args, path, env);
    assert.equal(r.status, 0, r.stderr);
    return r.stdout.trim().split('\n').filter(Boolean);
  };
  assert.deepEqual(add('.claude/vectors.json'), ['eprfs']);
  assert.match(compare(normal, '.claude/vectors.json').stderr, /verified addition eprfs: .*checks_vectors -> vectors/);
  assert.deepEqual(add('.claude/epr-meta/measures.yaml', ['--read-select-only']), ['eprfs', 'read-select-end 1']);
  assert.deepEqual(add('.claude/optional'), []);
  put('rust/Cargo.toml', '[package]\nname="fixture"\nversion="1.0.0"\n[features]\noptional=[]\n');
  put('justfile', 'gate:\n    cd rust && cargo test --lib --features optional\n');
  assert.deepEqual(add('.claude/optional'), ['eprfs']);
  put('justfile', 'gate:\n    cd rust && cargo test --test other\n');
  assert.deepEqual(add('.claude/vectors.json'), []);
  put('justfile', 'gate:\n    cd rust && cargo test --lib\n');
  assert.deepEqual(add('.claude/marker'), ['orchestrator']);
  for (const path of ['.claude/wrong', '.claude/output', '.claude/orphan', '.claude/unused-vectors']) {
    assert.deepEqual(add(path), []);
    const result = compare(normal, path);
    assert.match(result.stderr, /no bound match; unverified annotations: rust\/src\/lib.rs:\d+/);
    assert.ok(result.stderr.includes(path));
  }
  for (const path of ['.claude/different', '.claude/ordinary', '.claude/string']) {
    const result = compare(normal, path);
    assert.match(result.stderr, /no named match/);
    assert.doesNotMatch(result.stderr, /unverified annotations/);
  }


  const unfiltered = resolve(root, 'raw');
  put('raw', `${policies}\napp/visible.js\n`);
  const mixed = compare([...normal, '--read-select-unfiltered'], 'app/visible.js', { GATE_CHANGED_FILES: unfiltered });
  assert.equal(mixed.stdout.trim(), 'visible');
  assert.match(mixed.stderr, /selected 1, .*eprfs \(/);
  assert.deepEqual(add('app/visible.js', [...normal, '--read-select-unfiltered'], { GATE_CHANGED_FILES: unfiltered }),
    ['visible', 'eprfs', 'eprfs-live-corpus']);
  const absent = compare([...normal, '--read-select-unfiltered'], 'app/visible.js', { GATE_CHANGED_FILES: resolve(root, 'absent') });
  assert.match(absent.stderr, /read-select \(shadow\): incomplete: .*ENOENT/);

  for (const path of ['.claude/marker', 'shared/folder/child']) {
    assert.match(compare(normal, path).stderr, /before recipe verification: orchestrator \(/);
  }
  put(list, 'invalid');
  const incomplete = compare(normal, policies);
  assert.match(incomplete.stderr, /eprfs \(/);
  assert.match(incomplete.stderr, /incomplete: .*invalid suite list/);

  for (const path of ['.claude/walk-adjacent', 'rust/src/lib.rs']) {
    const result = compare(normal, path);
    assert.match(result.stderr, /before recipe verification: no named match/);
  }
});

test('the policy registry selects the canon parity workspace and none of its five bridge consumers', () => {
  const r = spawnSync(process.execPath, [resolve(ROOT, 'genesis/orchestrator/gate-runner.mjs'), '--read-select-only'], {
    cwd: ROOT, input: '.claude/epr-meta/policies.yaml', encoding: 'utf8',
    env: { ...process.env, GATE_ROOT: ROOT, GATE_READ_SELECT: 'add' },
  });
  assert.equal(r.status, 0, r.stderr);
  assert.ok(r.stdout.split('\n').includes('eprfs'), r.stderr);
  const lines = r.stdout.split('\n').filter(Boolean);
  assert.equal(lines.at(-1), `read-select-end ${lines.length - 1}`, 'the last line counts the names above it');
  assert.match(r.stderr, /verified addition eprfs: .*canon_lift_parity/);
  for (const bridge of ['browser', 'cargo', 'jenkins', 'k8s', 'workspace']) {
    assert.ok(!r.stdout.split('\n').includes(bridge + '-bridge'));
  }
});

test('a failed cargo inventory is reported with its cause', t => {
  const bin = mkdtempSync(resolve(tmpdir(), 'read-select-cargo-'));
  t.after(() => rmSync(bin, { recursive: true, force: true }));
  writeFileSync(resolve(bin, 'cargo'), '#!/bin/sh\nexit 3\n', { mode: 0o755 });
  const r = spawnSync(process.execPath, [resolve(ROOT, 'genesis/orchestrator/gate-runner.mjs'), '--read-select-only'], {
    cwd: ROOT, input: '.claude/epr-meta/policies.yaml', encoding: 'utf8',
    env: { ...process.env, PATH: `${bin}:${process.env.PATH}`, GATE_ROOT: ROOT, GATE_READ_SELECT: 'add' },
  });
  assert.match(r.stderr, /incomplete: .*Cargo target inventory unavailable for \S+ \(exit 3\)/);
});

// The review of a62eb76c7d asked for these together before GATE_READ_SELECT's default may move:
// a failure inside read-selection gives back the unmodified selection (never fewer gates, never a
// red), an attested gate the ordinary selection chose is kept, and `--order cost` orders the
// additions with the rest without changing which gates are selected.
test('read-select falls back whole, keeps attested gates, and --order cost changes no membership', t => {
  const root = mkdtempSync(resolve(tmpdir(), 'read-select-retain-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const put = (path, text) => {
    mkdirSync(dirname(resolve(root, path)), { recursive: true });
    writeFileSync(resolve(root, path), text);
  };
  assert.equal(spawnSync('git', ['init', '-q', root]).status, 0);
  const manifest = {
    pipeline: 'fixture',
    steps: {
      check: { depends: [], inputs: { sources: ['rust/**'] } },
      pin: { depends: [], inputs: { sources: ['component'] } },
    },
    gate: { projects: {
      pin: { dir: 'component', steps: ['pin'],
        run: { kind: 'attested', attestation: { provider: 'github-checks', repo: 'example/component', check: 'Tests pass' } } },
      visible: { dir: 'app', inputs: { sources: ['app/**'] }, run: { kind: 'root-just', recipe: 'gate' } },
      eprfs: { dir: 'rust', steps: ['check'], run: { kind: 'root-just', recipe: 'gate', cargo: { workspace: 'rust' } } },
    } },
  };
  put('build-manifest.json', JSON.stringify(manifest));
  put('justfile', 'gate:\n    cd rust && cargo test --lib\n');
  put('rust/Cargo.toml', '[package]\nname="fixture"\nversion="1.0.0"\n');
  put('rust/src/lib.rs', `// gate-reads(eprfs): .claude/vectors.json
  const VECTORS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../.claude/vectors.json");
  fn vectors() -> String { std::fs::read_to_string(VECTORS).unwrap() }
  #[test]
  fn checks_vectors() { vectors(); }
`);
  // This fixture's own cost ledger: eprfs is cheap (5 s) and visible dear (300 s), so cost order
  // must move the addition ahead of a gate the ordinary selection chose.
  const cycle = (project, value, n) => JSON.stringify({ cid: `${project}-${n}`, record: {
    classifiedAs: ['run:observation', project, 'measure:gate-cycle-seconds@1', `value:${value}`,
      'env:run-kind=full-gate', 'env:exit=ok', `env:project=${project}`],
    occurredAt: '2026-12-01T00:00:00Z' } });
  put('.eprfs/status/flows.jsonl', [cycle('eprfs', 5, 1), cycle('visible', 300, 2)].join('\n') + '\n');

  const changed = 'component\napp/visible.js\n.claude/vectors.json\n';
  const names = (mode, args, input = changed, env = {}) => {
    const r = spawnSync(process.execPath, [resolve(ROOT, 'genesis/orchestrator/gate-runner.mjs'), ...args], {
      encoding: 'utf8', input,
      env: { ...process.env, GATE_ROOT: root, GATE_READ_SELECT: mode, GATE_ORACLE: 'path', GATE_INPUTS: 'off', ...env },
    });
    assert.equal(r.status, 0, `${mode} ${args.join(' ')}: ${r.stderr}`);
    return r.stdout.split('\n').filter(Boolean);
  };
  const plain = ['--changed-file-list', '--names'];
  const cost = [...plain, '--order', 'cost'];
  const sorted = list => [...list].sort();

  const off = names('off', plain);
  assert.deepEqual(sorted(off), ['pin', 'visible'], 'the ordinary selection: the attested pin and the visible gate');
  assert.deepEqual(names('off', cost), ['pin', 'visible'], 'attested sorts first at 0 s');
  for (const args of [plain, cost]) assert.deepEqual(names('shadow', args), names('off', args), `shadow ${args.join(' ')}`);

  const add = names('add', plain);
  const addByCost = names('add', cost);
  assert.deepEqual(add, [...off, 'eprfs'], 'add appends the verified reader and keeps every selected gate, attested included');
  assert.deepEqual(addByCost, ['pin', 'eprfs', 'visible'], 'cost order places the 5 s addition before the 300 s gate');
  assert.deepEqual(sorted(addByCost), sorted(add), '--order cost selects the same gates');
  assert.equal(new Set(addByCost).size, addByCost.length, 'no gate twice');
  assert.deepEqual(names('add', ['--read-select-only'], '.claude/vectors.json\n'), ['eprfs', 'read-select-end 1']);

  // A failure inside read-selection: the raw path list is unreadable. Every mode prints off's selection.
  const absent = { GATE_CHANGED_FILES: resolve(root, 'absent') };
  for (const args of [plain, cost]) {
    const unfiltered = [...args, '--read-select-unfiltered'];
    for (const mode of ['shadow', 'add']) {
      assert.deepEqual(names(mode, unfiltered, changed, absent), names('off', unfiltered, changed, absent),
        `${mode} ${unfiltered.join(' ')} falls back to off's selection`);
    }
  }
  // A failure before any selection: a registry that cannot load (a duplicate project name in a
  // second manifest). The early-return selector adds nothing and exits 0, as off does.
  put('extra/build-manifest.json', JSON.stringify({ pipeline: 'extra', steps: {}, gate: { projects: {
    visible: { dir: 'extra', inputs: { sources: ['extra/**'] }, run: { kind: 'root-just', recipe: 'gate' } } } } }));
  for (const mode of ['off', 'shadow', 'add']) {
    assert.deepEqual(names(mode, ['--read-select-only'], '.claude/vectors.json\n'), ['read-select-end 0'], `${mode}: no additions`);
  }
});

// A recipe's `cargo test -- <filter>` and `-- --skip <s>` are matched as libtest matches them: a
// substring of the test's path inside its target, `<sibling module>::<inline modules>::<fn>`. A
// read is recipe-verified only when an enabled #[test] reaching it survives that filter and skip.
test('read-select matches a module-qualified test filter and skip against the test path', t => {
  const root = mkdtempSync(resolve(tmpdir(), 'read-select-filter-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const put = (path, text) => {
    mkdirSync(dirname(resolve(root, path)), { recursive: true });
    writeFileSync(resolve(root, path), text);
  };
  assert.equal(spawnSync('git', ['init', '-q', root]).status, 0);
  put('build-manifest.json', JSON.stringify({
    pipeline: 'fixture', steps: { check: { depends: [], inputs: { sources: ['rust/**'] } } },
    gate: { projects: { eprfs: { dir: 'rust', steps: ['check'], run: { kind: 'root-just', recipe: 'gate', cargo: { workspace: 'rust' } } } } },
  }));
  put('rust/Cargo.toml', '[package]\nname="fixture"\nversion="1.0.0"\n');
  // The crate root reads .claude/inline.json from tests::reads_inline; its sibling module walk.rs
  // reads .claude/walk.json from walk::reads_walk (no inline module there).
  put('rust/src/lib.rs', `mod walk;
#[cfg(test)]
mod tests {
  #[test]
  fn reads_inline() {
    // gate-reads(eprfs): .claude/inline.json
    std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.claude/inline.json")).unwrap();
  }
  #[test]
  fn live_corpus_reads() {
    // gate-reads(eprfs): .claude/live.json
    std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.claude/live.json")).unwrap();
  }
}
`);
  put('rust/src/walk.rs', `#[test]
fn reads_walk() {
  // gate-reads(eprfs): .claude/walk.json
  std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.claude/walk.json")).unwrap();
}
`);
  const added = (recipe, path) => {
    put('justfile', `gate:\n    cd rust && cargo test --lib ${recipe}\n`);
    const r = spawnSync(process.execPath, [resolve(ROOT, 'genesis/orchestrator/gate-runner.mjs'), '--read-select-only'], {
      encoding: 'utf8', input: path + '\n',
      env: { ...process.env, GATE_ROOT: root, GATE_READ_SELECT: 'add', GATE_ORACLE: 'path', GATE_INPUTS: 'off' },
    });
    assert.equal(r.status, 0, r.stderr);
    const lines = r.stdout.split('\n').filter(Boolean);
    assert.equal(lines.pop(), `read-select-end ${lines.length}`);
    return lines;
  };
  // These ten recipes are synthetic fixture forms, chosen to separate module and function names;
  // none is a committed recipe. The committed forms follow the table.
  for (const [recipe, inline, walk] of [
    ['', ['eprfs'], ['eprfs']],
    // A filter naming a module: its tests run, though no function name contains it.
    ['-- tests', ['eprfs'], []],
    ['-- walk', [], ['eprfs']],
    // Module-qualified filters, as libtest prints test names.
    ['-- tests::reads_inline', ['eprfs'], []],
    ['-- walk::reads_walk', [], ['eprfs']],
    ['-- walk::', [], ['eprfs']],
    ['-- other::reads_inline', [], []],
    // A skip naming a module removes its tests, though no function name contains it.
    ['-- --skip tests', [], ['eprfs']],
    ['-- --skip walk::', ['eprfs'], []],
    ['-- --skip tests::reads_inline', [], ['eprfs']],
  ]) {
    assert.deepEqual(added(recipe, '.claude/inline.json'), inline, `inline read under \`cargo test --lib ${recipe}\``);
    assert.deepEqual(added(recipe, '.claude/walk.json'), walk, `walk read under \`cargo test --lib ${recipe}\``);
  }
  // The two committed eprfs forms (gate-read-recipe.mjs: the workspace leg's `--skip live_corpus_`
  // and the live legs' `live_corpus_` filter), here on this fixture's lib target.
  assert.deepEqual(added('-- --skip live_corpus_', '.claude/live.json'), []);
  assert.deepEqual(added('-- --skip live_corpus_', '.claude/inline.json'), ['eprfs']);
  assert.deepEqual(added('-- live_corpus_', '.claude/live.json'), ['eprfs']);
  assert.deepEqual(added('-- live_corpus_', '.claude/inline.json'), []);
});

function readShadowKeyFixture(t, changed) {
  const root = mkdtempSync(resolve(tmpdir(), 'read-shadow-key-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const put = (path, text) => {
    mkdirSync(dirname(resolve(root, path)), { recursive: true });
    writeFileSync(resolve(root, path), text);
  };
  const git = (...args) => {
    const result = spawnSync('git', ['-c', 'user.name=Fixture', '-c', 'user.email=fixture@example.test', ...args], {
      cwd: root, encoding: 'utf8',
    });
    assert.equal(result.status, 0, result.stderr);
    return result.stdout.trim();
  };
  git('init', '-q');
  put('build-manifest.json', JSON.stringify({ steps: { build: { inputs: {
    sources: ['apps/gate/**', 'crates/dependency/**'],
  } } } }));
  put('justfile', 'gate:\n    true\n');
  put('genesis/orchestrator/run-local-gate.sh', '#!/bin/sh\nexit 0\n');
  put('apps/gate/Cargo.toml', '[package]\nname="gate"\nversion="0.1.0"\n');
  put('apps/gate/src/lib.rs', 'pub fn gate() {}\n');
  put('crates/dependency/Cargo.toml', '[package]\nname="dependency"\nversion="0.1.0"\n');
  put('crates/dependency/src/lib.rs', 'pub fn dependency() {}\n');
  put('crates/dependency/tests/read.rs', `fn schema(name: &str) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
      .join(format!("../../sdk/schemas/v1/views/{name}.schema.json"));
    let _ = std::fs::read_to_string(path);
  }
`);
  if (changed !== 'absent') put('sdk/schemas/v1/views/example.schema.json', '{"version":1}\n');
  git('add', '.');
  git('commit', '-qm', 'base');
  const base = git('rev-parse', 'HEAD');
  if (changed === 'test') put('crates/dependency/tests/read.rs', `${readFileSync(resolve(root, 'crates/dependency/tests/read.rs'), 'utf8')}\n// edit\n`);
  else if (changed === 'format') put('sdk/schemas/v1/views/example.schema.json', '{"version":2}\n');
  else put('crates/dependency/src/lib.rs', 'pub fn dependency() -> u8 { 1 }\n');
  git('add', '.');
  git('commit', '-qm', changed);
  const commit = git('rev-parse', 'HEAD');
  const project = {
    name: 'fixture', dir: 'apps/gate', manifestPath: 'build-manifest.json', steps: ['build'],
    run: { kind: 'root-just', recipe: 'gate', cargo: { workspace: 'apps/gate' } },
  };
  const calls = [];
  const spawn = (command, args, options) => {
    calls.push({ command, args });
    if (command === 'brit') {
      const rev = args[args.indexOf('--commit') + 1];
      const fingerprint = changed === 'module' ? rev : 'unchanged';
      return { status: 0, stdout: JSON.stringify({ fingerprints: [{ step: 'build', fingerprint }] }), stderr: '' };
    }
    if (command === 'rustc') return { status: 0, stdout: 'rustc fixture', stderr: '' };
    return spawnSync(command, args, options);
  };
  return { root, base, commit, project, spawn, calls };
}

test('read-shadow: a dependency test-only change moves real and leaves fix 1 unchanged', t => {
  const fixture = readShadowKeyFixture(t, 'test');
  const options = { ...fixture, env: {}, cargoEnv: {}, britBin: 'brit' };
  const evidence = gateKeyMaterial(fixture.project, { ...options, commit: fixture.commit });
  assert.ok(evidence.key, evidence.line);
  const shadow = readShadowComparison(fixture.project, evidence, options);
  assert.match(shadow.line, /read-shadow: real moved; fix 1 would have held IF fix 1 were sound;/);
  assert.equal(shadow.rows.find(row => row.name === 'fix1').keyChanged,
    'would have held IF fix 1 were sound');
});

test('read-shadow fix 2 key moves with its resolved directory contents', t => {
  const fixture = readShadowKeyFixture(t, 'format');
  const options = { ...fixture, env: {}, cargoEnv: {}, britBin: 'brit', variant: { resolveFormatJoin: true } };
  const before = gateKeyMaterial(fixture.project, { ...options, commit: fixture.base });
  const after = gateKeyMaterial(fixture.project, { ...options, commit: fixture.commit });
  assert.ok(before.key, before.line);
  assert.ok(after.key, after.line);
  assert.notEqual(after.key, before.key);
  assert.equal(JSON.parse(after.material).reads.scope, 'paths');
  assert.ok(JSON.parse(after.material).reads.oids.some(row => row.path === 'sdk/schemas/v1/views'));
});

test('read-shadow fix 2 falls an absent resolved path back to the whole crate', t => {
  const fixture = readShadowKeyFixture(t, 'absent');
  const options = { ...fixture, env: {}, cargoEnv: {}, britBin: 'brit', variant: { resolveFormatJoin: true } };
  const before = gateKeyMaterial(fixture.project, { ...options, commit: fixture.base });
  const after = gateKeyMaterial(fixture.project, { ...options, commit: fixture.commit });
  assert.ok(before.key, before.line);
  assert.ok(after.key, after.line);
  assert.notEqual(after.key, before.key, 'a mutation anywhere in the fallback crate moves the key');
  assert.ok(JSON.parse(after.material).reads.oids.some(row => row.path === 'crates/dependency'));
  assert.ok(!JSON.parse(after.material).reads.oids.some(row => row.oid === null));
});

test('read-shadow: a used dependency module moves real and fix 1, so no line is produced', t => {
  const fixture = readShadowKeyFixture(t, 'module');
  const options = { ...fixture, env: {}, cargoEnv: {}, britBin: 'brit' };
  const evidence = gateKeyMaterial(fixture.project, { ...options, commit: fixture.commit });
  assert.ok(evidence.key, evidence.line);
  assert.equal(readShadowComparison(fixture.project, evidence, options), null);
});

test('read-shadow gives a plain no-reading reason for a tree-keyed native gate', () => {
  const shadow = readShadowComparison(
    { name: 'orchestrator-tree' },
    { key: 'unused', material: JSON.stringify({ native: { closureCid: 'fixture' }, reads: { scope: 'tree' } }) },
  );
  assert.deepEqual(shadow, {
    line: '[gate] orchestrator-tree read-shadow: no reading (tree-keyed gate: its closure is the checkout, not a commit)',
    rows: [],
  });
});

test('read-shadow computes shared key material once per compared commit', t => {
  const fixture = readShadowKeyFixture(t, 'test');
  let clockNs = 0n;
  const spawn = (...args) => {
    clockNs += 1_000_000n;
    return fixture.spawn(...args);
  };
  const options = { ...fixture, spawn, env: {}, cargoEnv: {}, britBin: 'brit' };
  const evidence = gateKeyMaterial(fixture.project, { ...options, commit: fixture.commit });
  fixture.calls.length = 0;
  const shadow = readShadowComparison(fixture.project, evidence, { ...options, clock: () => clockNs });
  assert.ok(shadow);
  assert.equal(fixture.calls.filter(call => call.command === 'brit' && call.args[1] === 'fingerprint').length, 2,
    'step fingerprints run once for the base and once for the gated commit');
  assert.equal(fixture.calls.filter(call => call.command === 'rustc').length, 1,
    'rustc identity is shared by both commit snapshots');
  assert.equal(fixture.calls.filter(call => call.command === 'git'
    && call.args.join(' ') === 'ls-tree -r --name-only -z ' + fixture.base).length, 1,
    'the base audit lists the repository once for all variants');
  assert.equal(fixture.calls.filter(call => call.command === 'git'
    && call.args.join(' ') === 'ls-tree -r --name-only -z ' + fixture.commit).length, 1,
    'the gated-commit audit lists the repository once for all variants');
  assert.match(shadow.line,
    /timing \d+ ms \(read-set audit real \d+, fix 1 \d+, fix 2 \d+, both \d+, shared \d+; fingerprinting \d+; suite inventory \d+; key composition \d+\)/);
  assert.ok(shadow.rows.every(row => row.timing.totalMs > 0 && row.timing.fingerprintingMs > 0));
});

test('read-shadow variant key moves exactly when its shared read fingerprint moves', t => {
  const fixture = readShadowKeyFixture(t, 'test');
  const variants = [
    { name: 'real', variant: {} },
    { name: 'fix1', variant: { excludeDependencyTests: true } },
  ];
  const options = { ...fixture, env: {}, cargoEnv: {}, britBin: 'brit', variants, shared: {} };
  const before = gateKeyMaterials(fixture.project, { ...options, commit: fixture.base });
  const after = gateKeyMaterials(fixture.project, { ...options, commit: fixture.commit });
  for (let index = 0; index < variants.length; index++) {
    const beforeClosure = before.results[index].closure;
    const afterClosure = after.results[index].closure;
    const readFingerprintMoved = JSON.stringify(beforeClosure.reads) !== JSON.stringify(afterClosure.reads);
    assert.equal(beforeClosure.key !== afterClosure.key, readFingerprintMoved, variants[index].name);
  }
});

test('read-shadow on and off keep the same verdict, run decision, and evidence-store calls', t => {
  const root = mkdtempSync(resolve(tmpdir(), 'read-shadow-equivalence-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  mkdirSync(resolve(root, 'fixture'), { recursive: true });
  mkdirSync(resolve(root, 'genesis/orchestrator'), { recursive: true });
  writeFileSync(resolve(root, 'fixture/justfile'), 'gate:\n    true\n');
  writeFileSync(resolve(root, 'genesis/orchestrator/run-local-gate.sh'), '#!/bin/sh\nexit 0\n');
  writeFileSync(resolve(root, 'build-manifest.json'), JSON.stringify({ steps: {
    build: { inputs: { sources: ['fixture/**'] } },
  } }));
  const brit = resolve(root, 'brit');
  const buildRef = resolve(root, 'brit-build-ref');
  writeFileSync(brit, '', { mode: 0o755 });
  writeFileSync(buildRef, '', { mode: 0o755 });
  const project = {
    name: 'fixture', dir: 'fixture', manifestPath: 'build-manifest.json', steps: ['build'],
    run: { kind: 'just', recipe: 'gate' },
  };
  const current = 'a'.repeat(40);
  const base = 'b'.repeat(40);
  const run = (mode, budget = null, shadowError = null) => {
    const calls = [];
    const rows = [];
    let output = '';
    let clockNs = 0n;
    const spawn = (command, args) => {
      calls.push({ command, args });
      const ok = stdout => ({ status: 0, stdout, stderr: '' });
      if (command === brit && args[1] === 'fingerprint') {
        return ok(JSON.stringify({ fingerprints: [{ step: 'build', fingerprint: 'fixed' }] }));
      }
      if (command === buildRef && args[3] === 'find') return ok('[]');
      if (command === buildRef && args[3] === 'get') return ok('');
      if (command === buildRef && args[3] === 'put') return { status: 1, stdout: '', stderr: 'fixture refuses writes' };
      if (command === 'git' && args[0] === 'merge-base') return ok(`${base}\n`);
      if (command === 'git' && args[0] === 'diff') return ok('fixture/test.rs\0');
      if (command === 'git' && args[0] === 'show') {
        return ok(JSON.stringify({ steps: { build: { inputs: { sources: ['fixture/**'] } } } }));
      }
      if (command === 'git' && args[0] === 'ls-tree') return ok('');
      if (command === 'git' && args[0] === 'status') return ok('');
      if (command === 'git' && args[0] === 'rev-parse' && args.includes('--verify')) return ok(`${current}\n`);
      if (command === 'git' && args[0] === 'rev-parse') return ok('blob1\n');
      if (command === 'rustc') return ok('rustc fixture');
      if (command === 'bash') { clockNs += 5_000_000_000n; return ok(''); }
      return ok('');
    };
    const status = runProject(project, false, false, {
      root,
      env: {
        PATH: '', BRIT_BIN: brit, BRIT_BUILD_REF_BIN: buildRef, GATE_TASK: 'off',
        GATE_EVIDENCE: 'off', GATE_INPUTS: 'off', GATE_RECIPE_KEY: 'off',
        GATE_READ_SHADOW: mode, GATE_GRADE: 'off', GATE_READING_RUN_ID: `shadow-${mode}`,
        ...(budget === null ? {} : { GATE_READ_SHADOW_BUDGET_MS: budget }),
      },
      inputsPolicy: { cls: { britArgs: [] } },
      spawn,
      tap: false,
      write: text => { output += text; },
      warn: text => { output += text; },
      readingCollector: rows,
      clock: () => clockNs,
      readShadowOf: () => {
        if (shadowError) throw new Error(shadowError);
        clockNs += 7_000_000_000n;
        return {
          line: '[gate] fixture read-shadow: real moved; fix 1 would have held IF fix 1 were sound; fix 2 moved; both would have held IF fixes 1 and 2 were sound — decides nothing',
          rows: ['fix1', 'fix2', 'both'].map((name, index) => ({ name, key: `shadow-${index}`, keyChanged: index === 1 ? 'moved' : 'would have held' })),
        };
      },
    });
    return { status, calls, rows, output };
  };
  const off = run('off');
  const on = run('on');
  const evidenceCalls = result => result.calls.filter(call => call.command === buildRef)
    .map(call => call.args[3]);
  const gateRuns = result => result.calls.filter(call => call.command === 'bash').length;
  assert.equal(on.status, off.status);
  assert.equal(gateRuns(on), gateRuns(off));
  assert.deepEqual(evidenceCalls(on), evidenceCalls(off));
  assert.deepEqual(on.calls.filter(call => call.command === buildRef).map(call => call.args),
    off.calls.filter(call => call.command === buildRef).map(call => call.args),
    'the recorded evidence duration is byte-identical');
  assert.deepEqual(on.calls.filter(call => call.command === 'epr').map(call => call.args),
    off.calls.filter(call => call.command === 'epr').map(call => call.args),
    'the cycle observation receives identical seconds');
  assert.equal(on.rows.find(row => row.step === 'fixture').value,
    off.rows.find(row => row.step === 'fixture').value,
    'the recorded gate reading excludes post-record shadow time');
  assert.equal(on.rows.length, off.rows.length + 3);
  assert.deepEqual(on.rows.filter(row => row.parent === 'fixture').map(row => row.step), [
    'fixture:read-shadow:fix1', 'fixture:read-shadow:fix2', 'fixture:read-shadow:both',
  ]);
  assert.ok(on.rows.filter(row => row.parent === 'fixture')
    .every(row => row.outcome === 'ran' && row.status === 'green' && row.value === 0));
  assert.match(on.output, /read-shadow: real moved; fix 1 would have held IF fix 1 were sound;/);
  assert.doesNotMatch(off.output, /read-shadow/);
  const dropped = run('on', '0');
  assert.equal(dropped.status, off.status);
  assert.equal(dropped.rows.filter(row => row.parent === 'fixture').length, 0);
  assert.equal(dropped.output.match(/read-shadow: skipped for budget \([^\n]+\)/g)?.length, 1);
  const mismatch = run('on', null, 'real variant differs from the gate evidence key');
  assert.equal(mismatch.rows.filter(row => row.parent === 'fixture').length, 0,
    'a canonical material mismatch writes no shadow row');
  assert.match(mismatch.output, /read-shadow: dropped \(real variant differs from the gate evidence key\)/);
});

test('read-shadow shares its budget across runners and a failed ledger append makes the next runner skip', t => {
  const root = mkdtempSync(resolve(tmpdir(), 'read-shadow-push-budget-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  mkdirSync(resolve(root, 'fixture'), { recursive: true });
  mkdirSync(resolve(root, 'genesis/orchestrator'), { recursive: true });
  writeFileSync(resolve(root, 'fixture/justfile'), 'gate:\n    true\n');
  writeFileSync(resolve(root, 'genesis/orchestrator/run-local-gate.sh'), '#!/bin/sh\nexit 0\n');
  writeFileSync(resolve(root, 'build-manifest.json'), JSON.stringify({ steps: {
    build: { inputs: { sources: ['fixture/**'] } },
  } }));
  const brit = resolve(root, 'brit');
  const buildRef = resolve(root, 'brit-build-ref');
  writeFileSync(brit, '', { mode: 0o755 });
  writeFileSync(buildRef, '', { mode: 0o755 });
  const current = 'c'.repeat(40);
  const base = 'd'.repeat(40);
  let clockNs = 0n;
  const calls = [];
  const spawn = (command, args) => {
    calls.push({ command, args });
    const ok = stdout => ({ status: 0, stdout, stderr: '' });
    if (command === brit && args[1] === 'fingerprint') {
      return ok(JSON.stringify({ fingerprints: [{ step: 'build', fingerprint: 'fixed' }] }));
    }
    if (command === buildRef && args[3] === 'find') return ok('[]');
    if (command === buildRef && args[3] === 'get') return ok('');
    if (command === buildRef && args[3] === 'put') return { status: 1, stdout: '', stderr: 'fixture refuses writes' };
    if (command === 'git' && args[0] === 'merge-base') return ok(`${base}\n`);
    if (command === 'git' && args[0] === 'diff') return ok('fixture/test.rs\0');
    if (command === 'git' && args[0] === 'show') {
      return ok(JSON.stringify({ steps: { build: { inputs: { sources: ['fixture/**'] } } } }));
    }
    if (command === 'git' && args[0] === 'ls-tree' && args.includes('--full-tree')) {
      clockNs += 6_000_000n;
      return ok('');
    }
    if (command === 'git' && args[0] === 'ls-tree') return ok('');
    if (command === 'git' && args[0] === 'status') return ok('');
    if (command === 'git' && args[0] === 'rev-parse' && args.includes('--verify')) return ok(`${current}\n`);
    if (command === 'git' && args[0] === 'rev-parse') return ok('blob1\n');
    if (command === 'git' && args[0] === 'config') return ok('');
    if (command === 'rustc') return ok('rustc fixture');
    return ok('');
  };
  const env = {
    PATH: '', BRIT_BIN: brit, BRIT_BUILD_REF_BIN: buildRef, GATE_TASK: 'off',
    GATE_EVIDENCE: 'off', GATE_INPUTS: 'off', GATE_RECIPE_KEY: 'off',
    GATE_READ_SHADOW: 'on', GATE_GRADE: 'off', GATE_JENKINS_SHADOW: 'off', GATE_READ_SHADOW_BUDGET_MS: '10',
  };
  const budget = readShadowPushBudget(env, () => clockNs);
  const run = (name, readBudget = budget) => {
    const rows = [];
    let output = '';
    const project = {
      name, dir: 'fixture', manifestPath: 'build-manifest.json', steps: ['build'],
      run: { kind: 'just', recipe: 'gate' },
    };
    const status = runProject(project, false, false, {
      root, env: { ...env, GATE_READING_RUN_ID: name }, inputsPolicy: { cls: { britArgs: [] } },
      spawn, tap: false, clock: () => clockNs, readShadowBudget: readBudget,
      write: text => { output += text; }, warn: text => { output += text; }, readingCollector: rows,
      readShadowOf: (_project, _evidence, options) => {
        suiteInventory({ root, commit: current, listText: '{"groups":[]}', env: {}, spawn: options.spawn });
        return {
          line: `[gate] ${name} read-shadow: fix 1 would have held IF fix 1 were sound — decides nothing`,
          rows: [{ name: 'fix1', key: `${name}-fix1`, keyChanged: 'would have held IF fix 1 were sound' }],
        };
      },
    });
    return { status, rows, output };
  };
  const first = run('first');
  const second = run('second');
  assert.equal(first.status, 0);
  assert.equal(second.status, 0);
  assert.equal(first.rows.filter(row => row.parent === 'first').length, 1);
  assert.equal(second.rows.filter(row => row.parent === 'second').length, 0);
  assert.match(second.output, /second read-shadow: skipped for budget \(budget 10 ms exhausted in read-shadow\)/);
  assert.equal(calls.filter(call => call.command === 'git' && call.args.includes('--full-tree')).length, 2,
    'the suite inventory git runs use and exhaust the shared bounded spawn');

  const ledger = resolve(root, 'read-shadow-ledger');
  writeFileSync(ledger, '');
  clockNs = 0n;
  calls.length = 0;
  const ledgerEnv = { ...env, GATE_READ_SHADOW_BUDGET_MS: '5', GATE_READ_SHADOW_LEDGER: ledger };
  const ledgerFirst = run('ledger-first', readShadowPushBudget(ledgerEnv, () => clockNs));
  const firstRows = readFileSync(ledger, 'utf8').trim().split('\n');
  const ledgerSecond = run('ledger-second', readShadowPushBudget(ledgerEnv, () => clockNs));
  assert.equal(ledgerFirst.status, 0);
  assert.equal(ledgerSecond.status, 0);
  assert.equal(firstRows.length, 1);
  assert.match(firstRows[0], /^[0-9]+$/);
  assert.ok(Number(firstRows[0]) >= 5, 'the first runner records the budget it spent');
  assert.match(ledgerFirst.output,
    /ledger-first read-shadow: skipped for budget \(budget 5 ms exhausted in read-shadow\)/);
  assert.equal(ledgerFirst.rows.filter(row => row.parent === 'ledger-first').length, 0);
  assert.equal(ledgerSecond.rows.filter(row => row.parent === 'ledger-second').length, 0);
  assert.match(ledgerSecond.output,
    /ledger-second read-shadow: skipped for budget \(budget 5 ms exhausted in read-shadow\)/);
  assert.deepEqual(readFileSync(ledger, 'utf8').trim().split('\n'), firstRows,
    'a runner skipped by the shared budget writes no ledger row');

  writeFileSync(ledger, 'not-an-integer\n');
  const malformed = run('malformed-ledger', readShadowPushBudget(ledgerEnv, () => clockNs));
  assert.equal(malformed.status, 0);
  assert.equal(malformed.rows.filter(row => row.parent === 'malformed-ledger').length, 0);
  assert.match(malformed.output,
    /malformed-ledger read-shadow: skipped for budget \(budget 5 ms exhausted in read-shadow\)/);
  assert.equal(readFileSync(ledger, 'utf8'), 'not-an-integer\n',
    'a malformed ledger is fail-closed and receives no row');

  writeFileSync(ledger, '');
  clockNs = 0n;
  const failedAppend = run('append-failed', readShadowPushBudget(ledgerEnv, () => clockNs, {
    appendFile: () => { throw new Error('fixture append failure'); },
  }));
  assert.equal(failedAppend.status, 0);
  assert.equal(existsSync(ledger), false, 'a failed append leaves a fail-closed missing ledger');
  const afterAppendFailure = run('after-append-failure', readShadowPushBudget(ledgerEnv, () => clockNs));
  assert.match(afterAppendFailure.output,
    /after-append-failure read-shadow: skipped for budget \(budget 5 ms exhausted in read-shadow\)/);

});

test('read-shadow ledger records the whole span from ledger read to append', () => {
  let clockNs = 0n;
  let appended = null;
  const budget = readShadowPushBudget({
    GATE_READ_SHADOW: 'on', GATE_READ_SHADOW_BUDGET_MS: '20', GATE_READ_SHADOW_LEDGER: 'fixture',
  }, () => clockNs, {
    readFile: () => { clockNs += 2_000_000n; return ''; },
    appendFile: (_path, text) => { appended = text; },
  });
  budget.check('read-shadow');
  const spentBefore = budget.spentMs();
  budget.begin();
  clockNs += 1_000_000n;
  budget.end();
  clockNs += 4_000_000n;
  budget.recordSpent(budget.spentMs() - spentBefore);
  assert.equal(appended, '7\n');
});

test('a shadow\'s budget ends a program that ignores a polite stop', () => {
  const budget = readShadowPushBudget({ GATE_READ_SHADOW: 'on', GATE_READ_SHADOW_BUDGET_MS: '500' }, () => process.hrtime.bigint());
  budget.begin();
  const started = performance.now();
  assert.throws(() => budget.spawn(spawnSync, 'fence-scope', 'bash', ['-c', "trap '' TERM; sleep 4; sleep 4"]), /budget 500 ms exhausted/);
  assert.ok(performance.now() - started < 3000);
});

test('a program ended by the budget\'s own timer spends the budget, one ended by its own limit does not', () => {
  const ended = () => ({ status: null, error: Object.assign(new Error('timed out'), { code: 'ETIMEDOUT' }) });
  const open = () => {
    let clockNs = 0n;
    const budget = readShadowPushBudget({ GATE_READ_SHADOW: 'on', GATE_READ_SHADOW_BUDGET_MS: '500' }, () => clockNs);
    budget.begin();
    clockNs += 100_000n;
    // The timer is 499 ms, and the program ends 0.9 ms before the budget would.
    return { budget, run: (_command, _args, { timeout }) => { clockNs += BigInt(timeout) * 1_000_000n; return ended(); } };
  };
  const byBudget = open();
  assert.throws(() => byBudget.budget.spawn(byBudget.run, 'fence-scope', 'x', []), /budget 500 ms exhausted/);
  assert.throws(() => byBudget.budget.check('next'), /budget 500 ms exhausted/);
  const byItself = open();
  assert.equal(byItself.budget.spawn(byItself.run, 'fence-scope', 'x', [], { timeout: 50 }).error.code, 'ETIMEDOUT');
  assert.ok(byItself.budget.check('next') > 400);
});

test('a status under a shadow\'s budget holds no index.lock that its end could leave', () => {
  const root = mkdtempSync(resolve(tmpdir(), 'shadow-index-lock-'));
  try {
    const git = (cwd, ...args) => {
      const said = spawnSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@example.test', '-c', 'core.hooksPath=/dev/null', ...args], { cwd, encoding: 'utf8' });
      assert.equal(said.status, 0, said.stderr);
    };
    // Git asks the nested repository, whose monitor runs, while the outer status holds its lock.
    const nested = join(root, 'nested');
    const seen = join(root, '.git/seen');
    const monitor = join(root, '.git/monitor');
    git(root, 'init', '-q');
    git(root, 'init', '-q', nested);
    git(nested, 'commit', '-q', '--allow-empty', '-m', 'a');
    git(root, 'add', 'nested');
    writeFileSync(monitor, `#!/bin/sh\n[ -e '${root}/.git/index.lock' ] && echo locked >>'${seen}' || echo free >>'${seen}'\nexit 1\n`);
    chmodSync(monitor, 0o755);
    git(nested, 'config', 'core.fsmonitor', monitor);
    const budget = readShadowPushBudget({ GATE_READ_SHADOW: 'on', GATE_READ_SHADOW_BUDGET_MS: '60000' }, () => process.hrtime.bigint());
    budget.begin();
    for (const options of [{}, { env: { ...process.env, KEPT: 'yes' } }]) {
      assert.equal(budget.spawn(spawnSync, 'crate context', 'git', ['status', '--porcelain'], { cwd: root, ...options }).status, 0);
    }
    assert.deepEqual([...new Set(readFileSync(seen, 'utf8').trim().split('\n'))], ['free']);
    assert.equal(budget.spawn(spawnSync, 'x', 'sh', ['-c', 'echo $KEPT'], { env: { ...process.env, KEPT: 'yes' }, encoding: 'utf8' }).stdout, 'yes\n');
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test('read-shadow knob off performs no ledger I/O', () => {
  let ledgerReads = 0;
  let ledgerWrites = 0;
  const off = readShadowPushBudget({
    GATE_READ_SHADOW: 'off', GATE_GRADE: 'off', GATE_FENCE_SCOPE: 'off', GATE_JENKINS_SHADOW: 'off',
    GATE_READ_SHADOW_LEDGER: 'fixture',
  }, () => 0n, {
    readFile: () => { ledgerReads++; return ''; },
    appendFile: () => { ledgerWrites++; },
  });
  assert.equal(off, null);
  assert.equal(ledgerReads, 0);
  assert.equal(ledgerWrites, 0);
});

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');

describe('reused gate enrichment sampling', () => {
  // The trigger is exercised directly: runProject's evidence lookup and reuse decision are not
  // injectable, so a test can never stand in for decideReuse. runProject calls startEnrichSample only
  // inside its `decision.reuse` branch, after the reuse line and before `complete(0, 'reused')`.
  const commit = 'a'.repeat(40);
  const project = { name: 'fixture', dir: '.', run: { kind: 'just', recipe: 'gate' } };
  const localDecision = { reuse: true, row: { commit, attestation: { builtAt: '2026-11-25T00:00:00Z' } } };
  function sample({ knob, decision = localDecision, markers = new Set(), name = 'fixture', runId = 'enrich-run' } = {}) {
    const detached = [];
    let output = '';
    const started = startEnrichSample({
      project: { ...project, name }, gateCommit: commit, closure: 'closure-a', decision, root: '/repo',
      env: { GATE_READING_RUN_ID: runId, ...(knob === undefined ? {} : { GATE_ENRICH_SAMPLE: knob }) },
      write: text => { output += text; },
    }, {
      spawn: (command, args, options) => { detached.push({ command, args, options }); return { pid: 4242, unref() {} }; },
      markers,
    });
    return { started, output, detached };
  }

  test('enrich knob unset or off spawns nothing and writes nothing', () => {
    for (const knob of [undefined, 'off']) {
      const result = sample({ knob });
      assert.equal(result.started, false);
      assert.equal(result.detached.length, 0);
      assert.equal(result.output, '');
    }
  });

  test('enrich knob on starts one detached sample with selector args', () => {
    const result = sample({ knob: 'on' });
    assert.equal(result.started, true);
    assert.equal(result.detached.length, 1);
    const call = result.detached[0];
    assert.equal(call.command, process.execPath);
    assert.deepEqual(call.args, [
      resolve('/repo', 'genesis/orchestrator/enrich-sample.mjs'),
      '--project', 'fixture', '--commit', commit, '--closure', 'closure-a', '--root', '/repo',
    ]);
    assert.deepEqual(call.options, { detached: true, stdio: 'ignore' });
    assert.match(result.output, /\[gate\] fixture enrich-sample: started \(pid 4242\)/);
  });

  test('enrich samples only the first of two reused projects in one reading run', () => {
    const markers = new Set();
    const first = sample({ knob: 'on', markers });
    const second = sample({ knob: 'on', markers, name: 'second' });
    assert.equal(first.detached.length, 1);
    assert.equal(second.detached.length, 0);
    assert.equal(second.output, '');
  });

  test('enrich sibling reuse carries the admitted source device', () => {
    const decision = { reuse: true, independence: 'sibling', row: { commit, seconds: 12, device: 'did:key:sibling' } };
    const args = sample({ knob: 'on', decision }).detached[0].args;
    assert.equal(args[args.indexOf('--from-device') + 1], 'did:key:sibling');
    assert.ok(!args.includes('--verdict'));
  });

  test('a failed spawn writes one not-started line and starts nothing', () => {
    let output = '';
    const started = startEnrichSample({
      project, gateCommit: commit, closure: 'closure-a', decision: localDecision, root: '/repo',
      env: { GATE_ENRICH_SAMPLE: 'on', GATE_READING_RUN_ID: 'fail-run' }, write: text => { output += text; },
    }, { spawn: () => { throw new Error('no node'); }, markers: new Set() });
    assert.equal(started, false);
    assert.equal(output, '[gate] fixture enrich-sample: not started (no node)\n');
  });

  test('an asynchronous spawn error is handled and prints exactly one failure line', () => {
    let output = '';
    const handlers = new Map();
    const started = startEnrichSample({
      project, gateCommit: commit, closure: 'closure-a', decision: localDecision, root: '/repo',
      env: { GATE_ENRICH_SAMPLE: 'on', GATE_READING_RUN_ID: 'async-fail-run' },
      write: text => { output += text; },
    }, {
      spawn: () => ({ pid: undefined, once: (event, handler) => handlers.set(event, handler), unref() {} }),
      markers: new Set(),
    });
    assert.equal(started, true, 'the detached spawn call returned a child before its error event');
    assert.equal(output, '');
    handlers.get('error')(new Error('enoent'));
    assert.equal(output, '[gate] fixture enrich-sample: not started (enoent)\n');
  });

  test('sampling on and off preserves the admitted decision, verdict, run outcome and recorded seconds', () => {
    const decision = { ...localDecision, row: { ...localDecision.row } };
    const before = structuredClone(decision);
    const gateRecord = { verdict: 'green', outcome: 'reused', seconds: 12.5 };
    const off = sample({ knob: 'off', decision });
    const on = sample({ knob: 'on', decision, runId: 'equivalence-run' });
    assert.deepEqual(decision, before, 'the sampler trigger cannot mutate the reuse decision');
    assert.deepEqual(gateRecord, { verdict: 'green', outcome: 'reused', seconds: 12.5 });
    assert.equal(off.started, false);
    assert.equal(on.started, true);
    assert.equal(off.output, '');
    assert.equal(on.detached.length, 1, 'the detached enrichment is the only on/off difference');
  });
});

describe('gate step reading collector', () => {
  const base = {
    runId: '20261124T120000Z-deadbeef-123abc',
    step: 'fixture',
    key: 'reason says \"quoted\" and \\ escaped',
    keyChanged: 'no',
    status: 'green',
    seconds: 4.25,
    waitedSeconds: 1.5,
    leaseWaitedSeconds: 0.75,
    synthesized: false,
    startedAt: '2026-11-24T12:00:00.000Z',
    endedAt: '2026-11-24T12:00:06.000Z',
  };

  for (const [outcome, seconds, status] of [['ran', 4.25, 'green'], ['reused', 0.125, 'green'], ['skipped', 0.05, 'none']]) {
    test(`builds the native ${outcome} JSON row`, () => {
      const row = gateReadingRow({ ...base, outcome, seconds, status, at: base.endedAt });
      assert.deepEqual(row, {
        measure: 'gate-step-reading@1',
        value: seconds,
        unit: 'seconds',
        run_id: base.runId,
        step: 'fixture',
        key: base.key,
        key_changed: 'no',
        status,
        outcome,
        waited_seconds: 1.5,
        lease_waited_seconds: 0.75,
        synthesized: false,
        started_at: base.startedAt,
        ended_at: base.endedAt,
        at: base.endedAt,
      });
    });
  }

  test('collects in memory and appends every row with one bounded native call', () => {
    const collector = [];
    emitGateReading({ ...base, outcome: 'ran', at: base.endedAt }, { collector, env: {} });
    emitGateReading({ ...base, step: 'second', outcome: 'skipped', at: base.endedAt }, { collector, env: {} });
    const calls = [];
    let rendered = '';
    appendGateReadings(collector, {
      root: ROOT,
      env: { EPR_BIN: 'fixture-epr' },
      spawn: (command, args, options) => {
        const call = { command, args, options };
        if (args.includes('append')) call.rows = readFileSync(args[args.indexOf('--from') + 1], 'utf8');
        calls.push(call);
        return { status: 0, stdout: args.includes('--crate-shadow') ? '[crate-shadow] fixture\n' : '' };
      },
      write: text => { rendered += text; },
    });
    const call = calls[0];
    assert.equal(call.command, 'timeout');
    assert.deepEqual(call.args.slice(0, 7), ['-k', '1', '5', 'fixture-epr', 'flow', 'reading', 'append']);
    const rows = call.rows.trim().split('\n').map(line => JSON.parse(line));
    assert.equal(rows.length, 2);
    assert.equal(rows[0].key, 'reason says "quoted" and \\ escaped');
    assert.deepEqual(calls[1].args.slice(3), [
      'fixture-epr', 'flow', 'report', 'reading', '--crate-shadow', '--run', base.runId, '--root', ROOT,
    ]);
    assert.equal(rendered, '[crate-shadow] fixture\n');
  });

  test('a failed native append is one warning and never throws', () => {
    const warnings = [];
    assert.doesNotThrow(() => appendGateReadings([gateReadingRow({ ...base, outcome: 'ran' })], {
      root: ROOT,
      env: { EPR_BIN: 'fixture-epr' },
      spawn: () => ({ status: 9 }),
      warn: line => warnings.push(line),
    }));
    assert.deepEqual(warnings, ['[gate-reading] run readings dropped (exit 9)\n']);
  });

  test('a contended native append is one drop line carrying its reason', () => {
    const warnings = [];
    appendGateReadings([gateReadingRow({ ...base, outcome: 'ran' })], {
      root: ROOT,
      env: { EPR_BIN: 'fixture-epr' },
      spawn: () => ({
        status: 3,
        stderr: 'reading append dropped 1 row(s): the device-local reading lock stayed busy\n',
      }),
      warn: line => warnings.push(line),
    });
    assert.deepEqual(warnings, [
      '[gate-reading] run readings dropped (exit 3: reading append dropped 1 row(s): the device-local reading lock stayed busy)\n',
    ]);
  });

  test('under a push with no scratch file, runners collect nothing and never append', () => {
    const collector = [];
    const env = { GATE_READING_PUSH: '1', GATE_READING_RUN_ID: 'push' };
    emitGateReading({ ...base, outcome: 'ran', at: base.endedAt }, { collector, env });
    assert.deepEqual(collector, []);
    let spawned = 0;
    const warnings = [];
    appendGateReadings([gateReadingRow({ ...base, outcome: 'ran' })], {
      root: ROOT,
      env,
      spawn: () => { spawned += 1; return { status: 0 }; },
      warn: line => warnings.push(line),
    });
    assert.equal(spawned, 0, 'the hook owns the one append under a push');
    assert.deepEqual(warnings, [], 'the hook, not each runner, reports the drop');
  });

  test('unwritable and unremovable telemetry scratch never throws', () => {
    const row = gateReadingRow({ ...base, outcome: 'ran' });
    for (const overrides of [
      { makeScratch: () => { throw new Error('cannot create'); } },
      { writeRows: () => { throw new Error('cannot write'); } },
      { removeScratch: () => { throw new Error('cannot remove'); } },
    ]) {
      assert.doesNotThrow(() => appendGateReadings([row], {
        root: ROOT,
        env: { EPR_BIN: 'fixture-epr' },
        spawn: () => ({ status: 0 }),
        warn: () => {},
        ...overrides,
      }));
    }
  });

  test('an unwritable pre-push scratch file cannot change the project verdict', () => {
    const project = { name: 'fixture', dir: 'fixture', steps: ['build'], run: { kind: 'just', recipe: 'gate' } };
    const status = runProject(project, false, false, {
      root: ROOT,
      env: { GATE_READING_ROWS: '/unwritable/rows.jsonl', GATE_READING_RUN_ID: 'push' },
      spawn: () => ({ status: 23, stdout: '', stderr: '' }),
      write: () => {},
    });
    assert.equal(status, 23);
  });

  test('gate-steps lines parse into steps; a line of any other shape is skipped', () => {
    assert.deepEqual(parseStepTimes('fmt\t0\t10.5\t12\nlint\t101\t12\t20.25\n'), [
      { name: 'fmt', exit: 0, started: 10.5, ended: 12 },
      { name: 'lint', exit: 101, started: 12, ended: 20.25 },
    ]);
    for (const bad of ['', 'fmt\t0\t10', 'f m t\t0\t1\t2', 'fmt\tx\t1\t2', 'fmt\t0\t5\t4', 'fmt\t0\tNaN\t2',
      'fmt\t0\t0\t2', 'fmt\t1234\t1\t2']) {
      assert.deepEqual(parseStepTimes(bad), [], JSON.stringify(bad));
    }
  });

  test('each recipe step becomes one reading row named <project>:<step>, with its own seconds and status', () => {
    const dir = mkdtempSync(resolve(tmpdir(), 'step-readings-'));
    const rows = resolve(dir, 'rows.jsonl');
    const project = { name: 'fixture', dir: 'fixture', steps: ['build'], run: { kind: 'just', recipe: 'gate' } };
    let handed = null;
    try {
      const status = runProject(project, false, false, {
        root: ROOT,
        env: { GATE_READING_ROWS: rows, GATE_READING_RUN_ID: 'push', GATE_EVIDENCE: 'off', GATE_TASK: 'off' },
        spawn: (command, args, options) => {
          if (command === 'bash' && String(args[0]).endsWith('/run-local-gate.sh')) {
            handed = options.env.GATE_STEP_TIMES;
            writeFileSync(handed, 'fmt\t0\t1795500000\t1795500002.5\ntest\t1\t1795500002.5\t1795500010\n');
            return { status: 1, stdout: '', stderr: '' };
          }
          return { status: 23, stdout: '', stderr: '' };
        },
        write: () => {},
      });
      assert.equal(status, 1, 'the verdict is the recipe exit, unchanged by step telemetry');
      assert.ok(handed, 'the recipe is handed a step-times file');
      assert.throws(() => readFileSync(handed), 'the step-times file is removed after the run');
      const read = readFileSync(rows, 'utf8').trim().split('\n').map(line => JSON.parse(line));
      const steps = read.filter(row => row.step.startsWith('fixture:'));
      assert.deepEqual(steps.map(row => [row.step, row.parent, row.status, row.outcome, row.value]), [
        ['fixture:fmt', 'fixture', 'green', 'ran', 2.5],
        ['fixture:test', 'fixture', 'red', 'ran', 7.5],
      ]);
      assert.equal(Object.hasOwn(read.find(row => row.step === 'fixture'), 'parent'), false,
        'a project row carries no parent');
      assert.equal(steps[0].started_at, new Date(1795500000 * 1000).toISOString());
      assert.equal(read.filter(row => row.step === 'fixture').length, 1, 'the project row stays');
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test('an eprfs recipe emits apportioned crate rows; reused and reading-off runs emit none', () => {
    const root = mkdtempSync(resolve(tmpdir(), 'crate-step-readings-'));
    const rows = resolve(root, 'rows.jsonl');
    mkdirSync(resolve(root, 'genesis/agentic'), { recursive: true });
    writeFileSync(resolve(root, 'genesis/agentic/pool-policy.json'), JSON.stringify({
      gate_narrow: { projects: ['eprfs'] },
      gate_reuse: { projects: ['eprfs'] },
    }));
    const names = ['leaf', 'mid', 'top', 'unrelated'];
    const deps = { leaf: [], mid: ['leaf'], top: ['mid'], unrelated: [] };
    const metadata = {
      packages: names.map(name => ({
        id: name, name, manifest_path: resolve(root, 'ws', name, 'Cargo.toml'),
      })),
      workspace_members: [...names],
      resolve: { nodes: names.map(name => ({
        id: name, features: [], deps: deps[name].map(pkg => ({ pkg })),
      })) },
    };
    const project = {
      name: 'eprfs', dir: 'ws', steps: ['build'],
      run: { kind: 'root-just', recipe: '_gate-eprfs', cargo: { workspace: 'ws', rustflags: '' } },
    };
    let recipeStatus = 1;
    let cargoCalls = 0;
    let dirty = '';
    const spawn = (command, args, options = {}) => {
      if (command === 'rustc') return { status: 0, stdout: 'rustc fixture\nhost: fixture-host\n' };
      if (command === 'cargo') {
        cargoCalls += 1;
        return { status: 0, stdout: JSON.stringify(metadata) };
      }
      if (command === 'git') {
        const target = String(args.at(-1));
        if (args[0] === 'status') return { status: 0, stdout: dirty };
        if (target.endsWith('^{commit}')) return { status: 0, stdout: `${'a'.repeat(40)}\n` };
        if (args[0] === 'show') return { status: 0, stdout: 'fixture lock bytes' };
        return { status: 0, stdout: `${'b'.repeat(40)}\n` };
      }
      if (command === 'bash' && String(args[0]).endsWith('/rust-style.sh')) return { status: 0 };
      if (command === 'bash' && String(args[0]).endsWith('/run-local-gate.sh')) {
        if (options.env.GATE_STEP_TIMES) {
          writeFileSync(options.env.GATE_STEP_TIMES,
            'fmt\t0\t1795500000\t1795500002\ntest\t1\t1795500002\t1795500010\n');
        }
        return { status: recipeStatus, stdout: '', stderr: '' };
      }
      return { status: 0, stdout: '', stderr: '' };
    };
    const baseEnv = {
      PATH: '', EPR_BIN: 'fixture-epr', GATE_READING_ROWS: rows,
      GATE_READING_RUN_ID: 'crate-run', GATE_EVIDENCE: 'off', GATE_TASK: 'off',
    };
    try {
      const status = runProject(project, false, false, {
        root, env: baseEnv, spawn, write: () => {}, readsOf: () => ['fixtures/shared.json'],
      });
      assert.equal(status, 1);
      assert.equal(cargoCalls, 1, 'the narrowing graph is loaded once for selection and crate keys');
      const read = readFileSync(rows, 'utf8').trim().split('\n').map(line => JSON.parse(line));
      const crateRows = read.filter(row => /^eprfs:(fmt|test):/.test(row.step));
      assert.equal(crateRows.length, 8);
      assert.ok(crateRows.filter(row => row.parent === 'eprfs:fmt').every(row =>
        row.status === 'green' && row.value === 0));
      assert.ok(crateRows.filter(row => row.parent === 'eprfs:test').every(row =>
        row.status === 'red' && row.value === 0));
      assert.notEqual(
        crateRows.find(row => row.step === 'eprfs:fmt:leaf').key,
        crateRows.find(row => row.step === 'eprfs:test:leaf').key,
        'the step is part of every crate key',
      );

      // A reused run returns before any step or crate row is emitted, so it records none by
      // construction. A dirty crate tree records none either: its keys would name code that never ran.
      writeFileSync(rows, '');
      recipeStatus = 0;
      dirty = ' M ws/leaf/src/lib.rs\n';
      assert.equal(runProject(project, false, false, {
        root, env: { ...baseEnv, GATE_READING_RUN_ID: 'dirty' }, spawn, write: () => {},
        readsOf: () => ['fixtures/shared.json'],
      }), 0);
      assert.equal(
        readFileSync(rows, 'utf8').trim().split('\n').filter(Boolean)
          .map(line => JSON.parse(line)).filter(row => /^eprfs:.+:.+/.test(row.step)).length,
        0,
        'a dirty crate tree records no crate rows',
      );
      dirty = '';

      writeFileSync(rows, '');
      const beforeOff = cargoCalls;
      assert.equal(runProject(project, false, false, {
        root,
        env: { ...baseEnv, GATE_READING: 'off', GATE_READING_RUN_ID: 'off' },
        spawn,
        write: () => {},
        readsOf: () => ['fixtures/shared.json'],
      }), 0);
      assert.equal(cargoCalls, beforeOff, 'reading off does not load metadata for crate telemetry');
      assert.equal(readFileSync(rows, 'utf8'), '');
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  test('only workspace-wide eprfs steps emit zero-second crate rows', () => {
    const collector = [];
    const metadata = {
      packages: [{ id: 'member', name: 'member', manifest_path: '/repo/member/Cargo.toml' }],
      workspace_members: ['member'],
      resolve: { nodes: [{ id: 'member', features: [], deps: [] }] },
    };
    emitStepReadings('eprfs', base,
      'fmt\t0\t1\t2\nprecheck\t0\t2\t3\nbins\t0\t3\t4\nark\t0\t4\t5\nunknown\t0\t5\t6\n', {
        env: {}, collector,
        crateContext: {
          metadata, treeOf: () => 'tree', toolchain: 'toolchain', lockDigest: 'lock',
          outsideReadsDigest: 'reads', workspaceConfigDigest: 'workspace-config',
          recipeDigest: 'recipe', cargoEnv: {},
        },
      });
    const crateRows = collector.filter(row => row.parent?.split(':').length === 2);
    assert.deepEqual(crateRows.map(row => [row.step, row.value]), [['eprfs:fmt:member', 0]]);
    assert.equal(collector.length, 6, 'five parent rows and one eligible crate row');
  });

  test('a crate-key failure on the second step emits no crate rows from either step', () => {
    const collector = [];
    const lines = [];
    let trees = 0;
    const metadata = {
      packages: [{ id: 'member', name: 'member', manifest_path: '/repo/member/Cargo.toml' }],
      workspace_members: ['member'],
      resolve: { nodes: [{ id: 'member', features: [], deps: [] }] },
    };
    emitStepReadings('eprfs', base, 'fmt\t0\t1\t2\nlint\t0\t2\t3\n', {
      env: {}, collector, write: line => lines.push(line),
      crateContext: {
        metadata,
        treeOf: () => {
          trees += 1;
          if (trees === 2) throw new Error('second-step tree failed');
          return 'tree';
        },
        toolchain: 'toolchain', lockDigest: 'lock', outsideReadsDigest: 'reads',
        workspaceConfigDigest: 'workspace-config', recipeDigest: 'recipe', cargoEnv: {},
      },
    });
    assert.equal(collector.filter(row => row.parent?.split(':').length === 2).length, 0);
    assert.equal(collector.length, 2, 'parent step rows remain unconditional');
    assert.deepEqual(lines, [
      '[gate] eprfs crate-shadow: dropped (second-step tree failed); no crate rows\n',
    ]);
  });

  function timedCrateRun({ budgetMs, cargoAdvanceNs, rustcAdvanceNs = 0n, recipeAdvanceNs = 0n,
    slotWaitSeconds = null, injectReads = true }) {
    const root = mkdtempSync(resolve(tmpdir(), 'crate-shadow-budget-'));
    const rows = resolve(root, 'rows.jsonl');
    const changed = resolve(root, 'changed.txt');
    mkdirSync(resolve(root, 'genesis/agentic'), { recursive: true });
    writeFileSync(resolve(root, 'genesis/agentic/pool-policy.json'), JSON.stringify({
      gate_narrow: { projects: ['eprfs'] }, gate_reuse: { projects: [] },
    }));
    writeFileSync(changed, 'ws/member/src/lib.rs\n');
    const metadata = {
      packages: [{ id: 'member', name: 'member', manifest_path: resolve(root, 'ws/member/Cargo.toml') }],
      workspace_members: ['member'],
      resolve: { nodes: [{ id: 'member', features: [], deps: [] }] },
    };
    const project = {
      name: 'eprfs', dir: 'ws', steps: ['build'],
      run: { kind: 'root-just', recipe: '_gate-eprfs', cargo: { workspace: 'ws', rustflags: '' } },
    };
    let now = 0n;
    let readScans = 0;
    const calls = [];
    const output = [];
    const spawn = (command, args, options = {}) => {
      calls.push({ command, args, options });
      if (command === 'rustc') {
        now += rustcAdvanceNs;
        return { status: 0, stdout: 'rustc fixture\nhost: fixture-host\n' };
      }
      if (command === 'cargo') {
        now += cargoAdvanceNs;
        return { status: 0, stdout: JSON.stringify(metadata) };
      }
      if (command === 'git') {
        if (args[0] === 'status') return { status: 0, stdout: '' };
        if (args[0] === 'show') return { status: 0, stdout: 'lock' };
        if (String(args.at(-1)).endsWith('^{commit}')) return { status: 0, stdout: `${'a'.repeat(40)}\n` };
        return { status: 0, stdout: `${'b'.repeat(40)}\n` };
      }
      if (command === 'bash' && String(args[0]).endsWith('/rust-style.sh')) return { status: 0 };
      if (command === 'bash' && String(args[0]).endsWith('/run-local-gate.sh')) {
        writeFileSync(options.env.GATE_STEP_TIMES, 'fmt\t0\t1795500000\t1795500002\n');
        if (slotWaitSeconds !== null) writeFileSync(args.at(-2), `${slotWaitSeconds}\tproject=incumbent pid=42\n`);
        now += recipeAdvanceNs;
        return { status: 7, stdout: '', stderr: '' };
      }
      return { status: 0, stdout: '', stderr: '' };
    };
    const status = runProject(project, false, false, {
      root,
      env: {
        PATH: '', EPR_BIN: 'fixture-epr', GATE_READING_ROWS: rows,
        GATE_READING_RUN_ID: 'budget-run', GATE_EVIDENCE: 'off', GATE_TASK: 'off',
        GATE_NARROW_BASE: 'ok', GATE_CHANGED_FILES: changed,
        GATE_CRATE_SHADOW_BUDGET_MS: String(budgetMs),
      },
      spawn, clock: () => now, write: line => output.push(line),
      readsOf: injectReads ? () => { readScans += 1; return ['fixtures/shared.json']; } : undefined,
    });
    const readings = readFileSync(rows, 'utf8').trim().split('\n').filter(Boolean).map(line => JSON.parse(line));
    return { root, rows, status, calls, output, readings, readScans };
  }

  test('metadata shadow time is excluded from the recorded gate duration', () => {
    const result = timedCrateRun({ budgetMs: 60_000, cargoAdvanceNs: 5_000_000_000n });
    try {
      assert.equal(result.status, 7);
      const cycle = result.calls.find(call =>
        call.command === 'fixture-epr' && call.args.includes('gate-cycle-seconds@1'));
      assert.ok(cycle, 'recordCycle writes its native observation');
      assert.equal(cycle.args[cycle.args.indexOf('--value') + 1], '0');
      assert.equal(result.readScans, 1, 'selection and crate context share the member read-set cache');
    } finally {
      rmSync(result.root, { recursive: true, force: true });
    }
  });

  test('slot wait is its own reading and is excluded from cycle and gate seconds', () => {
    const result = timedCrateRun({
      budgetMs: 60_000,
      cargoAdvanceNs: 0n,
      recipeAdvanceNs: 5_000_000_000n,
      slotWaitSeconds: 2,
    });
    try {
      assert.equal(result.status, 7);
      const cycle = result.calls.find(call =>
        call.command === 'fixture-epr' && call.args.includes('gate-cycle-seconds@1'));
      assert.equal(cycle.args[cycle.args.indexOf('--value') + 1], '3');
      const main = result.readings.find(row => row.step === 'eprfs');
      assert.deepEqual({ seconds: main.value, waited: main.waited_seconds }, { seconds: 3, waited: 2 });
      const wait = result.readings.find(row => row.step === 'eprfs:slot-wait');
      assert.deepEqual({ seconds: wait.value, status: wait.status, outcome: wait.outcome },
        { seconds: 2, status: 'none', outcome: 'ran' });
    } finally {
      rmSync(result.root, { recursive: true, force: true });
    }
  });

  test('an uncontended slot records no wait reading and subtracts no phantom wait', () => {
    const result = timedCrateRun({
      budgetMs: 60_000,
      cargoAdvanceNs: 0n,
      recipeAdvanceNs: 5_000_000_000n,
    });
    try {
      const main = result.readings.find(row => row.step === 'eprfs');
      assert.deepEqual({ seconds: main.value, waited: main.waited_seconds }, { seconds: 5, waited: 0 });
      assert.equal(result.readings.some(row => row.step === 'eprfs:slot-wait'), false);
    } finally {
      rmSync(result.root, { recursive: true, force: true });
    }
  });

  test('one exhausted shadow budget line drops every crate row without changing the exit', () => {
    const result = timedCrateRun({ budgetMs: 10, cargoAdvanceNs: 10_000_000n });
    try {
      assert.equal(result.status, 7);
      assert.deepEqual(result.output.filter(line => line.includes('crate-shadow: dropped')), [
        '[gate] eprfs crate-shadow: dropped (budget 10 ms exhausted in metadata); no crate rows\n',
      ]);
      assert.ok(result.output.includes(
        '[gate] eprfs narrow (shadow): full workspace — metadata unavailable\n',
      ));
      assert.equal(result.readings.filter(row => /^eprfs:[^:]+:[^:]+$/.test(row.step)).length, 0);
      assert.equal(result.readings.filter(row => row.step === 'eprfs:fmt').length, 1,
        'parent rows still emit');
      assert.equal(result.calls.find(call => call.command === 'cargo').options.timeout, 10,
        'the shared remainder caps the metadata spawn timeout');
    } finally {
      rmSync(result.root, { recursive: true, force: true });
    }
  });

  test('the recipe between the shadow spans spends none of the shadow budget', () => {
    // Ten minutes of recipe against a one-second budget: only shadow work counts, so the crate
    // rows written after the recipe survive (review of v3: the deadline ran through the gate).
    const result = timedCrateRun({ budgetMs: 1000, cargoAdvanceNs: 0n, recipeAdvanceNs: 600_000_000_000n });
    try {
      assert.equal(result.status, 7);
      assert.deepEqual(result.output.filter(line => line.includes('crate-shadow: dropped')), []);
      assert.equal(result.readings.filter(row => row.step === 'eprfs:fmt:member').length, 1);
    } finally {
      rmSync(result.root, { recursive: true, force: true });
    }
  });

  test('a fractional remainder reaches spawnSync as a whole millisecond', () => {
    // 2.5 ms spent in rustc leaves 7.5 ms of a 10 ms budget; Node rejects a fractional timeout.
    const result = timedCrateRun({ budgetMs: 10, cargoAdvanceNs: 0n, rustcAdvanceNs: 2_500_000n });
    try {
      const timeouts = result.calls.filter(call => Number.isFinite(call.options?.timeout))
        .map(call => call.options.timeout);
      assert.ok(timeouts.length > 0);
      assert.ok(timeouts.every(value => Number.isInteger(value) && value >= 1), String(timeouts));
      assert.equal(result.calls.find(call => call.command === 'cargo').options.timeout, 7);
    } finally {
      rmSync(result.root, { recursive: true, force: true });
    }
  });

  test('member scans list the repository once, under the shadow budget', () => {
    const result = timedCrateRun({ budgetMs: 60_000, cargoAdvanceNs: 0n, injectReads: false });
    try {
      const listings = result.calls.filter(call => call.command === 'git' && call.args[0] === 'ls-files');
      assert.equal(listings.length, 1, 'one listing serves selection and the crate context');
      assert.ok(Number.isInteger(listings[0].options.timeout) && listings[0].options.timeout <= 60_000,
        'the listing subprocess carries the remaining budget as its timeout');
    } finally {
      rmSync(result.root, { recursive: true, force: true });
    }
  });

  test('crate context reads workspace and recipe configuration through budgeted git calls', () => {
    const result = timedCrateRun({ budgetMs: 60_000, cargoAdvanceNs: 0n });
    try {
      const commit = 'a'.repeat(40);
      const objectCalls = result.calls.filter(call =>
        call.command === 'git' && call.args[0] === 'rev-parse' && String(call.args.at(-1)).startsWith(`${commit}:`));
      const objects = objectCalls.map(call => call.args.at(-1));
      for (const path of [
        'ws/Cargo.toml', 'ws/.cargo/config.toml', '.cargo/config.toml',
        'justfile', 'genesis/orchestrator/gate-steps.sh',
        'genesis/orchestrator/cargo-lint.mjs', 'genesis/orchestrator/run-local-gate.sh',
      ]) {
        assert.ok(objects.includes(`${commit}:${path}`), path);
      }
      assert.ok(objectCalls.every(call => Number.isInteger(call.options.timeout) && call.options.timeout > 0),
        'every object read uses the shared shadow budget');
    } finally {
      rmSync(result.root, { recursive: true, force: true });
    }
  });

  test('GATE_READING=off hands the recipe no step-times file', () => {
    const project = { name: 'fixture', dir: 'fixture', steps: ['build'], run: { kind: 'just', recipe: 'gate' } };
    let seen = 'unset';
    runProject(project, false, false, {
      root: ROOT,
      env: { GATE_READING: 'off', GATE_STEP_TIMES: '/inherited/steps.tsv', GATE_EVIDENCE: 'off', GATE_TASK: 'off' },
      spawn: (command, args, options) => {
        if (command === 'bash' && String(args[0]).endsWith('/run-local-gate.sh')) seen = options.env.GATE_STEP_TIMES;
        return { status: 0, stdout: '', stderr: '' };
      },
      write: () => {},
    });
    assert.equal(seen, undefined, 'no file, and an inherited path is not passed on');
  });

  test('GATE_READING=off suppresses collection and the native call', () => {
    let spawned = false;
    const warnings = [];
    const collector = [];
    emitGateReading({ ...base, outcome: 'ran' }, {
      collector,
      env: { GATE_READING: 'off' },
    });
    appendGateReadings(collector, {
      root: ROOT,
      env: { GATE_READING: 'off' },
      spawn: () => { spawned = true; },
      warn: line => warnings.push(line),
    });
    assert.deepEqual(collector, []);
    assert.equal(spawned, false);
    assert.deepEqual(warnings, []);
  });
});

// projectsForChanges re-walks the whole tree for build-manifest.json on every call (~1 s here,
// dozens of calls). A selection that asks no oracle of the tree (path mode, or an injected rakia)
// reads nothing but those manifests, so such calls read MANIFESTS: this repository's manifests
// copied once, byte for byte, at their own paths, and held equal to the real walk below. Calls
// that may ask the real rakia keep ROOT.
const MANIFESTS = mkdtempSync(resolve(tmpdir(), 'gate-runner-manifests-'));
for (const path of discoverManifests(ROOT)) {
  mkdirSync(dirname(resolve(MANIFESTS, path)), { recursive: true });
  writeFileSync(resolve(MANIFESTS, path), readFileSync(resolve(ROOT, path)));
}
after(() => rmSync(MANIFESTS, { recursive: true, force: true }));

test("the manifest mirror is this repository's build graph", () => {
  assert.deepStrictEqual(loadManifests(MANIFESTS), loadManifests(ROOT));
});

describe('gate expectations and feature-branch CI deferral', () => {
  const project = { name: 'fixture', dir: 'fixture', steps: ['build'], run: { kind: 'just', recipe: 'gate' } };
  const rows = Array.from({ length: 10 }, (_, i) => ({
    project: project.name, subject: 'fixture/justfile', value: 660,
    kind: 'full-gate', exit: 'ok', occurredAt: new Date(Date.UTC(2026, 9, 1, 0, i)).toISOString(),
  }));
  const pushEnv = {
    GATE_RUN_KIND: 'pre-push',
    GATE_PUSH_TARGETS: ' refs/heads/feat-cost\trefs/heads/feat-other ',
    GATE_PUSH_BRANCHES: ' feat-cost\nfeat-other ',
  };
  const expected = '[gate] fixture: expect ~11 min (p90 11 min, max 11 min; 10 runs) · failed locally 0 of last 10';

  function fixture(t, { samples = rows, projects = [project], eprStatus = 0 } = {}) {
    const root = mkdtempSync(resolve(tmpdir(), 'gate-cost-runner-'));
    t.after(() => rmSync(root, { recursive: true, force: true }));
    for (const p of projects) {
      mkdirSync(resolve(root, p.dir), { recursive: true });
      writeFileSync(resolve(root, p.dir, 'justfile'), 'gate:\n');
    }
    writeFileSync(resolve(root, 'build-manifest.json'), JSON.stringify({
      pipeline: 'fixture', steps: { build: {} },
      gate: { projects: Object.fromEntries(projects.map(p => [p.name, p])) },
    }));
    mkdirSync(resolve(root, '.eprfs/status'), { recursive: true });
    const flowsPath = resolve(root, '.eprfs/status/flows.jsonl');
    writeFileSync(flowsPath, samples.map(row => JSON.stringify({ cid: row.cid, record: {
      occurredAt: row.occurredAt,
      classifiedAs: ['run:observation', row.subject, 'measure:gate-cycle-seconds@1',
        `value:${row.value}`, `env:run-kind=${row.kind}`, `env:exit=${row.exit}`,
        ...(row.project === undefined ? [] : [`env:project=${row.project}`])],
    } })).join('\n'));
    return {
      root,
      flowsPath,
      run(gate = project, env = pushEnv, printOnly = false, namesOnly = false) {
        const calls = [];
        const readings = [];
        let output = '';
        const status = runProject(gate, printOnly, namesOnly, {
          root, env: { PATH: '', EPR_BIN: 'fixture-epr', ...env },
          readingCollector: readings,
          write: text => { output += text; },
          spawn: (command, args) => {
            calls.push({ command, args });
            return { status: command === 'fixture-epr' ? eprStatus : 7, stdout: '', stderr: '' };
          },
        });
        return { status, output, calls, readings };
      },
    };
  }

  test('the pure decision formats fixture costs and splits push refs on whitespace', () => {
    const decision = costLineAndDefer(project, { rows, env: pushEnv });
    assert.equal(decision.line, expected);
    assert.equal(decision.defer, true);
  });

  test('a qualifying feat push writes the expectation and returns zero without spawning the recipe or evidence', t => {
    const result = fixture(t).run();
    assert.equal(result.status, 0);
    assert.ok(result.output.startsWith(`\n[gate] fixture (fixture)\n${expected}\n`));
    assert.match(result.output, /\[gate\] fixture deferred to CI: feature-branch CI covers this push/);
    assert.doesNotMatch(result.output, /evidence:/);
    assert.equal(result.calls.length, 1, 'only the cycle observation is spawned');
    assert.equal(result.calls[0].command, 'fixture-epr');
    assert.deepEqual(result.calls[0].args.slice(0, 4), ['flow', 'note', '--kind', 'observation']);
    assert.ok(result.calls[0].args.includes('run-kind=deferred'));
    assert.ok(result.calls[0].args.includes('exit=ok'));
    assert.ok(result.calls[0].args.includes('project=fixture'));
    assert.ok(!result.calls[0].args.some(arg => /^(cpu_s|throttled_s|rss_peak_bytes|memory_high_events|io_full_pct_max)=/.test(arg)),
      'a deferred run has no measured cost');
  });

  test('collecting a reading cannot change a skipped project status', t => {
    const result = fixture(t, { eprStatus: 9 }).run(project, {
      ...pushEnv,
      GATE_READING_RUN_ID: 'fixture-run',
    });
    assert.equal(result.status, 0);
    assert.equal(result.readings.length, 1);
    assert.equal(result.readings[0].run_id, 'fixture-run');
    assert.equal(result.readings[0].outcome, 'skipped');
    assert.equal(result.calls.filter(call => call.command === 'fixture-epr').length, 1,
      'only the existing cycle observation is spawned by runProject');
  });

  test('readings on and off leave selection, reuse decision, verdict and exit identical', t => {
    const fx = fixture(t, { samples: [] });
    const selected = selectGateProjects(loadGateRegistry(fx.root), 'fixture');
    const run = reading => fx.run(selected[0], {
      ...pushEnv,
      GATE_DEFER: 'off',
      GATE_EVIDENCE: 'reuse',
      GATE_READING: reading,
      GATE_READING_RUN_ID: 'equivalence',
    });
    const on = run('on');
    const off = run('off');
    assert.deepEqual(selected.map(project => project.name), ['fixture']);
    assert.equal(on.status, off.status);
    assert.equal(on.output, off.output);
    assert.deepEqual(
      on.calls.map(call => [call.command, call.args]),
      off.calls.map(call => [call.command, call.args]),
    );
    assert.equal(on.readings.length, 1);
    assert.equal(off.readings.length, 0);
    assert.match(on.output, /not reused: project not enabled for reuse/);
  });

  for (const [name, gate, env, reason] of [
    ['a dev target', project, { ...pushEnv, GATE_PUSH_TARGETS: 'refs/heads/feat-cost refs/heads/dev', GATE_PUSH_BRANCHES: 'feat-cost dev' }, /refs\/heads\/dev requires local gates/],
    ['a main target', project, { ...pushEnv, GATE_PUSH_TARGETS: 'refs/heads/main', GATE_PUSH_BRANCHES: 'main' }, /refs\/heads\/main requires local gates/],
    ['empty pipeline steps', { ...project, steps: [] }, pushEnv, /no CI pipeline steps/],
    ['missing pipeline steps', { ...project, steps: undefined }, pushEnv, /no CI pipeline steps/],
    ['a full-gate run', project, { ...pushEnv, GATE_RUN_KIND: 'full-gate' }, /only pre-push runs defer/],
    ['an undeclared run kind', project, { ...pushEnv, GATE_RUN_KIND: undefined }, /only pre-push runs defer/],
    ['a tag push', project, { ...pushEnv, GATE_PUSH_TARGETS: 'refs/tags/v1', GATE_PUSH_BRANCHES: '' }, /no CI branch supplied/],
  ]) {
    test(`${name} never defers and prints no refusal noise`, t => {
      const decision = costLineAndDefer(gate, { rows, env });
      assert.equal(decision.defer, false);
      assert.match(decision.why, reason);
      const result = fixture(t).run(gate, env);
      assert.equal(result.status, 7, 'the recipe result is returned');
      assert.ok(result.output.includes(expected));
      assert.doesNotMatch(result.output, /deferred to CI/);
      assert.ok(!result.output.includes(decision.why));
      assert.ok(result.calls.some(call => call.command === 'bash' && call.args[0].endsWith('/run-local-gate.sh')));
      assert.ok(result.calls.some(call => call.command === 'fixture-epr' && call.args.includes('exit=fail')));
    });
  }

  test('cycle rows are read once for multiple projects in the same process', t => {
    const other = { ...project, name: 'other' };
    const f = fixture(t, { projects: [project, other], samples: [...rows, ...rows.map(row => ({ ...row, project: 'other' }))] });
    assert.equal(f.run().status, 0);
    rmSync(f.flowsPath);
    const result = f.run(other);
    assert.equal(result.status, 0);
    assert.ok(result.output.includes(expected.replace('fixture:', 'other:')));
  });

  test('main, sibling and current ledgers deduplicate rows and retain append order despite older author dates', t => {
    const main = fixture(t, { samples: Array.from({ length: 25 }, (_, i) => ({
      ...rows[0], cid: `main-${i}`, value: i < 15 ? 9000 : 660, exit: i < 5 ? 'fail' : 'ok',
      occurredAt: new Date(Date.UTC(2026, 9, 25, 0, 25 - i)).toISOString(),
    })) });
    const current = fixture(t, { samples: [
      { ...rows[0], value: 1200 },
      { ...rows[0], exit: 'fail' },
    ] });
    const commonDir = resolve(main.root, '.git');
    const gitDir = resolve(commonDir, 'worktrees/fixture');
    for (const dir of ['objects', 'refs', 'worktrees/fixture']) {
      mkdirSync(resolve(commonDir, dir), { recursive: true });
    }
    writeFileSync(resolve(commonDir, 'HEAD'), 'ref: refs/heads/main\n');
    writeFileSync(resolve(gitDir, 'HEAD'), 'ref: refs/heads/fixture\n');
    writeFileSync(resolve(gitDir, 'commondir'), '../..\n');
    writeFileSync(resolve(gitDir, 'gitdir'), `${resolve(current.root, '.git')}\n`);
    writeFileSync(resolve(current.root, '.git'), `gitdir: ${gitDir}\n`);

    const mainRows = readFileSync(main.flowsPath, 'utf8');
    const currentRows = readFileSync(current.flowsPath, 'utf8');
    const siblingPath = resolve(main.root, '.worktrees/sibling/.eprfs/status/flows.jsonl');
    mkdirSync(dirname(siblingPath), { recursive: true });
    const siblingRow = JSON.stringify({ cid: 'sibling-run', record: {
      occurredAt: '2026-09-30T00:00:00Z',
      classifiedAs: ['run:observation', 'fixture/justfile', 'measure:gate-cycle-seconds@1',
        'value:1800', 'env:run-kind=full-gate', 'env:exit=ok', 'env:project=fixture'],
    } });
    writeFileSync(siblingPath, `${mainRows}\n${siblingRow}\n${siblingRow}`);
    writeFileSync(current.flowsPath, `${mainRows}\n${siblingRow}\n${currentRows}\n${currentRows}`);

    const result = current.run();
    assert.ok(result.output.includes('[gate] fixture: expect ~14 min (p90 20 min, max 30 min; 10 runs) · failed locally 1 of last 20'), result.output);
    assert.equal(result.status, 7, 'the current checkout failure keeps the recipe local');
    assert.doesNotMatch(result.output, /deferred to CI/);
  });

  test('an unreadable sidecar stays silent and keeps the local recipe, without retrying', t => {
    const f = fixture(t);
    rmSync(f.flowsPath);
    const first = f.run();
    writeFileSync(f.flowsPath, '');
    for (const result of [first, f.run()]) {
      assert.equal(result.status, 7);
      assert.doesNotMatch(result.output, /expect ~|no recorded runs|deferred to CI/);
      assert.ok(result.calls.some(call => call.command === 'bash'));
    }
  });

  test('a readable empty sidecar prints no recorded runs and keeps the recipe', t => {
    const result = fixture(t, { samples: [] }).run();
    assert.equal(result.status, 7);
    assert.match(result.output, /\[gate\] fixture: no recorded runs yet/);
  });

  test('an empty sibling sidecar is readable history even when the invoking ledger is absent', t => {
    const f = fixture(t);
    rmSync(f.flowsPath);
    const siblingPath = resolve(f.root, '.worktrees/sibling/.eprfs/status/flows.jsonl');
    mkdirSync(dirname(siblingPath), { recursive: true });
    writeFileSync(siblingPath, '');
    const result = f.run();
    assert.equal(result.status, 7);
    assert.match(result.output, /\[gate\] fixture: no recorded runs yet/);
  });

  test('legacy subjects count only when no other registered project records that subject', t => {
    for (const dir of ['fixture', '.']) {
      const gate = { ...project, dir };
      const samples = rows.map(row => ({ ...row, project: undefined, subject: dir === '.' ? '.' : 'fixture/justfile' }));
      const unique = fixture(t, { samples, projects: [gate] }).run(gate);
      assert.equal(unique.status, 0);
      assert.ok(unique.output.includes(expected));
      const shared = fixture(t, { samples, projects: [gate, { ...gate, name: 'other' }] }).run(gate);
      assert.equal(shared.status, 7);
      assert.match(shared.output, /no recorded runs yet/);
    }
  });

  test('print and names modes stay free of expectation and deferral output', t => {
    const f = fixture(t);
    for (const [printOnly, namesOnly] of [[true, false], [false, true]]) {
      const result = f.run(project, pushEnv, printOnly, namesOnly);
      assert.equal(result.status, 0);
      assert.deepEqual(result.calls, []);
      assert.doesNotMatch(result.output, /expect ~|no recorded runs|deferred to CI/);
      if (namesOnly) assert.equal(result.output, 'fixture\n');
      else assert.equal(JSON.parse(result.output).name, 'fixture');
    }
  });
});

test('Rust style selects new crates and inherited lint configuration', () => {
  for (const changed of [
    'new-crate/src/lib.rs', '.cargo/config.toml', 'some/crate/clippy.toml',
    '.epr-meta/rust-style-policy.json', '.epr-meta/rust-style/objects/policy.json',
    'genesis/docs/rust-style-guide.md', 'genesis/orchestrator/rust-style/source-distribution.py',
    'some/crate/.epr-meta/manifest.md',
  ]) {
    for (const oracle of ['path', 'rakia']) {
      const selected = projectsForChanges(MANIFESTS, [changed], { oracle, ask: () => new Map() }).map(p => p.name);
      assert.ok(selected.includes('rust-style'), `${changed} must select the style floor (${oracle})`);
    }
  }
});

// S6: the checker's own legs are a separate project. A checker change selects both; a Rust change
// elsewhere selects only the always-run scan, whose baseline moves with origin/dev.
test('a checker change selects rust-style-checker; a Rust change elsewhere selects only the scan', () => {
  const select = (changed, oracle) => projectsForChanges(MANIFESTS, [changed], { oracle, ask: () => new Map() }).map(p => p.name);
  for (const oracle of ['path', 'rakia']) {
    for (const changed of [
      'genesis/orchestrator/rust-style/src/lib.rs', 'genesis/orchestrator/rust-style/tests/ratchet.rs',
      'genesis/orchestrator/rust-style/source-distribution.py', 'genesis/orchestrator/rust-style.sh',
      'genesis/orchestrator/rust-style-build-env.sh', '.cargo/config.toml',
    ]) {
      const selected = select(changed, oracle);
      assert.ok(selected.includes('rust-style-checker'), `${changed} must select rust-style-checker (${oracle})`);
      assert.ok(selected.includes('rust-style'), `${changed} must still select the scan (${oracle})`);
    }
    for (const changed of ['elohim/eprfs/epr-cli/src/main.rs', 'some/crate/src/lib.rs', 'genesis/docs/rust-style-guide.md']) {
      const selected = select(changed, oracle);
      assert.ok(selected.includes('rust-style'), `${changed} must select the scan (${oracle})`);
      assert.ok(!selected.includes('rust-style-checker'), `${changed} must not select rust-style-checker (${oracle})`);
    }
  }
});

test('a change set never selects a measurement; its name alone does', () => {
  const name = 'measure-build-forecast';
  const registry = loadGateRegistry(MANIFESTS);
  assert.equal(registry.get(name).measure, true);
  assert.deepEqual([...registry.values()].filter(project => project.measure).map(project => project.name).sort(), [name, 'measure-household-peers']);
  assert.deepEqual(selectGateProjects(registry, name).map(project => project.name), [name]);
  assert.deepEqual(withHalves(registry, [registry.get(name)], { env: {} }).map(project => project.name), [name]);
  const feature = 'genesis/a2o/features/devflow/build-forecast.feature';
  assert.ok(selectGateProjects(registry, feature).every(project => project.name !== name));
  const changed = [feature, 'genesis/a2o/steps/devflow/build-forecast.steps.ts', 'genesis/build-manifest.json',
    'genesis/orchestrator/gate-typescript.mjs', 'justfile'];
  // The brit graph oracle's answer: the measurement's own step is stale.
  const stale = new Map([['elohim-genesis:measure-build-forecast', ['source: ' + feature]], ['elohim-genesis:lint-a2o', ['source: ' + feature]]]);
  for (const oracle of ['path', 'rakia', 'shadow']) for (const mode of ['off', 'shadow', 'add', 'on']) for (const broken of [false, true]) {
    const names = projectsForChanges(MANIFESTS, changed, {
      oracle, ask: () => stale, inputs: LEGACY_ALL, log: () => {}, inputsLog: () => {}, recipeLog: () => {}, env: { GATE_RECIPE_SELECT: mode },
      recipeSelect: {
        ranges: [{ base: 'base', head: 'head' }], holder: () => ({}), run: () => ({ status: 0, stdout: '' }), budgetExhausted: () => false,
        closureAt: (_root, commit) => { if (broken) throw new Error('no closure'); return { digest: commit }; }, // every recipe moved
      },
    }).map(project => project.name);
    assert.ok(names.length > 0);
    assert.ok(!names.includes(name), [oracle, mode, broken].join(' '));
  }
});

test('recipe-scoped selection modes preserve, add, and narrow projectsForChanges', () => {
  const closureAt = (_root, _commit, recipe) => ({
    digest: recipe === '_gate-eprfs-live-corpus' && _commit === 'head' ? 'moved' : 'same',
  });
  const holder = gate => ['agentic-shift', 'orchestrator', 'orchestrator-tree'].includes(gate.name)
    ? { holder: 'fixture read' } : {};
  const select = mode => {
    const lines = [];
    const projects = projectsForChanges(MANIFESTS, ['justfile'], {
      oracle: 'path', inputs: LEGACY_ALL, log: () => {}, inputsLog: () => {},
      env: { GATE_RECIPE_SELECT: mode }, recipeLog: line => lines.push(line),
      recipeSelect: {
        ranges: [{ base: 'base', head: 'head' }], closureAt, holder,
        run: () => ({ status: 0, stdout: '' }), budgetExhausted: () => false,
      },
    });
    return { names: projects.map(project => project.name), lines };
  };
  const today = [
    'epr-app-package', 'eprfs-live-corpus', 'seam-guidance-contracts', 'memory-ceremony',
    'dialogue-stasis', 'agentic-shift', 'cargo-coverage', 'rust-style-checker',
  ];
  assert.deepEqual(select('shadow').names, today);
  assert.deepEqual(select('add').names, [...today, 'orchestrator', 'orchestrator-tree']);
  const on = select('on');
  assert.deepEqual(on.names, ['eprfs-live-corpus', 'agentic-shift', 'orchestrator', 'orchestrator-tree']);
  assert.match(on.lines[0], /eprfs-live-corpus \(recipe moved\)/);
  assert.match(on.lines[0], /orchestrator \(reads the justfile\)/);
  assert.match(on.lines[0], /dialogue-stasis \(recipe unchanged\)/);
});

test('a throw inside recipe-scoped selection never fails selection: shadow keeps today, add and on fail safe', () => {
  const select = mode => {
    const lines = [];
    const projects = projectsForChanges(MANIFESTS, ['justfile'], {
      oracle: 'path', inputs: LEGACY_ALL, log: () => {}, inputsLog: () => {},
      env: { GATE_RECIPE_SELECT: mode }, recipeLog: line => lines.push(line),
      recipeSelect: {
        ranges: [{ base: 'base', head: 'head' }], holder: () => ({}),
        closureAt: () => { throw new Error('closure reader exploded'); },
        run: () => ({ status: 0, stdout: '' }), budgetExhausted: () => false,
      },
    });
    return { names: projects.map(project => project.name), lines };
  };
  const today = [
    'epr-app-package', 'eprfs-live-corpus', 'seam-guidance-contracts', 'memory-ceremony',
    'dialogue-stasis', 'agentic-shift', 'cargo-coverage', 'rust-style-checker',
  ];
  const shadow = select('shadow');
  assert.deepEqual(shadow.names, today);
  assert.equal(shadow.lines.length, 1);
  assert.match(shadow.lines[0], /recipe-select \(shadow\): failed \(closure reader exploded\); selection is today's$/);
  for (const mode of ['add', 'on']) {
    const enforced = select(mode);
    assert.deepEqual(enforced.names.slice(0, today.length), today);
    assert.ok(enforced.names.length > today.length, `${mode} adds every root-just gate`);
    assert.ok(enforced.names.includes('eprfs'), `${mode} includes eprfs (a root-just gate)`);
    assert.match(enforced.lines[0], /plus every root-just gate \(\d+\)$/);
  }
});

test('the rust-style-checker step adds no CI dispatch: lint-jenkinsfiles already watches every source', () => {
  const manifest = JSON.parse(readFileSync(resolve(ROOT, 'genesis/orchestrator/build-manifest.json'), 'utf8'));
  const step = manifest.steps['rust-style-checker'];
  const lint = manifest.steps['lint-jenkinsfiles'];
  assert.ok(lint.inputs.sources.includes('genesis/orchestrator/**'));
  for (const source of [...step.inputs.sources, ...step.inputs.buildProcess]) {
    assert.ok(source.startsWith('genesis/orchestrator/'), `${source} would widen elohim-orchestrator's dispatch`);
  }
  // Same run class as the step it shadows, and nothing downstream depends on it.
  assert.equal(step.class, lint.class);
  for (const { content } of loadManifests(ROOT)) {
    for (const [name, other] of Object.entries(content.steps || {})) {
      assert.ok(!(other.depends || []).some(d => d === 'rust-style-checker' || d.endsWith(':rust-style-checker')),
        `${content.pipeline}:${name} depends on the local-only checker step`);
    }
  }
});

describe('manifest-driven local gate registry', () => {
  const registry = loadGateRegistry(ROOT);

  test('every project has typed execution metadata', () => {
    assert.ok(registry.size >= 35);
    for (const project of registry.values()) {
      assert.ok(['just', 'root-just', 'attested'].includes(project.run.kind), project.name);
      if (project.run.kind === 'attested') {
        assert.equal(project.run.recipe, undefined, `${project.name}: attested projects run no recipe`);
        assert.equal(project.run.attestation.provider, 'github-checks', project.name);
        assert.match(project.run.attestation.repo, /^[\w.-]+\/[\w.-]+$/, project.name);
        assert.ok(project.run.attestation.check.length > 0, project.name);
      } else {
        assert.match(project.run.recipe, /^_?[a-z][a-z0-9-]*$/);
      }
    }
    for (const name of ['brit', 'rakia', 'sophia']) {
      assert.equal(registry.get(name).run.kind, 'attested', `${name} is an attested component`);
    }
  });

  test('a pin move is a direct input of its component step, in both matchers', () => {
    for (const [component, gitlink] of [['brit', 'elohim/brit'], ['rakia', 'elohim/rakia'], ['sophia', 'sophia']]) {
      const project = registry.get(component);
      const manifest = loadManifests(ROOT).find(m => m.content.pipeline === project.pipeline);
      const step = manifest.content.steps[project.steps[0]];
      assert.ok(step.inputs.sources.includes(gitlink), `${component}: ${gitlink} listed verbatim, not only as a glob`);
    }
  });

  test('a rakia pin move fires the two schema gates directly', () => {
    const selected = projectsForChanges(MANIFESTS, ['elohim/rakia'], { oracle: 'path', log: () => {} }).map(p => p.name);
    assert.ok(selected.includes('rakia-validate'));
    assert.ok(selected.includes('rakia-codegen'));
    assert.ok(selected.includes('rakia'));
  });

  test('resolves an explicit project or the most specific owning path', () => {
    assert.deepStrictEqual(selectGateProjects(registry, 'epr-ts').map(p => p.name), ['epr-ts']);
    assert.deepStrictEqual(
      selectGateProjects(registry, 'elohim/sdk/epr-ts/src/index.ts').map(p => p.name),
      ['epr-ts']
    );
  });

  // A test's result must not depend on which brit the caller's shell names (BRIT_BIN or PATH): these
  // ask the manifests alone, through the path walk, with no brit at all.
  const noBrit = { env: { BRIT_BIN: '/nonexistent/brit', PATH: '' }, oracle: 'path', log: () => {}, inputsLog: () => {} };

  test('representative diffs select manifest and gate-only projects', () => {
    const epr = projectsForChanges(ROOT, ['elohim/sdk/epr-ts/src/index.ts'], noBrit).map(p => p.name);
    assert.ok(epr.includes('epr-ts'));
    assert.ok(!epr.includes('elements-codegen'), 'gate-only inputs must not default to every pipeline step');

    const app = projectsForChanges(ROOT, ['app/elohim-library/projects/foo.ts'], noBrit).map(p => p.name);
    assert.ok(app.includes('elohim-library'));
    assert.ok(app.includes('elohim-storybook'));

    const seam = projectsForChanges(ROOT, ['crates/seam-contracts/src/lib.rs'], noBrit).map(p => p.name);
    assert.ok(seam.includes('seam-contracts'));
    assert.equal(registry.get('seam-contracts').run.cargo.workspace, 'crates/seam-contracts');
    assert.equal(registry.get('elohim-compute').run.cargo.workspace, 'elohim');
  });

  test('reach-drift selects the account package files that change its verdict', t => {
    const fixture = mkdtempSync(resolve(tmpdir(), 'gate-reach-inputs-'));
    t.after(() => rmSync(fixture, { recursive: true, force: true }));
    const schema = resolve(fixture, 'elohim/sdk/schemas/v1/enums/reach.schema.json');
    mkdirSync(dirname(schema), { recursive: true });
    writeFileSync(schema, JSON.stringify({ enum: ['commons'] }));
    const check = () => spawnSync(process.execPath, [resolve(ROOT, 'genesis/seeder/scripts/check-reach-drift.mjs')], {
      cwd: fixture, encoding: 'utf8',
    });
    assert.equal(check().status, 0);
    for (const [changed, consumed] of [
      ['genesis/data/account-packages/adam-firstman.json', true],
      ['genesis/data/account-packages/notes.txt', false],
      ['genesis/data/account-packages/archive/adam-firstman.json', false],
    ]) {
      const path = resolve(fixture, changed);
      mkdirSync(dirname(path), { recursive: true });
      writeFileSync(path, JSON.stringify({ content: [{ reach: 'outside-schema' }] }));
      const result = check();
      assert.equal(result.status, consumed ? 1 : 0, result.stderr);
      if (consumed) assert.match(result.stderr, /non-canonical content\[\]\.reach "outside-schema"/);
      const selected = projectsForChanges(ROOT, [changed], noBrit).some(project => project.name === 'reach-drift');
      assert.equal(selected, consumed, changed);
      rmSync(path);
    }
  });

  test('former shell-only checks are all selected by manifest inputs', () => {
    const cases = [
      ['epr-storage', 'elohim/elohim-storage/src/api/epr.rs'],
      ['epr-storage', 'elohim/elohim-storage/src/api/epr/routes.rs'],
      ['reach-drift', 'genesis/data/lamad/content/example.json'],
      ['domain-types', 'elohim/sdk/domains/lamad/types/src/lib.rs'],
      ['rakia-codegen', 'elohim/rakia/schemas/v1/example.json'],
      ['rakia-validate', 'steward/device/build-manifest.json'],
      ['cargo-coverage', 'steward/node/Cargo.toml'],
      // Row 35: the path-dependency closure rail (build-inputs-closure.test.mjs) runs
      // in the orchestrator project, so any Cargo manifest/lock or build-manifest
      // change anywhere selects it — a new crate under an existing one included.
      ['orchestrator', 'crates/x/Cargo.toml'],
      ['orchestrator', 'elohim/epr/Cargo.lock'],
      ['orchestrator', 'Cargo.toml'],
      ['orchestrator', 'elohim/eprfs/build-manifest.json'],
      ['elements-codegen', 'app/elohim-elements/elohim-core/src/card.ts'],
      ['pipeline-list-fresh', 'app/elohim-app/build-manifest.json'],
    ];

    for (const [expected, changed] of cases) {
      const selected = projectsForChanges(ROOT, [changed], noBrit).map(project => project.name);
      assert.ok(selected.includes(expected), `${changed} must select ${expected}`);
    }
  });


  test('names-only CLI returns an empty list for a documentation-only change', () => {
    const command = [resolve(ROOT, 'genesis/orchestrator/gate-runner.mjs'), '--changed-file-list'];
    const input = 'genesis/data/timeline/backlog/CLUSTERS.md\n';
    const names = spawnSync(process.execPath, [...command, '--names'], {
      cwd: ROOT, encoding: 'utf8', input, env: { ...process.env, BRIT_BIN: '/nonexistent/brit' },
    });
    assert.equal(names.status, 0, names.stderr);
    assert.equal(names.stdout, '', 'pre-push must not interpret status prose as gate names');

    const human = spawnSync(process.execPath, command, { cwd: ROOT, encoding: 'utf8', input });
    assert.equal(human.status, 0, human.stderr);
    assert.equal(human.stdout, '[gate] no manifest-declared projects selected\n');
  });

  test('names-only CLI keeps selected names and rejects an unknown target', () => {
    const command = [resolve(ROOT, 'genesis/orchestrator/gate-runner.mjs'), '--names', '--target'];
    const selected = spawnSync(process.execPath, [...command, 'doorway'], {
      cwd: ROOT, encoding: 'utf8',
    });
    assert.equal(selected.status, 0, selected.stderr);
    assert.equal(selected.stdout, 'doorway\n');

    const unknown = spawnSync(process.execPath, [...command, 'not-a-project'], {
      cwd: ROOT, encoding: 'utf8',
    });
    assert.notEqual(unknown.status, 0);
    assert.match(unknown.stderr, /Unknown gate project or path/);
  });

  test('a carried CLI target selects only its claimed half and an interactive target runs both', () => {
    const cli = resolve(ROOT, 'genesis/orchestrator/gate-runner.mjs');
    const names = (target, runKind) => {
      const env = { ...process.env, GATE_ROOT: ROOT };
      if (runKind) env.GATE_RUN_KIND = runKind;
      else delete env.GATE_RUN_KIND;
      const run = spawnSync(process.execPath, [cli, '--target', target, '--names'], {
        cwd: ROOT, env, encoding: 'utf8',
      });
      assert.equal(run.status, 0, run.stderr);
      return run.stdout.trim().split('\n');
    };
    const halves = ['orchestrator', 'orchestrator-tree'];
    for (const target of halves) {
      assert.deepEqual(names(target, 'carried'), [target]);
      assert.deepEqual(names(target), [target, ...halves.filter(name => name !== target)]);
    }
  });

  test('an empty rustflags declaration CLEARS RUSTFLAGS instead of inheriting', () => {
    // Regression: run-local-gate.sh used ${9:-__inherit__}, so `rustflags: ""`
    // — how every native crate drops the ambient WASM getrandom cfg — collapsed
    // back to inherit and each native gate died at link time with
    // `undefined symbol: __getrandom_v03_custom`.
    const probe = (rustflags) => spawnSync(
      'bash',
      [resolve(ROOT, 'genesis/orchestrator/run-local-gate.sh'),
        ROOT, 'selftest', '.', 'root-just', '_gate-selftest-env', '', '', 'dev', rustflags],
      { encoding: 'utf8', env: { ...process.env, RUSTFLAGS: '--cfg getrandom_backend="custom"' } }
    );

    assert.match(probe('').stdout, /RUSTFLAGS=\[\]/);
    assert.match(probe('__inherit__').stdout, /RUSTFLAGS=\[--cfg getrandom_backend="custom"\]/);

    // Every manifest that declares an empty rustflags depends on the above.
    const clearing = [...registry.values()]
      .filter(project => project.run.cargo && project.run.cargo.rustflags === '');
    assert.ok(clearing.length >= 8, `expected native gates that clear RUSTFLAGS, got ${clearing.length}`);
  });

  test('a manifest cargo.env reaches the gate as environment, never as argv', () => {
    // The positional contract is fixed at four cargo args; a fifth would break every
    // caller of run-local-gate.sh. `run.cargo.env` therefore travels as ONE serialized
    // variable that the script parses and exports before `just`.
    const declared = { run: { cargo: { workspace: 'x', env: { CARGO_BUILD_JOBS: '2', RUST_TEST_THREADS: '2' } } } };
    const bare = { run: { cargo: { workspace: 'x' } } };
    const none = { run: {} };

    assert.equal(
      gateChildEnv(declared, {}).GATE_CARGO_ENV,
      '{"RUSTUP_TOOLCHAIN":"1.100.0","CARGO_BUILD_JOBS":"2","RUST_TEST_THREADS":"2"}'
    );
    // A project with no declared env gets only the pool-policy toolchain pin, and must not inherit a stale
    // GATE_CARGO_ENV from the parent environment.
    assert.equal(gateChildEnv(bare, { GATE_CARGO_ENV: '{"X":"1"}' }).GATE_CARGO_ENV, '{"RUSTUP_TOOLCHAIN":"1.100.0"}');
    // F3 slice 1 item 6: a project with no cargo path receives the toolchain pin alone.
    assert.equal(gateChildEnv(none, {}).GATE_CARGO_ENV, '{"RUSTUP_TOOLCHAIN":"1.100.0"}');
    assert.equal(Object.hasOwn(gateChildEnv(declared, { cargoEnv: undefined, PATH: '/bin' }), 'PATH'), true);
    // Push-scoped git config (`git -c …`) never reaches the temp repositories a gate creates.
    const scrubbed = gateChildEnv(none, {
      PATH: '/bin', GIT_CONFIG_PARAMETERS: "'core.hookspath'='/x/.husky/_'",
      GIT_CONFIG_COUNT: '1', GIT_CONFIG_KEY_0: 'core.hooksPath', GIT_CONFIG_VALUE_0: '/x', GIT_CONFIG_GLOBAL: '/g',
    });
    for (const k of ['GIT_CONFIG_PARAMETERS', 'GIT_CONFIG_COUNT', 'GIT_CONFIG_KEY_0', 'GIT_CONFIG_VALUE_0']) {
      assert.equal(Object.hasOwn(scrubbed, k), false, k);
    }
    assert.equal(scrubbed.GIT_CONFIG_GLOBAL, '/g', 'a global config file location is not push-scoped');
    // The hook's fence answer is the outer runner's: a recipe that knew the file could spoil it for later gates.
    const handed = { PATH: '/bin', GATE_FENCE_ANSWER: '/f', GATE_FENCE_ANSWER_SHA256: 'x', GATE_FENCE_REFS: 'x', GATE_FENCE_SCOPE_LEDGER: '/l', GATE_FENCE_SCOPE: 'off' };
    assert.deepEqual(Object.keys(gateChildEnv(none, handed)).filter(k => k.startsWith('GATE_FENCE_')), ['GATE_FENCE_SCOPE'], 'the setting stays, so that a nested gate keeps it');
    assert.equal(handed.GATE_FENCE_ANSWER, '/f', 'the runner keeps its own');

    const probe = (env) => spawnSync(
      'bash',
      [resolve(ROOT, 'genesis/orchestrator/run-local-gate.sh'),
        ROOT, 'selftest', '.', 'root-just', '_gate-selftest-env', '', '', 'dev', ''],
      { encoding: 'utf8', env: { ...process.env, ...env } }
    );

    const capped = probe({ GATE_CARGO_ENV: '{"CARGO_BUILD_JOBS":"2","RUST_TEST_THREADS":"2"}' });
    assert.equal(capped.status, 0, capped.stderr);
    assert.match(capped.stdout, /CARGO_BUILD_JOBS=\[2\]/);
    assert.match(capped.stdout, /RUST_TEST_THREADS=\[2\]/);
    // The carrier itself is consumed, so a nested cargo run cannot re-apply it.
    assert.match(capped.stdout, /GATE_CARGO_ENV=\[<unset>\]/);

    const uncapped = probe({ GATE_CARGO_ENV: undefined, CARGO_BUILD_JOBS: undefined, RUST_TEST_THREADS: undefined });
    assert.equal(uncapped.status, 0, uncapped.stderr);
    assert.match(uncapped.stdout, /CARGO_BUILD_JOBS=\[<unset>\]/);
    assert.match(uncapped.stdout, /RUST_TEST_THREADS=\[<unset>\]/);
  });

  test('F3 item 6: a gate with no cargo path keys and runs on the pinned toolchain, not the rustup default', () => {
    const none = { name: 'no-cargo', run: { kind: 'root-just', recipe: '_gate-selftest-env' } };
    const pin = JSON.parse(readFileSync(resolve(ROOT, 'genesis/agentic/pool-policy.json'), 'utf8')).cargo_env_overrides['*'].RUSTUP_TOOLCHAIN;
    const rustc = env => spawnSync('rustc', ['-vV'], { encoding: 'utf8', env: { ...process.env, ...env } });
    const pinned = rustc({ RUSTUP_TOOLCHAIN: pin });
    assert.equal(pinned.status, 0, `the pinned toolchain ${pin} is installed: ${pinned.stderr}`);
    // What rustcHash reads: rustc -vV in { ...env, ...cargoEnv }, whatever the launch environment's
    // own RUSTUP_TOOLCHAIN (another device's default stands in as 'stable').
    for (const launch of [{}, { RUSTUP_TOOLCHAIN: 'stable' }]) {
      const cargoEnv = JSON.parse(gateChildEnv(none, launch).GATE_CARGO_ENV);
      assert.deepEqual(cargoEnv, { RUSTUP_TOOLCHAIN: pin });
      assert.equal(rustc({ ...launch, ...cargoEnv }).stdout, pinned.stdout, JSON.stringify(launch));
    }
    // And what the recipe runs under: run-local-gate.sh exports the pin over the launch default.
    // The launch carries no slot of its own: under a gate (orchestrator-tree) this process inherits
    // that gate's CARGO_TARGET_DIR, which a child of a no-cargo project passes through unchanged.
    const launch = { ...process.env, RUSTUP_TOOLCHAIN: 'stable' };
    delete launch.CARGO_TARGET_DIR;
    const child = gateChildEnv(none, launch);
    const run = spawnSync('bash', [resolve(ROOT, 'genesis/orchestrator/run-local-gate.sh'),
      ROOT, 'no-cargo', '.', 'root-just', '_gate-selftest-env', '', '', 'dev', ''], { encoding: 'utf8', env: child });
    assert.equal(run.status, 0, run.stderr);
    assert.match(run.stdout, new RegExp(`\\[no-cargo\\] rust toolchain: ${pin.replace(/\./g, '\\.')}`));
    assert.match(run.stdout, /CARGO_TARGET_DIR=\[<unset>\]/, 'no cargo slot is taken for a gate with no cargo path');
  });

  // F3 late-commits review, must 1: a per-project null removes a variable from the gate's environment
  // in gateChildEnv, the one place both the recipe's launch and every key computation read; a gate
  // that declares run.cargo may not remove one this way.
  test('a null override removes the variable for a gate without run.cargo and is refused for a cargo gate', t => {
    const fixture = mkdtempSync(resolve(tmpdir(), 'gate-null-override-'));
    t.after(() => rmSync(fixture, { recursive: true, force: true }));
    mkdirSync(resolve(fixture, 'genesis/agentic'), { recursive: true });
    writeFileSync(resolve(fixture, 'genesis/agentic/pool-policy.json'), JSON.stringify({
      cargo_env_overrides: {
        '*': { RUSTUP_TOOLCHAIN: '1.100.0', CARGO_INCREMENTAL: '0' },
        'opts-out': { RUSTUP_TOOLCHAIN: null },
        'cargo-opts-out': { RUSTUP_TOOLCHAIN: null, CARGO_INCREMENTAL: null, NOT_SHARED: null },
      },
    }));
    const removed = gateChildEnv({ name: 'opts-out', run: { kind: 'root-just' } },
      { RUSTUP_TOOLCHAIN: 'nightly', PATH: '/bin' }, fixture, { warn: line => assert.fail(line) });
    assert.equal(Object.hasOwn(removed, 'RUSTUP_TOOLCHAIN'), false, 'an inherited value is removed too');
    assert.equal(Object.hasOwn(removed, 'GATE_CARGO_ENV'), false, 'nothing is declared, and no null travels');
    assert.equal(removed.PATH, '/bin');
    const warned = [];
    const refused = gateChildEnv({ name: 'cargo-opts-out', run: { kind: 'root-just', cargo: { workspace: 'x' } } },
      { RUSTUP_TOOLCHAIN: 'nightly', NOT_SHARED: 'kept' }, fixture, { warn: line => warned.push(line) });
    assert.deepStrictEqual(JSON.parse(refused.GATE_CARGO_ENV), { RUSTUP_TOOLCHAIN: '1.100.0', CARGO_INCREMENTAL: '0' },
      'a cargo gate keeps the pin and every shared value its null would have removed');
    assert.equal(refused.NOT_SHARED, 'kept', 'a refused null removes nothing from the inherited environment');
    assert.equal(warned.length, 3, warned.join('\n'));
    assert.match(warned[0], /cargo-opts-out: cargo_env_overrides RUSTUP_TOOLCHAIN=null refused: a gate that declares run\.cargo/);
  });

  // F3 cleanup review 5: the launch and the key read share ONE environment object in runProject
  // (childEnv = gateRunEnv(), which calls gateChildEnv), so there is no second computation to compare.
  // This asserts that single source: no other runtime source builds a gate environment from
  // pool-policy, every key read and every recipe launch in gate-runner.mjs takes that object, and the
  // toolchain it yields for every non-attested project from the real manifests is the expected one;
  // then real rustc on both sides for the opted-out DNA gate and for a pinned gate without run.cargo.
  // The guard catches an accidental second builder; a deliberate one inside an allowed file (an
  // Object.assign, a bracketed key) is for review and the governance fence, not for this test.
  test('one gate environment (gateChildEnv) feeds both the recipe launch and the key read, for every gate project', t => {
    const read = name => readFileSync(resolve(ROOT, name), 'utf8');
    const runner = read('genesis/orchestrator/gate-runner.mjs');
    const runtime = [
      ...readdirSync(resolve(ROOT, 'genesis/orchestrator'))
        .filter(name => /\.(mjs|sh)$/.test(name) && !/\.test\.mjs$/.test(name))
        .map(name => `genesis/orchestrator/${name}`),
      'genesis/agentic/bin/held-tool-watch',
    ];
    // Readers of cargo_env_overrides other than the builder, each for a stated non-environment use.
    const readers = runtime.filter(name => read(name).includes('cargo_env_overrides')).sort();
    assert.deepEqual(readers, [
      'genesis/orchestrator/gate-bootstrap-inventory.mjs', // variable names, for coverage
      'genesis/orchestrator/gate-change-class.mjs', // classification of a policy change
      'genesis/orchestrator/gate-preflight.mjs', // the "*" pin's version, and gateChildEnv itself
      'genesis/orchestrator/gate-runner.mjs', // gateChildEnv, the builder
      'genesis/orchestrator/rust-style.sh', // the rust-style checker's own cargo, not a gate recipe
    ], 'a new reader of cargo_env_overrides would be a second place a gate environment can come from');
    const assigners = runtime.filter(name => /GATE_CARGO_ENV\s*=(?!=)/.test(read(name).replace(/\[\[[^\n]*GATE_CARGO_ENV[^\n]*\]\]/g, '')));
    assert.deepEqual(assigners, ['genesis/orchestrator/gate-runner.mjs'], 'only gateChildEnv assigns GATE_CARGO_ENV');
    assert.equal((runner.match(/GATE_CARGO_ENV = /g) || []).length, 1);
    // In runProject: one environment, built by gateRunEnv through gateChildEnv, for key and launch.
    assert.match(runner, /const gateRunEnv = \(slotWaitPath = null\) => \{\n    const child = gateChildEnv\(project, env, root\);/);
    assert.equal((runner.match(/const childEnv = gateRunEnv\(\);/g) || []).length, 1);
    const keyReads = runner.match(/gateEvidence\(project, \{[^}]*\}/g) || [];
    assert.ok(keyReads.length >= 1);
    for (const call of keyReads) {
      assert.match(call, /env: childEnv\b/, call);
      assert.match(call, /cargoEnv: cargoEnvOf\(childEnv\)/, call);
    }
    const launches = runner.match(/run-local-gate\.sh'\), \.\.\.slotAttempt\.argv\], \{[^}]*\}/g) || [];
    assert.equal(launches.length, 2, 'the --recipe launch and the gate launch');
    for (const call of launches) assert.match(call, /env: (childEnv|recipeEnv),/, call);
    assert.match(runner, /const recipeEnv = gateRunEnv\(slotAttempt\.path\);/);
    // The watcher's recomputation builds its key environment through the same function.
    assert.match(read('genesis/agentic/bin/held-tool-watch'), /const env = gateChildEnv\(trustedProject, process\.env, trusted/);

    const base = { ...process.env };
    for (const key of ['RUSTUP_TOOLCHAIN', 'GATE_CARGO_ENV', 'CARGO_TARGET_DIR']) delete base[key];
    const pin = JSON.parse(readFileSync(resolve(ROOT, 'genesis/agentic/pool-policy.json'), 'utf8')).cargo_env_overrides['*'].RUSTUP_TOOLCHAIN;
    let projects = 0;
    for (const [name, project] of registry) {
      if (!project.run || project.run.kind === 'attested') continue;
      projects += 1;
      const child = gateChildEnv(project, base, ROOT, { warn: () => {} });
      // run-local-gate.sh exports the declared map over the child; rustcHash reads { ...env, ...cargoEnv }.
      const toolchain = { ...child, ...JSON.parse(child.GATE_CARGO_ENV || '{}') }.RUSTUP_TOOLCHAIN ?? null;
      assert.equal(toolchain, name === 'dna-extern-lints' ? null : pin, name);
    }
    assert.ok(projects > 20, `${projects} gate projects read`);

    const fixture = mkdtempSync(resolve(tmpdir(), 'gate-toolchain-probe-'));
    t.after(() => rmSync(fixture, { recursive: true, force: true }));
    writeFileSync(resolve(fixture, 'justfile'), '_probe:\n    @rustc -vV\n');
    const rustc = env => spawnSync('rustc', ['-vV'], { encoding: 'utf8', env });
    const deviceDefault = rustc(base).stdout;
    const pinned = rustc({ ...base, RUSTUP_TOOLCHAIN: pin }).stdout;
    for (const [name, expected] of [['dna-extern-lints', deviceDefault], ['rakia-codegen', pinned]]) {
      const project = registry.get(name);
      const child = gateChildEnv(project, base, ROOT, { warn: () => {} });
      const ran = spawnSync('bash', [resolve(ROOT, 'genesis/orchestrator/run-local-gate.sh'),
        fixture, name, '.', 'root-just', '_probe', '', '', 'dev', '__inherit__'], { encoding: 'utf8', env: child });
      assert.equal(ran.status, 0, ran.stderr);
      const recipeSaw = ran.stdout.slice(ran.stdout.indexOf('rustc '));
      assert.equal(recipeSaw, expected, `${name}: the recipe's rustc`);
      const keyHash = rustcHash(project, ROOT, child, JSON.parse(child.GATE_CARGO_ENV || '{}'), spawnSync);
      assert.equal(keyHash, createHash('sha256').update(recipeSaw).digest('hex'), `${name}: the key's rustc is the recipe's`);
    }
  });

  test('cargo env merges the manifest with pool-policy overrides, manifest winning', () => {
    // The rakia schema accepts run.cargo.env since 2b2cedb, and every capped project now
    // declares its cap on its own manifest project (storage first; eprfs and memory-ceremony
    // on 2026-11-22, at four test threads). pool-policy's cargo_env_overrides remain as the
    // place a cap can be filled for a project that has not declared one, so the merge rule is
    // proved on a fixture policy: the manifest's own declaration always wins; the policy
    // override only fills a gap the manifest leaves undeclared.
    const fixture = mkdtempSync(resolve(tmpdir(), 'gate-cargo-env-'));
    mkdirSync(resolve(fixture, 'genesis/agentic'), { recursive: true });
    writeFileSync(resolve(fixture, 'genesis/agentic/pool-policy.json'), JSON.stringify({
      cargo_env_overrides: {
        '*': { RUSTUP_TOOLCHAIN: '1.100.0' },
        'still-in-policy': { CARGO_BUILD_JOBS: '1', RUST_TEST_THREADS: '1' },
      },
    }));
    const noManifestEnv = { name: 'still-in-policy', run: { cargo: { targetDir: '/tmp/x' } } };
    const filled = gateChildEnv(noManifestEnv, {}, fixture);
    assert.ok(Object.hasOwn(filled, 'GATE_CARGO_ENV'), 'pool-policy override applies when the manifest declares no cargo.env');
    assert.deepStrictEqual(JSON.parse(filled.GATE_CARGO_ENV), { CARGO_BUILD_JOBS: '1', RUST_TEST_THREADS: '1', RUSTUP_TOOLCHAIN: '1.100.0' });

    const withManifestEnv = {
      name: 'still-in-policy',
      run: { cargo: { targetDir: '/tmp/x', env: { CARGO_BUILD_JOBS: '3' } } },
    };
    const won = gateChildEnv(withManifestEnv, {}, fixture);
    assert.deepStrictEqual(
      JSON.parse(won.GATE_CARGO_ENV),
      { CARGO_BUILD_JOBS: '3', RUST_TEST_THREADS: '1', RUSTUP_TOOLCHAIN: '1.100.0' },
      'a manifest-declared cargo.env value wins over the pool-policy override; undeclared keys are still filled'
    );

    // This tree: the two gates that run the eprfs workspace's tests declare the same caps on their
    // own manifests, and the policy carries no per-project cap that could shadow or disagree.
    for (const name of ['eprfs', 'memory-ceremony']) {
      const env = JSON.parse(gateChildEnv(registry.get(name), {}).GATE_CARGO_ENV);
      assert.deepStrictEqual(
        { jobs: env.CARGO_BUILD_JOBS, threads: env.RUST_TEST_THREADS }, { jobs: '6', threads: '4' },
        `${name} declares its build jobs and test threads on its manifest`);
    }
    const realOverrides = JSON.parse(readFileSync(resolve(ROOT, 'genesis/agentic/pool-policy.json'), 'utf8')).cargo_env_overrides;
    for (const [name, values] of Object.entries(realOverrides)) {
      if (name === '*') continue;
      assert.deepStrictEqual(Object.values(values).filter(value => value !== null), [],
        `${name}: no per-project cap is left in pool-policy (a cap lives on the gate project it caps); only a removal (null) is`);
    }

    const storage = registry.get('elohim-storage');
    assert.deepStrictEqual(JSON.parse(gateChildEnv(storage, {}).GATE_CARGO_ENV), { CARGO_BUILD_JOBS: '1', RUSTUP_TOOLCHAIN: '1.100.0' },
      'the storage cap is declared on its manifest, no longer in pool-policy');

    const neither = { name: 'not-a-real-project-xyz', run: { cargo: { workspace: 'x' } } };
    assert.deepStrictEqual(JSON.parse(gateChildEnv(neither, {}).GATE_CARGO_ENV), { RUSTUP_TOOLCHAIN: '1.100.0' },
      'the "*" pool-policy entry pins the local gate toolchain for every cargo project');
    assert.deepStrictEqual(JSON.parse(gateChildEnv({ name: 'not-a-real-project-xyz', run: {} }, {}).GATE_CARGO_ENV),
      { RUSTUP_TOOLCHAIN: '1.100.0' }, 'a project without run.cargo gets the toolchain pin alone (F3 item 6)');
    assert.equal(
      JSON.parse(gateChildEnv({ name: 'x', run: { cargo: { workspace: 'x', env: { RUSTUP_TOOLCHAIN: '1.94.0' } } } }, {}).GATE_CARGO_ENV).RUSTUP_TOOLCHAIN,
      '1.94.0', 'a manifest may override the pinned toolchain per project');
    assert.equal(
      JSON.parse(gateChildEnv(neither, { RUSTUP_TOOLCHAIN: 'nightly' }).GATE_CARGO_ENV).RUSTUP_TOOLCHAIN,
      '1.100.0', 'the declared pin is exported over the caller environment, like any other cargo env key');
  });

  // Row 29.2 (backlog steward-device-arrival-open-items.md row 29): the gate builds C at the
  // Rust target's declared baseline. RHEL 10 gcc defaults to -march=x86-64-v3 and cc 1.2.65
  // passes no -march, so ring's curve25519.c carried AVX2 and a v2 sibling trapped (SIGILL).
  const CFLAGS_KEY = 'CFLAGS_x86_64_unknown_linux_gnu';
  const CXXFLAGS_KEY = 'CXXFLAGS_x86_64_unknown_linux_gnu';
  const declaredTargetsRoot = (extra = {}) => {
    const root = mkdtempSync(resolve(tmpdir(), 'gate-declared-targets-'));
    mkdirSync(resolve(root, 'genesis/agentic'), { recursive: true });
    writeFileSync(resolve(root, 'genesis/agentic/pool-policy.json'), JSON.stringify({
      cargo_env_overrides: { '*': { RUSTUP_TOOLCHAIN: '1.100.0' }, ...(extra.overrides || {}) },
      declared_targets: {
        _comment: 'fixture',
        'x86_64-unknown-linux-gnu': {
          isa: 'x86-64', cflags: '-march=x86-64', env: { CC_ENABLE_DEBUG_OUTPUT: '1' }, workspaces: ['elohim/eprfs'],
        },
      },
    }));
    return root;
  };

  // E12 L2a rework, ruling 1: the record's `env` is exported beside the two flags, so cc logs every
  // compile command for put to read; projects off the listed workspaces get none of it.
  test('a declared target exports its env beside the C flags, on its listed workspaces only', () => {
    const root = declaredTargetsRoot();
    try {
      const eprfs = { name: 'fixture-eprfs', run: { cargo: { workspace: 'elohim/eprfs' } } };
      const env = JSON.parse(gateChildEnv(eprfs, {}, root).GATE_CARGO_ENV);
      assert.equal(env.CC_ENABLE_DEBUG_OUTPUT, '1');
      const storage = { name: 'fixture-storage', run: { cargo: { workspace: 'elohim/elohim-storage' } } };
      assert.equal(Object.hasOwn(JSON.parse(gateChildEnv(storage, {}, root).GATE_CARGO_ENV), 'CC_ENABLE_DEBUG_OUTPUT'), false);
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  test('a declared target puts its C baseline on projects of its listed workspaces only', () => {
    const root = declaredTargetsRoot();
    try {
      const eprfs = { name: 'fixture-eprfs', run: { cargo: { workspace: 'elohim/eprfs' } } };
      const env = JSON.parse(gateChildEnv(eprfs, {}, root).GATE_CARGO_ENV);
      assert.equal(env[CFLAGS_KEY], '-march=x86-64');
      assert.equal(env[CXXFLAGS_KEY], '-march=x86-64');
      assert.equal(env.RUSTUP_TOOLCHAIN, '1.100.0', 'the record adds to the merged cargo env, it replaces nothing');

      const storage = { name: 'fixture-storage', run: { cargo: { workspace: 'elohim/elohim-storage', env: { CARGO_BUILD_JOBS: '1' } } } };
      const stored = JSON.parse(gateChildEnv(storage, {}, root).GATE_CARGO_ENV);
      assert.deepStrictEqual(stored, { RUSTUP_TOOLCHAIN: '1.100.0', CARGO_BUILD_JOBS: '1' },
        'a project off the listed workspaces gets nothing new (cc 1.11.1 already pushes -march there)');
      assert.deepStrictEqual(JSON.parse(gateChildEnv({ name: 'js', run: {} }, {}, root).GATE_CARGO_ENV),
        { RUSTUP_TOOLCHAIN: '1.100.0' }, 'a project without run.cargo gets no C flags, only the toolchain pin');
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  test('a manifest or override that sets a declared-target key does not silently win', () => {
    // Precedence: the record's value is kept (the baseline is a property of the binary every
    // sibling runs, not a per-project tuning knob) and the conflict is printed, never dropped.
    const root = declaredTargetsRoot({ overrides: { 'fixture-override': { [CXXFLAGS_KEY]: '-march=x86-64-v3' } } });
    try {
      const warnings = [];
      const warn = line => warnings.push(line);
      const manifest = { name: 'fixture-manifest', run: { cargo: { workspace: 'elohim/eprfs', env: { [CFLAGS_KEY]: '-march=native' } } } };
      const env = JSON.parse(gateChildEnv(manifest, {}, root, { warn }).GATE_CARGO_ENV);
      assert.equal(env[CFLAGS_KEY], '-march=x86-64', 'the declared target value is kept over the manifest');
      assert.equal(warnings.length, 1, warnings.join('\n'));
      assert.match(warnings[0], /fixture-manifest/);
      assert.match(warnings[0], /CFLAGS_x86_64_unknown_linux_gnu/);
      assert.match(warnings[0], /-march=native/);
      assert.match(warnings[0], /declared_targets/);

      warnings.length = 0;
      const override = { name: 'fixture-override', run: { cargo: { workspace: 'elohim/eprfs' } } };
      const env2 = JSON.parse(gateChildEnv(override, {}, root, { warn }).GATE_CARGO_ENV);
      assert.equal(env2[CXXFLAGS_KEY], '-march=x86-64', 'the declared target value is kept over a pool-policy override');
      assert.equal(warnings.length, 1, warnings.join('\n'));
      assert.match(warnings[0], /-march=x86-64-v3/);

      warnings.length = 0;
      const agreeing = { name: 'fixture-agree', run: { cargo: { workspace: 'elohim/eprfs', env: { [CFLAGS_KEY]: '-march=x86-64' } } } };
      gateChildEnv(agreeing, {}, root, { warn });
      assert.deepStrictEqual(warnings, [], 'an agreeing value is not a conflict');
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  test('pool-policy declares the x86_64 C baseline record in its decided shape', () => {
    const policy = JSON.parse(readFileSync(resolve(ROOT, 'genesis/agentic/pool-policy.json'), 'utf8'));
    const { _comment, ...targets } = policy.declared_targets || {};
    assert.equal(typeof _comment, 'string');
    assert.match(_comment, /29\.2/, 'the comment names the decision row');
    assert.deepStrictEqual(targets, {
      'x86_64-unknown-linux-gnu': {
        isa: 'x86-64', cflags: '-march=x86-64', env: { CC_ENABLE_DEBUG_OUTPUT: '1' }, workspaces: ['elohim/eprfs', 'elohim'],
      },
    });
    assert.equal(Object.hasOwn(policy.cargo_env_overrides, 'declared_targets'), false,
      'the record is a top-level key, never inside cargo_env_overrides (hc-mesh.sh reads that map)');
  });

  test('every real gate project on a declared workspace gets the C baseline, and only those', () => {
    const on = workspace => [...registry.values()].filter(p => p.run.cargo && p.run.cargo.workspace === workspace);
    const names = projects => projects.map(p => p.name).sort();
    const onEprfs = on('elohim/eprfs');
    assert.deepStrictEqual(names(onEprfs), ['eprfs', 'eprfs-live-corpus', 'memory-ceremony', 'orchestrator-tree']);
    // The ark a landing offers to siblings is built here.
    const onElohim = on('elohim');
    assert.deepStrictEqual(names(onElohim), [
      'domain-types', 'elohim-ark', 'elohim-compute', 'elohim-epr', 'elohim-live-session', 'elohim-placement',
    ]);
    const declared = [...onEprfs, ...onElohim];
    for (const project of declared) {
      const env = JSON.parse(gateChildEnv(project, {}).GATE_CARGO_ENV);
      assert.equal(env[CFLAGS_KEY], '-march=x86-64', project.name);
      assert.equal(env[CXXFLAGS_KEY], '-march=x86-64', project.name);
      assert.equal(env.CC_ENABLE_DEBUG_OUTPUT, '1', project.name);
    }
    for (const project of registry.values()) {
      if (declared.includes(project)) continue;
      const carried = gateChildEnv(project, {}).GATE_CARGO_ENV;
      const env = carried ? JSON.parse(carried) : {};
      assert.equal(Object.hasOwn(env, CFLAGS_KEY), false, project.name);
      assert.equal(Object.hasOwn(env, CXXFLAGS_KEY), false, project.name);
      assert.equal(Object.hasOwn(env, 'CC_ENABLE_DEBUG_OUTPUT'), false, project.name);
    }
  });

  test('a pinned toolchain that is not installed blocks the gate (no verdict) with the fix named', () => {
    const r = spawnSync(
      'bash',
      [resolve(ROOT, 'genesis/orchestrator/run-local-gate.sh'),
        ROOT, 'selftest', '.', 'root-just', '_gate-selftest-env', '', '', 'dev', ''],
      { encoding: 'utf8', env: { ...process.env, GATE_CARGO_ENV: '{"RUSTUP_TOOLCHAIN":"0.0.1-not-installed"}' } }
    );
    assert.equal(r.status, GATE_SLOT_BUSY_EXIT, 'the device lacks the toolchain: NOT RUN, never a red for the source');
    assert.match(r.stderr, /BLOCKED \(environment\): pinned Rust toolchain '0\.0\.1-not-installed' is not installed; no verdict is recorded\. Cure: run: rustup toolchain install 0\.0\.1-not-installed/);
  });

  test('unknown targets fail instead of silently running the wrong gate', () => {
    assert.throws(() => selectGateProjects(registry, 'not-a-project'), /Unknown gate project/);
  });

  test('content validation cannot fall through to the writing seeder', () => {
    const scripts = JSON.parse(readFileSync(resolve(ROOT, 'genesis/seeder/package.json'), 'utf8')).scripts;
    assert.equal(Object.hasOwn(scripts, 'seed:validate'), false);
    assert.equal(Object.hasOwn(scripts, 'seed:dry-run'), false);

    const justfile = readFileSync(resolve(ROOT, 'justfile'), 'utf8');
    const seedRecipe = justfile.slice(justfile.indexOf('seed action='), justfile.indexOf('# Render a page'));
    assert.ok(seedRecipe.includes('src/schema-validation.ts'));
    assert.doesNotMatch(seedRecipe, /--validate-only|--dry-run/);
  });
});

describe('selection oracle — shadow, rakia, path', () => {
  const stale = new Map([
    ['elohim-sophia:build-sophia-umd', ['source: sophia']],
    ['elohim:build-angular', ['upstream: elohim-sophia:build-sophia-umd']],
  ]);
  const withOracle = () => stale;
  const noOracle = () => null;

  test('the oracle receives no governance paths matched only by broad source globs', () => {
    const governance = 'genesis/orchestrator/.epr-meta/push-delivers-within-budget.habit.md';
    const code = 'genesis/orchestrator/gate-runner.mjs';
    let received;
    projectsForChanges(MANIFESTS, [governance, code], {
      oracle: 'rakia',
      ask: (_cls, files) => {
        received = files;
        return new Map([['elohim-orchestrator:lint-jenkinsfiles', ['source: genesis/orchestrator/gate-runner.mjs']]]);
      },
      log: () => {},
    });
    assert.deepEqual(received, [code]);
  });

  test('the oracle receives governance files explicitly named by step sources', () => {
    for (const changed of [
      'elohim/elohim-storage/.epr-meta/elohim/algorithms/content-search-recipe.json',
      'bridges/.epr-meta/offers/jenkins-edge-pipeline.offer.md',
      '.epr-meta/collective.json',
    ]) {
      let received;
      projectsForChanges(MANIFESTS, [changed], {
        oracle: 'rakia',
        ask: (_cls, files) => {
          received = files;
          return new Map();
        },
        log: () => {},
      });
      assert.deepEqual(received, [changed]);
    }
  });

  test('a governance file matched only by a broad step glob is withheld and selects as path mode does', () => {
    const changed = 'elohim/epr/.epr-meta/private-feedback-loop.habit.md';
    let received;
    const withOracle = projectsForChanges(MANIFESTS, [changed], {
      oracle: 'rakia',
      ask: (_cls, files) => {
        received = files;
        return new Map();
      },
      log: () => {},
    }).map(project => project.name);
    const byPath = projectsForChanges(MANIFESTS, [changed], {
      oracle: 'path',
      log: () => {},
    }).map(project => project.name);
    assert.deepEqual(received, []);
    assert.deepEqual(withOracle, byPath);
    assert.deepEqual(withOracle, []);
  });

  test('governance-only changes select the same projects in rakia and path modes', () => {
    const files = [
      'genesis/orchestrator/.epr-meta/push-delivers-within-budget.habit.md',
      'some/crate/.epr-meta/manifest.md',
    ];
    const names = oracle => projectsForChanges(MANIFESTS, files, {
      oracle,
      ask: (_cls, oracleFiles) => {
        assert.deepEqual(oracleFiles, []);
        return new Map();
      },
      log: () => {},
    }).map(project => project.name).sort();
    assert.deepEqual(names('rakia'), names('path'));
  });

  test('a mixed governance and code change still selects by the code file under the oracle', () => {
    const projects = projectsForChanges(MANIFESTS, [
      'genesis/orchestrator/.epr-meta/push-delivers-within-budget.habit.md',
      'genesis/orchestrator/gate-runner.mjs',
    ], {
      oracle: 'rakia',
      ask: (_cls, files) => {
        assert.deepEqual(files, ['genesis/orchestrator/gate-runner.mjs']);
        return new Map([['elohim-orchestrator:lint-jenkinsfiles', ['source: genesis/orchestrator/gate-runner.mjs']]]);
      },
      log: () => {},
    });
    assert.ok(projects.some(project => project.name === 'orchestrator'));
  });

  test('a gate project still selects when its own inputs name a governance path', () => {
    const changed = '.epr-meta/elohim/packages/hooks/dialogue-stasis-sense.json';
    const projects = projectsForChanges(MANIFESTS, [changed], {
      oracle: 'rakia',
      ask: (_cls, files) => {
        assert.deepEqual(files, []);
        return new Map();
      },
      log: () => {},
    });
    assert.ok(projects.some(project => project.name === 'dialogue-stasis'));
  });

  test('path mode ignores the oracle entirely', () => {
    const names = projectsForChanges(MANIFESTS, ['sophia'], { oracle: 'path', ask: withOracle, log: () => {} }).map(p => p.name);
    assert.ok(names.includes('sophia'));
    assert.ok(!names.includes('elohim-app'), 'path-only never propagates');
  });

  test('shadow mode selects by path and prints one oracle-diff line when the sets differ', () => {
    const lines = [];
    const names = projectsForChanges(MANIFESTS, ['sophia'], { oracle: 'shadow', ask: withOracle, log: l => lines.push(l) }).map(p => p.name);
    assert.ok(!names.includes('elohim-app'), 'shadow mode does not change selection');
    assert.equal(lines.length, 1);
    assert.match(lines[0], /^\[gate\] oracle-diff: \+elohim-app/);
  });

  test('shadow mode is silent when the sets agree', () => {
    const lines = [];
    // A documentation-only change selects nothing by path (proven below by the names-only CLI
    // case); an oracle that also finds nothing stale must not print a diff.
    const selected = projectsForChanges(MANIFESTS, ['genesis/data/timeline/backlog/CLUSTERS.md'], { oracle: 'shadow', ask: () => new Map(), log: l => lines.push(l) });
    assert.deepEqual(selected, []);
    assert.deepEqual(lines, []);
  });

  test('rakia mode selects the direct component and its one-hop consumer with the upstream reason', () => {
    const projects = projectsForChanges(MANIFESTS, ['sophia'], { oracle: 'rakia', ask: withOracle, log: () => {} });
    const app = projects.find(p => p.name === 'elohim-app');
    assert.ok(app, 'elohim-app is a depth-one consumer of the sophia pin');
    assert.deepEqual(app.reasons, ['upstream: elohim-sophia:build-sophia-umd']);
    assert.ok(projects.some(p => p.name === 'sophia'));
  });

  test('rakia mode falls back to path selection and says so when the oracle is unavailable', () => {
    const lines = [];
    const names = projectsForChanges(MANIFESTS, ['sophia'], { oracle: 'rakia', ask: noOracle, log: l => lines.push(l) }).map(p => p.name);
    assert.ok(names.includes('sophia'));
    assert.ok(!names.includes('elohim-app'));
    // Backlog row 106: the fallback also names what it may be missing, one hop down, and adds none of it.
    assert.deepEqual(lines, [
      '[gate] brit build affected unavailable (no reason reported) — path-only selection',
      '[gate] path-only selection may be missing elohim-app: one hop downstream of the change, selected only by the graph oracle — not selected here',
    ]);
  });

  test('the fallback names nothing when no project is one hop down, or when the walk cannot be made; with the oracle it is never asked', () => {
    const fallback = ['[gate] brit build affected unavailable (no reason reported) — path-only selection'];
    for (const dependents of [() => [], () => [{ name: 'sophia' }], () => { throw new Error('bad manifest'); }]) {
      const lines = [];
      projectsForChanges(MANIFESTS, ['sophia'], { oracle: 'rakia', ask: noOracle, dependents, log: l => lines.push(l) });
      assert.deepEqual(lines, fallback);
    }
    const lines = [];
    const names = projectsForChanges(MANIFESTS, ['sophia'], { oracle: 'rakia', ask: noOracle, dependents: () => [{ name: 'x' }, { name: 'y' }], log: l => lines.push(l) }).map(p => p.name);
    assert.equal(lines[1], '[gate] path-only selection may be missing x y: one hop downstream of the change, selected only by the graph oracle — not selected here');
    assert.ok(!names.includes('x'), 'named, never selected');
    const withOracle = [];
    projectsForChanges(MANIFESTS, ['sophia'], { oracle: 'path', dependents: () => { throw new Error('must not be asked'); }, log: l => withOracle.push(l) });
    assert.deepEqual(withOracle, []);
  });

  test('a gitlink path and files beneath it select the component once, reasons merged', () => {
    const projects = projectsForChanges(MANIFESTS, ['elohim/brit', 'elohim/brit/Cargo.toml'], { oracle: 'path', log: () => {} });
    assert.equal(projects.filter(p => p.name === 'brit').length, 1);
    const brit = projects.find(p => p.name === 'brit');
    assert.ok(brit.reasons.some(r => r === 'source: elohim/brit'));
  });

  test('GATE_ROOT points the CLI at another repository', () => {
    const out = spawnSync(process.execPath, [resolve(ROOT, 'genesis/orchestrator/gate-runner.mjs'), '--list'], {
      cwd: ROOT, encoding: 'utf8', env: { ...process.env, GATE_ROOT: resolve(ROOT, 'genesis/a2o') },
    });
    assert.equal(out.status, 0);
    assert.equal(out.stdout.trim(), '', 'a2o has no build-manifest.json, so the registry is empty');
  });
});

describe('attested dispatch', () => {
  // `at` is where HEAD stands.
  function fixture(t, checkRuns, at = { head: 'b'.repeat(40) }) {
    const root = mkdtempSync(resolve(tmpdir(), 'gate-attested-refused-'));
    t.after(() => rmSync(root, { recursive: true, force: true }));
    const gh = resolve(root, 'gh');
    writeFileSync(gh, '#!/bin/sh\nexit 1\n');
    chmodSync(gh, 0o755);
    const project = {
      name: 'fixture-attested',
      dir: 'component',
      run: { kind: 'attested', attestation: { provider: 'github-checks', repo: 'example/component', check: 'Tests pass' } },
    };
    const sha = 'a'.repeat(40);
    const lines = [];
    const calls = [];
    const spawn = (command, args) => {
      calls.push({ command, args });
      if (command === 'git' && args.includes('ls-tree')) {
        return { status: 0, stdout: `160000 commit ${sha}\tcomponent\n`, stderr: '' };
      }
      if (command === 'git' && args.includes('status')) return { status: 0, stdout: '', stderr: '' };
      if (command === gh) return checkRuns();
      if (command === 'fixture-epr') return { status: 0, stdout: '', stderr: '' };
      if (command === 'git' && args.at(-1) === 'HEAD') return { status: at.head ? 0 : 1, stdout: `${at.head}\n`, stderr: '' };
      return { status: 7, stdout: '', stderr: `unexpected ${command}` };
    };
    const run = env => runProject(project, false, false, {
      root,
      env: { GH_BIN: gh, EPR_BIN: 'fixture-epr', ...env },
      spawn,
      write: text => lines.push(text),
    });
    return { calls, lines, run, root };
  }

  test('a run that is asked for its result says at which commit the pin was read, and that nothing ran', t => {
    for (const [answer, passes] of [[{ status: 1, stdout: '', stderr: 'offline' }, true], [{ status: 0, stdout: JSON.stringify({ check_runs: [] }), stderr: '' }, false]]) {
      const f = fixture(t, () => answer), out = resolve(f.root, 'result');
      const status = f.run({ GATE_SAMPLE_RESULT: out }), said = JSON.parse(readFileSync(out, 'utf8'));
      assert.equal(status === 0, passes);
      assert.deepEqual([said.project, said.commit, said.status, said.executed, said.moved, said.recordable], ['fixture-attested', 'b'.repeat(40), status, false, null, false]);
    }
  });

  test('a run that is asked for its result reads the pin of one commit, names that one, and says when HEAD moved meanwhile', t => {
    const from = 'b'.repeat(40), to = 'c'.repeat(40);
    const asked = (first, then, env = {}) => {
      const at = { head: first }, f = fixture(t, () => { at.head = then; return { status: 1, stdout: '', stderr: 'offline' }; }, at), out = resolve(f.root, 'result');
      assert.equal(f.run({ GATE_SAMPLE_RESULT: out, ...env }), 0);
      const git = f.calls.filter(({ command }) => command === 'git').map(({ args }) => args.slice(2));
      return { pin: git.filter(([verb]) => verb === 'ls-tree').map(args => args[1]), heads: git.filter(([verb]) => verb === 'rev-parse').length,
        said: env.GATE_SAMPLE_RESULT === '' ? null : JSON.parse(readFileSync(out, 'utf8')) };
    };
    for (const [first, then, moved] of [[from, to, 'HEAD is ccccccccc, not the commit whose pin was read'], [from, null, 'HEAD is unreadable, not the commit whose pin was read'], [from, from, null]]) {
      const { pin, said } = asked(first, then);
      assert.deepEqual([pin, said.commit, said.moved, said.status], [[from], from, moved, 0]);
    }
    const blind = asked(null, from).said;
    assert.deepEqual([blind.commit, blind.reason], [null, 'HEAD could not be read before the pin']);
    // Not asked for a result it starts nothing more, and reads HEAD's pin as ever.
    const plain = asked(from, to, { GATE_SAMPLE_RESULT: '' });
    assert.deepEqual([plain.pin, plain.heads], [['HEAD'], 0]);
  });

  test('claimed is admitted with debt, named claimed, and never recorded as green evidence', t => {
    const f = fixture(t, () => ({ status: 1, stdout: '', stderr: 'offline' }));
    assert.equal(f.run(), 0);
    const output = f.lines.join('');
    assert.match(output, /attested, no local recipe/);
    assert.match(output, /attested: claimed — offline/);
    assert.match(output, /^\[gate\] fixture-attested: claimed \(admitted with debt; no green evidence\)$/m);
    assert.doesNotMatch(output, /\[gate\] fixture-attested (?:evidence: recorded|reused: green)/);
    assert.equal(f.calls.some(({ command, args }) => command.includes('brit') || args.includes('attest')), false,
      'a claim must not write reusable green evidence');
  });

  test('a witnessed refusal still makes the run non-zero', t => {
    const f = fixture(t, () => ({ status: 0, stdout: JSON.stringify({ check_runs: [] }), stderr: '' }));
    const status = f.run();
    const output = f.lines.join('');
    assert.notEqual(status, 0);
    assert.match(output, /attested: REFUSED/);
    assert.doesNotMatch(output, /^\[gate\] fixture-attested: claimed/m);
    assert.equal(f.calls.some(({ command, args }) => command.includes('brit') || args.includes('attest')), false,
      'a refusal must not write reusable green evidence either');
  });
});

describe('the oracle flip', () => {
  test('rakia is the default oracle once the shadow run has been read', () => {
    assert.equal(oracleMode({}), 'rakia');
    assert.equal(oracleMode({ GATE_ORACLE: 'shadow' }), 'shadow');
    assert.equal(oracleMode({ GATE_ORACLE: 'path' }), 'path');
  });
});

describe('the hook parses stdout as project names — diagnostics never ride on it', () => {
  const cli = resolve(ROOT, 'genesis/orchestrator/gate-runner.mjs');
  // The shadow assertion needs an oracle that answers. It is a brit double, so the result never
  // depends on which brit (if any) the caller's shell names: it reports the sophia step changed and
  // the app build one hop upstream, and its `--help` has no `--inputs`, so GATE_INPUTS stays quiet.
  test('shadow mode: --names stdout is only names; the oracle-diff line goes to stderr', t => {
    const bins = mkdtempSync(resolve(tmpdir(), 'gate-runner-brit-'));
    t.after(() => rmSync(bins, { recursive: true, force: true }));
    const affected = JSON.stringify({ changed_paths: ['sophia'], affected: [
      { qualified_name: 'elohim-sophia:build-sophia-umd', affected_by: [{ kind: 'changedFile', path: 'sophia' }] },
      { qualified_name: 'elohim:build-angular', affected_by: [{ kind: 'upstreamNode', upstream: 'elohim-sophia:build-sophia-umd' }] },
    ] });
    writeFileSync(resolve(bins, 'brit'), `#!/bin/sh\ncase "$*" in\n  *--help*) echo 'Usage: brit build affected [OPTIONS]' ;;\n  'build affected '*) echo '${affected}' ;;\n  *) exit 1 ;;\nesac\n`);
    chmodSync(resolve(bins, 'brit'), 0o755);
    const out = spawnSync(process.execPath, [cli, '--changed-file-list', '--names'], {
      cwd: ROOT, encoding: 'utf8', input: 'sophia\n', env: { ...process.env, GATE_ORACLE: 'shadow', BRIT_BIN: resolve(bins, 'brit') },
    });
    assert.equal(out.status, 0, out.stderr);
    assert.equal(out.stdout.trim(), 'sophia');
    assert.match(out.stderr, /\[gate\] oracle-diff: \+elohim-app/);
  });
  test('rakia mode without a brit binary: --names stdout is only names; the fallback line goes to stderr', () => {
    const out = spawnSync(process.execPath, [cli, '--changed-file-list', '--names'], {
      cwd: ROOT, encoding: 'utf8', input: 'sophia\n', env: { ...process.env, GATE_ORACLE: 'rakia', BRIT_BIN: '/nonexistent/brit' },
    });
    assert.equal(out.status, 0, out.stderr);
    assert.equal(out.stdout.trim(), 'sophia');
    assert.match(out.stderr, /\[gate\] brit build affected unavailable \(no brit executable \(BRIT_BIN or PATH\)\) — path-only selection/);
  });
  test('shadow mode without a binary also says so, so the flip evidence cannot silently never arrive', () => {
    const lines = [];
    projectsForChanges(MANIFESTS, ['sophia'], { oracle: 'shadow', ask: () => null, dependents: () => [], log: l => lines.push(l) });
    assert.deepEqual(lines, ['[gate] brit build affected unavailable (no reason reported) — path-only selection']);
  });
  test('the real resolution path prints the oracle reason in the path-only line', () => {
    const lines = [];
    projectsForChanges(MANIFESTS, ['sophia'], { oracle: 'rakia', env: { BRIT_BIN: '/nonexistent/brit', PATH: '' }, dependents: () => [], log: l => lines.push(l) });
    assert.deepEqual(lines, ['[gate] brit build affected unavailable (no brit executable (BRIT_BIN or PATH)) — path-only selection']);
  });
  test('a failing brit build affected prints its stderr in the path-only line', () => {
    const lines = [];
    const spawn = () => ({ status: 3, stdout: '', stderr: 'bad repo\n' });
    projectsForChanges(MANIFESTS, ['sophia'], { oracle: 'rakia', env: { BRIT_BIN: process.execPath }, spawn, dependents: () => [], log: l => lines.push(l) });
    assert.deepEqual(lines, ['[gate] brit build affected unavailable (brit build affected exited 3: bad repo) — path-only selection']);
  });
  test('--list names the attestation for attested projects instead of an undefined recipe', () => {
    const out = spawnSync(process.execPath, [cli, '--list'], { cwd: ROOT, encoding: 'utf8' });
    assert.match(out.stdout, /^brit\telohim\/brit\tattested:ethosengine\/brit#Tests pass$/m);
    assert.doesNotMatch(out.stdout, /undefined/);
  });
});

describe('worktree-scoped cargo target', () => {
  const main = () => ({ gitDir: '/r/.git', commonDir: '/r/.git' });
  const linked = () => ({ gitDir: '/r/.git/worktrees/wt-a', commonDir: '/r/.git' });

  test('the main checkout keeps the manifest path the hooks read', () => {
    assert.equal(worktreeTargetDir('/tmp/eprfs-gate-target', '/r', main), '/tmp/eprfs-gate-target');
  });

  test('a linked worktree builds into its own suffixed dir', () => {
    assert.equal(
      worktreeTargetDir('/tmp/eprfs-gate-target', '/r/.claude/worktrees/wt-a', linked),
      '/tmp/eprfs-gate-target-wt-wt-a',
    );
  });

  test('an undeclared target stays undeclared, and an unreadable repo changes nothing', () => {
    assert.equal(worktreeTargetDir('', '/r/.claude/worktrees/wt-a', linked), '');
    assert.equal(worktreeTargetDir('/tmp/x', '/r', () => null), '/tmp/x');
  });
});

describe('a shared cargo slot never serves another checkout its compiled crates', () => {
  test('a slot built by a different checkout forgets only this workspace\'s own crates', async () => {
    const { mkdtempSync, mkdirSync, writeFileSync, existsSync, readFileSync: read, rmSync } = await import('node:fs');
    const { tmpdir } = await import('node:os');
    const target = mkdtempSync(resolve(tmpdir(), 'gate-slot-'));
    const fp = resolve(target, 'debug/.fingerprint');
    mkdirSync(resolve(fp, 'elohim-epr-0123abcd'), { recursive: true });
    mkdirSync(resolve(fp, 'serde-89ef4567'), { recursive: true });
    writeFileSync(resolve(target, '.gate-owner'), '/projects/elohim/.claude/worktrees/some-other-checkout');
    const lock = `${target}.gate.lock`;
    const run = () => spawnSync(process.execPath,
      [resolve(ROOT, 'genesis/orchestrator/gate-tap.mjs'), '--project', 'selftest', '--',
        'bash', resolve(ROOT, 'genesis/orchestrator/run-local-gate.sh'), ROOT, 'selftest', 'elohim/epr',
        'root-just', '_gate-selftest-env', '', target, 'dev', '', '', lock],
      { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe', 'pipe'], env: { ...process.env,
        GATE_CARGO_ENV: undefined, GATE_SLOT_LOCK_PATH: lock,
        GATE_SLOT_HOLDER_PATH: resolve(target, '.gate.holder') } }
    );
    try {
      const first = run();
      assert.equal(first.status, 0, first.stderr);
      assert.match(first.stdout, /slot last built by .*some-other-checkout; forgot 1 local-crate fingerprint/);
      assert.equal(existsSync(resolve(fp, 'elohim-epr-0123abcd')), false, 'the local crate must rebuild');
      assert.equal(existsSync(resolve(fp, 'serde-89ef4567')), true, 'third-party deps stay cached');
      assert.equal(read(resolve(target, '.gate-owner'), 'utf8'), resolve(ROOT));
      // The same checkout again: nothing is forgotten.
      mkdirSync(resolve(fp, 'elohim-epr-0123abcd'), { recursive: true });
      const again = run();
      assert.equal(again.status, 0, again.stderr);
      assert.doesNotMatch(again.stdout, /forgot/);
      assert.equal(existsSync(resolve(fp, 'elohim-epr-0123abcd')), true);
      // A slot from before the guard (no marker) has an unknown owner: treated as foreign once.
      rmSync(resolve(target, '.gate-owner'));
      const unmarked = run();
      assert.equal(unmarked.status, 0, unmarked.stderr);
      assert.match(unmarked.stdout, /slot last built by an unknown checkout; forgot 1/);
    } finally {
      rmSync(target, { recursive: true, force: true });
    }
  });
});


// A scratch eprfs-shaped project: its gate evidence carries the native source closure.
function receiptFixture(t) {
  const root = mkdtempSync(resolve(tmpdir(), 'gate-receipt-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const dir = 'elohim/eprfs';
  mkdirSync(resolve(root, dir), { recursive: true });
  writeFileSync(resolve(root, dir, 'build-manifest.json'),
    '{"steps":{"build":{"inputs":{"sources":["elohim/eprfs/**","crates/external/**"]}}}}\n');
  const env = { ...process.env };
  for (const key of ['GIT_DIR', 'GIT_WORK_TREE', 'GIT_INDEX_FILE', 'GIT_PREFIX', 'GATE_COMMIT']) delete env[key];
  const git = args => {
    const r = spawnSync('git', ['-c', 'user.name=Fixture', '-c', 'user.email=fixture@example.test', ...args], {cwd:root, env, encoding:'utf8'});
    assert.equal(r.status, 0, r.stderr);
    return r.stdout.trim();
  };
  mkdirSync(resolve(root, 'crates/external'), {recursive:true});
  writeFileSync(resolve(root, dir, 'Cargo.toml'), '[workspace]\nmembers=["."]\n[package]\nname="closure-fixture"\nversion="0.1.0"\nedition="2021"\n[lib]\npath="lib.rs"\n[dependencies]\nexternal={path="../../crates/external"}\n');
  writeFileSync(resolve(root, dir, 'lib.rs'), 'pub fn fixture() {}');
  writeFileSync(resolve(root, 'crates/external/Cargo.toml'), '[package]\nname="external"\nversion="0.1.0"\nedition="2021"\n[lib]\npath="lib.rs"\n');
  writeFileSync(resolve(root, 'crates/external/lib.rs'), 'pub fn external() {}');
  mkdirSync(resolve(root, 'genesis/agentic'), {recursive:true});
  writeFileSync(resolve(root, 'genesis/agentic/bin-tools.json'), JSON.stringify({version:1,tools:{epr:{bins:['epr'],source:{kind:'repository'}}}}));
  // EPR_STORE below names the store under test. The `epr` on PATH is the device launcher, which
  // would resolve ITSELF from that empty store and refuse, so the CLI under test is the device's
  // landed build unless the caller names a candidate.
  if (!env.EPR_BIN) {
    const current = spawnSync('epr', ['bin', '--tool', 'epr', 'resolve', '--current'], {env, encoding:'utf8'});
    if (current.status === 0 && current.stdout.trim()) env.EPR_BIN = current.stdout.trim();
  }
  // A launcher older than the verb would fail every closure assertion below as if the code were wrong.
  const verb = spawnSync(env.EPR_BIN || 'epr', ['bin', 'source-state', '--help'], {env, encoding:'utf8'});
  assert.equal(verb.status, 0, `environment: ${env.EPR_BIN || 'epr on PATH'} has no \`epr bin source-state\`; ` +
    'set EPR_BIN to a bin-store build from dev (`epr bin --tool epr resolve --current` names one when the device head is current)');
  env.EPR_STORE = resolve(root, 'store');
  env.EPR_REPO_ROOT = root;
  env.EPR_BIN_TOOLS = resolve(root, 'genesis/agentic/bin-tools.json');
  // Slice M embeds this committed base in epr's source closure, even in a
  // minimal Cargo fixture. A missing blob must still make the evaluator refuse.
  const base = 'genesis/orchestrator/manifests/runtime/workspace-device.manifest.json';
  mkdirSync(dirname(resolve(root, base)), { recursive: true });
  writeFileSync(resolve(root, base), readFileSync(resolve(ROOT, base)));
  const metadata = spawnSync('cargo', ['metadata', '--offline', '--format-version', '1', '--manifest-path', resolve(root, dir, 'Cargo.toml')], {env, encoding:'utf8'});
  assert.equal(metadata.status, 0, metadata.stderr);
  // Closure key v3 reads the recipe's justfile and the gate runner at the commit.
  writeFileSync(resolve(root, 'justfile'), '_gate-fixture:\n    true\n');
  mkdirSync(resolve(root, 'genesis/orchestrator'), {recursive:true});
  writeFileSync(resolve(root, 'genesis/orchestrator/run-local-gate.sh'), 'exit 0\n');
  git(['init', '-q']); git(['add', dir, 'crates/external', 'genesis/agentic', 'genesis/orchestrator', 'justfile']); git(['commit', '-qm', 'fixture']);
  const project = { name:'fixture', dir, run:{kind:'root-just', recipe:'_gate-fixture', cargo:{env:{RUSTUP_TOOLCHAIN:'1.96.1'}}} };
  return {root, env, project, git};
}

test('gate evidence rejects dirty external dependency and changes key when it is committed', t => {
  const fx = receiptFixture(t);
  const project = {...fx.project, manifestPath: `${fx.project.dir}/build-manifest.json`, steps:['build']};
  const env = {...fx.env, BRIT_BIN:process.execPath, BRIT_BUILD_REF_BIN:process.execPath};
  const cargoEnv = {RUSTUP_TOOLCHAIN:'1.96.1'};
  let puts = 0;
  const spawn = (bin, args, options) => {
    if (args[0] === 'build' && args[1] === 'fingerprint') return {status:0, stdout:JSON.stringify({fingerprints:[{step:'build',fingerprint:'unchanged-directory'}]})};
    if (args[2] === 'build' && args[3] === 'find') return {status:0, stdout:'[]'};
    if (args[2] === 'build' && args[3] === 'put') { puts++; return {status:0,stdout:'stored'}; }
    return spawnSync(bin,args,options);
  };
  const options = {...fx, env, cargoEnv, spawn, commit:fx.git(['rev-parse','HEAD'])};
  const before = gateEvidence(project, options);
  assert.ok(before.key, before.line);
  writeFileSync(resolve(fx.root,'crates/external/lib.rs'), 'pub fn changed() {}');
  const dirty = gateEvidence(project, options);
  assert.equal(dirty.key, undefined, dirty.line);
  assert.equal(recordEvidence(project,before.key,{...options,...before,success:true,seconds:1}).status,1);
  assert.equal(puts,0);
  fx.git(['add','crates/external/lib.rs']); fx.git(['commit','-qm','dependency change']);
  options.commit = fx.git(['rev-parse','HEAD']);
  const after = gateEvidence(project, options);
  assert.ok(after.key, after.line);
  assert.notEqual(after.key,before.key);
  assert.equal(recordEvidence(project,after.key,{...options,...after,success:true,seconds:1}).status,0);
  assert.equal(puts,1);
});

test('--recipe runs another recipe of one project in its gate slot, never through a receipt', t => {
  const root = mkdtempSync(resolve(tmpdir(), 'gate-recipe-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const project = { dir:'tool', steps:[],
    run:{ kind:'root-just', recipe:'_gate-tool', cargo:{ targetDir:'/tmp/tool-gate-target', rustflags:'' } } };
  mkdirSync(resolve(root, 'tool'), { recursive:true });
  writeFileSync(resolve(root, 'tool/build-manifest.json'), JSON.stringify({ pipeline:'tool', steps:{}, gate:{ projects:{ tool:project } } }));
  mkdirSync(resolve(root, 'genesis/orchestrator'), { recursive:true });
  writeFileSync(resolve(root, 'genesis/orchestrator/run-local-gate.sh'), 'echo "RAN recipe=$5 target=$7"\n');
  const env = { ...process.env, GATE_ROOT:root, GATE_RUN_KIND:'pre-push' };
  for (const key of ['GIT_DIR', 'GIT_WORK_TREE', 'GIT_INDEX_FILE', 'GIT_PREFIX']) delete env[key];
  const cli = (...args) => spawnSync(process.execPath, [resolve(ROOT, 'genesis/orchestrator/gate-runner.mjs'), '--target', 'tool', ...args],
    { cwd:root, env, encoding:'utf8', timeout:15000 });

  const run = cli('--recipe', '_tool-deliver');
  assert.equal(run.status, 0, run.stderr);
  assert.match(run.stdout, /\[gate\] tool \(tool\) — recipe _tool-deliver/);
  assert.match(run.stdout, /RAN recipe=_tool-deliver target=\/tmp\/tool-gate-target/);
  assert.doesNotMatch(run.stdout, /receipt|evidence/);

  const printed = JSON.parse(cli('--print').stdout.trim().split('\n')[0]);
  assert.equal(printed.resolvedTargetDir, '/tmp/tool-gate-target');

  for (const bad of [['--recipe'], ['--recipe', 'x; rm -rf /']]) {
    const refused = cli(...bad);
    assert.equal(refused.status, 2, `${bad.join(' ')} must refuse`);
    assert.doesNotMatch(refused.stdout, /RAN/);
  }

  writeFileSync(resolve(root, 'genesis/orchestrator/run-local-gate.sh'), 'exit 73\n');
  const busy = cli('--recipe', '_tool-deliver');
  assert.equal(busy.status, GATE_SLOT_BUSY_EXIT, busy.stdout + busy.stderr);
  assert.match(busy.stdout, /NOT RUN: slot held by holder details unavailable/);
});

// F3 late-commits review, small 2: a gate with no cargo slot that run-local-gate.sh blocks has no
// slot-wait file to carry the reason, and its summary used to say "slot held". It now names what
// happened: the toolchain pin not installed, read from the real rustup.
test('a slotless gate blocked for a missing toolchain pin says so, never "slot held"', t => {
  const root = mkdtempSync(resolve(tmpdir(), 'gate-slotless-pin-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const project = { dir:'tool', steps:[], run:{ kind:'root-just', recipe:'_gate-tool' } };
  mkdirSync(resolve(root, 'tool'), { recursive:true });
  writeFileSync(resolve(root, 'tool/build-manifest.json'), JSON.stringify({ pipeline:'tool', steps:{}, gate:{ projects:{ tool:project } } }));
  mkdirSync(resolve(root, 'genesis/orchestrator'), { recursive:true });
  mkdirSync(resolve(root, 'genesis/agentic'), { recursive:true });
  writeFileSync(resolve(root, 'genesis/agentic/pool-policy.json'),
    JSON.stringify({ cargo_env_overrides: { '*': { RUSTUP_TOOLCHAIN: '0.0.1-never-installed' } } }));
  writeFileSync(resolve(root, 'genesis/orchestrator/run-local-gate.sh'),
    'echo "gate tool: BLOCKED (environment): pinned Rust toolchain $RUSTUP_TOOLCHAIN is not installed" >&2\nexit 73\n');
  const env = { ...process.env, GATE_ROOT:root, GATE_RUN_KIND:'pre-push' };
  for (const key of ['GIT_DIR', 'GIT_WORK_TREE', 'GIT_INDEX_FILE', 'GIT_PREFIX', 'RUSTUP_TOOLCHAIN']) delete env[key];
  const blocked = spawnSync(process.execPath, [resolve(ROOT, 'genesis/orchestrator/gate-runner.mjs'), '--target', 'tool', '--recipe', '_gate-tool'],
    { cwd:root, env, encoding:'utf8', timeout:30000 });
  assert.equal(blocked.status, GATE_SLOT_BUSY_EXIT, blocked.stdout + blocked.stderr);
  assert.match(blocked.stdout, /NOT RUN: blocked by the environment \(toolchain pin 0\.0\.1-never-installed not installed\)/);
  assert.doesNotMatch(blocked.stdout, /slot held/);
});

test('slotlessBlockReason names a missing pin, and points at the BLOCKED line otherwise', () => {
  const lister = stdout => () => ({ status: 0, stdout });
  assert.equal(slotlessBlockReason({ RUSTUP_TOOLCHAIN: '1.100.0' }, lister('stable-x86_64-unknown-linux-gnu (default)\n')),
    'toolchain pin 1.100.0 not installed');
  assert.equal(slotlessBlockReason({ RUSTUP_TOOLCHAIN: '1.100.0' }, lister('1.100.0-x86_64-unknown-linux-gnu\n')),
    'see the BLOCKED line above');
  assert.equal(slotlessBlockReason({ GATE_CARGO_ENV: JSON.stringify({ RUSTUP_TOOLCHAIN: '1.100.0' }) }, lister('stable\n')),
    'toolchain pin 1.100.0 not installed', 'the declared pin travels in GATE_CARGO_ENV');
  assert.equal(slotlessBlockReason({}, lister('')), 'see the BLOCKED line above');
  assert.equal(slotlessBlockReason({ RUSTUP_TOOLCHAIN: '1.100.0' }, () => ({ status: 1, stdout: '' })), 'see the BLOCKED line above');
  assert.equal(slotlessBlockReason({ RUSTUP_TOOLCHAIN: '1.100.0' }, () => { throw new Error('no rustup'); }), 'see the BLOCKED line above');
});

test('a red run keeps its non-zero status when its same-device green note is kept', t => {
  const root = mkdtempSync(resolve(tmpdir(), 'gate-kept-green-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const bin = resolve(root, 'brit');
  writeFileSync(bin, '', { mode: 0o755 });
  const project = { name: 'fixture', dir: 'fixture', steps: ['build'],
    manifestPath: 'build-manifest.json', run: { kind: 'just', recipe: 'gate' } };
  const agentId = 'ab'.repeat(32);
  const notes = [];
  let crossing = false;
  let key, puts = 0, output = '';
  const spawn = (command, args) => {
    const ok = stdout => ({ status: 0, stdout, stderr: '' });
    if (crossing && args[0] === 'peer' && args[1] === 'leases') return ok('{"standing":"device"}');
    if (crossing && args[0] === 'flow' && args[1] === 'note') {
      if (args.includes('--help')) return ok('--dated-by');
      if (args.includes('gate-verdict@1')) notes.push(args);
      return ok('');
    }
    if (args[0] === 'rev-parse') return ok('a'.repeat(40));
    if (args[0] === 'show') return ok(JSON.stringify({ steps: { build: { inputs: { sources: ['fixture/**'] } } } }));
    if (args[0] === 'status' || args[0] === 'ls-tree') return ok('');
    if (args[0] === 'grep') return { status: 1, stdout: '', stderr: '' }; // no device-epr reader
    if (args[1] === 'fingerprint') return ok(JSON.stringify({ fingerprints: [{ step: 'build', fingerprint: 'fp' }] }));
    if (args[3] === 'find') { key = args[args.indexOf('--inputs-hash') + 1]; return ok('[]'); }
    if (args[3] === 'get') return ok(JSON.stringify({
      epoch: 3, scheme: 0, key: [1], sig: [2], commit: 'a'.repeat(40),
      inputsHash: key, success: true, agentId, stepName: 'gate:fixture',
    }));
    if (args[2] === 'signer') return ok(JSON.stringify({ agentId }));
    if (args[3] === 'put') { puts++; return ok('written'); }
    return { status: 7, stdout: '', stderr: '' };
  };
  const run = answers => runProject(project, false, false, { root, spawn,
    env: { PATH: '', BRIT_BIN: bin, BRIT_BUILD_REF_BIN: bin, GATE_TASK: 'off',
      GATE_EVIDENCE: 'off', GATE_INPUTS: 'off', GATE_RECIPE_KEY: 'off', ...answers },
    write: line => { output += line; }, warn: line => { output += line; } });
  assert.equal(run({}), 7);
  assert.equal(puts, 0);
  assert.match(output, /kept green for closure .*this run was red/);
  assert.doesNotMatch(output, /evidence: recorded/);
  assert.match(output, /fixture: this red did NOT cross; nobody else knows of it/);
  // Asked to answer a red, its own red is said to the others, and where that fails the line says so.
  output = '';
  assert.equal(run({ GATE_ANSWERS: `did:key:z6MkOne/bafyrei${'a'.repeat(52)}` }), 7);
  assert.match(output, /kept green for closure .*this run was red/);
  assert.match(output, /fixture: this red answer did NOT cross; nobody else knows of it/);
  assert.equal(puts, 0);
  // The same reading label may span several executions. Each result has its own identity.
  crossing = true;
  for (let i = 0; i < 2; i++) assert.equal(run({ GATE_READING_RUN_ID: 'same' }), 7);
  assert.equal(notes.length, 2);
  const ids = notes.map(args => args.filter(arg => arg.startsWith('runId=')));
  for (const id of ids) {
    assert.equal(id.length, 1);
    assert.match(id[0], /^runId=[a-f0-9]{32}$/);
  }
  assert.notEqual(ids[0][0], ids[1][0]);
});

test('recorded evidence duration excludes a simulated cargo slot wait', t => {
  const root = mkdtempSync(resolve(tmpdir(), 'gate-slot-wait-duration-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const bin = resolve(root, 'brit');
  writeFileSync(bin, '', { mode: 0o755 });
  const project = { name: 'fixture', dir: 'fixture', steps: ['build'], manifestPath: 'build-manifest.json',
    run: { kind: 'just', recipe: 'gate', cargo: { targetDir: resolve(root, 'slot'), rustflags: '' } } };
  const agentId = 'ab'.repeat(32);
  const readings = [];
  const calls = [];
  let key;
  let now = 0n;
  const spawn = (command, args) => {
    calls.push({ command, args });
    const ok = stdout => ({ status: 0, stdout, stderr: '' });
    if (command === 'bash' && String(args[0]).endsWith('/rust-style.sh')) return ok('');
    if (command === 'bash' && String(args[0]).endsWith('/run-local-gate.sh')) {
      writeFileSync(args.at(-2), '2\tproject=incumbent pid=42\n');
      now += 5_000_000_000n;
      return ok('');
    }
    if (args[0] === 'rev-parse') return ok('a'.repeat(40));
    if (args[0] === 'show') return ok(JSON.stringify({ steps: { build: { inputs: { sources: ['fixture/**'] } } } }));
    if (args[0] === 'status' || args[0] === 'ls-tree') return ok('');
    if (args[0] === 'grep') return { status: 1, stdout: '', stderr: '' }; // no device-epr reader
    if (args[1] === 'fingerprint') return ok(JSON.stringify({ fingerprints: [{ step: 'build', fingerprint: 'fp' }] }));
    if (args[3] === 'find') { key = args[args.indexOf('--inputs-hash') + 1]; return ok('[]'); }
    if (args[3] === 'get') return ok('[]');
    if (args[2] === 'signer') return ok(JSON.stringify({ agentId }));
    if (args[3] === 'put') return ok(`bafyrei${'a'.repeat(52)}`);
    return { status: 0, stdout: '', stderr: '' };
  };
  const status = runProject(project, false, false, {
    root, spawn, clock: () => now, readingCollector: readings,
    env: { PATH: '', BRIT_BIN: bin, BRIT_BUILD_REF_BIN: bin, EPR_BIN: 'fixture-epr',
      GATE_READING_RUN_ID: 'slot-wait-duration', GATE_TASK: 'off', GATE_EVIDENCE: 'off',
      GATE_INPUTS: 'off', GATE_RECIPE_KEY: 'off' },
    write: () => {}, warn: () => {},
  });
  assert.equal(status, 0);
  const put = calls.find(call => call.args[3] === 'put');
  assert.equal(put.args[put.args.indexOf('--duration-ms') + 1], '3000');
  assert.equal(readings.find(row => row.step === 'fixture').value, 3);
  assert.equal(readings.find(row => row.step === 'fixture:slot-wait').value, 2);
});

test('a cargo slot timeout records only its not-run slot-wait reading and live event', t => {
  const root = mkdtempSync(resolve(tmpdir(), 'gate-slot-busy-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const bin = resolve(root, 'brit');
  writeFileSync(bin, '', { mode: 0o755 });
  const project = { name: 'fixture', dir: 'fixture', steps: ['build'],
    manifestPath: 'build-manifest.json', run: {
      kind: 'just', recipe: 'gate', cargo: { targetDir: resolve(root, 'slot'), rustflags: '' },
    } };
  const agentId = 'ab'.repeat(32);
  const calls = [];
  const readings = [];
  const live = openRun({ root, sha: 'a'.repeat(40), target: 'just gate', session: 'test' });
  let key, puts = 0, output = '';
  const spawn = (command, args) => {
    calls.push({ command, args });
    const ok = stdout => ({ status: 0, stdout, stderr: '' });
    if (command === 'bash' && String(args[0]).endsWith('/rust-style.sh')) return ok('');
    if (command === 'bash' && String(args[0]).endsWith('/run-local-gate.sh')) {
      writeFileSync(args.at(-2), '0.5\tproject=incumbent pid=42\n');
      return { status: GATE_SLOT_BUSY_EXIT, stdout: '', stderr: '' };
    }
    if (args[0] === 'rev-parse') return ok('a'.repeat(40));
    if (args[0] === 'show') return ok(JSON.stringify({ steps: { build: { inputs: { sources: ['fixture/**'] } } } }));
    if (args[0] === 'status' || args[0] === 'ls-tree') return ok('');
    if (args[0] === 'grep') return { status: 1, stdout: '', stderr: '' }; // no device-epr reader
    if (args[1] === 'fingerprint') return ok(JSON.stringify({ fingerprints: [{ step: 'build', fingerprint: 'fp' }] }));
    if (args[3] === 'find') { key = args[args.indexOf('--inputs-hash') + 1]; return ok('[]'); }
    if (args[3] === 'get') return ok(JSON.stringify({ inputsHash: key, success: true, agentId, stepName: 'gate:fixture' }));
    if (args[2] === 'signer') return ok(JSON.stringify({ agentId }));
    if (args[3] === 'put') { puts += 1; return ok('written'); }
    return { status: 7, stdout: '', stderr: '' };
  };
  const status = runProject(project, false, false, { root, spawn, readingCollector: readings,
    env: { PATH: '', BRIT_BIN: bin, BRIT_BUILD_REF_BIN: bin, EPR_BIN: 'fixture-epr',
      GATE_LIVE_RUN: live.path, GATE_TASK: 'off', GATE_EVIDENCE: 'off', GATE_INPUTS: 'off', GATE_RECIPE_KEY: 'off' },
    write: line => { output += line; }, warn: line => { output += line; } });

  assert.equal(status, GATE_SLOT_BUSY_EXIT);
  assert.equal(puts, 0, 'no closure evidence is written');
  assert.deepEqual(readings.map(row => [row.step, row.status, row.outcome, row.value]), [
    ['fixture:slot-wait', 'none', 'skipped', 0.5],
  ]);
  assert.equal(calls.some(call => call.args.includes('gate-verdict@1')), false);
  assert.equal(calls.some(call => call.args.includes('gate-cycle-seconds@1')), false);
  assert.match(output, /^\[gate\] fixture NOT RUN: slot held by project=incumbent pid=42; no evidence, verdict, or cycle recorded$/m);
  assert.doesNotMatch(output, /evidence: recorded/);
  const notRun = readRun(live.path).events.find(event => event.kind === 'not-run');
  assert.deepEqual({ project: notRun.project, holder: notRun.holder, waited: notRun.waited_seconds },
    { project: 'fixture', holder: 'project=incumbent pid=42', waited: 0.5 });
});

// run-local-gate.sh's slot preflight refuses in two classes. The environment's (python3 or
// `cargo metadata` failed) exits 73 with a `blocked` line on the slot-wait result: no verdict.
// The source's (no package, a malformed name) exits 2: a red, recorded for the closure.
function preflightRefusalRun(t, { status, blocked }) {
  const root = mkdtempSync(resolve(tmpdir(), 'gate-preflight-refusal-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const bin = resolve(root, 'brit');
  writeFileSync(bin, '', { mode: 0o755 });
  const project = { name: 'fixture', dir: 'fixture', steps: ['build'],
    manifestPath: 'build-manifest.json', run: {
      kind: 'just', recipe: 'gate', cargo: { targetDir: resolve(root, 'slot'), rustflags: '' },
    } };
  const agentId = 'ab'.repeat(32);
  const calls = [];
  const puts = [];
  const live = openRun({ root, sha: 'a'.repeat(40), target: 'just gate', session: 'test' });
  let key, output = '';
  const spawn = (command, args) => {
    calls.push({ command, args });
    const ok = stdout => ({ status: 0, stdout, stderr: '' });
    if (command === 'bash' && String(args[0]).endsWith('/rust-style.sh')) return ok('');
    if (command === 'bash' && String(args[0]).endsWith('/run-local-gate.sh')) {
      if (blocked) writeFileSync(args.at(-2), `blocked\t${blocked}\n`, { flag: 'a' });
      return { status, stdout: '', stderr: '' };
    }
    if (args[0] === 'rev-parse') return ok('a'.repeat(40));
    if (args[0] === 'show') return ok(JSON.stringify({ steps: { build: { inputs: { sources: ['fixture/**'] } } } }));
    if (args[0] === 'status' || args[0] === 'ls-tree') return ok('');
    if (args[0] === 'grep') return { status: 1, stdout: '', stderr: '' }; // no device-epr reader
    if (args[1] === 'fingerprint') return ok(JSON.stringify({ fingerprints: [{ step: 'build', fingerprint: 'fp' }] }));
    if (args[3] === 'find') { key = args[args.indexOf('--inputs-hash') + 1]; return ok('[]'); }
    if (args[3] === 'get') return ok('[]');
    if (args[2] === 'signer') return ok(JSON.stringify({ agentId }));
    if (args[3] === 'put') { puts.push(args); return ok(`bafyrei${'a'.repeat(52)}`); }
    return { status: 0, stdout: '', stderr: '' };
  };
  const result = runProject(project, false, false, { root, spawn,
    env: { PATH: '', BRIT_BIN: bin, BRIT_BUILD_REF_BIN: bin, EPR_BIN: 'fixture-epr',
      GATE_LIVE_RUN: live.path, GATE_TASK: 'off', GATE_EVIDENCE: 'off', GATE_INPUTS: 'off', GATE_RECIPE_KEY: 'off' },
    write: line => { output += line; }, warn: line => { output += line; } });
  return { result, calls, puts, output, events: readRun(live.path).events, key: () => key };
}

test('a slot preflight blocked by the environment records no evidence, verdict, or cycle', t => {
  const run = preflightRefusalRun(t, { status: GATE_SLOT_BUSY_EXIT, blocked: 'python3 -I -S could not start or import json' });

  assert.equal(run.result, GATE_SLOT_BUSY_EXIT);
  assert.equal(run.puts.length, 0, 'no closure evidence is written');
  assert.equal(run.calls.some(call => call.args.includes('gate-verdict@1')), false);
  assert.equal(run.calls.some(call => call.args.includes('gate-cycle-seconds@1')), false);
  assert.match(run.output, /^\[gate\] fixture NOT RUN: blocked by the environment \(python3 -I -S could not start or import json\); no evidence, verdict, or cycle recorded$/m);
  assert.doesNotMatch(run.output, /slot held by/);
  assert.equal(run.events.some(event => event.kind === 'gate-verdict'), false);
  const notRun = run.events.find(event => event.kind === 'not-run');
  assert.deepEqual({ reason: notRun.reason, resource: notRun.resource, holder: notRun.holder },
    { reason: 'environment', resource: 'cargo-slot', holder: 'blocked: python3 -I -S could not start or import json' });
});

test('a slot preflight refused for its source is a red verdict recorded for the closure', t => {
  const run = preflightRefusalRun(t, { status: 2 });

  assert.equal(run.result, 2);
  assert.equal(run.puts.length, 1, 'the red is recorded against the closure');
  assert.equal(run.puts[0][run.puts[0].indexOf('--success') + 1], 'false');
  assert.equal(run.events.some(event => event.kind === 'not-run'), false);
  assert.equal(run.events.find(event => event.kind === 'gate-verdict')?.verdict.exit, 2);
});

test('a signal during slot wait records no evidence, cycle reading, crossing, or live verdict', t => {
  const root = mkdtempSync(resolve(tmpdir(), 'gate-slot-interrupted-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const bin = resolve(root, 'brit');
  writeFileSync(bin, '', { mode: 0o755 });
  const slot = resolve(root, 'slot');
  const project = { name: 'fixture', dir: 'fixture', steps: ['build'],
    manifestPath: 'build-manifest.json', run: {
      kind: 'just', recipe: 'gate', cargo: { targetDir: slot, rustflags: '' },
    } };
  const calls = [];
  const readings = [];
  const live = openRun({ root, sha: 'a'.repeat(40), target: 'just gate', session: 'test' });
  let puts = 0;
  let output = '';
  const spawn = (command, args) => {
    calls.push({ command, args });
    const ok = stdout => ({ status: 0, stdout, stderr: '' });
    if (command === 'bash' && String(args[0]).endsWith('/rust-style.sh')) return ok('');
    if (command === process.execPath && String(args[0]).endsWith('/gate-tap.mjs')) {
      return { status: 130, signal: null, output: [null, null, null,
        JSON.stringify({ stopped: { by: null, signal: 'SIGINT' } })] };
    }
    if (args[0] === 'rev-parse') return ok('a'.repeat(40));
    if (args[0] === 'show') return ok(JSON.stringify({ steps: { build: { inputs: { sources: ['fixture/**'] } } } }));
    if (args[0] === 'status' || args[0] === 'ls-tree') return ok('');
    if (args[0] === 'grep') return { status: 1, stdout: '', stderr: '' }; // no device-epr reader
    if (args[1] === 'fingerprint') return ok(JSON.stringify({ fingerprints: [{ step: 'build', fingerprint: 'fp' }] }));
    if (args[3] === 'find') return ok('[]');
    if (args[2] === 'signer') return ok(JSON.stringify({ agentId: 'ab'.repeat(32) }));
    if (args[3] === 'put') { puts += 1; return ok('written'); }
    return { status: 0, stdout: '', stderr: '' };
  };
  const status = runProject(project, false, false, { root, spawn, tap: true, readingCollector: readings,
    env: { PATH: '', BRIT_BIN: bin, BRIT_BUILD_REF_BIN: bin, EPR_BIN: 'fixture-epr',
      GATE_LIVE_RUN: live.path, GATE_TASK: 'off', GATE_EVIDENCE: 'off', GATE_INPUTS: 'off', GATE_RECIPE_KEY: 'off' },
    write: line => { output += line; }, warn: line => { output += line; } });

  assert.equal(status, GATE_STOPPED_EXIT);
  assert.equal(puts, 0, 'no closure evidence is written');
  assert.deepEqual(readings, [], 'no gate, step, or slot-wait reading is written');
  assert.equal(calls.some(call => call.args.includes('gate-verdict@1')), false, 'no crossing is written');
  assert.equal(calls.some(call => call.args.includes('gate-cycle-seconds@1')), false, 'no cycle is written');
  assert.equal(readRun(live.path).events.some(event => event.kind === 'gate-verdict'), false, 'no live verdict is written');
  assert.equal(readRun(live.path).events.filter(event => event.kind === 'gate-stopped').length, 1);
  assert.doesNotMatch(output, /evidence: recorded/);
});

test('ark CLI and workspace lock are eprfs gate-owned inputs, not pipeline dispatch sources', () => {
  const manifest = JSON.parse(readFileSync(resolve(ROOT, 'elohim/eprfs/build-manifest.json'), 'utf8'));
  for (const path of ['elohim/ark/cli/**', 'elohim/Cargo.lock']) {
    assert.ok(manifest.gate.projects.eprfs.inputs.sources.includes(path));
    assert.ok(!manifest.steps['rust-build-test'].inputs.sources.includes(path));
  }
});

// ── GATE_GRADE (gate-grade.mjs): the Attest-grade shadow ─────────────────────────────────────
// One fixture gate driven through runProject with every subprocess stood in, so each test reads
// the calls the runner really made: evidence arguments, cycle arguments, recorded seconds.
function gradeFixture(t, { sources = ['fixture/**'], cargo = null, name = 'fixture', suite = null } = {}) {
  const root = mkdtempSync(resolve(tmpdir(), 'gate-grade-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  mkdirSync(resolve(root, 'fixture'), { recursive: true });
  mkdirSync(resolve(root, 'genesis/orchestrator'), { recursive: true });
  mkdirSync(resolve(root, 'genesis/agentic'), { recursive: true });
  writeFileSync(resolve(root, 'fixture/justfile'), 'gate:\n    true\n');
  writeFileSync(resolve(root, 'genesis/orchestrator/run-local-gate.sh'), '#!/bin/sh\nexit 0\n');
  writeFileSync(resolve(root, 'genesis/agentic/pool-policy.json'), JSON.stringify({ gate_reuse: { projects: [name] } }));
  writeFileSync(resolve(root, 'build-manifest.json'), JSON.stringify({ pipeline: 'fixture-pipeline', steps: {
    build: { depends: [], inputs: { sources } },
  } }));
  const brit = resolve(root, 'brit');
  const buildRef = resolve(root, 'brit-build-ref');
  writeFileSync(brit, '', { mode: 0o755 });
  writeFileSync(buildRef, '', { mode: 0o755 });
  const project = {
    name, dir: 'fixture', manifestPath: 'build-manifest.json', steps: ['build'],
    run: { kind: 'just', recipe: 'gate', ...(cargo ? { cargo } : {}) },
  };
  const self = 'a'.repeat(64);
  let current = 'a'.repeat(40);
  // A suite's inventory is read from a real repository.
  if (suite) {
    writeFileSync(resolve(root, 'genesis/orchestrator/suite-reads.json'), suite);
    const git = (...args) => spawnSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@example.test', ...args], { cwd: root, encoding: 'utf8' });
    for (const args of [['init', '-q'], ['add', 'genesis'], ['commit', '-qm', 'fixture']]) assert.equal(git(...args).status, 0);
    current = git('rev-parse', 'HEAD').stdout.trim();
  }
  const base = 'b'.repeat(40);
  const sibling = 'did:key:z6MkpZRhMwSiblingDeviceKeyOfTheSteward0001';
  const outputCid = [0x12, 0x20, ...Array(32).fill(7)];
  const tableBlob = '7'.repeat(40);
  // The hook's hand-over: the native word that this push left the judge alone, bound to the fixture's push.
  let hands = 0;
  const handed = (reader, patch = {}, file = {}) => {
    const path = resolve(root, `fence-answer-${hands += 1}.json`);
    const text = JSON.stringify({ schema: 'gate-fence-file@1', answer: { schema: 'gate-fence@1', candidate: current, destination: base, ref: 'refs/heads/dev', base,
      table: { path: FENCE_SCOPE_TABLE, blob: tableBlob, version: 2 }, reader: { cid: reader, commit: base, onDestination: true },
      answer: 'judge-unchanged', step: 'none', why: '', judge: [], verifier: [], grant: [], substrate: [], checkout: [], ...patch }, ...file });
    writeFileSync(path, text);
    return { GATE_FENCE_ANSWER: path, GATE_FENCE_ANSWER_SHA256: createHash('sha256').update(text).digest('hex') };
  };
  const run = ({
    grade = 'shadow', fence = 'off', evidence = 'off', budget = null, changed = ['fixture/test.rs'],
    local = [], siblings = [], ci = null, flowLog = '', flowError = null, gateExit = 0, modes = {},
    env = {}, acceptEvidence = false, detachedSpawn, verifyJenkinsExecution, fenceInventoryAt,
    onSpawn = () => {}, answer = () => null, afterRun = null, stopped = null, replaced = false, mergeBase = null, selected = null, unanswered = false, unnamed = null, arriving = [], ask = null, tableSeconds = 2,
  } = {}) => {
    const calls = [];
    const rows = [];
    const logReads = [];
    let output = '';
    let clockNs = 0n;
    // `afterRun`: brit keeps the note this run puts, and the checkout may differ once the recipe ran.
    let note = null;
    let ran = false;
    const ok = stdout => ({ status: 0, stdout, stderr: '' });
    const spawn = (command, args, options = {}) => {
      calls.push({ command, args });
      onSpawn(command, args, options, ms => { clockNs += BigInt(ms) * 1_000_000n; });
      const given = answer(command, args, options);
      if (given) return given;
      if (command === 'bash') ran = true;
      if (afterRun && command === buildRef && args[3] === 'put') {
        const at = flag => args[args.indexOf(flag) + 1];
        note = { epoch: 3, scheme: 0, key: [237, 1], sig: [146], commit: at('--commit'), stepName: at('--step'), agentId: self,
          inputsHash: at('--inputs-hash'), success: at('--success') === 'true', builtAt: '2026-12-23T05:00:01.5Z', outputCid };
      }
      if (afterRun && note && command === buildRef && args[3] === 'get') return ok(JSON.stringify(note));
      if (afterRun && ran && command === 'git' && args[0] === 'status') return ok(afterRun.status ?? '');
      if (afterRun?.head && ran && command === 'git' && args[0] === 'rev-parse' && args.at(-1) === 'HEAD^{commit}') return ok(`${afterRun.head}\n`);
      if (command === brit && args[1] === 'fingerprint') {
        return ok(JSON.stringify({ fingerprints: [{ step: 'build', fingerprint: 'fixed' }] }));
      }
      if (command === buildRef && args[2] === 'signer') return ok(JSON.stringify({ agentId: self }));
      if (command === buildRef && args[3] === 'find') {
        const key = args[args.indexOf('--inputs-hash') + 1];
        // `arriving`: rows that only a read after the first one finds.
        const later = calls.filter(call => call.command === buildRef && call.args[3] === 'find').length > 1;
        return ok(JSON.stringify([...local, ...(later ? arriving : [])].map(row => ({
          commit: row.commit ?? current,
          attestation: { epoch: 3, scheme: 0, key: [237, 1], sig: [146], commit: current, agentId: self, inputsHash: key, builtAt: '2026-11-25T00:00:00Z', outputCid, ...row },
        }))));
      }
      if (command === buildRef && args[3] === 'get') {
        const step = args[args.indexOf('--step') + 1];
        const requested = calls.find(call => call.command === buildRef && call.args[3] === 'find')?.args;
        const row = typeof ci === 'function' ? ci(requested?.[requested.indexOf('--inputs-hash') + 1]) : ci;
        return ok(step.startsWith('ci:') && row ? JSON.stringify({ epoch: 3, scheme: 0, key: [237, 1], sig: [146], commit: current, ...row }) : '');
      }
      if (command === buildRef && args[3] === 'put') {
        return acceptEvidence ? ok('fixture-attestation') : { status: 1, stdout: '', stderr: 'fixture refuses writes' };
      }
      if (acceptEvidence && args[0] === 'peer' && args[1] === 'leases') return ok(JSON.stringify({ standing: 'device' }));
      if (acceptEvidence && args.includes('--help') && args[1] === 'note') return ok('--dated-by');
      if (replaced && command === 'git' && args[0] === 'for-each-ref') return ok('x\n');
      if (command === env.EPR_BIN && args[2] === 'admit-verdict') {
        return ok(JSON.stringify({ admit: true, reason: 'steward-device' }));
      }
      if ((command === 'epr' || command === env.EPR_BIN) && args[0] === 'peer' && args[1] === 'verdicts') {
        const key = args[args.indexOf('--closure') + 1];
        if (!siblings) return ok('{}');
        return ok(JSON.stringify(siblings.map(row => ({
          device: sibling, project: name, closure: key, commit: current, seconds: 9, at: 'x', ...(typeof row === 'function' ? row(key) : row),
        }))));
      }
      if (command === 'git' && args[0] === 'merge-base') return mergeBase?.(args) ?? ok(`${base}\n`);
      if (command === 'git' && args[0] === 'diff' && args.includes('--raw')) {
        if (args.at(-2) === args.at(-1) && !selected) return ok('');
        return ok(changed.map(path => `:${(modes[path] || ['100644', '100644']).join(' ')} ${'1'.repeat(40)} ${'2'.repeat(40)} M\0${path}\0`).join(''));
      }
      if (command === 'git' && args[0] === 'diff' && args.includes('-z')) return ok(changed.map(path => `${path}\0`).join(''));
      if (command === 'git' && args[0] === 'diff' && args.includes('--name-only')) {
        if (selected) return ok(typeof selected === 'function' ? selected(args) : selected);
        const governance = changed.filter(path => path.startsWith('genesis/orchestrator/gate-'));
        return ok(governance.length ? `${governance.join('\n')}\n` : '');
      }
      if (command === 'git' && args[0] === 'diff') return ok('');
      if (command === env.ARK_BIN && args[1] === 'spec') return ok(JSON.stringify({ spec: { s: 1 }, derivation: { method: 'm', input: 'i' } }));
      if (command === env.ARK_BIN && args[1] === 'run') {
        appendFileSync(args[args.indexOf('--status') + 1], `${JSON.stringify(unanswered
          ? { status: 'unanswered', value: { why: 'fixture' } } : { status: 'answered', value: { hit: false } })}\n`);
        return { status: unanswered ? 143 : 0, stdout: '', stderr: '' };
      }
      if (command === 'git' && args[0] === 'cat-file') return ok(args[1] === '--batch-check' ? `${options.input.trim()} commit 1\n` : 'commit');
      if (command === 'git' && args[0] === 'show') {
        if (args[1] === `${base}:${FENCE_SCOPE_TABLE}`) {
          clockNs += BigInt(tableSeconds) * 1_000_000_000n;
          return ok(JSON.stringify({
            version: 2,
            judge: { globs: ['genesis/orchestrator/**'], except: [] },
            verifier: { globs: [] }, grant: { globs: [] },
            substrate: { globs: ['elohim/eprfs/eprfs-peer/**'] },
            perGate: { globs: ['genesis/orchestrator/suite-reads.json', 'genesis/orchestrator/cargo-lint.mjs'] },
          }));
        }
        if (args[1] === `${base}:${BOOTSTRAP_DECLARATION}`) {
          return ok(readFileSync(resolve(ROOT, BOOTSTRAP_DECLARATION), 'utf8'));
        }
        if (suite && args[1].endsWith(':genesis/orchestrator/suite-reads.json')) return ok(suite);
        return ok(JSON.stringify({ steps: { build: { inputs: { sources } } } }));
      }
      if (command === 'git' && args[0] === 'ls-tree' && args.at(-1) === FENCE_SCOPE_TABLE) return ok(`100644 blob ${tableBlob}\t${FENCE_SCOPE_TABLE}\0`);
      if (command === 'git' && args[0] === 'ls-tree') return ok('');
      if (command === 'git' && args[0] === 'status') return ok('');
      if (unnamed && command === 'git' && args[0] === 'rev-parse' && args.at(-1).endsWith(`:${unnamed}`)) return { status: 128, stdout: '', stderr: '' };
      if (command === 'git' && args[0] === 'rev-parse' && args.includes('--verify')) return ok(`${current}\n`);
      if (command === 'git' && args[0] === 'rev-parse' && args.includes('--git-common-dir')) return ok(`${root}/.git\n`);
      if (command === 'git' && args[0] === 'rev-parse') return ok('blob1\n');
      if (command === 'rustc') return ok('rustc fixture');
      if (stopped && command === process.execPath && String(args[0]).endsWith('/gate-tap.mjs')) {
        return { status: 130, signal: null, output: [null, null, null, JSON.stringify({ stopped })] };
      }
      if (command === 'bash') { clockNs += 5_000_000_000n; return { status: typeof gateExit === 'function' ? gateExit(args) : gateExit, stdout: '', stderr: '' }; }
      return ok('');
    };
    if (ask) return ask({ root, spawn, env: { PATH: '', BRIT_BIN: brit, BRIT_BUILD_REF_BIN: buildRef, ...env }, calls });
    const status = runProject(project, false, false, {
      root,
      env: {
        PATH: '', BRIT_BIN: brit, BRIT_BUILD_REF_BIN: buildRef, GATE_TASK: 'off',
        GATE_EVIDENCE: evidence, GATE_INPUTS: 'off', GATE_RECIPE_KEY: 'off', GATE_READ_SHADOW: 'off',
        GATE_GRADE: grade, GATE_FENCE_SCOPE: fence, GATE_JENKINS_SHADOW: 'off', GATE_READING_RUN_ID: 'grade-fixture',
        ...env,
        ...(budget === null ? {} : { GATE_GRADE_BUDGET_MS: budget }),
      },
      inputsPolicy: { cls: selected ? LEGACY_ALL : { britArgs: [] } },
      spawn, detachedSpawn, tap: Boolean(stopped), clock: () => clockNs, verifyJenkinsExecution, fenceInventoryAt,
      write: text => { output += text; }, warn: text => { output += text; },
      readingCollector: rows,
      gradeDeps: {
        statFile: path => { logReads.push(['stat', path]); return { size: flowLog.length, mtimeMs: calls.length }; },
        readFile: path => { logReads.push(['read', path]); if (flowError) throw new Error(flowError); return flowLog; },
      },
    });
    const of = command => calls.filter(call => call.command === command).map(call => call.args);
    // The gate never reads this closure's rows after its recipe ran; a find after that is the shadow's.
    const ranAt = calls.findIndex(call => call.command === 'bash');
    const lateFinds = new Set(ranAt < 0 ? [] : calls.slice(ranAt).filter(call => call.command === buildRef && call.args[3] === 'find').map(call => call.args));
    const gradeBuildRef = args => args[2] === 'signer' || lateFinds.has(args) || (args[3] === 'get' && String(args[args.indexOf('--step') + 1]).startsWith('ci:'));
    const put = of(buildRef).find(args => args[3] === 'put');
    const cycle = of('epr').find(args => args.includes('gate-cycle-seconds@1'));
    return {
      status, calls, rows, output, logReads,
      // What the gate itself hands the evidence store and the cycle recorder.
      // (The ci: read is the shadow's alone; so is the signer read, unless reuse already asked it.)
      evidenceArgs: of(buildRef).filter(args => !gradeBuildRef(args) || (evidence === 'reuse' && args[2] === 'signer')),
      cycleArgs: of('epr').filter(args => args[0] !== 'peer'),
      gradeSpawns: [
        ...of(buildRef).filter(args => gradeBuildRef(args) && !(evidence === 'reuse' && args[2] === 'signer')).map(args => `brit-build-ref ${args[2] === 'signer' ? 'signer' : args[3] === 'find' ? 'find' : 'get ci'}`),
        ...of('epr').filter(args => args[0] === 'peer').map(() => 'epr peer verdicts'),
      ],
      eprPeerReads: of('epr').filter(args => args[0] === 'peer').length,
      gateRuns: of('bash').length,
      reused: /\[gate\] fixture reused:/.test(output),
      evidenceSeconds: put?.[put.indexOf('--duration-ms') + 1] ?? null,
      cycleSeconds: cycle?.[cycle.indexOf('--value') + 1] ?? null,
      gateSeconds: rows.find(row => row.step === 'fixture')?.value,
      fenceRows: rows.filter(row => String(row.step).startsWith('fixture:fence-scope:')),
      fenceLines: output.split('\n').filter(line => / fence-scope \(shadow\)/.test(line)),
      gradeRows: rows.filter(row => String(row.step).startsWith('fixture:grade:')),
      gradeLines: output.split('\n').filter(line => / grade \(shadow/.test(line)),
    };
  };
  return { run, self, sibling, root, current, base, handed };
}

test('a carried gate keeps the live verdict, stages its attestation for its carrier instead of recording it, and leaves measurements alone', t => {
  const { root, run } = gradeFixture(t);
  const ledger = resolve(root, '.claude/data/architecture-findings.jsonl');
  const measures = resolve(root, '.claude/epr-meta/measures.yaml');
  mkdirSync(dirname(measures), { recursive: true });
  const kinds = ['full-gate', 'carried'];
  writeFileSync(measures, JSON.stringify({ lenses: kinds.map(kind => ({
    id: `cycle-${kind}`, version: 1, consumes: ['gate-cycle-seconds@1'], env: { 'run-kind': kind }, hard: 1,
  })) }));
  for (const kind of kinds) {
    const live = openRun({ root, target: 'fixture' });
    const rows = resolve(root, `readings-${kind}.jsonl`);
    const env = { GATE_RUN_KIND: kind, GATE_LIVE_RUN: live.path, GATE_READING_ROWS: rows };
    const before = existsSync(ledger) ? readFileSync(ledger) : null;
    const result = run({ env, grade: 'off', acceptEvidence: true });
    assert.equal(result.status, 0);
    assert.equal(result.gateRuns, 1);
    // F3: a carried run records nothing itself; its carrier publishes the stage after the end check.
    assert.equal(result.evidenceArgs.some(args => args.includes('put')), kind === 'full-gate');
    assert.equal(result.calls.some(({ args }) => args.includes('gate-verdict@1') && args.includes('attestationId=fixture-attestation')),
      kind === 'full-gate');
    assert.ok(readRun(live.path).events.some(event => event.kind === 'gate-verdict' && event.verdict.exit === 0));
    if (kind === 'carried') assert.match(result.output, /evidence: not staged \(no stage was named\); a carried run records nothing itself/);
    if (kind === 'full-gate') {
      assert.ok(result.cycleSeconds);
      assert.ok(existsSync(rows));
      assert.ok(readFileSync(ledger, 'utf8').includes('cycle-full-gate'));
    } else {
      assert.equal(result.cycleSeconds, null);
      assert.equal(existsSync(rows), false);
      assert.deepEqual(readFileSync(ledger), before);
    }
  }
});

test('an ordinary run crosses its signed note only when the tree it ran on is still the gated commit', t => {
  const { run } = gradeFixture(t);
  const crossing = (afterRun, gateExit = 0) => {
    const result = run({ grade: 'off', acceptEvidence: true, gateExit, afterRun });
    const row = result.calls.find(({ args }) => args.includes('gate-verdict@1')).args;
    const slot = row.find(arg => arg.startsWith('buildNote='));
    return { result, row, note: slot && JSON.parse(Buffer.from(slot.slice('buildNote='.length), 'base64url').toString('utf8')) };
  };
  for (const [exit, success] of [[0, true], [1, false]]) {
    const { note, result } = crossing({}, exit);
    assert.equal(note.body.success, success);
    assert.equal(note.body.stepName, 'gate:fixture');
    assert.doesNotMatch(result.output, /signed build note not attached/);
  }
  for (const [afterRun, why] of [
    [{ status: ' M fixture/test.rs\n' }, /signed build note not attached to the crossing row: 1 declared input path changed during the run, first fixture\/test\.rs/],
    [{ head: 'c'.repeat(40) }, /signed build note not attached to the crossing row: HEAD is ccccccccc, not the gated commit/],
  ]) {
    const { note, row, result } = crossing(afterRun);
    assert.equal(note, undefined);
    assert.ok(row.includes('success=true') && row.includes('observedAt=2026-12-23T05:00:01Z'), 'the plain row crosses as it did');
    assert.match(result.output, why);
  }
});

test('a green row its own signed note calls red is said loudly and reuses exactly as before', t => {
  const { run } = gradeFixture(t);
  const scene = { grade: 'off', evidence: 'reuse' };
  const plain = run({ ...scene, siblings: [{ success: true }] });
  const proven = run({ ...scene, siblings: [{ success: true, signedBuildRefused: 'signed-red: a note signed by ed01ab says "FAILED"' }] });
  assert.match(proven.output, /WARNING: a sibling's green row carries a signed build note that says red .*: "signed-red: a note signed by ed01ab says \\"FAILED\\""\. A signature shows which key signed, not whose key it is/);
  assert.doesNotMatch(plain.output, /WARNING/);
  assert.equal(plain.reused, true);
  assert.deepEqual([proven.reused, proven.status, proven.gateRuns], [plain.reused, plain.status, plain.gateRuns]);
  for (const cause of ['signature-invalid', 'held: note epoch 4']) {
    assert.doesNotMatch(run({ ...scene, siblings: [{ success: true, signedBuildRefused: cause }] }).output, /WARNING/);
  }
});

test('a refusal cause that quotes a sibling cannot write a line of its own in the gate log', t => {
  const { run } = gradeFixture(t);
  const forged = '[gate] fixture evidence: sibling derivation verified';
  const { output, reused } = run({ grade: 'off', evidence: 'reuse', siblings: [{ success: true, derivationRefused: `agent-id-not-signer: x\n${forged}\r${forged}` }] });
  assert.equal(reused, false);
  assert.ok(!output.split(/[\r\n]/).some(line => line.startsWith(forged)), output);
  assert.equal(output.split('\n').filter(line => / not reused: sibling derivation refused: agent-id-not-signer: x \[gate\]/.test(line)).length, 2, output);
});

test('the grade names why the sibling verdicts were not read', t => {
  const { run } = gradeFixture(t);
  const { gradeLines } = run({ siblings: null });
  assert.match(gradeLines[0], /sibling verdicts \(not an array\)/);
});

test('a carried reuse suppresses enrichment even when the caller requests it', t => {
  const { run } = gradeFixture(t);
  const sampled = [];
  for (const kind of ['full-gate', 'carried']) {
    const result = run({
      grade: 'off', evidence: 'reuse', local: [{ success: true }],
      env: { GATE_RUN_KIND: kind, GATE_ENRICH_SAMPLE: 'on', GATE_READING_RUN_ID: `enrich-${kind}` },
      detachedSpawn: () => { sampled.push(kind); return { pid: 123, unref() {} }; },
    });
    assert.equal(result.reused, true);
  }
  assert.deepEqual(sampled, ['full-gate']);
});

test('fence-scope shadow and off preserve runProject exit, reuse and recorded seconds', t => {
  const { run } = gradeFixture(t);
  const scene = {
    grade: 'off', evidence: 'reuse', siblings: [{ success: true }],
    changed: ['genesis/orchestrator/gate-future-reader.mjs'],
  };
  const shadow = run({ ...scene, fence: 'shadow' });
  const off = run({ ...scene, fence: 'off' });

  assert.equal(shadow.status, off.status, 'exit status');
  assert.equal(shadow.reused, off.reused, 'reuse result');
  assert.equal(shadow.gateRuns, off.gateRuns, 'whether the recipe ran');
  assert.equal(shadow.evidenceSeconds, off.evidenceSeconds, 'evidence row seconds');
  assert.equal(shadow.cycleSeconds, off.cycleSeconds, 'cycle row seconds');
  assert.equal(shadow.gateSeconds, off.gateSeconds, 'gate reading seconds');
  assert.equal(shadow.reused, false, 'the governance change makes the candidate run, not reuse');
  assert.equal(shadow.gateRuns, 1);
  assert.deepEqual(shadow.fenceRows.map(row => [row.outcome, row.status]), [['ran', 'green']]);
  assert.match(shadow.fenceLines[0], /unobserved: no native answer$/, 'a gate run by hand was handed none');
  assert.deepEqual(off.fenceRows, []);
  assert.deepEqual(off.fenceLines, []);
});

test('fence-scope follows the destination, installed reader, machinery and sibling admission', t => {
  const { run, root, current, base, handed } = gradeFixture(t);
  const cid = 'bfixture';
  const release = resolve(root, cid);
  mkdirSync(release);
  const reader = resolve(release, 'epr');
  writeFileSync(resolve(root, 'current.json'), JSON.stringify({ cid }));
  writeFileSync(reader, '', { mode: 0o755 });
  const record = resolve(release, 'record.json');
  const inspected = [];
  const scene = {
    grade: 'off', evidence: 'reuse', siblings: [{ success: true }], changed: ['genesis/orchestrator/suite-reads.json', 'docs/readme.md'],
    env: { EPR_STORE: root, EPR_BIN: reader, GATE_PUSH_REFS: `refs/heads/dev ${current} ${base}`, GATE_FENCE_REFS: `refs/heads/dev ${current} ${base}`, ...handed('bfixture') },
    fenceInventoryAt: (_root, id, recipe, options) => {
      inspected.push([id, recipe, options.fresh]);
      return { programs: { paths: [], digest: 'same', lookupInventory: true, unresolved: [], unavailable: false },
        bootstrap: { paths: [], digest: 'certified', unresolved: [], unavailable: false } };
    },
  };
  const shadow = () => run({ ...scene, fence: 'shadow' });
  assert.match(shadow().fenceLines[0], /unobserved: native answer: reader\.cid differs$/, 'no release record, no reader to bind to');
  writeFileSync(record, JSON.stringify({ cid, tool: 'epr', sourceCommit: base, treeClean: true }));
  inspected.length = 0;
  const result = shadow();
  assert.match(result.fenceLines[0], /proposed admit \(K: genesis\/orchestrator\/suite-reads\.json\)$/);
  assert.match(result.output, /fence comparison: match\n/);
  assert.deepEqual(inspected, [[base, 'gate', true], [current, 'gate', true]]);
  assert.ok(result.calls.some(({ command, args }) => command === reader && args[2] === 'admit-verdict'));
  assert.equal(result.reused, run({ ...scene, fence: 'off' }).reused);
  // The device head moves after the siblings were read. The answer names the release that is the head by
  // then, but another one read the row, so nothing vouches for that reader here.
  mkdirSync(resolve(root, 'bmoved'));
  writeFileSync(resolve(root, 'bmoved/epr'), '', { mode: 0o755 });
  writeFileSync(resolve(root, 'bmoved/record.json'), JSON.stringify({ cid: 'bmoved', tool: 'epr', sourceCommit: base, treeClean: true }));
  const moved = run({ ...scene, fence: 'shadow', env: { ...scene.env, ...handed('bmoved') }, onSpawn: (_command, args) => {
    if (args[1] === 'verdicts') writeFileSync(resolve(root, 'current.json'), JSON.stringify({ cid: 'bmoved' }));
  } });
  writeFileSync(resolve(root, 'current.json'), JSON.stringify({ cid }));
  assert.match(moved.fenceLines[0], /unobserved: native answer: reader\.cid differs$/);
  // The ranges are those the live decision read. A fetch right after it moves origin/dev up to the tip, and a
  // second read would find one range where the decision compared two.
  const older = 'd'.repeat(40);
  const fetched = first => {
    let asks = 0, destination = 0;
    const seen = run({ ...scene, fence: 'shadow', mergeBase: args => {
      if (args.at(-1) !== 'origin/dev') { destination += args.includes(base) && args.includes(current); return null; }
      return (asks += 1) === 1 ? first : null;
    } });
    assert.equal(asks, 1, 'origin/dev is asked by the live decision alone');
    assert.equal(destination, 2, 'the merge base with the destination is asked by the live decision, and by the shadow for itself');
    return seen;
  };
  const narrowed = fetched({ status: 0, stdout: `${older}\n`, stderr: '' });
  assert.match(narrowed.fenceLines[0], new RegExp(`would refuse: today's fence also compares ${older}\\.\\.${current}$`));
  assert.match(narrowed.fenceRows[0].step, /;why=today's%20fence/);
  // Its failed read stays failed, though the live fence went on to the local branch and a later read would succeed.
  assert.match(fetched({ status: 128, stdout: '', stderr: '' }).fenceLines[0], /unobserved: a range of today's fence could not be read: git merge-base \(exit 128\)$/);
  // A push that also deletes a branch: the live list leaves the deletion out, and the shadow's own list says it.
  const deletes = run({ ...scene, fence: 'shadow', env: { ...scene.env, GATE_FENCE_REFS: `${scene.env.GATE_FENCE_REFS}\nrefs/heads/old ${'0'.repeat(40)} ${base}\n` } });
  assert.doesNotMatch(deletes.output, /proposed admit/);
  assert.equal(deletes.reused, result.reused);
  // Under crossing code a signed build note binds its row where the roster reads its signer as the row's device.
  const device = 'did:key:z6MkSibling';
  const crossing = { ...scene.env, ...handed(cid, { substrate: ['elohim/eprfs/eprfs-peer/src/lib.rs'] }) };
  const signedBy = signerRead => run({ ...scene, fence: 'shadow', changed: ['elohim/eprfs/eprfs-peer/src/lib.rs'], env: crossing,
    siblings: [{ success: true, device, signedBuild: {
      note: 'bafyreinote', signer: `ed01${'cd'.repeat(32)}`, signerBinding: 'self-named', signerRead, builtAt: 'x', durationMs: 1,
    } }] });
  const noted = signedBy({ answer: 'one-device', device, rowCid: 'bafyreirow' });
  assert.match(noted.fenceLines[0], /proposed admit \(signed row over substrate: elohim\/eprfs\/eprfs-peer\/src\/lib\.rs\)$/);
  assert.match(noted.fenceRows[0].step, /^fixture:fence-scope:proposed-admit:.*;note=bafyreinote$/);
  // A signer the roster binds to no device, or to another one, supplies nothing. Reuse never moves.
  for (const read of [{ answer: 'unbound-signer' }, { answer: 'one-device', device: 'did:key:z6MkOther', rowCid: 'bafyreirow' }]) {
    const other = signedBy(read);
    assert.doesNotMatch(other.fenceRows[0].step, /note=/);
    assert.match(other.fenceLines[0], /would refuse: substrate, legacy row/);
    assert.equal(other.reused, noted.reused);
  }
  // A gate program whose object the key could not name is not bound by that key.
  const lint = 'genesis/orchestrator/cargo-lint.mjs';
  const programs = unnamed => run({ ...scene, fence: 'shadow', changed: [lint], unnamed }).fenceLines[0];
  assert.match(programs(null), /proposed admit \(K: genesis\/orchestrator\/cargo-lint\.mjs\)$/);
  assert.match(programs(lint), /would refuse: /);
  // A replace ref in this checkout: the live fence's own question, asked by the shadow too.
  const replaced = run({ ...scene, fence: 'shadow', replaced: true });
  assert.match(replaced.fenceLines[0], /would refuse: this checkout replaces or grafts commits$/);
  // An interrupted Task has no verdict: the reading is kept, and nothing is compared with it.
  const ark = resolve(root, 'ark');
  writeFileSync(ark, '', { mode: 0o755 });
  for (const [unanswered, row, line] of [[true, ['skipped', 'none'], 'unpaid'], [false, ['ran', 'green'], 'match']]) {
    const task = run({ ...scene, fence: 'shadow', unanswered, env: { ...scene.env, GATE_TASK: 'on', GATE_SOURCE_VIEW: 'off', ARK_BIN: ark } });
    assert.equal(task.gateRuns, 0, 'it ran as a Task');
    assert.deepEqual(task.fenceRows.map(({ outcome, status }) => [outcome, status]), [row]);
    assert.match(task.output, new RegExp(`fence comparison: ${line}\\n`));
  }
  // The selector is asked inside the shadow alone here, and it has no oracle: nothing is printed for it.
  const said = [], stderr = process.stderr.write;
  process.stderr.write = text => said.push(String(text)) > 0;
  let lost;
  try { lost = run({ ...scene, fence: 'shadow', selected: 'docs/readme.md\n' }); } finally { process.stderr.write = stderr; }
  assert.match(lost.fenceLines[0], /would refuse: ordinary reuse checks failed$/);
  assert.ok(lost.calls.some(({ args }) => args[1] === 'affected'), 'the oracle was asked');
  assert.deepEqual(said.filter(text => text.includes('[gate]')), []);
  // A names-only list that disagrees with the range the rule read is not what the selector is shown.
  assert.match(run({ ...scene, fence: 'shadow', selected: '\n' }).fenceLines[0], /would refuse: ordinary reuse checks failed$/);
  // The same no about this workspace's own older green: the shadow does not go on to the sibling at this commit.
  const own = run({ ...scene, fence: 'shadow', local: [{ success: true, commit: base }],
    selected: args => (args.includes(base) ? 'docs/readme.md\n' : '') });
  assert.ok(own.calls.some(({ args }) => args[1] === '--name-only' && args.includes(base)), 'the own green was asked about');
  assert.match(own.fenceLines[0], /would refuse: ordinary reuse checks failed$/);
  assert.equal(own.reused, false);
  // A usable own green stands in live. The reading is about the sibling's row, so that green neither refuses nor
  // vouches for it: the row passes on its own checks, and each real refusal of it still refuses.
  const beside = (local, siblings = [{ success: true }]) => run({ ...scene, fence: 'shadow', local: [{ success: true }, ...local], siblings });
  const usable = beside([]);
  assert.equal(usable.reused, true, 'the own green stood in');
  assert.match(usable.fenceLines[0], /proposed admit \(K: genesis\/orchestrator\/suite-reads\.json\)$/);
  assert.match(usable.output, /fence comparison: unpaid\n/);
  assert.match(beside([{ success: true, commit: base, builtAt: '2026-11-24T00:00:00Z' }]).fenceLines[0], /proposed admit/);
  for (const [name, read, why] of [
    ['a local red', beside([{ success: false, builtAt: '2026-11-24T00:00:00Z' }]), /would refuse: ordinary reuse checks failed$/],
    ['the selector on the row\'s own commit', beside([], [{ success: true, commit: base }]), /would refuse: ordinary reuse checks failed$/],
  ]) {
    assert.equal(read.reused, true, name);
    assert.match(read.fenceLines[0], why, name);
  }
  assert.match(beside([], [{ success: true }, { success: false }]).fenceLines[0], /would refuse: no uncontested sibling green$/);
  // An older red that only the read just before the reuse found leaves the own green standing, and refuses here.
  const arrived = run({ ...scene, fence: 'shadow', local: [{ success: true }], arriving: [{ success: false, builtAt: '2026-11-24T00:00:00Z' }] });
  assert.equal(arrived.reused, true, 'live reads only a newer red there');
  assert.match(arrived.fenceLines[0], /would refuse: ordinary reuse checks failed$/);
  // Live runs the gate when it accepts the own green and then refuses it, whatever a sibling holds. So does the reading.
  const late = run({ ...scene, fence: 'shadow', local: [{ success: true, outputCid: [] }] });
  assert.deepEqual([late.reused, late.gateRuns], [false, 1]);
  assert.match(late.fenceLines[0], /would refuse: ordinary reuse checks failed$/);
  // A typed row this reader holds is absent for the reading, as it is for live reuse.
  const held = { success: true, derivationRefused: 'held: note epoch 4' };
  assert.match(run({ ...scene, fence: 'shadow', siblings: [held, { success: true }] }).fenceLines[0], /proposed admit/);
  const refused = { success: true, derivationRefused: 'signature-invalid' };
  for (const siblings of [[held], [held, refused], [refused, { success: true }]]) {
    assert.match(run({ ...scene, fence: 'shadow', siblings }).fenceLines[0], /would refuse: no uncontested sibling green$/);
  }
  // The live fence is today's: it refuses this push whatever the shadow proposes.
  assert.equal(result.reused, false);
  assert.match(result.output, /governance-class change: genesis\/orchestrator\/suite-reads\.json/);
  const fields = String(result.fenceRows[0].step).split(':').at(-1);
  assert.equal(fields, `step=per-gate;T=${base};b=${base};c=${current};mint=${current};reader=bfixture;source=${base};native=judge-unchanged`);
  // A push with no governance path asks nothing of the rule; a cut reading is recorded as unobserved.
  const plain = run({ ...scene, fence: 'shadow', changed: ['docs/readme.md'] });
  assert.deepEqual(plain.fenceLines, []);
  assert.match(plain.fenceRows[0].step, /^fixture:fence-scope:not-applicable:none:step=trigger;/);
  // A sibling read that failed is no knowledge that there is no sibling: the ledger says so, the terminal does not.
  const unread = run({ ...scene, fence: 'shadow', siblings: null });
  assert.deepEqual(unread.fenceLines, []);
  assert.match(unread.fenceRows[0].step, /^fixture:fence-scope:unobserved:none:.*;why=sibling%20read%20\(not%20an%20array\)$/);
  assert.deepEqual(run({ ...scene, fence: 'shadow', siblings: [] }).fenceRows, []);
  resetFenceScopeCache();
  const cut = run({ ...scene, fence: 'shadow', env: { ...scene.env, GATE_FENCE_SCOPE_BUDGET_MS: '1000' } });
  assert.match(cut.fenceLines[0], /unobserved: budget/);
  assert.match(cut.fenceRows[0].step, /^fixture:fence-scope:unobserved:none:step=unobserved;/);
  assert.equal(cut.reused, result.reused);
});

test('live reuse is the same with the native answer present, absent, told absent and broken', t => {
  const suite = 'genesis/orchestrator/suite-reads.json';
  const inventory = () => ({ paths: [], programs: { paths: [], digest: 'same', lookupInventory: true, unresolved: [], unavailable: false },
    bootstrap: { paths: [], digest: 'certified', unresolved: [], unavailable: false } });
  // What the gate did: its lines, what it ran, and everything it recorded but the shadow's own row.
  const live = result => JSON.stringify([result.status, result.reused, result.gateRuns, result.evidenceArgs, result.cycleArgs, result.gateSeconds,
    result.output.split('\n').filter(line => !/ fence-scope \(shadow\)| fence comparison:/.test(line)),
    result.rows.filter(row => !row.step.includes(':fence-scope:')).map(({ at: _at, started_at: _from, ended_at: _to, ...row }) => row)]);
  for (const [changed, reused, success] of [[suite, false, true], ['docs/readme.md', true, true], [suite, false, false]]) {
    const { run, root, current, base, handed } = gradeFixture(t);
    mkdirSync(resolve(root, 'bfixture'));
    const reader = resolve(root, 'bfixture/epr');
    writeFileSync(resolve(root, 'current.json'), JSON.stringify({ cid: 'bfixture' }));
    writeFileSync(reader, '', { mode: 0o755 });
    writeFileSync(resolve(root, 'bfixture/record.json'), JSON.stringify({ cid: 'bfixture', tool: 'epr', sourceCommit: base, treeClean: true }));
    const scene = env => ({ grade: 'off', evidence: 'reuse', siblings: [{ success }], changed: [changed], fenceInventoryAt: inventory,
      env: { EPR_STORE: root, EPR_BIN: reader, GATE_PUSH_REFS: `refs/heads/dev ${current} ${base}`, GATE_FENCE_REFS: `refs/heads/dev ${current} ${base}`, ...env } });
    const off = run({ ...scene({}), fence: 'off' });
    assert.equal(off.reused, reused, `${changed} ${success}: ${off.output}`);
    for (const [name, env, answer] of [
      ['present', handed('bfixture'), 'proposed-admit'],
      ['absent', {}, 'unobserved'],
      ['told absent', handed('bfixture', {}, { answer: undefined, why: 'the device\'s epr has no `flow gate-fence`' }), 'unobserved'],
      ['broken', { ...handed('bfixture'), GATE_FENCE_ANSWER_SHA256: '0'.repeat(64) }, 'unobserved'],
      ['about another commit', handed('bfixture', { candidate: base }), 'unobserved'],
      ['the whole push', handed('bfixture', { answer: 'whole-push', step: 'checkout', why: 'x', checkout: ['x'] }), 'would-refuse'],
    ]) {
      const shadow = run({ ...scene(env), fence: 'shadow' });
      assert.equal(live(shadow), live(off), `${name}: ${changed}`);
      if (success && changed === suite) assert.match(shadow.fenceRows[0].step, new RegExp(`:fence-scope:${answer}:`), name);
      if (name === 'told absent') assert.deepEqual(shadow.fenceLines, [], 'the hook has said it once');
    }
  }
});

test('a fence shadow leaves the recorded grade as it is without it, and does not read an inventory twice', t => {
  const name = 'eprfs-live-corpus';
  const { run, root, current, base, handed } = gradeFixture(t, { name });
  const driver = 'corpus driver\n';
  writeFileSync(resolve(root, 'genesis/orchestrator/gate-eprfs-live-corpus.sh'), driver);
  mkdirSync(resolve(root, 'bfixture'));
  const reader = resolve(root, 'bfixture/epr');
  writeFileSync(resolve(root, 'current.json'), JSON.stringify({ cid: 'bfixture' }));
  writeFileSync(reader, '', { mode: 0o755 });
  writeFileSync(resolve(root, 'bfixture/record.json'), JSON.stringify({ cid: 'bfixture', tool: 'epr', sourceCommit: base, treeClean: true }));
  const signed = key => ({ success: true, derivation: {
    basis: 'computed', deterministic: true, inputForm: 'projected', signerBinding: 'device-key', signer: `ed01${'cd'.repeat(32)}`, corpusVerified: 1,
    result: { v: 1, verdict: 'pass', full: true, bytes: 'key', commit: current, project: name, closure: key,
      driver: createHash('sha256').update(driver).digest('hex') },
  } });
  let inventories = 0;
  let reached = [];
  const scene = {
    evidence: 'reuse', siblings: [{ success: true }, signed], changed: ['genesis/orchestrator/suite-reads.json', 'docs/readme.md'],
    env: { EPR_STORE: root, EPR_BIN: reader, GATE_PUSH_REFS: `refs/heads/dev ${current} ${base}`, GATE_FENCE_REFS: `refs/heads/dev ${current} ${base}`, ...handed('bfixture') },
    fenceInventoryAt: () => {
      inventories += 1;
      return { paths: reached, programs: { paths: [], digest: 'same', lookupInventory: true, unresolved: [], unavailable: false },
        bootstrap: { paths: [], digest: 'certified', unresolved: [], unavailable: false } };
    },
  };
  const grade = result => result.rows.map(row => String(row.step)).filter(step => step.startsWith(`${name}:grade:`));
  const without = run({ ...scene, fence: 'off' });
  const beside = run({ ...scene, fence: 'shadow' });
  assert.equal(grade(without).length, 1);
  assert.deepEqual(grade(beside), grade(without));
  assert.match(beside.fenceLines[0], /proposed admit/, 'the shadow went on to bind the signed row');
  // Today's per-gate check answers from the inventories the rule found complete, one per commit.
  assert.equal(inventories, 2);
  reached = ['docs/readme.md'];
  assert.match(run({ ...scene, fence: 'shadow' }).fenceLines[0], /would refuse: gate recipe program changed: docs\/readme\.md$/);
});

test('a fence shadow prepares no Task for a typed row, and says it did not observe the binding', t => {
  const { run, root, current, base, handed } = gradeFixture(t);
  mkdirSync(resolve(root, 'bfixture'));
  const reader = resolve(root, 'bfixture/epr'), ark = resolve(root, 'ark');
  writeFileSync(resolve(root, 'current.json'), JSON.stringify({ cid: 'bfixture' }));
  writeFileSync(reader, '', { mode: 0o755 });
  writeFileSync(ark, '', { mode: 0o755 });
  writeFileSync(resolve(root, 'bfixture/record.json'), JSON.stringify({ cid: 'bfixture', tool: 'epr', sourceCommit: base, treeClean: true }));
  const tasks = resolve(root, 'genesis/local-dev/ark/tasks');
  const old = Array.from({ length: 20 }, (_, i) => `20260101T0000${String(i).padStart(2, '0')}000Z-fixture-1`);
  for (const name of old) mkdirSync(resolve(tasks, name), { recursive: true });
  const typed = { success: true, derivation: { basis: 'computed', deterministic: true, signerBinding: 'device-key', method: 'm', input: 'i' } };
  const scene = {
    evidence: 'reuse', local: [{ success: true }], siblings: [typed], changed: ['genesis/orchestrator/suite-reads.json'],
    env: { EPR_STORE: root, EPR_BIN: reader, ARK_BIN: ark, GATE_TASK: 'on', GATE_SOURCE_VIEW: 'on', GATE_PUSH_REFS: `refs/heads/dev ${current} ${base}`, GATE_FENCE_REFS: `refs/heads/dev ${current} ${base}`, ...handed('bfixture') },
    fenceInventoryAt: () => ({ paths: [], programs: { paths: [], digest: 'same', lookupInventory: true, unresolved: [], unavailable: false },
      bootstrap: { paths: [], digest: 'certified', unresolved: [], unavailable: false } }),
  };
  const beside = run({ ...scene, fence: 'shadow' });
  assert.equal(beside.reused, true, 'the own green stood in, so no Task was prepared for the gate itself');
  assert.match(beside.fenceLines[0], /unobserved: error \(typed row: its native Task was not prepared for a reading\)/);
  assert.deepEqual(readdirSync(tasks).sort(), old);
  assert.ok(!beside.calls.some(({ command }) => command === ark), 'ark was not started');
});

test('a fence shadow adds nothing to an enclosing runner\'s record of device-reader reads', t => {
  const { run, root, current, base, handed } = gradeFixture(t);
  mkdirSync(resolve(root, 'bfixture'));
  const reader = resolve(root, 'bfixture/epr'), reads = resolve(root, 'reads.jsonl');
  writeFileSync(resolve(root, 'current.json'), JSON.stringify({ cid: 'bfixture' }));
  writeFileSync(reader, '', { mode: 0o755 });
  writeFileSync(resolve(root, 'bfixture/record.json'), JSON.stringify({ cid: 'bfixture', tool: 'epr', sourceCommit: base, treeClean: true }));
  const recorded = fence => {
    writeFileSync(reads, '');
    const result = run({ evidence: 'reuse', siblings: [{ success: true }], changed: ['genesis/orchestrator/suite-reads.json'], fence,
      env: { EPR_STORE: root, EPR_BIN: reader, GATE_DEVICE_EPR_READS: reads, GATE_PUSH_REFS: `refs/heads/dev ${current} ${base}`, GATE_FENCE_REFS: `refs/heads/dev ${current} ${base}`, ...handed('bfixture') },
      fenceInventoryAt: (_root, _id, _recipe, options) => {
        assert.ok(!('GATE_DEVICE_EPR_READS' in options.env) && options.inventorySpawn === options.spawn);
        return { programs: { paths: [], digest: 'same', lookupInventory: true, unresolved: [], unavailable: false },
          bootstrap: { paths: [], digest: 'certified', unresolved: [], unavailable: false } };
      } });
    return { result, text: readFileSync(reads, 'utf8') };
  };
  const off = recorded('off'), beside = recorded('shadow');
  assert.match(beside.result.fenceLines[0], /proposed admit/, 'the shadow found its installed reader');
  assert.ok(off.text, 'the live decision does read it, and records that');
  assert.equal(beside.text, off.text);
});

test('what a fence shadow reads, cuts or spends is not there for the live reads after it', t => {
  const { run, root, current, base, handed } = gradeFixture(t);
  const cid = 'bfixture';
  mkdirSync(resolve(root, cid));
  const reader = resolve(root, cid, 'epr');
  writeFileSync(resolve(root, 'current.json'), JSON.stringify({ cid }));
  writeFileSync(reader, '', { mode: 0o755 });
  writeFileSync(resolve(root, cid, 'record.json'), JSON.stringify({ cid, tool: 'epr', sourceCommit: base, treeClean: true }));
  const just = version => (_bin, args) => (args[0] === '--version'
    ? (version ? { status: 0, stdout: version } : { status: null, error: { code: 'EBUDGET' } })
    : { status: 0, stdout: '{"recipes":{"gate":{"body":[],"dependencies":[]}}}' });
  const closure = (text, version) => recipeClosureFromText(text, 'gate', { env: {}, justBin: '/fixture/just', run: just(version) });
  for (const fails of [false, true]) {
    clearRecipeKeyCache();
    resetRecipeSelectBudget();
    let inside = 0;
    const result = run({
      grade: 'off', evidence: 'reuse', siblings: [{ success: true }], changed: ['genesis/orchestrator/suite-reads.json'], fence: 'shadow',
      env: { EPR_STORE: root, EPR_BIN: reader, GATE_PUSH_REFS: `refs/heads/dev ${current} ${base}`, GATE_FENCE_REFS: `refs/heads/dev ${current} ${base}`, ...handed('bfixture') },
      fenceInventoryAt: () => {
        inside += 1;
        assert.equal(closure('gate:\n', 'just shadow').justVersion, 'just shadow');
        closure('gate:\n\n', null);
        resetRecipeSelectBudget({ totalMs: 0 });
        recipeSelectSpawn(() => ({ status: 0 }))('git', []);
        assert.equal(recipeSelectBudgetExhausted(), true);
        if (fails) throw new Error('the shadow failed');
        return { programs: { paths: [], digest: 'same', lookupInventory: true, unresolved: [], unavailable: false },
          bootstrap: { paths: [], digest: 'certified', unresolved: [], unavailable: false } };
      },
    });
    assert.ok(inside > 0);
    assert.match(result.fenceLines[0], fails ? /unobserved: error \(the shadow failed\)/ : /proposed admit/);
    assert.equal(closure('gate:\n', 'just live').justVersion, 'just live');
    assert.equal(closure('gate:\n\n', 'just live').justVersion, 'just live');
    assert.equal(recipeSelectBudgetExhausted(), false);
  }
  clearRecipeKeyCache();
  resetRecipeSelectBudget();
});

test('a green on other bytes than the key names is no match, and a red is said all the same', t => {
  const scenes = name => {
    const { run, root, current, base, handed } = gradeFixture(t, name === 'orchestrator' ? { name, suite: '{"groups":[]}' } : { name });
    mkdirSync(resolve(root, 'bfixture'));
    const reader = resolve(root, 'bfixture/epr');
    writeFileSync(resolve(root, 'current.json'), JSON.stringify({ cid: 'bfixture' }));
    writeFileSync(reader, '', { mode: 0o755 });
    writeFileSync(resolve(root, 'bfixture/record.json'), JSON.stringify({ cid: 'bfixture', tool: 'epr', sourceCommit: base, treeClean: true }));
    const refs = `refs/heads/dev ${current} ${base}`;
    return more => {
      const result = run({ grade: 'off', evidence: 'reuse', fence: 'shadow', siblings: [{ success: true }], changed: ['genesis/orchestrator/suite-reads.json'],
        env: { EPR_STORE: root, EPR_BIN: reader, GATE_PUSH_REFS: refs, GATE_FENCE_REFS: refs, ...handed('bfixture') },
        fenceInventoryAt: () => ({ programs: { paths: [], digest: 'same', lookupInventory: true, unresolved: [], unavailable: false },
          bootstrap: { paths: [], digest: 'certified', unresolved: [], unavailable: false } }), ...more });
      const [row] = result.rows.filter(({ step }) => step.startsWith(`${name}:fence-scope:proposed-admit:`));
      assert.ok(row, result.output);
      return [result.status, row.outcome, row.status, /fence comparison: (\w+)/.exec(result.output)[1]];
    };
  };
  const plain = scenes('fixture');
  const edited = { status: ' M fixture/test.rs\n' };
  assert.deepEqual(plain({}), [0, 'ran', 'green', 'match']);
  assert.deepEqual(plain({ afterRun: edited }), [0, 'skipped', 'none', 'unpaid']);
  assert.deepEqual(plain({ afterRun: { head: 'c'.repeat(40) } }), [0, 'skipped', 'none', 'unpaid']);
  assert.deepEqual(plain({ afterRun: edited, gateExit: 1 }), [1, 'ran', 'red', 'different']);
  // A suite says itself which bytes it tested. An edit that is taken back is seen by nothing else.
  const suite = scenes('orchestrator');
  const reports = bytes => ({ onSpawn: (command, _args, { env }) => {
    if (command !== 'bash') return;
    const [commit, inventory, packages, node] = env.GATE_SUITE_EXPECT.split(':');
    writeFileSync(resolve(env.GATE_SUITE_RESULT, 'result.json'), JSON.stringify({ verdict: 'pass', full: true, bytes, commit, inventory, packages, node }));
  } });
  assert.deepEqual(suite(reports('key')), [0, 'ran', 'green', 'match']);
  assert.deepEqual(suite(reports('other')), [0, 'skipped', 'none', 'unpaid']);
});

test('a fence reading already made is recorded when the gate ends with no verdict, and a lost append is said', t => {
  const { run, root } = gradeFixture(t);
  const scene = { grade: 'off', evidence: 'reuse', fence: 'shadow', siblings: [{ success: true }], changed: ['genesis/orchestrator/gate-future-reader.mjs'] };
  const live = openRun({ root, sha: 'a'.repeat(40), target: 'just gate', session: 'test' });
  const stopped = run({ ...scene, env: { GATE_LIVE_RUN: live.path }, stopped: { by: 'a session', signal: 'SIGTERM' } });
  assert.equal(stopped.status, GATE_STOPPED_EXIT);
  assert.deepEqual(stopped.rows.map(row => [row.step.split(':')[1], row.outcome, row.status]), [['fence-scope', 'skipped', 'none']],
    'the one row is the shadow\'s; the gate itself records none');
  const blocked = run({ ...scene, gateExit: GATE_SLOT_BUSY_EXIT });
  assert.equal(blocked.status, GATE_SLOT_BUSY_EXIT);
  assert.deepEqual(blocked.fenceRows.map(row => [row.outcome, row.status]), [['skipped', 'none']]);
  assert.deepEqual(run({ ...scene, fence: 'off', gateExit: GATE_SLOT_BUSY_EXIT }).fenceRows, []);

  // The hook's scratch file cannot be appended to: one line for the lost reading, and the same verdict.
  const lost = run({ ...scene, env: { GATE_READING_ROWS: root } });
  assert.equal(lost.output.split('\n').filter(line => /fence-scope \(shadow\): reading not recorded \(EISDIR/.test(line)).length, 1);
  assert.equal(lost.status, 0);
  const rows = resolve(root, 'rows.jsonl');
  const kept = run({ ...scene, env: { GATE_READING_ROWS: rows } });
  assert.doesNotMatch(kept.output, /reading not recorded/);
  assert.equal(readFileSync(rows, 'utf8').split('\n').filter(line => line.includes(':fence-scope:')).length, 1);
});

test('the longest fence row a push can make stays under the native row limit, whole', t => {
  const { run, root, base, handed } = gradeFixture(t);
  mkdirSync(resolve(root, 'bfixture'));
  writeFileSync(resolve(root, 'current.json'), JSON.stringify({ cid: 'bfixture' }));
  writeFileSync(resolve(root, 'bfixture/epr'), '', { mode: 0o755 });
  writeFileSync(resolve(root, 'bfixture/record.json'), JSON.stringify({ cid: 'bfixture', tool: 'epr', sourceCommit: base, treeClean: true }));
  // A shared-judge push names every path that hit, and each is percent-encoded.
  const changed = Array.from({ length: 200 }, (_, i) => `genesis/orchestrator/${'\u00e9'.repeat(300)}${i}.mjs`);
  const { fenceRows, fenceLines } = run({ grade: 'off', evidence: 'reuse', fence: 'shadow', siblings: [{ success: true }], changed,
    env: { EPR_STORE: root, EPR_BIN: resolve(root, 'bfixture/epr'), GATE_PUSH_REFS: `refs/heads/dev ${'a'.repeat(40)} ${'b'.repeat(40)}`, GATE_FENCE_REFS: `refs/heads/dev ${'a'.repeat(40)} ${'b'.repeat(40)}`,
      ...handed('bfixture', { answer: 'whole-push', step: 'shared-judge', why: `shared judge ${changed[0]}`, judge: changed }) } });
  assert.match(fenceLines[0], /would refuse: shared judge/);
  assert.equal(fenceRows.length, 1);
  assert.ok(Buffer.byteLength(JSON.stringify(fenceRows[0])) <= FENCE_ROW_BYTES);
  assert.match(fenceRows[0].step, /,\+1\d\d:step=native-shared-judge;T=b{40};/);
});

test('the tree view\'s inventory is read with the watched process a reading hands over', t => {
  const dir = 'genesis/orchestrator', file = `${dir}/justfile`;
  // The files on disk, committed to a fixture: HEAD may hold other ones before a commit.
  const files = [file, `${dir}/suite-run.mjs`, `${dir}/suite-reads.json`, `${dir}/build-manifest.json`, `${dir}/Jenkinsfile`, 'pnpm-lock.yaml',
    '.claude/scripts/_lib/__tests__/ci_harvest_attest_test.py', ...['lint', 'harvest', 'berth'].flatMap(side => [...pythonMatcher(side).files])];
  const { repo, base } = fixtureRepo(t, BASE, { extra: { '.gitignore': '', ...Object.fromEntries(files.map(path => [path, readFileSync(resolve(ROOT, path), 'utf8')])) } });
  // The installed packages are this checkout's, so only its Git questions are answered from the fixture.
  const inFixture = (command, args, options) => spawnSync(command, args, { ...options, ...(command === 'git' && options.cwd === ROOT ? { cwd: repo } : {}) });
  const seen = [];
  const inventory = recipeProgramInventoryAt(ROOT, base, 'gate-tree', { file, env: { PATH: process.env.PATH, HOME: process.env.HOME }, run: inFixture,
    inventorySpawn: (command, args) => { seen.push([command, args[0], args.includes(base)]); return { status: 1, stdout: '', stderr: 'cut by the reading' }; } });
  assert.deepEqual(seen, [['git', 'ls-tree', true]], inventory.unresolved.find(why => why.startsWith('tree suite: ')) ?? inventory.unresolved[0]);
  assert.ok(inventory.unresolved.some(why => why.startsWith('tree suite: ')), 'a cut there leaves the coverage incomplete');
  assert.equal(inventory.digest, null);
});

// The separation, on the inventory of this repository's own commit and its real declaration.
test('every path the real inventory certifies is the shared judge, crossing code or one gate\'s machinery', t => {
  const env = { ...process.env, GIT_NO_REPLACE_OBJECTS: '1', GIT_GRAFT_FILE: '/dev/null' };
  const id = spawnSync('git', ['rev-parse', 'HEAD'], { cwd: ROOT, encoding: 'utf8', env }).stdout.trim();
  const table = parseFenceScopeTable(readFileSync(resolve(ROOT, FENCE_SCOPE_TABLE), 'utf8'));
  const destination = { table, imports: new Set(), certified: certifiedPaths(readFileSync(resolve(ROOT, BOOTSTRAP_DECLARATION), 'utf8')) };
  const registry = loadGateRegistry(ROOT);
  const read = name => {
    const project = registry.get(name);
    return gateMachineryInventoryAt(ROOT, id, project.run.recipe, { project, env: { PATH: process.env.PATH, HOME: process.env.HOME },
      file: project.run.kind === 'just' ? `${project.dir}/justfile` : 'justfile' });
  };
  const gates = new Map(['doorway', 'elohim-storage', 'eprfs', 'eprfs-live-corpus', 'memory-ceremony', 'steward-node',
    'rust-style-checker', 'orchestrator', 'orchestrator-tree', 'hc-dbtool'].map(name => [name, read(name)]));
  const pins = new Set(gates.get('doorway').bootstrap.inputs.filter(([, mode]) => mode === '160000').map(([path]) => path));
  const certified = new Set([...gates.values()].flatMap(item => item.bootstrap.paths));
  const run = new Map([...gates].flatMap(([name, item]) => item.programs.paths.map(path => [path, name])));
  const counts = {};
  for (const path of certified) {
    // The mode rule: a module pin is DEC whatever its name.
    const cls = pins.has(path) ? 'DEC' : fenceClass(path, destination);
    assert.ok(['DEC', 'SUB', 'GATE'].includes(cls), `${path} left every class`);
    if (cls === 'GATE') assert.ok(run.has(path), `${path} is called per-gate and no gate runs it`);
    counts[cls] = (counts[cls] || 0) + 1;
  }
  assert.ok(certified.size > 300 && counts.DEC > counts.SUB && counts.SUB > 30 && counts.GATE > 30);
  t.diagnostic(`certified ${certified.size}: ${JSON.stringify(counts)}`);

  // Carry's joined inventory still names every certified file for every gate; the recipe half does not.
  const doorway = gates.get('doorway');
  for (const path of ['genesis/orchestrator/suite-reads.json', 'genesis/orchestrator/gate-eprfs.sh', 'genesis/orchestrator/gate-evidence.mjs']) {
    assert.ok(doorway.paths.includes(path) && !doorway.programs.paths.includes(path), path);
  }
  assert.ok(doorway.programs.paths.includes('genesis/orchestrator/gate-doorway.sh'));

  // The rule over those real inventories: ruling 2 can admit, and a gate's own script still refuses.
  // Before a commit, HEAD's declaration and hashed programs are not the ones on disk. That is the one
  // cause set aside here; any other open lookup leaves the coverage incomplete and refuses.
  const left = list => list
    .filter(why => !/^(?:committed bootstrap (?:declaration|reader) differs from the trusted |unaudited bootstrap program: )/.test(why));
  const open = left(doorway.bootstrap.unresolved);
  const settled = { ...doorway, unresolved: left(doorway.unresolved), bootstrap: { ...doorway.bootstrap, unresolved: open, digest: doorway.bootstrap.digest ?? (open.length ? null : 'uncommitted') } };
  const head = 'a'.repeat(40), tip = 'b'.repeat(40), inputs = { dir: 'doorway', recipePath: 'justfile', reads: { scope: 'paths', oids: [] } };
  const reading = (path, recipe = '_gate-doorway') => {
    resetFenceScopeCache();
    return pushFenceReading({ root: ROOT, env: { GATE_FENCE_REFS: `refs/heads/dev ${head} ${tip}` }, head, project: 'doorway', key: 'k',
      inputs, recipe, candidates: [{ source: 'sibling', project: 'doorway', closure: 'k', success: true, commit: head }],
      reader: { cid: 'r', commit: tip }, inventory: () => settled, ordinary: () => ({ changed: false }), eligible: () => true,
      ranges: () => ({ ranges: [{ base: tip, head }] }),
      admit: () => ({ admit: true }), binding: () => false, held: () => false, rewritten: () => false, versionLost: () => false,
      native: () => ({ answer: { answer: 'judge-unchanged', base: tip, substrate: [] } }),
      spawn: (_command, args) => ({ status: 0, stdout: args[0] === 'ls-tree' ? '' : args[0] === 'diff' ? `:100644 100644 ${head} ${tip} M\0${path}\0`
        : args[0] === 'show' ? readFileSync(resolve(ROOT, args[1].slice(args[1].indexOf(':') + 1)), 'utf8')
          : args[0] === 'cat-file' ? `${head} commit 1\n` : tip }) });
  };
  assert.equal(reading('genesis/orchestrator/suite-reads.json').answer, 'proposed-admit');
  assert.equal(reading('genesis/orchestrator/gate-eprfs.sh').answer, 'proposed-admit');
  assert.equal(reading('genesis/orchestrator/gate-doorway.sh', null).reason, 'machinery outside the key genesis/orchestrator/gate-doorway.sh');
  assert.equal(reading('genesis/orchestrator/gate-evidence.mjs').reason, 'native and script readings disagree: genesis/orchestrator/gate-evidence.mjs');
  assert.equal(reading('elohim/ark/cli/src/main.rs').step, 'shared-judge');
  assert.equal(keyedPath('genesis/orchestrator/gate-doorway.sh', inputs, '_gate-doorway'), true);
});

test('grade shadow: on, off, failing and over budget keep the same decision, evidence arguments, cycle arguments, exit and recorded seconds', t => {
  const { run } = gradeFixture(t);
  const same = (on, off, what) => {
    assert.equal(on.status, off.status, `${what}: exit status`);
    assert.equal(on.gateRuns, off.gateRuns, `${what}: whether the recipe ran`);
    assert.deepEqual(on.evidenceArgs, off.evidenceArgs, `${what}: evidence arguments, the recorded duration included`);
    assert.deepEqual(on.cycleArgs, off.cycleArgs, `${what}: cycle arguments`);
    assert.equal(on.gateSeconds, off.gateSeconds, `${what}: the gate's recorded seconds`);
    assert.deepEqual(on.rows.filter(row => !String(row.step).startsWith('fixture:grade:')).map(row => ({ ...row, at: null, started_at: null, ended_at: null })),
      off.rows.map(row => ({ ...row, at: null, started_at: null, ended_at: null })), `${what}: every other reading row`);
  };

  // A gate that runs (no reuse asked), green and red.
  for (const gateExit of [0, 1]) {
    const scene = { gateExit, siblings: [{ success: true }], ci: { success: true, inputsHash: 't'.repeat(40) } };
    const off = run({ ...scene, grade: 'off' });
    const on = run(scene);
    same(on, off, `ran exit ${gateExit}`);
    assert.equal(on.status, gateExit);
    assert.equal(on.gateRuns, 1);
    assert.equal(on.gradeLines.length, 1);
    assert.match(on.gradeLines[0], new RegExp(`\\| today: ran ${gateExit === 0 ? 'green' : 'red'}$`));
    assert.equal(on.gradeRows.length, 1);
    assert.equal(off.gradeLines.length, 0);
    assert.equal(off.gradeRows.length, 0);
  }

  // A gate that is reused from this workspace's own green: the real reusable path.
  const reusable = { evidence: 'reuse', local: [{ success: true }] };
  const reusedOff = run({ ...reusable, grade: 'off' });
  const reusedOn = run(reusable);
  same(reusedOn, reusedOff, 'reused');
  assert.equal(reusedOff.gateRuns, 0, 'the fixture really is reused');
  assert.match(reusedOff.output, /fixture reused: green/);
  assert.match(reusedOn.gradeLines[0], /own: green; independent, signature-checked: 0 .*\| today: reuse own$/);
  assert.deepEqual(reusedOn.gradeRows.map(row => [row.outcome, row.status]), [['reused', 'green']]);

  // A sibling red refuses reuse today; the shadow shows it and changes nothing about that.
  const vetoed = { evidence: 'reuse', local: [{ success: true }], siblings: [{ success: false }] };
  const vetoedOff = run({ ...vetoed, grade: 'off' });
  const vetoedOn = run(vetoed);
  same(vetoedOn, vetoedOff, 'sibling red');
  assert.equal(vetoedOff.gateRuns, 1);
  assert.match(vetoedOn.gradeLines[0], /disagreements: sibling z6MkpZRhMw…0001 red/);

  // The shadow failing, and the shadow out of budget: one line, no row, nothing else moves.
  const off = run({ grade: 'off' });
  const failing = run({ flowLog: 'x', flowError: 'fixture flow log unreadable' });
  same(failing, off, 'shadow failing');
  assert.deepEqual(failing.gradeLines, ['[gate] fixture grade (shadow): dropped (fixture flow log unreadable)']);
  assert.equal(failing.gradeRows.length, 0);
  const starved = run({ budget: '0' });
  same(starved, off, 'shadow over budget');
  assert.equal(starved.gradeRows.length, 0);
});

test('grade shadow: knob off adds no read, spawn or write', t => {
  const { run } = gradeFixture(t);
  const scene = { siblings: [{ success: true }], ci: { success: true, inputsHash: 't'.repeat(40) }, flowLog: 'x' };
  const on = run(scene);
  assert.deepEqual(on.gradeSpawns, ['brit-build-ref signer', 'brit-build-ref get ci', 'brit-build-ref find', 'epr peer verdicts'],
    'with the knob on these are the subprocesses the shadow adds when no reuse was asked');
  assert.equal(on.logReads.length, 2, 'and it stats and reads the flow log once');
  const off = run({ ...scene, grade: 'off' });
  assert.deepEqual(off.gradeSpawns, []);
  assert.deepEqual(off.logReads, []);
  assert.equal(off.gradeLines.length, 0);
  assert.equal(off.gradeRows.length, 0);
  assert.equal(off.calls.length, on.calls.length - on.gradeSpawns.length - on.calls.filter(call =>
    call.command === 'git' && (call.args[0] === 'merge-base' || (call.args[0] === 'diff' && call.args.includes('-z')) || call.args.includes('--git-common-dir'))).length,
  'every call the knob adds is accounted for: off makes none of them');
  // With all four observational shadows off there is no budget object and no ledger I/O at all.
  let ledgerIo = 0;
  assert.equal(readShadowPushBudget({
    GATE_READ_SHADOW: 'off', GATE_GRADE: 'off', GATE_FENCE_SCOPE: 'off', GATE_JENKINS_SHADOW: 'off',
    GATE_READ_SHADOW_LEDGER: 'fixture',
  }, () => 0n, {
    readFile: () => { ledgerIo++; return ''; }, appendFile: () => { ledgerIo++; }, removeFile: () => { ledgerIo++; },
  }), null);
  assert.equal(ledgerIo, 0);
});

test('grade shadow: it reuses the sibling read the reuse decision made and adds no epr process there', t => {
  const { run } = gradeFixture(t);
  const scene = { evidence: 'reuse', local: [{ success: true }], siblings: [{ success: true }] };
  const off = run({ ...scene, grade: 'off' });
  const on = run(scene);
  assert.equal(off.eprPeerReads, 1, 'the reuse decision reads the sibling verdicts once');
  assert.equal(on.eprPeerReads, 1, 'the shadow adds no second flow-store reader');
  assert.match(on.gradeLines[0], /own: green; independent, signature-checked: 0 \(device-bound computed results only\); sibling claims, signature unchecked: 1 \(sibling z6MkpZRhMw…0001 green\)/);
  const reportOnly = run({ siblings: [{ success: true }] });
  assert.equal(reportOnly.eprPeerReads, 1, 'with no reuse asked the shadow makes the one bounded read itself');
});

test('grade shadow: the runner says own apart, siblings as unchecked claims, a carrier zero, and reads git modes', t => {
  const { run } = gradeFixture(t);
  const twice = run({ evidence: 'reuse', local: [{ success: true }, { success: true, builtAt: '2026-11-24T00:00:00Z' }],
    siblings: [{ success: true }, { success: true }], ci: { success: true, inputsHash: 't'.repeat(40), agentId: 'a'.repeat(64) } });
  assert.match(twice.gradeLines[0], /class a library crate; executions for this closure: own: green; independent, signature-checked: 0 \(device-bound computed results only\); sibling claims, signature unchecked: 1 \(sibling z6MkpZRhMw…0001 green\); carrier: jenkins green at this commit \(keyed on the commit tree, not this closure\)/);
  assert.match(twice.gradeLines[0], /disagreements: none; would suffice: unexamined: the crate's own key/);
  assert.doesNotMatch(twice.gradeLines[0], /would suffice: yes/);
  assert.equal(twice.gradeRows[0].step, 'fixture:grade:library-crate:n0c1:na');
  assert.equal(twice.gradeRows[0].parent, 'fixture');

  // A sibling claim alone, on a tooling change: never sufficient.
  const claimOnly = gradeFixture(t).run({ changed: ['genesis/a2o/scripts/look.ts'], siblings: [{ success: true }] });
  assert.match(claimOnly.gradeLines[0], /class test or tooling code; executions for this closure: own: none; .*sibling claims, signature unchecked: 1/);
  assert.match(claimOnly.gradeLines[0], /would suffice: no \(a sibling's claim is signature-unchecked and does not count/);
  assert.equal(claimOnly.gradeRows[0].step, 'fixture:grade:tooling:n0c1:no');

  const carrierOnly = run({ ci: { success: true, inputsHash: 't'.repeat(40) } });
  assert.match(carrierOnly.gradeLines[0], /own: none; .*sibling claims, signature unchecked: 0; carrier: jenkins green/);

  const elsewhere = run({ siblings: [{ success: true, closure: 'o'.repeat(64) }, { success: false, project: 'other' }] });
  assert.match(elsewhere.gradeLines[0], /sibling claims, signature unchecked: 0; carrier: none; not counted: a sibling verdict for another closure or project/);
  assert.match(elsewhere.gradeLines[0], /disagreements: none/);

  // The push range is read once per gated commit per process, so another change is another fixture.
  const undetermined = gradeFixture(t).run({ changed: ['app/elohim-app/src/main.ts'], siblings: [{ success: true }] });
  assert.match(undetermined.gradeLines[0], /class: undetermined \(no row places app\/elohim-app\/src\/main\.ts\); executions for this closure: own: none/);
  assert.doesNotMatch(undetermined.gradeLines[0], /would suffice/);
  assert.equal(undetermined.gradeRows[0].step, 'fixture:grade:undetermined:n0c1:na');

  // Modes come from git: a hook is governance, a gitlink is governance, a symlink named like a document is not placed.
  const hook = gradeFixture(t).run({ changed: ['.husky/pre-push.bash', 'genesis/orchestrator/run-local-gate.sh'], local: [{ success: true }] });
  assert.match(hook.gradeLines[0], /class a gate's own judge or recipe; .*would suffice: no \(governance row/);
  const gitlink = gradeFixture(t).run({ changed: ['notes.md'], modes: { 'notes.md': ['100644', '160000'] }, local: [{ success: true }] });
  assert.match(gitlink.gradeLines[0], /class a gate's own judge or recipe; /);
  const symlink = gradeFixture(t).run({ changed: ['notes.md'], modes: { 'notes.md': ['000000', '120000'] }, local: [{ success: true }] });
  assert.match(symlink.gradeLines[0], /class: undetermined \(notes\.md is a symlink, never classified by its name\)/);
  assert.doesNotMatch(symlink.gradeLines[0], /would suffice/);
  const plain = gradeFixture(t).run({ changed: ['notes.md'], local: [{ success: true }] });
  assert.match(plain.gradeLines[0], /class documentation only; .*would suffice: yes \(row: this device's own green for this key\)/);
});

test('grade shadow: over budget drops with one line, no row and no subprocess', t => {
  const { run } = gradeFixture(t);
  const starved = run({ budget: '0', siblings: [{ success: true }], ci: { success: true, inputsHash: 't'.repeat(40) }, flowLog: 'x' });
  assert.equal(starved.status, 0);
  assert.deepEqual(starved.gradeLines, ['[gate] fixture grade (shadow): skipped for budget (budget 0 ms exhausted in grade)']);
  assert.equal(starved.gradeRows.length, 0);
  assert.deepEqual(starved.gradeSpawns, []);
  assert.deepEqual(starved.logReads, []);
  const roomy = run({ budget: '5000', siblings: [{ success: true }] });
  assert.equal(roomy.gradeRows.length, 1, 'with budget the same scene yields its row');
  assert.doesNotMatch(roomy.output, /skipped for budget/);
});

test('read-narrow shadow: a gate that declares device-runtime whole prints one line after its record, and every decision is the off one', t => {
  const { run } = gradeFixture(t, { sources: ['fixture/**', 'elohim/eprfs/device-runtime/**'], cargo: { workspace: 'fixture' } });
  const lines = result => result.output.split('\n').filter(line => / read-narrow \(shadow\)/.test(line));
  const same = (on, off, scene) => {
    for (const field of ['status', 'gateRuns', 'reused', 'evidenceArgs', 'cycleArgs', 'evidenceSeconds', 'gateSeconds', 'gradeLines']) {
      assert.deepEqual(on[field], off[field], `${scene}: ${field}`);
    }
    const untimed = rows => rows.map(({ at: _at, started_at: _from, ended_at: _to, ...row }) => row);
    assert.deepEqual(untimed(on.rows), untimed(off.rows), `${scene}: readings`);
    assert.equal(on.output.replace(/^.* read-narrow \(shadow\).*\n/gm, ''), off.output, `${scene}: every other printed byte`);
  };
  run(); // The audited reads of a commit are memoised per process: fill them, so call lists compare.
  for (const [scene, options] of Object.entries({
    ran: {}, red: { gateExit: args => (String(args[0]).endsWith('rust-style.sh') ? 0 : 3) }, reused: { evidence: 'reuse', local: [{ success: true }] },
  })) {
    const off = run({ ...options, env: { GATE_READ_NARROW: 'off' } });
    assert.deepEqual(lines(off), [], scene);
    const on = run(options);
    same(on, off, scene);
    assert.equal(lines(on).length, 1, scene);
    // This fixture's Git holds no tree, so no read set can be narrowed: said, never guessed.
    assert.match(lines(on)[0], /^\[gate\] fixture read-narrow \(shadow\): no reading \(unavailable \(narrowed read: /, scene);
    const listed = calls => calls.map(({ command, args }) => [command, args.map(arg => String(arg).replace(/gate-slot-wait-\w+/, 'gate-slot-wait'))]);
    assert.deepEqual(listed(on.calls.slice(0, off.calls.length)), listed(off.calls),
      `${scene}: nothing it spawns comes before the gate's own calls`);
    assert.ok(on.calls.length > off.calls.length, `${scene}: the shadow really read`);
    const starved = run({ ...options, env: { GATE_READ_NARROW_BUDGET_MS: '0' } });
    same(starved, off, `${scene}, no budget`);
    assert.equal(starved.calls.length, off.calls.length, `${scene}: no budget, no subprocess`);
    assert.match(lines(starved)[0], /no reading \(budget 0 ms exhausted in read-narrow\)$/);
    same(run({ ...options, env: { GATE_READ_NARROW: 'on' } }), off, `${scene}: on is not a value`);
  }
  const elsewhere = gradeFixture(t, { cargo: { workspace: 'fixture' } }).run();
  assert.deepEqual(lines(elsewhere), [], 'a gate that does not declare the crate prints nothing');
});

test('grade shadow: a spent read-shadow budget still leaves one grade beside each reuse, and the decisions are the grade-off ones', t => {
  const { run, root } = gradeFixture(t);
  const ledger = resolve(root, 'spent-ms');
  // The push's shared ledger already holds more than the whole budget, as after a long read-shadow.
  const spent = {
    GATE_READ_SHADOW: 'on', GATE_READ_SHADOW_BUDGET_MS: '15000', GATE_READ_SHADOW_LEDGER: ledger,
  };
  const decisions = result => result.output.split('\n')
    .filter(line => / evidence: | reused: | not reused/.test(line));
  const scenes = {
    own: { evidence: 'reuse', local: [{ success: true }] },
    sibling: { evidence: 'reuse', siblings: [{ success: true }] },
    ran: { evidence: 'reuse', local: [{ success: true }], siblings: [{ success: false }] },
  };
  for (const [name, scene] of Object.entries(scenes)) {
    writeFileSync(ledger, '15001\n');
    const on = run({ ...scene, env: spent });
    const ledgerAfterOn = readFileSync(ledger, 'utf8');
    writeFileSync(ledger, '15001\n');
    const off = run({ ...scene, env: spent, grade: 'off' });
    assert.match(on.output, /read-shadow: skipped for budget \(budget 15000 ms exhausted in read-shadow\)/, `${name}: the shared budget really is spent`);
    assert.equal(on.gradeLines.length, 1, `${name}: one grade line`);
    assert.match(on.gradeLines[0], / grade \(shadow, proposed table\): /, `${name}: a grade, not a drop`);
    assert.equal(on.gradeRows.length, 1, `${name}: one grade row`);
    assert.equal(on.reused, name !== 'ran', `${name}: the scene is the one it says`);
    assert.equal(off.gradeLines.length, 0);
    assert.ok(decisions(off).length > 0);
    assert.deepEqual(decisions(on), decisions(off), `${name}: decision lines are byte-identical with the grade on and off`);
    assert.equal(on.status, off.status);
    assert.equal(on.gateRuns, off.gateRuns);
    assert.equal(ledgerAfterOn, readFileSync(ledger, 'utf8'), `${name}: the grade writes nothing to the shared ledger`);
  }
});

test('grade shadow: its budget is bounded, per gate, and never the read-shadow\'s', t => {
  const scene = { evidence: 'reuse', local: [{ success: true }] };
  const limits = overrides => {
    const seen = [];
    // The push range is memoized per root and commit, so each reading takes a fixture of its own.
    const result = gradeFixture(t).run({ ...scene, ...overrides, onSpawn: (command, args, options) => {
      if (command === 'git' && args[0] === 'merge-base') seen.push(options.timeout);
    } });
    assert.equal(result.gradeRows.length, 1);
    return seen;
  };
  assert.deepEqual(limits({ env: { GATE_READ_SHADOW_BUDGET_MS: '60000' } }), [5000],
    'the default bound is 5 s however large the read-shadow budget is');
  assert.deepEqual(limits({ budget: '700' }), [700], 'GATE_GRADE_BUDGET_MS is that bound');
  assert.deepEqual(limits({ budget: 'not a number' }), [5000], 'an unreadable setting is the default, never unbounded');
});

test('grade shadow: a green this run recorded is counted from its re-read record, not from the rows read before the run', t => {
  const { run } = gradeFixture(t);
  // The fixture's store answers every find with the same rows, so the row is there at the re-read.
  const ran = run({ local: [{ success: true }] });
  assert.equal(ran.gateRuns, 1);
  assert.match(ran.gradeLines[0], /own: green; .*\| today: ran green$/);
  const nothingHeld = run({});
  assert.match(nothingHeld.gradeLines[0], /own: none; /, 'a run whose record is not there says nothing for this device');
});

test('an observation is red when unreadable; a fixture store is ignored; a declared read is not red', t => {
  // Finding 6 (rounds four and five, 2026-12-06): fail closed, count only this device's store,
  // resolved once before the recipe.
  const project = { name: 'fixture', dir: 'fixture', run: { kind: 'just', recipe: 'gate' } };
  const dir = mkdtempSync(join(tmpdir(), 'epr-observe-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const own = join(dir, 'store');
  mkdirSync(own);
  const ask = (reads, material = JSON.stringify({})) => eprObservationRed(project, { reads, own }, {
    material, root: dir, commit: 'abc', spawn: () => ({ status: 1, stdout: '', stderr: '' }), env: {} });
  const read = store => ({ argv1: '/v/x_test.py', cwd: '/v', store });
  assert.equal(ask([]), null, 'no read');
  assert.match(eprObservationRed(project, { unreadable: 'the record holds a malformed line' }, {}), /observation unreadable .*malformed/);
  assert.equal(ask([read(join(dir, 'fixture-store'))]), null, 'a fixture store a test named is ignored');
  assert.match(ask([read(own)]), /x_test\.py.*without declaring it: add "gate-reads: device-epr-head"/);
  assert.match(ask([read('unresolved:no launcher')]), /without declaring it/, 'a read whose store did not resolve counts');
  assert.equal(ask([read(own)], JSON.stringify({ deviceEpr: { readers: ['recipe:gate'], head: { cid: 'b' } } })), null);
  assert.match(ask([read(own)], undefined), /without declaring it/, 'no material: the commit declares nothing here');
});

test('an observation record that goes missing, or holds any malformed line, is unreadable; good lines are read', () => {
  const gone = eprObservation();
  rmSync(gone.path);
  assert.match(gone.collect().unreadable, /could not be read/);
  const bad = eprObservation();
  writeFileSync(bad.path, `${JSON.stringify({ argv1: 'a', cwd: '/', store: null })}\nnot json\n`);
  assert.match(bad.collect().unreadable, /malformed/, 'one bad line never drops to no read');
  for (const typed of [{ store: 42, argv1: 'x', cwd: '/' }, { store: '', argv1: 'x', cwd: '/' },
    { store: '/s', argv1: null, cwd: '/' }, { store: '/s', argv1: 'x', cwd: 7 }]) {
    const one = eprObservation();
    writeFileSync(one.path, `${JSON.stringify(typed)}\n`);
    assert.match(one.collect().unreadable, /malformed/, JSON.stringify(typed));
  }
  const good = eprObservation();
  writeFileSync(good.path, `${JSON.stringify({ argv1: 'a', cwd: '/', store: '/s' })}\n`);
  assert.deepEqual(good.collect().reads, [{ argv1: 'a', cwd: '/', store: '/s' }]);
  assert.equal(existsSync(dirname(good.path)), false, 'collected records are removed');
});

function eprReadingRun(t, { task = false, declared = false, storeOverride = false, arkReadsElsewhere = false, envelope = false, admit, notCarried = false } = {}) {
  const root = mkdtempSync(resolve(tmpdir(), 'gate-epr-observed-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const bin = resolve(root, 'brit');
  writeFileSync(bin, '', { mode: 0o755 });
  const ark = resolve(root, 'ark');
  writeFileSync(ark, '', { mode: 0o755 });
  mkdirSync(resolve(root, 'genesis/orchestrator'), { recursive: true });
  writeFileSync(resolve(root, 'genesis/orchestrator/run-local-gate.sh'), '#!/bin/sh\n'); // the Task pins it by digest
  // `envelope`: the project is orchestrator-tree, whose environment is a declared envelope (suite-env.mjs).
  if (envelope) {
    writeFileSync(resolve(root, 'genesis/orchestrator/suite-reads.json'), JSON.stringify({ treeEnv: {
      tools: [], toolDirs: {}, versions: {}, fixed: { LANG: 'C.UTF-8', TZ: 'UTC' }, pass: {}, runner: {}, launcher: {},
    } }));
  }
  const project = { name: envelope ? 'orchestrator-tree' : 'fixture', dir: 'fixture', steps: ['build'],
    manifestPath: 'build-manifest.json', run: { kind: 'just', recipe: 'gate' } };
  let output = '', puts = 0, recipeRuns = 0, viaArk = 0, recipeEnv = null, arkEnv = null, specArgs = null, specFiles = null, request = null;
  // A read resolves the store its env names, as device-epr.mjs does; with none, it did not resolve.
  const storeIn = env => (env.EPR_STORE ? realpathSync(env.EPR_STORE) : 'unresolved:no store in this fixture');
  const readInto = (path, env) => appendFileSync(path, `${JSON.stringify({ argv1: '/v/reads_head_test.py', cwd: root, store: storeIn(env) })}\n`);
  const fixtureStore = resolve(root, 'fixture-store');
  mkdirSync(fixtureStore);
  const findEnv = (value, key) => {
    if (!value || typeof value !== 'object') return null;
    if (typeof value[key] === 'string') return value[key];
    for (const child of Object.values(value)) { const found = findEnv(child, key); if (found) return found; }
    return null;
  };
  const spawn = (command, args, options = {}) => {
    const ok = stdout => ({ status: 0, stdout, stderr: '' });
    if (command === ark && args[1] === 'spec') {
      specArgs = args;
      specFiles = ['--request', '--material'].map(flag => readFileSync(args[args.indexOf(flag) + 1], 'utf8'));
    }
    if (command === ark && args[1] === 'spec') return ok(JSON.stringify({ spec: { s: 1 }, derivation: { method: 'm', input: 'i' } }));
    if (command === ark && args[1] === 'run') {
      // A fake ark: the Task child sees only the declared env, and reads the head in it.
      arkEnv = options.env || null;
      request = readFileSync(join(dirname(args[args.indexOf('--spec') + 1]), 'request.json'), 'utf8');
      if (notCarried) {
        viaArk++;
        appendFileSync(args[args.indexOf('--status') + 1], `${JSON.stringify({ status: 'unanswered', value: { why: 'fixture' } })}\n`);
        return { status: 75, stdout: '', stderr: '' };
      }
      const path = findEnv(JSON.parse(request), 'GATE_DEVICE_EPR_READS');
      const declaredStore = findEnv(JSON.parse(request), 'EPR_STORE');
      const elsewhere = resolve(root, 'elsewhere-store');
      if (arkReadsElsewhere) mkdirSync(elsewhere, { recursive: true });
      // A Task child not handed the store override resolves the launcher's store, a different real path.
      const launcherStore = resolve(root, 'launcher-store');
      mkdirSync(launcherStore, { recursive: true });
      const childStore = arkReadsElsewhere ? elsewhere : declaredStore || (storeOverride ? launcherStore : null);
      if (path) readInto(path, childStore ? { EPR_STORE: childStore } : {});
      recipeRuns++;
      viaArk++;
      appendFileSync(args[args.indexOf('--status') + 1], `${JSON.stringify({ status: 'answered', value: { hit: false } })}\n`);
      return { status: 0, stdout: '', stderr: '' };
    }
    if (command === 'bash' && String(args[0]).endsWith('run-local-gate.sh')) {
      recipeRuns++;
      recipeEnv = options.env || null;
      if (options.env?.GATE_DEVICE_EPR_READS) readInto(options.env.GATE_DEVICE_EPR_READS, options.env);
      return { status: 0, stdout: '', stderr: '' };
    }
    if (args[0] === 'rev-parse') return ok('a'.repeat(40));
    if (args[0] === 'show') return ok(JSON.stringify({ steps: { build: { inputs: { sources: ['fixture/**'] } } } }));
    if (args[0] === 'status' || args[0] === 'ls-tree') return ok('');
    if (args[0] === 'grep') return declared ? ok('abc:fixture/reads_head_test.py\n') : { status: 1, stdout: '', stderr: '' };
    if (args[1] === 'fingerprint') return ok(JSON.stringify({ fingerprints: [{ step: 'build', fingerprint: 'fp' }] }));
    if (args[3] === 'find') return ok('[]');
    if (args[2] === 'signer') return ok(JSON.stringify({ agentId: 'ab'.repeat(32) }));
    if (args[3] === 'put') { puts++; return ok('written'); }
    return { status: 7, stdout: '', stderr: '' };
  };
  const status = runProject(project, false, false, { root, spawn,
    env: { PATH: '', BRIT_BIN: bin, BRIT_BUILD_REF_BIN: bin, ARK_BIN: ark, GATE_SOURCE_VIEW: 'off', GATE_TASK: task ? 'on' : 'off',
      GATE_EVIDENCE: 'off', GATE_INPUTS: 'off', GATE_RECIPE_KEY: 'off', ...(storeOverride ? { EPR_STORE: fixtureStore } : {}),
      ...(admit === undefined ? {} : { GATE_ADMIT: admit }) },
    write: line => { output += line; }, warn: line => { output += line; } });
  return { status, output, puts, recipeRuns, viaArk, recipeEnv, arkEnv, specArgs, specFiles, request, root };
}

test('a recipe that reads the head undeclared exits 1 with the cure and records nothing, run direct or as a Task', t => {
  for (const task of [false, true]) {
    const run = eprReadingRun(t, { task });
    assert.equal(run.recipeRuns, 1, `the recipe ran once (task ${task}): ${run.output}`);
    if (task) {
      assert.equal(run.viaArk, 1, `the read happened inside the Task, not a fallback: ${run.output}`);
      assert.doesNotMatch(run.output, /ran direct|ark unavailable/);
    }
    assert.equal(run.status, 1, `${run.output} (task ${task})`);
    assert.match(run.output, /RED: read this device's head epr \(\/v\/reads_head_test\.py\) without declaring it/);
    assert.equal(run.puts, 0, 'a device-epr red records no evidence');
    assert.match(run.output, /evidence: not recorded \(device-epr: /);
  }
});

test('GATE_ADMIT reaches the ark spawn alone: the direct run, its exit-75 fallback and the Task spec never see it', t => {
  // runProject hands prepareTask no warn, so the once-per-process note for the unknown value would
  // reach the real stderr of the gate running this suite: say it here, silently, first.
  clearAdmitNote();
  t.after(clearAdmitNote);
  prepareTask({ name: 'fixture' }, { env: { GATE_ADMIT: 'on' }, evidence: { line: 'miss' }, warn: () => {} });
  // What ark is asked to key: the spec call and its request and material, with this run's scratch
  // (its fixture root, timestamped task directory and observation record) named alike.
  const specArgsOf = run => {
    const taskDir = dirname(run.specArgs[run.specArgs.indexOf('--request') + 1]);
    const named = text => text.replaceAll(taskDir, '<task>').replaceAll(run.root, '<root>')
      .replace(/gate-epr-reads-[^/"]+/g, 'gate-epr-reads-<run>');
    return { args: run.specArgs.map(named), files: run.specFiles.map(named) };
  };
  let spec = null;
  for (const [admit, expected] of [[undefined, 'shadow'], ['shadow', 'shadow'], ['off', 'off'], ['on', 'off']]) {
    const named = JSON.stringify(admit);
    const run = eprReadingRun(t, { task: true, declared: true, admit });
    assert.equal(run.viaArk, 1, `${named}: ${run.output}`);
    assert.equal(run.arkEnv.GATE_ADMIT, expected, named);
    assert.doesNotMatch(run.specArgs.join(' '), /admit/i, named);
    assert.doesNotMatch(run.request, /GATE_ADMIT/, named);
    // The spec ark is asked for carries nothing of the setting: the same under every setting.
    if (spec) assert.deepEqual(specArgsOf(run), spec, named); else spec = specArgsOf(run);
    const direct = eprReadingRun(t, { task: false, declared: true, admit });
    assert.equal(direct.viaArk, 0, named);
    assert.ok(direct.recipeEnv, named);
    assert.equal(direct.recipeEnv.GATE_ADMIT, undefined, `the direct run inherits no GATE_ADMIT (${named})`);
    const fallback = eprReadingRun(t, { task: true, declared: true, admit, notCarried: true });
    assert.equal(fallback.viaArk, 1, `${named}: ${fallback.output}`);
    assert.equal(fallback.arkEnv.GATE_ADMIT, expected, named);
    assert.match(fallback.output, /not carried here .* — ran direct/);
    assert.ok(fallback.recipeEnv, `the exit-75 fallback ran direct (${named})`);
    assert.equal(fallback.recipeEnv.GATE_ADMIT, undefined, `the exit-75 fallback inherits no GATE_ADMIT (${named})`);
  }
});

test('the gate key is the same with GATE_ADMIT unset, shadow, off and an unknown value', t => {
  const project = loadGateRegistry(ROOT).get('orchestrator');
  const base = Object.fromEntries(Object.entries(process.env).filter(([name]) => !['GATE_ADMIT', 'NODE_TEST_CONTEXT'].includes(name)));
  const keyOf = callerEnv => {
    const env = gateChildEnv(project, callerEnv, ROOT, { warn: () => {} });
    assert.equal(env.GATE_ADMIT, undefined, 'the gate child env never carries it');
    return gateKeyMaterial(project, { env, root: ROOT, commit: 'HEAD', cargoEnv: JSON.parse(env.GATE_CARGO_ENV || '{}') });
  };
  const unset = keyOf(base);
  assert.ok(unset.key, `a key exists: ${unset.line}`);
  for (const admit of ['shadow', 'off', 'enforce']) {
    const other = keyOf({ ...base, GATE_ADMIT: admit });
    assert.equal(other.key, unset.key, admit);
    assert.equal(other.material, unset.material, admit);
  }
});

test('a recipe whose gate declares the read is green', t => {
  const run = eprReadingRun(t, { declared: true });
  assert.equal(run.status, 0, run.output);
  assert.doesNotMatch(run.output, /RED: read this device/);
});

test('a Task that resolves a store override the runner also resolves is counted, and red', t => {
  // Round five (b): the store variables reach the Task, and the runner's own store is resolved
  // once from the env the recipe is handed, so the Task's read matches it.
  const run = eprReadingRun(t, { task: true, storeOverride: true });
  assert.equal(run.viaArk, 1, run.output);
  assert.equal(run.status, 1, run.output);
  assert.match(run.output, /RED: read this device's head epr/);
  // The runner's own store is the override, not unknown: a read of any other store is ignored.
  const other = eprReadingRun(t, { task: true, storeOverride: true, arkReadsElsewhere: true });
  assert.equal(other.viaArk, 1, other.output);
  assert.equal(other.status, 0, other.output);
});

test('an observation record path ark cannot carry never starts a Task: the gate runs direct, observed', t => {
  // Round five (a): braces are ark template syntax, so such a path would be dropped from the Task env.
  const braced = mkdtempSync(join(tmpdir(), 'tmp-{braced}-'));
  const previous = process.env.TMPDIR;
  process.env.TMPDIR = braced;
  t.after(() => {
    if (previous === undefined) delete process.env.TMPDIR; else process.env.TMPDIR = previous;
    rmSync(braced, { recursive: true, force: true });
  });
  const run = eprReadingRun(t, { task: true });
  assert.match(run.output, /gate-task: GATE_DEVICE_EPR_READS would not reach the Task child .* ran direct/);
  assert.equal(run.viaArk, 0, 'no Task started');
  assert.equal(run.recipeRuns, 1);
  assert.equal(run.status, 1, 'the direct run was observed: its read is red');
});

test('a braced store override never starts a Task: the gate runs direct, compared with that store', t => {
  // Round six (1): EPR_STORE and BIN_STORE are as necessary to the Task as the record path.
  const root = mkdtempSync(join(tmpdir(), 'store-{braced}-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const previous = process.env.TMPDIR;
  process.env.TMPDIR = root;
  t.after(() => { if (previous === undefined) delete process.env.TMPDIR; else process.env.TMPDIR = previous; });
  const run = eprReadingRun(t, { task: true, storeOverride: true });
  assert.match(run.output, /gate-task: .*EPR_STORE.*would not reach the Task child .* ran direct/);
  assert.equal(run.viaArk, 0, 'no Task started');
  assert.equal(run.status, 1, 'the direct run read the overridden store and was observed');
});

test('orchestrator-tree under GATE_TASK=on never starts a Task: its envelope runs direct, whole', t => {
  // A Task child gets TASK_ENV only (gate-task.mjs), which would drop the envelope's TMPDIR, TZ, tool
  // directory and slot token: no variable outside the key may change how a declared project executes.
  const run = eprReadingRun(t, { task: true, envelope: true });
  assert.match(run.output, /gate-task: orchestrator-tree runs in its declared envelope \(suite-env\.mjs\), which a Task child would not receive whole \(TMPDIR, TZ, its tool directory, the slot token\) — ran direct/);
  assert.equal(run.viaArk, 0, 'no Task started');
  assert.equal(run.recipeRuns, 1, run.output);
  assert.equal(run.recipeEnv.TZ, 'UTC');
  assert.match(run.recipeEnv.TMPDIR, /^\/.+\/gt-[^/]+\/tmp$/);
  assert.ok(run.recipeEnv.GATE_TREE_ENV, 'the tool directory reaches the recipe');
  // GATE_TASK=off gives the identical recipe environment, the per-run paths aside.
  const off = eprReadingRun(t, { task: false, envelope: true });
  const strip = env => Object.fromEntries(Object.entries(env).filter(([name]) => !/^(TMPDIR|GATE_TREE_ENV|GATE_SLOT_|GATE_STEP_TIMES|GATE_CARGO_ENV|CARGO_TARGET_DIR)/.test(name)));
  assert.deepEqual(strip(off.recipeEnv), strip(run.recipeEnv));
  assert.doesNotMatch(off.output, /gate-task:/);
});

// The orchestrator-tree envelope (suite-env.mjs, suite-reads.json treeEnv) at the gate runner.
function envelopeFixture(t, { tools = ['just', 'cargo'] } = {}) {
  const root = realpathSync(mkdtempSync(resolve(tmpdir(), 'gate-envelope-')));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const bin = join(root, 'bin');
  mkdirSync(bin);
  for (const name of ['just', 'cargo', 'beside-just']) writeFileSync(join(bin, name), `#!/bin/sh\n[ "$1" = --version ] && echo '${name} 1.0'\nexit 0\n`, { mode: 0o755 });
  const epr = join(root, 'lane-epr');
  writeFileSync(epr, '#!/bin/sh\nexit 0\n', { mode: 0o755 });
  mkdirSync(join(root, 'genesis/orchestrator'), { recursive: true });
  writeFileSync(join(root, 'genesis/orchestrator/suite-reads.json'), JSON.stringify({ treeEnv: {
    tools, toolDirs: {}, versions: Object.fromEntries(tools.map(name => [name, '^\\S+ (\\d+\\.\\d+)'])),
    fixed: { LANG: 'C.UTF-8', TZ: 'UTC' }, pass: { HOME: 'presence' },
    runner: { GATE_EVIDENCE_RECORD: 'the evidence lookup' }, launcher: {},
  } }));
  const project = { name: 'orchestrator-tree', dir: 'genesis/orchestrator', steps: ['build'],
    manifestPath: 'build-manifest.json', run: {
      kind: 'just', recipe: 'gate-tree', cargo: { targetDir: resolve(root, 'slot'), rustflags: '' },
    } };
  return { root, bin, epr, project, base: { PATH: `${bin}:/usr/bin:/bin`, HOME: root, EPR_BIN: epr } };
}

test('orchestrator-tree: gateChildEnv starts from the envelope; seeded EPR_FOLLOW_SIBLING and PNPM_HOME change nothing', t => {
  const f = envelopeFixture(t);
  const plain = gateChildEnv(f.project, f.base, f.root, { warn: () => {} });
  const seeded = gateChildEnv(f.project, { ...f.base, EPR_FOLLOW_SIBLING: '1', PNPM_HOME: '/elsewhere/pnpm', UNDECLARED: 'x' }, f.root, { warn: () => {} });
  assert.deepEqual(seeded, plain);
  for (const name of ['EPR_FOLLOW_SIBLING', 'PNPM_HOME', 'UNDECLARED']) assert.equal(Object.hasOwn(seeded, name), false, name);
  assert.equal(seeded.EPR_BIN, f.epr);
  assert.equal(Object.hasOwn(seeded, 'GATE_TREE_ENV_REFUSED'), false);
  // An undeclared executable beside a declared tool is not on the child's PATH.
  const child = spawnSync('/bin/sh', ['-c', 'command -v beside-just || echo absent'], { env: seeded, encoding: 'utf8' });
  assert.equal(child.stdout, 'absent\n');
  // Another project is not touched: the caller's environment, as before.
  const other = gateChildEnv({ ...f.project, name: 'orchestrator' }, { ...f.base, EPR_FOLLOW_SIBLING: '1' }, f.root, { warn: () => {} });
  assert.equal(other.EPR_FOLLOW_SIBLING, '1');
});

test('orchestrator-tree: a missing declared tool is NOT RUN (73): one line, nothing spawned, nothing recorded', t => {
  const f = envelopeFixture(t, { tools: ['just', 'cargo', 'never-installed-tool'] });
  const live = openRun({ root: f.root, sha: 'a'.repeat(40), target: 'just gate', session: 'test' });
  const calls = [];
  let output = '';
  const spawn = (command, args) => {
    calls.push({ command, args });
    return { status: 0, stdout: '', stderr: '' };
  };
  const status = runProject(f.project, false, false, { root: f.root, spawn,
    env: { ...f.base, GATE_LIVE_RUN: live.path, GATE_TASK: 'off', GATE_EVIDENCE: 'reuse', GATE_INPUTS: 'off', GATE_RECIPE_KEY: 'off' },
    write: line => { output += line; }, warn: line => { output += line; } });
  assert.equal(status, GATE_SLOT_BUSY_EXIT, 'NOT RUN: exit 73, which pre-push refuses and records nothing for');
  assert.notEqual(status, 75, 'never the Task path\'s ran-direct');
  assert.notEqual(status, 0, 'never a deferral\'s skip');
  assert.equal(calls.some(call => call.command === 'bash'), false, 'no recipe and no rust-style preflight ran');
  assert.equal(calls.some(call => call.args?.includes('put')), false, 'no evidence written');
  assert.match(output, /^\[gate\] orchestrator-tree NOT RUN: envelope cannot be satisfied on this device: never-installed-tool does not resolve on PATH \(install never-installed-tool, then rerun: just gate orchestrator-tree\); no evidence, verdict, or cycle recorded$/m);
  const events = readRun(live.path).events;
  const notRun = events.find(event => event.kind === 'not-run');
  assert.equal(notRun.reason, 'environment', 'pre-push prints the holder line as is');
  assert.match(notRun.holder, /^blocked: envelope cannot be satisfied on this device: never-installed-tool/);
  assert.equal(events.some(event => event.kind === 'gate-start' || event.kind === 'gate-verdict'), false);
});

test('orchestrator-tree: an unsatisfied envelope is checked before any cost line or deferral, and is never deferred', t => {
  // A push that would defer this project to CI (ten 11-minute successes on a CI branch) still gets the
  // NOT RUN line first and only: no expectation, no deferral, no cycle observation, exit 73.
  const f = envelopeFixture(t, { tools: ['just', 'cargo', 'never-installed-tool'] });
  mkdirSync(resolve(f.root, '.eprfs/status'), { recursive: true });
  writeFileSync(resolve(f.root, '.eprfs/status/flows.jsonl'), Array.from({ length: 10 }, (_, i) => JSON.stringify({
    cid: `bafycycle${i}`, record: { occurredAt: new Date(Date.UTC(2026, 9, 1, 0, i)).toISOString(),
      classifiedAs: ['run:observation', 'genesis/orchestrator/justfile', 'measure:gate-cycle-seconds@1', 'value:660',
        'env:run-kind=full-gate', 'env:exit=ok', 'env:project=orchestrator-tree'] } })).join('\n'));
  const calls = [];
  let output = '';
  const status = runProject(f.project, false, false, { root: f.root,
    spawn: (command, args) => { calls.push({ command, args }); return { status: 7, stdout: '', stderr: '' }; },
    env: { ...f.base, GATE_RUN_KIND: 'pre-push', GATE_PUSH_TARGETS: 'refs/heads/feat-x', GATE_PUSH_BRANCHES: 'feat-x' },
    write: line => { output += line; }, warn: line => { output += line; } });
  assert.equal(status, GATE_SLOT_BUSY_EXIT, output);
  assert.doesNotMatch(output, /deferred to CI|expect ~|no recorded runs/);
  const lines = output.split('\n').filter(line => line.startsWith('[gate]'));
  assert.equal(lines.length, 1, `the NOT RUN line only:\n${output}`);
  assert.match(lines[0], /^\[gate\] orchestrator-tree NOT RUN: envelope cannot be satisfied/);
  assert.deepEqual(calls, [], 'nothing spawned: no recipe, no cycle record, no evidence');
});

test('orchestrator-tree: a carried run with an unsatisfied envelope stages a not-run its carrier reads as a decline', t => {
  // held-tool-watch settle_carried_stage: a staged not-run with a non-zero exit is ("not-run", reason),
  // which the carrier declines with that reason (held_tool_watch_test.py covers that side); no stage
  // and a non-zero exit would be a veto.
  const f = envelopeFixture(t, { tools: ['just', 'cargo', 'never-installed-tool'] });
  const stageDir = realpathSync(mkdtempSync(resolve(tmpdir(), 'gate-envelope-stage-')));
  t.after(() => rmSync(stageDir, { recursive: true, force: true }));
  const stage = join(stageDir, 'stage.json');
  const sha = 'c'.repeat(40);
  let output = '';
  const spawned = [];
  const status = runProject(f.project, false, false, { root: f.root, carryStage: stage,
    spawn: (command, args) => {
      spawned.push(args);
      return args[0] === 'rev-parse' ? { status: 0, stdout: `${sha}\n`, stderr: '' } : { status: 7, stdout: '', stderr: '' };
    },
    env: { ...f.base, GATE_RUN_KIND: 'carried', GATE_TASK: 'off', GATE_DEFER: 'off' },
    write: line => { output += line; }, warn: line => { output += line; } });
  assert.equal(status, GATE_SLOT_BUSY_EXIT, output);
  const entry = JSON.parse(readFileSync(stage, 'utf8'));
  assert.equal(entry.outcome, 'not-run');
  assert.equal(entry.project, 'orchestrator-tree');
  assert.equal(entry.commit, sha, 'the carrier\'s own commit, resolved as gateCommit resolves it');
  assert.equal(entry.closure, null, 'no closure: nothing was keyed');
  assert.match(entry.reason, /^environment: envelope cannot be satisfied on this device: never-installed-tool does not resolve on PATH/);
  assert.match(output, /evidence: staged for the carrier/);
  assert.deepEqual(spawned.map(args => args[0]), ['rev-parse'], 'only the commit is read');
});

test('orchestrator-tree: a tool that disappears between the gate\'s check and the tests stage is NOT RUN, and a staged decline for a carrier', t => {
  for (const carriedRun of [false, true]) {
    const f = envelopeFixture(t);
    const stageDir = realpathSync(mkdtempSync(resolve(tmpdir(), 'gate-envelope-late-')));
    t.after(() => rmSync(stageDir, { recursive: true, force: true }));
    const stage = join(stageDir, 'stage.json');
    const sha = 'd'.repeat(40);
    const live = openRun({ root: f.root, sha, target: 'just gate', session: 'test' });
    let output = '', recipeRuns = 0;
    const calls = [];
    const status = runProject(f.project, false, false, { root: f.root, carryStage: carriedRun ? stage : null,
      spawn: (command, args) => {
        calls.push({ command, args });
        if (command === 'bash' && String(args[0]).endsWith('run-local-gate.sh')) {
          // The tests stage (suite-run.mjs) finds cargo gone and exits 73 with its own NOT RUN line.
          recipeRuns++;
          rmSync(join(f.bin, 'cargo'));
          return { status: 73, stdout: '[suite] tree: NOT RUN: envelope cannot be satisfied on this device: cargo does not resolve on PATH\n', stderr: '' };
        }
        if (args[0] === 'rev-parse') return { status: 0, stdout: `${sha}\n`, stderr: '' };
        if (String(args[0]).endsWith('rust-style.sh')) return { status: 0, stdout: '', stderr: '' };
        return { status: 7, stdout: '', stderr: '' };
      },
      env: { ...f.base, GATE_LIVE_RUN: live.path, GATE_TASK: 'off', GATE_DEFER: 'off', GATE_INPUTS: 'off', GATE_RECIPE_KEY: 'off',
        ...(carriedRun ? { GATE_RUN_KIND: 'carried' } : {}) },
      write: line => { output += line; }, warn: line => { output += line; } });
    assert.equal(recipeRuns, 1, `the early check passed and the recipe ran (carried ${carriedRun}, status ${status}):\n${output}\n${JSON.stringify(calls).slice(0, 1500)}`);
    assert.equal(status, GATE_SLOT_BUSY_EXIT, output);
    assert.match(output, /\[gate\] orchestrator-tree NOT RUN: envelope cannot be satisfied on this device: cargo does not resolve on PATH .*; no evidence, verdict, or cycle recorded/);
    assert.doesNotMatch(output, /slot|RED|green/i, 'not read as a held slot, a red or a green');
    assert.equal(calls.some(call => call.args?.includes('put')), false, 'no evidence written');
    const events = readRun(live.path).events;
    assert.equal(events.some(event => event.kind === 'gate-verdict'), false, 'no verdict');
    if (carriedRun) {
      const entry = JSON.parse(readFileSync(stage, 'utf8'));
      assert.equal(entry.outcome, 'not-run');
      assert.equal(entry.commit, sha);
      assert.match(entry.reason, /^environment: envelope cannot be satisfied on this device: cargo does not resolve on PATH/);
    }
  }
});

test('a carried measurement whose confinement check fails just before its recipe is a staged not-run, never a red', t => {
  const root = realpathSync(mkdtempSync(resolve(tmpdir(), 'gate-measure-view-')));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const project = { name: 'measure-build-forecast', dir: 'genesis/a2o', steps: ['measure-build-forecast'], measure: true,
    manifestPath: 'genesis/build-manifest.json', run: { kind: 'root-just', recipe: '_gate-measure-build-forecast' } };
  const sha = 'e'.repeat(40);
  const go = (name, answer) => {
    const stage = join(root, `${name}.json`);
    const steps = [];
    let output = '';
    const status = runProject(project, false, false, { root, carryStage: stage, tap: false,
      measureView: ({ projects, env }) => { steps.push('asked'); assert.deepEqual([projects, env.GATE_RUN_KIND], [[project], 'carried']); return answer; },
      spawn: (command, args) => {
        if (command === 'bash') { steps.push('recipe'); return { status: 1, stdout: '', stderr: '' }; }
        return args[0] === 'rev-parse' ? { status: 0, stdout: `${sha}\n`, stderr: '' } : { status: 7, stdout: '', stderr: '' };
      },
      env: { PATH: '/usr/bin:/bin', HOME: root, GATE_RUN_KIND: 'carried', GATE_TASK: 'off', GATE_DEFER: 'off', GATE_INPUTS: 'off', GATE_RECIPE_KEY: 'off' },
      write: line => { output += line; }, warn: line => { output += line; } });
    return { status, steps, output, stage: existsSync(stage) ? JSON.parse(readFileSync(stage, 'utf8')) : null };
  };
  const refused = go('refused', { check: 'measure-view', level: 'REFUSED', why: 'this device cannot confine a measurement to its view: the probe ended with SIGTERM' });
  assert.equal(refused.status, GATE_SLOT_BUSY_EXIT, refused.output);
  assert.deepEqual(refused.steps, ['asked'], 'the recipe never started');
  assert.deepEqual([refused.stage?.outcome, refused.stage?.project, refused.stage?.commit], ['not-run', project.name, sha]);
  assert.equal(refused.stage.reason, 'environment: this device cannot confine a measurement to its view: the probe ended with SIGTERM');
  assert.match(refused.output, /NOT RUN: this device cannot confine a measurement/);
  // Controls: a check that passes, or that has no answer for this project, starts the recipe, whose red stays a red.
  for (const [name, answer] of [['ok', { check: 'measure-view', level: 'ok' }], ['none', null]]) {
    const ran = go(name, answer);
    assert.deepEqual([ran.status, ran.steps], [1, ['asked', 'recipe']], ran.output);
    assert.notEqual(ran.stage?.outcome, 'not-run');
  }
});

test('a carried household measurement asks the household just before its recipe, and one that does not run is a staged not-run', t => {
  const root = realpathSync(mkdtempSync(resolve(tmpdir(), 'gate-household-')));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const project = { name: 'measure-household-peers', dir: 'genesis/a2o', steps: ['measure-household-peers'], measure: true,
    manifestPath: 'genesis/build-manifest.json', run: { kind: 'root-just', recipe: '_gate-measure-household-peers' } };
  const sha = 'e'.repeat(40);
  let n = 0;
  const go = (answer, { name = project.name, kind = 'carried', lost = null, carrier = null } = {}) => {
    const stage = join(root, `${n += 1}.json`);
    const steps = [];
    let output = '';
    const status = runProject({ ...project, name }, false, false, { root, carryStage: stage, tap: Boolean(carrier), measureView: () => null,
      household: dir => { steps.push('asked ' + dir); return answer; },
      spawn: (command, args, options) => {
        if (carrier && args[0]?.endsWith('/gate-tap.mjs')) {
          steps.push(args.slice(5, args.indexOf('--')).join(' '));
          return { status: 1, output: [] };
        }
        if (command === 'bash') {
          steps.push('recipe ' + options.env.GATE_HOUSEHOLD_DIR);
          if (lost) writeFileSync(join(options.env.GATE_CORPUS_RESULT, 'household-lost'), lost);
          return { status: 1, stdout: '', stderr: '' };
        }
        return args[0] === 'rev-parse' ? { status: 0, stdout: `${sha}\n`, stderr: '' } : { status: 7, stdout: '', stderr: '' };
      },
      env: { PATH: '/usr/bin:/bin', HOME: root, GATE_HOUSEHOLD_DIR: '/house', GATE_RUN_KIND: kind, GATE_TASK: 'off', GATE_DEFER: 'off', GATE_INPUTS: 'off', GATE_RECIPE_KEY: 'off',
        ...(carrier && { GATE_HOUSEHOLD_CARRIER: carrier, GATE_TAP: 'off' }) },
      write: line => { output += line; }, warn: line => { output += line; } });
    return { status, steps, output, stage: existsSync(stage) ? JSON.parse(readFileSync(stage, 'utf8')) : null };
  };
  const refused = go({ missing: ['household-peer-james'] });
  assert.deepEqual([refused.status, refused.steps], [GATE_SLOT_BUSY_EXIT, ['asked /house']], refused.output);
  assert.equal(refused.stage?.outcome, 'not-run');
  assert.equal(refused.stage.reason, 'environment: the household is not running here, missing household-peer-james');
  assert.equal(refused.stage.missing, 'household-peer-james', 'the carrier can say which');
  const runs = go({ household: { peers: {} }, addresses: {} });
  assert.deepEqual([runs.status, runs.steps], [1, ['asked /house', 'recipe /house']], runs.output);
  assert.notEqual(runs.stage?.outcome, 'not-run');
  // One that its launcher lost during the recipe is no red either; a mark that no other gate can make.
  const why = 'the household is not running here, missing household-peer-james (after the run)';
  const lost = missing => JSON.stringify({ why, missing }) + '\n';
  const gone = go({ household: { peers: {} }, addresses: {} }, { lost: lost('household-changed') });
  assert.deepEqual([gone.status, gone.steps], [GATE_SLOT_BUSY_EXIT, ['asked /house', 'recipe /house']], gone.output);
  assert.deepEqual([gone.stage?.outcome, gone.stage?.reason], ['not-run', `environment: ${why}`]);
  assert.equal(gone.stage.missing, 'household-changed');
  for (const word of [undefined, 'rm -rf']) {
    assert.equal('missing' in go({ household: { peers: {} }, addresses: {} }, { lost: lost(word) }).stage, false, 'only a word of the closed list');
  }
  // The tap is told who carries the run, also where it would else be left out.
  assert.deepEqual(go({ household: { peers: {} }, addresses: {} }, { carrier: '12:345' }).steps, ['asked /house', '--carrier 12:345']);
  const elsewhere = go({}, { name: 'measure-build-forecast', lost: lost('household-changed') });
  assert.equal(elsewhere.status, 1);
  assert.notEqual(elsewhere.stage?.outcome, 'not-run');
  // No other measurement asks, and a run of its own leaves the question to its launcher.
  assert.deepEqual(go({ missing: ['household-fixture'] }, { name: 'measure-build-forecast' }).steps, ['recipe /house']);
  assert.deepEqual(go({ missing: ['household-fixture'] }, { kind: 'local' }).steps, ['recipe /house']);
});

test('a confinement check that is refused only in the preflight of a carried run does not make its run red', () => {
  const refused = { check: 'measure-view', level: 'REFUSED', why: 'the probe ended with SIGTERM' };
  const other = { check: 'submodules', level: 'REFUSED', why: 'brit is not checked out' };
  const ask = (rows, carryStage) => {
    let printed = '';
    const live = [];
    const red = preflightRefuses({ carryStage, run: onRow => { rows.forEach(onRow); return rows; }, write: line => { printed += line; }, live: row => live.push(row.check) });
    return { red, printed, live };
  };
  const carried = ask([refused], '/stage.json');
  assert.deepEqual([carried.red, carried.live], [false, []], 'the check before the recipe decides, and it stages a not-run');
  assert.match(carried.printed, /measure-view.*the probe ended with SIGTERM/, 'the refusal is still printed');
  assert.match(carried.printed, /asked again just before the recipe/);
  // Controls: an ordinary run stays red on it, and any other refusal stays red in a carried run too.
  assert.deepEqual([ask([refused], null).red, ask([refused], null).live], [true, ['measure-view']]);
  assert.deepEqual([ask([refused, other], '/stage.json').red, ask([refused, other], '/stage.json').live], [true, ['submodules']]);
  assert.equal(ask([{ check: 'measure-view', level: 'ok' }], '/stage.json').red, false);
  // The runner itself asks its preflight through this function and nowhere else.
  const source = readFileSync(join(ROOT, 'genesis/orchestrator/gate-runner.mjs'), 'utf8');
  assert.equal(source.split('runPreflight({').length, 2);
  assert.match(source, /preflightRefuses\(\{ carryStage,\s+run: onRow => runPreflight\(\{/);
});

test('a carried measurement is published only when its receipt names the view of the commit that was keyed', t => {
  const dir = realpathSync(mkdtempSync(resolve(tmpdir(), 'gate-view-stage-')));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const driver = createHash('sha256').update(readFileSync(join(ROOT, 'genesis/orchestrator/gate-typescript.mjs'))).digest('hex');
  const project = { name: 'measure-build-forecast', dir: 'genesis/a2o', steps: ['measure-build-forecast'], measure: true,
    manifestPath: 'genesis/build-manifest.json', run: { kind: 'root-just', recipe: '_gate-measure-build-forecast' } };
  const commit = 'e'.repeat(40), closure = 'f'.repeat(64), view = '0f'.repeat(32);
  const cid = letter => 'baf' + letter.repeat(30);
  let n = 0;
  const go = (named, viewOf = () => view, more = {}) => {
    const { project: measured = project.name } = more;
    const stage = join(dir, `${n += 1}.json`);
    assert.equal(writeCarryStage(stage, { outcome: 'verdict', project: project.name, commit, closure, success: true, seconds: 1, dirty: false,
      corpus: { driver, targets: { scenarios: 1 }, ...named }, ...more }), null);
    let output = '';
    const puts = [], asked = [];
    const status = publishCarried({ stage, root: ROOT, candidate: '/the/candidate', project: { ...project, name: measured }, commit, closure, exit: more.success === false ? 1 : 0,
      carry: cid('c'), grant: cid('g'), env: { BRIT_BUILD_REF_BIN: process.execPath, PATH: '/usr/bin:/bin' },
      viewOf: (...args) => { asked.push(args.slice(0, 3)); return viewOf(); },
      spawn: (_command, args) => { if (args.includes('put')) puts.push(args); return { status: 1, stdout: '', stderr: 'no' }; },
      write: line => { output += line; }, warn: line => { output += line; } });
    return { status, output, puts: puts.length, asked };
  };
  for (const [named, viewOf, why] of [
    [{}, undefined, /the receipt names no view/],
    [{ view: '1f'.repeat(32) }, undefined, /the receipt names another view than the commit's/],
    [{ view }, () => { throw new Error('unreviewed installed packages\nmore'); }, /the commit's view cannot be read here: unreviewed installed packages\)/],
  ]) {
    const refused = go(named, viewOf);
    assert.deepEqual([refused.status, refused.puts], [2, 0], refused.output);
    assert.match(refused.output, why);
  }
  const same = go({ view });
  assert.deepEqual(same.asked, [['/the/candidate', commit, project]]);
  assert.doesNotMatch(same.output, /refused/);
  assert.equal(same.puts, 1, 'a receipt with the keyed view goes on to the store');
  const household = { peers: { james: '12D3KooW' + 'A'.repeat(44), jessica: '12D3KooW' + 'B'.repeat(44) } };
  for (const [more, puts] of [[{ household }, 1], [{}, 0], [{ household: { peers: {} } }, 0]]) {
    const asked = go({ view, ...more }, undefined, { project: 'measure-household-peers' });
    assert.equal(asked.puts, puts, asked.output);
    if (!puts) assert.match(asked.output, /the receipt names no household/);
  }
  const invalid = go({ view }, undefined, { runId: 'not a run id' });
  assert.deepEqual([invalid.status, invalid.puts], [2, 0]);
  assert.match(invalid.output, /invalid gate run id/);
  // A red has no receipt, and it is still published.
  const red = go({}, undefined, { success: false, corpus: undefined });
  assert.deepEqual([red.puts, red.asked], [1, []], red.output);
});

test('a run that fails while it is prepared leaves no result directory behind', t => {
  const root = realpathSync(mkdtempSync(resolve(tmpdir(), 'gate-left-behind-')));
  const previous = process.env.TMPDIR;
  t.after(() => {
    if (previous === undefined) delete process.env.TMPDIR; else process.env.TMPDIR = previous;
    rmSync(root, { recursive: true, force: true });
  });
  const scratch = join(root, 'tmp');
  mkdirSync(scratch);
  process.env.TMPDIR = scratch;
  const project = { name: 'orchestrator', dir: 'genesis/orchestrator', steps: ['test'], manifestPath: 'genesis/orchestrator/build-manifest.json',
    run: { kind: 'just', recipe: 'gate' } };
  let seen = null;
  const write = line => {
    if (!/^gate-task: ark unavailable/.test(line)) return;
    seen = readdirSync(scratch).filter(name => name.startsWith('orchestrator-result-'));
    throw new Error('the output is closed');
  };
  assert.throws(() => runProject(project, false, false, { root, tap: false, write, warn: () => {},
    spawn: () => ({ status: 7, stdout: '', stderr: '' }),
    env: { PATH: '/usr/bin:/bin', HOME: root, GATE_TASK: 'on', GATE_DEFER: 'off', GATE_INPUTS: 'off', GATE_RECIPE_KEY: 'off' } }), /the output is closed/);
  assert.equal(seen?.length, 1, 'the directory was there when the preparation failed');
  assert.deepEqual(readdirSync(scratch).filter(name => name.startsWith('orchestrator-result-')), []);
});

test('orchestrator-tree: a tool whose version its declared pattern does not match is NOT RUN (73) before anything runs', t => {
  const f = envelopeFixture(t);
  writeFileSync(join(f.bin, 'cargo'), '#!/bin/sh\n[ "$1" = --version ] && echo "cargo, nightly"\nexit 0\n', { mode: 0o755 });
  const calls = [];
  let output = '';
  const status = runProject(f.project, false, false, { root: f.root,
    spawn: (command, args) => { calls.push({ command, args }); return { status: 7, stdout: '', stderr: '' }; },
    env: { ...f.base, GATE_TASK: 'off' }, write: line => { output += line; }, warn: line => { output += line; } });
  assert.equal(status, GATE_SLOT_BUSY_EXIT, output);
  assert.match(output, /NOT RUN: envelope cannot be satisfied on this device: cargo --version printed no version its declared pattern matches as a plain token/);
  assert.deepEqual(calls, [], 'no recipe, no key, no evidence');
});

test('orchestrator-tree: the real key is the same with EPR_FOLLOW_SIBLING and PNPM_HOME seeded and HOME moved', t => {
  const project = loadGateRegistry(ROOT).get('orchestrator-tree');
  const home = realpathSync(mkdtempSync(resolve(tmpdir(), 'gate-envelope-home-')));
  t.after(() => rmSync(home, { recursive: true, force: true }));
  // The other HOME keeps this device's version-control settings (repository trust), and nothing else.
  for (const dotfile of ['.gitconfig']) {
    try { writeFileSync(join(home, dotfile), readFileSync(join(process.env.HOME || '/nonexistent', dotfile))); } catch { /* none */ }
  }
  const base = Object.fromEntries(Object.entries(process.env).filter(([name]) => !['EPR_FOLLOW_SIBLING', 'PNPM_HOME', 'NODE_TEST_CONTEXT'].includes(name)));
  // Move HOME without switching the installed tools. On hosts whose launcher
  // defaults to a store under HOME, the empty test home has no release head.
  if (!base.BIN_STORE && !base.EPR_STORE) base.BIN_STORE = dirname(storeOf(base));
  // The native evaluator uses offline cargo metadata and falls back to the
  // whole checkout if moving HOME also hides the toolchain or registry.
  if (base.HOME) {
    base.CARGO_HOME ||= join(base.HOME, '.cargo');
    base.RUSTUP_HOME ||= join(base.HOME, '.rustup');
  }
  const keyOf = callerEnv => {
    const env = gateChildEnv(project, callerEnv, ROOT, { warn: () => {} });
    if (env.GATE_TREE_ENV_REFUSED) return { line: env.GATE_TREE_ENV_REFUSED };
    return gateKeyMaterial(project, { env, root: ROOT, commit: 'HEAD', cargoEnv: JSON.parse(env.GATE_CARGO_ENV || '{}') });
  };
  const plain = keyOf(base);
  const seeded = keyOf({ ...base, EPR_FOLLOW_SIBLING: '1', PNPM_HOME: '/elsewhere/pnpm', HOME: home });
  // Two unavailable keys are not equality: both sides must have a key.
  assert.equal(plain.line, undefined, `the envelope is satisfied here: ${plain.line}`);
  assert.ok(plain.key && seeded.key, `both keys exist: ${JSON.stringify({ plain: plain.key ?? plain.line, seeded: seeded.key ?? seeded.line })}`);
  assert.equal(seeded.key, plain.key);
  assert.equal(seeded.material, plain.material);
  const row = JSON.parse(plain.material).envelope;
  assert.ok(row, 'the key carries the envelope row');
  assert.ok(Object.values(row.tools).every(id => id.store || id.version), 'each declared tool enters by identity');
  assert.doesNotMatch(JSON.stringify(row), new RegExp(`${home}|${process.env.HOME || '/nonexistent-home'}`));
});

test('reuse reports only proven producer and consumer bundles, including older rows', async () => {
  const { reuseClasses } = await import('./gate-runner.mjs');
  const v2 = 'x86-64-v2', v3 = v2 + ',x86-64-v3';
  for (const consumerClass of [v2, v3]) {
    assert.equal(reuseClasses({ hostClass: v2, consumerClass }),
      'producer class ' + v2 + ', consumer class ' + consumerClass);
  }
  for (const row of [{}, { hostClass: 'private', consumerClass: 'private' }]) {
    assert.equal(reuseClasses(row), 'producer class unmeasured, consumer class unmeasured');
  }
});

// CD-rust-style-once: within one run, the scoped Rust style comparison for one baseline, tree and
// scope is computed once and read by every cargo gate (gate-rust-style-once.mjs holds the key and file).
describe('CD-rust-style-once: one scoped style comparison per baseline, tree and scope in a run', () => {
  const COMMIT = 'c'.repeat(40);
  function styleFixture(t, { style = { status: 0, stdout: '[rust-style] PASS\n', stderr: '' }, shared = true } = {}) {
    const root = realpathSync(mkdtempSync(resolve(tmpdir(), 'gate-style-once-root-')));
    const dir = realpathSync(mkdtempSync(resolve(tmpdir(), 'gate-style-once-dir-')));
    t.after(() => { rmSync(root, { recursive: true, force: true }); rmSync(dir, { recursive: true, force: true }); });
    const bin = resolve(root, 'brit');
    writeFileSync(bin, '', { mode: 0o755 });
    const state = { base: 'b'.repeat(40), tree: 'e'.repeat(40), dirty: '', style };
    const calls = [];
    const spawn = (command, args, options = {}) => {
      const ok = stdout => ({ status: 0, stdout, stderr: '' });
      if (command === 'bash' && String(args[0]).endsWith('/rust-style.sh')) {
        calls.push({ args, stdio: options.stdio });
        return { ...state.style };
      }
      if (command === 'bash' && String(args[0]).endsWith('/run-local-gate.sh')) return ok('');
      if (args[0] === 'merge-base') return ok(`${state.base}\n`);
      if (args[0] === 'rev-parse' && String(args.at(-1)).endsWith('^{tree}')) return ok(`${state.tree}\n`);
      if (args[0] === 'rev-parse') return ok(COMMIT);
      if (args[0] === 'status') return ok(state.dirty);
      if (args[0] === 'show') return ok(JSON.stringify({ steps: { build: { inputs: { sources: ['fixture/**'] } } } }));
      if (args[0] === 'ls-tree') return ok('');
      if (args[0] === 'grep') return { status: 1, stdout: '', stderr: '' };
      if (args[1] === 'fingerprint') return ok(JSON.stringify({ fingerprints: [{ step: 'build', fingerprint: 'fp' }] }));
      if (args[3] === 'find' || args[3] === 'get') return ok('[]');
      return ok('');
    };
    const project = (name, dir = '.') => ({ name, dir, steps: ['build'], manifestPath: 'build-manifest.json',
      run: { kind: 'just', recipe: 'gate', cargo: { targetDir: resolve(root, `slot-${name}`), rustflags: '' } } });
    const run = (p, env = {}) => {
      let output = '';
      const status = runProject(p, false, false, { root, spawn,
        env: { PATH: '', BRIT_BIN: bin, BRIT_BUILD_REF_BIN: bin, EPR_BIN: 'fixture-epr', GATE_COMMIT: COMMIT,
          GATE_TASK: 'off', GATE_EVIDENCE: 'off', GATE_INPUTS: 'off', GATE_RECIPE_KEY: 'off', GATE_DEFER: 'off',
          ...(shared ? { GATE_RUST_STYLE_ONCE_DIR: dir } : {}), ...env },
        write: line => { output += line; }, warn: line => { output += line; } });
      return { status, output };
    };
    return { root, dir, state, calls, project, run };
  }

  test('two cargo gates with one scope scan once, and the second names the comparison it read', t => {
    const f = styleFixture(t);
    const alpha = f.run(f.project('alpha'));
    const beta = f.run(f.project('beta'));
    assert.equal(f.calls.length, 1, 'one scan for two gates');
    assert.equal(alpha.status, 0, alpha.output);
    assert.equal(beta.status, 0, beta.output);
    assert.match(alpha.output, /\[gate\] alpha rust-style: computed comparison [0-9a-f]{12} \(baseline b{12}, tree e{12}, scope \.\)/);
    assert.match(beta.output, /\[gate\] beta rust-style: read comparison [0-9a-f]{12} \(baseline b{12}, tree e{12}, scope \.\) computed by alpha in this run; not rescanned/);
    assert.match(beta.output, /\[rust-style\] PASS/, 'the comparison\'s own output is shown to the reader');
    assert.deepEqual(f.calls[0].stdio.slice(1, 3), ['pipe', 'pipe'], 'a shareable comparison is captured to be shown again');
  });

  test('a different baseline, tree or scope scans again', t => {
    const f = styleFixture(t);
    f.run(f.project('alpha'));
    f.state.base = 'd'.repeat(40);
    f.run(f.project('beta'));
    assert.equal(f.calls.length, 2, 'another baseline');
    f.state.tree = 'f'.repeat(40);
    f.run(f.project('gamma'));
    assert.equal(f.calls.length, 3, 'another tree');
    f.run(f.project('delta', 'crates/delta'));
    assert.equal(f.calls.length, 4, 'another scope');
    assert.deepEqual(f.calls.at(-1).args.slice(1), ['--scope', 'crates/delta', '--head', COMMIT]);
    f.run(f.project('epsilon', 'crates/delta'));
    assert.equal(f.calls.length, 4, 'the same scope again is read');
  });

  test('a corrupted or foreign result file is ignored and the comparison recomputed', t => {
    const f = styleFixture(t);
    f.run(f.project('alpha'));
    const [name] = readdirSync(f.dir);
    const path = join(f.dir, name);
    const good = JSON.parse(readFileSync(path, 'utf8'));
    writeFileSync(path, '{"version":1,"status":0,');
    const beta = f.run(f.project('beta'));
    assert.equal(f.calls.length, 2, 'a corrupted file is recomputed');
    assert.match(beta.output, /beta rust-style: computed comparison/);
    writeFileSync(path, JSON.stringify({ ...good, key: { ...good.key, tree: 'f'.repeat(40) } }));
    f.run(f.project('gamma'));
    assert.equal(f.calls.length, 3, 'a record for another tree under this name is recomputed');
    writeFileSync(path, JSON.stringify({ ...good, key: { ...good.key, root: '/elsewhere' } }));
    f.run(f.project('delta'));
    assert.equal(f.calls.length, 4, 'a record from another checkout is recomputed');
  });

  test('a red reaches every gate with its message, from one scan', t => {
    const f = styleFixture(t, { style: { status: 1, stdout: '[rust-style] FAIL\n', stderr: '[rust-style] REFUSED crates/x/src/lib.rs: new finding\n' } });
    const alpha = f.run(f.project('alpha'));
    const beta = f.run(f.project('beta'));
    assert.equal(f.calls.length, 1);
    assert.equal(alpha.status, 1, alpha.output);
    assert.equal(beta.status, 1, beta.output);
    for (const { output } of [alpha, beta]) {
      assert.match(output, /\[rust-style\] REFUSED crates\/x\/src\/lib\.rs: new finding/);
      assert.match(output, /\[rust-style\] FAIL/);
    }
  });

  test('an unmeasured comparison, a dirty working tree or no run directory computes per gate, as before', t => {
    const unmeasured = styleFixture(t, { style: { status: 2, stdout: '', stderr: '[rust-style] UNMEASURED: x\n' } });
    assert.equal(unmeasured.run(unmeasured.project('alpha')).status, 2);
    assert.equal(unmeasured.run(unmeasured.project('beta')).status, 2);
    assert.equal(unmeasured.calls.length, 2, 'exit 2 is never shared');
    assert.deepEqual(readdirSync(unmeasured.dir), []);

    const dirty = styleFixture(t);
    dirty.state.dirty = ' M crates/x/src/lib.rs\0';
    const first = dirty.run(dirty.project('alpha'), { GATE_COMMIT: '' });
    dirty.run(dirty.project('beta'), { GATE_COMMIT: '' });
    assert.equal(dirty.calls.length, 2, 'a dirty working tree is not shared');
    assert.match(first.output, /alpha rust-style: comparison not shared \(the working tree has uncommitted changes/);
    assert.equal(dirty.calls[0].stdio, 'inherit', 'an unshared comparison streams as before');

    const clean = styleFixture(t);
    clean.run(clean.project('alpha'), { GATE_COMMIT: '' });
    clean.run(clean.project('beta'), { GATE_COMMIT: '' });
    assert.equal(clean.calls.length, 1, 'a clean working tree is shared');

    const none = styleFixture(t, { shared: false });
    const alone = none.run(none.project('alpha'));
    none.run(none.project('beta'));
    assert.equal(none.calls.length, 2);
    assert.doesNotMatch(alone.output, /comparison/, 'no run directory: today\'s behaviour and output');
  });
});

test('Jenkins shadow observes the decided gate without changing reuse, evidence or settlement', t => {
  const { run } = gradeFixture(t);
  for (const scene of [
    { local: [{ success: true }] }, { siblings: [{ success: true }] },
    { gateExit: 1 }, { ci: { success: true, inputsHash: 'a'.repeat(40) } },
  ]) {
    const settings = { grade: 'off', evidence: 'reuse', ...scene };
    const off = run(settings);
    const on = run({ ...settings, env: { GATE_JENKINS_SHADOW: 'shadow' } });
    assert.doesNotMatch(off.output, /Jenkins:/);
    assert.match(on.output, /Jenkins: .*shadow; not admitted for reuse/);
    assert.ok(!off.gradeSpawns.includes('brit-build-ref get ci'));
    assert.deepEqual(on.gradeSpawns, ['brit-build-ref get ci', ...off.gradeSpawns]);
    const decisions = rows => rows.map(({ at, started_at, ended_at, ...decision }) => decision);
    assert.equal(JSON.stringify(decisions(on.rows)), JSON.stringify(decisions(off.rows)));
    for (const key of ['status', 'reused', 'cycleSeconds', 'cycleArgs', 'evidenceArgs']) {
      assert.deepEqual(on[key], off[key], key);
    }
  }
});

test('a verified Jenkins tree result or a self-asserted service grant never establishes gate equality', t => {
  const { run } = gradeFixture(t);
  const node = {
    epoch: 3, scheme: 0, key: [237, 1], sig: [1, 2], commit: 'a'.repeat(40),
    stepName: 'ci:fixture-pipeline', success: true, grantVerified: true,
    hardwareProfile: { performer: 'service:jenkins', inputsHashKind: 'tree' },
  };
  for (const [ci, reason] of [
    [node, /pipeline passed .*tree only/], [{ ...node, success: false }, /pipeline failed .*tree only/],
    [{ ...node, commit: 'b'.repeat(40) }, /misplaced/],
    [{ ...node, hardwareProfile: { performer: 'service:jenkins' } }, /different closure/],
    [null, /no harvested Jenkins note/],
  ]) {
    const result = run({ grade: 'off', ci, env: { GATE_JENKINS_SHADOW: 'shadow' } });
    assert.match(result.output, reason);
    assert.doesNotMatch(result.output, /holds a green/);
  }
});

test('a fake verified gate-only observation prints a comparison and cannot settle the miss', t => {
  const { run } = gradeFixture(t);
  const scene = {
    grade: 'off', evidence: 'reuse',
    ci: inputsHash => ({
      inputsHash, epoch: 3, scheme: 0, key: [237, 1], sig: [1, 2], commit: 'a'.repeat(40),
      stepName: 'ci:fixture-pipeline', success: true, hardwareProfile: { performer: 'service:jenkins' },
    }),
  };
  const off = run(scene);
  assert.equal(off.reused, false);
  for (const [change, reason] of [
    [{}, /holds a green/], [{ grantVerified: false }, /grant unverified/],
    [{ method: 'different' }, /unknown method/], [{ key: 'other' }, /different closure/],
    [{ result: 'NOT_BUILT' }, /no verdict/], [{ result: 'FAILURE' }, /holds a red/],
  ]) {
    const on = run({
      ...scene, env: { GATE_JENKINS_SHADOW: 'shadow' },
      verifyJenkinsExecution: (_, { project, commit, key }) => ({
        method: 'fixture',
        observation: { project, commit, key, method: 'fixture', gateOnly: true, grantVerified: true, result: 'SUCCESS', ...change },
      }),
    });
    assert.match(on.output, reason);
    for (const key of ['status', 'reused', 'cycleSeconds', 'cycleArgs', 'evidenceArgs']) assert.deepEqual(on[key], off[key]);
  }
});

test('a gate that reuses a sibling green writes down what it knew before it says so', t => {
  const { run, root, current } = gradeFixture(t);
  mkdirSync(resolve(root, '.eprfs/status'), { recursive: true });
  writeFileSync(resolve(root, '.eprfs/status/flows.jsonl'), '');
  const record = resolve(root, 'push-record'), device = 'did:key:z6MkpZRhMwSiblingDeviceKeyOfTheSteward0001';
  const heads = seq => writeFileSync(resolve(root, '.config/epr/peer/heads.json'),
    JSON.stringify({ version: 1, devices: { [device]: { seq, root: 'r', folded_at: 1000 } }, channel: { unsettled: [], parts_unread: [] } }));
  const scene = { grade: 'off', evidence: 'reuse', siblings: [{ success: true, attestationId: 'bafrow' }] };
  const push = (env, more = {}) => {
    writeFileSync(record, 'push - {}\n');
    const result = run({ ...scene, env: { HOME: root, GATE_CONFLICTS: 'shadow', GATE_PUSH_RECORD: record, ...env }, ...more });
    return { ...result, lines: parsePushRecord(existsSync(record) ? readFileSync(record, 'utf8') : '').lines.slice(1) };
  };
  const plain = run(scene);
  const outcome = result => [result.status, result.reused, result.gateRuns, result.cycleArgs, result.evidenceArgs];

  // Nothing of a sibling was ever folded: the reuse stands, and its basis says so.
  const unheard = push({});
  assert.deepEqual(outcome(unheard), outcome(plain));
  assert.match(unheard.lines[0].value.view.why, /ENOENT/);

  mkdirSync(resolve(root, '.config/epr/peer'), { recursive: true });
  heads(7);
  // The sibling is folded again while its rows are read: the basis keeps what stood before.
  const pushed = push({}, { onSpawn: (command, args) => { if (args[0] === 'peer' && args[1] === 'verdicts') heads(8); } });
  assert.deepEqual(outcome(pushed), outcome(plain));
  const [{ word, project, value }] = pushed.lines;
  assert.deepEqual([word, project, pushed.lines.length], ['reused', 'fixture', 1]);
  assert.deepEqual(value.view.devices, { [device]: { seq: 7, root: 'r', foldedAt: 1000 } });
  assert.deepEqual([value.rule, value.project, value.commit, value.attestationId, value.row.device, value.row.closure === value.closure],
    ['ordinary', 'fixture', current, 'bafrow', device, true]);
  assert.match(pushed.output, /nothing new folded from \S+ for \d+ s;[^\n]*\n\[gate\] fixture reused: green/);

  // The line cannot be written: one line, and the reuse stands.
  const gone = push({ GATE_PUSH_RECORD: resolve(root, 'none/record') });
  assert.deepEqual(outcome(gone), outcome(plain));
  assert.equal(gone.output.match(/what this reuse knew is not recorded/g).length, 1);

  // An own green, a gate that runs, and a gate no hook made a record for write nothing.
  const own = { local: [{ success: true }], siblings: [] }, ownPush = push({}, own);
  assert.deepEqual([ownPush.lines, ownPush.output], [[], run({ ...scene, ...own }).output]);
  assert.deepEqual(push({}, { siblings: [] }).lines, []);
  assert.equal(run({ ...scene, env: { HOME: root, GATE_CONFLICTS: 'shadow' } }).output, plain.output);

  // Off is as before: no line, and the same words and programs.
  const off = push({ GATE_CONFLICTS: 'off' });
  assert.deepEqual([off.lines, off.output, off.calls], [[], plain.output, run({ ...scene, env: { HOME: root } }).calls]);
});

/** A push of dev that changed gate code, with the live rule armed and one sibling's green of 100 s. */
function liveFixture(t) {
  const fx = gradeFixture(t), { root, current, base } = fx;
  for (const dir of ['.eprfs/status', '.git/landing', 'bfixture']) mkdirSync(resolve(root, dir), { recursive: true });
  writeFileSync(resolve(root, '.eprfs/status/flows.jsonl'), '');
  const reader = resolve(root, 'bfixture/epr'), record = resolve(root, 'push-record');
  writeFileSync(resolve(root, 'current.json'), JSON.stringify({ cid: 'bfixture' }));
  writeFileSync(reader, '', { mode: 0o755 });
  writeFileSync(resolve(root, 'bfixture/record.json'), JSON.stringify({ cid: 'bfixture', tool: 'epr', sourceCommit: base, treeClean: true }));
  const refs = `refs/heads/dev ${current} ${base}`, hand = fx.handed('bfixture');
  const first = { v: 1, commit: current, ref: 'refs/heads/dev', tip: base, fence: true };
  const line = (word, project, value) => `${word} ${project} ${JSON.stringify(value)}\n`;
  const push = ({ mode = 'on', head = {}, before = '', env = {}, answer = () => null, siblings = [{ success: true, seconds: 100 }], lock = false, ...scene } = {}) => {
    rmSync(record, { force: true });
    writeFileSync(record, line('push', '-', { ...first, ...head }) + before, { mode: 0o600 });
    // Each push is a process of its own.
    clearSiblingGovernanceCache();
    clearRecipeKeyCache();
    resetFenceScopeCache();
    const policies = [];
    // With `lock` the record can be read and not written, by any user.
    const open = fs.openSync, opens = to => { fs.openSync = to; syncBuiltinESMExports(); };
    if (lock) opens((path, flags, ...rest) => {
      if (path === record && flags & constants.O_RDWR) throw new Error('the record is locked');
      return open(path, flags, ...rest);
    });
    const running = () => fx.run({
      grade: 'off', evidence: 'reuse', fence: 'on', changed: ['genesis/orchestrator/suite-reads.json'], siblings,
      fenceInventoryAt: () => ({ paths: [], programs: { paths: [], digest: 'same', lookupInventory: true, unresolved: [], unavailable: false },
        bootstrap: { paths: [], digest: 'certified', unresolved: [], unavailable: false } }),
      ...scene,
      env: { HOME: root, EPR_STORE: root, EPR_BIN: reader, GATE_CONFLICTS: 'on', GATE_PUSH_RECORD: record, GATE_PUSH_REFS: refs, GATE_FENCE_REFS: refs, ...hand, ...env },
      answer: (command, args, options) => {
        if (command === 'git' && args[0] === 'show' && args[1].endsWith(':genesis/agentic/pool-policy.json')) {
          policies.push({ tip: args[1].split(':')[0], options });
          return mode === null ? { status: 128, stdout: '', stderr: '' } : { status: 0, stdout: JSON.stringify({ fence_scope: { mode } }), stderr: '' };
        }
        return answer(command, args);
      },
    });
    let result;
    try { result = running(); } finally { opens(open); }
    const lines = (existsSync(record) ? readFileSync(record, 'utf8') : 'gone').split('\n').slice(1).filter(Boolean).map(text => parsePushRecord(text).lines[0]).slice(before.split('\n').length - 1);
    // The last line of each gate of an armed push.
    const done = lines.filter(({ word }) => word === 'done').map(({ project, value }) => [project, value.outcome]);
    return { ...result, policies, lines, done, words: lines.map(({ word }) => word).filter(word => word !== 'done'), kept: existsSync(record), live: result.output.split('\n').filter(text => / fence-scope \(live\)/.test(text)) };
  };
  return { ...fx, push, line, hand };
}
const DOCS = ['docs/readme.md'];

test('with both keys and the hook\'s word, a gate takes a sibling\'s green over a change of gate code', t => {
  const { push, base, current, hand, sibling, handed } = liveFixture(t);
  const admitted = push();
  assert.deepEqual([admitted.reused, admitted.gateRuns, admitted.words, admitted.policies.map(({ tip }) => tip)], [true, 0, ['admitted'], [base]], admitted.output);
  const [{ options }] = admitted.policies;
  assert.deepEqual([options.timeout, options.killSignal, options.env.GIT_NO_REPLACE_OBJECTS], [10_000, 'SIGKILL', '1']);
  const { value } = admitted.lines[0];
  assert.deepEqual([value.rule, value.project, value.commit, value.row.device, value.row.seconds, value.fence],
    ['fence', 'fixture', current, sibling, 100, { nativeSha256: hand.GATE_FENCE_ANSWER_SHA256, reader: 'bfixture' }]);
  assert.match(admitted.output, /fence-scope \(live\): proposed admit \(K: [^\n]*\n[^]*reused: green [^\n]*, let in by the live fence rule\n/);
  // One reading for the gate, recorded as the live rule's, and one question for the row's admission.
  assert.equal(admitted.fenceRows.length, 1);
  assert.match(admitted.fenceRows[0].step, /^fixture:fence-scope:proposed-admit:.*;mode=live$/);
  assert.deepEqual([admitted.fenceLines, admitted.calls.filter(({ args }) => args[2] === 'admit-verdict').length], [[], 1]);
  assert.equal(push({ env: { GATE_CARRY_ADMIT: 'on' } }).calls.filter(({ args }) => args[2] === 'admit-verdict').length, 1);
  // Under crossing code the basis names the signed note, its signer and the roster row.
  const peer = 'elohim/eprfs/eprfs-peer/src/lib.rs', signer = `ed01${'cd'.repeat(32)}`;
  const crossed = push({ changed: [peer], env: handed('bfixture', { substrate: [peer] }), siblings: [{ success: true, seconds: 100, signedBuild: {
    note: 'bafyreinote', signer, signerBinding: 'self-named', signerRead: { answer: 'one-device', device: sibling, rowCid: 'bafyreirow' }, builtAt: 'x', durationMs: 1 } }] });
  assert.deepEqual([crossed.words, crossed.lines[0].value.fence.note, crossed.lines[0].value.fence.signer, crossed.lines[0].value.fence.rosterRow],
    [['admitted'], 'bafyreinote', signer, 'bafyreirow'], crossed.output);
  // A push without a governance path has an ordinary reuse, as before.
  const plain = push({ changed: DOCS });
  assert.deepEqual([plain.reused, plain.words, plain.lines[0].value.rule, plain.live], [true, ['reused'], 'ordinary', []]);
  // The second of two greens is the one the reading takes: the first was made with other programs.
  const two = push({ siblings: [{ success: true, seconds: 100, commit: base }, { success: true, seconds: 200 }],
    fenceInventoryAt: (_root, id) => ({ paths: [], programs: { paths: [], digest: id === base ? 'other' : 'same', lookupInventory: true, unresolved: [], unavailable: false },
      bootstrap: { paths: [], digest: 'certified', unresolved: [], unavailable: false } }) });
  assert.deepEqual([two.words, two.lines[0]?.value.row.seconds], [['admitted'], 200], two.output);
});

test('the live rule is not armed without each of its keys, and the gate does what the shadow does', t => {
  const { push, current, base, root } = liveFixture(t);
  // The candidate's own policy is not asked.
  writeFileSync(resolve(root, 'genesis/agentic/pool-policy.json'), JSON.stringify({ gate_reuse: { projects: ['fixture'] }, fence_scope: { mode: 'on' } }));
  const seen = result => [result.status, result.output, result.calls.map(({ command, args }) => [command, ...args]), result.rows.map(row => [row.step, row.outcome, row.status]), result.lines];
  const shadow = push({ fence: 'shadow', head: { fence: false } });
  assert.deepEqual([shadow.reused, shadow.gateRuns, shadow.words, shadow.policies], [false, 1, [], []]);
  assert.match(shadow.fenceLines[0], /proposed admit/);
  for (const [name, scene] of Object.entries({
    'the hook did not arm': { head: { fence: false } }, 'another commit': { head: { commit: base } }, 'another tip': { head: { tip: current } },
    'the word is no boolean': { head: { fence: 'true' } }, 'the variable is shadow': { fence: 'shadow' }, 'the variable is ON': { fence: 'ON' },
  })) assert.deepEqual(seen(push(scene)), seen(shadow), name);
  for (const [name, env] of Object.entries({
    'conflicts only in shadow': { GATE_CONFLICTS: 'shadow' }, 'conflicts off': { GATE_CONFLICTS: 'off' }, 'no record': { GATE_PUSH_RECORD: '' },
    'not of dev': { GATE_FENCE_REFS: `refs/heads/feat ${current} ${base}` }, 'two branches': { GATE_FENCE_REFS: `refs/heads/dev ${current} ${base}\nrefs/heads/x ${current} ${base}` },
  })) {
    const result = push({ env });
    assert.deepEqual([result.reused, result.gateRuns, result.words, result.live, result.policies], [false, 1, [], [], []], name);
  }
  // A record that cannot be read could say that the hook armed the rule: the gate runs, or proves what it reuses.
  for (const [name, env] of [['gone', { GATE_PUSH_RECORD: resolve(root, 'none') }], ['no file', { GATE_PUSH_RECORD: resolve(root, 'bfixture') }]]) {
    for (const scene of [{}, { changed: DOCS }, { siblings: [], local: [{ success: true }] }]) {
      const result = push({ env, ...scene });
      assert.deepEqual([result.reused, result.gateRuns], [false, 1], `${name}: ${result.output}`);
      assert.match(result.output, /fence-scope \(live\): a read failed \(the push record: |its basis is not in the push record/);
    }
  }
  // The hook says that it armed the rule, and the destination's policy does not say so: that read has failed.
  for (const mode of [null, 'off', 'shadow', '']) {
    const result = push({ mode });
    assert.deepEqual([result.reused, result.gateRuns, result.words], [false, 1, ['unread']], String(mode));
  }
});

test('a failed read ends the live rule for the push, and time ends it for one gate', t => {
  const { push, line, root } = liveFixture(t);
  const failing = said => ({ answer: (command, args) => (command === 'git' && args[0] === 'cat-file' && args[1] === '--batch-check' ? said : null) });
  const timeout = Object.assign(new Error('spawnSync git ETIMEDOUT'), { code: 'ETIMEDOUT' });
  const failed = {
    'a program that fails': failing({ status: 128, stdout: '', stderr: '' }),
    'a program that is killed': failing({ status: null, signal: 'SIGKILL', stdout: '', stderr: '' }),
    'no word of the sibling\'s rows': { siblings: null },
    'a fence that names no path': { mergeBase: () => ({ status: 128, stdout: '', stderr: '' }) },
    'a native answer that is damaged': { env: { GATE_FENCE_ANSWER_SHA256: '0'.repeat(64) } },
    'two readings that contradict': { changed: ['genesis/orchestrator/suite-reads.json', 'genesis/orchestrator/gate-evidence.mjs'] },
    'an admission that is only an error': { answer: (_command, args) => (args[2] === 'admit-verdict' ? { status: 1, stdout: '', stderr: 'epr: the store is locked' } : null) },
    'a throw': { fenceInventoryAt: () => { throw new Error('broken'); } },
  };
  for (const [name, scene] of Object.entries(failed)) {
    const result = push(scene);
    assert.deepEqual([result.reused, result.gateRuns, result.words, typeof result.lines[0]?.value.why], [false, 1, ['unread'], 'string'], `${name}: ${result.output}`);
    assert.match(result.output, /fence-scope \(live\): a read failed \([^\n]*\); no gate of this push stands in by the live rule\n/, name);
  }
  // Where that word cannot be written, the record goes: the hook then runs every gate.
  const mute = push({ lock: true, siblings: null });
  assert.deepEqual([mute.reused, mute.kept, push({ lock: true }).kept], [false, false, true]);
  // A refusal that can be read is a finished no, for this gate alone.
  const refused = push({ answer: (_command, args) => (args[2] === 'admit-verdict' ? { status: 1, stdout: JSON.stringify({ admit: false, reason: 'no-grant' }), stderr: '' } : null) });
  assert.deepEqual([refused.reused, refused.words], [false, ['asked']], refused.output);
  // A gate after it is not asked about, though it would be let in.
  const after = push({ before: line('admitted', 'one', {}) + line('unread', 'two', { why: 'x' }) });
  assert.deepEqual([after.reused, after.words, after.live], [false, [], []]);
  assert.deepEqual(push({ before: 'admitted one {"cu\n' }).words, [], 'a damaged record is no word that all was read');

  // Time: this gate runs, and the rule stands for the next one.
  const slow = push({ tableSeconds: 31 });
  assert.deepEqual([slow.reused, slow.gateRuns, slow.words, slow.lines[0].value.ms >= 31_000], [false, 1, ['asked'], true], slow.output);
  assert.match(slow.live[0], /unobserved: budget \(/);
  const cut = push(failing({ status: null, signal: 'SIGKILL', stdout: '', stderr: '', error: timeout }));
  assert.deepEqual([cut.reused, cut.gateRuns, cut.words], [false, 1, ['asked']], cut.output);
  assert.deepEqual(push({ before: line('asked', 'one', { ms: 31_000 }) }).words, ['admitted']);
  // Its bound is its own: the shadow's 15 s for all gates are no part of it.
  assert.deepEqual(push({ tableSeconds: 29 }).words, ['admitted']);
  // A read that failed is one, also where the time ran out after it.
  const both = push({ answer: (_command, args) => (args[0] === 'broken' ? { status: 128, stdout: '', stderr: '' } : null),
    fenceInventoryAt: (_root, _id, _recipe, options) => { options.spawn('git', ['broken']); throw Object.assign(new Error('late'), { code: 'EBUDGET' }); } });
  assert.deepEqual(both.words, ['unread'], both.output);

  // The device head moved: a finished no, for this gate alone.
  mkdirSync(resolve(root, 'bmoved'));
  writeFileSync(resolve(root, 'bmoved/epr'), '', { mode: 0o755 });
  writeFileSync(resolve(root, 'bmoved/record.json'), JSON.stringify({ cid: 'bmoved', tool: 'epr', sourceCommit: 'b'.repeat(40), treeClean: true }));
  const moved = push({ onSpawn: (_command, args) => { if (args[1] === 'verdicts') writeFileSync(resolve(root, 'current.json'), JSON.stringify({ cid: 'bmoved' })); } });
  assert.deepEqual([moved.reused, moved.words], [false, ['asked']], moved.output);
  assert.match(moved.fenceRows[0].step, /:would-refuse:none:step=reader;/);
  // A release record that cannot be read says nothing of a move.
  writeFileSync(resolve(root, 'current.json'), JSON.stringify({ cid: 'bfixture' }));
  rmSync(resolve(root, 'bfixture/record.json'));
  assert.deepEqual(push().words, ['unread']);
});

test('the live rule asks only where a yes saves more than it costs', t => {
  const { push, line, base } = liveFixture(t);
  const untouched = (scene, name) => {
    const result = push(scene);
    assert.deepEqual([result.reused, result.gateRuns, result.words, result.live], [false, 1, [], []], `${name}: ${result.output}`);
  };
  untouched({ siblings: [{ success: true, seconds: 59.9 }] }, 'a short run');
  untouched({ before: line('asked', 'one', { ms: 40_000 }) + line('asked', 'two', { ms: 20_000 }) }, 'a minute was spent for nothing');
  assert.deepEqual(push({ before: line('asked', 'one', { ms: 59_999 }) }).words, ['admitted']);
  // The long run is refused for its programs, and the short one that the reading takes is not worth it.
  const short = push({ siblings: [{ success: true, seconds: 100, commit: base }, { success: true, seconds: 5 }],
    fenceInventoryAt: (_root, id) => ({ paths: [], programs: { paths: [], digest: id === base ? 'other' : 'same', lookupInventory: true, unresolved: [], unavailable: false },
      bootstrap: { paths: [], digest: 'certified', unresolved: [], unavailable: false } }) });
  assert.deepEqual([short.reused, short.words], [false, ['asked']], short.output);
  // A reading that ends in a no writes its time down.
  const no = push({ replaced: true });
  assert.deepEqual([no.reused, no.words, no.lines[0]?.value.ms >= 2000], [false, ['asked'], true], no.output);
  assert.equal(no.gateSeconds, push({ fence: 'off' }).gateSeconds, 'the reading is no part of the gate\'s own time');
  // A typed row needs a prepared Task, and an unsigned green beside it is not taken in its place.
  for (const typed of [{ derivation: { basis: 'computed' } }, { derivationRefused: 'held: note epoch 4' }, { derivationRefused: 'signature-invalid' }]) {
    untouched({ siblings: [{ success: true, seconds: 100, ...typed }, { success: true, seconds: 100 }] }, JSON.stringify(typed));
  }
  // Dirt, a red, or a green of this workspace that was refused: no reading is made.
  untouched({ answer: (command, args) => (command === 'git' && args[0] === 'status' ? { status: 0, stdout: ' M fixture/justfile\n', stderr: '' } : null) }, 'dirty inputs');
  untouched({ local: [{ success: false }] }, 'a red of this workspace');
  untouched({ siblings: [{ success: true, seconds: 100 }, { success: false }] }, 'a sibling\'s red');
  assert.deepEqual([push({ local: [{ success: true }] }).reused, push({ local: [{ success: true }] }).words], [true, []], 'an own green stands as before');
});

test('a green the live rule lets in, and each green of a proving push, is written down or the gate runs', t => {
  const { push } = liveFixture(t);
  const lost = push({ lock: true });
  assert.deepEqual([lost.reused, lost.gateRuns, lost.words], [false, 1, []], lost.output);
  assert.match(lost.output, /not reused: its basis is not in the push record \(the record is locked/);
  // An ordinary reuse stands without its line, as before.
  assert.equal(push({ lock: true, changed: DOCS }).reused, true);

  const own = { siblings: [], local: [{ success: true, buildDurationMs: 7000 }] };
  for (const [name, scene, rule, device] of [['let in', {}, 'fence', true], ['ordinary', { changed: DOCS }, 'ordinary', true], ['own', own, 'ordinary', false]]) {
    const proved = push({ mode: 'prove', ...scene });
    assert.deepEqual([proved.reused, proved.words], [true, ['prove']], `${name}: ${proved.output}`);
    const { value } = proved.lines[0];
    assert.deepEqual([value.rule, value.row.device !== null, value.row.success], [rule, device, true], name);
    if (!device) assert.equal(value.row.seconds, 7);
    assert.equal(push({ mode: 'prove', lock: true, ...scene }).gateRuns, 1, `${name}: unwritten`);
  }
  assert.deepEqual(push(own).words, [], 'outside a proving push an own green writes nothing');
  // Where the mode cannot be read the push may be a proving one, so an ordinary reuse is one to prove too.
  for (const scene of [{ changed: DOCS }, own]) {
    const blind = push({ mode: null, ...scene });
    assert.deepEqual([blind.reused, blind.words], [true, ['unread', 'prove']], blind.output);
    assert.equal(push({ mode: null, lock: true, ...scene }).gateRuns, 1);
  }
});

test('in an armed push each gate ends with one line that counts its others, and in no other push', t => {
  const { push, base } = liveFixture(t);
  const lines = scene => {
    const { words, done, lines: all } = push(scene), end = all.at(-1);
    if (done.length) {
      assert.deepEqual([end.word, end.value.lines, end.value.unread, /^[0-9a-f]{64}$/.test(end.value.closure)], ['done', words.length, words.includes('unread'), true]);
      for (const { word, value } of all) if (['admitted', 'reused'].includes(word)) assert.equal(value.closure, end.value.closure);
    }
    return [words, done];
  };
  assert.deepEqual(lines({}), [['admitted'], [['fixture', 'reused']]]);
  assert.deepEqual(lines({ changed: DOCS }), [['reused'], [['fixture', 'reused']]]);
  assert.deepEqual(lines({ siblings: [] }), [[], [['fixture', 'ran']]]);
  assert.deepEqual(lines({ siblings: null }), [['unread'], [['fixture', 'ran']]]);
  assert.deepEqual(lines({ siblings: [], local: [{ success: true }] }), [[], [['fixture', 'reused']]]);
  assert.deepEqual(lines({ siblings: [], gateExit: 1 }), [[], [['fixture', 'ran']]]);
  for (const scene of [{ head: { fence: false } }, { head: { commit: base } }, { env: { GATE_CONFLICTS: 'shadow' } }, { fence: 'shadow' }, { fence: 'off' }]) {
    assert.deepEqual(lines({ ...scene, siblings: [] }), [[], []], JSON.stringify(scene));
  }
});

test('a push that changes code that checks signatures or grants takes no sibling\'s green by any rule', t => {
  const { push, handed } = liveFixture(t), signed = 'elohim/eprfs/epr-cli/src/peer/signed_build.rs';
  const native = more => handed('bfixture', { answer: 'whole-push', step: 'verifier', why: 'x', ...more });
  // Today's fence does not name this path: with the rule off the green stands.
  assert.equal(push({ changed: [signed], fence: 'off', env: native({ verifier: [signed] }) }).reused, true);
  for (const mode of ['on', 'prove']) {
    for (const [list, step] of [['verifier', 'verifier'], ['grant', 'grant'], ['judge', 'shared-judge'], ['verifier', 'reader'], ['verifier', 'checkout']]) {
      const kept = push({ mode, changed: [signed], env: native({ step, [list]: [signed], ...(step === 'checkout' ? { checkout: ['x'] } : {}) }) });
      assert.deepEqual([kept.reused, kept.gateRuns, kept.words], [false, 1, []], `${mode} ${list}: ${kept.output}`);
      assert.match(kept.output, /the push changes what every gate's reuse rests on: elohim\/eprfs\/epr-cli\/src\/peer\/signed_build\.rs/);
    }
    // Its own green is not a sibling's.
    assert.equal(push({ mode, changed: [signed], env: native({ verifier: [signed] }), siblings: [], local: [{ success: true }] }).reused, true);
    assert.equal(push({ mode, changed: DOCS }).reused, true);
  }
  for (const env of [native({ step: 'destination' }), native({ step: 'table' })]) assert.equal(push({ changed: DOCS, env }).reused, false);
  // Without the native answer nothing says that no such code was changed.
  assert.deepEqual(push({ changed: DOCS, env: { GATE_FENCE_ANSWER_SHA256: '0'.repeat(64) } }).words, ['unread']);
});

test('the live rule makes no reading for another device\'s green against which an answered red speaks', t => {
  const { push, root, current } = liveFixture(t), closure = push().lines[0].value.closure;
  const gone = { device: 'did:key:z6MkGone', project: 'fixture', closure, commit: current, seconds: 9, success: false };
  const line = slots => `${JSON.stringify({ cid: 'bafyrow', record: { classifiedAs: ['run:observation', '.', ...slots] } })}\n`;
  writeFileSync(resolve(root, '.eprfs/status/flows.jsonl'), line(['reason:verdict', 'measure:gate-verdict@1', 'env:project=fixture', `env:closure=${closure}`,
    `env:commit=${current}`, 'env:seconds=9', 'env:success=false', `via:${gone.device}`])
    + line(['measure:gate-conflict-answer@1', `env:key=${conflictKey('red', gone)}`, 'env:outcome=green', `env:closure=${closure}`, `env:commit=${current}`, 'env:runId=r']));
  const said = push();
  assert.deepEqual([said.reused, said.gateRuns, said.words, said.live], [false, 1, [], []], said.output);
  assert.match(said.output, /not reused: a red under this closure is answered for this device's own green alone/);
});

test('a roster that changes after the records were read lets no green in by the live rule', t => {
  const { push, root } = liveFixture(t), folder = resolve(root, '.eprfs/status/participants');
  mkdirSync(folder, { recursive: true });
  let rows = 0;
  const change = when => ({ onSpawn: (_command, args) => { if (args[1] === when || args[2] === when) writeFileSync(resolve(folder, 'a.jsonl'), `${rows += 1}\n`); } });
  assert.deepEqual(push().words, ['admitted']);
  for (const when of ['verdicts', 'admit-verdict']) {
    const moved = push(change(when));
    assert.deepEqual([moved.reused, moved.gateRuns, moved.words], [false, 1, []], `${when}: ${moved.output}`);
    assert.match(moved.output, /not reused: its basis is not in the push record \(the roster changed after the records were read/);
  }
  // Today's rule does not rest on it.
  assert.equal(push({ changed: DOCS, ...change('verdicts') }).reused, true);
});

test('an admission that cannot be read is a failed read also when epr ended well', t => {
  const { push } = liveFixture(t);
  for (const stdout of ['', 'x', '{}']) {
    const said = push({ answer: (_command, args) => (args[2] === 'admit-verdict' ? { status: 0, stdout, stderr: '' } : null) });
    assert.deepEqual([said.reused, said.words], [false, ['unread']], said.output);
  }
  const late = Object.assign(new Error('late'), { code: 'ETIMEDOUT' });
  const cut = push({ answer: (_command, args) => (args[2] === 'admit-verdict' ? { status: null, signal: 'SIGKILL', stdout: '', stderr: '', error: late } : null) });
  assert.deepEqual([cut.reused, cut.words], [false, ['asked']], cut.output);
});

test('a gate says what is open against a reuse of its own project, and only when that is switched on', t => {
  const { run, root } = gradeFixture(t);
  mkdirSync(resolve(root, '.git/landing'), { recursive: true });
  const conflict = project => ({ key: '4'.repeat(64), word: 'contradicted', kind: 'red', project, closure: '1'.repeat(64), device: null, commit: 'c'.repeat(40), owed: true });
  writeFileSync(resolve(root, '.git/landing/late-news.json'),
    JSON.stringify({ v: 1, closed: {}, conflicts: [conflict('fixture'), conflict('other')], reds: [], unsaid: [], said: [], roster: null }));
  const scene = { grade: 'off', evidence: 'reuse', siblings: [{ success: true }] };
  const news = run({ ...scene, env: { GATE_CONFLICTS: 'shadow' } }), off = run(scene);
  assert.deepEqual(news.output.match(/^\[late-news\] .*?:/gm), ['[late-news] fixture:']);
  assert.doesNotMatch(off.output, /late-news/);
  assert.deepEqual([news.status, news.reused], [off.status, off.reused]);
});

test('the decision about a commit is the one that a gate makes there, and it runs and records nothing', t => {
  const { run, root, current } = gradeFixture(t);
  writeFileSync(resolve(root, 'build-manifest.json'), JSON.stringify({ pipeline: 'fixture-pipeline', steps: { build: { depends: [], inputs: { sources: ['fixture/**'] } } },
    gate: { projects: { fixture: { dir: 'fixture', steps: ['build'], run: { kind: 'just', recipe: 'gate' } } } } }));
  const keyOf = calls => calls.map(({ args }) => args[args.indexOf('--inputs-hash') + 1]).find(value => /^[0-9a-f]{64}$/.test(value));
  for (const [scene, reuse] of [[{ siblings: [{ success: true }] }, true], [{ local: [{ success: true }] }, true], [{}, false],
    [{ siblings: [{ success: true }, { success: false }] }, false]]) {
    const gate = run({ grade: 'off', evidence: 'reuse', ...scene });
    assert.equal(gate.reused, reuse);
    const asked = run({ ...scene, ask: ({ calls, ...options }) => ({ calls, at: decisionAt('fixture', current, options) }) });
    assert.deepEqual(asked.at, { key: keyOf(gate.calls), reuse });
    assert.equal(asked.calls.some(({ command, args }) => command === 'bash' || args.includes('put') || args[1] === 'note'), false);
  }
  writeFileSync(resolve(root, 'genesis/agentic/pool-policy.json'), JSON.stringify({ gate_reuse: { projects: [] } }));
  assert.equal(run({ local: [{ success: true }], ask: options => decisionAt('fixture', current, options) }).reuse, false, 'a gate that is not enrolled reuses nothing');
  assert.equal(run({ ask: options => decisionAt('none', current, options) }), null);
});

/** A gate with a flow log and the state of late news, for GATE_CONFLICTS. epr's notes go into that log. */
function conflictFixture(t, made) {
  const fx = gradeFixture(t, made), { root, current } = fx;
  writeFileSync(resolve(root, 'build-manifest.json'), JSON.stringify({ pipeline: 'fixture-pipeline', steps: { build: { depends: [], inputs: { sources: ['fixture/**'] } } },
    gate: { projects: { fixture: { dir: 'fixture', steps: ['build'], run: { kind: 'just', recipe: 'gate' } } } } }));
  const log = resolve(root, '.eprfs/status/flows.jsonl'), state = resolve(root, '.git/landing/late-news.json');
  for (const path of [log, state]) mkdirSync(dirname(path), { recursive: true });
  const append = slots => appendFileSync(log, `${JSON.stringify({ cid: 'bafyrow', record: { classifiedAs: ['run:observation', '.', ...slots] } })}\n`);
  const know = more => writeFileSync(state, JSON.stringify({ v: 1, closed: {}, conflicts: [], reds: [], unsaid: [], said: [], roster: null, ...more }));
  const forget = () => { writeFileSync(log, ''); know({}); };
  forget();
  let tried = [];
  // `took` is how long each write of a mark lasts, in ms.
  const push = ({ mode = 'on', refuse = false, took = 0, during = () => {}, env = {}, ...scene } = {}) => {
    tried = [];
    const result = fx.run({
      grade: 'off', evidence: 'reuse', acceptEvidence: true, ...scene, env: { HOME: root, GATE_CONFLICTS: mode, ...env },
      onSpawn: (command, args, options, pass) => {
        if (command === 'bash') during();
        if (!args.includes('gate-conflict-answer@1')) return;
        tried.push(options.timeout);
        pass(took);
        if (refuse) throw new Error('the log is read-only');
        append(['measure:gate-conflict-answer@1', ...args.flatMap((arg, at) => (arg === '--env' ? [`env:${args[at + 1]}`] : []))]);
      },
    });
    return { ...result, tried, ran: Boolean(result.calls?.some(({ command }) => command === 'bash')) };
  };
  // The answers. A mark that is written before a run is none.
  const written = begun => readConflictLog(log).marks.filter(({ outcome }) => (outcome === 'unknown') === begun).map(({ key, outcome, closure }) => [key, outcome, closure]);
  const marks = () => written(false), opened = () => written(true);
  const mark = (key, outcome, closure) => append(['measure:gate-conflict-answer@1', `env:key=${key}`, `env:outcome=${outcome}`, `env:closure=${closure}`,
    `env:commit=${current}`, 'env:runId=run-1']);
  const { key: X } = push({ ask: options => decisionAt('fixture', current, options) });
  const facts = row => ({ device: 'did:key:z6MkpZRhMwSiblingDeviceKeyOfTheSteward0001', project: 'fixture', closure: X, commit: current, seconds: 9, ...row });
  /** A verdict of the sibling as the flow log holds it. With `says` its note is there too, and says that. */
  const logged = ({ runId = 'one', success = true, says = null, via = 'did:key:z6MkpZRhMwSiblingDeviceKeyOfTheSteward0001' } = {}) => append(['reason:verdict', 'measure:gate-verdict@1', 'env:project=fixture',
    `env:closure=${X}`, `env:commit=${current}`, 'env:seconds=9', `env:success=${success}`, `env:runId=${runId}`,
    ...(says === null ? [] : [`env:buildNote=${Buffer.from(JSON.stringify({ body: { success: says } })).toString('base64url')}`]), `via:${via}`]);
  return { ...fx, X, log, state, know, push, mark, marks, opened, logged, forget, keyOf: (kind, row) => conflictKey(kind, facts(row)) };
}
const SIGNED_RED = { success: true, signedBuildRefused: 'signed-red: the note says red' };
const RED = { success: false };
const OWN = [{ success: true }];
const ELSEWHERE = '9'.repeat(64);

test('a green whose signed note says red stands in after one green run of this very closure', t => {
  const { push, marks, mark, forget, keyOf, X, know, current } = conflictFixture(t), key = keyOf('signed-red', SIGNED_RED);
  for (const local of [[], OWN]) {
    forget();
    const first = push({ siblings: [SIGNED_RED], local });
    assert.deepEqual([first.ran, first.status, marks()], [true, 0, [[key, 'green', X]]]);
    assert.ok(first.output.includes(`not reused: no green run under this closure has answered the conflict; the record is of did:key:z6MkpZRhMwSiblingDeviceKeyOfTheSteward0001 at ${current.slice(0, 9)} (conflict ${key.slice(0, 12)})`), first.output);
    assert.match(first.output, /this green run answers 1 conflict\(s\) with this closure/);
    assert.match(first.output, /WARNING[^\n]*It does not stand in; after a green run of this closure here only this device's own green does/);
    // The run frees this device's own green, and the green of no other device.
    const others = local.length === 0;
    const again = push({ siblings: [SIGNED_RED], local });
    assert.equal(again.ran, others);
    if (others) assert.match(again.output, /not reused: a red under this closure is answered for this device's own green alone/);
    // Whoever relays the row can sign a new note for it.
    assert.equal(push({ siblings: [{ ...SIGNED_RED, signedBuildRefused: 'signed-red: by another key', attestationId: 'bafynew' }], local }).ran, others);
    // Another run of that device is another record.
    assert.equal(push({ siblings: [{ ...SIGNED_RED, seconds: 10 }], local }).ran, true);
  }
  for (const [outcome, closure] of [['superseded', X], ['green', ELSEWHERE]]) {
    forget();
    mark(key, outcome, closure);
    assert.equal(push({ siblings: [SIGNED_RED] }).ran, true, `${outcome} opens nothing here`);
  }
  // Late news ran this closure first.
  forget();
  mark(key, 'green', X);
  assert.equal(push({ siblings: [SIGNED_RED], local: OWN }).ran, false);
  assert.equal(push({ siblings: [SIGNED_RED] }).ran, true);
  know({ conflicts: [{ key, closure: X, project: 'fixture', word: 'contradicted', kind: 'signed-red', device: 'd', commit: current }] });
  assert.equal(push({ siblings: [SIGNED_RED], local: OWN }).ran, false, 'a state that is older than the mark is no news');
});

test('an answered signed red frees no other device\'s green, also when its row is gone', t => {
  const { push, logged, marks } = conflictFixture(t), other = { success: true, device: 'did:key:z6MkOther' };
  logged({ says: false });
  assert.equal(push({ siblings: [SIGNED_RED] }).ran, true);
  assert.deepEqual(marks().map(([, outcome]) => outcome), ['green']);
  for (const siblings of [[other], [SIGNED_RED, other]]) {
    const said = push({ siblings });
    assert.equal(said.ran, true, said.output);
    assert.match(said.output, /not reused: a red under this closure is answered for this device's own green alone/);
  }
  assert.equal(push({ siblings: [other], local: OWN }).ran, false);
});

test('a signed red that only a gate has verified is known to the next push also when the run was killed', t => {
  const { push, logged, marks, opened, forget, keyOf } = conflictFixture(t), key = keyOf('signed-red', SIGNED_RED);
  const killed = { siblings: [SIGNED_RED], local: OWN, during: () => { throw new Error('killed'); } };
  // Its signer is withdrawn since, or epr can no longer verify the note.
  for (const next of [{ siblings: [], local: OWN }, { siblings: [{ success: true, signedBuildRefused: 'unverified: no such key' }] }]) {
    forget();
    logged({ says: false });
    assert.throws(() => push(killed), /killed/);
    assert.throws(() => push(killed), /killed/);
    assert.deepEqual([opened(), marks()], [[[key, 'unknown', null]], []], 'one mark, however often it is killed');
    const after = push(next);
    assert.equal(after.ran, true, after.output);
    assert.match(after.output, /not reused: no green run under this closure has answered the conflict/);
  }
  // A plain red is in the log for everyone, and without `on` no red changes a decision.
  forget();
  push({ siblings: [RED] });
  push({ siblings: [SIGNED_RED], mode: 'shadow' });
  assert.deepEqual(opened(), []);
});

test('a first mark that cannot be written changes nothing about the run, and the gate says it', t => {
  const { push, marks, opened } = conflictFixture(t);
  const said = push({ siblings: [SIGNED_RED], local: OWN, refuse: true });
  assert.deepEqual([said.ran, said.status, said.tried.length, opened(), marks()], [true, 0, 2, [], []]);
  assert.equal(said.output.match(/a signed note that says red is verified and could not be marked before this run \(the log is read-only\)/g)?.length, 1, said.output);
});

test('with recording off, a verified signed red cannot be marked, and the gate says that too', t => {
  const { push, opened } = conflictFixture(t);
  const said = push({ siblings: [SIGNED_RED], local: OWN, env: { GATE_RECORD: 'off' } });
  assert.deepEqual([said.ran, said.status, said.tried, opened()], [true, 0, [], []]);
  assert.equal(said.output.match(/a signed note that says red is verified and could not be marked before this run \(recording is off: GATE_RECORD=off\)/g)?.length, 1, said.output);
  // Nothing is said without `on`, of a plain red, or of one that a mark names already.
  for (const scene of [{ siblings: [SIGNED_RED], mode: 'off' }, { siblings: [SIGNED_RED], mode: 'shadow' }, { siblings: [RED] }]) {
    assert.doesNotMatch(push({ ...scene, env: { GATE_RECORD: 'off' } }).output, /could not be marked/);
  }
  push({ siblings: [SIGNED_RED] });
  assert.doesNotMatch(push({ siblings: [SIGNED_RED], env: { GATE_RECORD: 'off' } }).output, /could not be marked/);
});

test('the marks of one gate before its run have a common limit, and so have its answers', t => {
  const { push, opened, marks } = conflictFixture(t), four = row => [1, 2, 3, 4].map(seconds => ({ ...row, seconds }));
  const plain = push({ siblings: four(RED), took: 25_000 });
  assert.deepEqual([plain.tried, marks().length], [[60_000, 35_000, 10_000], 3]);
  assert.match(plain.output, /this run does not answer the 4 conflict\(s\) with this closure: the time for the answers \(60 s\) is over/);
  const signed = push({ siblings: four(SIGNED_RED), took: 25_000 });
  assert.deepEqual([signed.tried, opened().length], [[60_000, 35_000, 10_000, 60_000, 35_000, 10_000], 3]);
  assert.match(signed.output, /could not be marked before this run \(the time for the answers \(60 s\) is over\)/);
});

test('where epr has verified one of the runs with the same facts, each of them is a conflict', t => {
  const { push, logged } = conflictFixture(t), UNVERIFIED = { success: true, signedBuildRefused: 'unverified: no such key' };
  logged({ runId: 'one', says: false });
  assert.equal(push({ siblings: [UNVERIFIED], local: OWN }).ran, false, 'a claim alone is none');
  assert.equal(push({ siblings: [SIGNED_RED], local: OWN }).ran, true);
  assert.equal(push({ siblings: [SIGNED_RED], local: OWN }).ran, false);
  // The first is no longer verified and a second one is: the count of the verified stays one.
  logged({ runId: 'two', says: false });
  assert.equal(push({ siblings: [UNVERIFIED, SIGNED_RED], local: OWN }).ran, true);
  assert.equal(push({ siblings: [UNVERIFIED, SIGNED_RED], local: OWN }).ran, false);
});

test('a closure that a red run closed is reused on no green until it has run green', t => {
  const { push, marks, mark, know, X, keyOf, log, state } = conflictFixture(t), key = keyOf('red', RED), green = { siblings: [{ success: true }] };
  for (const known of [() => know({ closed: { [ELSEWHERE]: [key] } }), () => know({ closed: { [X]: [key] } }), () => know({ closed: null }), () => writeFileSync(state, '{'), () => rmSync(state)]) {
    writeFileSync(log, '');
    mark(key, 'red', X);
    known();
    const first = push(green);
    assert.equal(first.ran, true);
    assert.match(first.output, /not reused: the last mark of a conflict under this closure is red or malformed[^\n]*\(conflict [0-9a-f]{12}\)/);
    assert.deepEqual(marks().at(-1), [key, 'green', X]);
    assert.equal(push(green).ran, false);
  }
  know({ closed: { [X]: [key] } });
  writeFileSync(log, '{"cut');
  const unread = push(green);
  assert.equal(unread.ran, true);
  assert.match(unread.output, /not reused: the marks could not be read \(line 1/);
});

test('a red that the sibling read does not return speaks against each green until a run has answered it', t => {
  const { push, marks, log, know, forget, X, keyOf, current } = conflictFixture(t);
  const row = (device, more = []) => `${JSON.stringify({ cid: 'bafyred', record: { classifiedAs: ['run:observation', '.', 'reason:verdict', 'measure:gate-verdict@1',
    'env:project=fixture', `env:closure=${X}`, `env:commit=${current}`, 'env:success=false', 'env:seconds=9', ...(device ? [`via:${device}`] : []), ...more] } })}\n`;
  const gone = 'did:key:z6MkWithdrawn';
  const known = {
    'of this device itself': [() => appendFileSync(log, row(null)), keyOf('red', { ...RED, device: null })],
    'of a device that is withdrawn since': [() => appendFileSync(log, row(gone)), keyOf('red', { ...RED, device: gone })],
    'only in the state': [() => know({ conflicts: [{ key: keyOf('red', RED), closure: X, project: 'fixture', word: 'contradicted', kind: 'red', device: 'd', commit: current }] }), keyOf('red', RED)],
  };
  for (const [name, [learn, key]] of Object.entries(known)) {
    for (const green of [{ siblings: [{ success: true }] }, { local: OWN }]) {
      forget();
      assert.equal(push(green).ran, false, name);
      learn();
      const first = push(green);
      assert.equal(first.ran, true, `${name}: ${first.output}`);
      assert.match(first.output, new RegExp(`not reused: no green run under this closure has answered the conflict.*\\(conflict ${key.slice(0, 12)}\\)`));
      assert.deepEqual(marks(), [[key, 'green', X]], name);
      // For its own green, and for no other device's.
      assert.equal(push({ local: OWN }).ran, false, `${name}, answered`);
      assert.equal(push({ siblings: [{ success: true }] }).ran, true, `${name}, answered`);
    }
  }
});

test('a late run that closes the closure while a push asks for its green is seen', t => {
  const { push, mark, keyOf, X } = conflictFixture(t);
  // The question of the row's admission comes after every read of the rows.
  const ran = meanwhile => push({ siblings: [{ success: true }], env: { GATE_CARRY_ADMIT: 'on' }, answer: (_command, args) => {
    if (args[2] !== 'admit-verdict') return null;
    meanwhile();
    return { status: 0, stdout: JSON.stringify({ admit: true, reason: 'steward-device' }), stderr: '' };
  } }).ran;
  assert.equal(ran(() => {}), false);
  assert.equal(ran(() => mark(keyOf('red', RED), 'red', X)), true);
});

test('a sibling read that failed keeps every green out with GATE_CONFLICTS=on, and only there', t => {
  const { push } = conflictFixture(t);
  for (const said of [{ status: 2, stdout: '', stderr: 'no' }, { status: null, stdout: '', stderr: '', error: Object.assign(new Error('late'), { code: 'ETIMEDOUT' }) }]) {
    const scene = { local: OWN, answer: (_command, args) => (args[0] === 'peer' && args[1] === 'verdicts' ? said : null) };
    assert.equal(push({ ...scene, mode: 'off' }).ran, false);
    const shadow = push({ ...scene, mode: 'shadow' });
    assert.deepEqual([shadow.ran, /GATE_CONFLICTS=shadow: the gate would run: sibling verdicts could not be read/.test(shadow.output)], [false, true], shadow.output);
    const on = push(scene);
    assert.equal(on.ran, true, on.output);
    assert.match(on.output, /not reused: sibling verdicts could not be read \(/);
  }
});

test('a withdrawn green whose late run was red is not reused, though no sibling row raises that conflict', t => {
  const { push, mark, know, X, keyOf, current } = conflictFixture(t), key = keyOf('withdrawn', { success: true });
  mark(key, 'red', X);
  know({ conflicts: [{ key, closure: X, project: 'fixture', word: 'basis withdrawn', kind: 'withdrawn', device: 'd', commit: current }] });
  const { ran, output } = push({ siblings: [{ success: true }] });
  assert.equal(ran, true, output);
  assert.match(output, /not reused: the last mark of a conflict under this closure is red or malformed/);
});

test('a green run whose native source closure changed meanwhile answers no conflict, and a red one does', t => {
  const { push, marks, forget, root, keyOf, X } = conflictFixture(t, { cargo: { workspace: 'elohim/eprfs', env: { RUSTUP_TOOLCHAIN: '1' } } });
  const manifest = readFileSync(resolve(root, 'build-manifest.json'), 'utf8'), head = 'a'.repeat(40);
  const closure = letter => ({ clean: true, status: '', closureCid: `bafkr4i${letter.repeat(52)}`, closure: [{ path: 'x' }], head });
  const answers = (after, gated = false) => (command, args) => {
    gated ||= String(args[0]).endsWith('/run-local-gate.sh');
    const ok = stdout => ({ status: 0, stdout, stderr: '' });
    if (args[0] === 'bin' && args[1] === 'source-state') return ok(JSON.stringify(closure(gated ? after : 'a')));
    if (command === 'git' && args[0] === 'show' && args[1].endsWith(':build-manifest.json')) return ok(manifest);
    return command === 'git' && args[0] === 'rev-parse' && args[1] === `${head}^{commit}` ? ok(`${head}\n`) : null;
  };
  for (const [after, gateExit, outcome] of [['a', 0, 'green'], ['b', 0, null], ['b', 1, 'red']]) {
    forget();
    const { output, ran } = push({ siblings: [SIGNED_RED], answer: answers(after), gateExit: args => (args[0].endsWith('/run-local-gate.sh') ? gateExit : 0) });
    assert.equal(ran, true, output);
    assert.deepEqual(marks().map(([, said]) => said), outcome ? [outcome] : [], output);
    if (!outcome) assert.match(output, /this run does not answer the 1 conflict\(s\) with this closure: source closure dirty, changed/);
  }
});

test('a sampled green is recordable only of the closure that it began with', t => {
  const { push, root } = conflictFixture(t, { cargo: { workspace: 'elohim/eprfs', env: { RUSTUP_TOOLCHAIN: '1' } } });
  const manifest = readFileSync(resolve(root, 'build-manifest.json'), 'utf8'), head = 'a'.repeat(40), out = resolve(root, 'sample');
  const answers = (after, dirt = '', gated = false) => (command, args) => {
    gated ||= String(args[0]).endsWith('/run-local-gate.sh');
    const ok = stdout => ({ status: 0, stdout, stderr: '' });
    if (args[0] === 'bin' && args[1] === 'source-state') return ok(JSON.stringify({ clean: true, status: '', closureCid: `bafkr4i${(gated ? after : 'a').repeat(52)}`, closure: [{ path: 'x' }], head }));
    if (command === 'git' && args[0] === 'show' && args[1].endsWith(':build-manifest.json')) return ok(manifest);
    if (command === 'git' && args[0] === 'status' && gated) return ok(dirt);
    return command === 'git' && args[0] === 'rev-parse' && args[1] === `${head}^{commit}` ? ok(`${head}\n`) : null;
  };
  for (const [after, dirt, recordable, why] of [['a', '', true, null], ['b', '', false, /source closure dirty, changed/], ['a', ' M fixture/justfile\n', false, /changed during the run/]]) {
    rmSync(out, { force: true });
    push({ mode: 'off', evidence: 'off', env: { GATE_SAMPLE_RESULT: out }, answer: answers(after, dirt), gateExit: () => 0 });
    const said = JSON.parse(readFileSync(out, 'utf8'));
    assert.deepEqual([said.executed, said.status, said.recordable], [true, 0, recordable], JSON.stringify(said));
    if (why) assert.match(said.reason, why);
    assert.equal(said.moved, said.reason, 'the hook reads it there');
  }
  // A gate without a key says so too, of the whole tree.
  const plain = conflictFixture(t), blind = { mode: 'off', evidence: 'off', env: { GATE_SAMPLE_RESULT: out, BRIT_BIN: '/nonexistent' }, gateExit: () => 0 };
  for (const [after, dirt, moved] of [[head, '', null], ['c'.repeat(40), '', /^HEAD is ccccccccc, not the gated commit/], [head, ' M docs/other.md\n', /^1 path\(s\) are not as in the commit, first docs\/other\.md/]]) {
    rmSync(out, { force: true });
    plain.push({ ...blind, afterRun: { head: after, status: dirt } });
    const said = JSON.parse(readFileSync(out, 'utf8'));
    assert.deepEqual([said.closure, said.recordable], [null, false], JSON.stringify(said));
    if (moved) assert.match(said.moved, moved); else assert.equal(said.moved, null);
    assert.equal(said.unclean, dirt !== '', 'only files that are not in the commit can be committed or removed');
  }
});

test('a red says too whether it was of the bytes of its commit, when it is asked for its result', t => {
  const fx = conflictFixture(t), head = 'a'.repeat(40), out = resolve(fx.root, 'sample');
  const red = ({ env = {}, ...scene }) => {
    rmSync(out, { force: true });
    const ran = fx.push({ mode: 'off', evidence: 'off', env: { GATE_SAMPLE_RESULT: out, ...env }, gateExit: () => 1, ...scene });
    assert.equal(ran.status, 1);
    return JSON.parse(readFileSync(out, 'utf8'));
  };
  for (const env of [{}, { BRIT_BIN: '/nonexistent' }]) {
    const same = red({ env });
    assert.deepEqual([same.status, same.moved, same.unclean], [1, null, false], JSON.stringify(same));
    const moved = red({ env, afterRun: { head: 'c'.repeat(40), status: '' } });
    assert.deepEqual([moved.commit, moved.status, moved.recordable], [head, 1, false]);
    assert.match(moved.moved, /^HEAD is ccccccccc, not the gated commit/);
  }
});

test('a tree that was not clean before the run is said to be so', t => {
  const fx = conflictFixture(t), out = resolve(fx.root, 'sample');
  fx.push({ mode: 'off', evidence: 'off', env: { GATE_SAMPLE_RESULT: out }, gateExit: () => 0,
    answer: (command, args) => (command === 'git' && args[0] === 'status' ? { status: 0, stdout: ' M fixture/justfile\n', stderr: '' } : null) });
  const said = JSON.parse(readFileSync(out, 'utf8'));
  assert.deepEqual([said.moved, said.unclean], ['the working tree was not clean before the run', true]);
});

test('a red run closes the closure, and an earlier green that the store keeps does not open it', t => {
  const { push, marks, keyOf, X } = conflictFixture(t), scene = { siblings: [SIGNED_RED], local: OWN };
  assert.equal(push({ ...scene, gateExit: 1 }).status, 1);
  assert.deepEqual(marks(), [[keyOf('signed-red', SIGNED_RED), 'red', X]]);
  assert.equal(push({ ...scene, gateExit: 1 }).ran, true);
  assert.equal(push(scene).ran, true);
  assert.equal(push(scene).ran, false);
});

test('a run answers only what was known before it, and only over the bytes of its commit', t => {
  const { push, marks, forget, know, keyOf, X, current } = conflictFixture(t), key = keyOf('signed-red', SIGNED_RED);
  const late = keyOf('red', RED), gone = keyOf('withdrawn', { success: true });
  const conflict = (own, kind, closure = X) => ({ key: own, closure, project: 'fixture', word: 'contradicted', kind, device: 'd', commit: current });
  push({ siblings: [SIGNED_RED], during: () => know({ closed: { [X]: [late] }, conflicts: [conflict(late, 'red')] }) });
  assert.deepEqual(marks(), [[key, 'green', X]]);
  forget();
  know({ conflicts: [conflict(gone, 'withdrawn'), conflict(late, 'red', ELSEWHERE)] });
  push();
  assert.deepEqual(marks(), [[gone, 'green', X]], 'what late news still owes for this closure is answered too');
  for (const afterRun of [{ head: 'c'.repeat(40) }, { status: ' M fixture/justfile\0' }]) {
    forget();
    const { status, output } = push({ siblings: [SIGNED_RED], afterRun });
    assert.deepEqual([status, marks()], [0, []]);
    assert.match(output, /this run does not answer the 1 conflict\(s\) with this closure: (HEAD is|1 declared input path)/);
  }
  const refused = push({ siblings: [SIGNED_RED, RED], refuse: true });
  assert.deepEqual([refused.status, refused.tried.length, marks()], [0, 1, []]);
  assert.equal(refused.output.match(/does not answer the 2 conflict\(s\) with this closure: the log is read-only/g)?.length, 1, refused.output);
  assert.equal(push({ siblings: [SIGNED_RED] }).ran, true);
});

test('an answered red lets only this device\'s own green stand in, and only with GATE_CONFLICTS=on', t => {
  const { push, marks, forget, mark, keyOf, X } = conflictFixture(t), key = keyOf('red', RED);
  for (const mode of ['off', 'shadow']) {
    mark(key, 'green', X);
    const said = push({ mode, siblings: [RED], local: OWN });
    assert.equal(said.ran, true);
    assert.match(said.output, /not reused: sibling verdict is red/);
    assert.equal(marks().length, 1, 'it writes no answer');
    forget();
  }
  const unanswered = push({ siblings: [RED], local: OWN });
  assert.equal(unanswered.ran, true);
  assert.match(unanswered.output, /not reused: sibling verdict is red/);
  assert.doesNotMatch(unanswered.output, /may stand in/);
  assert.deepEqual(marks(), [[key, 'green', X]]);
  const own = push({ siblings: [RED, { success: true }], local: OWN });
  assert.equal(own.ran, false);
  assert.match(own.output, /1 sibling red\(s\) for this closure, last did:key:z6Mkp[^\n]*its own green may stand in/);
  assert.doesNotMatch(own.output, /independence: sibling/);
  const other = push({ siblings: [RED, { success: true }] });
  assert.equal(other.ran, true);
  assert.match(other.output, /not reused: sibling verdict is red/);
  assert.equal(push({ siblings: [RED], local: [{ success: false }] }).ran, true, 'its own red is no green');
  assert.equal(push({ siblings: [RED, { ...RED, seconds: 12 }], local: OWN }).ran, true, 'a new red is a new conflict');
  forget();
  mark(key, 'green', X);
  assert.equal(push({ siblings: [RED, SIGNED_RED], local: OWN }).ran, true, 'the other conflict is open');
  assert.equal(push({ siblings: [RED, SIGNED_RED], local: OWN }).ran, false);
});

test('GATE_CONFLICTS=shadow says what would run and changes nothing, and off reads and says nothing', t => {
  const { push, marks, mark, know, keyOf, X } = conflictFixture(t), scene = { siblings: [SIGNED_RED] }, late = keyOf('red', RED);
  // The first run fills the caches of this process.
  const [, plain] = [0, 1].map(() => push({ ...scene, env: { GATE_CONFLICTS: undefined } }));
  mark(late, 'red', X);
  know({ closed: { [X]: [late] } });
  const off = push({ ...scene, mode: 'off' });
  assert.deepEqual([off.output, off.calls, off.status, off.ran], [plain.output, plain.calls, 0, false]);
  assert.match(off.output, /The reuse decision does not read this; treat this green as unproven/);
  const shadow = push({ ...scene, mode: 'shadow' });
  assert.deepEqual([shadow.ran, shadow.status, marks().length], [false, 0, 1]);
  assert.match(shadow.output, /GATE_CONFLICTS=shadow: the gate would run: /);
  assert.equal(shadow.output.replace(/^\[gate\] fixture evidence: GATE_CONFLICTS=shadow[^\n]*\n/m, ''), plain.output);
});

test('the decision about a commit reads the conflicts too', t => {
  const { push, current, mark, keyOf, X } = conflictFixture(t);
  const reuses = (mode, local = []) => push({ mode, siblings: [SIGNED_RED], local, ask: options => decisionAt('fixture', current, options) }).reuse;
  assert.deepEqual([reuses('off'), reuses('on')], [true, false]);
  mark(keyOf('signed-red', SIGNED_RED), 'green', X);
  assert.deepEqual([reuses('on'), reuses('on', OWN)], [false, true]);
});
