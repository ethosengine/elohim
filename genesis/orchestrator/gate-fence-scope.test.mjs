import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

import { COMPILER_GATE_INPUTS, RECIPE_PROGRAMS, SIBLING_REUSE_GOVERNANCE_PATHS } from './gate-governance-paths.mjs';
import { governanceChangeAt, governanceRanges, heldDerivation } from './gate-evidence.mjs';
import { grantAdmission } from './gate-grant.mjs';
import { LEGACY_ALL } from './gate-inputs.mjs';
import { decideReuse, pushRange, reuseSelector } from './gate-runner.mjs';
import { clearRecipeKeyCache, recipeClosureAt, recipeNamesAt, withPrivateRecipeState } from './gate-recipe-key.mjs';
import { SUITE_LIST, viewMatcher } from './suite-inventory.mjs';
import {
  BOOTSTRAP_DECLARATION, FENCE_ROW_BYTES, FENCE_SCOPE_TABLE, certifiedPaths, fenceClass, fenceScopeLine, fenceScopeStep, keyedPath,
  literalImportClosure, parseFenceScopeTable, pushDestination, pushFenceReading, readDestinationFenceScope,
  NO_NATIVE_ANSWER, cutAsBudget, pushedBranch, resetFenceScopeCache, signedBuildBinding, signedBuildRefusal, tableClass, unobservedFence, withoutPaths,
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
const OIDS = `${'1'.repeat(40)} ${'2'.repeat(40)}`;
const raw = names => names.map(p => `:100644 100644 ${OIDS} M\0${p}\0`).join('');
const inventory = (programs = [], digest = 'same') => ({
  programs: { digest, paths: programs, lookupInventory: {}, unresolved: [], unavailable: false },
  // The certified half names every governance file, as the real one does.
  bootstrap: { paths: [...programs, `${O}suite-reads.json`, `${O}gate-doorway.sh`], digest: 'certified', unresolved: [], unavailable: false },
});

/** What the native check says of these changed paths: it knows the table's sections and nothing else. */
function honest(changed) {
  const of = kind => changed.filter(path => tableClass(path, destination) === kind);
  const lists = { judge: of('DEC'), verifier: of('VERIFIER'), grant: of('GRANT'), substrate: of('SUB'), checkout: [] };
  for (const [list, step, why] of [['judge', 'shared-judge', 'shared judge'], ['verifier', 'verifier', 'verifier code'], ['grant', 'grant', 'grant policy']]) {
    if (lists[list].length) return { base, answer: 'whole-push', step, why: `${why} ${lists[list][0]}`, ...lists };
  }
  return { base, answer: 'judge-unchanged', step: 'none', why: '', ...lists };
}

/** Today's fence as the live decision ran it: its answers, handed to the reading that marks a failed one. */
const asLive = (told, spawn) => (command, args, options) => told(command, args, spawn(command, args, { ...options, live: true }));

/** One push through the rule, every object read answered from the arguments. */
function push(changed, { minted = [], text = TABLE_TEXT, ...extra } = {}) {
  resetFenceScopeCache();
  const asked = [];
  const reading = pushFenceReading({
    head, project, key, inputs, candidates: [{ ...green, commit: mint }], reader: { cid: 'release', commit: tip },
    root: '/binding', env: { GATE_FENCE_REFS: refs }, inventory: () => inventory(), eligible: () => true,
    ordinary: () => ({ changed: false }), admit: () => ({ admit: true }), binding: () => false, noted: () => false, held: row => heldDerivation(row) != null, rewritten: () => false, versionLost: () => false,
    ranges: told => governanceRanges('/binding', head, (extra.env ?? { GATE_FENCE_REFS: refs }).GATE_FENCE_REFS, asLive(told, extra.spawn ?? answers)),
    native: () => ({ answer: honest(changed) }),
    spawn: answers, ...extra,
  });
  function answers(_, args, options) {
      asked.push({ args, env: options.env, live: options.live });
      const ok = stdout => ({ status: 0, stdout });
      if (args[0] === 'show') {
        assert.ok(args[1].startsWith(`${extra.at ?? tip}:`), `read at the destination only: ${args[1]}`);
        if (args[1].endsWith(FENCE_SCOPE_TABLE)) return text === null ? { status: 128, stdout: '' } : ok(text);
        return args[1].endsWith(BOOTSTRAP_DECLARATION) ? ok(DECLARATION_TEXT) : { status: 128, stdout: '' };
      }
      if (args[0] === 'ls-tree') return ok('');
      if (args[0] === 'merge-base') return ok(args[1] === local ? base : args[1] === tip && args[2] === tip ? tip : base);
      if (args[0] === 'diff') return ok(raw(args.at(-2) === mint ? minted : changed));
      return ok(`${options.input?.trim()} commit 1\n`);
  }
  return Object.defineProperty(reading, 'asked', { value: () => asked, enumerable: false });
}
const said = reading => fenceScopeLine(project, reading).trimEnd().replace(/^.*\(shadow\): /, '');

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
    assert.deepEqual([reading.step, reading.native], ['native-shared-judge', 'whole-push']);
  }
  assert.equal(said(push(['elohim/eprfs/epr-cli/src/flow/carry/admit.rs'], whole)),
    'would refuse: grant policy elohim/eprfs/epr-cli/src/flow/carry/admit.rs');
  assert.equal(said(push(['elohim/eprfs/epr-cli/src/peer/signed_build.rs'], whole)),
    'would refuse: verifier code elohim/eprfs/epr-cli/src/peer/signed_build.rs');
  // A module pin and a link are certified by mode.
  const pin = native => push([], { native: () => ({ answer: { ...honest([]), ...native } }), spawn: (_, args) => ({ status: 0, stdout: args[0] === 'diff' ? `:160000 160000 ${OIDS} M\0elohim/brit\0`
    : args[0] === 'show' ? (args[1].endsWith(FENCE_SCOPE_TABLE) ? TABLE_TEXT : DECLARATION_TEXT) : args[0] === 'ls-tree' ? '' : args[2] === tip ? tip : base }) });
  assert.equal(said(pin({ answer: 'whole-push', step: 'shared-judge', why: 'shared judge elohim/brit', judge: ['elohim/brit'] })), 'would refuse: shared judge elohim/brit');
  assert.equal(said(pin({})), 'unobserved: native and script readings disagree: elohim/brit');
  // Governed or certified and in no section: the native check does not name it, and it is the judge all the same.
  const governed = push(['elohim/ark/cli/src/main.rs'], whole);
  assert.deepEqual([said(governed), governed.step, governed.native], ['would refuse: shared judge elohim/ark/cli/src/main.rs', 'shared-judge', 'judge-unchanged']);
});

test('the candidate table is never read, and an unreadable one at the destination holds the fence', () => {
  for (const text of [null, '{"version":1}']) {
    const refused = push([SUITE_LIST], { text, native: () => ({ answer: { ...honest([]), answer: 'whole-push', step: 'table', why: 'table unusable' } }) });
    assert.deepEqual([refused.answer, refused.step, refused.reason, refused.paths], ['would-refuse', 'native-table', 'table unusable', [FENCE_SCOPE_TABLE]]);
    // A native check that could use a table this side cannot is not believed either.
    assert.equal(said(push([SUITE_LIST], { text })), `unobserved: native and script readings disagree: ${FENCE_SCOPE_TABLE}`);
  }
  resetFenceScopeCache();
  const asked = [];
  const read = readDestinationFenceScope({ root: '/fixture-destination', spawn: (_command, args) => {
    asked.push(args[1]);
    return { status: 0, stdout: args[1].endsWith(FENCE_SCOPE_TABLE) ? TABLE_TEXT : DECLARATION_TEXT };
  } });
  assert.deepEqual(asked, [`origin/dev:${FENCE_SCOPE_TABLE}`, `origin/dev:${BOOTSTRAP_DECLARATION}`]);
  assert.equal(read.certified('.gitmodules'), true);
  assert.throws(() => certifiedPaths('{}'), /incomplete/);
  // A table that could not be read is not an absent one: the reading fails, and the next gate asks again.
  resetFenceScopeCache();
  let healthy = false;
  const flaky = (_command, args) => (args[0] === 'ls-tree' ? { status: 0, stdout: `100644 blob ${'1'.repeat(40)}\t${FENCE_SCOPE_TABLE}\0` }
    : !healthy ? { status: 128, stdout: '' } : { status: 0, stdout: args[1].endsWith(FENCE_SCOPE_TABLE) ? TABLE_TEXT : DECLARATION_TEXT });
  const again = () => readDestinationFenceScope({ root: '/fixture-destination', spawn: flaky });
  assert.throws(again, /unreadable at the destination/);
  healthy = true;
  assert.equal(again().state, 'read');
});

