// The tool is tested against a small stand-in hook with its own digest. The repository's own hook is
// only read by the last test, which reports a change nobody has read here and passes: an edit to the
// hook, or its removal, must not turn an ordinary push red for a tool that nothing calls. The tool refuses every pair
// until someone reads that change and brings the tables and REVIEWED in landing-checks.mjs up to date.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, isAbsolute, join, normalize } from 'node:path';
import { test } from 'node:test';
import { CHECKS, NEVER, NOT_ASKED, REVIEWED, fromGuard, reviewedDigest, runChecks } from './landing-checks.mjs';
import { ownPrograms, scratchDir, sharedRepo } from './landing-fixture.mjs';
import { ALLOWED_AREAS, judgePath } from './landing-judge.mjs';

const HERE = import.meta.dirname;
const TOP = join(HERE, '../..');
const [BACKLOG, PLANS, SPECS] = ALLOWED_AREAS;
const HOOK_PATH = '.husky/pre-push.bash';

const HOOK = `RUST_STYLE_DISCIPLINE=""
rust_style_range_untouched() {
  RUST_STYLE_TOUCHED=$(git diff --name-only "$1" "$2" -- ${PLANS}style.md)
  [ -z "$RUST_STYLE_TOUCHED" ]
}
`;
const reviewedForTests = { [HOOK_PATH]: reviewedDigest(HOOK_PATH, HOOK) };

// A stand-in compose gate. A document named `compose.md` says how it ends, and it needs the rule files.
// Like the real one it asks Git for the changes with no word about renames, and has a rule for a new spec.
const RULES = ['.epr-meta/manifest.md', 'genesis/data/timeline/.epr-meta/x.md', `${BACKLOG}.epr-meta`, '.claude/epr-meta/policies.yaml',
  'elohim/sdk/schemas/v1/registries/governance-validators.json', 'genesis/data/beside.txt'];
const COMPOSE = `import os, subprocess, sys
says = '${BACKLOG}compose.md'
if os.path.exists(says):
    sys.stderr.write(open(says).read()); sys.exit(int(open(says).read().split()[0]))
missing = [rule for rule in ${JSON.stringify(RULES)} if not os.path.exists(rule)]
if missing: sys.exit('missing ' + ' '.join(missing))
if os.path.exists('doorway'): sys.exit('more than it needs was written out')
changed = [line.split('\\t') for line in subprocess.run(['git', 'diff', '--name-status', '--diff-filter=ACMR', sys.argv[-1]], capture_output=True, text=True, check=True).stdout.splitlines()]
bare = [entry[-1] for entry in changed if entry[0] == 'A' and entry[-1].startswith('${SPECS}') and not open(entry[-1]).read().startswith('---')]
if bare: sys.exit('a new spec without its header: ' + ' '.join(bare))
if '--count-native' in sys.argv and not os.path.exists('${BACKLOG}uncounted.md'):
    print(f"native evaluator answered for {len(changed) - os.path.exists('${BACKLOG}unanswered.md')} of {len(changed)} changed files")
if os.path.exists('${BACKLOG}broken.md'): sys.stderr.write('internal error after the count')
`;

const predecessor = sharedRepo(repo => repo.commit(null, { ...ownPrograms(), ...Object.fromEntries(RULES.map(rule => [rule, 'rule\n'])),
  [HOOK_PATH]: HOOK, 'genesis/orchestrator/scripts/t2-receipt.sh': 'true\n', '.claude/scripts/epr-meta-git-gate.py': COMPOSE, 'doorway/lib.rs': 'x',
  'elohim/holochain/build-manifest.json': JSON.stringify({ pipeline: 'elohim-edge', jenkinsPath: 'e', steps: { 'build-edge-image': { inputs: { sources: [`${PLANS}edge.md`] } } } }),
  [`${BACKLOG}long.md`]: 'line\n'.repeat(400), [`${BACKLOG}plain.md`]: 'plain\n' }));

