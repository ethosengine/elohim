// The hook's two asks, run whole: the hook's own blocks, this program, and a stand-in epr that prints the
// verb's object. No epr on the device is started.
import { test } from 'node:test';
import { strict as assert } from 'node:assert';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { closeSync, existsSync, mkdirSync, mkdtempSync, openSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { FENCE_FILE_SCHEMA } from './gate-fence-answer.mjs';
import { FENCE_ASK_LIMIT_MS, askFence, confirmFence, fenceConfirmStep } from './gate-fence-ask.mjs';
import { parseConfirmStep, parseFenceStep } from './gate-fence-count.mjs';
import { FENCE_SCOPE_TABLE } from './gate-fence-scope.mjs';

const ROOT = resolve(fileURLToPath(new URL('../..', import.meta.url)));
const HOOK = readFileSync(join(ROOT, '.husky/pre-push.bash'), 'utf8');
const START = '# ── Fence: the native ask before the gates ──';
const BLOCK = HOOK.slice(HOOK.indexOf(START), HOOK.indexOf('# ── Fence: end ──'));
const AGAIN = '# ── Fence: the native ask after the gates ──';
const AFTER = HOOK.slice(HOOK.indexOf(AGAIN), HOOK.indexOf('# ── Fence: end of the ask after the gates ──'));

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
  const env = { PATH: process.env.PATH, HOME: root, TMPDIR: join(root, 'tmp'), EPR_STORE: join(root, 'store'), GATE_FENCE_REFS: REFS };
  return { root, env, argv: () => (existsSync(join(root, 'argv')) ? readFileSync(join(root, 'argv'), 'utf8').trim().split('\n') : []) };
}

/** The push lines Git gives the hook for these `<ref> <pushed> <destination>` lines, as the hook keeps them. */
const pushLines = refs => `PUSH_LINES=(${refs.split('\n').filter(Boolean).map(line => {
  const [ref, pushed, at] = line.split(' ');
  return JSON.stringify(`${/^0+$/.test(pushed) ? '(delete)' : 'HEAD'} ${pushed} ${ref} ${at}`);
}).join(' ')})`;
/** Shell text that puts another program in front of the one named, for the hook finds it on PATH. */
const stub = (name, body) => `mkdir -p "$HOME/stub"; printf '%s\\n' '#!/bin/bash' ${JSON.stringify(body)} >"$HOME/stub/${name}"; chmod +x "$HOME/stub/${name}"; PATH="$HOME/stub:$PATH"`;

/** The same for a body that holds a `$`, written before the shell starts. */
function placed(at, name, body) {
  mkdirSync(join(at.root, 'stub'));
  writeFileSync(join(at.root, 'stub', name), `#!/bin/bash\n${body}\n`, { mode: 0o755 });
  return 'PATH="$HOME/stub:$PATH"';
}

