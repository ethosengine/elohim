// Station push-gate-pays-once/CD-always-run. Verify: the check fails on a fixture leg that has
// neither a key nor a reason, and passes on dev with every such leg listed.
import { test } from 'node:test';
import { strict as assert } from 'node:assert';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  GUARD_WINDOW_LINES,
  checkAlwaysRunLegs,
  loadRepository,
  readingCalls,
  readingLegs,
  scanReadingCalls,
} from './always-run-legs.mjs';

const ROOT = resolve(fileURLToPath(new URL('../..', import.meta.url)));

function hook(legs, body) {
  const table = legs.map(([name, policy = 'none']) => `${name}\\t${policy}\\twhat it reads`).join('\\n');
  return `#!/usr/bin/env bash\nGATE_READING_LEGS=$'${table}'\n${body}\n`;
}

const GUARDED = 'if echo "$CHANGED" | grep -qE "^fixture/"; then';
const BODY = [
  GUARDED,
  '  gate_step_reading "$READING_STATUS" alpha ran \\',
  '    1 a b',
  'fi',
  'gate_step_reading 0 bravo ran 1 a b',
].join('\n');
const HABITS = new Set(['push-gate-pays-once']);
const ALWAYS = {
  class: 'always',
  reason: 'runs on every push because nothing it reads is in the range',
  owner: 'habit:push-gate-pays-once',
  retire_when: 'when it has a key',
};

test('the repository: every pre-push leg is keyed, guarded or reasoned, and the always-run legs are listed', t => {
  const repository = loadRepository(ROOT);
  const { findings, legs } = checkAlwaysRunLegs(repository);
  assert.deepEqual(findings, []);
  const table = readingLegs(repository.hookText);
  assert.ok(table.length > 0, 'the hook names its legs in GATE_READING_LEGS');
  assert.deepEqual(legs.map(leg => leg.name).sort(), table.map(leg => leg.name).sort(),
    'every leg the hook names is accounted for, once');
  const always = legs.filter(leg => leg.class === 'always');
  assert.ok(always.length > 0);
  for (const leg of always) {
    t.diagnostic(`always-run: ${leg.name} (${leg.owner}) — retire: ${leg.retire_when}`);
    assert.ok(leg.reason && leg.owner && leg.retire_when, leg.name);
  }
});

test('a fixture leg with neither a key nor a reason fails', () => {
  const { findings } = checkAlwaysRunLegs({
    hookText: hook([['alpha'], ['bravo']], BODY),
    registry: { legs: { alpha: { class: 'path', guard: GUARDED } } },
    habits: HABITS,
  });
  assert.deepEqual(findings, ['bravo: neither a key nor a reason — add a row to always-run-legs.json']);
});

test('the same fixture passes once the leg is reasoned, and lists it as always-run', () => {
  const { findings, legs } = checkAlwaysRunLegs({
    hookText: hook([['alpha'], ['bravo']], BODY),
    registry: { legs: { alpha: { class: 'path', guard: GUARDED }, bravo: ALWAYS } },
    habits: HABITS,
  });
  assert.deepEqual(findings, []);
  assert.deepEqual(legs.filter(leg => leg.class === 'always').map(leg => leg.name), ['bravo']);
});

test('an always-run row needs a one-line reason, an owner that is a registered habit, and a retire-when', () => {
  const { findings } = checkAlwaysRunLegs({
    hookText: hook([['alpha'], ['bravo']], BODY),
    registry: { legs: {
      alpha: { class: 'always', reason: 'two\nlines', owner: 'habit:no-such-habit' },
      bravo: { ...ALWAYS, owner: 'matthew' },
    } },
    habits: HABITS,
  });
  assert.deepEqual(findings, [
    'alpha: runs with no change test in front of it and has no one-line reason',
    'alpha: runs with no change test in front of it and has no one-line retire_when',
    'alpha: owner habit:no-such-habit names no habit in the register',
    'bravo: owner matthew is not habit:<id>',
  ]);
});

