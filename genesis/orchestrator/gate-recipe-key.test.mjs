/**
 * Recipe-closure digest, shadow mode: the part of the root justfile a root-just gate's recipe can
 * depend on, hashed from a commit's bytes, and the one line that says whether a justfile edit
 * would have moved the gate's key through the recipe file. Shadow changes no key, no reuse
 * decision, no record and no recorded duration; its subprocesses are bounded.
 *
 * Run:
 *   node --test genesis/orchestrator/gate-recipe-key.test.mjs
 */
import { test } from 'node:test';
import { pyLauncher, pythonEntries, pythonMatcher } from './gate-python.mjs';
import { MEASURE_PROJECTS } from './pipeline-registry.mjs';
import { shimBytes, treeGraphs, treeViewInventory } from './gate-tree-view.mjs';
import {
  checkTsAncestors, confinedArgv, confinementProblem, judgeEntries, measureStagedView, passedScenarios, runMeasure, stagedProblem, tsGates, tsLauncher, tsMatcher, tsPackages, tsViewDigest,
} from './gate-typescript.mjs';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { spawn, spawnSync } from 'node:child_process';
import { tmpdir } from 'node:os';
import { clearAdmitShadowBudget, grantAdmission } from './gate-grant.mjs';
import { SIBLING_REUSE_GOVERNANCE_PATHS, execRootExpectation, execRootRefusal, governanceChangeAt, siblingGovernanceChange } from './gate-evidence.mjs';
import { suiteInventory } from './suite-inventory.mjs';
import { rawCid } from './scripts/brit-attest.mjs';
import { dirname, join } from 'node:path';
import { ADMITTED_JUST, PINNED_JUST, clearRecipeKeyCache, closureOfDump, justPinMismatch, gateMachineryInventoryAt, recipeClosureAt, recipeClosureFromText, recipeKeyMode, recipeKeyShadow, recipeProgramInventoryAt, withPrivateRecipeState } from './gate-recipe-key.mjs';
import { JUST, skip, GIT, PATH, env, BASE, git, fixtureImport, commitFiles, fixtureRepo } from './gate-recipe-fixtures.mjs';

const digest = (text, recipe, options = {}) => recipeClosureFromText(text, recipe, { env, ...options });

test('editing recipe A\'s body changes A\'s digest and not B\'s', { skip }, () => {
  clearRecipeKeyCache();
  const edited = BASE.replace('echo a {{ root }}', 'echo A {{ root }}');
  assert.ok(digest(BASE, '_gate-a').digest);
  assert.notEqual(digest(edited, '_gate-a').digest, digest(BASE, '_gate-a').digest);
  assert.equal(digest(edited, '_gate-b').digest, digest(BASE, '_gate-b').digest);
});

test('editing a recipe A depends on, or one it runs, changes A\'s digest; an unrelated one does not', { skip }, () => {
  const a = digest(BASE, '_gate-a');
  assert.deepEqual(Object.keys(a.members).sort(), ['_gate-a', '_helper', 'dep']);
  assert.notEqual(digest(BASE.replace('echo dep', 'echo DEP'), '_gate-a').digest, a.digest);
  assert.notEqual(digest(BASE.replace('echo helper', 'echo HELPER'), '_gate-a').digest, a.digest);
  assert.notEqual(digest(BASE.replace('_helper mode:', '_helper mode="x":'), '_gate-a').digest, a.digest,
    'a parameter of a member is in the closure');
  assert.equal(digest(BASE.replace('echo unrelated', 'echo UNRELATED'), '_gate-a').digest, a.digest);
});

const VERBS = `${BASE}
test target="changed" scope="":
    echo test {{ target }} {{ scope }}

mesh *args:
    echo mesh {{ args }}
`;
const withBody = body => VERBS.replace('_gate-b:\n    echo b', `name := "dep"\n_gate-b:\n${body}`);
const membersOf = (body, options) => {
  const result = digest(withBody(body), '_gate-b', options);
  assert.ok(result.members, `${body}: ${result.why}`);
  return Object.keys(result.members).sort();
};
const refusalOf = body => {
  const result = digest(withBody(body), '_gate-b');
  assert.equal(result.digest, undefined, body);
  return result.why;
};

test('a word that only mentions a recipe is no member: `cargo test`, prose, a comment', { skip }, () => {
  for (const body of [
    '    cargo test --workspace -- --skip live_corpus_',
    '    echo "run the mesh test, then _unrelated"',
    '    # just test mesh, some day',
  ]) {
    assert.deepEqual(membersOf(body), ['_gate-b'], body);
  }
  // `echo just mesh` is an invocation by the parse (a just word, then `mesh`): over-inclusion.
  assert.deepEqual(membersOf('    echo just mesh'), ['_gate-b', 'mesh']);
  // The analysis-only broader rule still counts a mention.
  assert.ok(membersOf('    echo see _unrelated', { mentions: true }).includes('_unrelated'));
});

test('every invocation form of just makes its recipe tokens members', { skip }, () => {
  for (const [body, expected] of [
    // `mesh` is test's argument here, but a token that equals a recipe name counts (over-inclusion).
    ['    just test mesh', ['mesh', 'test']],
    ['    @just _helper x', ['_helper']],
    ['    {{ just_executable() }} _helper x', ['_helper']],
    ['    "{{just_executable()}}" --justfile "{{justfile()}}" _helper x', ['_helper']],
    ['    env A=1 just _helper x', ['_helper']],
    ['    exec just _helper x', ['_helper']],
    ['    timeout 9 nice -n 5 just _helper x', ['_helper']],
    ['    just --justfile other.just _helper x', ['_helper']],
    ['    just --justfile "$f" _helper x', ['_helper']],
    ['    cd elsewhere && just -f ../justfile --set k v _helper x', ['_helper']],
    ['    out="$(just _helper x)"; echo "$out"', ['_helper']],
    ['    bash -c "just _helper x"', ['_helper']],
    ['    just mesh dep _unrelated', ['_unrelated', 'dep', 'mesh']],
    ['    if just _helper x; then echo ok; fi', ['_helper']],
  ]) {
    assert.deepEqual(membersOf(body).filter(n => n !== '_gate-b'), [...expected].sort(), body);
  }
});

test('a word built at run time anywhere in a just invocation\'s arguments yields no digest', { skip }, () => {
  for (const body of [
    '    just {{ name }}',
    '    just $x',
    "    args='x _unrelated'; just _helper $args",
    '    just _helper "$mode"',
    '    just test "$target" "$scope"',
    '    just mesh "$@"',
    '    for r in a b; do just $r; done',
    '    just --justfile {{ justfile() }} _helper x "$next"',
    '    {{ just_executable() }} $1',
    '    just --justfile $f _helper x',
    '    just a2o_dir=$d _helper x',
  ]) {
    assert.match(refusalOf(body), /built at run time|unquoted expansion/, body);
  }
});

test('a shape that builds the command word, or hides what runs, yields no digest', { skip }, () => {
  for (const [body, why] of [
    ['    J=just; $J _helper x', /variable holds the just command/],
    ['    J="$(command -v just)"; "$J" x', /variable holds the just command/],
    ['    eval "$cmd"', /runs eval/],
    ['    sh -c "$cmd"', /command string built at run time/],
    ['    ls | xargs just', /xargs supplies/],
    ['    source lib.sh; run x', /sources a file/],
    ['    . ./lib.sh', /sources a file/],
    ['    just --list', /prints the justfile/],
    ['    #!/usr/bin/env python3\n    import subprocess\n    subprocess.run(["just", "_helper", "x"])', /python3 recipe holds the word just/],
    ['    #!/usr/bin/env -S node --no-warnings\n    // just a comment', /node recipe holds the word just/],
  ]) {
    assert.match(refusalOf(body), why, body);
  }
  const script = VERBS.replace('_gate-b:\n    echo b', 'set unstable\n[script("python3")]\n_gate-b:\n    print("just")');
  assert.match(digest(script, '_gate-b').why, /python3 recipe holds the word just/);
  assert.ok(digest(VERBS.replace('_gate-b:\n    echo b', '_gate-b:\n    #!/usr/bin/env python3\n    print("b")'), '_gate-b').digest);
});

test('a bare `just` brings in the default recipe and `first`', { skip }, () => {
  const bare = `first:\n    echo first\n${BASE.replace('    echo b', '    just')}`;
  const result = digest(bare, '_gate-b');
  assert.ok(result.members.first, 'the default recipe is a member');
  assert.notEqual(digest(bare.replace('echo first', 'echo FIRST'), '_gate-b').digest, result.digest);
});

test('a dependency, an attribute or a quiet marker of the recipe itself moves its digest', { skip }, () => {
  const b = digest(BASE, '_gate-b').digest;
  assert.notEqual(digest(BASE.replace('_gate-b:', '_gate-b: dep'), '_gate-b').digest, b);
  assert.notEqual(digest(BASE.replace('_gate-b:', '[no-cd]\n_gate-b:'), '_gate-b').digest, b);
  assert.notEqual(digest(BASE.replace('    echo b', '    @echo b'), '_gate-b').digest, b);
});

test('editing an assignment or a setting changes every digest', { skip }, () => {
  for (const edited of [
    BASE.replace('root := justfile_directory()', 'root := justfile_directory() / "x"'),
    BASE.replace('set dotenv-load := false', 'set dotenv-load := true'),
    BASE.replace('set dotenv-load := false', 'set dotenv-load := false\nset export'),
    BASE.replace('root := justfile_directory()', 'root := justfile_directory()\nunused := "x"'),
  ]) {
    for (const recipe of ['_gate-a', '_gate-b']) {
      assert.notEqual(digest(edited, recipe).digest, digest(BASE, recipe).digest, `${recipe} after: ${edited.split('\n').slice(0, 5).join(' | ')}`);
    }
  }
});

test('reordering recipes, and comments, doc comments and blank lines outside bodies, change no digest', { skip }, () => {
  const reordered = `set dotenv-load := false


# a different file comment
_unrelated:
    echo unrelated
# a new doc comment on _gate-b
_gate-b:
    echo b
_helper mode:
    echo helper

root := justfile_directory()
dep:
    echo dep
# Recipe A, reworded.
_gate-a: dep
    echo a {{ root }}
    just _helper build
`;
  for (const recipe of ['_gate-a', '_gate-b']) {
    assert.ok(digest(BASE, recipe).digest);
    assert.equal(digest(reordered, recipe).digest, digest(BASE, recipe).digest, recipe);
  }
});

test('a file with import or mod yields no digest, whatever the dump says', () => {
  for (const line of ['import? "extra.just"', 'mod? extra', 'import "extra.just"', 'mod extra']) {
    const result = digest(`${line}\n${BASE}`, '_gate-a');
    assert.equal(result.digest, undefined, line);
    assert.match(result.why, /import or module/, line);
  }
});

test('a missing just, an unparseable file, an absent recipe or a throwing spawn yields no digest and never throws', () => {
  clearRecipeKeyCache();
  assert.match(recipeClosureFromText(BASE, '_gate-a', { env: { PATH: '' } }).why, /just not on PATH/);
  const thrower = () => { throw new Error('spawn exploded'); };
  assert.match(recipeClosureFromText(BASE, '_gate-a', { env, justBin: '/x/just', spawn: thrower }).why, /spawn exploded/);
  if (JUST) {
    assert.match(digest('_gate-a:\n\techo a\n    echo mixed\n', '_gate-a').why, /dump failed/);
    assert.match(digest(BASE, '_gate-nope').why, /recipe _gate-nope not found/);
  }
});

test('every subprocess gets a SIGKILL deadline', () => {
  clearRecipeKeyCache();
  const seen = [];
  const spawn = (bin, args, opts) => { seen.push(opts); return { status: null, stdout: '', stderr: '', error: { code: 'ETIMEDOUT' } }; };
  assert.match(recipeClosureFromText(BASE, '_gate-a', { env, justBin: '/x/just', spawn }).why, /timed out and was killed/);
  assert.ok(seen.length > 0 && seen.every(opts => opts.killSignal === 'SIGKILL' && opts.timeout > 0 && opts.timeout <= 2000));
});

// ---------------------------------------------------------------- a fixture repository

const fixtureProject = {
  name: 'fixture-gate', dir: 'p', pipeline: 'fixture', steps: ['s'], manifestPath: 'p/build-manifest.json',
  run: { kind: 'root-just', recipe: '_gate-a' },
};
const pathsMaterial = JSON.stringify({ reads: { scope: 'paths', oids: [] } });

test('the lander verifies the recorded E against its own dev history and the exact candidate machinery', { skip }, t => {
  const root = mkdtempSync(join(tmpdir(), 'carry-exec-root-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const runGit = (...args) => git(root, args);
  const commit = (path, text) => {
    writeFileSync(join(root, path), text);
    runGit('add', path);
    runGit('commit', '-qm', path);
    return runGit('rev-parse', 'HEAD');
  };
  runGit('init', '--quiet', '-b', 'dev');
  const project = { dir: '.', run: { kind: 'root-just', recipe: 'gate' }, steps: ['run'] };
  commit('build-manifest.json', JSON.stringify({ pipeline: 'example', steps: { run: {} }, gate: { projects: { example: project } } }));
  const inputs = SIBLING_REUSE_GOVERNANCE_PATHS.filter(path => !path.includes('*'));
  for (const path of [...inputs, 'genesis/orchestrator/gate-task.mjs', 'genesis/orchestrator/fixture-import.mjs']) {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), '');
    runGit('add', path);
  }
  writeFileSync(join(root, 'genesis/orchestrator/gate-runner.mjs'), fixtureImport('fixture-import.mjs'));
  writeFileSync(join(root, '.epr-meta/rust-style-policy.json'), JSON.stringify({ discipline: { style: { path: 'genesis/docs/rust-style-guide.md' } } }));
  writeFileSync(join(root, 'genesis/orchestrator/run-local-gate.sh'), '#!/bin/sh\nexec just gate\n');
  runGit('add', 'genesis/orchestrator/gate-runner.mjs', '.epr-meta/rust-style-policy.json', 'genesis/orchestrator/run-local-gate.sh');
  const base = commit('justfile', 'gate:\n    true\n');
  const dev = commit('docs', 'later dev');
  runGit('update-ref', 'refs/remotes/origin/dev', dev);
  runGit('switch', '-q', '-c', 'candidate', base);
  runGit('commit', '-q', '--allow-empty', '-m', 'feature with identical committed machinery');
  const head = runGit('rev-parse', 'HEAD');
  const inquire = (execRootCommit, commit, own, overrides = {}, fields = {}) => {
    const q = { root, project: 'example', closure: 'abc123', epr: 'fixture-epr', device: own ? null : 'did:key:fixture', own, commit };
    const execRoot = { execRootCommit, commit, project: q.project, closure: q.closure, device: q.device, ...overrides };
    const spawn = (bin, args, opts) => bin === q.epr ? {
      status: 1, stdout: JSON.stringify({ admit: false, reason: 'exec-root-unverified', checks: [], execRoot,
        grant: rawCid('grant'), clause: rawCid('clause'), asOf: '2026-12-02T10:00:00Z', ...fields }),
    } : spawnSync(bin, args, opts);
    // Real git work: its own generous bound, so the answer is not raced (gate-x2b-lander.test.mjs).
    return grantAdmission({ ...q, spawn, timeout: 60_000 });
  };
  for (const own of [false, true]) {
    const matched = inquire(base, head, own);
    assert.equal(matched.admit, false);
    assert.match(matched.detail, /execution-root coverage incomplete/);
    assert.match(inquire(head, head, own).detail, /history/, 'the candidate branch does not confer dev membership');
    assert.equal(inquire(base, head, own, { commit: dev }).admit, false);
    assert.equal(inquire(base, head, own, { device: own ? 'did:key:fixture' : null }).admit, false);
    assert.equal(inquire('e'.repeat(40), head, own).admit, false);
    for (const fields of [{ grant: {} }, { clause: [] }, { asOf: 'n/a' }]) {
      assert.equal(inquire(base, head, own, {}, fields).admit, false);
    }
  }
  const ordinary = commit('docs', 'ordinary candidate edit');
  assert.match(inquire(base, ordinary, true).detail, /execution-root coverage incomplete/, 'ordinary edits do not change the observed machinery');
  const changed = commit('.ci-ignore', 'new governance');
  assert.match(inquire(base, changed, true).detail, /governance-class/);
  runGit('switch', '-q', 'dev');
  const partial = commit('justfile', 'gate:\n    node "$SCRIPT"\n');
  runGit('update-ref', 'refs/remotes/origin/dev', partial);
  assert.match(inquire(partial, partial, true).detail, /coverage incomplete/);
  runGit('switch', '-q', '-c', 'unresolved-shared', base);
  const dynamic = commit('genesis/orchestrator/fixture-import.mjs', "await import('./renderers/' + process.env.FORMAT + '.mjs');\n");
  runGit('update-ref', 'refs/remotes/origin/dev', dynamic);
  assert.match(inquire(dynamic, dynamic, true).detail, /execution-root coverage incomplete/, 'a computed import at E=C cannot supply shared coverage');
  const dispatcher = commit('genesis/orchestrator/run-local-gate.sh', '#!/bin/sh\nexec "$HELPER"\n');
  runGit('update-ref', 'refs/remotes/origin/dev', dispatcher);
  const restored = commit('genesis/orchestrator/fixture-import.mjs', 'export const version = 1;\n');
  runGit('update-ref', 'refs/remotes/origin/dev', restored);
  assert.match(inquire(restored, restored, true).detail, /execution-root coverage incomplete/, 'a dynamic shared dispatcher cannot supply coverage');
  runGit('switch', '-q', '-c', 'independent-candidate', base);
  const newerE = commit('.ci-ignore', 'eligible only from the execution root');
  runGit('update-ref', 'refs/remotes/origin/dev', newerE);
  runGit('switch', '-q', '-c', 'replayed-candidate', base);
  commit('candidate-only', 'sibling history');
  const mimicsE = commit('.ci-ignore', 'eligible only from the execution root');
  for (const own of [true, false]) assert.match(inquire(newerE, mimicsE, own).detail, /governance-class change: .ci-ignore/);
  runGit('switch', '-q', '-c', 'missing-shell', base);
  runGit('rm', '-q', 'genesis/orchestrator/run-local-gate.sh');
  const absent = commit('justfile', 'gate:\n    true\n');
  runGit('update-ref', 'refs/remotes/origin/dev', absent);
  assert.match(inquire(absent, absent, true).detail, /execution-root coverage incomplete/);
  assert.ok(gateMachineryInventoryAt(root, absent, 'gate', { env }).bootstrap.unresolved.some(why => why.includes('run-local-gate.sh')));
  runGit('update-ref', '-d', 'refs/remotes/origin/dev');
  assert.match(inquire(base, head, true).detail, /history/);
});