/** The hook's block as a push runs it, then what a gate would find, then the hook's exit handlers. */
function hook({ root, env }, extra = {}, prelude = '') {
  const script = `set -o pipefail\nHOOK_ON_EXIT="first"\nHOOK_WORK_TREE=${JSON.stringify(ROOT)}\nfirst() { :; }\nPROJECTS="eprfs"\n${pushLines({ ...env, ...extra }.GATE_FENCE_REFS)}\n${prelude}\n${BLOCK}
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

test('with --print-reader the program also names what it ran and the digest of what the verb printed', t => {
  const ran = (body, ...flags) => {
    const at = device(t, body);
    const said = spawnSync(process.execPath, [join(ROOT, 'genesis/orchestrator/gate-fence-ask.mjs'), join(at.root, 'f'), '--root', ROOT, ...flags], { env: at.env, encoding: 'utf8' });
    return { at, lines: said.stdout.split('\n') };
  };
  const sha = text => createHash('sha256').update(text).digest('hex');
  const { at, lines } = ran(prints(answer()), '--print-reader');
  assert.deepEqual(lines, [sha(readFileSync(join(at.root, 'f'))), join(at.root, 'store/bafyr/epr'), 'bafyr', commit, sha(`${JSON.stringify(answer())}\n`), '']);
  assert.equal(ran(prints(answer())).lines.length, 2, 'without it the digest alone');
  // A cause is no answer, and an answer about another push is none either.
  for (const body of ['exit 3', prints(answer({ candidate: id('9') }))]) assert.equal(ran(body, '--print-reader').lines.length, 2);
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
    'the shadow off': [{ GATE_FENCE_SCOPE: 'off' }, stub('node', 'echo started >&2')], 'a tag': [{ GATE_FENCE_REFS: `refs/tags/x ${head} ${tip}` }],
    'a new branch': [{ GATE_FENCE_REFS: `refs/heads/x ${head} ${'0'.repeat(40)}` }],
    'two branches': [{ GATE_FENCE_REFS: `${REFS}\nrefs/heads/main ${head} ${tip}` }],
    'dev and a deleted branch': [{ GATE_FENCE_REFS: `${REFS}\nrefs/heads/old ${'0'.repeat(40)} ${tip}` }],
    'the same with long ids': [{ GATE_FENCE_REFS: `refs/heads/dev ${'c'.repeat(64)} ${'a'.repeat(64)}\nrefs/heads/old ${'0'.repeat(64)} ${'a'.repeat(64)}` }],
    'no refs': [{ GATE_FENCE_REFS: '' }], 'no gate selected': [{}, 'PROJECTS=""'],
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
  assert.ok(hook(two, { GATE_FENCE_REFS: `refs/tags/x ${head} ${tip}\n${REFS}` }).file, 'a tag beside the one branch changes nothing');
});

test('the list of branches for the shadow stays short, whatever number of refs a push names', t => {
  // Linux takes no environment string over 128 KiB, and then no program of the hook starts at all. The live fence's
  // list, GATE_PUSH_REFS, is made by another block and is not looked at here.
  const lines = (count, pushed, ref) => `for i in $(seq ${count}); do MANY+=("x ${pushed} ${ref}/some-branch-with-a-name-$i ${tip}"); done`;
  const cases = {
    'dev, then deletions': [lines(1500, '0'.repeat(40), 'refs/heads/self'), 'PUSH_LINES+=("${MANY[@]}")', 0],
    'deletions, then dev': [lines(1500, '0'.repeat(40), 'refs/heads/self'), 'PUSH_LINES=("${MANY[@]}" "${PUSH_LINES[@]}")', 0],
    'dev among tags and notes': [`${lines(1500, head, 'refs/tags')}; ${lines(1500, head, 'refs/notes')}`, 'PUSH_LINES=("${MANY[@]}" "${PUSH_LINES[@]}" "${MANY[@]}")', 1],
  };
  for (const [name, [make, join, asked]] of Object.entries(cases)) {
    const at = device(t, prints(answer()));
    const pushed = hook(at, {}, `MANY=()\n${make}\n${join}`);
    assert.deepEqual([pushed.status, pushed.stderr, pushed.left], [0, '', []], name);
    assert.equal(at.argv().filter(arg => arg === 'gate-fence').length, asked, name);
    assert.equal(pushed.file !== undefined, asked === 1, name);
  }
});

test('the hook prints the line of an ask itself, because a terminal may stop a background group that writes to it', t => {
  const at = device(t, prints(answer()));
  const err = join(at.root, 'stderr');
  // The stand-in says where its stderr and stdout go: to files of the hook's scratch, and never to a pipe or to the hook's own.
  const kind = placed(at, 'node', 'for fd in 2 1; do [[ "$(readlink /proc/$$/fd/$fd)" == "$TMPDIR"/*/* ]] && echo "$fd to scratch" >&2 || echo "$fd elsewhere" >&2; done; echo digest; exit 7');
  const script = `HOOK_ON_EXIT=""\nHOOK_WORK_TREE=${JSON.stringify(ROOT)}\nPROJECTS=x\n${pushLines(REFS)}\n${kind}\n${BLOCK}\nGATE_FENCE_ANSWER_SHA256=x\n${AFTER}\nfence_ask x 2>/dev/null; echo "status $?"`;
  const file = openSync(err, 'w');
  const said = spawnSync('bash', ['-c', script], { cwd: ROOT, env: at.env, encoding: 'utf8', stdio: ['ignore', 'pipe', file] });
  closeSync(file);
  assert.equal(said.stdout, 'status 7\n', 'its status passes through');
  assert.match(readFileSync(err, 'utf8'), /^2 to scratch\n1 to scratch\n.*no native answer: the ask itself did not finish\n2 to scratch\n1 to scratch\n.*second native ask: unobserved: the ask itself did not finish\n$/);
});

test('a hook that cannot start the program or make its file goes on without an answer', t => {
  const broken = hook(device(t, prints(answer())), {}, stub('node', 'exit 1'));
  assert.deepEqual([broken.status, broken.exported, broken.left], [0, 0, []]);
  assert.match(broken.stderr, /^\[gate\] fence-scope \(shadow\): no native answer: the ask itself did not finish\n$/);
  // Whoever still writes to the file of an ask cannot keep the hook reading it.
  const long = hook(device(t, prints(answer())), {}, stub('node', 'printf %09000d 0 >&2'));
  assert.equal(long.stderr, '0'.repeat(4096));
  const full = hook(device(t, prints(answer())), {}, 'mktemp() { return 1; }');
  assert.deepEqual([full.status, full.exported], [0, 0]);
  assert.match(full.stderr, /^\[gate\] fence-scope \(shadow\): no native answer: no scratch file could be made\n$/);
});

test('the ask is made after the push refs are exported and before the first gate', () => {
  const at = HOOK.indexOf(START);
  assert.ok(at > HOOK.indexOf('export GATE_PUSH_REFS') && at > HOOK.indexOf('export GATE_PREFLIGHT_DONE=1'));
  assert.equal(HOOK.split('fence_ask "$GATE_FENCE_ANSWER"').length, 2, 'once');
  assert.equal(HOOK.split('node genesis/orchestrator/gate-fence-ask.mjs').length, 2, 'both asks go through the one limit');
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

/**
 * Both blocks as a push runs them, with `between` in the gates' place. The epr says `first`, then `second`;
 * git says HEAD is what the file `head` holds. Returns the ledger rows, what was printed, and how often the
 * epr was asked.
 */
function twoAsks(t, { first = answer(), second = answer(), between = '', extra = {}, prelude = '' } = {}) {
  const at = device(t, `n=$(grep -c '^gate-fence$' "$HOME/argv")
if [ "$n" = 1 ]; then ${prints(first)}; else ${typeof second === 'string' ? second : prints(second)}; fi`);
  mkdirSync(join(at.root, 'bin'));
  writeFileSync(join(at.root, 'bin/git'), '#!/bin/sh\nexec cat "$HOME/head"\n', { mode: 0o755 });
  writeFileSync(join(at.root, 'head'), `${head}\n`);
  const rows = join(at.root, 'rows.jsonl');
  const script = `set -o pipefail\nHOOK_ON_EXIT=""\nHOOK_WORK_TREE=${JSON.stringify(ROOT)}\nPROJECTS="eprfs"\n${pushLines({ ...at.env, ...extra }.GATE_FENCE_REFS)}\n${prelude}\n${BLOCK}
${between}\n${AFTER}\necho "status $?"\nfor handler in $HOOK_ON_EXIT; do "$handler"; done`;
  const said = spawnSync('bash', ['-c', script], { cwd: ROOT, encoding: 'utf8', env: {
    ...at.env, PATH: `${join(at.root, 'bin')}:${at.env.PATH}`, GATE_READING_ROWS: rows, GATE_READING_RUN_ID: 'pre-push-1', GATE_READING_PUSH: '1', ...extra } });
  return {
    status: said.status, stderr: said.stderr, stdout: said.stdout, left: readdirSync(join(at.root, 'tmp')),
    asked: at.argv().filter(arg => arg === 'gate-fence').length,
    raw: existsSync(rows) ? readFileSync(rows, 'utf8') : '',
    rows: existsSync(rows) ? readFileSync(rows, 'utf8').trim().split('\n').map(line => JSON.parse(line)) : [],
  };
}
const LINE = '[gate] fence-scope (shadow): second native ask: ';

/** The environment of a gate that was handed `value`. */
function handed(at, value) {
  const text = JSON.stringify(value);
  writeFileSync(join(at.root, 'f'), text);
  return { ...at.env, GATE_FENCE_ANSWER: join(at.root, 'f'), GATE_FENCE_ANSWER_SHA256: createHash('sha256').update(text).digest('hex') };
}

test('an answer that holds after the gates is one quiet row, bound to the push, that is no gate row', t => {
  const push = twoAsks(t);
  assert.deepEqual([push.status, push.stdout, push.stderr, push.asked, push.left], [0, 'status 0\n', '', 2, []]);
  assert.equal(push.rows.length, 1);
  assert.match(push.raw, /\}\n$/, 'the hook writes its next row after this one');
  const [row] = push.rows;
  assert.deepEqual(parseConfirmStep(row.step), { outcome: 'same', fields: { T: tip, c: head, ref: 'refs/heads/dev' } });
  assert.equal(parseFenceStep(row.step), null);
  assert.deepEqual([row.run_id, row.outcome, row.status], ['pre-push-1', 'skipped', 'none']);
  // With a parent the row is no span of the push for the native timing report: fold in reading.rs leaves it out.
  assert.ok(row.parent && row.parent !== row.step);
  // The native ledger refuses a field it does not know (ReadingRow in epr-cli flow/reading.rs).
  assert.deepEqual(Object.keys(row).sort(), ['at', 'ended_at', 'key', 'key_changed', 'lease_waited_seconds', 'measure', 'outcome',
    'parent', 'run_id', 'started_at', 'status', 'step', 'synthesized', 'unit', 'value', 'waited_seconds']);
});

test('no row is written where the gates write none, and one that cannot be written changes nothing', t => {
  const second = answer({ base: id('9') });
  for (const extra of [{ GATE_RECORD: 'off' }, { GATE_READING: 'off' }, { GATE_READING_ROWS: '' }, { GATE_READING_RUN_ID: '' }, { GATE_READING_ROWS: '/no/such/dir/rows' }]) {
    const push = twoAsks(t, { second, extra });
    assert.deepEqual([push.status, push.rows, push.stderr], [0, [], `${LINE}changed: base; this push does not count\n`]);
  }
  // A confirmation that is lost is said, because the count reads the push as one that was not asked again.
  const lost = twoAsks(t, { extra: { GATE_READING_ROWS: '/no/such/dir/rows' } });
  assert.deepEqual([lost.status, lost.stderr], [0, `${LINE}same, but its row could not be written; this push does not count\n`]);
  assert.equal(twoAsks(t, { extra: { GATE_READING: 'off' } }).stderr, '', 'rows that nobody wants are not lost');
});

test('a judge file edited while the gates ran is a changed answer, named in the row and in one line', t => {
  const paths = ['genesis/orchestrator/a.mjs', 'b', 'c', 'd'];
  const push = twoAsks(t, { second: answer({ answer: 'whole-push', step: 'checkout', why: 'x', checkout: paths }) });
  assert.deepEqual([push.status, push.stdout], [0, 'status 0\n']);
  assert.equal(push.stderr, `${LINE}changed: answer (genesis/orchestrator/a.mjs, b, c); this push does not count\n`);
  assert.deepEqual(parseConfirmStep(push.rows[0].step), { outcome: 'changed',
    fields: { T: tip, c: head, ref: 'refs/heads/dev', field: 'answer', paths: 'genesis/orchestrator/a.mjs, b, c' } });
  const hostile = twoAsks(t, { second: answer({ answer: 'whole-push', step: 'checkout', why: 'x', checkout: ['a\u202eb'] }) });
  assert.equal(hostile.stderr, `${LINE}changed: answer (a\\u{202e}b); this push does not count\n`);
  const nested = twoAsks(t, { second: answer({ table: { path: FENCE_SCOPE_TABLE, blob: id('9'), version: 2 } }) });
  assert.equal(nested.stderr, `${LINE}changed: table.blob; this push does not count\n`);
});

test('a device head that moved between the asks is a change, and the other release is not asked', t => {
  const move = `mkdir "$EPR_STORE/bafyo"; cp "$EPR_STORE/bafyr/epr" "$EPR_STORE/bafyo/epr"
sed 's/bafyr/bafyo/' "$EPR_STORE/bafyr/record.json" >"$EPR_STORE/bafyo/record.json"; echo '{"cid":"bafyo"}' >"$EPR_STORE/current.json"`;
  const push = twoAsks(t, { between: move });
  assert.equal(push.stderr, `${LINE}changed: reader.cid; this push does not count\n`);
  assert.equal(push.asked, 1);
  // It moves while the old release is asked: that one answers as before, and is this device's head no more.
  const during = twoAsks(t, { second: `${move}\n${prints(answer())}` });
  assert.deepEqual([during.stderr, during.asked], [`${LINE}changed: reader.cid; this push does not count\n`, 2]);
  const gone = twoAsks(t, { second: `rm "$EPR_STORE/current.json"; ${prints(answer())}` });
  assert.match(gone.stderr, /unobserved: the device's epr release is unreadable/);
});

test('the release that was checked is the one that is run, though the head moves between the two', t => {
  const at = device(t, prints(answer()));
  const env = handed(at, { schema: FENCE_FILE_SCHEMA, answer: answer() });
  // The head's file is read once before the verb starts. A second read would already find the next release.
  let reads = 0;
  const moving = new Proxy(env, { get: (all, name) => (name === 'EPR_STORE' && (reads += 1) > 1 ? '/no/such/store' : all[name]) });
  const ran = [];
  const spawn = command => { ran.push(command); return command === 'git' ? { status: 0, stdout: `${head}\n` } : { status: 0, stdout: `${JSON.stringify(answer())}\n` }; };
  assert.match(confirmFence({ env: moving, root: at.root, spawn }).why, /release is unreadable/, 'the read after the verb');
  assert.deepEqual(ran, [join(at.root, 'store/bafyr/epr'), 'git']);
});

test('no file can hold a push: a pipe in the place of the answer or the record is refused, and a stuck program is ended', t => {
  const started = performance.now();
  for (const [file, why] of [['$GATE_FENCE_ANSWER', /the first answer: file unreadable/], ['$EPR_STORE/bafyr/record.json', /release is unreadable/]]) {
    const push = twoAsks(t, { between: `rm "${file}"; mkfifo "${file}"` });
    assert.equal(push.status, 0);
    assert.match(push.stderr, why);
    assert.equal(push.rows.length, 1);
  }
  assert.ok(performance.now() - started < 8000, 'neither waited for the outer limit');
  // What no check inside the program reaches is ended from outside, with its children and against its will.
  const limit = /-k 1 11 /;
  assert.match(BLOCK, limit);
  const stuck = stub('node', "trap '' TERM; sleep 30");
  const short = text => text.replace(limit, '-k 1 1 ');
  const run = (block, after) => {
    const at = device(t, prints(answer()));
    return spawnSync('bash', ['-c', `HOOK_ON_EXIT=""\nHOOK_WORK_TREE=${JSON.stringify(ROOT)}\nPROJECTS=x\n${pushLines(REFS)}\n${stuck}\n${short(block)}\n${after}\necho "status $? [\${GATE_FENCE_ANSWER_SHA256:-}]"`],
      { cwd: ROOT, env: at.env, encoding: 'utf8', timeout: 20_000 });
  };
  const first = run(BLOCK, '');
  assert.deepEqual([first.stdout, first.stderr.split('\n').filter(line => line.startsWith('[gate]'))], ['status 0 []\n', ['[gate] fence-scope (shadow): no native answer: the ask itself did not finish']]);
  const second = run(BLOCK, `GATE_FENCE_ANSWER_SHA256=x\n${AFTER}`);
  assert.match(second.stdout, /^status 0/);
  assert.match(second.stderr, /second native ask: unobserved: the ask itself did not finish/);
  assert.ok(performance.now() - started < 20_000);
});

test('a helper that outlives an ask does not hold the hook, and the text of one ask is not shown with the next', t => {
  // The program takes the polite stop. Its helper ignores it, keeps every output open and writes again later.
  for (const options of ['', 'set -eu', 'set -o posix', 'set -euo posix']) {
    const at = device(t, prints(answer()));
    const err = join(at.root, 'stderr');
    const helper = placed(at, 'node', `(trap '' TERM; echo "$BASHPID" >>"$HOME/helpers"; sleep 1.5; echo late >&2; echo late; exec sleep 60) & sleep 0.2; echo line >&2; exec sleep 20`);
    const text = `HOOK_ON_EXIT=""\nHOOK_WORK_TREE=${JSON.stringify(ROOT)}\nPROJECTS=x\n${pushLines(REFS)}\n${helper}\n${BLOCK}\nGATE_FENCE_ANSWER_SHA256=x\n${AFTER}
for handler in $HOOK_ON_EXIT; do "$handler"; done\necho end`.replace('-k 1 11 ', '-k 1 1 ');
    const file = openSync(err, 'w');
    const started = performance.now();
    // spawnSync itself waits for whoever holds the pipe, so a helper that got the hook's stdout is seen here as well.
    const said = spawnSync('bash', ['-c', `${options}\n${text}`], { cwd: ROOT, env: at.env, encoding: 'utf8', stdio: ['ignore', 'pipe', file] });
    const took = performance.now() - started;
    closeSync(file);
    // Each helper is one process that sleeps on, and it is still there when the hook has ended.
    for (const pid of readFileSync(join(at.root, 'helpers'), 'utf8').trim().split('\n')) process.kill(Number(pid), 'SIGKILL');
    // Far above two asks of 1 s on a busy host, far below the minute a hook held by the helper would take.
    assert.ok(took < 20_000, `${options}: ${took} ms for two asks of 1 s`);
    assert.deepEqual([said.status, said.stdout, readdirSync(join(at.root, 'tmp'))], [0, 'end\n', []], options);
    assert.match(readFileSync(err, 'utf8'), /^line\n.*no native answer: the ask itself did not finish\nline\n.*second native ask: unobserved: the ask itself did not finish\n$/, options);
  }
});

test('no setting of the caller\'s shell decides on the second ask', t => {
  const push = twoAsks(t, { prelude: 'readonly GATE_FENCE_CONFIRM=' });
  assert.deepEqual([push.status, push.stdout, push.stderr, push.rows.length], [0, 'status 0\n', '', 1]);
});

test('a push that moved, or a second ask that fails, is unobserved and never same', t => {
  const cases = [
    ['HEAD is not the pushed commit', { between: `echo ${id('9')} >"$HOME/head"` }, 2],
    ['HEAD is not the pushed commit', { second: `echo ${id('9')} >"$HOME/head"; ${prints(answer())}` }, 2],
    ['HEAD could not be read', { between: 'rm "$HOME/head"' }, 2],
    ["the device's epr has no clean release record", { between: `sed -i 's/"treeClean":true/"treeClean":false/' "$EPR_STORE/bafyr/record.json"` }, 1],
    ['the pushed refs are not those of the first ask', { between: `GATE_FENCE_REFS="refs/heads/dev ${id('9')} ${tip}"` }, 1],
    ['the pushed refs are not those of the first ask', { between: `GATE_FENCE_REFS="refs/heads/dev ${head} ${id('9')}"` }, 1],
    ['the pushed refs are not those of the first ask', { between: `GATE_FENCE_REFS="refs/heads/main ${head} ${tip}"` }, 1],
    ['the first answer: digest differs', { between: 'echo >>"$GATE_FENCE_ANSWER"' }, 1],
    ['the first answer: digest differs', { between: ': >"$GATE_FENCE_ANSWER"' }, 1],
    ['the first answer: digest differs', { between: `sed -i 's/judge-unchanged/whole-push/' "$GATE_FENCE_ANSWER"` }, 1],
    ['the first answer: file unreadable', { between: 'rm "$GATE_FENCE_ANSWER"' }, 1],
    ['the native check exited 2: bad', { second: 'echo bad >&2; exit 2' }, 2],
  ];
  for (const [why, how, asked] of cases) {
    const push = twoAsks(t, how);
    assert.deepEqual([push.status, push.stderr, push.asked, push.left], [0, `${LINE}unobserved: ${why}; this push does not count\n`, asked, []]);
    const { outcome, fields } = parseConfirmStep(push.rows[0].step);
    assert.deepEqual([outcome, fields.why], ['unobserved', why]);
  }
  const gone = twoAsks(t, { between: 'rm "$EPR_STORE/bafyr/record.json"' });
  assert.match(gone.stderr, /second native ask: unobserved: the device's epr release is unreadable \(/);
  assert.equal(gone.rows.length, 1);
});

test('with no judge-unchanged to confirm the second ask starts nothing and writes nothing', t => {
  const whole = answer({ answer: 'whole-push', step: 'reader', why: 'x' });
  const cases = [{ extra: { GATE_FENCE_SCOPE: 'off' } }, { prelude: 'PROJECTS=""' }, { extra: { GATE_FENCE_REFS: '' } },
    { first: whole }, { first: { ...whole, step: 'nonsense' } }];
  for (const how of cases) {
    const push = twoAsks(t, { ...how, between: how.between });
    assert.deepEqual([push.status, push.rows, push.stderr.replace(/^.*no native answer: the native answer is malformed: step\n/, '')], [0, [], ''], JSON.stringify(how));
    assert.ok(push.asked < 2, 'no epr is asked again');
  }
  // The program asks for itself too, whoever starts it.
  const at = device(t, prints(answer()));
  const none = [at.env, handed(at, { schema: FENCE_FILE_SCHEMA, why: 'no verb' })];
  for (const env of none) assert.equal(confirmFence({ env, root: at.root }), null);
  assert.equal(confirmFence({ env: handed(at, { schema: FENCE_FILE_SCHEMA, answer: whole }), root: at.root }), null);
  assert.equal(confirmFence({ env: { ...handed(at, { schema: FENCE_FILE_SCHEMA, answer: answer() }), GATE_FENCE_SCOPE: 'off' }, root: at.root }), null);
  assert.deepEqual(at.argv(), []);
});

test('a second ask that cannot run never changes the exit of the push, and one that hangs is cut', t => {
  const broken = twoAsks(t, { between: stub('node', 'exit 1') });
  assert.deepEqual([broken.status, broken.stdout, broken.stderr], [0, 'status 0\n', `${LINE}unobserved: the ask itself did not finish\n`]);
  const at = device(t, "trap '' TERM INT; sleep 6; sleep 6");
  const env = handed(at, { schema: FENCE_FILE_SCHEMA, answer: answer() });
  const spawn = (command, ...rest) => (command === 'git' ? { status: 0, stdout: `${head}\n` } : spawnSync(command, ...rest));
  const started = performance.now();
  assert.match(confirmFence({ env, root: at.root, spawn, limitMs: 300 }).why, /cut by its time limit/);
  assert.ok(performance.now() - started < 4000);
});

test('the whole second ask has one limit: the start of the program, the verb and HEAD together', t => {
  // The program has used 9.6 s of its 10 when it asks, so the verb is cut although it needs only 2 s.
  const late = 'data:text/javascript,process.uptime=()=>9.6';
  const push = twoAsks(t, { second: `sleep 2; ${prints(answer())}`, between: `export NODE_OPTIONS='--import=${late}'` });
  assert.equal(push.stderr, `${LINE}unobserved: the native check was cut by its time limit; this push does not count\n`);
  const at = device(t, `sleep 0.3; ${prints(answer())}`);
  const env = handed(at, { schema: FENCE_FILE_SCHEMA, answer: answer() });
  let given;
  const spawn = (command, args, options) => {
    if (command !== 'git') return spawnSync(command, args, options);
    given = options;
    return { status: null };
  };
  assert.equal(confirmFence({ env, root: at.root, spawn, limitMs: 5000 }).why, 'HEAD could not be read');
  assert.ok(given.timeout > 0 && given.timeout <= 4700, `the read of HEAD gets what the verb left: ${given.timeout}`);
  assert.equal(given.killSignal, 'SIGKILL');
});

test('the second ask stands after the last red can refuse, and before the head landing and the lane claim', () => {
  const at = HOOK.indexOf(AGAIN);
  const clear = HOOK.indexOf('PRE-PUSH GATE: ALL CLEAR');
  assert.ok(clear > HOOK.indexOf('gate-carry.mjs collect "$CARRY_HANDLE"') && at > clear);
  assert.ok(at < HOOK.indexOf('# ── Household head: land the pushed epr') && at < HOOK.lastIndexOf('\nhook_pass\n'));
  assert.equal(HOOK.split('fence_ask --confirm').length, 2, 'once');
});

test('neither ask adds to an enclosing runner\'s record of device-reader reads', t => {
  const reads = join(mkdtempSync(join(tmpdir(), 'fence-reads-')), 'reads.jsonl');
  t.after(() => rmSync(resolve(reads, '..'), { recursive: true, force: true }));
  const push = twoAsks(t, { extra: { GATE_DEVICE_EPR_READS: reads } });
  assert.deepEqual([push.stderr, push.asked], ['', 2]);
  assert.equal(existsSync(reads), false);
});

test('a read of HEAD that was cut is unobserved, though it printed the commit and exited 0', t => {
  const at = device(t, '');
  const env = handed(at, { schema: FENCE_FILE_SCHEMA, answer: answer() });
  // The reader ends at once; what it started keeps its output open until the limit.
  mkdirSync(join(at.root, 'bin'));
  writeFileSync(join(at.root, 'bin/git'), `#!/bin/bash\necho ${head}\nsleep 9 &\necho $! >"$HOME/helper"\n`, { mode: 0o755 });
  let head0;
  const spawn = (command, args, options) => (command === 'git'
    ? (head0 = spawnSync(command, args, options)) : { status: 0, stdout: `${JSON.stringify(answer())}\n` });
  const said = confirmFence({ env: { ...env, PATH: `${join(at.root, 'bin')}:${env.PATH}` }, root: at.root, spawn, limitMs: 1500 });
  process.kill(Number(readFileSync(join(at.root, 'helper'), 'utf8')), 'SIGKILL');
  assert.deepEqual([head0.status, head0.stdout, head0.error?.code], [0, `${head}\n`, 'ETIMEDOUT']);
  assert.deepEqual([said.outcome, said.why], ['unobserved', 'HEAD could not be read']);
});

