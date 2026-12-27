// The hook's one ask, run whole: the hook's own block, this program, and a stand-in epr that prints the
// verb's object. No epr on the device is started.
import { test } from 'node:test';
import { strict as assert } from 'node:assert';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { FENCE_FILE_SCHEMA } from './gate-fence-answer.mjs';
import { FENCE_ASK_LIMIT_MS, askFence } from './gate-fence-ask.mjs';
import { FENCE_SCOPE_TABLE } from './gate-fence-scope.mjs';

const ROOT = resolve(fileURLToPath(new URL('../..', import.meta.url)));
const HOOK = readFileSync(join(ROOT, '.husky/pre-push.bash'), 'utf8');
const START = '# ── Fence: the one native ask ──';
const BLOCK = HOOK.slice(HOOK.indexOf(START), HOOK.indexOf('# ── Fence: end ──'));

const id = letter => letter.repeat(40);
const [head, tip, commit] = [id('c'), id('a'), id('e')];
const REFS = `refs/heads/dev ${head} ${tip}`;
const answer = (patch = {}) => ({
  schema: 'gate-fence@1', candidate: head, destination: tip, ref: 'refs/heads/dev', base: id('d'),
  table: { path: FENCE_SCOPE_TABLE, blob: id('b'), version: 2 }, reader: { cid: 'bafyr', commit, onDestination: true },
  answer: 'judge-unchanged', step: 'none', why: '', judge: [], verifier: [], grant: [], substrate: [], checkout: [], ...patch,
});

