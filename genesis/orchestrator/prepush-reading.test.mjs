import { afterEach, test } from 'node:test';
import { strict as assert } from 'node:assert';
import {
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { spawnSync } from 'node:child_process';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(fileURLToPath(new URL('../..', import.meta.url)));
const HOOK = readFileSync(join(ROOT, '.husky/pre-push.bash'), 'utf8');
const START = '# ── Gate step reading helper ────────────────────────────────────';
const END = '# ── Gate step reading helper end ────────────────────────────────';
const HELPER = HOOK.slice(HOOK.indexOf(START), HOOK.indexOf(END) + END.length);
const scratch = [];

afterEach(() => {
  while (scratch.length > 0) rmSync(scratch.pop(), { recursive: true, force: true });
});

function fixture(exit = 0) {
  const dir = mkdtempSync(join(tmpdir(), 'prepush-reading-'));
  scratch.push(dir);
  const capture = join(dir, 'argv');
  const rows = join(dir, 'rows.jsonl');
  const epr = join(dir, 'epr');
  writeFileSync(epr, `#!/usr/bin/env bash
printf '%s\\n' "$@" >>"$CAPTURE"
if [ "$2" = report ]; then
  [ -z "\${REPORT_LINE:-}" ] || printf '%s\\n' "$REPORT_LINE"
  exit "\${REPORT_EXIT:-0}"
fi
while [ "$#" -gt 0 ]; do
  if [ "$1" = --from ]; then cp "$2" "$ROWS_CAPTURE"; break; fi
  shift
done
exit ${exit}
`);
  chmodSync(epr, 0o755);
  return { dir, capture, rows, epr };
}

function run(fx, body, env = {}) {
  return spawnSync('bash', ['-c', `${HELPER}\n${body}`], {
    cwd: ROOT,
    encoding: 'utf8',
    env: {
      ...process.env,
      EPR_BIN: fx.epr,
      CAPTURE: fx.capture,
      ROWS_CAPTURE: fx.rows,
      HOOK_WORK_TREE: ROOT,
      ...env,
    },
  });
}

test('pre-push leg helper safely collects quotes and backslashes then appends once', () => {
  const fx = fixture();
  const result = run(fx, `
GATE_READING_SEEN=""
GATE_READING_LEGS=$'fixture\\tnone\\treason says "quoted" and \\\\ escaped'
gate_step_reading 0 fixture ran 4 \
  2026-11-24T12:00:00.000Z 2026-11-24T12:00:04.000Z
printf 'rc=%s\\n' "$?"
gate_step_reading
`);

  assert.equal(result.status, 0, result.stderr);
  assert.equal(result.stdout, 'rc=0\n');
  const argv = readFileSync(fx.capture, 'utf8').trim().split('\n');
  assert.deepEqual(argv.slice(0, 4), ['flow', 'reading', 'append', '--from']);
  assert.match(argv[4], /\/rows\.jsonl$/);
  assert.deepEqual(argv.slice(5, 7), ['--root', ROOT]);
  const rows = readFileSync(fx.rows, 'utf8').trim().split('\n').map(line => JSON.parse(line));
  assert.equal(rows.length, 1);
  assert.deepEqual(argv.slice(7), [
    'flow', 'report', 'reading', '--crate-shadow', '--run', rows[0].run_id, '--root', ROOT,
  ]);
  assert.equal(rows[0].key, 'none: reason says "quoted" and \\ escaped');
  assert.equal(rows[0].value, 4);
  assert.equal(rows[0].status, 'green');
  assert.equal(rows[0].lease_waited_seconds, 0);
  assert.equal(rows[0].synthesized, false);
});

test('each run of the hook has an id of its own, whatever its caller exported', () => {
  const ids = ['', 'pre-push-outer', 'pre-push-outer'].map(GATE_READING_RUN_ID =>
    run(fixture(), `printf '%s' "$(printenv GATE_READING_RUN_ID)"`, { GATE_READING: 'off', GATE_READING_RUN_ID }).stdout);
  for (const id of ids) assert.match(id, /^pre-push-\d{8}T\d{15}Z-\d+$/);
  assert.equal(new Set(ids).size, 3);
});

test('pre-push leg helper is silent when GATE_READING=off', () => {
  const fx = fixture();
  const result = run(fx, `
GATE_READING_SEEN=""
gate_step_reading 23 fixture skipped 0 \
  2026-11-24T12:00:00.000Z 2026-11-24T12:00:00.000Z
printf 'rc=%s\\n' "$?"
gate_step_reading
`, { GATE_READING: 'off' });

  assert.equal(result.status, 0, result.stderr);
  assert.equal(result.stdout, 'rc=23\n');
  assert.equal(result.stderr, '');
  assert.equal(existsSync(fx.capture), false);
});

test('pre-push leg helper preserves status and warns once when observation fails', () => {
  const fx = fixture(9);
  const result = run(fx, `
GATE_READING_SEEN=""
GATE_READING_LEGS=$'first\\tnone\\tfirst reason\\nsecond\\tnone\\tsecond reason'
gate_step_reading 17 first ran 1 \
  2026-11-24T12:00:00.000Z 2026-11-24T12:00:01.000Z
printf 'first=%s\\n' "$?"
gate_step_reading 19 second ran 1 \
  2026-11-24T12:00:01.000Z 2026-11-24T12:00:02.000Z
printf 'second=%s\\n' "$?"
gate_step_reading
`);

  assert.equal(result.status, 0);
  assert.equal(result.stdout, 'first=17\nsecond=19\n');
  assert.equal(result.stderr, '[gate-reading] pre-push readings dropped (exit 9)\n');
});

test('pre-push leg helper fills each unreached leg exactly once as skipped', () => {
  const fx = fixture();
  const result = run(fx, `
GATE_READING_SEEN=""
gate_step_reading 0 submodules ran 1 \
  2026-11-24T12:00:00.000Z 2026-11-24T12:00:01.000Z
gate_step_reading
`);

  assert.equal(result.status, 0, result.stderr);
  const argv = readFileSync(fx.capture, 'utf8').trim().split('\n');
  assert.equal(argv.filter(arg => arg === 'flow').length, 2);
  const rows = readFileSync(fx.rows, 'utf8').trim().split('\n').map(line => JSON.parse(line));
  const steps = rows.map(row => row.step);
  const outcomes = rows.map(row => row.outcome);
  assert.equal(steps.length, 31); // ark-release joined the legs (a device follows ark, 2026-12-22)
  assert.equal(new Set(steps).size, 31);
  assert.equal(steps.filter(step => step === 'leg:submodules').length, 1);
  assert.equal(outcomes.filter(outcome => outcome === 'ran').length, 1);
  assert.equal(outcomes.filter(outcome => outcome === 'skipped').length, 30);
  assert.equal(rows.filter(row => row.synthesized).length, 30);
  assert.equal(rows.find(row => row.step === 'leg:submodules').synthesized, false);
});

test('pre-push native append is hard-killed after its five-second budget', () => {
  const fx = fixture();
  writeFileSync(fx.epr, `#!/usr/bin/env bash
trap '' TERM
sleep 30
`);
  chmodSync(fx.epr, 0o755);
  const started = Date.now();
  const result = run(fx, `
GATE_READING_SEEN=""
GATE_READING_LEGS=$'fixture\\tnone\\treason'
gate_step_reading 0 fixture ran 1 \
  2026-11-24T12:00:00.000Z 2026-11-24T12:00:01.000Z
gate_step_reading
`);
  assert.equal(result.status, 0);
  assert.ok(Date.now() - started < 8000, `append took ${Date.now() - started}ms`);
  assert.match(result.stderr, /pre-push readings dropped \(exit (124|137)\)/);
});

test('a push whose scratch dir cannot be made exports the push marker and prints one drop line', () => {
  const fx = fixture();
  const result = run(fx, `
printf 'push=%s rows=[%s]\\n' "$GATE_READING_PUSH" "$GATE_READING_ROWS"
GATE_READING_SEEN=""
GATE_READING_LEGS=$'first\\tnone\\tfirst reason\\nsecond\\tnone\\tsecond reason'
gate_step_reading 0 first ran 1 \
  2026-11-24T12:00:00.000Z 2026-11-24T12:00:01.000Z
gate_step_reading
`, { TMPDIR: '/nonexistent/gate-reading-scratch' });

  assert.equal(result.status, 0, result.stderr);
  assert.equal(result.stdout, 'push=1 rows=[]\n');
  assert.equal(result.stderr, '[gate-reading] pre-push readings dropped (scratch file was not created)\n');
  assert.equal(existsSync(fx.capture), false, 'no append is attempted without rows');
});

test('a contended reading lock is one drop line carrying the native reason', () => {
  const fx = fixture();
  writeFileSync(fx.epr, `#!/usr/bin/env bash
printf '%s\\n' "$@" >>"$CAPTURE"
echo 'reading append: accepted=0 rejected=0 dropped=2 trimmed=false path=x'
echo 'reading append dropped 2 row(s): the device-local reading lock stayed busy' >&2
exit 3
`);
  chmodSync(fx.epr, 0o755);
  const result = run(fx, `
GATE_READING_SEEN=""
GATE_READING_LEGS=$'first\\tnone\\tfirst reason\\nsecond\\tnone\\tsecond reason'
gate_step_reading 0 first ran 1 \
  2026-11-24T12:00:00.000Z 2026-11-24T12:00:01.000Z
gate_step_reading 0 second ran 1 \
  2026-11-24T12:00:01.000Z 2026-11-24T12:00:02.000Z
gate_step_reading
`);

  assert.equal(result.status, 0, result.stderr);
  assert.equal(result.stdout, '');
  assert.equal(
    result.stderr,
    '[gate-reading] pre-push readings dropped (exit 3: reading append dropped 2 row(s): the device-local reading lock stayed busy)\n',
  );
  assert.equal(readFileSync(fx.capture, 'utf8').trim().split('\n').filter(arg => arg === 'append').length, 1);
});

test('the EXIT finalizer prints the crate shadow once after append and preserves the hook exit', () => {
  const fx = fixture();
  const line = '[crate-shadow] eprfs:test: 2 of 3 crates unchanged; decides nothing';
  const result = run(fx, `
GATE_READING_SEEN=""
GATE_READING_LEGS=$'fixture\\tnone\\treason'
trap 'gate_step_reading' EXIT
gate_step_reading 0 fixture ran 1 \
  2026-11-24T12:00:00.000Z 2026-11-24T12:00:01.000Z
exit 37
`, { REPORT_LINE: line });

  assert.equal(result.status, 37);
  assert.equal(result.stdout, `${line}\n`);
  const argv = readFileSync(fx.capture, 'utf8').trim().split('\n');
  assert.equal(argv.filter(arg => arg === 'append').length, 1);
  assert.equal(argv.filter(arg => arg === '--crate-shadow').length, 1);
});

test('a failed crate shadow report is silent and preserves the hook exit', () => {
  const fx = fixture();
  const result = run(fx, `
GATE_READING_SEEN=""
GATE_READING_LEGS=$'fixture\\tnone\\treason'
trap 'gate_step_reading' EXIT
gate_step_reading 0 fixture ran 1 \
  2026-11-24T12:00:00.000Z 2026-11-24T12:00:01.000Z
exit 41
`, { REPORT_LINE: 'must not print', REPORT_EXIT: '9' });

  assert.equal(result.status, 41);
  assert.equal(result.stdout, '');
  assert.equal(result.stderr, '');
});

// Backlog row 106: a session started before `flow reading` existed keeps an epr without the verb.
function oldSession(fx, { head = 0 } = {}) {
  writeFileSync(fx.epr, `#!/usr/bin/env bash
printf 'session %s\\n' "$*" >>"$CAPTURE"
echo 'error: unknown flow subcommand reading' >&2
exit 2
`);
  chmodSync(fx.epr, 0o755);
  const store = join(fx.dir, 'store');
  mkdirSync(join(store, 'current'), { recursive: true });
  const headEpr = join(store, 'current/epr');
  writeFileSync(headEpr, `#!/usr/bin/env bash
printf 'head %s\\n' "$*" >>"$CAPTURE"
if [ "$2" = report ]; then echo 'crate shadow from the head'; exit 0; fi
${head === 0 ? '' : "echo 'error: unknown flow subcommand reading' >&2"}
exit ${head}
`);
  chmodSync(headEpr, 0o755);
  return { store, headEpr };
}
const TWO_LEGS = `
GATE_READING_SEEN=""
GATE_READING_LEGS=$'first\\tnone\\tfirst reason'
gate_step_reading 0 first ran 1 2026-11-24T12:00:00.000Z 2026-11-24T12:00:01.000Z
gate_step_reading
`;

test('a session epr without `flow reading` hands the readings to the device head once, and one line says which wrote them', () => {
  const fx = fixture();
  const { store, headEpr } = oldSession(fx);
  const result = run(fx, TWO_LEGS, { EPR_STORE: store });
  assert.equal(result.status, 0, result.stderr);
  assert.equal(result.stderr, `[gate-reading] pre-push readings written by this device's head epr (${headEpr}): the session's ${fx.epr} has no \`flow reading\`\n`);
  assert.equal(result.stdout, 'crate shadow from the head\n', 'the report comes from the epr that wrote');
  const calls = readFileSync(fx.capture, 'utf8').trim().split('\n').map(line => line.split(' ').slice(0, 4).join(' '));
  assert.deepEqual(calls, ['session flow reading append', 'head flow reading append', 'head flow report reading']);
});

test('when neither epr has the verb, or no head can be read, the one drop line is the session\'s, as before', () => {
  const DROP = '[gate-reading] pre-push readings dropped (exit 2: error: unknown flow subcommand reading)\n';
  const neither = fixture();
  const { store } = oldSession(neither, { head: 2 });
  assert.equal(run(neither, TWO_LEGS, { EPR_STORE: store }).stderr, DROP);
  assert.equal(readFileSync(neither.capture, 'utf8').trim().split('\n').length, 2, 'each tried once');
  const noHead = fixture();
  oldSession(noHead);
  assert.equal(run(noHead, TWO_LEGS, { EPR_STORE: join(noHead.dir, 'no-such-store') }).stderr, DROP);
  assert.equal(readFileSync(noHead.capture, 'utf8').trim().split('\n').length, 1, 'the session alone');
});

test('a session epr that has the verb is never routed through the head, whatever it answers', () => {
  for (const exit of [0, 3]) {
    const fx = fixture(exit);
    const { store } = oldSession({ ...fx, epr: join(fx.dir, 'unused') });
    const result = run(fx, TWO_LEGS, { EPR_STORE: store });
    assert.doesNotMatch(result.stderr, /head epr/);
    assert.ok(!readFileSync(fx.capture, 'utf8').includes('head '), `exit ${exit}`);
  }
});