/** A copy of that repository. `extra` is one more commit, and then that is the predecessor. */
function world(t, extra) {
  const { dir, repo, made } = predecessor(t);
  mkdirSync(join(dir, 'tmp'));
  const base = extra ? repo.commit(made, extra) : made;
  const ask = async (changes, { from = base, message, env, reviewed = reviewedForTests } = {}) => {
    const candidate = repo.commit(from, changes, message);
    const answer = await runChecks({ root: repo.dir, predecessor: from, candidate, reviewedForTests: reviewed, env: { ...process.env, TMPDIR: join(dir, 'tmp'), ...env } });
    assert.deepEqual(readdirSync(join(dir, 'tmp')), [], 'the scratch repository is gone');
    const bad = answer.rows.filter(row => row.status !== 'pass');
    assert.equal(answer.ok, bad.length === 0);
    return { ...answer, bad: Object.fromEntries(bad.map(row => [row.check, row.status])) };
  };
  const cli = (...args) => {
    const r = spawnSync(process.execPath, [join(HERE, 'landing-checks.mjs'), '--root', repo.dir, ...args], { encoding: 'utf8' });
    return { status: r.status, ...JSON.parse(r.stdout) };
  };
  return { dir, repo, base, ask, cli };
}

test('a document edit passes, with one row for each check that ran', async t => {
  const { ask } = world(t);
  const answer = await ask({ [`${BACKLOG}plain.md`]: 'more\n', [`${SPECS}new.md`]: '---\n', [`${BACKLOG}long.md`]: null });
  assert.deepEqual(answer.bad, {});
  assert.deepEqual(answer.rows.map(row => row.check), ['documents-only', ...Object.keys(CHECKS)]);
  assert.deepEqual(answer.notApplicable.map(row => row.check), [...Object.keys(NEVER), ...Object.keys(NOT_ASKED)]);
});

test('a pair that changes anything else stops at that row, and nothing runs for it', async t => {
  const { repo, base, ask, cli } = world(t);
  const mark = join(scratchDir(t), 'ran');
  const python = join(scratchDir(t), 'python3');
  writeFileSync(python, `#!/bin/sh\ntouch ${mark}\n`, { mode: 0o755 });
  const changes = { [`${BACKLOG}plain.md`]: 'x\n', '.claude/scripts/epr-meta-git-gate.py': `open(${JSON.stringify(mark)}, 'w')\n` };
  const answer = await ask(changes, { env: { PATH: `${dirname(python)}:${process.env.PATH}` } });
  assert.deepEqual(answer.rows, [{ check: 'documents-only', status: 'refuse', cause: '.claude/scripts/epr-meta-git-gate.py: not one of the documents a landing may change this way' }]);
  assert.equal(existsSync(mark), false);
  assert.equal(cli(base, repo.commit(base, changes)).status, 3);
});

test('each check refuses what it is for, or says that it cannot answer', async t => {
  const { repo, base, ask } = world(t);
  const plain = { [`${BACKLOG}plain.md`]: 'x\n' };
  const bad = async (changes, message) => (await ask(changes, { message })).bad;
  assert.deepEqual(await bad({ [`${BACKLOG}long.md`]: 'line\n' }), { 'doc-cut': 'refuse' });
  assert.deepEqual(await bad({ [`${BACKLOG}long.md`]: 'line\n' }, 'x [doc:cut] asked for'), {});
  assert.deepEqual(await bad(plain, 'x [build:app]'), { 'dispatch-tags': 'cannot-run' });
  assert.deepEqual(await bad({ ...plain, [`${PLANS}edge.md`]: 'x\n' }), { 'fleet-roll': 'refuse' });
  assert.deepEqual(await bad({ ...plain, [`${PLANS}edge.md`]: 'x\n' }, 'x [edge:roll] asked for'), {});
  assert.deepEqual(await bad({ ...plain, [`${PLANS}style.md`]: 'x\n' }), { 'rust-style': 'cannot-run' });
  assert.deepEqual(await bad({ [`${BACKLOG}compose.md`]: '1 refused' }), { 'epr-meta-compose': 'refuse' });
  // On its own error the gate lets a push through, even after it counted.
  assert.deepEqual(await bad({ [`${BACKLOG}broken.md`]: 'x' }), { 'epr-meta-compose': 'cannot-run' });
  // One file the native evaluator did not answer for, among others it did.
  assert.deepEqual(await bad({ [`${BACKLOG}unanswered.md`]: 'x', ...plain }), { 'epr-meta-compose': 'cannot-run' });
  assert.deepEqual(await bad({ [`${BACKLOG}uncounted.md`]: 'x' }), { 'epr-meta-compose': 'cannot-run' });
  // Git calls a document that only moved a rename, and the rule for a new spec would pass it.
  assert.deepEqual(await bad({ [`${BACKLOG}plain.md`]: null, [`${SPECS}moved.md`]: 'plain\n' }), { 'epr-meta-compose': 'refuse' });
  const beside = await runChecks({ root: repo.dir, predecessor: repo.commit(base, plain), candidate: repo.commit(base, { [`${SPECS}new.md`]: 'x' }), reviewedForTests });
  assert.deepEqual([beside.ok, beside.rows.find(row => row.check === 'fast-forward').status], [false, 'refuse']);
});

