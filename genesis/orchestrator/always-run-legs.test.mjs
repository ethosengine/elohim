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
  // the helper's fill is clear inside the helper's own body (outside it, see the review tests below)
  assert.deepEqual(check('gate_step_reading() {\n  gate_step_reading 0 "$reading_name" skipped 0 a b true\n}\ngate_step_reading 0 charlie ran 1 a b'), []);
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

// The fixtures below put the shape under test on line 4 of the hook, after a plain call of charlie.
const shapeCheck = (shape, legs = [['charlie']]) => checkAlwaysRunLegs({
  hookText: hook(legs, `gate_step_reading 0 charlie ran 1 a b\n${shape}`),
  registry: { legs: { charlie: ALWAYS } },
  habits: HABITS,
}).findings;

test('a backslash-newline inside a word is removed with nothing in its place, as bash removes it', () => {
  // bash reads `gate_step_\<newline>reading` as the one word gate_step_reading
  assert.deepEqual(readingCalls('true && gate_step_\\\nreading 0 delta ran 1 a b'),
    [{ name: 'delta', outcome: 'ran', line: 1 }]);
  assert.deepEqual(shapeCheck('gate_step_\\\nreading 0 charlie ran 1 a b'), []);
  const named = shapeCheck('gate_step_\\\nreading 0 delta ran 1 a b');
  assert.match(named[0], /^delta \(line 4\)/);
  // inside a leg name too, and inside double quotes; single quotes keep the backslash-newline
  assert.deepEqual(readingCalls('gate_step_reading 0 del\\\nta ran'), [{ name: 'delta', outcome: 'ran', line: 1 }]);
  assert.deepEqual(readingCalls('gate_step_reading 0 "del\\\nta" ran'), [{ name: 'delta', outcome: 'ran', line: 1 }]);
  const kept = shapeCheck("gate_step_reading 0 'char\\\nlie' ran 1 a b");
  assert.equal(kept.length, 1);
  assert.match(kept[0], /^unparsed gate_step_reading invocation at line 4: /);
  // a split name whose leg is not literal refuses
  const dynamic = shapeCheck('gate_step_\\\nreading 0 "$LEG" ran 1 a b');
  assert.equal(dynamic.length, 1);
  assert.match(dynamic[0], /^unparsed gate_step_reading invocation at line 4: .*its leg is not a literal name/);
});

test('a quoted or escaped function name is read as the call bash makes', () => {
  for (const name of [
    '"gate_step_reading"',
    "'gate_step_reading'",
    '\\gate_step_reading',
    'gate_step_"reading"',
    "gate_step_'reading'",
    "$'gate_step_reading'",
    "$'\\x67ate_step_reading'",
    "$'\\147ate_step_reading'",
    '$"gate_step_reading"',
  ]) {
    assert.deepEqual(shapeCheck(`${name} 0 charlie ran 1 a b`), [], name);
    const named = shapeCheck(`true && ${name} 0 delta ran 1 a b`);
    assert.equal(named.length, 2, name);
    assert.match(named[0], /^delta \(line 4\)/, name);
  }
});

test('every other occurrence of the name, or of a piece of it, refuses', () => {
  for (const shape of [
    'eval "gate_step_reading 0 charlie ran 1 a b"',
    'command gate_step_reading 0 charlie ran 1 a b',
    'builtin gate_step_reading 0 charlie ran 1 a b',
    'bash -c \'gate_step_reading 0 charlie ran 1 a b\'',
    'echo "gate_step_reading 0 charlie ran 1 a b"',
    'f=gate_step_reading; "$f" 0 charlie ran 1 a b',
    'f=gate_step_; "${f}reading" 0 charlie ran 1 a b',
    'gate_step_{reading,} 0 charlie ran 1 a b',
    'g${x}ate_step_reading 0 charlie ran 1 a b',
    'gate_step_reading$x 0 charlie ran 1 a b',
    'x=$(gate_step_reading 0 charlie ran 1 a b)',
    'x=`gate_step_reading 0 charlie ran 1 a b`',
    'gate_step_reading 0 charlie gate_step_reading 1 a b',
    'function gate_step_reading { :; }',
    'alias r=gate_step_reading',
    'true # gate_step_reading 0 charlie ran 1 a b',
    'gate_step_reading() { :; }\ngate_step_reading() { :; }',
  ]) {
    const found = shapeCheck(shape);
    assert.ok(found.length >= 1, shape);
    assert.match(found[0], /^unparsed gate_step_reading invocation at line [45]: /, shape);
  }
  // a here-document body, and a text the scan cannot read to its end
  const doc = shapeCheck('cat <<EOF\ngate_step_reading 0 charlie ran 1 a b\nEOF');
  assert.equal(doc.length, 1);
  assert.match(doc[0], /^unparsed gate_step_reading invocation at line 5: .*here-document/);
  const open = shapeCheck('echo "never closed');
  assert.equal(open.length, 1);
  assert.match(open[0], /^unparsed gate_step_reading invocation at line 4: .*could not read the hook to its end/);
  // and the shapes that are not leg readings stay clear
  assert.deepEqual(shapeCheck('HOOK_ON_EXIT="$HOOK_ON_EXIT gate_step_reading"'), []);
  assert.deepEqual(shapeCheck('# a comment line naming gate_step_reading'), []);
  assert.deepEqual(shapeCheck('[ -z "$X" ] || { gate_step_reading; exit 1; }'), []);
  assert.match(shapeCheck('OTHER="$HOOK_ON_EXIT gate_step_reading"')[0], /^unparsed .* at line 4: /);
});

