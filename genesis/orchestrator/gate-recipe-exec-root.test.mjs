// X2: the committed half of a carried run's execution-root check, and the native and bridge gate
// bindings, over the real bootstrap (gate-recipe-fixtures.mjs execRootFixture).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { execRootExpectation, governanceChangeAt } from './gate-evidence.mjs';
import { join } from 'node:path';
import { gateMachineryInventoryAt, recipeProgramInventoryAt } from './gate-recipe-key.mjs';
import { skip, env, git, commitFiles, execRootFixture } from './gate-recipe-fixtures.mjs';

// ---------------------------------------------------------------- X2: the carrier's execution root

const DNA_DIR = 'elohim/holochain/dna/elohim/zomes/content_store_integrity/src/';

test('X2 the reader returns the schema-dna lookup inventory its paths, inputs and digest leave out', { skip }, t => {
  const { root, base } = execRootFixture(t);
  const project = { name: 'schema-dna', dir: '.', steps: ['schema-dna'], run: { kind: 'root-just', recipe: '_gate-schema-dna' } };
  const read = recipeProgramInventoryAt(root, base, '_gate-schema-dna', { env, project });
  assert.match(read.digest, /^[a-f0-9]{64}$/, JSON.stringify(read.unresolved));
  assert.deepEqual(read.paths, ['elohim/holochain/dna/build-manifest.json', 'elohim/sdk/schemas/scripts/check-dna.mjs', 'package.json']);
  const { selectors, targets, listings } = read.lookupInventory;
  const blob = path => git(root, ['rev-parse', `${base}:${path}`]);
  for (const path of [DNA_DIR + 'generated_enums.rs', DNA_DIR + 'generated_attestation_kinds.rs', 'elohim/sdk/domains/lamad/manifest.json']) {
    assert.deepEqual(selectors.find(row => row.path === path), { path, mode: '100644', oid: blob(path), lookup: 'schema-dna selector' });
  }
  assert.ok(selectors.some(row => row.path.startsWith('elohim/sdk/schemas/v1/enums/')));
  const mirror = targets.find(row => row.path === DNA_DIR + 'lib.rs');
  assert.equal(mirror.oid, blob(DNA_DIR + 'lib.rs'));
  assert.ok(mirror.lookup.length && mirror.lookup.every(by => by.endsWith('#_dnaMirror.file')));
  assert.deepEqual(listings.map(({ path, suffix }) => [path, suffix]), [['elohim/sdk/schemas/v1/enums', '.schema.json']]);
  assert.ok(!read.inputs.some(([path]) => path === DNA_DIR + 'lib.rs'), 'data stays out of the machinery inputs');
  const combined = gateMachineryInventoryAt(root, base, '_gate-schema-dna', { env, project });
  assert.deepEqual(combined.lookupInventory, read.lookupInventory);
});

test('X2 a clean inventoried candidate gets E\'s machinery rows and its own lookup reads to check on disk', { skip }, t => {
  const { root, base: E } = execRootFixture(t);
  git(root, ['switch', '-qc', 'candidate']);
  const enumFile = readdirSync(join(root, 'elohim/sdk/schemas/v1/enums')).find(name => name.endsWith('.schema.json'));
  const candidate = commitFiles(root, { [DNA_DIR + 'lib.rs']: 'candidate Rust data\n' }, 'candidate data only');
  const answer = execRootExpectation({ root, execRoot: E, commit: candidate, project: 'schema-dna', env });
  assert.equal(answer.ok, true, answer.why);
  assert.equal(answer.execRoot, E);
  assert.equal(answer.mergeBase, E);
  assert.deepEqual(answer.candidate.rows, answer.trusted.rows, 'both checkouts are held to E\'s machinery');
  assert.ok(answer.trusted.rows.some(([path, mode]) => path === 'elohim/brit' && mode === '160000'));
  assert.ok(answer.trusted.rows.some(([path]) => path === 'elohim/sdk/schemas/scripts/check-dna.mjs'));
  const lib = role => answer[role].targets.find(row => row.path === DNA_DIR + 'lib.rs');
  assert.equal(lib('trusted').oid, git(root, ['rev-parse', `${E}:${DNA_DIR}lib.rs`]));
  assert.equal(lib('candidate').oid, git(root, ['rev-parse', `${candidate}:${DNA_DIR}lib.rs`]));
  assert.ok(answer.candidate.listings[0].names.includes(enumFile));
  assert.deepEqual(answer.trusted.lookups.node.packages.map(pkg => pkg.name), ['picomatch', 'yaml']);
  assert.ok(answer.trusted.lookups.python.roots.includes('.'));
  assert.equal(answer.trusted.lookups.ark.familyOverride, '.family');
  // H6: the cargo lookup travels with the expectation; schema-dna runs no cargo, so no cwd.
  assert.deepEqual(answer.trusted.lookups.cargo, {
    cwds: [], configNames: ['.cargo/config', '.cargo/config.toml'],
    toolchainNames: ['rust-toolchain', 'rust-toolchain.toml'], audited: ['.cargo/config.toml'],
  });
  assert.deepEqual(answer.candidate.lookups.cargo, answer.trusted.lookups.cargo);
});