/** A device store whose epr runs `body`, and a scratch directory of its own. */
function device(t, body) {
  const root = mkdtempSync(join(tmpdir(), 'fence-ask-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  for (const dir of ['store/bafyr', 'tmp']) mkdirSync(join(root, dir), { recursive: true });
  writeFileSync(join(root, 'store/current.json'), JSON.stringify({ cid: 'bafyr' }));
  writeFileSync(join(root, 'store/bafyr/record.json'), JSON.stringify({ cid: 'bafyr', tool: 'epr', treeClean: true, sourceCommit: commit }));
  writeFileSync(join(root, 'store/bafyr/epr'), `#!/usr/bin/env bash\nprintf '%s\\n' "$@" >>${JSON.stringify(join(root, 'argv'))}\n${body}\n`, { mode: 0o755 });
  const env = { PATH: process.env.PATH, HOME: root, TMPDIR: join(root, 'tmp'), EPR_STORE: join(root, 'store'), GATE_PUSH_REFS: REFS };
  return { root, env, argv: () => (existsSync(join(root, 'argv')) ? readFileSync(join(root, 'argv'), 'utf8').trim().split('\n') : []) };
}

/** The hook's block as a push runs it, then what a gate would find, then the hook's exit handlers. */
function hook({ root, env }, extra = {}, prelude = '') {
  const script = `set -o pipefail\nHOOK_ON_EXIT="first"\nHOOK_WORK_TREE=${JSON.stringify(ROOT)}\nfirst() { :; }\nPROJECTS="eprfs"\n${prelude}\n${BLOCK}
env | grep '^GATE_FENCE_ANSWER' | sort
[ -z "\${GATE_FENCE_ANSWER_SHA256:-}" ] || cat "$GATE_FENCE_ANSWER"
for handler in $HOOK_ON_EXIT; do "$handler"; done
echo "end $HOOK_ON_EXIT"`;
  const said = spawnSync('bash', ['-c', script], { cwd: ROOT, env: { ...env, ...extra }, encoding: 'utf8' });
  const lines = said.stdout.trim().split('\n');
  return { status: said.status, stderr: said.stderr, lines, left: readdirSync(join(root, 'tmp')),
    exported: lines.filter(line => line.startsWith('GATE_FENCE_ANSWER')).length, file: lines.find(line => line.startsWith('{')) };
}
const prints = value => `printf '%s\\n' '${JSON.stringify(value)}'`;

test('the hook asks the landed epr once and hands every gate one file with its digest', t => {
  const at = device(t, prints(answer()));
  const pushed = hook(at);
  assert.equal(pushed.stderr, '');
  assert.deepEqual(JSON.parse(pushed.file), { schema: FENCE_FILE_SCHEMA, answer: answer() });
  assert.equal(pushed.exported, 2);
  assert.ok(pushed.lines.includes(`GATE_FENCE_ANSWER_SHA256=${createHash('sha256').update(`${pushed.file}\n`).digest('hex')}`));
  assert.deepEqual(at.argv(), ['flow', 'gate-fence', '--candidate', head, '--destination', tip, '--ref', 'refs/heads/dev',
    '--reader-commit', commit, '--reader-cid', 'bafyr', '--root', ROOT, '--json']);
  assert.deepEqual(pushed.left, [], 'the exit handler removes the file');
  assert.equal(pushed.lines.at(-1), 'end first gate_remove_fence_answer');
});

test('an epr without the verb costs one short line, and the gates are told why', t => {
  for (const said of ['epr flow: unknown flow subcommand "gate-fence"', "error: unrecognized subcommand 'gate-fence'"]) {
    const pushed = hook(device(t, `echo ${JSON.stringify(said)} >&2; echo usage >&2; exit 2`));
    assert.equal(pushed.status, 0);
    assert.equal(pushed.stderr, "[gate] fence-scope (shadow): no native answer: the device's epr has no `flow gate-fence`\n");
    assert.deepEqual(JSON.parse(pushed.file), { schema: FENCE_FILE_SCHEMA, why: "the device's epr has no `flow gate-fence`" });
    assert.equal(pushed.exported, 2);
  }
});

test('with nothing to ask about, no epr is started, nothing is printed and nothing is handed over', t => {
  const cases = {
    'the shadow off': [{ GATE_FENCE_SCOPE: 'off' }, 'node() { echo started >&2; }'], 'a tag': [{ GATE_PUSH_REFS: `refs/tags/x ${head} ${tip}` }],
    'a new branch': [{ GATE_PUSH_REFS: `refs/heads/x ${head} ${'0'.repeat(40)}` }],
    'two branches': [{ GATE_PUSH_REFS: `${REFS}\nrefs/heads/main ${head} ${tip}` }],
    'no refs': [{ GATE_PUSH_REFS: '' }], 'no gate selected': [{}, 'PROJECTS=""'],
  };
  for (const [name, [extra, prelude]] of Object.entries(cases)) {
    const at = device(t, prints(answer()));
    // What an enclosing push handed over is not this push's.
    const pushed = hook(at, { ...extra, GATE_FENCE_ANSWER: '/elsewhere', GATE_FENCE_ANSWER_SHA256: 'x' }, prelude);
    assert.deepEqual([pushed.status, pushed.stderr, pushed.exported, pushed.file, at.argv(), pushed.left], [0, '', 0, undefined, [], []], name);
  }
  const off = device(t, prints(answer()));
  assert.equal(askFence({ env: { ...off.env, GATE_FENCE_SCOPE: 'off' }, root: off.root }), null, 'the program asks for itself too');
  assert.deepEqual(off.argv(), []);
  const two = device(t, prints(answer()));
  assert.ok(hook(two, { GATE_PUSH_REFS: `refs/tags/x ${head} ${tip}\n${REFS}` }).file, 'a tag beside the one branch changes nothing');
});

test('a hook that cannot start the program or make its file goes on without an answer', t => {
  const broken = hook(device(t, prints(answer())), {}, 'node() { return 1; }');
  assert.deepEqual([broken.status, broken.exported, broken.left], [0, 0, []]);
  assert.match(broken.stderr, /^\[gate\] fence-scope \(shadow\): no native answer: the ask itself could not run\n$/);
  const full = hook(device(t, prints(answer())), {}, 'mktemp() { return 1; }');
  assert.deepEqual([full.status, full.exported], [0, 0]);
  assert.match(full.stderr, /^\[gate\] fence-scope \(shadow\): no native answer: no scratch file could be made\n$/);
});

test('the ask is made after the push refs are exported and before the first gate', () => {
  const at = HOOK.indexOf(START);
  assert.ok(at > HOOK.indexOf('export GATE_PUSH_REFS') && at > HOOK.indexOf('export GATE_PREFLIGHT_DONE=1'));
  assert.equal(HOOK.split('gate-fence-ask.mjs "$').length, 2, 'once');
  assert.ok(at < HOOK.indexOf('gate-runner.mjs --target "$PROJECT"'));
});

test('an answer that is no gate-fence@1 object about this push is a cause and not an answer', t => {
  const why = (body, extra = {}) => {
    const at = device(t, body);
    const file = askFence({ env: { ...at.env, ...extra }, root: at.root });
    assert.deepEqual(Object.keys(file), ['schema', 'why']);
    return file.why;
  };
  assert.match(why('echo "bad table" >&2; echo more >&2; exit 2'), /^the native check exited 2: bad table$/);
  assert.match(why('exit 3'), /^the native check exited 3$/);
  assert.match(why('kill -9 $$'), /did not finish \(SIGKILL\)/);
  assert.match(why('true'), /did not print one JSON object/);
  assert.match(why(`${prints(answer())}; echo again`), /did not print one JSON object/);
  assert.match(why(prints(answer({ step: 'reader' }))), /malformed: step/);
  assert.match(why(prints(answer({ candidate: id('9') }))), /about another candidate/);
  assert.match(why(prints(answer({ reader: { cid: 'other', commit, onDestination: true } }))), /about another reader\.cid/);
  assert.match(why(prints(answer()), { EPR_STORE: '/no/such/store' }), /release is unreadable/);
  assert.doesNotMatch(why("printf '\\033[2Jred' >&2; exit 2"), /\u001b/);
  const at = device(t, prints(answer()));
  writeFileSync(join(at.root, 'store/bafyr/record.json'), JSON.stringify({ cid: 'bafyr', tool: 'epr', treeClean: false, sourceCommit: commit }));
  assert.match(askFence({ env: at.env, root: at.root }).why, /no clean release record/);
  assert.deepEqual(at.argv(), [], 'a release without provenance is not asked');
});

test('a check that hangs is cut at the limit, even when it ignores a polite stop and a child holds its output', t => {
  assert.equal(FENCE_ASK_LIMIT_MS, 10_000);
  const at = device(t, "trap '' TERM INT; sleep 6; sleep 6");
  const started = performance.now();
  assert.match(askFence({ env: at.env, root: at.root, limitMs: 300 }).why, /cut by its time limit/);
  assert.ok(performance.now() - started < 4000);
});