test('generated files, documents and ordinary sources are not classified and ask for no reading', () => {
  const plain = ['app/elohim-app/src/app/generated/p2p-status-view.ts', 'genesis/docs/a.md', 'crates/elohim-address/src/lib.rs'];
  const none = push(plain);
  assert.deepEqual([none.answer, none.paths, said(none)], ['not-applicable', [], ''], 'a ledger row, and no line');
  // Not even a name the bootstrap reader would certify: the live per-gate check compares those itself.
  assert.equal(push(['json.py'], { inventory: () => assert.fail('no inventory is read') }).answer, 'not-applicable');
  const beside = push([...plain, `${O}suite-reads.json`]);
  assert.deepEqual([beside.answer, beside.paths], ['proposed-admit', [`U:${O}suite-reads.json`]]);
});

test('a certified path is this gate\'s machinery only when its own recipe runs it', () => {
  const doorway = `${O}gate-doorway.sh`;
  // Every inventory certifies the script. Only the gate whose recipe runs it, and does not key it, refuses.
  assert.equal(said(push([doorway])), 'proposed admit (not run or keyed by this gate)');
  assert.equal(said(push([doorway], { inventory: () => inventory([doorway]) })), `would refuse: machinery outside the key ${doorway}`);
  assert.equal(said(push([doorway], { inventory: () => inventory([doorway]), recipe: '_gate-doorway' })), `proposed admit (K: ${doorway})`);
  assert.equal(said(push([doorway], { inputs: { ...inputs, reads: null } })), `would refuse: incomplete coverage ${doorway}`);
  for (const broken of [{ ...inventory(), programs: { ...inventory().programs, digest: null, unresolved: ['x'] } },
    { digest: 'joined only', paths: [] },     { ...inventory(), bootstrap: { ...inventory().bootstrap, digest: null } },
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
      [head, /^would refuse: incomplete coverage/], [mint, /^would refuse: inventory at c+ incomplete/]]) {
      const read = id => (id === at ? { ...inventory(), bootstrap: { ...inventory().bootstrap, ...broken } } : inventory());
      assert.match(said(push([SUITE_LIST], { inventory: read })), why, JSON.stringify([broken, at[0]]));
    }
  }
  // A certified path no class names, in the minting range alone.
  const late = id => (id === mint ? { ...inventory(), bootstrap: { ...inventory().bootstrap, paths: ['tools/late.py'] } } : inventory());
  assert.equal(said(push([SUITE_LIST], { minted: ['tools/late.py'], inventory: late })), 'would refuse: row minted under unclassed certified path tools/late.py');
  assert.equal(push([SUITE_LIST], { minted: ['tools/other.py'], inventory: late }).answer, 'proposed-admit');
});

test('an undecodable or twice-listed path is refused before any class is read', () => {
  const diff = (ranged, minted = '') => (_, args) => ({ status: 0, stdout: args[0] === 'diff' ? (args.at(-2) === mint ? minted : ranged)
    : args[0] === 'show' ? (args[1].endsWith(FENCE_SCOPE_TABLE) ? TABLE_TEXT : DECLARATION_TEXT)
      : args[0] === 'cat-file' ? `${mint} commit 1\n` : args[0] === 'ls-tree' ? '' : args[1] === args[2] ? tip : base });
  // What the process returns for a name that is not UTF-8, decoded as every reader here decodes it.
  const undecodable = Buffer.concat([Buffer.from(`:100644 100644 ${OIDS} M\0docs/`), Buffer.from([0xff, 0xfe]), Buffer.from('.md\0')]).toString('utf8');
  const link = `:120000 120000 ${OIDS} M\0docs/a.md\0${raw(['docs/a.md'])}`;
  for (const [text, why] of [[undecodable, 'changed path undecodable'], [link, 'changed path listed twice']]) {
    // In the push's range, and in the range since a row was made, where a healthy second row must not be tried.
    for (const [ranged, minted] of [[text, ''], [raw([SUITE_LIST]), text]]) {
      const reading = push([], { spawn: diff(ranged, minted), candidates: [{ ...green, commit: mint }, { ...green, commit: local }] });
      assert.deepEqual([reading.answer, reading.step, reading.reason], ['would-refuse', 'read', `a read did not finish: git diff (${why})`]);
    }
  }
});

test('a names list the live selector would read otherwise is no answer', () => {
  const asks = minted => push([SUITE_LIST], { minted,
    eligible: (row, run) => run('git', ['diff', '--name-only', '--end-of-options', row.commit, head], {}).status === 0 });
  const long = n => Array.from({ length: n }, (_, i) => `docs/${String(i).padStart(1018, '0')}`); // 1024 bytes a line
  for (const minted of [['docs/a b.md'], long(960)]) assert.equal(asks(minted).answer, 'proposed-admit');
  for (const minted of [['.github/a"b.md'], ['docs/a\\b.md'], ['docs/caf\u00e9.md'], ['docs/a\tb.md'], ['docs/a\nb.md'], [...long(960), 'x']]) {
    const reading = asks(minted);
    assert.deepEqual([reading.answer, reading.step, reading.reason],
      ['would-refuse', 'read', 'a read did not finish: git diff (a range that has no full answer)'], minted.at(-1));
  }
});

test('a range the live check cannot read is not read here', () => {
  const limits = [];
  const spawn = diff => (_, args, options) => {
    if (args[0] === 'diff') limits.push(options.maxBuffer);
    const stdout = args[0] === 'diff' ? diff : args[0] === 'show' ? (args[1].endsWith(FENCE_SCOPE_TABLE) ? TABLE_TEXT : DECLARATION_TEXT)
      : args[0] === 'cat-file' ? `${mint} commit 1\n` : args[0] === 'ls-tree' ? '' : args[1] === args[2] ? tip : base;
    return Buffer.byteLength(stdout) > (options.maxBuffer ?? 1024 * 1024) ? { status: null, stdout, error: Error('ENOBUFS') } : { status: 0, stdout };
  };
  const many = n => raw([SUITE_LIST, ...Array.from({ length: n }, (_, i) => `docs/${String(i).padStart(1000, '0')}`)]);
  const live = text => governanceChangeAt({ root: '/r', base: mint, head, spawn: spawn(text), project: { run: {} } }).why;
  assert.equal(live(many(16000)), 'governance diff unavailable');
  const reading = push([], { spawn: spawn(many(16000)) });
  assert.deepEqual([reading.answer, reading.reason], ['would-refuse', 'a read did not finish: git diff (ENOBUFS)']);
  assert.equal(live(many(10)), `governance-class change: ${SUITE_LIST}`);
  assert.equal(new Set(limits).size, 1, 'both ask with one limit');
});

test('suite-reads.json and the gate tests are per-gate because the orchestrator keys bind them', () => {
  const matcher = viewMatcher(own('suite-reads.json'));
  const paths = [SUITE_LIST, `${O}gate-tap.test.mjs`];
  for (const path of paths) {
    assert.equal(keyedPath(path, { matcher }, 'gate'), true, `${path} in the named suite's key`);
    assert.equal(keyedPath(path, { dir: 'genesis/orchestrator' }, 'gate-tree'), true, `${path} in the tree gate's key`);
    assert.equal(keyedPath(path, inputs, '_gate-doorway'), false, `${path} in no other gate's`);
  }
  assert.equal(said(push(paths, { inputs: { matcher }, inventory: () => inventory(paths) })), `proposed admit (K: ${paths[0]})`);
  assert.equal(said(push(paths)), 'proposed admit (not run or keyed by this gate)');
});

test('a source glob is not proof that a key binds a program', () => {
  const globbed = { ...inputs, sources: ['scripts/**/*.json', 'scripts/**'], steps: [{ sources: ['**'] }] };
  assert.equal(keyedPath('scripts/ci/publish_eprfs.py', globbed, 'gate'), false);
  assert.equal(keyedPath('scripts/ci/publish_eprfs.py', globbed, '_gate-eprfs'), true);
  assert.equal(keyedPath(COMPILER_GATE_INPUTS[0], { ...globbed, unnamed: [COMPILER_GATE_INPUTS[0]] }, 'gate'), false, 'keyed without its bytes');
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
  assert.equal(push([SUITE_LIST], { minted: ['docs/a.md', `${O}gate-tap.test.mjs`] }).answer, 'proposed-admit');
  assert.match(said(push([SUITE_LIST], { candidates: [green] })), /minting commit unavailable/);
  // The search goes on past a row that fails, and the first cause is the one said.
  const rows = [{ ...green, commit: local }, { ...green, commit: mint }];
  const second = push([SUITE_LIST], { candidates: rows, inventory: id => inventory([], id === local ? 'other' : 'same') });
  assert.deepEqual([second.answer, second.mint], ['proposed-admit', mint]);
});