test('X2 review: each checkout is held to its own commit\'s recipe file and to the committed manifests a registry walk reads', { skip }, t => {
  const { root, base: E } = execRootFixture(t);
  git(root, ['switch', '-qc', 'candidate']);
  const candidate = commitFiles(root, { [DNA_DIR + 'lib.rs']: 'candidate Rust data\n' }, 'candidate data');
  const answer = execRootExpectation({ root, execRoot: E, commit: candidate, project: 'schema-dna', env });
  assert.equal(answer.ok, true, answer.why);
  const recipe = role => answer[role].recipeFiles;
  assert.deepEqual(recipe('trusted'), [{ path: 'justfile', mode: '100644', oid: git(root, ['rev-parse', `${E}:justfile`]), lookup: 'gate recipe file' }]);
  assert.deepEqual(recipe('candidate'), [{ path: 'justfile', mode: '100644', oid: git(root, ['rev-parse', `${candidate}:justfile`]), lookup: 'gate recipe file' }]);
  assert.ok(!answer.trusted.rows.some(([path]) => path === 'justfile'), 'the recipe file stays out of the machinery rows');
  const committed = id => git(root, ['ls-tree', '-r', '--name-only', id]).split('\n')
    .filter(path => path.split('/').at(-1) === 'build-manifest.json' && !path.startsWith('local-dev/')).sort();
  assert.deepEqual(answer.trusted.manifests.map(row => row.path), committed(E));
  assert.deepEqual(answer.candidate.manifests.map(row => row.path), committed(candidate));
  assert.ok(answer.candidate.manifests.length > 0);
  assert.ok(!answer.candidate.manifests.some(row => row.path.startsWith('local-dev/') || row.path.startsWith('elohim/brit/')),
    'an unchecked-out module pin holds no manifest the walk reads');
  for (const row of answer.candidate.manifests) assert.equal(row.oid, git(root, ['rev-parse', `${candidate}:${row.path}`]));
  assert.deepEqual(answer.candidate.manifestSkips, ['.claude', '.git', '.superpowers', '.worktrees', 'local-dev', 'node_modules']);
  // The new fields never enter a key: the reader's digests are what they were.
  const project = { name: 'schema-dna', dir: '.', steps: ['schema-dna'], run: { kind: 'root-just', recipe: '_gate-schema-dna' } };
  const read = recipeProgramInventoryAt(root, E, '_gate-schema-dna', { env, project });
  const { recipeFiles, ...rest } = read.lookupInventory;
  assert.deepEqual(Object.keys(rest).sort(), ['listings', 'selectors', 'targets']);
  assert.equal(recipeFiles.length, 1);
  assert.ok(!read.inputs.some(([path]) => path === 'justfile'));
});

test('X2 a candidate whose covered machinery differs from E is refused before any recipe runs', { skip }, t => {
  const { root, base: older } = execRootFixture(t);
  const E = commitFiles(root, { '.ci-ignore': readFileSync(join(root, '.ci-ignore'), 'utf8') + 'newer/**\n' }, 'newer machinery on dev');
  git(root, ['switch', '-qc', 'candidate', older]);
  const candidate = commitFiles(root, { [DNA_DIR + 'lib.rs']: 'candidate Rust data\n' }, 'based on the older dev');
  assert.equal(governanceChangeAt({ root, base: older, head: candidate, env, spawn: spawnSync,
    project: { dir: '.', run: { kind: 'root-just', recipe: '_gate-schema-dna' } } }).changed, false,
  'the ordinary merge-base decline would let it through');
  const answer = execRootExpectation({ root, execRoot: E, commit: candidate, project: 'schema-dna', env });
  assert.equal(answer.ok, false);
  assert.match(answer.why, /governance-class change: \.ci-ignore/);
  git(root, ['switch', '-qc', 'runner-edit', E]);
  const edited = commitFiles(root, { 'genesis/orchestrator/gate-runner.mjs':
    readFileSync(join(root, 'genesis/orchestrator/gate-runner.mjs'), 'utf8') + '\n// edited\n' }, 'runner edit');
  assert.match(execRootExpectation({ root, execRoot: E, commit: edited, project: 'schema-dna', env }).why,
    /governance-class change: genesis\/orchestrator\/gate-runner\.mjs/);
});