test('a path row whose guard the hook no longer holds, or holds too far from the leg, fails', () => {
  const removed = checkAlwaysRunLegs({
    hookText: hook([['alpha'], ['bravo']], BODY.replace(GUARDED, 'if true; then')),
    registry: { legs: { alpha: { class: 'path', guard: GUARDED }, bravo: ALWAYS } },
    habits: HABITS,
  });
  assert.equal(removed.findings.length, 1);
  assert.match(removed.findings[0], /^alpha: its path guard is not within 150 lines before line \d+; it runs with no change test/);

  const far = checkAlwaysRunLegs({
    hookText: hook([['alpha'], ['bravo']], BODY.replace(GUARDED, `${GUARDED}\n${'  :\n'.repeat(GUARD_WINDOW_LINES)}`)),
    registry: { legs: { alpha: { class: 'path', guard: GUARDED }, bravo: ALWAYS } },
    habits: HABITS,
  });
  assert.equal(far.findings.length, 1);
  assert.match(far.findings[0], /^alpha: its path guard is not within/);
});

test('a keyed leg needs no row, and a row beside a key is retired', () => {
  const legs = [['alpha'], ['bravo', 'closure']];
  const keyed = checkAlwaysRunLegs({
    hookText: hook(legs, BODY),
    registry: { legs: { alpha: { class: 'path', guard: GUARDED } } },
    habits: HABITS,
  });
  assert.deepEqual(keyed.findings, []);
  const stale = checkAlwaysRunLegs({
    hookText: hook(legs, BODY),
    registry: { legs: { alpha: { class: 'path', guard: GUARDED }, bravo: ALWAYS } },
    habits: HABITS,
  });
  assert.deepEqual(stale.findings, ['bravo: has a key (policy closure); retire its row']);
});

test('a leg read outside the table, a row naming no leg, and an unknown class each fail', () => {
  const { findings } = checkAlwaysRunLegs({
    hookText: hook([['alpha']], `${BODY}\ngate_step_reading 0 charlie ran 1 a b`),
    registry: { legs: { alpha: { class: 'sometimes' }, delta: ALWAYS } },
    habits: HABITS,
  });
  assert.deepEqual(findings, [
    'bravo (line 7): a leg the hook reads that GATE_READING_LEGS does not name has neither a key nor a reason',
    'charlie (line 8): a leg the hook reads that GATE_READING_LEGS does not name has neither a key nor a reason',
    'alpha: class "sometimes" is not path, selection or always',
    'bravo: neither a key nor a reason — add a row to always-run-legs.json',
    'charlie: neither a key nor a reason — add a row to always-run-legs.json',
    'delta: a row that names no leg of the hook; retire it',
  ]);
});

test('the real hook: removing a leg\'s change test makes that leg fail', () => {
  const repository = loadRepository(ROOT);
  const guard = repository.registry.legs['hook-boundary-tests'].guard;
  assert.ok(repository.hookText.includes(guard));
  const { findings } = checkAlwaysRunLegs({
    ...repository,
    hookText: repository.hookText.split(guard).join('if true; then'),
  });
  assert.equal(findings.length, 1, findings.join('\n'));
  assert.match(findings[0], /^hook-boundary-tests: its path guard is not within/);
});

test('reading calls take literal leg names only, including a call behind a test', () => {
  const calls = readingCalls([
    '[ -n "$X" ] || gate_step_reading "$S" submodules ran \\',
    '      gate_step_reading 0 "$reading_name" skipped 0 a b true',
    '  gate_step_reading "$S" rust-style "$OUTCOME" \\',
    'gate_step_reading',
  ].join('\n'));
  assert.deepEqual(calls, [
    { name: 'submodules', outcome: 'ran', line: 1 },
    { name: 'rust-style', outcome: '"$OUTCOME"', line: 3 },
  ]);
});