test('a guard that did not decide is no pass', () => {
  assert.equal(fromGuard(null).status, 'pass');
  assert.equal(fromGuard([{ level: 'ok', why: '' }]).status, 'pass');
  assert.deepEqual(fromGuard([{ level: 'ok', why: '' }, { level: 'WARN', why: 'unread' }]), { status: 'cannot-run', cause: 'unread' });
  assert.deepEqual(fromGuard([{ level: 'WARN', why: 'unread' }, { level: 'REFUSED', why: 'cut' }]), { status: 'refuse', cause: 'cut' });
});

/** Every literal a pattern of plain text, `|`, groups, `^` and `$` can match, with the two anchors as \x02 and \x03. */
function literals(pattern) {
  let at = 0;
  const alternatives = () => {
    const all = [];
    let now = [''];
    for (; at < pattern.length && pattern[at] !== ')'; at++) {
      const c = pattern[at];
      if (c === '|') { all.push(...now); now = ['']; continue; }
      let next = [{ '^': '\x02', $: '\x03' }[c] ?? c];
      if (c === '(') { at++; next = alternatives(); } else if (c === '\\') next = [pattern[++at]];
      else if ('*+?[{.'.includes(c)) throw new Error(`the pattern is not plain: ${pattern}`);
      now = now.flatMap(head => next.map(tail => head + tail));
    }
    return [...all, ...now];
  };
  return alternatives();
}

/**
 * Paths a landing may change that hold `literal`. An allowed path is an area, then at most one name and
 * a slash, a name and `.md`; every character of a name is as good as `x`. So it is enough to lay the
 * literal over the start and the area at each place, and after the shortest text of each kind, and to
 * end it in each way a name can end.
 */
function allowedWith(literal) {
  const found = new Set();
  for (const area of ALLOWED_AREAS) {
    const start = `\x02${area}`;
    const heads = Array.from(start, (_, i) => start.slice(0, i)).concat(['', 'x', 'x/', 'x/x', 'x.', 'x.m', 'x/x.', 'x/x.m'].map(name => start + name));
    for (const head of heads) for (const tail of ['', 'd', 'md', '.md', 'x.md', '/x.md', 'x/x.md']) {
      // Where the literal ends inside the area, the area goes on.
      const joined = head + literal;
      const whole = start.startsWith(joined) ? start + tail : joined + tail.replace(/$/, literal.endsWith('\x03') ? '' : '\x03');
      const path = /^\x02([^\x02\x03]*)\x03?$/.exec(whole)?.[1];
      if (path !== undefined && judgePath(path) === null) found.add(path);
    }
  }
  return [...found];
}

test('no document a landing may change selects a check that is left out for its paths', () => {
  for (const [check, pattern] of Object.entries(NEVER)) {
    for (const literal of literals(pattern)) {
      assert.match(literal.replace(/[\x02\x03]/g, ''), new RegExp(pattern), `${check}: the expansion is not the pattern's`);
      assert.deepEqual(allowedWith(literal), [], `${check}: ${JSON.stringify(literal)}`);
    }
  }
  // And it would find one: patterns that do select an allowed document, each in another way.
  for (const pattern of ['plan', '^genesis/', 'superpowers/specs/', String.raw`\.md$`, 'd$', 'docs/superpowers/plans/2026', '(^|/)README', 'cs/x/', 'nope|(q|backlog/(a|b))', 'genesis/data/timeline/backlog/x\\.md$']) {
    assert.ok(literals(pattern).flatMap(allowedWith).some(path => new RegExp(pattern).test(path)), pattern);
  }
  assert.throws(() => literals('a.*b'), /not plain/);
});