test('X1 only strips actual Just line modifiers and only closes complete literal shell statements', { skip }, t => {
  const { repo } = fixtureRepo(t, BASE);
  const check = (body, heading = 'check:') => {
    const rev = commitFiles(repo, { justfile: heading + '\n    ' + body + '\n' }, body);
    return recipeProgramInventoryAt(repo, rev, 'check', { env });
  };
  for (const body of ['@echo yes', '-echo yes', '@-echo yes', '-@echo yes', 'echo "literal text"', "printf '%s' ok"]) {
    assert.ok(check(body).digest, body);
  }
  for (const body of [
    'echo ok && @echo two', '"@echo" two', "'-true'", '@@echo yes', '--echo yes', 'echo ok | -echo two',
    'echo\u00a0two', 'echo\u2028two', 'echo\u000btwo', 'node elohim/sdk/schemas/scripts/check-dna.mjs\u00a0',
    'true() { echo alternate; }; true', 'echo literal\\\n    changed', 'echo hi > out', 'echo <(true)', 'just --set x foo',
  ]) {
    const result = check(body);
    assert.equal(result.digest, null, body);
    assert.ok(result.unresolved.length, body);
  }
  assert.equal(check('true', "check $NODE_OPTIONS='--import=./other.mjs':").digest, null);
});

test('X1 checks the committed directory where a nested Just invocation searches for its recipe', { skip }, t => {
  const file = 'p/justfile';
  const body = 'start:\n    just helper\nhelper:\n    @echo selected\n';
  const { repo, base } = fixtureRepo(t, BASE, { extra: { [file]: body } });
  const inventory = commit => recipeProgramInventoryAt(repo, commit, 'start', { env, file });
  const execute = () => spawnSync(JUST, ['--justfile', 'justfile', 'start'], {
    cwd: join(repo, 'p'), encoding: 'utf8', env,
  });
  assert.equal(execute().status, 0);
  assert.ok(inventory(base).digest);
  for (const other of ['Justfile', '.justfile']) {
    git(repo, ['switch', '-q', '--detach', base]);
    const candidate = 'p/' + other;
    const duplicate = commitFiles(repo, { [candidate]: 'helper:\n    @echo alternate\n' }, 'competing Just lookup');
    const ran = execute();
    assert.notEqual(ran.status, 0);
    assert.match(ran.stderr, /multiple candidate justfiles/i);
    const result = inventory(duplicate);
    assert.equal(result.digest, null);
    assert.ok(result.paths.includes(candidate));
    assert.ok(result.unresolved.some(reason => reason.includes('nested Just lookup')));
  }
});

test('a just on PATH other than an admitted one is named with its version and cure', { skip }, t => {
  const file = 'p/justfile';
  const body = 'start:\n    just helper\nhelper:\n    @echo selected\n';
  const { repo, base } = fixtureRepo(t, BASE, { extra: { [file]: body } });
  const reasons = version => {
    // A just that reports `version` and otherwise is the real one, first on PATH.
    const bin = mkdtempSync(join(tmpdir(), 'just-pin-'));
    t.after(() => rmSync(bin, { recursive: true, force: true }));
    writeFileSync(join(bin, 'just'), `#!/bin/sh\n[ "$1" = --version ] && { echo "${version}"; exit 0; }\nexec "${JUST}" "$@"\n`);
    chmodSync(join(bin, 'just'), 0o755);
    clearRecipeKeyCache();
    return recipeProgramInventoryAt(repo, base, 'start', { env: { PATH: `${bin}:${PATH}` }, file }).unresolved;
  };
  assert.equal(PINNED_JUST, 'just 1.58.0');
  assert.ok(ADMITTED_JUST.includes(PINNED_JUST));
  const other = reasons('just 0.0.1-never-admitted');
  assert.ok(other.includes(justPinMismatch('just 0.0.1-never-admitted')), JSON.stringify(other));
  // The whole message, spelled out independently of the helper: it names the admitted versions and both cures.
  assert.ok(other.includes('just on PATH is just 0.0.1-never-admitted, not an admitted version (just 1.58.0) '
    + '(cure: put an admitted just first on PATH, or admit this one: run the just admission probe against it, '
    + 'JUST_PROBE_BIN=<binary> node --test genesis/orchestrator/just-admission.test.mjs, then add its version line to ADMITTED_JUST)'),
    JSON.stringify(other));
  assert.ok(other.some(reason => reason.startsWith('just on PATH is just 0.0.1-never-admitted, not an admitted version (')
    && reason.includes('just admission probe')), JSON.stringify(other));
  assert.ok(other.some(reason => reason.includes('nested Just lookup')), JSON.stringify(other));
  // The version that reddened dev on 2026-12-05 stays refused until a reviewed change admits it.
  assert.ok(!ADMITTED_JUST.includes('just 1.59.0'));
  const newer = reasons('just 1.59.0');
  assert.ok(newer.includes('just on PATH is just 1.59.0, not an admitted version (just 1.58.0) '
    + '(cure: put an admitted just first on PATH, or admit this one: run the just admission probe against it, '
    + 'JUST_PROBE_BIN=<binary> node --test genesis/orchestrator/just-admission.test.mjs, then add its version line to ADMITTED_JUST)'),
    JSON.stringify(newer));
  assert.ok(newer.some(reason => reason.includes('nested Just lookup')), JSON.stringify(newer));
  for (const version of ADMITTED_JUST) {
    const admitted = reasons(version);
    assert.ok(!admitted.some(reason => reason.startsWith('just on PATH is')), JSON.stringify(admitted));
    assert.ok(!admitted.some(reason => reason.includes('nested Just lookup')), JSON.stringify(admitted));
  }
});

test('X1 inventories reach-drift from its actual declared recipe, script, policy and flat candidate reads', { skip }, t => {
  const root = join(import.meta.dirname, '../..');
  const name = '_gate-reach-drift';
  const program = 'genesis/seeder/scripts/check-reach-drift.mjs';
  const policy = 'elohim/sdk/schemas/v1/enums/reach.schema.json';
  const manifest = 'genesis/build-manifest.json';
  const data = 'genesis/data/lamad/content/one.json';
  const source = file => readFileSync(join(root, file), 'utf8');
  const actual = recipeProgramInventoryAt(root, git(root, ['rev-parse', 'HEAD']), name, { env });
  assert.match(actual.digest, /^[a-f0-9]{64}$/, JSON.stringify(actual.unresolved));
  assert.deepEqual(actual.paths, [policy, manifest, program]);
  const { repo, head } = fixtureRepo(t, source('justfile'), { extra: {
    [program]: source(program), [policy]: source(policy), [manifest]: source(manifest),
    [data]: '{}', 'genesis/data/lamad/paths/p.json': '{}', 'genesis/data/account-packages/p.json': '{}',
  } });
  const inventory = rev => recipeProgramInventoryAt(repo, rev, name, { env });
  const first = inventory(head);
  assert.equal(first.digest, actual.digest, 'candidate JSON content is separate from machinery');
  const added = commitFiles(repo, { 'genesis/data/lamad/content/two.json': '{}' }, 'another flat candidate read');
  assert.equal(inventory(added).digest, first.digest);
  const changed = commitFiles(repo, { [policy]: '{"enum":["local"]}' }, 'change policy');
  assert.ok(inventory(changed).digest);
  assert.notEqual(inventory(changed).digest, first.digest);
  symlinkSync('one.json', join(repo, 'genesis/data/lamad/content/link.json'));
  const linked = commitFiles(repo, {}, 'link in data lookup');
  assert.equal(inventory(linked).digest, null);
  assert.match(inventory(linked).unresolved.join(' '), /non-regular data lookup/);
  git(repo, ['switch', '-qc', 'changed-program', head]);
  const newProgram = commitFiles(repo, { [program]: source(program) + "\nawait import(process.env.RENDERER);\n" }, 'new unreviewed runtime lookup');
  assert.equal(inventory(newProgram).digest, null);
  assert.ok(inventory(newProgram).paths.includes(program));
  const undeclared = commitFiles(repo, { [program]: source(program), [manifest]: '{}' }, 'no input declaration');
  assert.match(inventory(undeclared).unresolved.join(' '), /outside the declared manifest inputs/);
  git(repo, ['rm', '-q', policy]);
  const absent = commitFiles(repo, { [manifest]: source(manifest) }, 'missing policy');
  assert.equal(inventory(absent).digest, null);
  assert.ok(inventory(absent).paths.includes(policy));
});

test('X1 binds schema-dna to its exact Node checker and verifies the locators in candidate data', { skip }, t => {
  const root = join(import.meta.dirname, '../..');
  const source = path => readFileSync(join(root, path), 'utf8');
  const name = '_gate-schema-dna';
  const program = 'elohim/sdk/schemas/scripts/check-dna.mjs';
  const declaration = 'elohim/holochain/dna/build-manifest.json';
  const dir = 'elohim/holochain/dna/elohim/zomes/content_store_integrity/src/';
  const enumPath = 'elohim/sdk/schemas/v1/enums/check.schema.json';
  const domain = 'elohim/sdk/domains/lamad/manifest.json';
  const terms = 'elohim/sdk/domains/lamad/manifest/attestations.json';
  const mirror = dir + 'lib.rs';
  const example = JSON.stringify({ enum: ['one'], _dnaMirror: { file: mirror, constant: 'CHECK' } });
  const extra = {
    [program]: source(program), [declaration]: source(declaration), 'package.json': source('package.json'),
    [enumPath]: example, [terms]: '{}', [mirror]: 'one',
    [dir + 'generated_enums.rs']: 'one', [dir + 'generated_attestation_kinds.rs']: 'two',
  };
  for (const key of ['imagodei', 'lamad', 'infrastructure', 'mishpat']) {
    const path = 'elohim/sdk/domains/' + key + '/manifest.json';
    extra[path] = source(path);
  }
  const { repo, head } = fixtureRepo(t, source('justfile'), { extra });
  const project = { name: 'schema-dna', ...JSON.parse(extra[declaration]).gate.projects['schema-dna'] };
  const inventory = rev => recipeProgramInventoryAt(repo, rev, name, { env, project });
  const first = inventory(head);
  assert.match(first.digest, /^[a-f0-9]{64}$/, JSON.stringify(first));
  assert.deepEqual(first.paths, [declaration, program, 'package.json']);
  assert.equal(inventory(commitFiles(repo, { [mirror]: 'changed candidate Rust', [terms]: '{"v":true}' }, 'candidate data')).digest, first.digest);
  for (const [path, text, reason] of [
    [domain, '{"attestations":{"$ref":"../../anything.json"}}', /unsupported schema-dna \$ref/],
    [domain, '{"attestations":{"$ref":"./manifest/unreviewed.json"}}', /unsupported schema-dna \$ref/],
    [enumPath, '{"_dnaMirror":{"file":"/etc/unreviewed.rs"}}', /unsupported schema-dna _dnaMirror/],
    [enumPath, '{"_dnaMirror":{"file":"justfile"}}', /unsupported schema-dna _dnaMirror/],
    [program, source(program) + "\nawait import(process.env.EXTRA);\n", /unreviewed program lookups/],
    ['package.json', JSON.stringify({ scripts: {
      'schema:check-dna': 'node ' + program, 'preschema:check-dna': 'echo changed',
    } }), /package command or hooks/],
  ]) {
    git(repo, ['switch', '-q', '--detach', head]);
    const partial = inventory(commitFiles(repo, { [path]: text }, 'unexpected lookup'));
    assert.equal(partial.digest, null);
    assert.match(partial.unresolved.join(' '), reason);
  }
  git(repo, ['switch', '-q', '--detach', head]);
  rmSync(join(repo, terms));
  symlinkSync('../manifest.json', join(repo, terms));
  const linked = inventory(commitFiles(repo, {}, 'ref points to a symlink'));
  assert.equal(linked.digest, null);
  assert.ok(linked.unresolved.some(reason => reason.includes(terms)));
});

test('X1 follows the subdirectory package, literal imports and spawned scripts with partial coverage', { skip }, t => {
  const recipe = 'gate:\n    cd p && pnpm run check\n    bash tools/verify.sh\n    node tools/worker.mjs\n    echo tools/display.mjs\n';
  const { repo, head } = fixtureRepo(t, recipe, { extra: {
    'p/package.json': '{"scripts":{"check":"node scripts/entry.mjs"}}',
    'p/scripts/entry.mjs': fixtureImport('next.mjs'),
    'p/scripts/next.mjs': fixtureImport('missing.mjs', 'export { value } from'),
    'tools/verify.sh': '#!/bin/sh\nnode tools/check.mjs\n',
    'tools/check.mjs': 'export const value=1;\n',
    'tools/display.mjs': 'throw Error();\n',
    'tools/worker.mjs': "import { spawnSync } from 'node:child_process';\nspawnSync(process.execPath, ['tools/child.mjs']);\n",
    'tools/child.mjs': 'process.exit(0);\n',
  } });
  const key = rev => recipeProgramInventoryAt(repo, rev, 'gate', { env });
  const before = key(head);
  assert.ok(before.paths.includes('p/scripts/missing.mjs'), JSON.stringify(before));
  assert.ok(before.unresolved.some(why => why.includes('missing.mjs')));
  assert.ok(before.paths.includes('tools/check.mjs'));
  assert.ok(before.paths.includes('tools/child.mjs'));
  assert.ok(!before.paths.includes('tools/display.mjs'));
  const supplied = commitFiles(repo, { 'p/scripts/missing.mjs': 'export const value = 1;\n' }, 'supply named import');
  assert.ok(key(supplied).inputs.some(([path]) => path === 'p/scripts/missing.mjs'));
  assert.equal(key(supplied).digest, null, 'pnpm and unaudited program internals remain unresolved');
});

test('X1 an unchanged recipe pulls a changed helper into sibling governance, while a different project stays eligible', { skip }, t => {
  const justfile = 'a: helper\n    true\n\nhelper:\n    node tools/check.mjs\n\nb:\n    true\n';
  const { repo, head } = fixtureRepo(t, justfile, { extra: { 'tools/check.mjs': 'process.exit(0)\n' } });
  git(repo, ['branch', '-f', 'dev', head]);
  const edited = commitFiles(repo, { 'tools/check.mjs': 'process.exit(1)\n' }, 'change helper');
  const project = recipe => ({ dir: '.', run: { kind: 'root-just', recipe } });
  const before = recipeProgramInventoryAt(repo, head, 'a', { env });
  const after = recipeProgramInventoryAt(repo, edited, 'a', { env });
  assert.deepEqual(after.paths, ['tools/check.mjs']);
  assert.notDeepEqual(before.inputs, after.inputs);
  assert.equal(after.digest, null, 'an interpreter can start other programs');
  assert.deepEqual(siblingGovernanceChange({ root: repo, project: project('a') }).paths, ['tools/check.mjs']);
  assert.equal(siblingGovernanceChange({ root: repo, project: project('b') }).changed, false);
  chmodSync(join(repo, 'tools/check.mjs'), 0o755);
  git(repo, ['add', 'tools/check.mjs']);
  git(repo, ['commit', '-qm', 'change program mode']);
  const modeChanged = git(repo, ['rev-parse', 'HEAD']);
  const executable = recipeProgramInventoryAt(repo, modeChanged, 'a', { env });
  assert.equal(executable.inputs[0][2], after.inputs[0][2], 'same program blob');
  assert.notEqual(executable.inputs[0][1], after.inputs[0][1], 'different executable mode');
  const unrelated = commitFiles(repo, { 'p/x.txt': 'an unrelated change' }, 'docs');
  assert.deepEqual(recipeProgramInventoryAt(repo, unrelated, 'b', { env }), recipeProgramInventoryAt(repo, head, 'b', { env }));
  assert.match(recipeProgramInventoryAt(repo, unrelated, 'b', { env }).digest, /^[0-9a-f]{64}$/);
});

test('X1 an absent helper or dynamic command cannot supply machinery equality and a project justfile scopes paths to its own directory', { skip }, t => {
  const { repo, base } = fixtureRepo(t, BASE, { extra: {
    'p/justfile': 'a:\n    node tools/gone.mjs\n\nb:\n    "$CHECKER"\n',
  } });
  const options = { env, file: 'p/justfile' };
  const missing = recipeProgramInventoryAt(repo, base, 'a', options);
  assert.deepEqual(missing.paths, ['p/tools/gone.mjs']);
  assert.match(missing.unresolved.join(' '), /unreadable or non-regular program p\/tools\/gone.mjs/);
  assert.equal(missing.digest, null);
  const dynamic = recipeProgramInventoryAt(repo, base, 'b', options);
  assert.equal(dynamic.digest, null);
  assert.ok(dynamic.unresolved.length);
});