test('an invocation the scan cannot read to a literal leg is a finding, not a silent pass', () => {
  const check = body => checkAlwaysRunLegs({
    hookText: hook([['charlie']], body),
    registry: { legs: { charlie: ALWAYS } },
    habits: HABITS,
  }).findings;
  assert.deepEqual(check('gate_step_reading 0 charlie ran 1 a b'), []);
  assert.deepEqual(check('gate_step_reading 0 "$reading_name" skipped 0 a b true\ngate_step_reading 0 charlie ran 1 a b'), []);
  assert.deepEqual(check('gate_step_reading() {\n  gate_step_reading\n}\ngate_step_reading 0 charlie ran 1 a b'), []);
  // quoted names parse to the literal leg, so a quoted leg the table lacks is named
  const unlisted = checkAlwaysRunLegs({
    hookText: hook([['charlie']], 'gate_step_reading 0 "delta" ran 1 a b\ngate_step_reading 0 charlie ran 1 a b'),
    registry: { legs: { charlie: ALWAYS } },
    habits: HABITS,
  }).findings;
  assert.equal(unlisted.length, 2);
  assert.match(unlisted[0], /^delta \(line 3\)/);
  assert.deepEqual(readingCalls("x && gate_step_reading 0 'echo' ran 1 a b").map(c => c.name), ['echo']);
  // the same shapes written so the scan cannot read them
  for (const bad of [
    'gate_step_reading 0 "charlie$X" ran 1 a b',
    'true && gate_step_reading 0 "$LEG" ran 1 a b',
    'gate_step_reading 0 "$reading_name" ran 1 a b',
    'gate_step_reading 0 charlie',
  ]) {
    const found = check(`gate_step_reading 0 charlie ran 1 a b\n${bad}`);
    assert.equal(found.length, 1, bad);
    assert.match(found[0], /^unparsed gate_step_reading invocation at line 4: /, bad);
  }
  // the escapes the outside read found: they are seen, not skipped
  assert.deepEqual(check('true && gate_step_reading 0 charlie ran 1 a b'), []);
  assert.deepEqual(check('if true; then gate_step_reading 0 "charlie" ran 1 a b; fi'), []);
  assert.match(
    checkAlwaysRunLegs({
      hookText: hook([['alpha']], 'true && gate_step_reading 0 "charlie" ran 1 a b'),
      registry: { legs: {} },
      habits: HABITS,
    }).findings.join('\n'),
    /charlie \(line 3\)/,
  );
});

test('the real hook has no unparsed gate_step_reading invocation', () => {
  const { hookText } = loadRepository(ROOT);
  assert.deepEqual(scanReadingCalls(hookText).unparsed, []);
  assert.ok(scanReadingCalls(hookText).calls.length > 20);
  assert.deepEqual(checkAlwaysRunLegs(loadRepository(ROOT)).findings, []);
});

test('a backslash-continued call is joined and read; one that names an untabled leg is a finding', () => {
  const bodyFor = call => `gate_step_reading 0 charlie ran 1 a b\n${call}`;
  const check = call => checkAlwaysRunLegs({
    hookText: hook([['charlie']], bodyFor(call)),
    registry: { legs: { charlie: ALWAYS } },
    habits: HABITS,
  }).findings;
  const calls = readingCalls(bodyFor('gate_step_reading \\\n  0 charlie ran 1 a b'));
  assert.deepEqual(calls.map(call => [call.name, call.line]), [['charlie', 1], ['charlie', 2]]);
  assert.deepEqual(check('gate_step_reading \\\n  0 charlie ran 1 a b'), []);
  const found = check('gate_step_reading \\\n  0 delta ran 1 a b');
  assert.equal(found.length, 2);
  assert.match(found[0], /^delta \(line 4\)/);
  const bad = check('true && gate_step_reading \\\n  0 "$LEG" ran 1 a b');
  assert.equal(bad.length, 1);
  assert.match(bad[0], /^unparsed gate_step_reading invocation at line 4: /);
  // a comment line never continues onto the next line
  assert.deepEqual(check('# note \\\n  gate_step_reading 0 charlie ran 1 a b'), []);
});
