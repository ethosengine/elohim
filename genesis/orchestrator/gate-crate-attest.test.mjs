// The GATE_CRATE_ATTEST=shadow signing block of gate-runner.mjs, driven through runProject over a
// real git repository. Git runs for real; cargo, rustc, brit, the recipe and epr are stood in, so
// each test reads the notes the runner really asked brit to sign.
import { test } from 'node:test';
import { strict as assert } from 'node:assert';
import { spawnSync } from 'node:child_process';
import { appendFileSync, existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { crateAttestations } from './crate-keys.mjs';
import { COMPILER_GATE_INPUTS, EPRFS_PROGRAMS } from './gate-governance-paths.mjs';
import { runProject } from './gate-runner.mjs';

const CRATES = ['leaf', 'mid', 'other'];
const STEPS = ['fmt', 'lint', 'test'];
const SHADOW = 'gate:eprfs-crate-shadow-';
const WORKSPACE = 'gate:eprfs';
const SELF = 'a'.repeat(64);
const OUTER_MEMBER = 'sdk/deep/other';
const stepTimes = (steps = STEPS, exits = {}) => steps
  .map((name, i) => `${name}\t${exits[name] ?? 0}\t${1795500000 + i}\t${1795500001 + i}\n`).join('');

function git(root, ...args) {
  const result = spawnSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@example.test', ...args],
    { cwd: root, encoding: 'utf8' });
  assert.equal(result.status, 0, `git ${args.join(' ')}: ${result.stderr}`);
  return result.stdout.trim();
}

function put(root, path, text) {
  mkdirSync(dirname(join(root, path)), { recursive: true });
  writeFileSync(join(root, path), text);
}

function commitAll(root, message) {
  git(root, 'add', '-A');
  git(root, 'commit', '-q', '-m', message);
  return git(root, 'rev-parse', 'HEAD');
}