test('scratch that cannot be removed does not change the exit of the hook, with or without errexit', t => {
  const LEDGER = HOOK.slice(HOOK.indexOf('unset GATE_FENCE_SCOPE_LEDGER'), HOOK.indexOf('BERTH_BIN="$HOOK_WORK_TREE'));
  const EXIT = HOOK.slice(HOOK.indexOf('HOOK_ON_EXIT=""\nHOOK_OWNER_PID'), HOOK.indexOf("trap 'exit 130' INT"));
  for (const options of ['', 'set -euo pipefail']) {
    const at = device(t, prints(answer()));
    const said = spawnSync('bash', ['-c', `${options}\nHOOK_WORK_TREE=${JSON.stringify(ROOT)}\nPROJECTS=x\n${pushLines(REFS)}\n${EXIT}\n${LEDGER}\n${BLOCK}
rm() { return 23; }\nexit 0`], { cwd: ROOT, env: at.env, encoding: 'utf8' });
    assert.deepEqual([said.status, said.stderr], [0, ''], options);
    assert.equal(readdirSync(join(at.root, 'tmp')).length, 2, 'the ledger and the answer were made');
  }
});

test('the text of a cause cannot break the row it is in', () => {
  const step = fenceConfirmStep({ outcome: 'unobserved', candidate: head, destination: tip, ref: 'refs/heads/a', why: 'a:b;c=d\ud800' });
  assert.deepEqual(parseConfirmStep(step), { outcome: 'unobserved', fields: { T: tip, c: head, ref: 'refs/heads/a', why: 'a:b;c=d\ufffd' } });
});