test('the real hook: a real call rewritten quoted, escaped or split is still read as that call', () => {
  const repository = loadRepository(ROOT);
  const original = 'gate_step_reading 0 sweettest ran \\';
  assert.ok(repository.hookText.includes(original));
  const before = readingCalls(repository.hookText);
  for (const rewrite of ['"gate_step_reading" 0 sweettest ran \\', '\\gate_step_reading 0 sweettest ran \\']) {
    const hookText = repository.hookText.replace(original, rewrite);
    assert.deepEqual(readingCalls(hookText), before, rewrite);
    assert.deepEqual(checkAlwaysRunLegs({ ...repository, hookText }).findings, [], rewrite);
  }
  const split = repository.hookText.replace(original, 'gate_step_\\\nreading 0 sweettest ran \\');
  assert.deepEqual(readingCalls(split).map(call => call.name), before.map(call => call.name));
  assert.deepEqual(checkAlwaysRunLegs({ ...repository, hookText: split }).findings, []);
  // and its leg written so the scan cannot read it is refused at that call's line
  const line = before.find(call => call.name === 'sweettest').line;
  const dynamic = repository.hookText.replace(original, 'gate_step_reading 0 "$SWEETTEST_LEG" ran \\');
  const found = checkAlwaysRunLegs({ ...repository, hookText: dynamic }).findings;
  assert.ok(found.some(finding => finding.startsWith(`unparsed gate_step_reading invocation at line ${line}: `)), found.join('\n'));
});

// A helper shaped as the hook's: the one definition, whose no-argument branch holds the one fill.
const HELPER = [
  'gate_step_reading() {',
  '  if [ "$#" -eq 0 ]; then',
  '    while read -r reading_name; do',
  '      gate_step_reading 0 "$reading_name" skipped 0 a b true',
  '    done <<<"$GATE_READING_LEGS"',
  '    return 0',
  '  fi',
  '  local reading_name=$2',
  '}',
].join('\n');

test('the real hook: a fill of skipped outside the helper is a finding (independent review of d6b2091df9a0)', () => {
  const repository = loadRepository(ROOT);
  const appended = 'reading_name=charlie; gate_step_reading 0 "$reading_name" skipped 0 a b true';
  const hookText = `${repository.hookText.replace(/\n*$/, '')}\n${appended}\n`;
  const line = hookText.split('\n').indexOf(appended) + 1;
  const found = checkAlwaysRunLegs({ ...repository, hookText }).findings;
  assert.equal(found.length, 1, found.join('\n'));
  assert.match(found[0], new RegExp(`^unparsed gate_step_reading invocation at line ${line}: .*fill`));
});

test('the helper\'s own fill is clear only inside its one definition, and only once', () => {
  assert.deepEqual(shapeCheck(HELPER), []);
  // a second fill in the same body
  const twice = HELPER.replace('    return 0', '    gate_step_reading 0 "$reading_name" skipped 0 a b true\n    return 0');
  const second = shapeCheck(twice);
  assert.equal(second.length, 1, second.join('\n'));
  assert.match(second[0], /^unparsed gate_step_reading invocation at line 9: .*fill/);
  // the fill outside any function, and inside another function
  for (const outside of [
    `${HELPER}\ngate_step_reading 0 "$reading_name" skipped 0 a b true`,
    `${HELPER}\nother() {\n  gate_step_reading 0 "$reading_name" skipped 0 a b true\n}`,
    'gate_step_reading 0 "$reading_name" skipped 0 a b true',
  ]) {
    const found = shapeCheck(outside);
    assert.equal(found.length, 1, outside);
    assert.match(found[0], /^unparsed gate_step_reading invocation at line \d+: .*fill/, outside);
  }
  // a fill that precedes the definition is outside its body too
  const before = shapeCheck(`gate_step_reading 0 "$reading_name" skipped 0 a b true\n${HELPER}`);
  assert.equal(before.length, 1);
  assert.match(before[0], /^unparsed gate_step_reading invocation at line 4: /);
});