test('only a refusal decided from finished reads tries the next row', () => {
  const rows = [{ ...green, commit: local }, { ...green, commit: mint }];
  const git = answer => ({ spawn: (_, args, options) => {
    const asked = answer(args, options);
    if (asked) return asked;
    const stdout = args[0] === 'show' ? (args[1].endsWith(FENCE_SCOPE_TABLE) ? TABLE_TEXT : DECLARATION_TEXT)
      : args[0] === 'cat-file' ? `${options.input.trim()} commit 1\n` : args[0] === 'diff' ? raw(args.at(-2) === base ? [SUITE_LIST] : []) : args[0] === 'ls-tree' ? '' : tip;
    return { status: 0, stdout: args[0] === 'merge-base' && [head, 'origin/dev'].includes(args[2]) ? base : stdout };
  } });
  const presence = answer => git((args, options) => args[0] === 'cat-file' && options.input.trim() === local && answer);
  const error = Object.assign(new Error('timed out'), { code: 'EBUDGET' });
  const lost = {
    'presence, cut': presence({ status: null, error }),
    'presence, signal': presence({ status: null, signal: 'SIGKILL', stdout: '' }),
    'presence, error': presence({ status: 128, stdout: '' }),
    'presence, damaged object': presence({ status: 0, stdout: `${local} missing\n`, stderr: 'error: inflate: data stream error' }),
    'presence, no size': presence({ status: 0, stdout: `${local} commit ` }),
    'presence, no such answer': presence({ status: 0, stdout: `${local} bad\n` }),
    'presence, no such type': presence({ status: 0, stdout: `${local} bad 123\n` }),
    'minting range': git(args => args[0] === 'diff' && args.at(-2) === local && { status: 128, stdout: '' }),
    'inventory at the mint': { ...git(() => null), inventory: id => (id === local
      ? { ...inventory(), bootstrap: { ...inventory().bootstrap, unavailable: true } } : inventory()) },
    'a spawn inside the selector': { ...git(args => args[0] === 'selector' && { status: null, error }),
      eligible: (row, run) => row.commit !== local || run('rakia', ['selector']).status === 0 },
    'a bootstrap blob missing at the mint': { ...git(() => null), inventory: id => (id === local
      ? { ...inventory(), bootstrap: { ...inventory().bootstrap, digest: null, unresolved: ['unreadable bootstrap blob: x'] } } : inventory()) },
    'a just --version that failed': { ...git(() => null), versionLost: () => true, step: 'read' },
  };
  for (const [name, extra] of Object.entries(lost)) {
    const reading = push([SUITE_LIST], { candidates: rows, ...extra });
    assert.deepEqual([reading.answer, reading.step, reading.mint], ['would-refuse', 'read', local], name);
    assert.match(fenceScopeStep(project, reading), /:step=read;.*;why=./, name);
  }
  // Today's per-gate check is shown the range that was classed. A second answer from the program, whatever
  // it says, is never asked for, and a question about another range is a failed read.
  for (const second of ['', 'garbage', raw(['docs/other.md']), raw([SUITE_LIST, SUITE_LIST])]) {
    let ranges = 0;
    let shown = null;
    push([SUITE_LIST], { candidates: rows, ...git(args => args[0] === 'diff' && args.at(-2) === base && (ranges += 1) > 1 && { status: 0, stdout: second }),
      ordinary: (from, run) => { shown = run('git', ['diff', '--raw', from, head], {}).stdout; return { changed: false }; } });
    assert.deepEqual([shown, ranges], [raw([SUITE_LIST]), 1]);
  }
  // A row minted at the merge base asks for the push's own range again, and two rows share a mint.
  for (const [again, at] of [[args => args[0] === 'diff' && args.at(-2) === base, base], [args => args[0] === 'cat-file', mint]]) {
    let count = 0;
    const row = { ...green, commit: at };
    const eligible = [];
    const reading = push([SUITE_LIST], { candidates: [row, { ...row }], ...git(args => again(args) && (count += 1) > 1 && { status: 0, stdout: '' }),
      eligible: (_row, run) => eligible.push(run('git', ['diff', '--name-only', '--end-of-options', at, head], {}).stdout) > 0 });
    assert.deepEqual([reading.answer, count], ['proposed-admit', 1]);
    assert.deepEqual(eligible, [at === base ? `${SUITE_LIST}\n` : '']);
  }
  for (const [from, to] of [[' M\0', ' Z999\0'], [' M\0', ' A\0'], [':100644', ':777777'], ['1'.repeat(40), 'a']]) {
    const damaged = push([SUITE_LIST], git(args => args[0] === 'diff' && { status: 0, stdout: raw([SUITE_LIST]).replace(from, to) }));
    assert.equal(damaged.step, 'read', `no such change: ${to}`);
  }
  // A listing that is cut, malformed or names a path twice is a failed read, whatever its reader makes of it.
  const entry = `100644 blob ${'a'.repeat(40)}\tdocs/a.md\0`;
  for (const [text, whole] of [[entry, true], ['', true], [`${entry}garbage`, false], [`${entry}garbage\0`, false], [entry + entry, false],
    [entry.replace('a'.repeat(40), 'a'), false], [entry.replace('100644', '777777'), false], [entry.replace('blob', 'tree'), false],
    [`040000 tree ${'a'.repeat(64)}\tdocs\0`, true], [`160000 commit ${'a'.repeat(40)}\tsophia\0`, true]]) {
    const listed = push([SUITE_LIST], { ...git(args => args[0] === 'ls-tree' && args[1] === '-r' && { status: 0, stdout: text }),
      inventory: (id, run) => (run('git', ['ls-tree', '-r', '-z', id], {}), inventory()) });
    assert.equal(listed.answer, whole ? 'proposed-admit' : 'would-refuse', JSON.stringify(text));
  }
  const halves = push([SUITE_LIST], { inventory: () => ({ ...inventory(), unresolved: ['inconsistent machinery input x'] }) });
  assert.match(said(halves), /would refuse: .*inconsistent machinery input x/);
  // A release built from the candidate cannot vouch for it by a second answer about the same two commits.
  const vouch = push([SUITE_LIST], { reader: { cid: 'release', commit: head },
    ...git(args => args[0] === 'merge-base' && args[1] === head && args[2] === tip && { status: 0, stdout: head }) });
  assert.equal(vouch.step, 'reader');
  // The selector asks for the names in the row's range, and is shown those, whatever a second answer would be.
  let names = null;
  const select = asked => ({ candidates: [rows[1]], ...git(args => args[0] === 'diff' && args[1] === '--raw' && args.at(-2) === mint && { status: 0, stdout: raw(['docs/a.md', ...asked]) }),
    eligible: (row, run) => { names = run('git', ['diff', '--name-only', '--end-of-options', row.commit, head], {}).stdout; return true; } });
  assert.equal(push([SUITE_LIST], select(['docs/b c.md'])).answer, 'proposed-admit');
  assert.equal(names, 'docs/a.md\ndocs/b c.md\n');
  assert.equal(push([SUITE_LIST], select(['docs/a\nb.md'])).step, 'read', 'a name the list cannot carry');
  const another = push([SUITE_LIST], { candidates: rows, ...git(() => null),
    ordinary: (_base, run) => (run('git', ['diff', '--raw', 'x', 'y'], {}), { changed: false }) });
  assert.deepEqual([another.answer, another.step], ['would-refuse', 'read']);
  // The production selector and admission reader answer no without saying whether they could read. Their
  // first no ends the reading, as live decideReuse ends at its first grant refusal.
  const selected = (oracle, status = 0) => ({ eligible: (row, run) => reuseSelector({ name: project }, head, {
    env: { PATH: '', BRIT_BIN: process.execPath }, inputs: LEGACY_ALL, log: () => {},
    spawn: (command, args, options) => (command !== 'git' ? oracle
      : args[1] === '--name-only' ? { status: row.commit === local ? status : 0, stdout: row.commit === local ? 'docs/a.md\n' : '' } : run(command, args, options)),
  })(row.commit).ok });
  const cid = `bafyrei${'a'.repeat(52)}`;
  const asked = answer => ({ admit: row => (row.commit !== local ? { admit: true } : grantAdmission({
    root: '/binding', project, closure: key, commit: local, device: 'did:key:z', env: { PATH: '' }, epr: '/epr',
    spawn: command => (command === '/epr' ? { status: 1, stdout: JSON.stringify(answer) } : { status: 128, stdout: '', stderr: 'fatal: bad object' }) })) });
  const pending = { admit: false, reason: 'exec-root-unverified', grant: cid, clause: cid, asOf: '2026-12-23T00:00:00Z', checks: [],
    execRoot: { project, closure: key, commit: local, device: 'did:key:z', execRootCommit: base } };
  for (const [name, step, extra, reason] of [
    ['selector diff exits 128', 'ordinary', selected({ status: 0, stdout: '{"affected":[]}' }, 128)],
    ['oracle exits 1', 'ordinary', selected({ status: 1, stdout: '' })],
    ['oracle prints no JSON', 'ordinary', selected({ status: 0, stdout: '{' })],
    ['execution root unreadable', 'admission', asked(pending), 'exec-root-unverified'],
    ['admission answer unreadable', 'admission', asked({}), 'admission-unreadable'],
    ['carried row', 'admission', { admit: () => ({ admit: true, reason: 'exec-root' }) }, 'carried row, which a reading does not judge'],
    ['admission denied', 'admission', asked({ admit: false, reason: 'no-grant' }), 'no-grant'],
    ['typed row not bound', 'substrate', { candidates: [{ ...rows[0], derivation: {} }, rows[1]], minted: [] }],
  ]) {
    const reading = push([SUITE_LIST], { candidates: rows, ...git(() => null), ...extra });
    assert.deepEqual([reading.answer, reading.step, reading.mint], ['would-refuse', step, local], name);
    if (reason) assert.equal(reading.reason, reason, name);
  }
  // A commit this device really does not have refuses its own row only (design 3.4), and a healthy selector passes.
  for (const extra of [presence({ status: 0, stdout: `${local} missing\n`, stderr: '' })]) {
    const reading = push([SUITE_LIST], { candidates: rows, ...extra });
    assert.deepEqual([reading.answer, reading.mint], ['proposed-admit', mint]);
  }
  // A helper may swallow a failed read and answer from what it has, so the exit itself ends the reading.
  const swallowed = run => { run('git', ['cat-file', '-t', base], {}); };
  const exits = git(args => args[1] === '-t' && { status: 128, stdout: '' });
  for (const [name, extra] of Object.entries({
    'today\'s per-gate check': { ordinary: (_base, run) => { swallowed(run); return { changed: false }; } },
    'an inventory': { inventory: (_id, run) => { swallowed(run); return inventory(); } },
    'the selector': { eligible: (_row, run) => { swallowed(run); return true; } },
    'the admission reader': { admit: (_row, run) => { swallowed(run); return { admit: true }; } },
  })) {
    const reading = push([SUITE_LIST], { candidates: rows, ...exits, ...extra });
    assert.deepEqual([reading.answer, reading.step], ['would-refuse', 'read'], name);
  }
  // Exit 1 is how `epr flow carry admit-verdict` says no; it is an answer and not a failed read.
  const denied = push([SUITE_LIST], { candidates: rows, ...git(args => args[0] === 'flow' && { status: 1, stdout: '' }),
    admit: (_row, run) => { run('/epr', ['flow', 'carry', 'admit-verdict'], {}); return { admit: false, reason: 'no-grant' }; } });
  assert.deepEqual([denied.step, denied.reason], ['admission', 'no-grant']);
  // Another carry command's exit 1 is no such answer, and a diff that is none reaches its reader whole.
  assert.equal(push([SUITE_LIST], { candidates: rows, ...git(args => args[0] === 'flow' && { status: 1, stdout: '' }),
    admit: (_row, run) => { run('/epr', ['flow', 'carry', 'show'], {}); return { admit: true }; } }).step, 'read');
  assert.equal(withoutPaths('garbage', new Set()), 'garbage');
  // One unavailable endpoint inventory is a failed read, whichever other one is merely unresolved.
  const ends = push([SUITE_LIST], { inventory: id => ({ ...inventory(), programs: { ...inventory().programs,
    ...(id === base ? { unresolved: ['computed import'] } : id === head ? { unavailable: true } : {}) } }) });
  assert.deepEqual([ends.answer, ends.step], ['would-refuse', 'read']);
  // Live reuse tries signed rows first and ends at their refusal, whatever order the store gave.
  const signed = { ...rows[0], derivation: {} };
  for (const candidates of [[signed, rows[1]], [rows[1], signed]]) {
    const reading = push([SUITE_LIST], { candidates, binding: row => row.derivation != null, ...git(() => null),
      admit: row => (row.derivation == null ? { admit: true } : { admit: false, reason: 'no-grant' }) });
    assert.deepEqual([reading.answer, reading.step, reading.mint], ['would-refuse', 'admission', local]);
  }
  const healthy = push([SUITE_LIST], { candidates: rows, ...git(() => null), ...selected({ status: 0, stdout: '{"affected":[]}' }) });
  assert.deepEqual([healthy.answer, healthy.mint], ['proposed-admit', local]);
});