test('X1 resolves literal pnpm exec directories per gate step and refuses ambiguous directories', { skip }, t => {
  const file = 'crates/views/justfile';
  const script = 'sdk/client/tests/contract.test.ts';
  const decoy = 'crates/views/tests/contract.test.ts';
  const opts = { env, file };
  const pnpm = 'pnpm --dir ../../sdk/client exec vitest run tests/contract.test.ts';
  const wrapper = 'bash ../../genesis/orchestrator/gate-steps.sh';
  const recipe = words => `gate:\n    ${words}\n`;
  const { repo, head } = fixtureRepo(t, BASE, { extra: {
    [file]: recipe(`${wrapper} ts -- ${pnpm} ::: local -- node tools/check.mjs`),
    [script]: 'export default 1;\n',
    [decoy]: 'export default 0;\n',
    'crates/views/tools/check.mjs': 'process.exit(0);\n',
  } });
  const project = { dir: 'crates/views', run: { kind: 'just', recipe: 'gate' } };
  git(repo, ['branch', '-f', 'dev', head]);
  const first = recipeProgramInventoryAt(repo, head, 'gate', opts);
  assert.ok(first.inputs.some(([path]) => path === script), JSON.stringify(first));
  assert.ok(first.inputs.some(([path]) => path === 'crates/views/tools/check.mjs'));
  assert.ok(!first.paths.includes(decoy));
  assert.equal(first.digest, null);
  const changed = commitFiles(repo, { [script]: 'export default 2;\n' }, 'edit actual pnpm input');
  const second = recipeProgramInventoryAt(repo, changed, 'gate', opts);
  assert.notDeepEqual(first.inputs, second.inputs);
  assert.deepEqual(siblingGovernanceChange({ root: repo, project }).paths, [script]);
  git(repo, ['branch', '-f', 'dev', changed]);
  const unrelated = commitFiles(repo, { [decoy]: 'export default 3;\n' }, 'edit same name outside the package');
  assert.deepEqual(second.inputs, recipeProgramInventoryAt(repo, unrelated, 'gate', opts).inputs);
  assert.equal(siblingGovernanceChange({ root: repo, project }).changed, false);
  for (const prefix of ['-C ../../sdk/client', '--dir=../../sdk/client']) {
    const commit = commitFiles(repo, { [file]: recipe(`exec pnpm ${prefix} exec vitest run tests/contract.test.ts`) }, prefix);
    assert.deepEqual(recipeProgramInventoryAt(repo, commit, 'gate', opts).paths, [script]);
  }
  for (const prefix of ['--dir "$PACKAGE"', '"$PNPM_FLAGS"', '--dir ../../sdk/client -C elsewhere',
    '--dir /outside', '--dir ../../../outside', '--dir ../../link/../sdk/client',
    '--filter client', '--workspace-root']) {
    const commit = commitFiles(repo, { [file]: recipe(`pnpm ${prefix} exec vitest run tests/contract.test.ts`) }, prefix);
    const result = recipeProgramInventoryAt(repo, commit, 'gate', opts);
    assert.deepEqual(result.paths, [], prefix);
    assert.equal(result.digest, null);
    assert.ok(result.unresolved.length);
  }
  const missing = commitFiles(repo, { [file]: recipe(pnpm.replace('contract.test.ts', 'gone.test.ts')) }, 'missing selected program');
  const partial = recipeProgramInventoryAt(repo, missing, 'gate', opts);
  assert.match(partial.unavailable, /sdk\/client\/tests\/gone.test.ts/);
  assert.equal(partial.digest, null);
});

test('X1 binds pnpm directories only at a launcher and keeps known programs of other commands', { skip }, t => {
  const testPath = 'tests/contract.test.ts';
  const helper = 'tools/dispatch.mjs';
  const scoped = 'sdk/client/entry.js';
  const wrapper = 'bash genesis/orchestrator/gate-steps.sh';
  const cases = [
    ['node-argument', `node ${helper} pnpm --dir "$OUT"`, [helper]],
    ['outer-script', `node ${helper} pnpm --dir sdk/client exec vitest run ${testPath}`, [helper]],
    ['dynamic-env', `env "$EXTRA" pnpm --dir sdk/client exec vitest run ${testPath}`, []],
    ['dynamic-command', `command "$EXTRA" pnpm --dir sdk/client exec vitest run ${testPath}`, []],
    ['dynamic-step', `${wrapper} lint -- node ${helper} ::: scoped -- pnpm --dir $PKG exec vitest run ${testPath}`, ['genesis/orchestrator/gate-steps.sh', helper]],
    ['filter-prod', `pnpm --filter-prod component exec vitest run ${testPath}`, []],
    ['filter-short', `pnpm -F component exec vitest run ${testPath}`, []],
    ['recursive', `pnpm recursive exec vitest run ${testPath}`, []],
    ['option-as-dir', `pnpm --dir --dir exec node ${helper}`, []],
    ['alias-as-dir', `pnpm --dir -C exec node ${helper}`, []],
    ['child-argument', 'pnpm --dir sdk/client exec node entry.js --dir elsewhere', [scoped]],
    ['bare-tsx', 'pnpm --dir sdk/client exec tsx entry.ts', ['sdk/client/entry.ts']],
    ['child-root', `pnpm --dir sdk/client exec vitest run --root elsewhere ${testPath}`, []],
    ['echo-operand', `pnpm --dir sdk/client exec echo ${testPath}`, []],
    ['opaque-script-operand', `pnpm --dir sdk/client exec ./entry.js ${testPath}`, [scoped]],
    ['unscoped-exec', `pnpm exec vitest run ${testPath}`, [testPath]],
    ['forwarded-exec', `command pnpm -C sdk/client exec vitest run ${testPath}`, [`sdk/client/${testPath}`]],
  ];
  const justfile = cases.map(([name, command]) => `${name}:\n    ${command}\n`).join('\n');
  const { repo, head } = fixtureRepo(t, justfile, { extra: {
    [testPath]: 'export default 0;\n', [helper]: 'process.exit(0);\n', [scoped]: 'process.exit(0);\n',
    'sdk/client/entry.ts': 'export default 1;\n',
    [`sdk/client/${testPath}`]: 'export default 1;\n',
    'genesis/orchestrator/gate-steps.sh': '#!/bin/bash\n',
  } });
  for (const [name, , expected] of cases) {
    const inventory = recipeProgramInventoryAt(repo, head, name, { env });
    assert.deepEqual(inventory.paths, expected, name);
    assert.deepEqual(inventory.inputs.map(([path]) => path), expected, name);
    assert.equal(inventory.digest, null, name);
  }
  git(repo, ['branch', '-f', 'dev', head]);
  commitFiles(repo, { [helper]: 'process.exit(1);\n' }, 'edit known outer program');
  const project = { dir: '.', run: { kind: 'root-just', recipe: 'node-argument' } };
  assert.deepEqual(siblingGovernanceChange({ root: repo, project }).paths, [helper]);
});

test('F3b binds only the named orchestrator launch and keeps its dynamic suite unresolved', { skip }, t => {
  const dir = 'genesis/orchestrator';
  const file = dir + '/justfile';
  const manifest = dir + '/build-manifest.json';
  const list = dir + '/suite-reads.json';
  const reporter = dir + '/suite-skips.mjs';
  const project = { name: 'orchestrator', dir, run: { kind: 'just', recipe: 'gate' } };
  const launch = 'node suite-run.mjs named';
  const gate = 'gate:\n    ' + launch + '\n';
  const config = run => JSON.stringify({ gate: { projects: { orchestrator: { dir, run } } } });
  const { repo, base } = fixtureRepo(t, BASE, { extra: {
    [file]: gate, [manifest]: config(project.run), [dir + '/suite-run.mjs']: '// runner\n',
    [list]: '{}', [reporter]: '// reporter\n', 'other/justfile': gate,
  } });
  const read = (commit, extra = {}) => {
    const inventory = recipeProgramInventoryAt(repo, commit, 'gate', { env, project, file, ...extra });
    assert.equal(inventory.digest, null, 'the suite still dispatches unaudited programs');
    return inventory;
  };
  const bound = read(base);
  assert.deepEqual(bound.paths, [manifest, list, dir + '/suite-run.mjs', reporter]);
  assert.ok(bound.unresolved.includes('gate: named suite dispatch remains unaudited'));
  assert.ok(!bound.unresolved.includes('gate: unresolved command node'));
  for (const path of [list, reporter]) {
    const changed = commitFiles(repo, { [path]: 'changed\n' }, path);
    const input = inventory => inventory.inputs.find(([file]) => file === path);
    assert.notDeepEqual(input(read(changed)), input(bound), path);
  }
  assert.ok(!read(base, { file: 'other/justfile' }).paths.includes('other/suite-reads.json'));
  assert.ok(read(base, { project: { ...project, name: 'other' } }).unresolved.some(s => s.includes('outside its binding')));
  const moved = commitFiles(repo, { [manifest]: config({ kind: 'root-just', recipe: 'gate' }) }, 'other dispatch');
  assert.ok(read(moved).unresolved.some(s => s.includes('outside its binding')));
  const display = commitFiles(repo, { [file]: 'gate:\n    echo ' + launch + '\n' }, 'display only');
  const echo = recipeProgramInventoryAt(repo, display, 'gate', { env, project, file });
  assert.deepEqual(echo.paths, [], 'a literal echo runs no suite');
  for (const body of ['node suite-run.mjs tree', launch + ' extra', 'env ' + launch,
    launch + ' && true', launch + '\n    echo again', 'node suite-run.mjs "$SIDE"']) {
    const changed = commitFiles(repo, { [file]: 'gate:\n    ' + body + '\n', [manifest]: config(project.run) }, body);
    assert.ok(!read(changed).paths.includes(list), body);
  }
});

test('F3b follows named suite programs across directories and retains gaps without promoting reads', { skip }, t => {
  const dir = 'genesis/orchestrator';
  const file = dir + '/justfile';
  const list = dir + '/suite-reads.json';
  const project = { name: 'orchestrator', dir, run: { kind: 'just', recipe: 'gate' } };
  const testFile = 'genesis/agentic/example.test.mjs';
  const helper = 'genesis/agentic/helper.mjs';
  const data = 'genesis/agentic/data.mjs';
  const tree = dir + '/tree.test.mjs';
  const entry = { file: '../agentic/example.test.mjs', reads: [data] };
  const suite = files => JSON.stringify({ groups: [{ runner: 'node', files }] });
  const { repo, base } = fixtureRepo(t, BASE, { extra: {
    [file]: 'gate:\n    node suite-run.mjs named\n',
    [dir + '/build-manifest.json']: JSON.stringify({ gate: { projects: { orchestrator: project } } }),
    [dir + '/suite-run.mjs']: '// runner\n', [dir + '/suite-skips.mjs']: '// reporter\n',
    [list]: suite([entry, { file: 'tree.test.mjs', tree: 'full checkout' }]),
    [testFile]: fixtureImport('helper.mjs'), [helper]: 'export default 1;\n', [data]: '// data\n', [tree]: '// tree\n',
  } });
  const read = commit => recipeProgramInventoryAt(repo, commit, 'gate', { env, project, file });
  const before = read(base);
  assert.equal(before.digest, null);
  assert.equal(before.unavailable, null);
  for (const path of [testFile, helper]) assert.ok(before.inputs.some(([name]) => name === path), path);
  for (const path of [data, tree]) assert.ok(!before.paths.includes(path), path);
  const changed = commitFiles(repo, { [helper]: 'export default 2;\n' }, 'import drift');
  assert.notDeepEqual(read(changed).inputs, before.inputs);
  assert.deepEqual(governanceChangeAt({ root: repo, base, head: changed, env, project, spawn: spawnSync }).paths, [helper]);
  const invalid = commitFiles(repo, { [list]: suite([null, { file: '../../../escape.test.mjs' },
    { file: '--option.test.mjs' }, entry, { file: 'missing.test.mjs', reads: [] }]) }, 'bad operands');
  const partial = read(invalid);
  assert.equal(partial.digest, null);
  assert.ok(partial.paths.includes(helper));
  assert.equal(partial.unresolved.filter(row => row.startsWith('unsupported named suite operand')).length, 3);
  assert.match(partial.unavailable, /missing\.test\.mjs/);
  const runner = commitFiles(repo, { [list]: suite([entry]).replace('"node"', '"node-tsx"') }, 'runner drift');
  const unsupported = read(runner);
  assert.ok(unsupported.paths.includes(helper));
  assert.ok(unsupported.unresolved.includes('unsupported named suite runner: "node-tsx"'));
  assert.equal(unsupported.digest, null);
});

test('F3b follows tool probes and package roots without executing candidate commands', { skip }, t => {
  const dir = 'genesis/orchestrator';
  const file = dir + '/justfile';
  const list = dir + '/suite-reads.json';
  const project = { name: 'orchestrator', dir, run: { kind: 'just', recipe: 'gate' } };
  const { repo, base } = fixtureRepo(t, BASE, { extra: {
    [file]: 'gate:\n    node suite-run.mjs named\n',
    [dir + '/build-manifest.json']: JSON.stringify({ gate: { projects: { orchestrator: project } } }),
    [dir + '/suite-run.mjs']: '// runner', [dir + '/suite-skips.mjs']: '// reporter',
    [list]: JSON.stringify({ groups: [], tools: [['./bin/bash', '../probe.sh'], ['bash', '-c', 'untracked.sh'],
      ['python3', '../../../escape.py'], ['node', false]], modules: { sdk: ['package'], '../foreign': [] } }),
    [dir + '/bin/bash']: 'exit 99', 'genesis/probe.sh': 'exit 99', 'sdk/package.json': '{}', 'pnpm-lock.yaml': 'lockfileVersion: 9',
  } });
  const read = commit => recipeProgramInventoryAt(repo, commit, 'gate', { env, project, file });
  const inventory = read(base);
  assert.equal(inventory.unavailable, null);
  assert.equal(inventory.digest, null);
  const changed = 'named suite probe list differs from the reviewed argv';
  assert.ok(inventory.unresolved.includes(changed));
  const { tools } = JSON.parse(readFileSync(join(import.meta.dirname, 'suite-reads.json')));
  const probes = rows => read(commitFiles(repo, { [list]: JSON.stringify({ groups: [], tools: rows }) }, 'probe argv'));
  assert.ok(!probes(tools).unresolved.includes(changed));
  assert.ok(probes(tools.filter(([name]) => name !== 'python3')).unresolved.includes(changed));
  assert.ok(probes(tools.map(row => row.filter(arg => arg !== '-I'))).unresolved.includes(changed));
  assert.ok(inventory.unresolved.includes('named suite probe outside checkout'));
  assert.ok(inventory.unresolved.includes('named suite probe argv unreadable'));
  assert.ok(inventory.unresolved.includes('unsupported suite package directory: "../foreign"'));
  assert.ok(inventory.unresolved.includes('named suite installed package closure remains unaudited'));
  for (const path of [dir + '/bin/bash', 'genesis/probe.sh', 'sdk/package.json', 'pnpm-lock.yaml']) {
    assert.ok(inventory.paths.includes(path), path);
    git(repo, ['switch', '-q', '--detach', base]);
    const head = commitFiles(repo, { [path]: 'changed' }, path);
    const next = read(head);
    assert.deepEqual(next.paths, inventory.paths);
    assert.notDeepEqual(inventory.inputs, next.inputs);
    assert.equal(next.digest, null);
  }
});

test('F3b tracks Jenkins lint and its CPS hook in both suites without admitting shell execution', { skip }, t => {
  const dir = 'genesis/orchestrator';
  const file = dir + '/justfile';
  const script = dir + '/scripts/lint-jenkinsfiles-fast.sh';
  const hook = '.claude/hooks/jenkinsfile-method-size.py';
  const fixture = 'lint-jenkinsfiles-fast.test.mjs';
  const list = dir + '/suite-reads.json';
  const suite = reads => JSON.stringify({ groups: [{ runner: 'node', files: [{ file: fixture, reads }] }] });
  const source = path => readFileSync(join(import.meta.dirname, '../..', path), 'utf8');
  const projects = {
    orchestrator: { dir, run: { kind: 'just', recipe: 'gate' } },
    'orchestrator-tree': { dir, run: { kind: 'just', recipe: 'gate-tree' } },
  };
  const { repo, base } = fixtureRepo(t, BASE, { extra: {
    '.gitignore': '', // Include the tracked CPS hook under .claude in this fixture.
    [file]: 'gate:\n    node suite-run.mjs named\ngate-tree: lint\nlint:\n    bash scripts/lint-jenkinsfiles-fast.sh\n',
    [dir + '/build-manifest.json']: JSON.stringify({ gate: { projects } }),
    [dir + '/suite-run.mjs']: '// runner\n', [dir + '/suite-skips.mjs']: '// reporter\n',
    [list]: suite([script, hook]), [dir + '/' + fixture]: source(dir + '/' + fixture),
    [script]: source(script), [hook]: source(hook),
  } });
  const read = (commit, name) => {
    const project = { name, ...projects[name] };
    const result = recipeProgramInventoryAt(repo, commit, project.run.recipe, { env, project, file });
    assert.equal(result.digest, null);
    return result;
  };
  for (const name of Object.keys(projects)) {
    const before = read(base, name);
    for (const path of [script, hook]) {
      assert.ok(before.inputs.some(([p]) => p === path), name + ' missing ' + path + ' ' + before.unresolved.join(', '));
      const changed = commitFiles(repo, { [path]: source(path) + '\n# drift\n' }, 'program drift');
      assert.notDeepEqual(read(changed, name).inputs, before.inputs);
      git(repo, ['switch', '-q', '--detach', base]);
    }
    const docs = commitFiles(repo, { 'docs/unrelated.md': 'note\n' }, 'docs');
    assert.deepEqual(read(docs, name).inputs, before.inputs);
    git(repo, ['switch', '-q', '--detach', base]);
  }
  const gap = commitFiles(repo, { [list]: suite([script]) }, 'undeclared CPS hook');
  assert.ok(read(gap, 'orchestrator').unresolved.includes(fixture + ': missing declared read of ' + hook));
});