/** What the entry file loads after it compared: the programs it names, and further ones that those import. */
function loadedPrograms() {
  const held = ownPrograms();
  const imports = name => [...held[`genesis/orchestrator/${name}`].matchAll(/(?:^(?:import|export)\b[^;'"]*?\bfrom|^import|\bimport\()\s*['"]([^'"]+)['"]/gm)].map(match => match[1]);
  const seen = new Set();
  const walk = name => {
    if (seen.has(name)) return;
    seen.add(name);
    assert.ok(held[`genesis/orchestrator/${name}`], `${name} is loaded and not compared`);
    for (const from of imports(name)) if (from.startsWith('.')) walk(normalize(join(dirname(name), from)));
  };
  const own = held['genesis/orchestrator/landing-checks.mjs'];
  const named = [.../\[([^\]]*)\]\.map\(name => import\(name\)\)/.exec(own)[1].matchAll(/'\.\/([^']+)'/g)].map(match => match[1]);
  named.forEach(walk);
  return { named, further: [...seen].filter(name => !named.includes(name)), before: imports('landing-checks.mjs') };
}

test('every program this loads is one it compares first', () => {
  const { named, further, before } = loadedPrograms();
  assert.deepEqual(before.filter(from => !from.startsWith('node:')), [], 'the entry file loads something before it compares');
  assert.equal(named.length, 4);
  assert.ok(further.length, 'the walk goes past the first step');
});

test('a program that is not the predecessor\'s stops the answer before it is loaded', async t => {
  const { dir, repo, base, ask, cli } = world(t);
  const plain = { [`${BACKLOG}plain.md`]: 'x\n' };
  const { named: [named], further: [further] } = loadedPrograms();
  const stops = (from, name) => assert.rejects(ask(plain, { from }), error => error.message.startsWith(`${name} here is not the predecessor's`));
  const other = repo.commit(base, { [`genesis/orchestrator/${further}`]: 'other\n' });
  await stops(other, further);
  await stops(repo.commit(base, { [`genesis/orchestrator/${named}`]: null }), named);
  // Nothing loaded today comes from `scripts/`. The walk above trusts that those are compared too.
  const script = Object.keys(ownPrograms()).find(path => path.startsWith('genesis/orchestrator/scripts/'));
  await stops(repo.commit(base, { [script]: null }), script.slice('genesis/orchestrator/'.length));
  const answer = cli(other, repo.commit(other, plain));
  assert.deepEqual([answer.status, answer.ok], [2, false]);
  assert.match(answer.error, /not the predecessor's/);
  // A copy of the programs, one of which leaves a mark as soon as it is loaded.
  const mark = join(dir, 'ran');
  const changed = { ...ownPrograms() };
  changed[`genesis/orchestrator/${named}`] += `\nimport { writeFileSync as leave } from 'node:fs';\nleave(${JSON.stringify(mark)}, '');\n`;
  for (const [path, text] of Object.entries(changed)) {
    mkdirSync(dirname(join(dir, 'copy', path)), { recursive: true });
    writeFileSync(join(dir, 'copy', path), text);
  }
  const run = predecessor => spawnSync(process.execPath, [join(dir, 'copy/genesis/orchestrator/landing-checks.mjs'), '--root', repo.dir, predecessor, repo.commit(predecessor, plain)], { encoding: 'utf8' });
  assert.ok(JSON.parse(run(base).stdout).error.startsWith(`${named} here is not the predecessor's`));
  assert.equal(existsSync(mark), false, 'it was loaded before it was compared');
  run(repo.commit(base, changed));
  assert.equal(existsSync(mark), true, 'with the predecessor\'s own programs it is loaded');
});

test('no switch of the caller, no attributes and no remote-tracking ref changes an answer', async t => {
  // The predecessor's own attributes hide every document from a diff too.
  const { dir, repo, base, ask } = world(t, { '.gitattributes': '*.md -diff\n' });
  const cut = { [`${BACKLOG}long.md`]: 'line\n' };
  repo.run(['update-ref', 'refs/remotes/origin/dev', repo.commit(base, cut)]);
  const env = { GATE_PUSH_REFS: '', GATE_PUSH_TARGETS: 'refs/heads/self/x', GIT_DIR: '/nowhere', EPR_META_ACK: '1', XDG_CONFIG_HOME: join(dir, 'xdg') };
  assert.deepEqual((await ask(cut, { env })).bad, { 'doc-cut': 'refuse' });
  assert.deepEqual((await ask({ [`${BACKLOG}plain.md`]: 'x\n' }, { env })).bad, {});
  for (const [where, file] of [['checkout', '.gitattributes'], ['repository', '.git/info/attributes'], ['person', join(dir, 'xdg/git/attributes')]]) {
    const path = isAbsolute(file) ? file : join(repo.dir, file);
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, '*.md -diff\n');
    assert.deepEqual((await ask(cut, { env })).bad, { 'doc-cut': 'refuse' }, where);
    rmSync(path);
  }
});

test('a predecessor whose hook nobody read here gets no pass, and a comment changes nothing', async t => {
  const { repo, base, ask, cli } = world(t);
  const plain = { [`${BACKLOG}plain.md`]: 'x\n' };
  const edited = text => repo.commit(base, { [HOOK_PATH]: text });
  assert.deepEqual((await ask(plain, { from: edited(`${HOOK}exit 1\n`) })).bad, { [`unreviewed:${HOOK_PATH}`]: 'cannot-run' });
  assert.deepEqual((await ask(plain, { from: edited(null) })).bad, { [`unreviewed:${HOOK_PATH}`]: 'cannot-run' }, 'a hook that is gone');
  assert.deepEqual((await ask(plain, { from: edited(`\n# a comment\n${HOOK}`) })).bad, {});
  // The command line takes only the reviewed texts, and this stand-in is none of them.
  const answer = cli(base, repo.commit(base, plain));
  assert.equal(answer.status, 3);
  assert.ok(answer.rows.some(row => row.check === `unreviewed:${HOOK_PATH}`));
});

test('the repository\'s own hook: what was read is held to the tables, and a change is only reported', async t => {
  // A file that is gone is null here, and is left out of the commit below.
  const live = Object.fromEntries(Object.keys(REVIEWED).map(path => [path, existsSync(join(TOP, path)) ? readFileSync(join(TOP, path), 'utf8') : null]));
  const unread = Object.keys(REVIEWED).filter(path => live[path] === null || reviewedDigest(path, live[path]) !== REVIEWED[path]);
  // The whole tool on these texts: it passes a document only when all of them were read.
  const { repo, base, cli } = world(t, live);
  const answer = cli(base, repo.commit(base, { [`${BACKLOG}plain.md`]: 'x\n' }));
  assert.deepEqual([answer.status, answer.ok], unread.length ? [3, false] : [0, true], JSON.stringify(answer));
  if (unread.length) {
    t.diagnostic(`${unread.join(' and ')} changed or went away since landing-checks.mjs was written from it. It refuses every landing until its tables and REVIEWED are brought up to date. Your push is not affected`);
    return;
  }
  const hook = live[HOOK_PATH];
  const legs = /^GATE_READING_LEGS=\$'(.*)'$/m.exec(hook)[1].split(String.raw`\n`).map(leg => leg.split(String.raw`\t`)[0]);
  const red = [...hook.matchAll(/^\s*leg_red ([a-z][\w-]*)/gm)].map(match => match[1]);
  assert.deepEqual([...new Set([...legs, ...red])].filter(leg => !CHECKS[leg] && !NEVER[leg] && !NOT_ASKED[leg]), [], 'a check of the push that no table names');
  // The hook's own patterns, whole. The checks of the preflight and the receipt script select in code.
  const inCode = ['station-check', 't2-receipt', 'cargo-deny', 'cargo-lock', 'read-sets'];
  for (const [check, pattern] of Object.entries(NEVER)) if (!inCode.includes(check)) assert.ok([`'${pattern}'`, `"${pattern}"`].some(quoted => hook.includes(quoted)), check);
  for (const [, pattern] of live['genesis/orchestrator/scripts/t2-receipt.sh'].matchAll(/^(?:DATAPLANE|SERVING)_RE='(.*)'$/gm)) {
    for (const literal of literals(pattern)) assert.match(literal.replace(/[\x02\x03]/g, ''), new RegExp(NEVER['t2-receipt']));
  }
});