test('a held typed row is absent, and a refused, red or contested one still ends the reading', () => {
  const healthy = { ...green, commit: mint };
  const held = { ...green, commit: local, derivationRefused: 'held: note epoch 4' };
  for (const candidates of [[held, healthy], [healthy, held]]) {
    const reading = push([SUITE_LIST], { candidates });
    assert.deepEqual([reading.answer, reading.mint], ['proposed-admit', mint]);
  }
  // Under crossing code the row beside it is judged as it is alone.
  assert.deepEqual(push([PEER], { candidates: [held, healthy] }), push([PEER], { candidates: [healthy] }));
  const signed = { ...healthy, derivation: {} };
  assert.equal(push([PEER], { candidates: [held, signed], binding: row => row.derivation != null }).answer, 'proposed-admit');
  for (const [name, candidates] of Object.entries({
    'only held rows': [held, { ...held, commit: mint }],
    'a refused row': [held, healthy, { ...green, commit: base, derivationRefused: 'signature-invalid' }],
    'a cause that only mentions held': [healthy, { ...held, derivationRefused: 'not held: x' }],
    'a red row': [held, healthy, { ...green, commit: base, success: false }],
    'a held row whose own verdict is red': [{ ...held, success: false }, healthy],
    'a held row whose build note is refused': [{ ...held, signedBuildRefused: 'signed-red: x' }, healthy],
  })) {
    const reading = push([SUITE_LIST], { candidates });
    assert.deepEqual([reading.answer, reading.step, reading.reason], ['would-refuse', 'row', 'no uncontested sibling green'], name);
  }
});

test('a checkout that replaces or grafts commits refuses, as the live fence does', () => {
  assert.equal(said(push([SUITE_LIST], { rewritten: () => true })), 'would refuse: this checkout replaces or grafts commits');
  // The question is asked in the checkout's own view: the reads that switch grafts off would answer it wrongly.
  push([SUITE_LIST], { rewritten: run => { assert.equal(run('git', ['show', `${tip}:x`], { env: {} }).status, 128); return false; } });
});

test('a path or an error text cannot break the line or lose the reading', () => {
  const path = `${O}gate-a\n[gate] forged\u001b[2K\u2028.mjs`;
  const line = fenceScopeLine(project, push([path]));
  assert.equal(line, `[gate] fixture fence-scope (shadow): would refuse: shared judge ${O}gate-a\\u{a}[gate] forged\\u{1b}[2K\\u{2028}.mjs\n`);
  assert.ok(fenceScopeLine(project, push([`${O}gate-${'x'.repeat(4000)}.mjs`])).length < 320);
  const cut = unobservedFence({ env: { GATE_FENCE_REFS: refs }, head, why: `${'x'.repeat(299)}\u{1f600}` });
  assert.match(fenceScopeStep(project, cut), /;why=x{299}%EF%BF%BD$/);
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
  const main = push([SUITE_LIST], { env: { GATE_FENCE_REFS: `refs/heads/main ${head} ${local}` }, at: local });
  assert.deepEqual([main.tip, main.step], [local, 'range']);
  assert.equal(said(push([SUITE_LIST], { env: { GATE_FENCE_REFS: refs.replace(tip, '0'.repeat(40)) } })), 'would refuse: destination unavailable');
  for (const { args, env, live } of push([SUITE_LIST]).asked()) {
    // The live decision's own question, whose answer the reading is only told.
    if (live) continue;
    assert.deepEqual([env.GIT_NO_REPLACE_OBJECTS, env.GIT_GRAFT_FILE], ['1', '/dev/null'], args[0]);
    if (args[0] === 'diff') assert.ok(args.includes('--ignore-submodules=none') && args.includes('--no-renames'));
  }
});

