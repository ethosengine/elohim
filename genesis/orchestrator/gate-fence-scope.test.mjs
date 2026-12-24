import { readFileSync, readdirSync } from 'node:fs';
import { strict as assert } from 'node:assert';
import { spawnSync } from 'node:child_process';
import { test } from 'node:test';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

import { COMPILER_GATE_INPUTS, RECIPE_PROGRAMS, SIBLING_REUSE_GOVERNANCE_PATHS } from './gate-governance-paths.mjs';
import { decideReuse, pushRange } from './gate-runner.mjs';
import { clearRecipeKeyCache, recipeNamesAt } from './gate-recipe-key.mjs';
import { bootstrapInventoryAt } from './gate-bootstrap-inventory.mjs';
import { SUITE_LIST, viewMatcher } from './suite-inventory.mjs';
import {
  BOOTSTRAP_DECLARATION, FENCE_ROW_BYTES, FENCE_SCOPE_TABLE, certifiedLookups, certifiedPaths, fenceClass, fenceScopeLine, fenceScopeStep, keyedPath,
  literalImportClosure, parseFenceScopeTable, pushDestination, pushFenceReading, readDestinationFenceScope,
  cutAsBudget, resetFenceScopeCache, signedBuildBinding, signedBuildRefusal, unobservedFence, withoutPaths,
} from './gate-fence-scope.mjs';

const HERE = fileURLToPath(new URL('.', import.meta.url));
const own = name => readFileSync(resolve(HERE, name), 'utf8');
const TABLE_TEXT = own('gate-fence-scope.json');
const DECLARATION_TEXT = own('gate-bootstrap-inventory.json');
const TABLE = parseFenceScopeTable(TABLE_TEXT);
const destination = { state: 'read', table: TABLE, imports: new Set(), certified: certifiedPaths(DECLARATION_TEXT) };
const classOf = path => fenceClass(path, destination);
const project = 'fixture';
const key = 'closure';
const green = { source: 'sibling', project, closure: key, success: true };
const O = 'genesis/orchestrator/';
const PEER = 'elohim/eprfs/epr-cli/src/peer.rs';
const FETCH = 'elohim/eprfs/eprfs-peer/src/fetch.rs';

const head = 'a'.repeat(40), tip = 'b'.repeat(40), mint = 'c'.repeat(40), base = 'd'.repeat(40), local = 'e'.repeat(40);
const refs = `refs/heads/dev ${head} ${tip}`;
const inputs = { dir: 'fixture', recipePath: 'justfile', reads: { scope: 'paths', oids: [] } };
const raw = names => names.map(p => `:100644 100644 a b M\0${p}\0`).join('');
const inventory = (programs = [], digest = 'same') => ({
  programs: { digest, paths: programs, lookupInventory: {}, unresolved: [], unavailable: false },
  // The certified half names every governance file, as the real one does.
  bootstrap: { paths: [...programs, `${O}suite-reads.json`, `${O}gate-doorway.sh`], digest: 'certified', unresolved: [], unavailable: false },
});