/** `mid` depends on `leaf`, and `leaf` on `vendor/shared`, a path dependency outside the workspace. */
function checkout(t, from = null) {
  const root = mkdtempSync(join(tmpdir(), 'gate-crate-attest-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  if (from) {
    git(root, 'clone', '-q', from, '.');
    return root;
  }
  git(root, 'init', '-q');
  for (const name of CRATES) {
    put(root, `ws/${name}/Cargo.toml`, `[package]\nname = "${name}"\n`);
    put(root, `ws/${name}/src/lib.rs`, `pub fn ${name}() {}\n`);
  }
  put(root, 'ws/Cargo.toml', '[workspace]\n');
  put(root, 'ws/Cargo.lock', 'version = 4\n');
  put(root, 'vendor/shared/Cargo.toml', '[package]\nname = "shared"\n');
  put(root, 'vendor/shared/src/lib.rs', 'pub fn shared() {}\n');
  // The programs the gate's closure names: absent ones leave it with no key.
  for (const path of [...COMPILER_GATE_INPUTS, ...EPRFS_PROGRAMS, 'genesis/orchestrator/run-local-gate.sh']) {
    put(root, path, '# fixture\n');
  }
  put(root, 'justfile', '_gate-eprfs:\n    true\n');
  put(root, 'build-manifest.json', JSON.stringify({ steps: { build: { inputs: { sources: ['ws/**'] } } } }));
  put(root, 'genesis/agentic/pool-policy.json', JSON.stringify({
    gate_narrow: { projects: ['eprfs'] }, gate_reuse: { projects: [] },
  }));
  commitAll(root, 'fixture');
  return root;
}

/** What `cargo metadata` answers here: a path package's id holds the absolute checkout. */
function metadataOf(root) {
  // A member may live outside the workspace directory, as eprfs's agent adapter does.
  const other = existsSync(join(root, OUTER_MEMBER)) ? OUTER_MEMBER : 'ws/other';
  const at = { leaf: 'ws/leaf', mid: 'ws/mid', other, shared: 'vendor/shared' };
  const id = name => `path+file://${join(root, at[name])}#${name}@1.0.0`;
  const deps = { leaf: ['shared'], mid: ['leaf'], other: [], shared: [] };
  const names = Object.keys(at);
  return {
    workspace_root: join(root, 'ws'),
    workspace_members: CRATES.map(id),
    packages: names.map(name => ({
      id: id(name), name, version: '1.0.0', source: null, manifest_path: join(root, at[name], 'Cargo.toml'),
    })),
    resolve: { nodes: names.map(name => ({
      id: id(name), features: [],
      deps: deps[name].map(dep => ({ pkg: id(dep), dep_kinds: [{ kind: null, target: null }] })),
    })) },
  };
}

/** What `cargo metadata --no-deps` answers for `tools`, a workspace whose binary the recipe builds. */
function toolMetadata(root) {
  const pkg = (dir, name, dependencies = []) => ({
    id: name, name, version: '1.0.0', source: null, manifest_path: join(root, dir, 'Cargo.toml'),
    targets: name === 'runner-cli' ? [{ kind: ['bin'], name: 'runner' }] : [{ kind: ['lib'], name }],
    dependencies: dependencies.map(([path, kind]) => ({ name: path, kind, path: join(root, path) })),
  });
  return { workspace_root: join(root, 'tools'), packages: [
    pkg('tools/cli', 'runner-cli', [['tools/core', null], ['tools/helper', 'build'], ['tools/devonly', 'dev']]),
    pkg('tools/core', 'runner-core', [['vendor/shared', null]]),
    pkg('tools/helper', 'runner-helper'), pkg('tools/devonly', 'runner-devonly'), pkg('tools/unused', 'runner-unused'),
  ] };
}

/** A recipe that builds `tools`'s `runner` before its tests and exports `name` for them to run it by. */
function buildsRunner(root, name = 'RUNNER_BIN') {
  put(root, 'genesis/orchestrator/gate-eprfs.sh', [
    ...(name ? [`export ${name}="\${CARGO_TARGET_DIR:-$repo/tools/target}/debug/runner"`] : []),
    '(cd ws && bash "$repo/genesis/orchestrator/gate-steps.sh" \\',
    '  fmt -- cargo fmt --check \\',
    '  ::: runner -- cargo build --manifest-path ../tools/Cargo.toml -p runner-cli --bin runner \\',
    '  ::: test -- cargo test --workspace) || exit $?', ''].join('\n'));
  put(root, 'tools/Cargo.toml', '[workspace]\n[workspace.package]\nedition = "2021"\n');
  put(root, 'tools/Cargo.lock', 'version = 4\n');
  for (const dir of ['cli', 'core', 'helper', 'devonly', 'unused']) {
    put(root, `tools/${dir}/Cargo.toml`, `[package]\nname = "${dir}"\nedition = "2021"\n`);
    put(root, `tools/${dir}/src/main.rs`, 'fn main() {}\n');
  }
  put(root, 'ws/mid/tests/runs.rs', '#[test]\nfn runs() { std::env::var_os("RUNNER_BIN"); }\n');
  put(root, 'README.md', 'read by nothing\n');
}

/** Which crates' keys a committed edit of `path` moves. */
function movedBy(root, path, options = {}) {
  const before = gate(root, options).keys;
  assert.equal(Object.keys(before).length, CRATES.length, 'every crate is keyed before');
  appendFileSync(join(root, path), '# edited\n');
  commitAll(root, path);
  const after = gate(root, options).keys;
  assert.equal(Object.keys(after).length, CRATES.length, 'every crate is keyed after');
  return CRATES.filter(name => after[name] !== before[name]);
}

function gate(root, {
  attest = 'shadow', env = {}, status: recipeStatus = 0, times = stepTimes(), recipe = () => {},
  onWorkspacePut = () => {}, confirm = () => true, accept = () => true, audit = false,
} = {}) {
  // Outside the checkout, so the stand-ins never make it dirty.
  const tools = mkdtempSync(join(tmpdir(), 'gate-crate-tools-'));
  const brit = join(tools, 'brit');
  const buildRef = join(tools, 'brit-build-ref');
  for (const path of [brit, buildRef]) writeFileSync(path, '', { mode: 0o755 });
  const notes = new Map();
  const puts = [];
  const rows = [];
  const cycles = [];
  let recipeEnv = null;
  let output = '';
  const ok = stdout => ({ status: 0, stdout, stderr: '' });
  const flag = (args, name) => args[args.indexOf(name) + 1];
  const spawn = (command, args, options = {}) => {
    if (command === 'git') return spawnSync(command, args, options);
    if (command === 'rustc') return ok('rustc fixture\nhost: fixture-host\n');
    if (command === 'cargo' && args.includes('--no-deps')) return ok(JSON.stringify(toolMetadata(root)));
    if (command === 'cargo') return ok(JSON.stringify(metadataOf(root)));
    if (command === brit) return ok(JSON.stringify({ fingerprints: [{ step: 'build', fingerprint: 'fixed' }] }));
    if (command === buildRef && args[2] === 'signer') return ok(JSON.stringify({ agentId: SELF }));
    if (command === buildRef && args[3] === 'find') return ok('[]');
    if (command === buildRef && args[3] === 'get') {
      const step = flag(args, '--step');
      return ok(notes.has(step) && confirm(step) ? JSON.stringify(notes.get(step)) : '');
    }
    if (command === buildRef && args[3] === 'put') {
      const step = flag(args, '--step');
      puts.push({ step, args: args.map(arg => arg.replaceAll(root, '<root>')) });
      if (!accept(step)) return { status: 1, stdout: '', stderr: 'fixture refuses this write' };
      notes.set(step, {
        epoch: 3, scheme: 0, key: [237, 1], sig: [146], agentId: SELF, commit: flag(args, '--commit'),
        inputsHash: flag(args, '--inputs-hash'), success: flag(args, '--success') === 'true',
        builtAt: '2026-12-22T00:00:00Z', outputCid: [0x12, 0x20, ...Array(32).fill(7)],
      });
      if (step === WORKSPACE) onWorkspacePut();
      return ok(`note-of-${step}\n`);
    }
    if (command === 'bash' && String(args[0]).endsWith('/run-local-gate.sh')) {
      recipeEnv = { ...options.env };
      writeFileSync(options.env.GATE_STEP_TIMES, times);
      recipe(options.env);
      return { status: recipeStatus, stdout: '', stderr: '' };
    }
    if (args?.includes('gate-cycle-seconds@1')) cycles.push(args.map(arg => String(arg).replaceAll(root, '<root>')));
    return ok('');
  };
  const project = {
    name: 'eprfs', dir: 'ws', manifestPath: 'build-manifest.json', steps: ['build'],
    run: { kind: 'root-just', recipe: '_gate-eprfs', cargo: { workspace: 'ws', rustflags: '' } },
  };
  let status;
  try {
    status = runProject(project, false, false, {
      root, spawn, tap: false, clock: () => 0n, wallClock: () => new Date('2026-12-22T00:00:00Z'), readingCollector: rows,
      ...(audit ? {} : { readsOf: () => [] }),
      inputsPolicy: { cls: { britArgs: [] } },
      write: text => { output += text; }, warn: text => { output += text; },
      env: {
        PATH: '', BRIT_BIN: brit, BRIT_BUILD_REF_BIN: buildRef, GATE_TASK: 'off', GATE_EVIDENCE: 'off',
        GATE_INPUTS: 'off', GATE_RECIPE_KEY: 'off', GATE_READ_SHADOW: 'off', GATE_GRADE: 'off',
        GATE_FENCE_SCOPE: 'off', GATE_JENKINS_SHADOW: 'off', GATE_READING_RUN_ID: 'crate-attest',
        ...(attest === null ? {} : { GATE_CRATE_ATTEST: attest }), ...env,
      },
    });
  } finally {
    rmSync(tools, { recursive: true, force: true });
  }
  const shadow = puts.filter(row => row.step.startsWith(SHADOW));
  return {
    status, output, notes, rows, cycles, recipeEnv, shadow,
    workspace: puts.filter(row => row.step === WORKSPACE),
    keys: Object.fromEntries(shadow.map(row => [row.step.slice(SHADOW.length), flag(row.args, '--inputs-hash')])),
  };
}

const REFUSED = /\[gate\] eprfs crate attestations unavailable \(incomplete workspace coverage, unresolved reads or dirty inputs\)/;

/** The workspace verdict is recorded green, and no crate is signed. */
function assertRefused(result, label) {
  assert.equal(result.status, 0, label);
  assert.equal(result.notes.get(WORKSPACE)?.success, true, `${label}: the workspace verdict is still recorded`);
  assert.deepEqual(result.shadow, [], `${label}: no crate is signed`);
  assert.match(result.output, REFUSED, label);
}

test('a full green signs one separate record per crate, after the workspace record', t => {
  const root = checkout(t);
  const result = gate(root);
  const head = git(root, 'rev-parse', 'HEAD');
  assert.equal(result.status, 0, result.output);
  assert.equal(result.workspace.length, 1);
  assert.deepEqual([...result.notes.keys()], [WORKSPACE, ...CRATES.map(name => SHADOW + name)]);
  // The phase keys as the readings recorded them, bound by the same function.
  const phaseRows = result.rows.filter(row => /^eprfs:[^:]+:[^:]+$/.test(row.step));
  assert.equal(phaseRows.length, STEPS.length * CRATES.length);
  const bound = crateAttestations(phaseRows.map(({ step, parent, status, outcome, key }) =>
    ({ step, parent, status, outcome, key, synthesized: false })), metadataOf(root));
  assert.deepEqual(bound.map(row => [`gate:${row.name}`, row.key]),
    result.shadow.map(row => [row.step, result.notes.get(row.step).inputsHash]));
  assert.equal(new Set(Object.values(result.keys)).size, CRATES.length);
  for (const name of CRATES) {
    const note = result.notes.get(SHADOW + name);
    assert.equal(note.commit, head);
    assert.equal(note.success, true);
    assert.notEqual(note.inputsHash, result.notes.get(WORKSPACE).inputsHash, 'never the workspace key');
    assert.ok(result.output.includes(`[gate] eprfs-crate-shadow-${name} ${note.inputsHash} verified\n`));
  }
  assert.ok(result.shadow.every(row => row.args[row.args.indexOf('--duration-ms') + 1] === '0'),
    'the workspace seconds are never multiplied onto a crate');
});

test('a red gate signs no crate, even when every step row is green', t => {
  const root = checkout(t);
  for (const times of [stepTimes(), stepTimes(STEPS, { test: 1 })]) {
    const result = gate(root, { status: 1, times });
    assert.equal(result.status, 1);
    assert.equal(result.notes.get(WORKSPACE).success, false);
    assert.deepEqual(result.shadow, []);
  }
});

test('incomplete or red step rows under a green exit sign no crate', t => {
  const root = checkout(t);
  assertRefused(gate(root, { times: '' }), 'no step rows');
  for (const step of STEPS) {
    assertRefused(gate(root, { times: stepTimes(STEPS.filter(name => name !== step)) }), `without ${step}`);
    assertRefused(gate(root, { times: stepTimes(STEPS, { [step]: 1 }) }), `red ${step}`);
  }
  assertRefused(gate(root, { times: stepTimes([...STEPS, 'test']) }), 'a step reported twice');
  assertRefused(gate(root, { env: { GATE_CRATE_SHADOW_BUDGET_MS: '0' } }), 'an exhausted shadow budget');
});

test('a crate read the audit cannot name signs no crate', t => {
  const root = checkout(t);
  // The runner's own audit scans the committed sources here, with no injected reader.
  const clean = gate(root, { audit: true });
  assert.equal(clean.shadow.length, CRATES.length, clean.output);
  put(root, 'ws/other/src/lib.rs',
    'pub fn other() -> &\'static str { include_str!(concat!(env!("CARGO_MANIFEST_DIR"), env!("SOME_SUFFIX"))) }\n');
  commitAll(root, 'an unnameable read');
  const unresolved = gate(root, { audit: true });
  assertRefused(unresolved, 'unresolved read');
  assert.equal(unresolved.rows.filter(row => /^eprfs:[^:]+:[^:]+$/.test(row.step)).length,
    STEPS.length * CRATES.length, 'the rows are complete, so the unresolved read alone refuses');
});

test('dirty inputs sign no crate, whether dirty before, during or just after the recipe', t => {
  const before = checkout(t);
  appendFileSync(join(before, 'ws/leaf/src/lib.rs'), '// edited\n');
  const early = gate(before);
  assert.equal(early.status, 0);
  assert.equal(early.notes.size, 0, 'dirty from the start: nothing is recorded at all');

  const edit = (root, path = 'ws/leaf/src/lib.rs') => () => appendFileSync(join(root, path), '// edited\n');
  const during = checkout(t);
  assertRefused(gate(during, { recipe: edit(during) }), 'edited during the recipe');
  const after = checkout(t);
  assertRefused(gate(after, { onWorkspacePut: edit(after) }), 'edited after the keys were computed');
  // An input outside every crate tree, which only the project's own dirty read covers.
  const outside = checkout(t);
  assertRefused(gate(outside, { recipe: edit(outside, 'justfile') }), 'the recipe file edited during the recipe');
});

test('a HEAD that moves signs no crate, during the recipe or after the keys', t => {
  const move = root => () => git(root, 'commit', '-q', '--allow-empty', '-m', 'moved');
  const during = checkout(t);
  assertRefused(gate(during, { recipe: move(during) }), 'moved during the recipe');
  const after = checkout(t);
  assertRefused(gate(after, { onWorkspacePut: move(after) }), 'moved after the keys were computed');
});

test('an unconfirmed workspace record signs no crate; a refused crate record is said and changes nothing', t => {
  const root = checkout(t);
  const unread = gate(root, { confirm: step => step !== WORKSPACE });
  assert.equal(unread.status, 0);
  assert.equal(unread.workspace.length, 1);
  assert.deepEqual(unread.shadow, []);

  const refused = gate(root, { accept: step => step !== `${SHADOW}mid` });
  assert.equal(refused.status, 0);
  assert.match(refused.output, /eprfs-crate-shadow-mid [0-9a-f]{64} unconfirmed/);
  assert.equal(refused.notes.has(`${SHADOW}other`), true, 'one refusal does not stop the rest');
  assert.equal(refused.notes.get(WORKSPACE).success, true);
});

test('a caller\'s GATE_CARGO_PACKAGES never reaches the recipe; one set after that refuses the signing', t => {
  const root = checkout(t);
  const caller = gate(root, { env: { GATE_CARGO_PACKAGES: 'leaf' } });
  assert.equal(Object.hasOwn(caller.recipeEnv, 'GATE_CARGO_PACKAGES'), false, 'the recipe tests the whole workspace');
  assert.equal(caller.shadow.length, CRATES.length);
  // Nothing in the runner sets it today, so the guard is reached here through the child's own
  // environment object. It holds the line for the day a narrowed run is handed to the recipe.
  assertRefused(gate(root, { recipe: env => { env.GATE_CARGO_PACKAGES = 'leaf'; } }), 'a narrowed recipe');
});

test('exit status, workspace evidence, cycle and readings are identical with the switch on and off', t => {
  const root = checkout(t);
  const notCrateLine = line => !/eprfs-crate-shadow-|crate attestations unavailable/.test(line);
  const timeless = rows => rows.map(({ at: _wallClock, ...row }) => row);
  for (const [label, options] of Object.entries({
    green: {},
    red: { status: 1, times: stepTimes(STEPS, { test: 1 }) },
    incomplete: { times: stepTimes(['fmt', 'test']) },
    'crate write refused': { accept: step => step === WORKSPACE },
  })) {
    const on = gate(root, options);
    for (const attest of [null, 'off', 'on']) {
      const off = gate(root, { ...options, attest });
      const at = `${label}, switch ${attest}`;
      assert.deepEqual(off.shadow, [], `${at}: only the exact word shadow signs`);
      assert.equal(on.status, off.status, at);
      assert.equal(on.workspace.length, 1, at);
      assert.deepEqual(on.workspace, off.workspace, at);
      assert.deepEqual(on.notes.get(WORKSPACE), off.notes.get(WORKSPACE), at);
      assert.equal(on.cycles.length, 1, at);
      assert.deepEqual(on.cycles, off.cycles, at);
      assert.deepEqual(timeless(on.rows), timeless(off.rows), at);
      assert.deepEqual(on.output.split('\n').filter(notCrateLine), off.output.split('\n'), at);
    }
  }
});

test('the same commit in a checkout at another path signs the same keys', t => {
  const root = checkout(t);
  const moved = checkout(t, root);
  assert.notEqual(moved, root);
  const keys = gate(moved).keys;
  assert.equal(Object.keys(keys).length, CRATES.length);
  assert.deepEqual(keys, gate(root).keys);
});

test('a committed change to a path dependency moves the keys of the crates that reach it, and no other', t => {
  const root = checkout(t);
  const before = gate(root).keys;
  appendFileSync(join(root, 'vendor/shared/src/lib.rs'), 'pub fn more() {}\n');
  commitAll(root, 'path dependency');
  const after = gate(root).keys;
  assert.equal(Object.keys(after).length, CRATES.length);
  assert.deepEqual(CRATES.filter(name => after[name] !== before[name]), ['leaf', 'mid']);
});

test('the binary a recipe builds for its tests keys the crates that name it, in the test phase alone', t => {
  const root = checkout(t);
  buildsRunner(root);
  commitAll(root, 'a built binary');
  const phases = result => Object.fromEntries(result.rows
    .filter(row => /^eprfs:[^:]+:mid$/.test(row.step)).map(row => [row.parent.slice('eprfs:'.length), row.key]));
  const before = phases(gate(root));
  assert.deepEqual(movedBy(root, 'tools/cli/src/main.rs'), ['mid']);
  const after = phases(gate(root));
  assert.deepEqual(STEPS.filter(step => after[step] !== before[step]), ['test']);
  for (const path of ['tools/core/src/main.rs', 'tools/helper/src/main.rs', 'tools/Cargo.lock', 'tools/Cargo.toml']) {
    assert.deepEqual(movedBy(root, path), ['mid'], path);
  }
  // `leaf` reaches vendor/shared itself; the binary links it too.
  assert.deepEqual(movedBy(root, 'vendor/shared/src/lib.rs'), ['leaf', 'mid']);
  for (const path of ['tools/devonly/src/main.rs', 'tools/unused/src/main.rs', 'README.md']) {
    assert.deepEqual(movedBy(root, path), [], path);
  }
});

test('a crate whose read outside the workspace names the binary is keyed on it too', t => {
  const root = checkout(t);
  buildsRunner(root);
  put(root, 'scripts/drive.sh', 'exec "$RUNNER_BIN"\n');
  put(root, 'ws/other/tests/drive.rs',
    '#[test]\nfn drive() { std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/drive.sh")).unwrap(); }\n');
  commitAll(root, 'a script that runs it');
  assert.deepEqual(movedBy(root, 'tools/cli/src/main.rs', { audit: true }), ['mid', 'other']);
});

test('a built binary no exported name points at keys every crate; one that cannot be resolved signs none', t => {
  const root = checkout(t);
  buildsRunner(root, null);
  commitAll(root, 'no exported name');
  assert.deepEqual(movedBy(root, 'tools/cli/src/main.rs'), CRATES);
  const script = 'genesis/orchestrator/gate-eprfs.sh';
  put(root, script, '  runner -- cargo build --manifest-path ../tools/Cargo.toml -p absent --bin runner\n');
  commitAll(root, 'an unknown package');
  const result = gate(root);
  assertRefused(result, 'the binary has no closure');
  assert.match(result.output, /crate-shadow: dropped \(the recipe builds absent/);
});

test('the workspace manifest a path dependency inherits from moves the crates that reach it, and no other', t => {
  const root = checkout(t);
  put(root, 'vendor/Cargo.toml', '[workspace]\n[workspace.package]\nedition = "2021"\n');
  commitAll(root, 'a workspace above it that it takes nothing from');
  assert.deepEqual(movedBy(root, 'vendor/Cargo.toml'), []);
  put(root, 'vendor/shared/Cargo.toml', '[package]\nname = "shared"\nedition.workspace = true\n');
  commitAll(root, 'an inherited edition');
  assert.deepEqual(movedBy(root, 'vendor/Cargo.toml'), ['leaf', 'mid']);
  // `package.workspace` names the root instead of the nearest one above.
  put(root, 'roots/Cargo.toml', '[workspace]\n');
  put(root, 'vendor/shared/Cargo.toml', '[package]\nname = "shared"\nworkspace = "../../roots"\nedition.workspace = true\n');
  commitAll(root, 'a named root');
  assert.deepEqual(movedBy(root, 'roots/Cargo.toml'), ['leaf', 'mid']);
  assert.deepEqual(movedBy(root, 'vendor/Cargo.toml'), []);
});

test('a crate that reads another member\'s file moves with it', t => {
  const root = checkout(t);
  put(root, 'ws/leaf/data.json', '{}\n');
  put(root, 'ws/other/tests/reads.rs',
    '#[test]\nfn reads() { std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../leaf/data.json")).unwrap(); }\n');
  commitAll(root, 'a read across members');
  assert.deepEqual(movedBy(root, 'ws/leaf/data.json', { audit: true }), CRATES);
  assert.deepEqual(movedBy(root, 'ws/leaf/src/lib.rs', { audit: true }), ['leaf', 'mid']);
});

test('a declared step input that no package holds moves every crate; an undeclared file moves none', t => {
  const root = checkout(t);
  put(root, 'build-manifest.json', JSON.stringify({ steps: { build: { inputs: {
    sources: ['ws/**', 'hooks/run.sh', 'kit/**', 'vendor/shared/**'] } } } }));
  put(root, 'hooks/run.sh', 'true\n');
  put(root, 'kit/a/b.txt', 'b\n');
  put(root, 'README.md', 'read by nothing\n');
  commitAll(root, 'declared inputs');
  assert.deepEqual(movedBy(root, 'hooks/run.sh'), CRATES);
  assert.deepEqual(movedBy(root, 'kit/a/b.txt'), CRATES);
  assert.deepEqual(movedBy(root, 'vendor/shared/src/lib.rs'), ['leaf', 'mid'], 'a package keeps its own reach');
  assert.deepEqual(movedBy(root, 'ws/other/src/lib.rs'), ['other']);
  assert.deepEqual(movedBy(root, 'README.md'), []);
});

test('a formatter configuration above a member outside the workspace directory moves every crate', t => {
  const root = checkout(t);
  put(root, `${OUTER_MEMBER}/Cargo.toml`, '[package]\nname = "other"\n');
  commitAll(root, 'an outer member');
  assert.deepEqual(movedBy(root, 'sdk/rustfmt.toml'), CRATES);
});