test('the ledger step carries every field the ruling names, in the one free-text column', () => {
  const reading = push([SUITE_LIST]);
  const [name, kind, answer, paths, pairs, ...rest] = fenceScopeStep(project, reading).split(':');
  assert.deepEqual([name, kind, answer, decodeURIComponent(paths), rest], [project, 'fence-scope', 'proposed-admit', `U:${SUITE_LIST}`, []]);
  assert.deepEqual(Object.fromEntries(pairs.split(';').map(pair => pair.split('=').map(decodeURIComponent))),
    { step: 'per-gate', T: tip, b: base, c: head, mint, reader: 'release', source: tip, native: 'judge-unchanged' });
  assert.equal(fenceScopeLine(project, reading), '[gate] fixture fence-scope (shadow): proposed admit (not run or keyed by this gate)\n');
  // Kept by the bytes of the whole row, whatever the count or the encoding: forty of these paths are
  // 73 KB, over the native reader's 64 KiB row limit, and a row over it is lost whole.
  const row = step => JSON.stringify({ measure: 'gate-step-reading@1', run_id: 'r'.repeat(200), step, parent: project });
  for (const [count, name] of [[5000, 'x'.repeat(200)], [40, '\u00e9'.repeat(300)], [1, '\u00e9'.repeat(20_000)]]) {
    const all = Array.from({ length: count }, (_, i) => `K:${name}${i}`);
    const step = fenceScopeStep(project, { ...reading, paths: all }, row);
    assert.ok(Buffer.byteLength(row(step)) <= FENCE_ROW_BYTES && FENCE_ROW_BYTES < 64 * 1024, `${count}`);
    const [, , said, listed, fields] = step.split(':');
    assert.deepEqual([said, fields], ['proposed-admit', pairs], 'the deciding fields stay');
    const kept = listed.split(',');
    assert.equal(kept.pop(), `+${count - kept.length}`);
    assert.deepEqual(kept.map(decodeURIComponent), all.slice(0, kept.length));
    assert.equal(kept.length > 0, count > 1);
  }
  const cut = unobservedFence({ env: { GATE_FENCE_REFS: refs }, head, why: 'budget (15000 ms exhausted)' });
  assert.equal(fenceScopeLine(project, cut), `[gate] fixture fence-scope (shadow): unobserved: budget (15000 ms exhausted)\n`);
  assert.match(fenceScopeStep(project, cut), /^fixture:fence-scope:unobserved:none:step=unobserved;T=b+;c=a+;why=budget/);
});

test('a changed-path diff that fails is unavailable, not empty', () => {
  const failedDiff = (_command, args) => (args[0] === 'merge-base'
    ? { status: 0, stdout: 'base\n' }
    : { status: 128, stdout: '', stderr: 'fatal: bad object' });
  assert.deepEqual(pushRange({ root: '/fixture-failed-diff', gateCommit: 'head', spawn: failedDiff }),
    { base: 'base', files: [], unavailable: true });
  const reading = push([], { spawn: (_, args) => (args[0] === 'merge-base' ? { status: 0, stdout: base } : { status: args[0] === 'ls-tree' ? 0 : 128, stdout: '' }) });
  assert.deepEqual([reading.answer, reading.step], ['would-refuse', 'read']);
});

test('a shadow cut is never remembered as a fact the live fence would read', () => {
  const run = (command, args) => (command === 'git' ? { status: 0, stdout: args[0] === 'rev-parse' ? local : 'gate:\n' }
    : { status: 0, stdout: args[0] === '--version' ? 'just 1' : '{"recipes":{"gate":{}}}' });
  const names = spawn => recipeNamesAt('/cut', head, { run: spawn, justBin: 'just' });
  for (const cut of [() => { throw Object.assign(new Error('budget 1 ms exhausted'), { code: 'EBUDGET' }); },
    () => ({ status: null, error: Object.assign(new Error('timed out'), { code: 'ETIMEDOUT' }) })]) {
    // Cut at the first git read, and at the just dump behind it.
    for (const stage of [cut, (command, ...rest) => (command === 'git' ? run(command, ...rest) : cut())]) {
      clearRecipeKeyCache();
      assert.ok(names(cutAsBudget(stage)).why);
      assert.deepEqual(names(run), { names: ['gate'] });
    }
  }
  clearRecipeKeyCache();
  // Only time is time.
  for (const [code, said] of [['EBUDGET', 'EBUDGET'], ['ETIMEDOUT', 'EBUDGET'], ['EACCES', 'EACCES'], [undefined, undefined]]) {
    assert.equal(cutAsBudget(() => { throw Object.assign(new Error('x'), { code }); })('x', []).error.code, said);
  }
});

// Git and `just` from memory: `text` is the justfile at every commit, and each recipe in it is one line `<name>:`.
const recipes = (text, version = 'just 1', blob = local) => (command, args) => ({ status: 0, stdout: command === 'git'
  ? (args[0] === 'rev-parse' ? blob : text)
  : args[0] === '--version' ? version
    : JSON.stringify({ recipes: Object.fromEntries([...readFileSync(args[1], 'utf8').matchAll(/^(\w+):$/gm)].map(([, name]) => [name, { body: [], dependencies: [] }])) }) });

test('a git read made in the shadow\'s recipe state is no live read, nor the other way round', () => {
  clearRecipeKeyCache();
  const names = (commit, text) => recipeNamesAt('/reads', commit, { run: recipes(text), justBin: 'just' }).names;
  assert.deepEqual(names(head, 'live:\n'), ['live']);
  withPrivateRecipeState(() => {
    assert.deepEqual(names(head, 'shadow:\n'), ['shadow'], 'the live read is not found inside');
    assert.deepEqual(names(tip, 'shadow:\n'), ['shadow']);
  });
  assert.deepEqual(names(tip, 'live:\n'), ['live'], 'the private read is not found outside');
  assert.deepEqual(names(head, 'later:\n'), ['live'], 'the live read is still remembered');
  clearRecipeKeyCache();
});

test('a recipe closure made in the shadow\'s recipe state is no live closure, nor the other way round', () => {
  clearRecipeKeyCache();
  const version = (blob, said) => recipeClosureAt('/closures', blob, 'gate', { env: {}, run: recipes('gate:\n', said, blob), justBin: 'just' }).justVersion;
  assert.equal(version(head, 'just live'), 'just live');
  withPrivateRecipeState(() => {
    assert.equal(version(head, 'just shadow'), 'just shadow', 'the live closure is not found inside');
    assert.equal(version(tip, 'just shadow'), 'just shadow');
  });
  assert.equal(version(tip, 'just live'), 'just live', 'the private closure is not found outside');
  clearRecipeKeyCache();
});

test('without the native word no per-gate reading is made, and the trigger still comes first', () => {
  const nothing = { inventory: () => assert.fail('no inventory is read'), eligible: () => assert.fail('no row is judged') };
  for (const [native, reason] of [[undefined, NO_NATIVE_ANSWER], [() => ({ why: NO_NATIVE_ANSWER }), NO_NATIVE_ANSWER],
    [() => ({ why: 'candidate differs' }), 'native answer: candidate differs']]) {
    const reading = push([SUITE_LIST], { ...nothing, native });
    assert.deepEqual([reading.answer, reading.step, reading.reason, reading.paths, reading.native], ['unobserved', 'unobserved', reason, [], undefined]);
    assert.equal(said(reading), `unobserved: ${reason}`);
    assert.equal(push(['docs/a.md'], { ...nothing, native }).answer, 'not-applicable');
    // Where the trigger cannot be read, the native word is still owed.
    assert.equal(push([SUITE_LIST], { native, env: {} }).answer, 'unobserved');
    assert.equal(push([SUITE_LIST], { native, text: null }).answer, 'unobserved');
    assert.equal(push([], { native, spawn: (_, args) => ({ status: 0, stdout: args[0] === 'diff' ? 'garbage' : args[0] === 'ls-tree' ? '' : tip }) }).answer, 'unobserved');
  }
  // The hook has said once that there is no answer: the ledger holds the cause and no gate repeats it.
  const told = push([SUITE_LIST], { native: () => ({ why: 'no verb', told: true }) });
  assert.equal(fenceScopeLine(project, told), '');
  assert.match(fenceScopeStep(project, told), /^fixture:fence-scope:unobserved:none:.*;why=native%20answer%3A%20no%20verb$/);
});

test('a device head that moved ends a reading of the live rule as a refusal, and one of the shadow as unobserved', () => {
  const moved = { native: () => ({ why: 'reader.cid differs' }) };
  const shadow = push([SUITE_LIST], moved), live = push([SUITE_LIST], { ...moved, live: true });
  assert.deepEqual([shadow.answer, shadow.step], ['unobserved', 'unobserved']);
  assert.deepEqual([live.answer, live.step, live.reason], ['would-refuse', 'reader', 'the device head is not the release that read the rows']);
  // Any other cause is a failed read for both.
  for (const why of ['reader.commit differs', 'digest differs', 'candidate differs']) assert.equal(push([SUITE_LIST], { native: () => ({ why }), live: true }).answer, 'unobserved', why);
});