/** One push through the rule, every object read answered from the arguments. */
function push(changed, { minted = [], text = TABLE_TEXT, ...extra } = {}) {
  resetFenceScopeCache();
  const asked = [];
  const reading = pushFenceReading({
    head, project, key, inputs, candidates: [{ ...green, commit: mint }], reader: { cid: 'release', commit: tip },
    root: '/binding', env: { GATE_PUSH_REFS: refs }, inventory: () => inventory(), eligible: () => true,
    ordinary: () => ({ changed: false }), admit: () => ({ admit: true }), binding: () => false, noted: () => false,
    spawn: (_, args, options) => {
      asked.push({ args, env: options.env });
      const ok = stdout => ({ status: 0, stdout });
      if (args[0] === 'show') {
        assert.ok(args[1].startsWith(`${extra.at ?? tip}:`), `read at the destination only: ${args[1]}`);
        if (args[1].endsWith(FENCE_SCOPE_TABLE)) return text === null ? { status: 128, stdout: '' } : ok(text);
        return args[1].endsWith(BOOTSTRAP_DECLARATION) ? ok(DECLARATION_TEXT) : { status: 128, stdout: '' };
      }
      if (args[0] === 'merge-base') return ok(args[1] === local ? base : args[1] === tip && args[2] === tip ? tip : base);
      if (args[0] === 'diff') return ok(raw(args.at(-2) === mint ? minted : changed));
      return ok('commit');
    }, ...extra,
  });
  return Object.defineProperty(reading, 'asked', { value: () => asked, enumerable: false });
}
const said = reading => fenceScopeLine(project, reading).replace(/^.*\(shadow\): /, '').replace(/ \[[Tc]=.*$/, '');

test('the table reads the ruled classes, and only version 2 of it', () => {
  for (const [path, cls] of Object.entries({
    '.husky/pre-push.bash': 'DEC', [FENCE_SCOPE_TABLE]: 'DEC', [`${O}gate-fence-scope.mjs`]: 'DEC',
    [`${O}gate-future-reader.mjs`]: 'DEC', [`${O}suite-run.mjs`]: 'DEC', [`${O}rust-style.sh`]: 'DEC',
    'genesis/agentic/pool-policy.json': 'DEC', 'pnpm-lock.yaml': 'DEC', '.claude/epr-meta/measures.yaml': 'DEC',
    'elohim/eprfs/epr-cli/src/flow/gate_fence.rs': 'DEC',
    'elohim/eprfs/epr-cli/src/peer/verdict_derivation.rs': 'VERIFIER', 'elohim/eprfs/epr-cli/src/peer/signed_build.rs': 'VERIFIER',
    'elohim/eprfs/epr-cli/src/flow/carry/admit.rs': 'GRANT', 'elohim/eprfs/epr-cli/src/flow/carry/admit/carrier.rs': 'GRANT',
    [PEER]: 'SUB', [FETCH]: 'SUB',
    [`${O}suite-reads.json`]: 'GATE', [`${O}gate-tap.test.mjs`]: 'GATE', [`${O}gate-doorway.sh`]: 'GATE',
    // Certified or governed, and in no class of the table: the strict side.
    'elohim/ark/cli/src/main.rs': 'DEC', '.claude/hooks/_observation.py': 'DEC', '.ci-ignore': 'DEC',
    'elohim/eprfs/build-manifest.json': 'DEC', 'elohim/elohim-storage/.cargo/config.toml': 'DEC',
    'genesis/docs/rust-style-guide.md': 'DEC',
    // No fence question: a generated file, documents, a gate's ordinary source, a test the list does not govern.
    'app/elohim-app/src/app/generated/p2p-status-view.ts': null, 'docs/readme.md': null, [`${O}README.md`]: null,
    [`${O}.epr-meta/push-gate-pays-once.habit.md`]: null, 'elohim/eprfs/epr-cli/src/main.rs': null, [`${O}suite-run.test.mjs`]: null,
  })) assert.equal(classOf(path), cls, path);
  assert.throws(() => parseFenceScopeTable(JSON.stringify({ ...TABLE, version: 1 })), /version is not 2/);
  const open = structuredClone(TABLE);
  open.judge.except.push(FENCE_SCOPE_TABLE);
  open.perGate.globs.push(FENCE_SCOPE_TABLE);
  assert.throws(() => parseFenceScopeTable(JSON.stringify(open)), /does not classify itself as DEC/);
});

test('every path the real bootstrap declaration and governance list name has a class', () => {
  const { programs, data } = JSON.parse(DECLARATION_TEXT);
  const orchestrator = readdirSync(HERE).filter(name => /^gate-.*\.mjs$/.test(name)).map(name => O + name);
  const named = new Set([...Object.keys(programs), ...Object.keys(data), ...orchestrator,
    ...SIBLING_REUSE_GOVERNANCE_PATHS.map(rule => rule.replace(/\*+/, 'x'))]);
  assert.ok(named.size > 150);
  assert.deepEqual([...named].filter(path => !classOf(path)), []);
  // Each file that leaves the shared judge is named here with the gate that runs or keys it.
  const everyGate = [`${O}run-local-gate.sh`, ...COMPILER_GATE_INPUTS];
  const recipes = Object.values(RECIPE_PROGRAMS).flat();
  assert.deepEqual([...named].filter(path => classOf(path) === 'GATE' && !path.endsWith('.test.mjs')).sort(),
    [...new Set([...everyGate, ...recipes, SUITE_LIST])].sort());
});

test('the imports of the runner and the evidence module are all in the shared judge', () => {
  const closure = literalImportClosure([`${O}gate-runner.mjs`, `${O}gate-evidence.mjs`], path => own(path.slice(O.length)));
  assert.ok(closure.size > 30);
  assert.deepEqual([...closure].filter(path => classOf(path) !== 'DEC'), [`${O}cargo-lint.mjs`].filter(path => closure.has(path)));
});

test('a push that edits the table, the fence, any judge module or the hook gets the whole-push answer', () => {
  const judges = [FENCE_SCOPE_TABLE, BOOTSTRAP_DECLARATION, '.husky/pre-push.bash', '.husky/pre-commit', `${O}push-changed-files.sh`,
    ...literalImportClosure([`${O}gate-runner.mjs`, `${O}gate-evidence.mjs`], path => own(path.slice(O.length)))]
    .filter(path => path !== `${O}cargo-lint.mjs`);
  // Keyed everywhere and signed: neither excuses a change to the shared judge.
  const whole = { inputs: { ...inputs, dir: '.', reads: { scope: 'tree' } }, binding: () => true };
  for (const path of judges) {
    const reading = push(['fixture/a.rs', path, FETCH], whole);
    assert.equal(said(reading), `would refuse: shared judge ${path}`);
    assert.equal(reading.step, 'shared-judge');
  }
  assert.equal(said(push(['elohim/eprfs/epr-cli/src/flow/carry/admit.rs'], whole)),
    'would refuse: grant policy elohim/eprfs/epr-cli/src/flow/carry/admit.rs');
  assert.equal(said(push(['elohim/eprfs/epr-cli/src/peer/signed_build.rs'], whole)),
    'would refuse: verifier code elohim/eprfs/epr-cli/src/peer/signed_build.rs');
  // A module pin and a link are certified by mode.
  const pin = push([], { spawn: (_, args) => ({ status: 0, stdout: args[0] === 'diff' ? ':160000 160000 a b M\0elohim/brit\0'
    : args[0] === 'show' ? (args[1].endsWith(FENCE_SCOPE_TABLE) ? TABLE_TEXT : DECLARATION_TEXT) : tip }) });
  assert.equal(said(pin), 'would refuse: shared judge elohim/brit');
});

test('the candidate table is never read, and an unreadable one at the destination holds the fence', () => {
  assert.equal(said(push([`${O}suite-reads.json`], { text: null })), 'would refuse: fence table absent at the destination');
  assert.equal(said(push([`${O}suite-reads.json`], { text: '{"version":1}' })),
    'would refuse: fence table at the destination: fence-scope table version is not 2');
  resetFenceScopeCache();
  const asked = [];
  const read = readDestinationFenceScope({ root: '/fixture-destination', spawn: (_command, args) => {
    asked.push(args[1]);
    return { status: 0, stdout: args[1].endsWith(FENCE_SCOPE_TABLE) ? TABLE_TEXT : DECLARATION_TEXT };
  } });
  assert.deepEqual(asked, [`origin/dev:${FENCE_SCOPE_TABLE}`, `origin/dev:${BOOTSTRAP_DECLARATION}`]);
  assert.equal(read.certified('.gitmodules'), true);
  assert.throws(() => certifiedPaths('{}'), /incomplete/);
});

test('generated files, documents and ordinary sources are not classified and ask for no reading', () => {
  const plain = ['app/elohim-app/src/app/generated/p2p-status-view.ts', 'genesis/docs/a.md', 'crates/elohim-address/src/lib.rs'];
  const none = push(plain);
  assert.deepEqual([none.answer, none.paths, said(none)], ['not-applicable', [], 'not applicable (no governance path changed)']);
  const beside = push([...plain, `${O}suite-reads.json`]);
  assert.deepEqual([beside.answer, beside.paths], ['would-admit', [`U:${O}suite-reads.json`]]);
});

test('a certified path is this gate\'s machinery only when its own recipe runs it', () => {
  const doorway = `${O}gate-doorway.sh`;
  // Every inventory certifies the script. Only the gate whose recipe runs it, and does not key it, refuses.
  assert.equal(said(push([doorway])), 'would admit (not run or keyed by this gate)');
  assert.equal(said(push([doorway], { inventory: () => inventory([doorway]) })), `would refuse: machinery outside the key ${doorway}`);
  assert.equal(said(push([doorway], { inventory: () => inventory([doorway]), recipe: '_gate-doorway' })), `would admit (K: ${doorway})`);
  assert.equal(said(push([doorway], { inputs: { ...inputs, reads: null } })), `would refuse: incomplete coverage ${doorway}`);
  for (const broken of [{ ...inventory(), programs: { ...inventory().programs, digest: null, unresolved: ['x'] } },
    { digest: 'joined only', paths: [] }, { ...inventory(), bootstrap: { ...inventory().bootstrap, unavailable: true } },
    { ...inventory(), bootstrap: { ...inventory().bootstrap, digest: null } },
    { ...inventory(), bootstrap: { ...inventory().bootstrap, unresolved: ['committed bootstrap Python lookup: json.py'] } }]) {
    assert.match(said(push([doorway], { inventory: () => broken })), /^would refuse: incomplete coverage/);
  }
  // An inventory that certifies a path the declaration at T did not name: the shared judge.
  const late = inventory();
  late.bootstrap.paths.push('tools/new-launcher.py');
  assert.equal(said(push([doorway, 'tools/new-launcher.py'], { inventory: () => late })), 'would refuse: shared judge tools/new-launcher.py');
});

test('coverage must be complete at the base, the tip, the head and the minting commit', () => {
  const lookup = 'committed bootstrap Python lookup: json.py';
  for (const broken of [{ digest: null, unresolved: [lookup] }, { digest: null }, { unresolved: [lookup] }]) {
    for (const [at, why] of [[base, /^would refuse: incomplete coverage/], [tip, /^would refuse: incomplete coverage/],
      [head, /^would refuse: incomplete coverage/], [mint, /^would refuse: row minted under different machinery/]]) {
      const read = id => (id === at ? { ...inventory(), bootstrap: { ...inventory().bootstrap, ...broken } } : inventory());
      assert.match(said(push([SUITE_LIST], { inventory: read })), why, JSON.stringify([broken, at[0]]));
    }
  }
  // A certified path no class names, in the minting range alone.
  const late = id => (id === mint ? { ...inventory(), bootstrap: { ...inventory().bootstrap, paths: ['tools/late.py'] } } : inventory());
  assert.equal(said(push([SUITE_LIST], { minted: ['tools/late.py'], inventory: late })), 'would refuse: row minted under unclassed certified path tools/late.py');
  assert.equal(push([SUITE_LIST], { minted: ['tools/other.py'], inventory: late }).answer, 'would-admit');
});

test('an unclassed certified path alone in a push is not "not applicable", and an ordinary push pays nothing', () => {
  const lookup = { ...inventory().bootstrap, paths: ['json.py'], digest: null, unresolved: ['committed bootstrap Python lookup: json.py'] };
  // Added (seen at the head) and removed (seen at the base only).
  for (const at of [head, base]) {
    const reading = push(['json.py', 'docs/a.md'], { inventory: id => (id === at ? { ...inventory(), bootstrap: lookup } : inventory()) });
    assert.deepEqual([reading.answer, reading.step, reading.paths], ['would-refuse', 'shared-judge', ['json.py']]);
  }
  // A lookup name whose reading is incomplete is no answer either.
  assert.match(said(push(['json.py'], { inventory: () => ({ ...inventory(), bootstrap: { ...inventory().bootstrap, digest: null } }) })),
    /^would refuse: incomplete coverage/);
  // The name asks the question; the inventories answer it.
  let asked = 0;
  const counted = () => { asked += 1; return inventory(); };
  assert.equal(push(['rust-toolchain.toml'], { inventory: counted }).answer, 'not-applicable');
  assert.equal(asked, 3);
  // A file where a directory was can hide any lookup under it.
  assert.equal(push(['crates/a', 'crates/a/src/lib.rs'], { inventory: counted }).answer, 'not-applicable');
  assert.equal(asked, 6);
  assert.equal(push(['app/a.ts', 'scripts/ci/x.py', 'docs/a.md', 'elohim/a/src/lib.rs'], { inventory: counted }).answer, 'not-applicable');
  assert.equal(asked, 6);
});

test('every lookup the real bootstrap reader observes by name is one the cheap name test asks about', () => {
  const root = resolve(HERE, '../..');
  const env = { ...process.env, GIT_NO_REPLACE_OBJECTS: '1', GIT_GRAFT_FILE: '/dev/null' };
  const id = spawnSync('git', ['rev-parse', 'HEAD'], { cwd: root, encoding: 'utf8', env }).stdout.trim();
  const certified = certifiedPaths(DECLARATION_TEXT), asks = certifiedLookups(DECLARATION_TEXT);
  const dirs = ['', '.claude/', '.claude/hooks/', '.claude/scripts/', '.claude/scripts/_lib/', '.codex/hooks/', 'genesis/', 'genesis/agentic/bin/',
    O, 'elohim/', 'elohim/elohim-storage/', 'elohim/holochain/', 'node_modules/', 'node_modules/.pnpm/', 'docs/'];
  const names = ['json.py', 'json.so', 'json.pyc', 'json.cpython-312-x86_64-linux-gnu.so', 'json/__init__.py', 'json/__init__.pyc',
    'json/__pycache__/__init__.cpython-312.pyc', '__pycache__/json.cpython-312.pyc', '__pycache__', 'session.so', 'deadline/__init__.py', 'json/a.py',
    'node_modules', 'node_modules/x', 'node_modules/tsx/a.js', 'node_modules/picomatch', 'node_modules/yaml/index.js', '.pnpm', 'picomatch/index.js',
    '.cargo', '.cargo/config', '.cargo/config.toml', '.cargo/config.toml/x', 'rust-toolchain', 'rust-toolchain.toml', 'rust-toolchain/x',
    '.family', '.family/x', 'a.md', 'src/lib.rs', 'README'];
  const extra = [...new Set([...dirs.flatMap(dir => names.map(name => dir + name)), '.claude', '.claude/scripts', '.codex', 'genesis', 'elohim', 'elohim/ark'])];
  const project = { name: 'orchestrator-tree', dir: 'genesis/orchestrator', run: { kind: 'root-just', recipe: 'gate',
    cargo: { workspace: 'elohim/elohim-storage', env: { RUSTUP_TOOLCHAIN: '1.100.0' } } } };
  const read = add => new Set(bootstrapInventoryAt(root, id, { project, cargoCwds: ['elohim/holochain/tools/hc-dbtool'],
    env: { PATH: process.env.PATH, HOME: process.env.HOME },
    run: (bin, args, options) => {
      const answer = spawnSync(bin, args, options);
      return args[0] === 'ls-tree' && args.at(-1) === id && options.cwd === root
        ? { ...answer, stdout: answer.stdout + add.map(path => `100644 blob ${'1'.repeat(40)}\t${path}\0`).join('') } : answer;
    } }).paths);
  const before = read([]);
  const observed = [...read(extra)].filter(path => !before.has(path));
  assert.ok(observed.length > 60, `the reader observed ${observed.length}`);
  // Two of them stand for a directory a tracked tree holds; pushFenceReading asks about those by the
  // files that had to go for them to exist.
  assert.deepEqual(observed.filter(path => !certified(path) && !asks(path) && !extra.some(other => other.startsWith(`${path}/`))), []);
  for (const path of ['docs/a.md', 'elohim/eprfs/epr-cli/src/main.rs', 'scripts/ci/x.py', 'app/elohim-app/src/main.ts', 'Cargo.toml']) assert.equal(asks(path), false, path);
});

test('an undecodable or twice-listed path is refused before any class is read', () => {
  const diff = (ranged, minted = '') => (_, args) => ({ status: 0, stdout: args[0] === 'diff' ? (args.at(-2) === mint ? minted : ranged)
    : args[0] === 'show' ? (args[1].endsWith(FENCE_SCOPE_TABLE) ? TABLE_TEXT : DECLARATION_TEXT)
      : args[0] === 'cat-file' ? 'commit' : tip });
  // What the process returns for a name that is not UTF-8, decoded as every reader here decodes it.
  const undecodable = Buffer.concat([Buffer.from(':100644 100644 a b M\0docs/'), Buffer.from([0xff, 0xfe]), Buffer.from('.md\0')]).toString('utf8');
  const link = `:120000 120000 a b M\0docs/a.md\0${raw(['docs/a.md'])}`;
  for (const [text, why] of [[undecodable, 'changed path undecodable'], [link, 'changed path listed twice']]) {
    const reading = push([], { spawn: diff(text) });
    assert.deepEqual([reading.answer, reading.step, reading.reason], ['would-refuse', 'destination', why]);
    assert.deepEqual([push([], { spawn: diff(raw([SUITE_LIST]), text) }).step, push([], { spawn: diff(raw([SUITE_LIST]), text) }).reason],
      ['mint', `row minted across an unreadable range at ${mint}: ${why}`]);
  }
});

test('suite-reads.json and the gate tests are per-gate because the orchestrator keys bind them', () => {
  const matcher = viewMatcher(own('suite-reads.json'));
  const paths = [SUITE_LIST, `${O}gate-tap.test.mjs`];
  for (const path of paths) {
    assert.equal(keyedPath(path, { matcher }, 'gate'), true, `${path} in the named suite's key`);
    assert.equal(keyedPath(path, { dir: 'genesis/orchestrator' }, 'gate-tree'), true, `${path} in the tree gate's key`);
    assert.equal(keyedPath(path, inputs, '_gate-doorway'), false, `${path} in no other gate's`);
  }
  assert.equal(said(push(paths, { inputs: { matcher }, inventory: () => inventory(paths) })), `would admit (K: ${paths[0]})`);
  assert.equal(said(push(paths)), 'would admit (not run or keyed by this gate)');
});

test('a source glob is not proof that a key binds a program', () => {
  const globbed = { ...inputs, sources: ['scripts/**/*.json', 'scripts/**'], steps: [{ sources: ['**'] }] };
  assert.equal(keyedPath('scripts/ci/publish_eprfs.py', globbed, 'gate'), false);
  assert.equal(keyedPath('scripts/ci/publish_eprfs.py', globbed, '_gate-eprfs'), true);
  assert.equal(keyedPath('scripts/ci/publish_eprfs.py', { ...inputs, reads: { scope: 'paths', oids: [{ path: 'scripts/ci' }] } }, null), true);
});

test('the reader release must be on the destination, for every fenced push', () => {
  const unpublished = { cid: 'release', commit: local };
  // SUB only, and signed: the release was built from a commit only local dev holds.
  const crossing = push([FETCH], { reader: unpublished, binding: () => true });
  assert.equal(said(crossing), `would refuse: substrate, reader release release from ${local} not on the destination`);
  assert.deepEqual([crossing.reader, crossing.source], ['release', local]);
  // H2: with no SUB path in the range, too.
  assert.equal(said(push([SUITE_LIST], { reader: unpublished })), `would refuse: reader release release from ${local} not on the destination`);
  assert.equal(said(push([SUITE_LIST], { reader: null })), 'would refuse: reader provenance unavailable');
});

test('a row stands only where the judge and this gate\'s programs are the candidate\'s', () => {
  const different = `would refuse: row minted under different machinery at ${mint}`;
  assert.equal(said(push([SUITE_LIST], { inventory: id => inventory([], id === mint ? 'other' : 'same') })), different);
  assert.equal(said(push([SUITE_LIST], { minted: [`${O}gate-evidence.mjs`] })), different);
  assert.equal(said(push([SUITE_LIST], { minted: ['elohim/eprfs/epr-cli/src/peer/signed_build.rs'] })), different);
  assert.equal(said(push([SUITE_LIST], { minted: [PEER] })), 'would refuse: substrate, legacy row');
  assert.equal(push([SUITE_LIST], { minted: ['docs/a.md', `${O}gate-tap.test.mjs`] }).answer, 'would-admit');
  assert.match(said(push([SUITE_LIST], { candidates: [green] })), /minting commit unavailable/);
  // The search goes on past a row that fails, and the first cause is the one said.
  const rows = [{ ...green, commit: local }, { ...green, commit: mint }];
  const second = push([SUITE_LIST], { candidates: rows, inventory: id => inventory([], id === local ? 'other' : 'same') });
  assert.deepEqual([second.answer, second.mint], ['would-admit', mint]);
});

test('today\'s per-gate checks and admission still decide after the per-gate rule', () => {
  let governed;
  const ordinary = (_base, _read, drop) => { governed = drop; return { changed: true, why: 'gate recipe program changed: x', paths: ['x'] }; };
  assert.equal(said(push([SUITE_LIST, 'x'], { ordinary })), 'would refuse: gate recipe program changed: x');
  assert.deepEqual([...governed], [SUITE_LIST]);
  assert.equal(withoutPaths(raw([SUITE_LIST, 'x']), governed), raw(['x']));
  assert.equal(said(push([SUITE_LIST], { eligible: () => false })), 'would refuse: ordinary reuse checks failed');
  assert.equal(said(push([SUITE_LIST], { admit: () => ({ admit: false, reason: 'denied' }) })), 'would refuse: denied');
});

test('the destination is the one branch pushed: main by its own tip, a new or second branch by none', () => {
  assert.equal(pushDestination(refs, head), tip);
  assert.equal(pushDestination(`refs/heads/main ${head} ${local}`, head), local);
  assert.equal(pushDestination(`refs/notes/x ${local} ${tip}\n${refs}`, head), tip);
  for (const bad of ['', undefined, `${refs}\n${refs}`, `${refs}\nrefs/heads/other ${local} ${tip}`,
    refs.replace(tip, '0'.repeat(40)), refs.replace(head, mint)]) assert.equal(pushDestination(bad, head), null, String(bad));
  const main = push([SUITE_LIST], { env: { GATE_PUSH_REFS: `refs/heads/main ${head} ${local}` }, at: local });
  assert.equal(main.tip, local);
  assert.equal(said(push([SUITE_LIST], { env: { GATE_PUSH_REFS: refs.replace(tip, '0'.repeat(40)) } })), 'would refuse: destination unavailable');
  for (const { args, env } of push([SUITE_LIST]).asked()) {
    assert.deepEqual([env.GIT_NO_REPLACE_OBJECTS, env.GIT_GRAFT_FILE], ['1', '/dev/null'], args[0]);
    if (args[0] === 'diff') assert.ok(args.includes('--ignore-submodules=none') && args.includes('--no-renames'));
  }
});

test('the ledger step carries every field the ruling names, in the one free-text column', () => {
  const reading = push([SUITE_LIST]);
  const [name, kind, answer, paths, pairs, ...rest] = fenceScopeStep(project, reading).split(':');
  assert.deepEqual([name, kind, answer, decodeURIComponent(paths), rest], [project, 'fence-scope', 'would-admit', `U:${SUITE_LIST}`, []]);
  assert.deepEqual(Object.fromEntries(pairs.split(';').map(pair => pair.split('=').map(decodeURIComponent))),
    { step: 'per-gate', T: tip, b: base, c: head, mint, reader: 'release', source: tip });
  assert.match(fenceScopeLine(project, reading), new RegExp(`\\[T=${tip} b=${base} c=${head} mint=${mint} reader=release source=${tip}\\]$`));
  // Kept by the bytes of the whole row, whatever the count or the encoding: forty of these paths are
  // 73 KB, over the native reader's 64 KiB row limit, and a row over it is lost whole.
  const row = step => JSON.stringify({ measure: 'gate-step-reading@1', run_id: 'r'.repeat(200), step, parent: project });
  for (const [count, name] of [[5000, 'x'.repeat(200)], [40, '\u00e9'.repeat(300)], [1, '\u00e9'.repeat(20_000)]]) {
    const all = Array.from({ length: count }, (_, i) => `K:${name}${i}`);
    const step = fenceScopeStep(project, { ...reading, paths: all }, row);
    assert.ok(Buffer.byteLength(row(step)) <= FENCE_ROW_BYTES && FENCE_ROW_BYTES < 64 * 1024, `${count}`);
    const [, , said, listed, fields] = step.split(':');
    assert.deepEqual([said, fields], ['would-admit', pairs], 'the deciding fields stay');
    const kept = listed.split(',');
    assert.equal(kept.pop(), `+${count - kept.length}`);
    assert.deepEqual(kept.map(decodeURIComponent), all.slice(0, kept.length));
    assert.equal(kept.length > 0, count > 1);
  }
  const cut = unobservedFence({ env: { GATE_PUSH_REFS: refs }, head, why: 'budget (15000 ms exhausted)' });
  assert.equal(fenceScopeLine(project, cut), `[gate] fixture fence-scope (shadow): unobserved: budget (15000 ms exhausted) [T=${tip} c=${head}]`);
  assert.match(fenceScopeStep(project, cut), /^fixture:fence-scope:unobserved:none:step=unobserved;T=b+;c=a+;why=budget/);
});

test('a changed-path diff that fails is unavailable, not empty', () => {
  const failedDiff = (_command, args) => (args[0] === 'merge-base'
    ? { status: 0, stdout: 'base\n' }
    : { status: 128, stdout: '', stderr: 'fatal: bad object' });
  assert.deepEqual(pushRange({ root: '/fixture-failed-diff', gateCommit: 'head', spawn: failedDiff }),
    { base: 'base', files: [], unavailable: true });
  assert.throws(() => push([], { spawn: (_, args) => (args[0] === 'merge-base' ? { status: 0, stdout: base } : { status: 128, stdout: '' }) }),
    /unreadable diff/);
});

test('a shadow cut is never remembered as a fact the live fence would read', () => {
  const run = (command, args) => (command === 'git' ? { status: 0, stdout: args[0] === 'rev-parse' ? local : 'gate:\n' }
    : { status: 0, stdout: args[0] === '--version' ? 'just 1' : '{"recipes":{"gate":{}}}' });
  const names = spawn => recipeNamesAt('/cut', head, { run: spawn, justBin: 'just' });
  for (const cut of [() => { throw new Error('budget 1 ms exhausted'); },
    () => ({ status: null, error: Object.assign(new Error('timed out'), { code: 'ETIMEDOUT' }) })]) {
    // Cut at the first git read, and at the just dump behind it.
    for (const stage of [cut, (command, ...rest) => (command === 'git' ? run(command, ...rest) : cut())]) {
      clearRecipeKeyCache();
      assert.ok(names(cutAsBudget(stage)).why);
      assert.deepEqual(names(run), { names: ['gate'] });
    }
  }
  clearRecipeKeyCache();
});

test('the shadow leaves decideReuse decision objects unchanged', () => {
  const evidence = { key, project, rows: [], unverifiable: [], dirty: false };
  const context = { mode: 'off', enabled: true, selfId: 'self', selectorCheck: () => ({ ok: true }) };
  const before = decideReuse({ name: project }, evidence, context);
  const snapshot = structuredClone(before);
  assert.equal(push([SUITE_LIST]).answer, 'would-admit');
  assert.deepEqual(before, snapshot);
  assert.deepEqual(decideReuse({ name: project }, evidence, context), snapshot);
});

test('under a crossing change only a bound row stands, and a refused build note contests on every range', () => {
  const crossing = PEER;
  assert.equal(said(push([crossing])), 'would refuse: substrate, legacy row');
  assert.equal(said(push([crossing], { candidates: [{ ...green, commit: mint, derivation: {} }] })), 'would refuse: substrate, derivation mismatch');
  const typed = push([crossing, SUITE_LIST], { candidates: [{ ...green, commit: local }, { ...green, commit: mint, derivation: {} }],
    binding: row => row.derivation != null });
  assert.deepEqual([typed.reason, typed.mint, said(typed)],
    ['bound', mint, `would admit (signed row over substrate: ${crossing}; not run or keyed by this gate)`]);

  // F1r-long-gates: a sibling row that carries a signed brit build note.
  const self = 'aa'.repeat(32);
  const device = 'did:key:z6MkSibling';
  const own = { answer: 'one-device', device, rowCid: 'bafyreirow' };
  const signedBuild = { note: 'bafyreinote', signer: `ed01${'cd'.repeat(32)}`, signerBinding: 'self-named', signerRead: own, builtAt: 'x', durationMs: 1 };
  const reads = (changed, extra, selfId = self) => push(changed, {
    candidates: [{ ...green, device, commit: mint, ...extra }], noted: row => signedBuildBinding(row, selfId).ok,
  });
  // The ruled answer is a refusal (only a typed row stands); the note is a marker beside it.
  const bound = reads([crossing], { signedBuild });
  assert.deepEqual([bound.answer, bound.reason, bound.note], ['would-refuse', 'substrate, legacy row', 'bound-build-note']);
  assert.match(fenceScopeLine(project, bound), /would refuse: substrate, legacy row .*\(experimental: .* no part of the answer\)$/);
  assert.match(fenceScopeStep(project, bound), new RegExp(`^${project}:fence-scope:would-refuse:.*;note=bound-build-note$`));
  // The same where only the minting range crosses.
  const behind = push([SUITE_LIST], { minted: [crossing], candidates: [{ ...green, device, commit: mint, signedBuild }], noted: row => signedBuildBinding(row, self).ok });
  assert.deepEqual([behind.answer, behind.reason, behind.note], ['would-refuse', 'substrate, legacy row', 'bound-build-note']);
  // Every signer must read as the row's own device, the device's own key included.
  const signedAs = patch => reads([crossing], { signedBuild: { ...signedBuild, ...patch } });
  assert.equal(signedAs({ signerBinding: 'device-key' }).note, 'bound-build-note');
  for (const signerBinding of ['device-key', 'self-named']) for (const signerRead of [undefined, null, { answer: 'unbound-signer' }, { ...own, device: 'did:key:z6MkOther' }, { ...own, device: undefined },
    { answer: 'contested', devices: [device], rowCids: ['a', 'b'] }, { ...own, answer: 'new' }]) {
    const read = signedAs({ signerBinding, signerRead });
    assert.deepEqual([read.reason, read.note], ['substrate, legacy row', undefined], `${signerBinding} ${JSON.stringify(signerRead)}`);
  }
  assert.equal(signedAs({ signerBinding: 'channel-claim' }).note, undefined, 'a derivation label is no reading of a note');
  assert.equal(reads([crossing], { signedBuild: { ...signedBuild, signerRead: { answer: 'one-device' } }, device: undefined }).note, undefined);
  // A range that asks for no binding admits as before: the note is not what it rests on.
  const plain = reads([SUITE_LIST], { signedBuild });
  assert.deepEqual([plain.answer, plain.reason, plain.note], ['would-admit', 'bound', undefined]);
  assert.equal(fenceScopeStep(project, plain).split(':')[2], 'would-admit');
  // Absent, held and own-key notes mark nothing.
  for (const [extra, selfId] of [[{}, self], [{ signedBuildRefused: 'held: note epoch 4' }, self],
    [{ signedBuild }, 'cd'.repeat(32)], [{ signedBuild }, null], [{ signedBuild: { ...signedBuild, signerBinding: 'new' } }, self],
    [{ signedBuild: { ...signedBuild, signer: 'ed01' } }, self]]) {
    const read = reads([crossing], extra, selfId);
    assert.deepEqual([read.reason, read.note], ['substrate, legacy row', undefined], JSON.stringify([extra, selfId]));
  }
  // A refused note contests the row on every range; cargo-lint.mjs is in every key.
  for (const changed of [[`${O}cargo-lint.mjs`], [SUITE_LIST], [crossing]]) {
    for (const cause of ['signed-red: the note is authentic', 'signature-invalid', 'commit-mismatch: x']) {
      const contested = reads(changed, { signedBuildRefused: cause });
      assert.deepEqual([contested.answer, contested.reason], ['would-refuse', 'no uncontested sibling green'], `${changed} ${cause}`);
    }
  }
  // A held note reads as absent: the K-only range answers exactly as for a row without one.
  assert.equal(reads([`${O}cargo-lint.mjs`], {}).answer, 'would-admit');
  assert.deepEqual(reads([`${O}cargo-lint.mjs`], { signedBuildRefused: 'held: note epoch 4' }), reads([`${O}cargo-lint.mjs`], {}));
  assert.equal(signedBuildRefusal({ signedBuildRefused: 'held: x' }), null);
});