test('the real hook: a brace expansion as the first argument is a finding (independent review of d6b2091df9a0)', () => {
  const repository = loadRepository(ROOT);
  const original = 'gate_step_reading "$READING_STATUS" submodules ran \\';
  assert.ok(repository.hookText.includes(original));
  const line = readingCalls(repository.hookText).find(call => call.name === 'submodules').line;
  // bash reads `{0,charlie} submodules ran` as `0 charlie submodules ran`: the leg is charlie
  const hookText = repository.hookText.replace(original, 'gate_step_reading {0,charlie} submodules ran \\');
  const found = checkAlwaysRunLegs({ ...repository, hookText }).findings;
  assert.equal(found.length, 1, found.join('\n'));
  assert.match(found[0], new RegExp(`^unparsed gate_step_reading invocation at line ${line}: .*one word`));
});

test('an argument before or at the leg that could expand to other than one word refuses', () => {
  for (const status of [
    '{0,charlie}', '{0..1}', '$S', '${S}', '$(echo 0)', '`echo 0`', '0$S', '*', '0?', '[01]',
    '$@', '"$@"', '$*', '"$*"', '"${A[@]}"', '"${@:1}"', '"${!P@}"', '<(echo 0)',
  ]) {
    const found = shapeCheck(`gate_step_reading ${status} charlie ran 1 a b`);
    assert.equal(found.length, 1, status);
    assert.match(found[0], /^unparsed gate_step_reading invocation at line 4: .*one word/, status);
  }
  // the leg itself: a brace written so the name stays literal still refuses
  assert.match(shapeCheck('gate_step_reading 0 charl{ie,} ran 1 a b')[0], /^unparsed .* at line 4: /);
  // a literal, a quoted single word, and the outcome and later arguments stay as they were
  for (const status of ['0', '1', "'0'", '"$S"', '"${S}"', '"$(echo 0)"', '""', "$'0'", '\\{0,1}']) {
    assert.deepEqual(shapeCheck(`gate_step_reading ${status} charlie ran 1 a b`), [], status);
  }
  assert.deepEqual(shapeCheck('gate_step_reading 0 charlie $OUTCOME {1,2} * "$@"'), []);
});

test('the exit-list assignment is clear once, as its own command, and its variable runs handlers with no arguments', () => {
  const EXIT = [
    'HOOK_ON_EXIT=""',
    'hook_on_exit() {',
    '  local handler',
    '  for handler in $HOOK_ON_EXIT; do',
    '    "$handler"',
    '  done',
    '}',
    'HOOK_ON_EXIT="$HOOK_ON_EXIT gate_step_reading"',
    'HOOK_ON_EXIT="first $HOOK_ON_EXIT"',
  ].join('\n');
  assert.deepEqual(shapeCheck(EXIT), []);
  for (const [shape, at] of [
    // the reviewer's pattern through the list: the variable run as a command with a leg
    ['X="$X gate_step_reading"; $X 0 delta ran 1 a b', 4],
    [`${EXIT}\n$HOOK_ON_EXIT 0 delta ran 1 a b`, 13],
    [`${EXIT}\nY=$HOOK_ON_EXIT`, 13],
    [EXIT.replace('    "$handler"', '    "$handler" 0 delta ran 1 a b'), 8],
    // a second assignment, and one that is an argument or a prefix
    [`${EXIT}\nHOOK_ON_EXIT="$HOOK_ON_EXIT gate_step_reading"`, 13],
    ['echo HOOK_ON_EXIT="$HOOK_ON_EXIT gate_step_reading"', 4],
    ['HOOK_ON_EXIT="$HOOK_ON_EXIT gate_step_reading" true', 4],
  ]) {
    const found = shapeCheck(shape);
    assert.ok(found.length >= 1, shape);
    assert.match(found[0], new RegExp(`^unparsed gate_step_reading invocation at line ${at}: `), shape);
  }
});