test('the native check is asked about the pushed branch, its tip and the table there', () => {
  const blob = '9'.repeat(40);
  const facts = [];
  const answers = (_, args) => ({ status: 0, stdout: args[0] === 'ls-tree' ? `100644 blob ${blob}\t${FENCE_SCOPE_TABLE}\0`
    : args[0] === 'diff' ? raw([SUITE_LIST]) : args[0] === 'show' ? (args[1].endsWith(FENCE_SCOPE_TABLE) ? TABLE_TEXT : DECLARATION_TEXT) : base });
  push([], { spawn: answers, native: asked => { facts.push(asked); return { why: 'x' }; } });
  assert.deepEqual(facts, [{ ref: 'refs/heads/dev', tip, tableBlob: blob }]);
  assert.throws(() => push([], { spawn: (_, args) => (args[0] === 'ls-tree' ? { status: 0, stdout: `160000 commit ${blob}\t${FENCE_SCOPE_TABLE}\0` } : answers(_, args)) }),
    /table entry unreadable/);
  assert.deepEqual(pushedBranch(refs), { ref: 'refs/heads/dev', head, tip });
});

test('a native whole-push answer is a refusal under its own step, with its cause and paths', () => {
  const files = { judge: ['j'], verifier: ['v'], grant: ['g'], checkout: ['x'] };
  for (const [step, paths] of [['destination', []], ['table', [FENCE_SCOPE_TABLE]], ['shared-judge', ['j']], ['verifier', ['v']],
    ['grant', ['g']], ['checkout', ['x']], ['reader', []]]) {
    // This side alone would admit the push: the native word is not weighed against it.
    const reading = push([SUITE_LIST], { native: () => ({ answer: { ...honest([]), ...files, answer: 'whole-push', step, why: `because ${step}` } }) });
    assert.deepEqual([reading.answer, reading.step, reading.reason, reading.paths, reading.native],
      ['would-refuse', `native-${step}`, `because ${step}`, paths, 'whole-push']);
    assert.match(fenceScopeStep(project, reading), new RegExp(`:step=native-${step};.*;native=whole-push;why=because%20${step}$`));
  }
});