test('F3b tracks the named Berth test and the hook it slices without admitting shell execution', { skip }, t => {
  const dir = 'genesis/orchestrator';
  const file = dir + '/justfile';
  const list = dir + '/suite-reads.json';
  const testFile = dir + '/prepush-berth.test.mjs';
  const hook = '.husky/pre-push.bash';
  const markers = dir + '/gate-landing-markers.mjs';
  const project = { name: 'orchestrator', dir, run: { kind: 'just', recipe: 'gate' } };
  const entry = { file: 'prepush-berth.test.mjs', reads: [hook] };
  const suite = files => JSON.stringify({ groups: [{ runner: 'node', files }] });
  const listText = suite([entry]);
  const source = path => readFileSync(join(import.meta.dirname, '../..', path), 'utf8');
  const { repo, base } = fixtureRepo(t, BASE, { extra: {
    [file]: 'gate:\n    node suite-run.mjs named\n',
    [dir + '/build-manifest.json']: JSON.stringify({ gate: { projects: { orchestrator: project } } }),
    [dir + '/suite-run.mjs']: '// runner\n', [dir + '/suite-skips.mjs']: '// reporter\n',
    [list]: listText, [testFile]: source(testFile), [hook]: source(hook), [markers]: source(markers),
  } });
  const read = commit => {
    const inventory = recipeProgramInventoryAt(repo, commit, 'gate', { env, project, file });
    assert.equal(inventory.digest, null, 'the fixture constructs its own shell and PATH');
    return inventory;
  };
  const view = commit => suiteInventory({ root: repo, commit, listText }).digest;
  const before = read(base);
  assert.ok(before.unresolved.includes('prepush-berth.test.mjs: nested shell execution remains unaudited'));
  for (const [path, anchor] of [
    [testFile], [hook, 'Berth: integration claims'], [hook, 'Phase L: land in the CAS window'], [markers],
  ]) {
    assert.ok(before.inputs.some(([name]) => name === path), path);
    const bytes = source(path);
    const edited = anchor ? bytes.replace(anchor, anchor + '\n# fixture drift ') : bytes + '\n';
    assert.notEqual(edited, bytes);
    const head = commitFiles(repo, { [path]: edited }, anchor ?? path);
    assert.notEqual(view(head), view(base), path);
    assert.notDeepEqual(read(head).inputs, before.inputs, path);
    assert.deepEqual(governanceChangeAt({ root: repo, base, head, env, project, spawn: spawnSync }).paths, [path]);
    git(repo, ['switch', '-q', '--detach', base]);
  }
  const docs = commitFiles(repo, { 'docs/unrelated.md': 'note\n' }, 'unrelated');
  assert.equal(view(docs), view(base));
  assert.deepEqual(read(docs).inputs, before.inputs);
  assert.equal(governanceChangeAt({ root: repo, base, head: docs, env, project, spawn: spawnSync }).changed, false);
  const other = { file: 'other.test.mjs', reads: [hook] };
  const moved = commitFiles(repo, { [list]: suite([other, { file: entry.file, tree: 'moved' }]) }, 'other reader');
  assert.ok(!read(moved).paths.includes(hook), 'a declared read alone does not establish execution');
  const drift = commitFiles(repo, { [list]: suite([other, { ...entry, reads: [] }]) }, 'lost read');
  assert.ok(read(drift).unresolved.some(row => row.includes('prepush-berth.test.mjs') && row.includes(hook)));
  const malformed = commitFiles(repo, { [list]: '{' }, 'malformed list');
  assert.ok(read(malformed).unresolved.includes('named suite list unreadable'));
});

test('F3b follows hook and worker shell launches even when their reads disappear', { skip }, t => {
  const dir = 'genesis/orchestrator';
  const file = dir + '/justfile';
  const list = dir + '/suite-reads.json';
  const project = { name: 'orchestrator', dir, run: { kind: 'just', recipe: 'gate' } };
  const hook = '.husky/pre-push.bash';
  const changed = dir + '/push-changed-files.sh';
  const cases = [
    ['prepush-carry', hook], ['prepush-head-landing', hook], ['prepush-landing', hook],
    ['prepush-read-shadow', hook], ['prepush-ra-strays', hook], ['prepush-submodules', hook],
    ['prepush-reading', hook], ['prepush-self', hook, changed], ['read-select-hook', hook, changed],
    ['push-changed-files', changed],
    ...['build-compute-worker', 'publish-compute-worker', 'capture-compute-worker-grant']
      .map(name => ['../../scripts/ci/' + name, 'scripts/ci/' + name + '.sh']),
  ];
  const programs = [...new Set(cases.flatMap(([, ...scripts]) => scripts))];
  const entries = cases.map(([name, ...reads]) => ({ file: name + '.test.mjs', reads }));
  const suite = files => JSON.stringify({ groups: [{ runner: 'node', files }] });
  const { repo, base } = fixtureRepo(t, BASE, { extra: {
    [file]: 'gate:\n    node suite-run.mjs named\n',
    [dir + '/build-manifest.json']: JSON.stringify({ gate: { projects: { orchestrator: project } } }),
    [dir + '/suite-run.mjs']: '// runner', [dir + '/suite-skips.mjs']: '// reporter',
    [list]: suite(entries),
    ...Object.fromEntries(entries.map(entry => [join(dir, entry.file), '// fixture'])),
    ...Object.fromEntries(programs.map(script => [script, 'true\n'])),
  } });
  const read = rev => recipeProgramInventoryAt(repo, rev, 'gate', { env, file, project });
  const before = read(base);
  assert.equal(before.unavailable, null);
  assert.equal(before.digest, null);
  assert.ok(!before.unresolved.some(row => row.includes('missing declared read')));
  let prior = base;
  for (const script of programs) {
    assert.ok(before.paths.includes(script), script);
    const head = commitFiles(repo, { [script]: 'false\n' }, script);
    assert.deepEqual(governanceChangeAt({ root: repo, base: prior, head, env, project, spawn: spawnSync }).paths, [script]);
    prior = head;
  }
  const drift = commitFiles(repo, { [list]: suite(entries.map(({ file }) => ({ file, reads: [] }))) }, 'lost reads');
  const partial = read(drift);
  for (const entry of entries) for (const script of entry.reads) {
    assert.ok(partial.unresolved.includes(entry.file + ': missing declared read of ' + script));
  }
  assert.equal(partial.digest, null);
});

test('F3b tracks tree Python dispatch at the requested commit without admitting it', { skip }, t => {
  const dir = 'genesis/orchestrator';
  const file = dir + '/justfile';
  // Historic, ambient launches must continue to report their partial inputs.
  const berth = '    cd ../.. && python3 -m unittest genesis/agentic/berth_test.py';
  const harvest = `    #!/usr/bin/env bash
    set -euo pipefail
    for suite in ../../.claude/scripts/_lib/__tests__/ci_harvest_*_test.py; do
      python3 "$suite"
    done`;
  const fixture = 'gate-tree: test-berth test-harvest\n\ntest-berth:\n' + berth + '\n\ntest-harvest:\n' + harvest + '\n';
  const lib = '.claude/scripts/_lib/';
  const suite = lib + '__tests__/ci_harvest_one_test.py';
  const more = lib + '__tests__/ci_harvest_two_test.py';
  const hook = '.claude/hooks/berth-session.py';
  const shared = lib + '__init__.py';
  const guard = '.claude/hooks/cargo-disk-guard.py';
  const watcher = 'genesis/agentic/bin/held-tool-watch';
  const parser = 'genesis/scripts/quiesce-timeline.py';
  const berthPaths = [guard, watcher, 'genesis/agentic/berth_test.py', 'genesis/agentic/bin/berth', hook, 'justfile',
    shared, lib + 'session.py', lib + 'deadline.py', lib + 'epr_client.py'];
  const delivery = dir + '/delivery-series.mjs';
  const attest = dir + '/scripts/brit-attest.mjs';
  const registry = dir + '/pipeline-registry.mjs';
  const harvestPaths = [delivery, attest, registry, parser, suite, '.claude/scripts/ci-harvest.py', lib + 'concern_routes.py', shared];
  const paths = [...new Set([...berthPaths, ...harvestPaths])].sort();
  const { repo, base } = fixtureRepo(t, BASE, { extra: {
    '.gitignore': '', [file]: fixture, [lib + '__tests__/other_test.py']: 'pass\n',
    ...Object.fromEntries(paths.filter(p => p !== 'justfile').map(p => [p, 'pass\n'])),
    [delivery]: '// separate entry point',
    [attest]: fixtureImport('../pipeline-registry.mjs'),
  } });
  const read = (rev, name = 'gate-tree') => recipeProgramInventoryAt(repo, rev, name, { env, file });
  const before = read(base);
  assert.deepEqual(before.paths, paths);
  assert.equal(before.unavailable, null);
  assert.equal(before.digest, null);
  assert.deepEqual(read(base, 'test-berth').paths, berthPaths.sort());
  assert.deepEqual(read(base, 'test-harvest').paths, harvestPaths.sort());
  const changed = commitFiles(repo, { [hook]: '# heartbeat\n', [more]: 'pass\n' }, 'hook and new suite');
  assert.deepEqual(read(changed).paths, [...paths, more].sort());
  assert.deepEqual(read(base).inputs, before.inputs, 'ignore later checkout additions');
  const project = { dir, run: { kind: 'just', recipe: 'gate-tree' } };
  const governance = siblingGovernanceChange({ root: repo, project });
  assert.deepEqual(governance.paths.sort(), [hook, more].sort());
  const unrelated = commitFiles(repo, { 'guide.md': 'no commands\n' }, 'docs');
  assert.deepEqual(read(unrelated).inputs, read(changed).inputs);
  let prior = unrelated;
  for (const [loader, recipe, other] of [[guard, 'test-berth', 'test-harvest'],
    [watcher, 'test-berth', 'test-harvest'], [parser, 'test-harvest', 'test-berth'],
    [registry, 'test-harvest', 'test-berth'], [delivery, 'test-harvest', 'test-berth'],
    [attest, 'test-harvest', 'test-berth']]) {
    const original = readFileSync(join(repo, loader), 'utf8');
    const comment = loader.endsWith('.mjs') ? '//' : '#';
    const drift = commitFiles(repo, { [loader]: original + '\n' + comment + ' changed loader\n' }, loader);
    assert.notDeepEqual(read(drift, recipe).inputs, read(prior, recipe).inputs);
    assert.deepEqual(read(drift, other).inputs, read(prior, other).inputs);
    assert.equal(read(drift).digest, null);
    const delta = governanceChangeAt({ root: repo, base: prior, head: drift, env, project, spawn: spawnSync });
    assert.deepEqual(delta.paths, [loader]);
    prior = drift;
  }
  const altered = commitFiles(repo, { [file]: fixture.replace('cd ../..', 'cd ..').replace('python3 "$suite"', 'echo "$suite"') }, 'different launches');
  assert.deepEqual(read(altered).paths, []);
  assert.equal(read(altered).digest, null);
});