test('X2 a candidate matching E but differing from its own merge base still declines', { skip }, t => {
  const { root, base } = execRootFixture(t);
  const ignore = readFileSync(join(root, '.ci-ignore'), 'utf8') + 'newer/**\n';
  const E = commitFiles(root, { '.ci-ignore': ignore }, 'newer machinery on dev');
  git(root, ['switch', '-qc', 'mimic', base]);
  commitFiles(root, { [DNA_DIR + 'lib.rs']: 'sibling history\n' }, 'candidate-only history');
  const mimic = commitFiles(root, { '.ci-ignore': ignore }, 'the same machinery edit as E');
  const project = { dir: '.', run: { kind: 'root-just', recipe: '_gate-schema-dna' } };
  assert.equal(governanceChangeAt({ root, base: E, head: mimic, env, spawn: spawnSync, project }).changed, false,
    'against E alone the candidate reads equal');
  const answer = execRootExpectation({ root, execRoot: E, commit: mimic, project: 'schema-dna', env });
  assert.equal(answer.ok, false);
  assert.match(answer.why, /governance-class change: \.ci-ignore/);
  assert.deepEqual(answer.paths, ['.ci-ignore']);
});

test('W5 residual: a just-kind gate is held to the root justfile its launch reads, by commit and on disk', { skip }, t => {
  // The carried launch is `just gate <project>` in the candidate checkout, so the ROOT justfile is
  // read for every gate, not only for root-just projects. Declare schema-dna as a just-kind project
  // whose own recipe is a builtin (a complete project-local inventory), then move only the root
  // justfile.
  const { root, base } = execRootFixture(t);
  const manifestPath = 'elohim/holochain/dna/build-manifest.json';
  const manifest = JSON.parse(readFileSync(join(root, manifestPath), 'utf8'));
  manifest.gate.projects['schema-dna'] = { ...manifest.gate.projects['schema-dna'], dir: 'elohim/sdk/schemas',
    run: { kind: 'just', recipe: '_gate-schema-dna' } };
  const E = commitFiles(root, {
    [manifestPath]: JSON.stringify(manifest, null, 2) + '\n',
    'elohim/sdk/schemas/justfile': "_gate-schema-dna:\n    echo checked\n",
  }, 'schema-dna as a just-kind project');
  const atE = execRootExpectation({ root, execRoot: E, commit: E, project: 'schema-dna', env });
  assert.equal(atE.ok, true, atE.why);
  const rootRow = (answer, role) => answer[role].recipeFiles.find(row => row.path === 'justfile');
  // Disk vs commit: each checkout's root justfile is described by its own commit's blob, so the
  // watcher's start and end checks hold the bytes the launch reads.
  git(root, ['switch', '-qc', 'root-edit', E]);
  const unrelated = commitFiles(root, { justfile: readFileSync(join(root, 'justfile'), 'utf8') + '\nhello:\n    echo hello\n' },
    'a root recipe no gate reaches');
  const answer = execRootExpectation({ root, execRoot: E, commit: unrelated, project: 'schema-dna', env });
  assert.equal(answer.ok, true, answer.why);
  assert.deepEqual(answer.trusted.recipeFiles.map(row => row.path), ['elohim/sdk/schemas/justfile', 'justfile']);
  assert.deepEqual(rootRow(answer, 'trusted'), { path: 'justfile', mode: '100644', oid: git(root, ['rev-parse', `${E}:justfile`]), lookup: 'gate launch recipe file' });
  assert.deepEqual(rootRow(answer, 'candidate'), { path: 'justfile', mode: '100644', oid: git(root, ['rev-parse', `${unrelated}:justfile`]), lookup: 'gate launch recipe file' });
  // Commit vs E: a candidate that changes the root `gate` recipe the launch runs is refused.
  git(root, ['switch', '-qc', 'gate-edit', E]);
  const text = readFileSync(join(root, 'justfile'), 'utf8');
  const edited = commitFiles(root, { justfile: text.replace(/^(gate [^\n]*:\n    #!\/usr\/bin\/env bash\n)/m, '$1    echo carried\n') },
    'the root gate recipe edited');
  assert.notEqual(git(root, ['rev-parse', `${edited}:justfile`]), git(root, ['rev-parse', `${E}:justfile`]));
  const refused = execRootExpectation({ root, execRoot: E, commit: edited, project: 'schema-dna', env });
  assert.equal(refused.ok, false);
  assert.match(refused.why, /justfile recipe gate|gate recipe|governance/);
});

test('X2 an unresolved lookup or an incomplete gate inventory never yields an execution-root expectation', { skip }, t => {
  const { root, base: E } = execRootFixture(t);
  const override = execRootExpectation({ root, execRoot: E, commit: E, project: 'schema-dna', env: { ...env, NODE_OPTIONS: '--import=./x.mjs' } });
  assert.equal(override.ok, false);
  assert.match(override.why, /execution-root coverage incomplete: bootstrap lookup override: NODE_OPTIONS/);
  const cargo = execRootExpectation({ root, execRoot: E, commit: E, project: 'manifest-hygiene', env });
  assert.equal(cargo.ok, false);
  assert.match(cargo.why, /execution-root coverage incomplete/);
  const ref = 'elohim/sdk/domains/lamad/manifest.json';
  git(root, ['switch', '-qc', 'unreviewed-lookup', E]);
  const bad = commitFiles(root, { [ref]: '{"attestations":{"$ref":"./manifest/unreviewed.json"}}' }, 'unreviewed locator');
  const unresolved = execRootExpectation({ root, execRoot: E, commit: bad, project: 'schema-dna', env });
  assert.equal(unresolved.ok, false);
  assert.match(unresolved.why, /coverage incomplete: unsupported schema-dna \$ref/);
  for (const [execRoot, commit] of [['e'.repeat(40), E], [E, 'HEAD'], [E, '0'.repeat(40)]]) {
    assert.equal(execRootExpectation({ root, execRoot, commit, project: 'schema-dna', env }).ok, false);
  }
});

test('F3b binds each bridge gate to its own workspace, steps, launcher and cargo configuration', { skip }, t => {
  const { root, base } = execRootFixture(t);
  const names = ['browser', 'cargo', 'jenkins', 'k8s', 'workspace'];
  const source = name => readFileSync(join(import.meta.dirname, '../../bridges', name, 'justfile'), 'utf8');
  const fixture = commitFiles(root, Object.fromEntries(names.map(name => ['bridges/' + name + '/justfile', source(name)])), 'bridge gates');
  const read = (name, commit, overrides = {}) => {
    const dir = 'bridges/' + name;
    const manifestPath = dir + '/build-manifest.json';
    const manifest = JSON.parse(git(root, ['show', base + ':' + manifestPath]));
    const key = name + '-bridge';
    const project = { name: key, manifestPath, ...manifest.gate.projects[key], ...overrides };
    return gateMachineryInventoryAt(root, commit, 'gate', { env, file: dir + '/justfile', project });
  };
  for (const name of names) {
    const gate = read(name, fixture);
    assert.match(gate.digest || '', /^[0-9a-f]{64}$/, name + ': ' + gate.unresolved.join('; '));
    assert.deepEqual(gate.cargoCwds, ['bridges/' + name]);
    for (const path of ['gate-steps.sh', 'cargo-lint.mjs']) assert.ok(gate.programs.paths.includes('genesis/orchestrator/' + path));
  }
  assert.equal(read('cargo', fixture, { name: 'jenkins-bridge' }).digest, null);
  const adjusted = commitFiles(root, { 'bridges/jenkins/justfile': source('jenkins').replace('JOBS=2', 'JOBS=3') }, 'changed job cap');
  assert.equal(read('jenkins', adjusted).digest, null);
  const swapped = commitFiles(root, { 'bridges/browser/justfile': source('cargo') }, 'wrong contract');
  assert.equal(read('browser', swapped).digest, null);
  const shadow = commitFiles(root, { 'bridges/k8s/.cargo/config.toml': '[build]\n' }, 'cargo override');
  assert.equal(read('k8s', shadow).digest, null);
  const candidate = commitFiles(root, { 'bridges/jenkins/src/lib.rs': '// source\n' }, 'candidate source');
  const answer = execRootExpectation({ root, execRoot: shadow, commit: candidate, project: 'workspace-bridge', env });
  assert.equal(answer.ok, true, answer.why);
});

test('F3b native steps require the reviewed cwd, helper argv, profile and manifest', { skip }, t => {
  const { root } = execRootFixture(t);
  const readFile = path => readFileSync(join(import.meta.dirname, '../..', path), 'utf8');
  const fixture = commitFiles(root, {
    'elohim/holochain/.cargo/config.toml': readFile('elohim/holochain/.cargo/config.toml'),
    'crates/elohim-blob-store/justfile': readFile('crates/elohim-blob-store/justfile'),
    'elohim/Cargo.toml': '[workspace]\n',
    ...Object.fromEntries(['elohim/placement/justfile', 'elohim/placement/build-manifest.json',
      'elohim/elohim-error/justfile', 'elohim/elohim-settings/justfile', 'elohim/holochain/build-manifest.json']
      .map(path => [path, readFile(path)])),
  }, 'local native gates');
  const read = (name, commit = fixture, overrides = {}) => {
    const manifestPath = ({
      'elohim-compute': 'elohim/elohim-compute', 'elohim-live-session': 'elohim/elohim-live-session',
      'elohim-error': 'elohim/holochain', 'elohim-settings': 'elohim/holochain', 'elohim-placement': 'elohim/placement',
      'elohim-ark': 'elohim/ark', 'hc-dbtool': 'elohim/holochain/tools/hc-dbtool',
    }[name] || 'elohim/epr') + '/build-manifest.json';
    const project = { name, manifestPath, ...JSON.parse(readFile(manifestPath)).gate.projects[name] };
    const file = project.run.kind === 'just' ? project.dir + '/justfile' : 'justfile';
    return gateMachineryInventoryAt(root, commit, project.run.recipe, { env, file, project, ...overrides });
  };
  for (const name of ['elohim-blob-store', 'elohim-compute', 'elohim-epr', 'elohim-live-session',
    'elohim-ark', 'elohim-storage-client', 'consent-grant', 'hc-dbtool', 'elohim-error', 'elohim-settings', 'elohim-placement', 'seam-contracts']) {
    const gate = read(name);
    assert.match(gate.digest || '', /^[0-9a-f]{64}$/, name + ': ' + gate.unresolved.join('; '));
  }
  for (const name of ['elohim-error', 'elohim-settings']) {
    const file = 'elohim/' + name + '/justfile';
    const drift = commitFiles(root, { [file]: readFile(file).replace('    cargo test\n', '    cargo test --lib\n') }, 'child drift');
    assert.equal(read(name, drift).digest, null);
    assert.equal(read(name, fixture, { env: { ...env, JUST_JUSTFILE: '/other' } }).digest, null);
  }
  const manifestPath = 'elohim/ark/build-manifest.json';
  const project = { name: 'elohim-ark', ...JSON.parse(readFile(manifestPath)).gate.projects['elohim-ark'] };
  const alias = path => read('elohim-ark', fixture, { project: { ...project, manifestPath: path } });
  assert.equal(alias('./' + manifestPath).digest, read('elohim-ark').digest);
  assert.equal(alias('other/../' + manifestPath).digest, null);
  assert.equal(alias('other/build-manifest.json').digest, null);
  const inherited = 'elohim/holochain/.cargo/config.toml';
  assert.deepEqual(read('hc-dbtool').bootstrap.lookup.cargo.audited, ['.cargo/config.toml', inherited]);
  const drift = commitFiles(root, { [inherited]: '[build]\ntarget-dir = "other"\n' }, 'ancestor override');
  assert.equal(read('hc-dbtool', drift).digest, null);
  assert.equal(read('elohim-ark', drift).digest, read('elohim-ark').digest);
  const epr = read('elohim-epr');
  assert.deepEqual(epr.cargoCwds, ['elohim']);
  assert.equal(read('elohim-epr', fixture, { env: { ...env, CDPATH: '/other' } }).digest, null);
  const file = readFile('justfile');
  const edited = commitFiles(root, { justfile: file.replace('_gate-elohim-epr:\n    cd elohim ', '_gate-elohim-epr:\n    cd crates ') }, 'another cwd');
  assert.equal(read('elohim-epr', edited).digest, null);
  assert.equal(read('elohim-ark', edited).digest, read('elohim-ark').digest);
  const manifest = 'elohim/ark/build-manifest.json';
  const config = JSON.parse(readFile(manifest));
  config.gate.projects['elohim-ark'].run.cargo.profile = 'release';
  const swapped = commitFiles(root, { [manifest]: JSON.stringify(config) }, 'wrong profile');
  assert.equal(read('elohim-ark', swapped).digest, null);
});