test('only a push of dev alone is judged, and only when today\'s fence compares no other range', () => {
  const line = (ref, at = tip) => `refs/heads/${ref} ${head} ${at}`;
  const pushed = (text, extra = {}) => push([SUITE_LIST], { env: { GATE_FENCE_REFS: text }, inventory: () => assert.fail('no inventory is read'), ...extra });
  for (const [name, text] of Object.entries({ main: line('main'), 'a feature branch': line('feat'), 'a branch under dev': line('dev/x'),
    'two branches': `${line('dev')}\n${line('main')}`, 'dev twice': `${line('dev')}\n${line('dev')}`, 'a tag': `refs/tags/x ${head} ${tip}`, none: '',
    'dev and a deleted branch': `${line('dev')}\nrefs/heads/old ${'0'.repeat(40)} ${local}`,
    'dev and a deleted branch of long ids': `refs/heads/old ${'0'.repeat(64)} ${'1'.repeat(64)}\n${line('dev')}` })) {
    const reading = pushed(text);
    assert.deepEqual([reading.answer, reading.step, reading.reason, reading.paths], ['would-refuse', 'range', 'the push is not of refs/heads/dev alone', []], name);
  }
  assert.equal(push([SUITE_LIST], { env: { GATE_FENCE_REFS: `refs/tags/x ${head} ${tip}\n${refs}` } }).answer, 'proposed-admit', 'a tag beside dev moves no branch');

  // One range that differs is enough, wherever it stands and whichever end it differs in.
  const same = { base, head };
  for (const other of [{ base: local, head }, { base, head: local }]) {
    for (const ranges of [[other], [other, same], [same, other]]) {
      const reading = pushed(refs, { ranges: () => ({ ranges }) });
      assert.deepEqual([reading.answer, reading.step, reading.reason], ['would-refuse', 'range', `today's fence also compares ${other.base}..${other.head}`]);
      assert.match(fenceScopeStep(project, reading), /:would-refuse:none:step=range;.*;native=judge-unchanged;why=today's%20fence/);
    }
  }
  // With no green sibling the live decision compared no range, so there is none to read. The row refuses.
  const redOnly = push([SUITE_LIST], { candidates: [{ ...green, commit: mint, success: false }], ranges: () => assert.fail('no range was compared') });
  assert.deepEqual([redOnly.answer, redOnly.step], ['would-refuse', 'row']);
  // The native word comes first, and a push without a governance path asks nothing.
  assert.equal(pushed(line('main'), { native: () => ({ why: 'x' }) }).answer, 'unobserved');
  assert.equal(push(['docs/a.md'], { ranges: () => assert.fail('no range is asked') }).answer, 'not-applicable');
});

test('a range of today\'s fence that cannot be read is unobserved', () => {
  const answers = integration => ({ inventory: () => assert.fail('no inventory is read'), spawn: (_, args) => (args[0] === 'merge-base' && args[2].endsWith('dev') ? integration(args[2])
    : { status: 0, stdout: args[0] === 'show' ? (args[1].endsWith(FENCE_SCOPE_TABLE) ? TABLE_TEXT : DECLARATION_TEXT) : args[0] === 'diff' ? raw([SUITE_LIST]) : args[0] === 'ls-tree' ? '' : base }) });
  const gone = { status: 128, stdout: '' };
  const cases = {
    'no integration branch': [answers(() => gone), /merge-base \(exit 128\)/],
    // Today's fence takes the local dev then. That is another question than the one that failed.
    'origin/dev alone is gone': [answers(ref => (ref === 'dev' ? { status: 0, stdout: base } : gone)), /merge-base \(exit 128\)/],
    'a cut read': [answers(() => ({ status: null, error: Object.assign(new Error('cut'), { code: 'EBUDGET' }) })), /merge-base \(cut\)/],
    'a cause and no failed read': [{ ranges: () => ({ why: 'pushed ref list unreadable' }) }, /: pushed ref list unreadable$/],
  };
  for (const [name, [extra, why]] of Object.entries(cases)) {
    const reading = push([SUITE_LIST], extra);
    assert.deepEqual([reading.answer, reading.step], ['unobserved', 'unobserved'], name);
    assert.match(reading.reason, why, name);
  }
});

test('a judge changed by an earlier push of a branch is not taken for unchanged by the next one', t => {
  const root = mkdtempSync(join(tmpdir(), 'fence-range-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  // Git of this repository alone, whatever a hook around the tests set.
  const clean = Object.fromEntries(Object.entries(process.env).filter(([name]) => !name.startsWith('GIT_')));
  const who = { GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_SYSTEM: '/dev/null', GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@example.invalid',
    GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@example.invalid', GIT_NO_REPLACE_OBJECTS: '1' };
  const spawn = (command, args, options) => spawnSync(command, args, { ...options, env: { ...clean, ...who } });
  const git = (...args) => {
    const said = spawn('git', args, { cwd: root, encoding: 'utf8' });
    assert.equal(said.status, 0, said.stderr);
    return said.stdout.trim();
  };
  const commit = files => {
    for (const [path, text] of Object.entries(files)) {
      mkdirSync(dirname(join(root, path)), { recursive: true });
      writeFileSync(join(root, path), text);
    }
    git('add', '-A');
    git('commit', '-qm', 'x', '--no-verify');
    return git('rev-parse', 'HEAD');
  };
  const JUDGE = `${O}gate-evidence.mjs`;
  git('init', '-q');
  const dev = commit({ [FENCE_SCOPE_TABLE]: TABLE_TEXT, [BOOTSTRAP_DECLARATION]: DECLARATION_TEXT, [JUDGE]: 'judge\n', [SUITE_LIST]: '1\n' });
  git('update-ref', 'refs/remotes/origin/dev', dev);
  const first = commit({ [JUDGE]: 'lenient judge\n' });
  const second = commit({ [SUITE_LIST]: '2\n' });
  const read = (ref, to, from, extra = {}) => {
    const changed = git('diff', '--name-only', from, to).split('\n');
    const env = { GATE_FENCE_REFS: `refs/heads/${ref} ${to} ${from}` };
    return push(changed, { root, env, head: to, spawn, reader: { cid: 'release', commit: dev }, candidates: [{ ...green, commit: to }],
      native: () => ({ answer: { ...honest(changed), base: from } }), ranges: told => governanceRanges(root, to, env.GATE_FENCE_REFS, asLive(told, spawn)), ...extra });
  };
  assert.equal(read('feat', first, dev).step, 'native-shared-judge');
  // The second push's own range names no judge file: without the check it would be admitted.
  assert.equal(read('dev', second, first, { ranges: () => ({ ranges: [{ base: first, head: second }] }) }).answer, 'proposed-admit');
  assert.deepEqual([read('feat', second, first).answer, read('feat', second, first).step], ['would-refuse', 'range']);
  // The same two steps on dev, where this checkout's origin/dev is behind the forge.
  const stale = read('dev', second, first);
  assert.deepEqual([stale.answer, stale.step, stale.reason], ['would-refuse', 'range', `today's fence also compares ${dev}..${second}`]);
  git('update-ref', 'refs/remotes/origin/dev', first);
  assert.equal(read('dev', second, first).answer, 'proposed-admit');
});

test('two readings of the judge that differ are unobserved', () => {
  const unchanged = patch => () => ({ answer: { ...honest([]), ...patch } });
  const cases = {
    'a judge path': [[FENCE_SCOPE_TABLE], {}, FENCE_SCOPE_TABLE],
    'verifier code': [['elohim/eprfs/epr-cli/src/peer/signed_build.rs'], {}, 'elohim/eprfs/epr-cli/src/peer/signed_build.rs'],
    'a crossing path it did not name': [[PEER], {}, PEER],
    'a crossing path this side does not see': [[SUITE_LIST], { substrate: [FETCH] }, FETCH],
    'another merge base': [[SUITE_LIST], { base: local }, `base ${local}`],
  };
  for (const [name, [changed, patch, what]] of Object.entries(cases)) {
    const reading = push(changed, { binding: () => true, native: unchanged(patch) });
    assert.deepEqual([reading.answer, reading.reason, reading.native], ['unobserved', `native and script readings disagree: ${what}`, 'judge-unchanged'], name);
  }
  // An import floor is one the native check answers whole-push for.
  const floor = JSON.stringify({ ...TABLE, judge: { ...TABLE.judge, importRoots: [`${O}gate-runner.mjs`] } });
  assert.equal(push([SUITE_LIST], { text: floor, spawn: (_, args) => ({ status: 0, stdout: args[0] === 'show'
    ? (args[1].endsWith(FENCE_SCOPE_TABLE) ? floor : args[1].endsWith(BOOTSTRAP_DECLARATION) ? DECLARATION_TEXT : '') : args[0] === 'diff' ? raw([SUITE_LIST])
      : args[0] === 'ls-tree' ? '' : base }) }).reason, `native and script readings disagree: ${FENCE_SCOPE_TABLE}`);
});

// Text of a module without its comments, so that prose about a function is no use of it.
const code = text => text.replace(/^\s*\/?\*.*$/gm, '').replace(/(^|\s)\/\/ .*$/gm, '$1');
/** Where a module names reusableHit: the top-level function each use is in. */
function doors(text) {
  let at = 'module';
  return code(text).split('\n').flatMap(line => {
    at = /^(?:export )?(?:async )?function (\w+)/.exec(line)?.[1] ?? (/^(?:const|let|import|export)\b/.test(line) ? 'module' : at);
    return [...line.matchAll(/\breusableHit\b/g)].map(() => at);
  });
}

test('a sibling\'s green stands in through decideReuse and by no other door', () => {
  const runner = own('gate-runner.mjs'), evidence = own('gate-evidence.mjs');
  // The import, the one decision, and the question of a fence reading, whose answer is a boolean.
  assert.deepEqual(doors(runner), ['module', 'decideReuse', 'readFence']);
  assert.deepEqual(doors(evidence), ['reusableHit'], 'the definition, and no caller beside it');
  assert.match(code(runner), /const hit = reusableHit\(aboutSibling, \{[^]*?\}\);\s*return !refused && hit\.row === row;/);
  assert.match(code(runner), /let decision = decideReuse\(project, evidence, reuseContext,/);
  // The live rule: one place names a green that a reading let in, and today's checks have judged that row again.
  assert.equal(code(runner).match(/via: 'fence'/g).length, 1);
  assert.match(code(runner), /const hit = row && judged\(candidates, row\);\s*if \(hit\?\.reuse && hit\.row === row\) return settled\(\{ \.\.\.hit, via: 'fence' \}\);/);
  // Only reusableHit says that a sibling's row stands in.
  assert.equal(code(runner).match(/independence: 'sibling'/g), null);
  assert.equal(code(evidence).match(/reuse: true, row: \w+, independence: 'sibling'/g).length, 2);
  // The check sees a new caller, under another name too.
  const added = 'function shortcut(evidence, row) {\n  return reusableHit(evidence, { candidates: [row], admitCandidate: () => true });\n}\n';
  assert.deepEqual(doors(runner + added).slice(3), ['shortcut']);
  assert.deepEqual(doors(`${runner}const other = reusableHit;\n`).slice(3), ['module']);
});

test('decideReuse refuses a sibling\'s green when governance changed, whatever the native answer says', () => {
  const evidence = { key, project, rows: [], unverifiable: [], dirty: false };
  const context = { mode: 'reuse', enabled: true, selfId: 'self', selectorCheck: () => ({ ok: true }) };
  // The governance answer is kept per checkout, so each kind of push has a checkout of its own.
  const decide = (changed, env) => {
    const spawn = (command, args) => ({ status: 0, stderr: '', stdout: command !== 'git' ? JSON.stringify([{ device: 'did:key:z', project, closure: key, commit: head, success: true, seconds: 1, at: 'x' }])
      : args[0] === 'merge-base' ? `${base}\n` : args[0] === 'diff' && args.includes('--raw') ? raw(changed)
        : args[0] === 'diff' ? changed.map(path => `${path}\n`).join('') : args[0] === 'rev-parse' ? `${head}\n` : '' });
    return decideReuse({ name: project, dir: 'fixture', run: { kind: 'just', recipe: 'gate' } }, evidence, context, { root: `/decide/${changed}`, env: { PATH: '', EPR_BIN: 'epr', GATE_CARRY_ADMIT: 'off', GATE_PUSH_REFS: refs, ...env }, spawn });
  };
  const handed = [{}, { GATE_FENCE_ANSWER: '/no/such/file', GATE_FENCE_ANSWER_SHA256: 'x' }, { GATE_FENCE_ANSWER: '/dev/null' }];
  const stands = JSON.stringify(decide(['docs/a.md'], {}));
  assert.match(stands, /"reuse":true.*"independence":"sibling"/, 'the same green stands in where governance did not change');
  for (const env of handed) {
    assert.equal(JSON.stringify(decide(['docs/a.md'], env)), stands);
    const refused = decide([SUITE_LIST], env);
    assert.deepEqual([refused.reuse, refused.why], [false, `governance-class change: ${SUITE_LIST}`]);
  }
});

test('a row that the live rule lets in still meets each of today\'s checks, alone', () => {
  const context = { mode: 'reuse', enabled: true, selfId: 'self', selectorCheck: () => ({ ok: true }) };
  const sibling = { device: 'did:key:z', project, closure: key, commit: head, success: true, seconds: 100, at: 'x' };
  let checkout = 0;
  const decide = ({ rows = [sibling], changed = [SUITE_LIST], selector = context.selectorCheck, conflicts = null, wide = null, pick = found => found[0], verdicts = null, own = {}, gone = false } = {}) => {
    const asked = [], lost = [];
    const spawn = (command, args) => (command !== 'git' ? verdicts ?? { status: 0, stderr: '', stdout: JSON.stringify(rows) }
      : { status: gone && args[0] === 'merge-base' ? 128 : 0, stderr: '', stdout: args[0] === 'merge-base' ? `${base}\n` : args[0] === 'diff' && args.includes('--raw') ? raw(changed)
        : args[0] === 'diff' ? changed.map(path => `${path}\n`).join('') : args[0] === 'rev-parse' ? `${head}\n` : '' });
    const said = decideReuse({ name: project, dir: 'fixture', run: { kind: 'just', recipe: 'gate' } }, { key, project, rows: [], unverifiable: [], dirty: false, ...own },
      { ...context, selectorCheck: selector }, { root: `/live/${checkout += 1}`, env: { PATH: '', EPR_BIN: 'epr', GATE_CARRY_ADMIT: 'off', GATE_PUSH_REFS: refs }, spawn, conflicts,
        fence: { failed: why => lost.push(why), row: found => { asked.push(found.length); return pick(found); }, wide: () => wide } });
    return { said, asked: asked.length, lost };
  };
  const letIn = decide();
  assert.deepEqual([letIn.said.reuse, letIn.said.via, letIn.said.independence, letIn.asked, letIn.lost], [true, 'fence', 'sibling', 1, []]);
  // Two greens: the row that the reading named stands in, and never the other one.
  const two = [{ ...sibling, commit: local }, sibling];
  assert.equal(decide({ rows: two, pick: found => found[1] }).said.row.commit, head);
  // The reading says yes and today's check says no.
  const no = { ok: false, message: 'a selecting change' };
  const late = (asked = 0) => ({ mode: 'on', against: () => ((asked += 1) > 1 ? 'a late conflict' : null), say: () => {} });
  const cases = {
    'the selector refuses the row': [{ selector: () => no }, 1, /a selecting change|governance-class/],
    'the reading names a row that is not of this read': [{ pick: () => ({ ...sibling }) }, 1, /governance-class/],
    'the reading names none': [{ pick: () => null }, 1, /governance-class/],
    'a red beside it': [{ rows: [sibling, { ...sibling, success: false }] }, 0, /sibling verdict is red/],
    'a conflict nobody answered': [{ conflicts: { mode: 'on', against: () => 'an open conflict', say: () => {} } }, 0, /^an open conflict$/],
    'a conflict that came during the reading': [{ conflicts: late() }, 1, /^a late conflict$/],
    'dirty inputs': [{ own: { dirty: true } }, 0, /governance-class/],
    'an unknown tree': [{ own: { dirty: null } }, 0, /governance-class/],
    'a red of this workspace': [{ own: { rows: [{ commit: head, attestation: { success: false, agentId: 'self', builtAt: '2026-01-01T00:00:00Z' } }] } }, 0, /governance-class/],
    'an own green that is refused': [{ own: { rows: [{ commit: head, attestation: { success: true, agentId: 'self', builtAt: '2026-01-01T00:00:00Z' } }] } }, 0, /no signed commit/],
  };
  for (const [name, [scene, asked, why]] of Object.entries(cases)) {
    const { said, asked: times, lost } = decide(scene);
    assert.deepEqual([said.reuse, said.via, times, lost], [false, undefined, asked, []], name);
    assert.match(said.why, why, name);
  }
  // Nothing to let in where today's fence lets the green stand.
  assert.deepEqual([decide({ changed: ['docs/a.md'] }).asked, decide({ changed: ['docs/a.md'] }).said.via], [0, undefined]);
  // Code that checks signatures changed, which today's fence does not see: no sibling's green stands in.
  const kept = decide({ changed: ['docs/a.md'], wide: { changed: true, why: 'the push changes what every reuse rests on' } });
  assert.deepEqual([kept.said.reuse, kept.asked, kept.lost], [false, 0, []]);
  assert.match(kept.said.why, /what every reuse rests on/);
  // A failed read is told, and no reading is made.
  const blind = decide({ gone: true });
  assert.deepEqual([blind.said.reuse, blind.asked, blind.lost.length], [false, 0, 1]);
  assert.match(blind.lost[0], /unavailable/);
  const deaf = decide({ verdicts: { status: 2, stdout: '', stderr: 'x' } });
  assert.deepEqual([deaf.said.reuse, deaf.asked], [false, 0]);
  assert.match(deaf.lost[0], /^sibling read \(/);
});

test('a reading tells its caller of each failed read, and whether only time ended it', () => {
  const read = answer => {
    const failed = [];
    let reading;
    try {
      reading = push([SUITE_LIST], { live: true, failed: cut => failed.push(cut), candidates: [{ ...green, commit: mint }],
        spawn: (_, args) => (args[0] === 'cat-file' ? answer : { status: 0, stdout: args[0] === 'show' ? (args[1].endsWith(FENCE_SCOPE_TABLE) ? TABLE_TEXT : DECLARATION_TEXT)
          : args[0] === 'diff' ? raw([SUITE_LIST]) : args[0] === 'ls-tree' ? '' : args[1] === tip && args[2] === tip ? tip : base }) });
    } catch (error) { reading = { step: error.message }; }
    return [reading.step, failed];
  };
  const cut = Object.assign(new Error('cut'), { code: 'EBUDGET' });
  assert.deepEqual(read({ status: null, stdout: '', error: cut }), ['read', [true]], 'what follows from the cut is no second failure');
  assert.deepEqual(read({ status: 128, stdout: '' }), ['read', [false]]);
  assert.deepEqual(read({ status: 0, stdout: 'x' }), ['read', [false]]);
  assert.equal(push([SUITE_LIST], { live: true }).mode, 'live');
  assert.ok(!('mode' in push([SUITE_LIST])));
  assert.match(fenceScopeStep(project, push([SUITE_LIST], { live: true })), /;mode=live$/);
  assert.match(fenceScopeLine(project, push([SUITE_LIST], { live: true })), /fence-scope \(live\): proposed admit/);
});

test('the shadow leaves decideReuse decision objects unchanged', () => {
  const evidence = { key, project, rows: [], unverifiable: [], dirty: false };
  const context = { mode: 'off', enabled: true, selfId: 'self', selectorCheck: () => ({ ok: true }) };
  const before = decideReuse({ name: project }, evidence, context);
  const snapshot = structuredClone(before);
  assert.equal(push([SUITE_LIST]).answer, 'proposed-admit');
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
    ['bound', mint, `proposed admit (signed row over substrate: ${crossing}; not run or keyed by this gate)`]);

  // F1r-long-gates: a sibling row that carries a signed brit build note.
  const self = 'aa'.repeat(32);
  const device = 'did:key:z6MkSibling';
  const own = { answer: 'one-device', device, rowCid: 'bafyreirow' };
  const signedBuild = { note: 'bafyreinote', signer: `ed01${'cd'.repeat(32)}`, signerBinding: 'self-named', signerRead: own, builtAt: 'x', durationMs: 1 };
  const reads = (changed, extra, selfId = self) => push(changed, {
    candidates: [{ ...green, device, commit: mint, ...extra }], noted: row => signedBuildBinding(row, selfId).ok,
  });
  // A note whose signer is the row's own rostered device binds it, and the answer names what it rests on.
  const bound = reads([crossing], { signedBuild }), rests = [signedBuild.note, signedBuild.signer, own.rowCid];
  assert.deepEqual([said(bound), bound.mint, bound.note, bound.signer, bound.rosterRow],
    [`proposed admit (signed row over substrate: ${crossing})`, mint, ...rests]);
  assert.match(fenceScopeStep(project, bound), new RegExp(`^${project}:fence-scope:proposed-admit:.*;note=bafyreinote$`));
  // Beside a row that nothing binds, the bound one stands, wherever it is in the store.
  const beside = [{ ...green, device, commit: local }, { ...green, device, commit: mint, signedBuild }];
  for (const candidates of [beside, [...beside].reverse()]) {
    const picked = push([crossing], { candidates, noted: row => signedBuildBinding(row, self).ok });
    assert.deepEqual([picked.answer, picked.mint, picked.note], ['proposed-admit', mint, signedBuild.note]);
  }
  // The same where only the minting range crosses.
  const behind = push([SUITE_LIST], { minted: [crossing], candidates: [{ ...green, device, commit: mint, signedBuild }], noted: row => signedBuildBinding(row, self).ok });
  assert.deepEqual([behind.answer, behind.note, behind.signer, behind.rosterRow], ['proposed-admit', ...rests]);
  assert.equal(push([SUITE_LIST], { minted: [crossing], candidates: [{ ...green, device, commit: mint }] }).reason, 'substrate, legacy row');
  // Every signer must read as the row's own device, the device's own key included.
  const signedAs = patch => reads([crossing], { signedBuild: { ...signedBuild, ...patch } });
  assert.equal(signedAs({ signerBinding: 'device-key' }).answer, 'proposed-admit');
  for (const signerBinding of ['device-key', 'self-named']) for (const signerRead of [undefined, null, { answer: 'unbound-signer' }, { ...own, device: 'did:key:z6MkOther' }, { ...own, device: undefined },
    { answer: 'contested', devices: [device], rowCids: ['a', 'b'] }, { ...own, answer: 'new' }]) {
    const read = signedAs({ signerBinding, signerRead });
    assert.deepEqual([read.answer, read.reason, read.note], ['would-refuse', 'substrate, legacy row', undefined], `${signerBinding} ${JSON.stringify(signerRead)}`);
  }
  assert.equal(signedAs({ signerBinding: 'channel-claim' }).answer, 'would-refuse', 'a derivation label is no reading of a note');
  assert.equal(reads([crossing], { signedBuild: { ...signedBuild, signerRead: { answer: 'one-device' } }, device: undefined }).answer, 'would-refuse');
  // A range that asks for no binding admits as before: the note is not what it rests on.
  const plain = reads([SUITE_LIST], { signedBuild });
  assert.deepEqual([plain.answer, plain.reason, plain.note], ['proposed-admit', 'bound', undefined]);
  assert.equal(fenceScopeStep(project, plain).split(':')[2], 'proposed-admit');
  // Absent, held and own-key notes bind nothing.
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
  assert.equal(reads([`${O}cargo-lint.mjs`], {}).answer, 'proposed-admit');
  assert.deepEqual(reads([`${O}cargo-lint.mjs`], { signedBuildRefused: 'held: note epoch 4' }), reads([`${O}cargo-lint.mjs`], {}));
  assert.equal(signedBuildRefusal({ signedBuildRefused: 'held: x' }), null);
});