test('F3b follows tree suite package dispatch, imports, tsx and shell operands only', { skip }, t => {
  const dir = 'genesis/orchestrator';
  const file = dir + '/justfile';
  const manifest = dir + '/package.json';
  const list = dir + '/suite-reads.json';
  const source = readFileSync(join(import.meta.dirname, 'justfile'), 'utf8');
  const recipe = 'gate-tree: test-suite-tree\n\ntest-suite-tree:\n' +
    source.split('test-suite-tree:\n')[1].split('\n\n')[0].replace(/    if \[\[ "\$\{GATE_TREE_CARRIED[\s\S]*$/, '    pnpm run test:tree') + '\n';
  const script = value => JSON.stringify({ scripts: { 'test:tree': value } });
  const group = (runner, file) => ({ runner, files: [{ file, tree: 'checkout' }] });
  const groups = [group('bash', '../../scripts/run.test.sh'), group('node-tsx', '../scripts/render.test.mjs'),
    { runner: 'node', files: [{ file: 'unit.test.mjs', tree: true }, { file: 'named.test.mjs' }] }];
  const { repo, base } = fixtureRepo(t, BASE, { extra: {
    [file]: recipe, [manifest]: script('node suite-run.mjs tree'), [list]: JSON.stringify({ groups }),
    [dir + '/suite-run.mjs']: '// runner\n', [dir + '/unit.test.mjs']: fixtureImport('child.mjs'),
    [dir + '/child.mjs']: 'export default 1;\n', 'genesis/scripts/render.test.mjs': fixtureImport('render.ts'),
    'genesis/scripts/render.ts': fixtureImport('util.js'), 'genesis/scripts/util.ts': 'export default 1;\n',
    'scripts/run.test.sh': 'true\n', 'package.json': '{}', 'pnpm-lock.yaml': 'lockfileVersion: 9',
  } });
  const read = rev => recipeProgramInventoryAt(repo, rev, 'gate-tree', { env, file });
  const before = read(base);
  assert.deepEqual(before.paths, [manifest, list, dir + '/suite-run.mjs', dir + '/unit.test.mjs',
    dir + '/child.mjs', 'genesis/scripts/render.test.mjs', 'genesis/scripts/render.ts',
    'genesis/scripts/util.ts', 'scripts/run.test.sh', 'package.json', 'pnpm-lock.yaml'].sort());
  assert.ok(before.unresolved.includes('tree suite installed tsx closure remains unaudited'));
  const runner = dir + '/scripts/runner-gate-keys.mjs';
  const wrapper = 'scripts/ci/runner-gate-keys.sh';
  const helper = dir + '/scripts/brit-helper.sh';
  const tests = ['runner-gate-keys.test.mjs', 'brit-helper.test.mjs'];
  const missing = read(commitFiles(repo, {
    [list]: JSON.stringify({ groups: tests.map(test => group('node', test)) }),
    ...Object.fromEntries(tests.map(test => [dir + '/' + test, '// dynamic dispatch'])),
  }, 'missing shell children'));
  const children = [runner, wrapper, helper];
  for (const path of children) assert.ok(missing.unresolved.includes('unreadable or non-regular program ' + path));
  assert.equal(missing.digest, null);
  assert.ok(!missing.paths.includes('pnpm-lock.yaml'));
  const complete = read(commitFiles(repo, Object.fromEntries(children.map(path => [path, ''])), 'add children'));
  assert.equal(complete.unavailable, null);
  assert.equal(complete.digest, null);
  assert.deepEqual(read(commitFiles(repo, { 'guide.md': 'docs' }, 'unrelated')).inputs, complete.inputs);
  let previous = complete;
  for (const path of children) {
    const next = read(commitFiles(repo, { [path]: 'changed' }, path));
    assert.notDeepEqual(next.inputs, previous.inputs);
    assert.equal(next.digest, null);
    previous = next;
  }
  assert.equal(before.digest, null);
  assert.equal(before.unavailable, null);
  const nested = read(commitFiles(repo, {
    [list]: JSON.stringify({ groups: [group('node-tsx', '../scripts/check.test.ts'), group('bash', '../../scripts/run.test.sh')] }),
    'genesis/scripts/check.test.ts': "import { spawnSync } from 'node:child_process';\nspawnSync(process.execPath, ['inner.mjs']);\n",
    'scripts/run.test.sh': 'bash inner.sh\n',
    [dir + '/inner.sh']: 'true', [dir + '/inner.mjs']: '// child',
  }, 'suite-relative child programs'));
  const alias = read(commitFiles(repo, {
    'genesis/scripts/check.test.ts': fixtureImport('worker.js'),
    'genesis/scripts/worker.ts': 'export {}',
    'genesis/scripts/worker.js': 'export {}',
  }, 'tsx alternatives'));
  assert.ok(alias.unresolved.some(row => row.startsWith('tsx import resolution:')));
  for (const suffix of ['.ts', '.js', '.tsx', '.jsx']) {
    const row = alias.lookupInventory.listings.find(entry => entry.path === 'genesis/scripts' && entry.suffix === suffix);
    assert.equal(row.names.includes('worker' + suffix), ['.ts', '.js'].includes(suffix));
  }
  assert.ok(nested.paths.includes(dir + '/inner.sh'));
  assert.ok(nested.paths.includes(dir + '/inner.mjs'));
  assert.equal(nested.digest, null);
  git(repo, ['switch', '-q', '--detach', base]);
  const treeEnv = { tools: {}, versions: { node: 'v' }, toolDirs: { node: '.' } };
  const malformed = read(commitFiles(repo, { [list]: JSON.stringify({ groups, treeEnv }) }, 'bad tools'));
  assert.ok(malformed.unresolved.includes('tree suite environment: tools is not a list of names'));
  assert.deepEqual(malformed.paths, before.paths);
  assert.equal(malformed.digest, null);
  const live = 'prepush-gate-live.test.mjs';
  const hook = '.husky/pre-push.bash';
  const sliced = commitFiles(repo, {
    [list]: JSON.stringify({ groups: [group('node', live)] }),
    [dir + '/' + live]: '// fixture', [hook]: 'true\n',
  }, 'tree hook fixture');
  assert.ok(read(sliced).paths.includes(hook));
  assert.equal(read(sliced).digest, null);
  const invalid = commitFiles(repo, { [list]: JSON.stringify({ groups: [...groups, group('bash', '../../../escape.test.sh'),
    group('node', '--help.test.mjs'), group('other', 'unit.test.mjs')] }) }, 'bad dispatch');
  const partial = read(invalid);
  assert.equal(partial.unresolved.filter(reason => reason.startsWith('unsupported tree suite operand')).length, 2);
  assert.ok(partial.unresolved.includes('unsupported tree suite runner: "other"'));
  assert.deepEqual(partial.paths, before.paths);
  const changed = commitFiles(repo, { [manifest]: script('node suite-run.mjs named') }, 'change side');
  assert.ok(!read(changed).paths.includes(list));
  assert.equal(read(changed).digest, null);
  const drift = commitFiles(repo, { [file]: recipe.replace('pnpm run', 'echo pnpm run') }, 'display only');
  assert.ok(!read(drift).paths.includes(list));
});

test('X1 binds the GroovyMain script operand to the gate that runs it', { skip }, t => {
  const dir = 'genesis/orchestrator';
  const file = `${dir}/justfile`;
  const script = `${dir}/baseline-recovery-test.groovy`;
  const pipeline = dir + '/Jenkinsfile';
  const source = path => readFileSync(join(import.meta.dirname, '../..', path), 'utf8');
  const classpath = "'node_modules/npm-groovy-lint/lib/java/groovy/lib/*'";
  const launch = `java -cp ${classpath} groovy.ui.GroovyMain`;
  const operand = '{{justfile_directory()}}/baseline-recovery-test.groovy';
  const decoy = '{{justfile_directory()}}/argument.groovy';
  const controls = {
    display: `echo ${launch} ${operand}`,
    heredoc: `#!/bin/sh\n    cat <<'END'\n    ${launch} baseline-recovery-test.groovy\n    END`,
    lookalike: `other-java -cp ${classpath} groovy.ui.GroovyMain ${operand}`,
    'other-class': `java -cp ${classpath} example.Main ${operand}`,
    'dynamic-launcher': `"$JAVA" -cp ${classpath} groovy.ui.GroovyMain ${operand}`,
    'dynamic-classpath': `java -cp "$GROOVY_CP" groovy.ui.GroovyMain ${operand}`,
    'expanded-classpath': `java -cp libs/* groovy.ui.GroovyMain ${operand}`,
    'dynamic-script': `${launch} "$SCRIPT" ${operand}`,
  };
  const justfile = [
    'gate-tree: test-baseline-recovery',
    `test-baseline-recovery:\n    ${launch} baseline-recovery-test.groovy ${decoy} pnpm files/report.mjs {{justfile_directory()}}/expected.json`,
    ...Object.entries(controls).map(([name, cmd]) => `${name}:\n    ${cmd}`),
  ].join('\n\n') + '\n';
  const { repo, base } = fixtureRepo(t, BASE, { extra: {
    [file]: justfile, [script]: source(script), [pipeline]: source(pipeline), [`${dir}/argument.groovy`]: 'println 2\n',
  } });
  const opts = { env, file };
  const before = recipeProgramInventoryAt(repo, base, 'gate-tree', opts);
  assert.deepEqual(before.paths, [pipeline, script]);
  assert.deepEqual(before.inputs, [pipeline, script].map(path =>
    [path, '100644', git(repo, ['rev-parse', `${base}:${path}`])]));
  assert.equal(before.digest, null, 'classpath and script internals are unexamined');
  assert.ok(before.unresolved.some(reason => reason.startsWith('test-baseline-recovery:')));
  const exact = commitFiles(repo, {
    [file]: `gate-tree: test-baseline-recovery\n\ntest-baseline-recovery:\n    ${launch} baseline-recovery-test.groovy\n`,
  }, 'literal launcher');
  const startup = recipeProgramInventoryAt(repo, exact, 'gate-tree', {
    file, env: { ...env, JAVA_TOOL_OPTIONS: '-Dprobe=1' },
  });
  assert.deepEqual(startup.paths, before.paths);
  assert.equal(startup.digest, null);
  assert.ok(startup.unresolved.includes('test-baseline-recovery: JVM startup override JAVA_TOOL_OPTIONS'));
  git(repo, ['switch', '-q', '--detach', base]);
  const governance = recipe => siblingGovernanceChange({ root: repo, project: { dir, run: { kind: 'just', recipe } } });
  const drift = source(pipeline).replace(/^(?:boolean|def) commitPresent\(.*$/m, '$& return false');
  assert.notEqual(drift, source(pipeline));
  const edited = commitFiles(repo, { [pipeline]: drift }, 'change an executed Jenkinsfile method');
  const after = recipeProgramInventoryAt(repo, edited, 'gate-tree', opts);
  assert.notDeepEqual(after.inputs, before.inputs);
  assert.equal(after.digest, null);
  assert.deepEqual(governance('gate-tree').paths, [pipeline]);
  git(repo, ['switch', '-q', '--detach', base]);
  const changed = commitFiles(repo, { [script]: 'println 3\n' }, 'change only the Groovy script');
  assert.notDeepEqual(recipeProgramInventoryAt(repo, changed, 'gate-tree', opts).inputs, before.inputs);
  assert.deepEqual(governance('gate-tree').paths, [script]);
  for (const name of Object.keys(controls)) {
    const inventory = recipeProgramInventoryAt(repo, changed, name, opts);
    assert.deepEqual(inventory.paths, [], name);
    assert.equal(governance(name).changed, false, name);
    if (name !== 'display') assert.equal(inventory.digest, null, name);
  }
});

test('X1 withholds equality when just evaluates an untracked expression outside the recipe body', { skip }, t => {
  const { repo } = fixtureRepo(t, BASE);
  const recipes = [
    "data := read('data.txt')\ncheck:\n    true\n",
    "check arg=(read('data.txt')):\n    true\n",
    'check arg=`cat data.txt`:\n    true\n',
    "check: (child read('data.txt'))\n    true\nchild arg:\n    true\n",
    'set shell := ["./tools/sh"]\ncheck:\n    true\n',
    'check:\n    #!./tools/sh\n    true\n',
    "set working-directory := 'other'\ncheck:\n    just child\nchild:\n    true\n",
  ];
  for (const justfile of recipes) {
    const commit = commitFiles(repo, { justfile, 'data.txt': 'input' }, 'recipe expression');
    const inventory = recipeProgramInventoryAt(repo, commit, 'check', { env });
    assert.equal(inventory.digest, null, justfile);
    assert.ok(inventory.unresolved.length, justfile);
  }
});

test('X1 shadow withholds a narrower key when an empty path set came from a dynamic program or redirection', { skip }, t => {
  for (const command of ['node "$PROGRAM"', 'echo result > "$FILE"']) {
    const { repo } = fixtureRepo(t, BASE);
    const active = BASE.replace('echo helper', command);
    const base = commitFiles(repo, { justfile: active }, 'dynamic helper');
    const head = commitFiles(repo, { justfile: active.replace('echo unrelated', 'echo revised') }, 'other recipe');
    const result = recipeKeyShadow(fixtureProject, { root: repo, base, commit: head, env, material: pathsMaterial });
    assert.match(result, /program inventory incomplete/);
    assert.doesNotMatch(result, /would not have moved/);
  }
});

/** A spawn that runs real git (and just), counting every call. */
function counting() {
  const calls = [];
  const spawn = (bin, args, opts) => { calls.push([bin, ...args].join(' ')); return spawnSync(bin === 'git' ? GIT : bin, args, opts); };
  return { spawn, calls };
}

test('the shadow line says the recipe file would not have moved the key when only another recipe changed', { skip }, t => {
  clearRecipeKeyCache();
  const { repo, base, head } = fixtureRepo(t, BASE.replace('echo b', 'echo B'));
  const line = recipeKeyShadow(fixtureProject, { root: repo, commit: head, env, material: pathsMaterial });
  assert.equal(line, `justfile changed since ${base.slice(0, 9)}, recipe closure unchanged — the recipe file would not have moved this key; shared machinery inventory incomplete`);
});

test('the shadow line names the changed closure member', { skip }, t => {
  clearRecipeKeyCache();
  const { repo, base, head } = fixtureRepo(t, BASE.replace('echo helper', 'echo HELPER'));
  assert.equal(recipeKeyShadow(fixtureProject, { root: repo, commit: head, env, material: pathsMaterial }),
    `justfile changed since ${base.slice(0, 9)}, recipe closure changed (_helper)`);
  const setting = fixtureRepo(t, BASE.replace('set dotenv-load := false', 'set dotenv-load := true'));
  assert.match(recipeKeyShadow(fixtureProject, { root: setting.repo, commit: setting.head, env, material: pathsMaterial }),
    /recipe closure changed \(settings\)$/);
});

test('an unchanged closure says which other piece holds the justfile, or that it cannot tell, or makes no claim when dirty', { skip }, t => {
  // Eight shadow calls on one budget: the default 5 s runs out when the suite loads the host.
  clearRecipeKeyCache({ totalMs: 60_000 });
  const { repo, head } = fixtureRepo(t, BASE.replace('echo b', 'echo B'));
  const shadow = (material, project = fixtureProject, dirty = false) =>
    recipeKeyShadow(project, { root: repo, commit: head, env, material: JSON.stringify(material), dirty });
  assert.match(shadow({ reads: { scope: 'tree', oid: 't' } }), /recipe closure unchanged, but the whole-tree read scope also holds the justfile — the justfile still moves this key; shared machinery inventory incomplete$/);
  assert.match(shadow({ reads: { scope: 'paths', oids: [{ path: 'justfile', oid: 'o' }] } }), /but the read set \(justfile\) also holds/);
  assert.match(shadow({ reads: { scope: 'paths', oids: [] } }, { ...fixtureProject, dir: '.' }), /but the root directory tree also holds/);
  assert.match(shadow({ reads: { scope: 'paths', oids: [] } }, { ...fixtureProject, manifestPath: 'p/missing.json' }),
    /recipe closure unchanged; whether another piece of the key holds the justfile cannot be told \(manifest p\/missing.json unreadable at [0-9a-f]{9}\)$/);
  assert.match(shadow({ reads: { scope: 'paths', oids: [] } }, { ...fixtureProject, steps: ['nope'] }), /cannot be told \(step nope has no readable inputs\)/);
  assert.match(shadow({}), /cannot be told \(the material names no read scope\)/);
  assert.match(shadow({ reads: { scope: 'paths', oids: [] } }, fixtureProject, true), /working tree is dirty or unknown, so no claim about the key is made$/);
  assert.match(shadow({ reads: { scope: 'paths', oids: [] } }, fixtureProject, null), /no claim about the key is made$/);
});

test('an unchanged justfile costs only the memoised base and blob reads, once per process', { skip }, t => {
  clearRecipeKeyCache();
  const same = fixtureRepo(t, BASE);
  const head = commitFiles(same.repo, { 'p/x.txt': 'y\n' }, 'not the justfile');
  const { spawn, calls } = counting();
  assert.equal(recipeKeyShadow(fixtureProject, { root: same.repo, commit: head, env, material: pathsMaterial, spawn }), null);
  assert.deepEqual(calls.map(call => call.split(' ').slice(0, 2).join(' ')), ['git merge-base', 'git merge-base', 'git rev-parse', 'git rev-parse'],
    'origin/dev (absent), dev, then the two justfile blob ids');
  const before = calls.length;
  assert.equal(recipeKeyShadow({ ...fixtureProject, name: 'second', run: { kind: 'root-just', recipe: '_gate-b' } },
    { root: same.repo, commit: head, env, material: pathsMaterial, spawn }), null);
  assert.equal(calls.length, before, 'a second project runs no subprocess at all');
});

test('no shadow line when off, for a project with its own justfile, or with no key computed', { skip }, t => {
  clearRecipeKeyCache();
  const edited = fixtureRepo(t, BASE.replace('echo b', 'echo B'));
  const { spawn, calls } = counting();
  const ask = (project, extra) => recipeKeyShadow(project, { root: edited.repo, commit: edited.head, env, material: pathsMaterial, spawn, ...extra });
  assert.equal(ask(fixtureProject, { env: { ...env, GATE_RECIPE_KEY: 'off' } }), null);
  assert.equal(ask({ ...fixtureProject, run: { kind: 'just', recipe: 'gate' } }), null);
  assert.equal(ask(fixtureProject, { material: undefined }), null, 'no key was computed, so there is no key to compare');
  assert.equal(calls.length, 0, 'none of these starts a subprocess');
  assert.equal(recipeKeyMode({}), 'shadow');
  assert.equal(recipeKeyMode({ GATE_RECIPE_KEY: 'on' }), 'shadow', 'there is no `on` yet');
  assert.equal(recipeKeyMode({ GATE_RECIPE_KEY: 'off' }), 'off');
});

test('with neither origin/dev nor dev, one line per process says so, then nothing', t => {
  clearRecipeKeyCache();
  const { repo, head } = fixtureRepo(t, BASE.replace('echo b', 'echo B'), { branch: 'trunk' });
  const ask = name => recipeKeyShadow({ ...fixtureProject, name }, { root: repo, commit: head, env, material: pathsMaterial, spawn: counting().spawn });
  assert.match(ask('one'), /neither origin\/dev nor dev resolves here/);
  assert.equal(ask('two'), null);
});

test('the dump runs once per justfile per process, however many projects ask', { skip }, t => {
  clearRecipeKeyCache();
  const { repo, head, base } = fixtureRepo(t, BASE.replace('echo b', 'echo B'));
  const { spawn, calls } = counting();
  for (const recipe of ['_gate-a', '_gate-b', '_gate-a']) {
    assert.ok(recipeClosureAt(repo, head, recipe, { env, spawn }).digest);
    assert.ok(recipeClosureAt(repo, base, recipe, { env, spawn }).digest);
  }
  assert.equal(calls.filter(call => call.includes('--dump')).length, 2);
  assert.equal(calls.filter(call => call.startsWith('git cat-file')).length, 2);
});

test('a missing just degrades the shadow to one line, never a throw (no just needed)', t => {
  clearRecipeKeyCache();
  const { repo, head, base } = fixtureRepo(t, BASE.replace('echo b', 'echo B'));
  const line = recipeKeyShadow(fixtureProject, {
    root: repo, commit: head, env: { PATH: '/nonexistent' }, material: pathsMaterial, spawn: counting().spawn,
  });
  assert.equal(line, `justfile changed since ${base.slice(0, 9)}; no recipe closure (just not on PATH) — the whole-file key stands`);
});

/** A `just` that ignores SIGTERM and sleeps: only SIGKILL ends it. */
function stubbornJust(t, seconds) {
  const dir = mkdtempSync(join(tmpdir(), 'gate-recipe-key-bin-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const path = join(dir, 'just');
  writeFileSync(path, `#!/bin/sh\ntrap '' TERM\nexec sleep ${seconds}\n`);
  chmodSync(path, 0o755);
  return path;
}
const dumpDirs = () => readdirSync(tmpdir()).filter(name => name.startsWith('gate-recipe-dump-')).sort();

test('a hung just is killed at its deadline and leaves no temporary directory', t => {
  clearRecipeKeyCache({ totalMs: 4000, callMs: 300 });
  const { repo, head } = fixtureRepo(t, BASE.replace('echo b', 'echo B'));
  const justBin = stubbornJust(t, 30);
  // A temporary root of this test's own: the shared one holds other gates' dump directories while
  // they run, and one seen there mid-run read as a leak (2026-12-12, a push's orchestrator-tree gate).
  const own = mkdtempSync(join(tmpdir(), 'gate-recipe-key-tmp-'));
  const shared = process.env.TMPDIR;
  process.env.TMPDIR = own;
  t.after(() => {
    if (shared === undefined) delete process.env.TMPDIR; else process.env.TMPDIR = shared;
    rmSync(own, { recursive: true, force: true });
  });
  const before = dumpDirs();
  const started = Date.now();
  const line = recipeKeyShadow(fixtureProject, { root: repo, commit: head, env, material: pathsMaterial, justBin, spawn: counting().spawn });
  assert.ok(Date.now() - started < 2500, `returned in ${Date.now() - started} ms`);
  assert.match(line, /no recipe closure \(just --dump timed out and was killed\)/);
  assert.deepEqual(dumpDirs(), before);
  clearRecipeKeyCache();
});

test('the shadow stops once its budget is spent, says so once, and is silent after', t => {
  clearRecipeKeyCache({ totalMs: 600, callMs: 5000 });
  const { repo, head } = fixtureRepo(t, BASE.replace('echo b', 'echo B'));
  const justBin = stubbornJust(t, 30);
  const started = Date.now();
  const ask = name => recipeKeyShadow({ ...fixtureProject, name }, { root: repo, commit: head, env, material: pathsMaterial, justBin, spawn: counting().spawn });
  assert.match(ask('one'), /^stopped: the shadow's 0.6 s budget for this run is spent; no further recipe-key lines$/);
  const { spawn, calls } = counting();
  assert.equal(recipeKeyShadow(fixtureProject, { root: repo, commit: head, env, material: pathsMaterial, justBin, spawn }), null);
  assert.equal(calls.length, 0, 'a spent budget starts nothing');
  assert.ok(Date.now() - started < 2500, `the budget held: ${Date.now() - started} ms`);
  clearRecipeKeyCache();
});

/** A `just` that answers from memory: `version` null is a read that was cut. */
function fakeJust(version) {
  const calls = [];
  const run = (_bin, args) => {
    calls.push(args[0]);
    if (args[0] !== '--version') return { status: 0, stdout: '{"recipes":{"gate":{"body":[],"dependencies":[]}}}' };
    return version === null ? { status: null, stdout: '', error: { code: 'EBUDGET' } } : { status: 0, stdout: `${version}\n` };
  };
  return { run, calls };
}
const closureWith = fake => recipeClosureFromText('gate:\n', 'gate', { env, run: fake.run, justBin: '/fixture/just' });

test('a live `just --version` that failed is remembered, and a private state says that one failed', () => {
  clearRecipeKeyCache();
  assert.equal(closureWith(fakeJust(null)).justVersion, null);
  const again = fakeJust('just 1.2.3');
  assert.equal(closureWith(again).justVersion, null);
  assert.deepEqual(again.calls, [], 'the live answer does not change within one process');
  withPrivateRecipeState(versionLost => {
    assert.equal(closureWith(fakeJust('just 1.2.3')).justVersion, 'just 1.2.3');
    assert.equal(versionLost(), false, 'the live failure is not this state\'s');
    clearRecipeKeyCache();
    closureWith(fakeJust(null));
    assert.equal(versionLost(), true);
  });
  clearRecipeKeyCache();
});

test('a private recipe state leaves nothing behind and takes nothing with it, a throw included', () => {
  clearRecipeKeyCache();
  assert.equal(closureWith(fakeJust('just live')).justVersion, 'just live');
  const inside = withPrivateRecipeState(() => {
    const cold = fakeJust('just shadow');
    const read = closureWith(cold);
    assert.deepEqual(cold.calls, ['--justfile', '--version'], 'the private caches start empty');
    // Clearing and spending inside reach the private state alone.
    clearRecipeKeyCache({ totalMs: 0 });
    return read.justVersion;
  });
  assert.equal(inside, 'just shadow');
  assert.throws(() => withPrivateRecipeState(() => { closureWith(fakeJust(null)); throw new Error('cut'); }), /cut/);
  const after = fakeJust('just other');
  assert.equal(closureWith(after).justVersion, 'just live');
  assert.deepEqual(after.calls, [], 'the live caches are the ones that were there');
  clearRecipeKeyCache();
});

// ---------------------------------------------------------------- shadow changes no verdict

const SEED = '9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60';
const PUBLIC_KEY = 'd75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a';
const OUTPUT_CID = [0x12, 0x20, ...Array(32).fill(7)];

/**
 * runProject over a real fixture repository: git and just are real, brit, the recipe and epr are
 * doubles, and any other command fails the test. The clock advances one second per subprocess, so
 * shadow subprocesses would show in every recorded duration unless their span is taken out.
 */
async function runFixture(t, mode, { reuse }) {
  const { runProject } = await import('./gate-runner.mjs');
  const policy = JSON.stringify({ gate_reuse: { projects: reuse ? ['fixture-gate'] : [] } });
  const { repo, head } = fixtureRepo(t, BASE.replace('echo b', 'echo B'), { extra: { 'genesis/agentic/pool-policy.json': policy } });
  mkdirSync(join(repo, '.git/brit'), { recursive: true });
  writeFileSync(join(repo, '.git/brit/agent-key'), Buffer.from(SEED, 'hex'));
  const bins = mkdtempSync(join(tmpdir(), 'gate-recipe-key-brit-'));
  t.after(() => rmSync(bins, { recursive: true, force: true }));
  for (const name of ['brit', 'brit-build-ref']) {
    writeFileSync(join(bins, name), '#!/bin/sh\nexit 1\n');
    chmodSync(join(bins, name), 0o755);
  }
  const store = join(bins, 'epr-store');
  const deviceBin = join(store, 'current', 'epr');
  mkdirSync(dirname(deviceBin), { recursive: true });
  writeFileSync(deviceBin, '#!/bin/sh\nexit 1\n', { mode: 0o755 });
  const green = { commit: head, attestation: { epoch: 3, scheme: 0, key: [1], sig: [2], commit: head, success: true, agentId: PUBLIC_KEY, builtAt: '2026-11-21T00:00:00Z', outputCid: OUTPUT_CID } };
  let now = 0n;
  const recorded = [];
  const unexpected = [];
  const spawn = (bin, args, opts) => {
    now += 1_000_000_000n;
    const call = [bin, ...args];
    if (bin === 'git' || bin === JUST) return spawnSync(bin === 'git' ? GIT : bin, args, opts);
    // A brit without --inputs: GATE_INPUTS (unset, so shadow) prints its unavailable line in both
    // runs and decides as off, so the two switches are proven together.
    if (bin.endsWith('/brit') && args[2] === '--help') return { status: 0, stdout: 'Usage: brit build fingerprint [OPTIONS] <MANIFEST>\n', stderr: '' };
    if (bin.endsWith('/brit') && args[0] === 'build' && args[1] === 'fingerprint') {
      return { status: 0, stdout: JSON.stringify({ fingerprints: [{ step: 's', fingerprint: 'bafy-fixture' }] }), stderr: '' };
    }
    if (bin.endsWith('/brit-build-ref')) {
      const key = args[args.indexOf('--inputs-hash') + 1];
      if (args.includes('find')) { recorded.push(['find', key]); return { status: 0, stdout: JSON.stringify(reuse ? [green] : []), stderr: '' }; }
      if (args.includes('put')) {
        recorded.push(['put', key, args[args.indexOf('--output-json') + 1], args[args.indexOf('--duration-ms') + 1]]);
        return { status: 0, stdout: 'bafyrecorded\n', stderr: '' };
      }
      if (args.includes('signer')) return { status: 0, stdout: `{"agentId":"${PUBLIC_KEY}"}\n`, stderr: '' };
      if (args.includes('get')) return { status: 0, stdout: '', stderr: `no build ref found for step=x commit=${head}\n` };
    }
    if (bin === 'rustc') return { status: 1, stdout: '', stderr: '' };
    if (bin === 'bash' && args[0].endsWith('run-local-gate.sh')) return { status: 0, stdout: '', stderr: '' };
    if (bin === deviceBin && args[0] === 'peer' && args[1] === 'verdicts') return { status: 0, stdout: '[]', stderr: '' };
    if (bin === deviceBin && args[0] === 'peer' && args[1] === 'leases') return { status: 0, stdout: '{"standing":"none"}', stderr: '' };
    if (bin === 'epr' && args[0] === 'flow' && args[1] === 'note') {
      recorded.push(['note', ...args.map(arg => arg.split(repo).join('<repo>'))]);
      return { status: 0, stdout: '', stderr: '' };
    }
    // GATE_CARRY_ADMIT's default shadow asks the grant check about a green about to be reused (its
    // own knob, the same in both GATE_RECIPE_KEY modes): answered as a decided own-device admit,
    // read only, and not a record.
    if (bin === deviceBin && args[0] === 'flow' && args[1] === 'carry' && args[2] === 'admit-verdict') {
      return { status: 0, stdout: JSON.stringify({ admit: true, reason: 'own-device', grant: null, clause: null, asOf: null, checks: [] }), stderr: '' };
    }
    unexpected.push(call.join(' '));
    return { status: 127, stdout: '', stderr: 'unexpected command' };
  };
  const lines = [];
  // Each call is one gate process: the admit shadow's per-process budget starts fresh.
  clearAdmitShadowBudget();
  const status = runProject(fixtureProject, false, false, {
    root: repo, spawn, tap: false, write: text => lines.push(text), warn: () => {}, clock: () => now,
    env: {
      PATH, EPR_STORE: store, BRIT_BIN: join(bins, 'brit'), BRIT_BUILD_REF_BIN: join(bins, 'brit-build-ref'),
      GATE_TASK: 'off', GATE_EVIDENCE: 'reuse', GATE_RUN_KIND: 'full-gate', GATE_RECIPE_KEY: mode,
    },
  });
  const text = lines.join('');
  return {
    status,
    unexpected,
    shadow: text.split('\n').filter(line => line.includes('recipe-key (shadow)')),
    lines: text.split('\n').filter(line => !line.includes('recipe-key (shadow)')).map(line => line.replace(/\d+[smhd] ago/, 'AGE')),
    recorded,
  };
}

for (const reuse of [false, true]) {
  test(`GATE_RECIPE_KEY=shadow and off decide, record and time identically (${reuse ? 'a reused green' : 'a run that records'})`, { skip }, async t => {
    clearRecipeKeyCache();
    const shadow = await runFixture(t, 'shadow', { reuse });
    clearRecipeKeyCache();
    const off = await runFixture(t, 'off', { reuse });
    assert.deepEqual(shadow.unexpected, []);
    assert.deepEqual(off.unexpected, []);
    assert.equal(shadow.shadow.length, 1, 'the shadow run printed its line');
    // A gate with no audited reads keys on the whole tree, so the justfile still moves its key.
    assert.match(shadow.shadow[0], /\[gate\] fixture-gate recipe-key \(shadow\): justfile changed since [0-9a-f]{9}, recipe closure unchanged, but the whole-tree read scope also holds the justfile — the justfile still moves this key; shared machinery inventory incomplete$/);
    assert.equal(off.shadow.length, 0);
    assert.equal(shadow.status, off.status);
    // Every key looked up and recorded, the verdict JSON, --duration-ms and the cycle note args.
    assert.deepEqual(shadow.recorded, off.recorded);
    assert.deepEqual(shadow.lines, off.lines);
    assert.ok(off.lines.includes('[gate] inputs: --inputs unavailable; selection and keys use legacy all'), 'GATE_INPUTS shadow ran, and said why it compares nothing');
    assert.ok(shadow.recorded.some(([kind]) => kind === 'find'));
    if (reuse) assert.match(shadow.lines.join('\n'), /fixture-gate reused: green/);
    else {
      const put = shadow.recorded.find(([kind]) => kind === 'put');
      assert.ok(put, 'the run recorded its verdict');
      assert.ok(Number(put[3]) > 0, 'the recorded duration is the clock\'s, nonzero, and equal in both modes');
    }
  });
}

test('a dependency the dump does not hold refuses the closure instead of being dropped', () => {
  const dump = { recipes: {
    start: { name: 'start', body: [['just child']], dependencies: [{ recipe: '_prepare', arguments: [] }], parameters: [], attributes: [], shebang: false },
  }, settings: {}, assignments: {}, aliases: {} };
  const closure = closureOfDump(dump, 'start:\n', 'start');
  assert.equal(closure.why, 'recipe start depends on _prepare, which the dump does not hold');
});

test('a relative or empty PATH entry leaves a nested Just lookup unverified', { skip }, t => {
  const file = 'p/justfile';
  const body = 'start:\n    just helper\nhelper:\n    @echo selected\n';
  const { repo, base } = fixtureRepo(t, BASE, { extra: { [file]: body } });
  const reasons = path => {
    clearRecipeKeyCache();
    return recipeProgramInventoryAt(repo, base, 'start', { env: { PATH: path }, file }).unresolved
      .filter(reason => reason.includes('nested Just lookup'));
  };
  assert.deepEqual(reasons(PATH), []);
  for (const [path, entry] of [[`.:${PATH}`, '"."'], [`${PATH}:`, '""'], [`:${PATH}`, '""'], [`bin:${PATH}`, '"bin"']]) {
    const found = reasons(path);
    // The refusal names the offending entry and its cure.
    assert.ok(found.some(reason => reason.startsWith(`nested Just lookup unverified: PATH entry ${entry} is relative or empty`)
      && reason.includes('(cure: ')), `${path}: ${JSON.stringify(found)}`);
  }
});

test('a justfile that unexports PATH leaves a nested Just lookup unverified', { skip }, t => {
  const file = 'p/justfile';
  const { repo, base } = fixtureRepo(t, BASE, { extra: { [file]: 'unexport PATH\nstart:\n    just helper\nhelper:\n    @echo selected\n' } });
  clearRecipeKeyCache();
  const result = recipeProgramInventoryAt(repo, base, 'start', { env, file });
  assert.equal(result.digest, null);
  assert.ok(result.unresolved.some(reason => reason.startsWith('nested Just lookup unverified: the justfile unexports PATH')),
    JSON.stringify(result.unresolved));
});

test('the dump cache is keyed on the environment, which just reads while it parses', { skip }, () => {
  clearRecipeKeyCache();
  const text = 'start: (dep x"$PROBE_ARG") (dep "b")\n    true\ndep a:\n    true\n';
  const start = value => recipeClosureFromText(text, 'start', { env: { PATH, PROBE_ARG: value } }).members.start;
  const first = start('a');
  // Within one process, with no cache clear between: the second environment must be dumped afresh.
  assert.notEqual(start('b'), first);
  assert.equal(start('a'), first);
});

test('the version is read again for another environment or another file at the same path, never paired with a stale dump', { skip }, t => {
  const file = 'p/justfile';
  const body = 'start:\n    just helper\nhelper:\n    @echo selected\n';
  const { repo, base } = fixtureRepo(t, BASE, { extra: { [file]: body } });
  const bin = mkdtempSync(join(tmpdir(), 'just-shim-'));
  t.after(() => rmSync(bin, { recursive: true, force: true }));
  const shim = version => {
    rmSync(join(bin, 'just'), { force: true });
    writeFileSync(join(bin, 'just'), `#!/bin/sh\n[ "$1" = --version ] && { echo "${version}"; exit 0; }\nexec "${JUST}" "$@"\n`);
    chmodSync(join(bin, 'just'), 0o755);
  };
  // One shim whose reported version follows the environment, and no cache clear between reads.
  writeFileSync(join(bin, 'just'), `#!/bin/sh\n[ "$1" = --version ] && { echo "$PROBE_VERSION"; exit 0; }\nexec "${JUST}" "$@"\n`);
  chmodSync(join(bin, 'just'), 0o755);
  clearRecipeKeyCache();
  const read = version => recipeProgramInventoryAt(repo, base, 'start', { env: { PATH: `${bin}:${PATH}`, PROBE_VERSION: version }, file });
  assert.ok(read('just 1.58.0').digest);
  const other = read('just 0.0.1-never-admitted');
  assert.equal(other.digest, null);
  assert.ok(other.unresolved.includes(justPinMismatch('just 0.0.1-never-admitted')), JSON.stringify(other.unresolved));
  // Another file at the same path, same environment: read afresh.
  clearRecipeKeyCache();
  shim('just 1.58.0');
  const fixedEnv = { PATH: `${bin}:${PATH}` };
  assert.ok(recipeProgramInventoryAt(repo, base, 'start', { env: fixedEnv, file }).digest);
  shim('just 0.0.1-never-admitted');
  const replaced = recipeProgramInventoryAt(repo, base, 'start', { env: fixedEnv, file });
  assert.equal(replaced.digest, null);
  assert.ok(replaced.unresolved.includes(justPinMismatch('just 0.0.1-never-admitted')), JSON.stringify(replaced.unresolved));
});

test('F3b binds the staged JVM launcher and both Groovy inputs to gate-tree', { skip }, t => {
  const dir = 'genesis/orchestrator';
  const file = dir + '/justfile';
  const recipe = 'gate-tree: test-baseline-recovery\n\ntest-baseline-recovery:\n    node gate-groovy.mjs\n';
  const names = ['gate-groovy.mjs', 'baseline-recovery-test.groovy', 'Jenkinsfile', 'build-manifest.json'];
  const files = Object.fromEntries(names.map(name => [dir + '/' + name, readFileSync(join(import.meta.dirname, name), 'utf8')]));
  const { repo, base } = fixtureRepo(t, BASE, { extra: { ...files, [file]: recipe } });
  const read = commit => recipeProgramInventoryAt(repo, commit, 'gate-tree', { file, env });
  const before = read(base);
  assert.deepEqual(before.unresolved, []);
  assert.ok(before.digest);
  assert.deepEqual(before.paths, Object.keys(files).sort());
  for (const name of names.slice(0, 3)) {
    const path = dir + '/' + name;
    const changed = read(commitFiles(repo, { [path]: files[path] + '\n' }, 'changed fixture input'));
    assert.equal(changed.digest, null);
    assert.ok(changed.unresolved.includes('unreviewed program lookups: ' + path));
    git(repo, ['switch', '-q', '--detach', base]);
  }
  const wrapped = read(commitFiles(repo, { [file]: recipe.replace('node ', 'node --import ./other.mjs ') }, 'wrapper'));
  assert.equal(wrapped.digest, null);
  assert.ok(!wrapped.paths.includes(dir + '/Jenkinsfile'));
});

test('F3b stages only pinned jars, refuses altered bytes before java and removes the stage', t => {
  const dir = mkdtempSync(join(tmpdir(), 'groovy-launch-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const jars = 'node_modules/npm-groovy-lint/lib/java/groovy/lib';
  const lib = join(dir, jars);
  mkdirSync(lib, { recursive: true });
  for (const name of ['gate-groovy.mjs', 'baseline-recovery-test.groovy', 'Jenkinsfile']) {
    writeFileSync(join(dir, name), readFileSync(join(import.meta.dirname, name)));
  }
  const source = join(import.meta.dirname, jars);
  const names = readdirSync(source).filter(name => name.endsWith('.jar')).sort();
  for (const name of names) writeFileSync(join(lib, name), readFileSync(join(source, name)));
  writeFileSync(join(lib, 'extra.jar'), 'decoy');
  writeFileSync(join(dir, 'java'), '#!/bin/sh\npwd\nprintf "%s\\n" "$@" "$JAVA_TOOL_OPTIONS"\nexit 19\n', { mode: 0o755 });
  const run = () => spawnSync(process.execPath, ['gate-groovy.mjs'], {
    cwd: dir, env: { PATH: dir, TMPDIR: dir, JAVA_TOOL_OPTIONS: 'discard' }, encoding: 'utf8',
  });
  const first = run();
  assert.equal(first.status, 19, first.stderr);
  const lines = first.stdout.trim().split('\n');
  assert.equal(lines[lines.indexOf('-cp') + 1], names.join(':'));
  assert.ok(!lines.includes('discard'));
  assert.ok(!readdirSync(dir).some(name => name.startsWith('gate-groovy-')));
  writeFileSync(join(lib, names[0]), 'changed');
  const refused = run();
  assert.equal(refused.status, 1);
  assert.match(refused.stderr, /unexpected jar bytes/);
  assert.equal(refused.stdout, '');
  assert.ok(!readdirSync(dir).some(name => name.startsWith('gate-groovy-')));
});

test('F3b records the attestation fragment and computed cargo shell even without a literal spawn', { skip }, t => {
  const dir = 'genesis/orchestrator';
  const file = dir + '/justfile';
  const list = dir + '/suite-reads.json';
  const source = readFileSync(join(import.meta.dirname, 'justfile'), 'utf8');
  const recipe = 'gate-tree: test-suite-tree\n\ntest-suite-tree:\n' + source.split('test-suite-tree:\n')[1].split('\n\n')[0] + '\n';
  const hook = '.husky/pre-push.bash';
  const local = dir + '/run-local-gate.sh';
  const { repo, base } = fixtureRepo(t, BASE, { extra: {
    [file]: 'gate:\n    node suite-run.mjs named\n\n' + recipe,
    [dir + '/package.json']: JSON.stringify({ scripts: { 'test:tree': 'node suite-run.mjs tree' } }),
    [dir + '/build-manifest.json']: JSON.stringify({ gate: { projects: { orchestrator: { dir, run: { kind: 'just', recipe: 'gate' } } } } }),
    [dir + '/suite-run.mjs']: '// launcher', [dir + '/suite-skips.mjs']: '// reporter',
    [dir + '/attested-list.test.mjs']: '// fragment', [dir + '/cargo-affected.test.mjs']: '// dynamic',
    [hook]: 'exit 42', [local]: 'exit 43',
    [list]: JSON.stringify({ groups: [{ runner: 'node', files: [
      { file: 'attested-list.test.mjs', reads: [hook] }, { file: 'cargo-affected.test.mjs', tree: true },
    ] }] }),
  } });
  for (const [recipe, target, other] of [['gate', hook, local], ['gate-tree', local, hook]]) {
    const inventory = recipeProgramInventoryAt(repo, base, recipe, { env, file });
    assert.ok(inventory.inputs.some(([name]) => name === target));
    assert.ok(!inventory.paths.includes(other));
    assert.equal(inventory.digest, null);
  }
});

test('F3b Genesis keys each reviewed unzip independently and refuses unknown builds', () => {
  const gate = tsGates.find(row => row.project === 'genesis');
  const key = unzip => tsViewDigest(gate, [], gate.packages, unzip);
  const reviewed = [
    'ee0db05faa19ad1927e30a5736e7290b3bd98354da5b7c4bb85b9710d8d80c84',
    '908a7d41dfe105c724737cb7f355f474186f51d645829af522265f01492a0cc7',
    '2f1272c3cf0c3b153359038f6256fe4e788ac87d9d9103ae24df9fd8e7067b11',
  ];
  assert.equal(new Set(reviewed.map(key)).size, reviewed.length);
  for (const unknown of [undefined, '0'.repeat(64)]) assert.throws(() => key(unknown), /unreviewed unzip/);
});

test('F3b TypeScript gate contracts require the full manifest-selected launch', { skip }, () => {
  for (const gate of tsGates) {
    const launch = (line, file = gate.file) =>
      digest(gate.recipe + ':\n    ' + line + '\n', gate.recipe, { file }).programs;
    assert.deepEqual(launch(gate.line).bindings, [tsLauncher]);
    for (const line of [gate.line + ' --help', 'echo ' + gate.line, gate.line + ' && true',
      'NODE_OPTIONS=--inspect ' + gate.line, gate.line + '\n    echo extra']) {
      assert.ok(!launch(line).bindings.includes(tsLauncher), line);
    }
    assert.ok(!launch(gate.line, 'unrelated/justfile').bindings.includes(tsLauncher));
    const view = tsMatcher(gate);
    if (gate.measure) {
      for (const path of ['pnpm-lock.yaml', '.ci-ignore', 'genesis/a2o/cucumber.mjs', gate.dir + '/' + gate.measure.feature,
        gate.dir + '/' + gate.measure.steps, 'genesis/orchestrator/sprint-forecast.mjs', tsLauncher]) assert.ok(view.has(path), path);
      for (const path of ['genesis/orchestrator/gate-runner.test.mjs', 'genesis/a2o/steps/common.steps.ts',
        'genesis/orchestrator/data/deployments.json', 'justfile']) assert.ok(!view.has(path), path);
      for (const path of ['genesis/a2o/src/framework/fixtures/household-mesh.ts', 'genesis/agentic/compute/household-check.mjs']) {
        assert.equal(view.has(path), gate.measure.household === true, path);
      }
      continue;
    }
    for (const path of ['pnpm-lock.yaml', 'elohim/epr/tests/vectors/signed_eprs.json',
      'app/elohim-app/src/app/generated/schema-enums.ts', gate.dir + '/tsconfig.json']) assert.ok(view.has(path), path);
    assert.ok(!view.has(gate.dir + '-other/src/injected.ts'));
    assert.equal(view.has('genesis/data/lamad/content/example.json'), gate.project === 'genesis');
  }
});

test('a measurement has one package digest whether or not esbuild ran its install script', t => {
  const root = mkdtempSync(join(tmpdir(), 'measure-packages-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const names = { picomatch: '.', tsx: '.', '@cucumber/cucumber': 'genesis/a2o', yaml: 'genesis/orchestrator', esbuild: null };
  const store = name => join('node_modules/.pnpm', name.replace('/', '+') + '@1.0.0', 'node_modules');
  for (const [name, dir] of Object.entries(names)) {
    mkdirSync(join(root, store(name), name, 'bin'), { recursive: true });
    writeFileSync(join(root, store(name), name, 'package.json'), JSON.stringify({ name, version: '1.0.0', dependencies: name === 'tsx' ? { esbuild: '1' } : {} }));
    const at = join(root, dir ?? store('tsx'), dir ? 'node_modules' : '', name);
    mkdirSync(join(at, '..'), { recursive: true });
    symlinkSync(join(root, store(name), name), at);
  }
  const bin = join(root, store('esbuild'), 'esbuild/bin/esbuild');
  const lock = Object.keys(names).map(name => `\n  '${name}@1.0.0':`).join('');
  const gate = tsGates.find(row => row.measure);
  const digests = ['the published script', 'the native binary'].map(bytes => {
    writeFileSync(bin, bytes);
    const { closure, digest } = tsPackages(root, gate, lock);
    assert.ok(closure.packages.some(pkg => pkg.endsWith('/esbuild')));
    return digest;
  });
  assert.equal(digests[0], digests[1]);
  writeFileSync(join(root, store('esbuild'), 'esbuild/package.json'), JSON.stringify({ name: 'esbuild', version: '1.0.0', main: 'x' }));
  assert.notEqual(tsPackages(root, gate, lock).digest, digests[0]);
});

test('a measured feature may change under one judge, and nothing else in its view may', () => {
  const gate = tsGates.find(row => row.measure);
  const measured = [gate.measure.feature, gate.measure.steps].map(name => gate.dir + '/' + name);
  const paths = [...measured, 'genesis/a2o/cucumber.mjs', 'genesis/orchestrator/gate-typescript.mjs', 'genesis/orchestrator/sprint-forecast.mjs', 'pnpm-lock.yaml'];
  const rows = changed => paths.map(path => ({ path, mode: '100644', oid: path === changed ? 'b' : 'a' }));
  const judge = changed => tsViewDigest(gate, judgeEntries(gate, rows(changed)), gate.packages);
  const key = changed => tsViewDigest(gate, rows(changed), gate.packages);
  for (const path of paths) {
    assert.equal(judge(path) === judge(), measured.includes(path), path);
    assert.notEqual(key(path), key(), path);
  }
  const typed = tsGates.find(row => row.project === 'epr-ts');
  assert.deepEqual(judgeEntries(typed, rows()), rows());
});

test('a measurement counts only the declared number of passed scenarios', () => {
  const scenario = (...statuses) => ({ type: 'scenario', steps: statuses.map(status => ({ result: { status } })) });
  const report = (...elements) => [{ elements }];
  const pass = scenario('passed', 'passed');
  assert.equal(passedScenarios(report(pass), 1), 1);
  assert.equal(passedScenarios([...report(pass), ...report({ type: 'background', steps: [] }, pass)], 2), 2);
  for (const [name, value] of Object.entries({
    'an empty run': [], 'a feature with no scenario': [{}], 'a skipped (dry) run': report(scenario('skipped', 'skipped')),
    'an undefined step': report(scenario('passed', 'undefined')), 'a failed step': report(scenario('passed', 'failed')),
    'a scenario with no step': report(scenario()), 'one too many': report(pass, pass),
  })) assert.throws(() => passedScenarios(value, 1), /expected 1 passed scenario/, name);
});

// Only a try says whether Landlock works here, and not a try of the code under test: with its prefix
// broken these tests must fail, not skip.
const confinedCat = path => spawnSync('/usr/bin/setpriv', ['--no-new-privs', '--landlock-access', 'fs',
  '--landlock-rule', 'path-beneath:execute,read-file,read-dir:/usr', '/usr/bin/cat', path], { encoding: 'utf8' });
const noLandlock = confinedCat('/usr/bin/setpriv').status === 0 && confinedCat(import.meta.filename).status !== 0
  ? false : 'setpriv cannot confine with Landlock on this device';
/** What setpriv says where it cannot: an unknown option or no file is an old util-linux, anything else the kernel. */
const setprivSaid = () => {
  const { error, stderr, status } = confinedCat('/usr/bin/setpriv');
  return String(error?.message || stderr || 'exit ' + status).split('\n')[0];
};

/** A scratch directory as the launcher makes it, with one file in its view and one file outside it. */
function measureScratch(t) {
  const top = mkdtempSync(join(tmpdir(), 'confined-'));
  t.after(() => rmSync(top, { recursive: true, force: true }));
  const scratch = join(top, 'scratch'), view = join(scratch, 'view');
  for (const dir of ['view', 'home', 'tmp', 'out']) mkdirSync(join(scratch, dir), { recursive: true });
  writeFileSync(join(top, 'left-out'), 'secret');
  writeFileSync(join(view, 'kept'), 'kept');
  const job = (script, ...args) => {
    const [bin, ...rest] = [...confinedArgv(scratch), process.execPath, '-e', script, ...args];
    const run = spawnSync(bin, rest, { cwd: view, encoding: 'utf8', env: { PATH: '/usr/bin:/bin' } });
    assert.equal(run.status, 0, run.stderr);
    return JSON.parse(run.stdout);
  };
  return { top, scratch, view, job };
}

test('a measurement\'s own open of a file its view leaves out is refused, by absolute, relative and linked path, and from a child', { skip: noLandlock }, t => {
  const { top, scratch, view, job } = measureScratch(t);
  symlinkSync(join(top, 'left-out'), join(view, 'link'));
  assert.equal(confinementProblem(scratch), null);
  const read = `const read = path => { try { return require('node:fs').readFileSync(path, 'utf8'); } catch (error) { return error.code; } };
    const answers = process.argv.slice(1).map(read);`;
  const child = read + 'console.log(JSON.stringify(answers));';
  const paths = [join(view, 'kept'), 'kept', join(top, 'left-out'), '../../left-out', 'link'];
  const answers = ['kept', 'kept', 'EACCES', 'EACCES', 'EACCES'];
  assert.deepEqual(job(child, ...paths), answers);
  // The child reads the view's file first, so its refusals are not those of a child that never ran.
  assert.deepEqual(job(`console.log(require('node:child_process').execFileSync(process.execPath, ['-e', ${JSON.stringify(child)}, ...process.argv.slice(1)], { encoding: 'utf8' }));`,
    ...paths), answers);
});

// The one test of the process that run() starts: cucumber's own file is replaced by a script that reads.
test('the program a measurement starts in cucumber\'s place is refused a file outside the view', t => {
  const gate = tsGates.find(row => row.measure);
  const { top, scratch, view } = measureScratch(t);
  const bin = join(view, gate.dir, 'node_modules/@cucumber/cucumber/bin'), out = join(top, 'result');
  const answers = join(scratch, 'out/answers.json');
  for (const dir of [bin, out]) mkdirSync(dir, { recursive: true });
  writeFileSync(join(bin, 'cucumber.js'), `const { readFileSync, writeFileSync } = require('node:fs');
    const read = path => { try { return readFileSync(path, 'utf8'); } catch (error) { return error.code; } };
    const paths = ${JSON.stringify([join(view, 'kept'), join(top, 'left-out')])};
    writeFileSync(${JSON.stringify(answers)}, JSON.stringify([paths.map(read), process.cwd()]));
    const report = process.argv.find(word => word.startsWith('json:')).slice(5);
    writeFileSync(report, JSON.stringify([{ elements: [{ type: 'scenario', steps: [{ result: { status: 'passed' } }] }] }]));`);
  const staged = { digest: 'd'.repeat(64), entries: [{ path: 'kept', mode: '100644', oid: createHash('sha1').update('blob 4\0kept').digest('hex') }] };
  const start = () => measureStagedView(gate, scratch, staged, { GATE_RUN_KIND: 'carried', GATE_CORPUS_RESULT: out });
  if (noLandlock) {
    // Such a device still has an answer to check: nothing is started.
    assert.throws(start, /must be confined to its view/);
    assert.ok(!existsSync(answers));
    const said = setprivSaid();
    if (/unrecognized option|ENOENT/.test(said)) t.diagnostic(`confinement itself not tried, setpriv is too old: ${said}`);
    else t.skip(`the kernel offers no Landlock: ${said}`);
    return;
  }
  start();
  assert.deepEqual(JSON.parse(readFileSync(answers, 'utf8')), [['kept', 'EACCES'], join(view, gate.dir)]);
  assert.equal(readFileSync(join(out, 'view'), 'utf8'), staged.digest + '\n');
});

const PROCESSES = { james: '10:100', jessica: '20:200' };
const HOUSEHOLD = { peers: { james: '12D3KooW' + 'A'.repeat(44), jessica: '12D3KooW' + 'B'.repeat(44) } };

test('a confined household job is told names and loopback addresses, reaches a peer, and cannot open the household\'s directory', { skip: noLandlock }, async t => {
  const gate = tsGates.find(row => row.measure?.household);
  const { top, scratch, view } = measureScratch(t);
  const house = join(top, 'house');
  mkdirSync(house);
  writeFileSync(join(house, 'household-fixture.json'), '{"secret":true}');
  // The peer is another process: the launcher's own starts block this one.
  const peer = spawn(process.execPath, ['-e', `const s = require('node:http').createServer((q, a) => a.end('peer ' + q.url));
    s.listen(0, '127.0.0.1', () => console.log(s.address().port));`], { stdio: ['ignore', 'pipe', 'inherit'] });
  t.after(() => peer.kill());
  const port = await new Promise(done => peer.stdout.once('data', text => done(Number(text))));
  const addresses = { james: 'http://localhost:' + port, jessica: 'http://localhost:1' };
  const answers = join(scratch, 'out/answers.json');
  const script = join(view, 'job.mjs');
  writeFileSync(script, `import { readFileSync, writeFileSync } from 'node:fs';
    const attempt = act => { try { return act(); } catch (error) { return error.code; } };
    const told = process.env.E2E_HOUSEHOLD_FIXTURE_PATH;
    const { storagePeers } = JSON.parse(readFileSync(told, 'utf8'));
    writeFileSync(${JSON.stringify(answers)}, JSON.stringify({ storagePeers,
      change: attempt(() => writeFileSync(told, '{}')),
      house: attempt(() => readFileSync(${JSON.stringify(join(house, 'household-fixture.json'))}, 'utf8')),
      named: Object.keys(process.env).filter(name => /HOUSEHOLD|MESH/.test(name)),
      peer: await (await fetch(storagePeers.james.url + '/health')).text() }));
    writeFileSync(process.argv.at(-1).slice(5), JSON.stringify([{ elements: [{ type: 'scenario', steps: [{ result: { status: 'passed' } }] }] }]));`);
  const bin = join(view, gate.dir, 'node_modules/@cucumber/cucumber/bin');
  mkdirSync(bin, { recursive: true });
  writeFileSync(join(bin, 'cucumber.js'), `import(${JSON.stringify(script)});`);
  rmSync(join(view, 'kept'));
  const oid = createHash('sha1').update(`blob ${readFileSync(script).length}\0`).update(readFileSync(script)).digest('hex');
  const out = join(top, 'result');
  mkdirSync(out);
  const dirs = [];
  measureStagedView(gate, scratch, { digest: 'd'.repeat(64), entries: [{ path: 'job.mjs', mode: '100644', oid }] },
    { GATE_RUN_KIND: 'carried', GATE_CORPUS_RESULT: out, GATE_HOUSEHOLD_DIR: house }, dir => { dirs.push(dir); return { household: HOUSEHOLD, addresses, processes: PROCESSES }; });
  assert.deepEqual(dirs, [house, house], 'asked before and after the run');
  assert.deepEqual(JSON.parse(readFileSync(answers, 'utf8')), { storagePeers: { james: { url: addresses.james }, jessica: { url: addresses.jessica } },
    change: 'EACCES', house: 'EACCES', named: ['E2E_HOUSEHOLD_FIXTURE_PATH'], peer: 'peer /health' });
  assert.deepEqual(JSON.parse(readFileSync(join(out, 'household'), 'utf8')), HOUSEHOLD);
});

test('a household measurement does not start without its household, and names it only when it stayed the same', t => {
  const gate = tsGates.find(row => row.measure?.household);
  const other = { peers: { ...HOUSEHOLD.peers, james: '12D3KooW' + 'C'.repeat(44) } };
  const run = (step, ...asked) => {
    const result = typeof step === 'string' ? { status: step } : step;
    const { scratch } = measureScratch(t);
    const out = join(scratch, 'result');
    mkdirSync(out);
    let starts = 0, error = null;
    const node = () => {
      starts += 1;
      writeFileSync(join(scratch, 'out/report.json'), JSON.stringify([{ elements: [{ type: 'scenario', steps: [{ result }] }] }]));
      if (result.status === 'failed') throw new Error('cucumber failed: 1');
    };
    const answer = given => given.missing ? given : { household: HOUSEHOLD, addresses: { james: 'http://localhost:1', jessica: 'http://localhost:2' }, processes: PROCESSES, ...given };
    try { runMeasure(gate, scratch, { node, out, view: 'd'.repeat(64), carried: true, problem: () => null, household: () => answer(asked.shift()), write: () => {} }); }
    catch (thrown) { error = thrown.message; }
    const lost = join(out, 'household-lost');
    const said = existsSync(lost) ? JSON.parse(readFileSync(lost, 'utf8')) : null;
    if (said) assert.equal(said.why, error);
    return { error, starts, receipt: readdirSync(out).sort(), missing: said?.missing };
  };
  const go = (...asked) => run('passed', ...asked);
  const none = undefined;
  assert.deepEqual(go({}, {}), { error: null, starts: 1, receipt: ['household', 'scenarios', 'view'], missing: none });
  const down = { missing: ['household-peer-james'] };
  assert.deepEqual(go(down), { error: 'the household is not running here, missing household-peer-james (before the run)', starts: 0, receipt: ['household-lost'], missing: 'household-peer-james' });
  const gone = { error: 'the household is not running here, missing household-peer-james (after the run)', starts: 1, receipt: ['household-lost'], missing: 'household-peer-james' };
  const changed = { error: 'the household changed during the run', starts: 1, receipt: ['household-lost'], missing: 'household-changed' };
  assert.deepEqual(go({}, down), gone);
  assert.deepEqual(go({}, { household: other }), changed);
  // A peer that restarted answers with its old id: neither its green nor its red counts.
  const restarted = { processes: { ...PROCESSES, james: '11:900' } };
  for (const step of ['passed', 'failed']) assert.deepEqual(run(step, {}, restarted), changed, step);
  const unreadable = { missing: ['household-unreadable'] };
  assert.deepEqual(go(unreadable), { error: 'the household is not usable here, the processes that serve it cannot be read (before the run)', starts: 0, receipt: ['household-lost'], missing: 'household-unreadable' });
  // A failed scenario is a red only while the household it asked still runs.
  assert.deepEqual(run('failed', {}, {}), { error: 'cucumber failed: 1', starts: 1, receipt: [], missing: none });
  assert.deepEqual(run('failed', {}, down), gone);
  // So is one that left a question unanswered and answers the check again: slow or stalled is not wrong.
  const failed = text => ({ status: 'failed', error_message: `Error: ${text}\n    at read (steps.ts:1:1)` });
  const silent = 'james gave no answer on /api/v1/peers/delivery: TimeoutError: The operation was aborted due to timeout';
  assert.deepEqual(run(failed(silent), {}, {}), { error: silent, starts: 1, receipt: ['household-lost'], missing: 'household-peer-james' });
  assert.deepEqual(run(failed(silent), {}, restarted), changed);
  for (const wrong of ['james answered 500 on /p2p/status', 'james has not found: jessica', 'adam gave no answer on /p2p/status: x']) {
    assert.deepEqual(run(failed(wrong), {}, {}), { error: 'cucumber failed: 1', starts: 1, receipt: [], missing: none }, wrong);
  }
});

test('a confined measurement can rewrite and move files of its own, and cannot change its view', { skip: noLandlock }, t => {
  const { scratch, view, job } = measureScratch(t);
  const answers = job(`const fs = require('node:fs'), { spawnSync } = require('node:child_process');
    const [scratch, view] = process.argv.slice(1);
    const at = name => scratch + '/' + name;
    const attempt = act => { try { act(); return 'done'; } catch (error) { return error.code; } };
    console.log(JSON.stringify({
      write: attempt(() => fs.writeFileSync(at('tmp/a'), 'long text')),
      rewrite: attempt(() => fs.writeFileSync(at('tmp/a'), 'b')),
      move: attempt(() => { fs.mkdirSync(at('tmp/d')); fs.renameSync(at('tmp/a'), at('tmp/d/a')); }),
      remove: attempt(() => fs.rmSync(at('tmp/d'), { recursive: true })),
      report: attempt(() => fs.writeFileSync(at('out/report.json'), '[]')),
      quietChild: spawnSync(process.execPath, ['-e', ''], { stdio: 'ignore' }).status,
      changeView: attempt(() => fs.writeFileSync(view + '/kept', 'other')),
      addToView: attempt(() => fs.writeFileSync(view + '/new', 'x')),
      addBesideView: attempt(() => fs.writeFileSync(at('new'), 'x')),
    }));`, scratch, view);
  assert.deepEqual(answers, { write: 'done', rewrite: 'done', move: 'done', remove: 'done', report: 'done', quietChild: 0,
    changeView: 'EACCES', addToView: 'EACCES', addBesideView: 'EACCES' });
  assert.equal(readFileSync(join(view, 'kept'), 'utf8'), 'kept');
});

test('the confinement check refuses a prefix that confines nothing, one node cannot start under, and a failing try', t => {
  const { top, scratch } = measureScratch(t);
  const problem = spawn => confinementProblem(scratch, { spawn });
  const bare = (more = []) => (_bin, args, options) =>
    spawnSync(process.execPath, [...more, ...args.slice(args.indexOf(process.execPath) + 1)], options);
  assert.equal(problem(bare()), 'a file outside the view: was read');
  // The first process is refused the launcher's file and its child is not.
  const parentOnly = join(top, 'refuse.cjs');
  writeFileSync(parentOnly, `const fs = require('node:fs'), read = fs.readFileSync;
    fs.readFileSync = (path, ...rest) => { if (String(path).endsWith('gate-typescript.mjs')) throw Object.assign(new Error(), { code: 'EACCES' }); return read(path, ...rest); };`);
  assert.equal(problem(bare(['-r', parentOnly])), 'in a child process: a file outside the view: was read');
  // A device where cat is confined well and node does not start: only a try with node sees it.
  const noNode = (_bin, args) => {
    if (args.includes(process.execPath)) return { status: 126, stdout: '', stderr: 'setpriv: failed to execute node: Permission denied\n' };
    return String(args.at(-1)).startsWith(scratch) ? { status: 0, stdout: 'probe\n', stderr: '' } : { status: 1, stdout: '', stderr: 'cat: Permission denied\n' };
  };
  assert.match(problem(noNode), /failed to execute node/);
  assert.match(problem(() => ({ status: null, error: new Error('spawn /usr/bin/setpriv ENOENT') })), /ENOENT/);
  assert.equal(problem(() => { throw new Error('no process\nmore'); }), 'no process');
  assert.equal(problem(() => ({ status: null, signal: 'SIGTERM', stdout: '', stderr: '' })), 'the probe ended with SIGTERM');
  assert.match(confinementProblem(join(top, 'left-out', 'below')), /ENOTDIR/);
  assert.equal(problem(() => ({ status: 0, stdout: 'confined\n', stderr: '' })), null);
});

test('a staged view with one altered, extra or missing file is refused', t => {
  const { view } = measureScratch(t);
  rmSync(join(view, 'kept'));
  const oid = (text, hash = 'sha1') => createHash(hash).update(`blob ${text.length}\0${text}`).digest('hex');
  const entries = [{ path: 'a.txt', mode: '100644', oid: oid('a') }, { path: 'dir/run.sh', mode: '100755', oid: oid('run', 'sha256') }];
  mkdirSync(join(view, 'dir/node_modules/pkg'), { recursive: true });
  writeFileSync(join(view, 'dir/node_modules/pkg/index.js'), 'has its own digest');
  const reset = () => {
    writeFileSync(join(view, 'a.txt'), 'a');
    writeFileSync(join(view, 'dir/run.sh'), 'run', { mode: 0o755 });
    chmodSync(join(view, 'dir/run.sh'), 0o755);
  };
  reset();
  assert.equal(stagedProblem(entries, view), null);
  for (const [change, undo, says] of [
    [() => writeFileSync(join(view, 'a.txt'), 'b'), reset, 'altered: a.txt'],
    [() => writeFileSync(join(view, 'dir/run.sh'), 'ruin'), reset, 'altered: dir/run.sh'],
    [() => chmodSync(join(view, 'dir/run.sh'), 0o644), reset, 'altered: dir/run.sh'],
    [() => rmSync(join(view, 'a.txt')), reset, 'missing: a.txt'],
    [() => writeFileSync(join(view, 'dir/more'), ''), () => rmSync(join(view, 'dir/more')), 'not in the commit: dir/more'],
    [() => { rmSync(join(view, 'a.txt')); symlinkSync('dir/run.sh', join(view, 'a.txt')); }, () => { rmSync(join(view, 'a.txt')); reset(); }, 'not in the commit: a.txt'],
  ]) {
    change();
    assert.equal(stagedProblem(entries, view), says);
    undo();
    assert.equal(stagedProblem(entries, view), null, says);
  }
});

test('a carried measurement that cannot be confined stops before cucumber; at home it runs and names no view', t => {
  const gate = tsGates.find(row => row.measure);
  const digest = 'd'.repeat(64);
  const go = options => {
    const { scratch } = measureScratch(t);
    const out = join(scratch, 'result');
    mkdirSync(out);
    const said = [], starts = [];
    const node = prefix => {
      starts.push(prefix);
      writeFileSync(join(scratch, 'out/report.json'), JSON.stringify([{ elements: [{ type: 'scenario', steps: [{ result: { status: 'passed' } }] }] }]));
    };
    let error = null;
    try { runMeasure(gate, scratch, { node, out, view: digest, carried: false, problem: () => null, write: text => said.push(text), ...options }); } catch (thrown) { error = thrown.message; }
    const file = name => existsSync(join(out, name)) ? readFileSync(join(out, name), 'utf8') : null;
    return { error, starts, said: said.join(''), prefix: confinedArgv(scratch), scenarios: file('scenarios'), view: file('view') };
  };
  const passed = `[measure] ${gate.project}: 1 scenario(s) passed`;
  const stopped = (run, why) => {
    assert.match(run.error ?? '', why);
    assert.deepEqual([run.starts, run.scenarios, run.view], [[], null, null]);
  };
  for (const carried of [true, false]) {
    const run = go({ carried });
    assert.deepEqual([run.error, run.starts, run.said, run.scenarios, run.view], [null, [run.prefix], `${passed}; view ${digest}\n`, '1\n', digest + '\n']);
    stopped(go({ carried, staged: () => 'altered: a' }), /staged view is not the commit's: altered: a/);
  }
  stopped(go({ carried: true, problem: () => 'no Landlock' }), /must be confined to its view: no Landlock/);
  const home = go({ problem: () => 'no Landlock' });
  assert.deepEqual([home.error, home.starts, home.view], [null, [[]], null]);
  assert.equal(home.said, `[measure] ${gate.project}: not confined on this device: no Landlock\n${passed}\n`);
  const working = go({ view: null });
  assert.deepEqual([working.error, working.starts, working.said, working.view], [null, [working.prefix], `${passed}; view: working tree\n`, null]);
});

test('the whole-tree reads use the inventory runner when one is given, and never the caller\'s bounded one', { skip }, t => {
  const gate = tsGates.find(row => row.project === 'epr-ts');
  const { repo, base } = fixtureRepo(t, BASE, { extra: {
    [gate.file]: gate.recipe + ':\n    ' + gate.line + '\n', [tsLauncher]: '// launcher\n', [gate.manifest]: '{}',
    'pnpm-lock.yaml': 'lockfileVersion: 9',
  } });
  const wholeTree = args => args[0] === 'ls-tree' && args[1] === '-r';
  const watch = seen => (bin, args, options) => { if (wholeTree(args)) seen.push(args); return spawnSync(bin, args, options); };
  const options = { env, file: gate.file, project: { dir: gate.dir, manifestPath: gate.manifest, run: { kind: gate.kind, recipe: gate.recipe } } };
  const live = [], reading = [];
  recipeProgramInventoryAt(repo, base, gate.recipe, { ...options, run: watch(live), spawn: watch(live) });
  assert.deepEqual(live, [], 'a live caller\'s deadline does not reach them');
  recipeProgramInventoryAt(repo, base, gate.recipe, { ...options, spawn: spawnSync, inventorySpawn: watch(reading) });
  assert.equal(reading.length, 1);
});

test('F3b carried TypeScript launch refuses a missing or symbolic commit before build', () => {
  for (const ref of ['', 'HEAD', 'refs/heads/dev']) {
    const run = spawnSync(process.execPath, [join(import.meta.dirname, 'gate-typescript.mjs'), 'epr-ts'], {
      encoding: 'utf8', env: { PATH, GATE_RUN_KIND: 'carried', GATE_TS_COMMIT: ref },
    });
    assert.notEqual(run.status, 0);
    assert.match(run.stderr, /(?:missing|invalid) gate commit/);
  }
});

test('F3b private TypeScript view rejects ancestor lookup shadows including dangling links', t => {
  const top = mkdtempSync(join(tmpdir(), 'ts-view-'));
  t.after(() => rmSync(top, { recursive: true, force: true }));
  const dir = join(top, 'scratch');
  mkdirSync(dir);
  checkTsAncestors(dir);
  symlinkSync('no-such-store', join(top, 'node_modules'));
  assert.throws(() => checkTsAncestors(dir), /ancestor node_modules/);
});

test('F3b Python fixture selection refuses empty, linked and unsupported harvest suites', () => {
  const rows = [...pythonMatcher('harvest').files].map(path => ({ path, mode: '100644' }));
  assert.throws(() => pythonEntries('harvest', rows), /empty harvest/);
  const file = '.claude/scripts/_lib/__tests__/ci_harvest_new_test.py';
  const suite = { path: file, mode: '100644' };
  assert.deepEqual(pythonEntries('harvest', [...rows, suite, { path: 'extra.py' }]), [...rows, suite]);
  assert.throws(() => pythonEntries('harvest', [...rows, { ...suite, mode: '120000' }]), /non-regular/);
  assert.throws(() => pythonEntries('harvest', [...rows, { ...suite, path: file.replace('new', 'new test') }]), /unsupported/);
  assert.throws(() => pythonEntries('berth', rows), /missing/);
  assert.ok(pythonMatcher('berth').has('genesis/orchestrator/device-epr.mjs'));
  assert.ok(!pythonMatcher('berth').has(file));
});

test('F3b Python gate bindings require the reviewed side and argv', { skip }, () => {
  const file = 'genesis/orchestrator/justfile';
  const source = readFileSync(join(import.meta.dirname, 'justfile'), 'utf8');
  for (const side of ['berth', 'harvest']) {
    const bindings = text => digest(text, 'test-' + side, { file }).programs.bindings;
    const line = 'node gate-python.mjs ' + side;
    assert.deepEqual(bindings(source), [pyLauncher + '#' + side]);
    assert.deepEqual(bindings(source.replace(line, line + ' extra')), []);
    assert.deepEqual(bindings(source.replace(line, 'echo ' + line)), []);
  }
});

test('F3b refuses carried Python dispatch without a fully specified revision', () => {
  for (const ref of ['', 'HEAD']) {
    const child = spawnSync(process.execPath, [join(import.meta.dirname, 'gate-python.mjs'), 'berth'], {
      encoding: 'utf8', env: { PATH, GATE_TREE_CARRIED: '1', GATE_TREE_COMMIT: ref },
    });
    assert.notEqual(child.status, 0);
    assert.match(child.stderr, /(?:missing|invalid) Python gate commit/);
  }
});

test('F3b direct suite and Jenkins launches require exact argv and nonempty pipelines', { skip }, () => {
  const file = 'genesis/orchestrator/justfile';
  const source = readFileSync(join(import.meta.dirname, 'justfile'), 'utf8');
  const read = text => digest(text, 'gate-tree', { file }).programs;
  const direct = 'genesis/orchestrator/suite-run.mjs#tree';
  assert.ok(read(source).bindings.includes(direct));
  assert.ok(!read(source.replace('node suite-run.mjs tree', 'node suite-run.mjs named')).bindings.includes(direct));
  assert.ok(!read(source.replace('cargo build', 'cargo build --release')).bindings.includes(direct));
  assert.ok(read(source).bindings.includes(pyLauncher + '#lint'));
  const rows = [...pythonMatcher('lint').files].map(path => ({ path, mode: '100644' }));
  assert.throws(() => pythonEntries('lint', rows), /empty Jenkinsfile/);
  const pipeline = { path: 'app/Jenkinsfile', mode: '100644' };
  assert.deepEqual(pythonEntries('lint', [...rows, pipeline, { path: 'app/target/Jenkinsfile' }]), [...rows, pipeline]);
  assert.throws(() => pythonEntries('lint', [...rows, { ...pipeline, mode: '120000' }]), /non-regular/);
});

test('F3b empty commit changes tree fixture history at the carrier and lander', { skip }, t => {
  const { repo: root, base } = fixtureRepo(t, BASE);
  git(root, ['commit', '--allow-empty', '-m', 'same files, different history']);
  const head = git(root, ['rev-parse', 'HEAD']);
  assert.notEqual(head, base);
  assert.equal(git(root, ['rev-parse', head + '^{tree}']), git(root, ['rev-parse', base + '^{tree}']));
  const project = 'orchestrator-tree';
  const answer = execRootExpectation({ root, execRoot: base, commit: head, project, env });
  assert.equal(answer.ok, false);
  assert.match(answer.why, /require the execution root commit/);
  assert.equal(execRootRefusal({ root, base, head, project, deadline: performance.now() + 1000 }), answer.why);
});

test('the closed list of measurements is the measure rows of the TypeScript launcher', () => {
  assert.deepEqual([...MEASURE_PROJECTS], tsGates.filter(gate => gate.measure).map(gate => gate.project));
});

test('the tree view reviews the packages of its own two TypeScript gates and of no measurement', () => {
  const root = join(import.meta.dirname, '../..');
  const names = treeGraphs(root, readFileSync(join(root, 'pnpm-lock.yaml'), 'utf8')).map(graph => graph.project);
  assert.deepEqual(names, ['orchestrator-tree', 'epr-ts', 'genesis']);
});

test('F3b a carrier needs no local hook installation and rejects a substituted Husky distribution', t => {
  const scratch = mkdtempSync(join(tmpdir(), 'tree-shims-'));
  t.after(() => rmSync(scratch, { recursive: true, force: true }));
  const dir = join(scratch, 'node_modules/husky');
  mkdirSync(dir, { recursive: true });
  const dist = readFileSync(join(import.meta.dirname, '../../node_modules/husky/husky'));
  writeFileSync(join(dir, 'husky'), dist);
  assert.deepEqual(shimBytes(scratch, '.husky/_/h'), dist);
  assert.match(shimBytes(scratch, '.husky/_/commit-msg').toString(), /dirname/);
  writeFileSync(join(dir, 'husky'), 'echo wrong');
  assert.throws(() => shimBytes(scratch, '.husky/_/h'), /unreviewed/);
  assert.throws(() => treeViewInventory(scratch, 'HEAD'), /invalid tree gate commit/);
});
