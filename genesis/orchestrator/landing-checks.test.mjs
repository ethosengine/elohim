// The tool is tested against a small stand-in hook with its own digest. The repository's own hook is
// only read by the last test, which reports a change nobody has read here and passes: an edit to the
// hook, or its removal, must not turn an ordinary push red for a tool that nothing calls. The tool refuses every pair
// until someone reads that change and brings the tables and REVIEWED in landing-checks.mjs up to date.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { dirname, isAbsolute, join, normalize } from 'node:path';
import { test } from 'node:test';
import { CHECKS, DEV_ROWS, LANE_PROGRAMS, NEVER, NOT_ASKED, READ_WHEN_LOADED, REVIEWED, awayRow, fromGuard, landingAnswer, reviewedDigest, runChecks } from './landing-checks.mjs';
import { ownPrograms, scratchDir, scratchRepo, sharedRepo, smallGate } from './landing-fixture.mjs';
import { ALLOWED_AREAS, judgePath } from './landing-judge.mjs';

const HERE = import.meta.dirname;
const TOP = join(HERE, '../..');
const [BACKLOG] = ALLOWED_AREAS;
// Allowed documents in two directories of their own, so that a stand-in can have a rule or a gate for them.
const [PLANS, SPECS] = [`${BACKLOG}plans/`, `${BACKLOG}specs/`];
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
said = subprocess.run(['git', 'check-attr', 'elsewhere', '--', '${BACKLOG}long.md'], capture_output=True, text=True, check=True).stdout
if not said.endswith(': elsewhere: unspecified\\n'): sys.exit('attributes of somebody else reach the checks: ' + said)
if bare: sys.exit('a new spec without its header: ' + ' '.join(bare))
if '--count-native' in sys.argv and not os.path.exists('${BACKLOG}uncounted.md'):
    print(f"native evaluator answered for {len(changed) - os.path.exists('${BACKLOG}unanswered.md')} of {len(changed)} changed files")
if os.path.exists('${BACKLOG}broken.md'): sys.stderr.write('internal error after the count')
`;

const predecessor = sharedRepo(repo => repo.commit(null, { ...ownPrograms(), ...Object.fromEntries(RULES.map(rule => [rule, 'rule\n'])),
  [HOOK_PATH]: HOOK, 'genesis/orchestrator/scripts/t2-receipt.sh': 'true\n', '.claude/scripts/epr-meta-git-gate.py': COMPOSE, 'doorway/lib.rs': 'x',
  'elohim/holochain/build-manifest.json': JSON.stringify({ pipeline: 'elohim-edge', jenkinsPath: 'e', steps: { 'build-edge-image': { inputs: { sources: [`${PLANS}edge.md`] }, depends: [] } } }),
  [`${BACKLOG}long.md`]: 'line\n'.repeat(400), [`${BACKLOG}plain.md`]: 'x y\n' }));

/** A text for `long.md` with half of its bytes and most of its letters in one line: a cut to doc-cut, and none to the judge. */
const FEWER = 'line'.repeat(250);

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
  const answer = await ask({ [`${BACKLOG}plain.md`]: 'more\n', [`${SPECS}new.md`]: '---\nx\n' });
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
  assert.deepEqual(answer.rows, [{ check: 'documents-only', status: 'refuse', cause: '".claude/scripts/epr-meta-git-gate.py": not one of the documents a landing may change this way' }]);
  assert.equal(existsSync(mark), false);
  assert.equal(cli(base, repo.commit(base, changes)).status, 3);
});

test('a program in the tree being judged is not taken for git by a relative PATH', async t => {
  const { dir, repo, base } = world(t);
  const ran = join(dir, 'ran');
  mkdirSync(join(repo.dir, 'tools'), { recursive: true });
  writeFileSync(join(repo.dir, 'tools/git'), `#!/bin/sh\n: > '${ran}'\nexit 1\n`, { mode: 0o755 });
  const r = spawnSync(process.execPath, [join(HERE, 'landing-checks.mjs'), '--root', repo.dir, base, repo.commit(base, { [`${BACKLOG}plain.md`]: 'x\n' })],
    { encoding: 'utf8', env: { ...process.env, PATH: `tools:.:${process.env.PATH}` } });
  // It gets as far as the hook's text, which is not the reviewed one here.
  assert.deepEqual([JSON.parse(r.stdout).rows?.[0].status, existsSync(ran)], ['pass', false], r.stdout);
  // With no other entry nothing is left of PATH, and an empty one names the repository itself.
  writeFileSync(join(repo.dir, 'git'), `#!/bin/sh\n: > '${ran}'\nexit 1\n`, { mode: 0o755 });
  const none = spawnSync(process.execPath, [join(HERE, 'landing-checks.mjs'), '--root', repo.dir, base, base], { encoding: 'utf8', env: { ...process.env, PATH: 'tools' } });
  assert.deepEqual([none.status === 0, existsSync(ran)], [false, false], none.stdout);
});

test('each check refuses what it is for, or says that it cannot answer', async t => {
  const { repo, base, ask } = world(t);
  const plain = { [`${BACKLOG}plain.md`]: 'x\n' };
  const bad = async (changes, message) => (await ask(changes, { message })).bad;
  assert.deepEqual(await bad({ [`${BACKLOG}long.md`]: FEWER }), { 'doc-cut': 'refuse' });
  assert.deepEqual(await bad({ [`${BACKLOG}long.md`]: FEWER }, 'x [doc:cut] asked for'), {});
  // The judge refuses a document that is emptied or is no text, and no tag lifts that.
  for (const text of ['', 'line\n', 'x\0\n']) assert.deepEqual(await bad({ [`${BACKLOG}long.md`]: text }, 'docs: tidy [doc:cut]'), { 'documents-only': 'refuse' });
  assert.deepEqual(await bad(plain, 'x [build:app]'), { 'dispatch-tags': 'cannot-run' });
  // Words that CI acts on today, one that it may know tomorrow, and one that is broken over two lines.
  for (const word of ['build:app', 'BUILD:edge', 'conductor:iroh', 'run:verify', 'edge:validate-only', 'edge:roll', 'deploy-only', 'reseed', 'skip ci', 'owed:let-go',
    'conductor-roll', 'storage-roll', 'app:channel-create', 'compute-worker:build', 'dna:migrate', 'adam-authority:probe', 'not known yet', 'conductor:\niroh', '\u017fkip ci', 'a\u001b[31m\u202e']) {
    assert.equal((await bad(plain, `x\n\n[doc:cut] [${word}]`))['dispatch-tags'], 'cannot-run', word); // Some fail the fleet's own check too.
  }
  assert.deepEqual(await bad(plain, 'docs: row [1], a list[], and [doc:cut] or [DOC:CUT]'), {});
  assert.deepEqual(await bad({ ...plain, [`${PLANS}edge.md`]: 'x\n' }), { 'fleet-roll': 'refuse' });
  // The word that lets a push roll the fleet does not let a landing do so.
  assert.deepEqual(await bad({ ...plain, [`${PLANS}edge.md`]: 'x\n' }, 'x [edge:roll] asked for'), { 'dispatch-tags': 'cannot-run' });
  assert.deepEqual(await bad({ ...plain, [`${PLANS}style.md`]: 'x\n' }), { 'rust-style': 'cannot-run' });
  assert.deepEqual(await bad({ [`${BACKLOG}compose.md`]: '1 refused' }), { 'epr-meta-compose': 'refuse' });
  // On its own error the gate lets a push through, even after it counted.
  assert.deepEqual(await bad({ [`${BACKLOG}broken.md`]: 'x' }), { 'epr-meta-compose': 'cannot-run' });
  // One file the native evaluator did not answer for, among others it did.
  assert.deepEqual(await bad({ [`${BACKLOG}unanswered.md`]: 'x', ...plain }), { 'epr-meta-compose': 'cannot-run' });
  assert.deepEqual(await bad({ [`${BACKLOG}uncounted.md`]: 'x' }), { 'epr-meta-compose': 'cannot-run' });
  // What the judge refuses is refused here too: a document that moves, one that goes, too many and too much.
  for (const changes of [{ [`${BACKLOG}plain.md`]: null, [`${SPECS}moved.md`]: 'x y\n' }, { [`${BACKLOG}long.md`]: null }, { 'genesis/docs/superpowers/plans/x.md': 'x' },
    Object.fromEntries(Array.from('abcdef', name => [`${BACKLOG}${name}.md`, 'x'])), { [`${BACKLOG}plain.md`]: 'x'.repeat(70_000) }]) {
    assert.deepEqual(await bad(changes), { 'documents-only': 'refuse' });
  }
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
  for (const pattern of ['plan', '^genesis/', 'timeline/backlog/', String.raw`\.md$`, 'd$', 'data/timeline/backlog/2026', '(^|/)README', 'og/x/', 'nope|(q|backlog/(a|b))', 'genesis/data/timeline/backlog/x\\.md$']) {
    assert.ok(literals(pattern).flatMap(allowedWith).some(path => new RegExp(pattern).test(path)), pattern);
  }
  assert.throws(() => literals('a.*b'), /not plain/);
});

/** What the entry file loads after it compared: the programs it names, and further ones that those import. */
function loadedPrograms() {
  const held = ownPrograms();
  const imports = name => [...held[`genesis/orchestrator/${name}`].replace(/\/\*\* @type .*\*\//g, '').matchAll(/(?:^(?:import|export)\b[^;'"]*?\bfrom|^import|\bimport\()\s*['"]([^'"]+)['"]/gm)].map(match => match[1]);
  const seen = new Set();
  const walk = name => {
    if (seen.has(name)) return;
    seen.add(name);
    assert.ok(held[`genesis/orchestrator/${name}`], `${name} is loaded and not compared`);
    for (const from of imports(name)) if (from.startsWith('.')) walk(normalize(join(dirname(name), from)));
  };
  const own = held['genesis/orchestrator/landing-checks.mjs'];
  const lists = [...own.matchAll(/\[([^\]]*)\]\.map\(name => import\(name\)\)/g)].map(list => [...list[1].matchAll(/'\.\/([^']+)'/g)].map(match => match[1]));
  assert.deepEqual(lists.map(list => list.length), [4, 5], 'the checks and the gates each name what they load');
  const named = [...new Set(lists.flat())];
  named.forEach(walk);
  return { named, further: [...seen].filter(name => !named.includes(name)), before: imports('landing-checks.mjs') };
}

test('every program this loads is one it compares first', () => {
  const { named, further, before } = loadedPrograms();
  assert.deepEqual(before.filter(from => !from.startsWith('node:')), [], 'the entry file loads something before it compares');
  assert.ok(further.length, 'the walk goes past the first step');
});

test('every file that the gate programs read when they are loaded is compared too', () => {
  const { named } = loadedPrograms();
  const r = spawnSync(process.execPath, ['--input-type=module', '-e', `
    import fs from 'node:fs';
    import { syncBuiltinESMExports } from 'node:module';
    const { readFileSync } = fs, read = new Set();
    fs.readFileSync = (path, ...rest) => { read.add(path instanceof URL ? path.pathname : String(path)); return readFileSync(path, ...rest); };
    syncBuiltinESMExports();
    await Promise.all(${JSON.stringify(named)}.map(name => import(${JSON.stringify(`${HERE}/`)} + name)));
    process.stdout.write(JSON.stringify([...read]));`, '/program'], { encoding: 'utf8' });
  assert.equal(r.status, 0, r.stderr);
  const read = JSON.parse(r.stdout).filter(path => path.startsWith(`${TOP}/`) && !path.endsWith('.mjs') && !path.includes('/node_modules/'));
  assert.deepEqual(read.map(path => path.slice(TOP.length + 1)).sort(), [...READ_WHEN_LOADED].sort());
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
  const cut = { [`${BACKLOG}long.md`]: FEWER };
  repo.run(['update-ref', 'refs/remotes/origin/dev', repo.commit(base, cut)]);
  const env = { GATE_PUSH_REFS: '', GATE_PUSH_TARGETS: 'refs/heads/self/x', GIT_DIR: '/nowhere', EPR_META_ACK: '1', XDG_CONFIG_HOME: join(dir, 'xdg') };
  assert.deepEqual((await ask(cut, { env })).bad, { 'doc-cut': 'refuse' });
  assert.deepEqual((await ask({ [`${BACKLOG}plain.md`]: 'x\n' }, { env })).bad, {});
  for (const [where, file] of [['checkout', '.gitattributes'], ['repository', '.git/info/attributes'], ['person', join(dir, 'xdg/git/attributes')]]) {
    const path = isAbsolute(file) ? file : join(repo.dir, file);
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, '*.md -diff elsewhere\n');
    assert.deepEqual((await ask(cut, { env })).bad, { 'doc-cut': 'refuse' }, where);
    rmSync(path);
  }
});

test('a comment or an empty line that cuts a command in two changes the digest', () => {
  for (const [path, mark] of [[HOOK_PATH, '#'], ['x.mjs', '//']]) {
    const digest = (...lines) => reviewedDigest(path, lines.join('\n'));
    const whole = digest('echo one \\', '  two');
    for (const cut of ['', `${mark} two is gone`]) assert.notEqual(digest('echo one \\', cut, '  two'), whole, cut);
    assert.equal(digest(`${mark} said`, 'echo one \\', '  two', '', `  ${mark} said`), whole);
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

// The gates. brit and ark are stand-ins here, because the suite's view has neither. This brit has the one
// habit of the real one that matters: inside a repository it sees only the manifests that Git tracks.
const BRIT = `#!${process.execPath}
const { execFileSync, spawnSync } = require('node:child_process');
const fs = require('node:fs'), path = require('node:path');
const argv = process.argv.slice(2), given = name => argv[argv.indexOf(name) + 1];
fs.appendFileSync(path.join(__dirname, 'asked'), argv.slice(0, 2).join(' ') + '\\n');
if (fs.existsSync(path.join(__dirname, 'fail'))) { console.error('no graph today'); process.exit(1); }
if (argv[1] === 'fingerprint') {
  console.log(JSON.stringify({ fingerprints: [{ step: given('--step'), fingerprint: 'f' }] }));
  process.exit(0);
}
const repo = given('--repo'), files = given('--files').split(',');
const tracked = spawnSync('git', ['ls-files', '-z'], { cwd: repo, encoding: 'utf8' });
const all = tracked.status === 0 ? tracked.stdout.split('\\0') : fs.readdirSync(repo, { recursive: true });
const steps = all.filter(file => path.basename(file) === 'build-manifest.json').flatMap(file => {
  const { pipeline, steps } = JSON.parse(fs.readFileSync(path.join(repo, file)));
  return Object.entries(steps ?? {}).map(([name, step]) => ({ name: pipeline + ':' + name, ...step }));
});
const direct = steps.filter(step => step.inputs?.sources?.some(source => files.includes(source))).map(step => step.name);
console.log(JSON.stringify({ affected: steps.map(step => ({ qualified_name: step.name, affected_by: [
  ...files.filter(file => step.inputs?.sources?.includes(file)).map(path => ({ kind: 'changedFile', path })),
  ...(step.depends ?? []).filter(name => direct.includes(name)).map(upstream => ({ kind: 'upstreamNode', upstream })),
] })).filter(step => step.affected_by.length) }));
`;
const ARK = `#!${process.execPath}
const fs = require('node:fs'), path = require('node:path');
const argv = process.argv.slice(2), given = name => argv[argv.indexOf(name) + 1];
if (fs.existsSync(path.join(__dirname, 'no-ark'))) { console.error('no store today'); process.exit(1); }
const id = text => require('node:crypto').createHash('sha256').update(text).digest('hex');
if (argv[1] === 'source-root') {
  const at = given('--checkout'), files = JSON.parse(fs.readFileSync(given('--files')));
  const root = 'tree-' + id(files.map(file => file + id(fs.readFileSync(path.join(at, file)))).join());
  console.log(JSON.stringify({ projected: root, captured: root }));
} else {
  const root = given('--root'), { method, child } = JSON.parse(fs.readFileSync(given('--request')));
  console.log(JSON.stringify({ derivation: { method: 'method-' + id(JSON.stringify([method, child])), input: root }, spec: { input: { root } } }));
}
`;
/** Without the file `no-rust` there is a Rust. With it there is one only for a caller that says where: an absolute RUSTUP_HOME. */
const RUSTC = `#!/bin/sh
[ ! -e "\${0%/*}/silent-rust" ] || exit 0
[ ! -e "\${0%/*}/no-rust" ] || [ -n "$RUSTUP_HOME" ] || exit 1
echo 'rustc 1.0.0'
`;
const OTHER = 'crates/other/build-manifest.json';
const SMALL = `${BACKLOG}small-gate.md`;
const NO_TASK = 'no method and input: this gate does not run as a native source-view Task, and nothing else signs them';
const step = (sources, more) => ({ inputs: { sources, buildProcess: [] }, depends: [], ...more });
const gate = (dir, more) => ({ dir, run: { kind: 'root-just', recipe: '_gate' }, ...more });
/** One gate with a pair, and gates of every kind that has none. */
const GATES = { ...smallGate({ selectedBy: SMALL }), [SMALL]: 'small\n', [OTHER]: JSON.stringify({
  pipeline: 'other',
  steps: { corpus: step([`${PLANS}live.md`]), crate: step([`${PLANS}crate.md`]), after: step([], { depends: ['other:crate'] }), pin: step([`${PLANS}pin.md`]) },
  gate: { projects: { 'eprfs-live-corpus': gate('.', { steps: ['corpus'] }), crate: gate('crates/other', { steps: ['crate'] }), after: gate('crates/after', { steps: ['after'] }),
    pin: { dir: 'pin', run: { kind: 'attested' }, steps: ['pin'] } } },
}) };

const TRIAL = 'refs/trial/one';

/** `gates(changes)` returns what `--gates` answers for one more commit on `base`, in a world with GATES. */
function gatesWorld(t, extra) {
  const it = world(t, { ...GATES, ...extra });
  const bin = join(it.dir, 'bin');
  mkdirSync(bin);
  for (const [name, text] of [['brit', BRIT], ['ark', ARK], ['rustc', RUSTC]]) writeFileSync(join(bin, name), text, { mode: 0o755 });
  const env = { ...process.env, TMPDIR: join(it.dir, 'tmp'), PATH: `${bin}:${process.env.PATH}`, ARK_BIN: join(bin, 'ark'), RUSTUP_HOME: '' };
  const answerFor = async (candidate, { from = it.base, env: more } = {}) => {
    const { ok, answer } = await landingAnswer({ root: it.repo.dir, predecessor: from, candidate, ref: TRIAL, reviewedForTests, env: { ...env, ...more } });
    assert.deepEqual(readdirSync(join(it.dir, 'tmp')), [], 'nothing is left behind');
    assert.deepEqual(Object.keys(answer), ['answer', 'predecessor', 'candidate', 'mayLand', 'why', 'checks', 'gates']);
    assert.equal(ok, answer.checks.every(row => row.status === 'pass'));
    for (const row of answer.checks) assert.deepEqual(Object.keys(row), ['name', 'status', 'detail']);
    for (const row of answer.gates) assert.ok(['project closure method input', 'project unavailable'].includes(Object.keys(row).join(' ')), JSON.stringify(row));
    return answer;
  };
  const gates = async (changes, options = {}) => (await answerFor(it.repo.commit(options.from ?? it.base, changes), options)).gates;
  const britAsked = () => (existsSync(join(bin, 'asked')) ? readFileSync(join(bin, 'asked'), 'utf8').trim().split('\n') : []);
  return { ...it, bin, env, answerFor, gates, britAsked };
}
const names = gates => gates.map(gate => gate.project).sort();

test('--gates: the answer has the contract\'s form, with a pair for the gate that has one', async t => {
  const { repo, base, answerFor } = gatesWorld(t);
  const candidate = repo.commit(base, { [SMALL]: 'more\n' });
  const answer = await answerFor(candidate);
  assert.deepEqual([answer.answer, answer.predecessor, answer.candidate, answer.mayLand, answer.why], ['landing-checks@1', base, candidate, true, []]);
  assert.deepEqual(answer.checks.map(row => row.name), ['documents-only', ...Object.keys(CHECKS)]);
  const [{ project, closure, method, input }] = answer.gates;
  assert.deepEqual([answer.gates.length, project], [1, 'orchestrator']);
  assert.match(closure, /^[0-9a-f]{64}$/);
  assert.match(method, /^method-/);
  assert.match(input, /^tree-/);
  // The pair is the candidate's: its method names the commit. Another commit on the same files has another one.
  const [again] = (await answerFor(repo.commit(base, { [SMALL]: 'other\n' }))).gates;
  assert.deepEqual([again.closure, again.input], [closure, input]);
  assert.notEqual(again.method, method);
});

test('--gates: a pair that may not land has one row and no gates, and no selector is asked', async t => {
  const { repo, base, answerFor, britAsked } = gatesWorld(t);
  const answer = await answerFor(repo.commit(base, { [SMALL]: 'more\n', 'doorway/lib.rs': 'y' }));
  const why = '"doorway/lib.rs": not one of the documents a landing may change this way';
  assert.deepEqual([answer.mayLand, answer.why, answer.gates], [false, [why], []]);
  assert.deepEqual(answer.checks, [{ name: 'documents-only', status: 'refuse', detail: why }]);
  assert.deepEqual(britAsked(), []);
});

test('--gates: every gate that a push selects is named, and one without a pair says why', async t => {
  const { repo, base, bin, answerFor, gates } = gatesWorld(t);
  assert.deepEqual(await gates({ [`${BACKLOG}plain.md`]: 'x\n' }), [], 'a document that selects no gate');
  const all = await gates({ [`${PLANS}live.md`]: 'x\n', [`${PLANS}crate.md`]: 'x\n', [`${PLANS}pin.md`]: 'x\n' });
  const why = Object.fromEntries(all.map(gate => [gate.project, gate.unavailable]));
  assert.deepEqual(Object.keys(why).sort(), ['after', 'crate', 'eprfs-live-corpus', 'pin'], 'the gate one step downstream too');
  assert.deepEqual([why.crate, why.after], [NO_TASK, NO_TASK]);
  assert.match(why['eprfs-live-corpus'], /signed only for a granted carry/);
  assert.match(why.pin, /^an attested pin/);

  // A path that one commit changes and the next takes back is in no difference of the pair.
  const there = repo.commit(base, { [SMALL]: 'more\n' });
  const back = repo.commit(there, { [SMALL]: 'small\n', [`${BACKLOG}plain.md`]: 'x\n' });
  assert.deepEqual(names((await answerFor(back)).gates), ['orchestrator']);
  // A check that says no does not shorten the list.
  const cut = await answerFor(repo.commit(base, { [SMALL]: 'more\n', [`${BACKLOG}long.md`]: FEWER }));
  assert.deepEqual([cut.mayLand, cut.checks.find(row => row.name === 'doc-cut').status, names(cut.gates)], [true, 'refuse', ['orchestrator']]);

  writeFileSync(join(bin, 'no-ark'), '');
  const [broken] = await gates({ [SMALL]: 'more\n' });
  assert.deepEqual([broken.project, /no store today/.test(broken.unavailable)], ['orchestrator', true]);
  const [none] = await gates({ [SMALL]: 'more\n' }, { env: { ARK_BIN: join(bin, 'nowhere') } });
  assert.match(none.unavailable, /ARK_BIN .* is not executable/);
});

test('--gates: a gate whose pair breaks on the way is named all the same', async t => {
  const { gates } = gatesWorld(t, { 'genesis/orchestrator/suite-reads.json': 'not a list' });
  const [gate] = await gates({ [SMALL]: 'more\n' });
  assert.equal(gate.project, 'orchestrator');
  assert.match(gate.unavailable, /not a list|JSON/);
});

test('--gates: a selector that fails or cannot be sure is no answer', async t => {
  const { repo, base, bin, gates } = gatesWorld(t);
  const changes = { [SMALL]: 'more\n' };
  writeFileSync(join(bin, 'fail'), '');
  await assert.rejects(gates(changes), /which gates are needed cannot be said: .*no graph today/);
  rmSync(join(bin, 'fail'));
  // A manifest that nobody can read, or two that name one gate.
  await assert.rejects(gates(changes, { from: repo.commit(base, { [OTHER]: 'not a manifest' }) }), /JSON/);
  await assert.rejects(gates(changes, { from: repo.commit(base, { 'crates/twice/build-manifest.json': GATES[OTHER] }) }), /Duplicate gate project/);
  rmSync(join(bin, 'brit'));
  await assert.rejects(gates(changes, { env: { PATH: `${bin}:${dirname(process.execPath)}:/usr/bin:/bin`, HOME: '/nowhere' } }), /cannot be said: no brit/);
});

test('--gates: a submodule\'s own manifests take part, and a pin whose objects are not here is no answer', async t => {
  const { repo, base, gates } = gatesWorld(t);
  // Two paths of the real .gitmodules: an ordinary pin, and one with `update = none`.
  const [PIN, NONE] = ['elohim/brit', 'elohim/holochain-conductor'];
  const store = join(repo.dir, '.git/modules', PIN);
  mkdirSync(store, { recursive: true });
  const inner = { pipeline: 'inner', steps: { one: step([`${PLANS}inner.md`]) }, gate: { projects: { inner: gate('pin') } } };
  const oid = scratchRepo(store).commit(null, { 'build-manifest.json': JSON.stringify(inner) });
  const pinned = (path, at) => repo.commit(base, { [path]: { mode: '160000', oid: at } });
  const changes = { [`${PLANS}inner.md`]: 'x\n' };
  assert.deepEqual(names(await gates(changes, { from: pinned(PIN, oid) })), ['inner']);
  const gone = 'a'.repeat(40);
  await assert.rejects(gates(changes, { from: pinned(PIN, gone) }), /elohim\/brit at aaaaaaaaaaaa is in no object store here; run: git submodule update --init elohim\/brit/);
  // A pin that no clone ever fills has no manifest for a push either.
  assert.deepEqual(await gates(changes, { from: pinned(NONE, gone) }), []);
});

test('--gates: a gate that reads a pinned submodule has its pair too', async t => {
  const PIN = 'elohim/brit';
  const reads = JSON.parse(GATES['genesis/orchestrator/suite-reads.json']);
  reads.groups[0].files[0].reads = [PIN];
  const { repo, base, gates } = gatesWorld(t, { 'genesis/orchestrator/suite-reads.json': JSON.stringify(reads) });
  const store = join(repo.dir, '.git/modules', PIN);
  mkdirSync(store, { recursive: true });
  const inner = scratchRepo(store);
  const pairAt = async text => (await gates({ [SMALL]: 'more\n' }, { from: repo.commit(base, { [PIN]: { mode: '160000', oid: inner.commit(null, { 'lib.rs': text }) } }) }))[0];
  const [one, two] = [await pairAt('one'), await pairAt('two')];
  assert.deepEqual([one.project, one.unavailable, two.unavailable], ['orchestrator', undefined, undefined]);
  assert.notEqual(one.closure, two.closure, 'the pin is part of the closure');
});

test('--gates: what selection reads is the predecessor\'s', async t => {
  const { repo, base, gates } = gatesWorld(t);
  const changes = { [SMALL]: 'more\n' };
  // Read from this checkout when the gate programs are loaded. Another text there is another rule.
  for (const path of READ_WHEN_LOADED) {
    await assert.rejects(gates(changes, { from: repo.commit(base, { [path]: 'other\n' }) }), error => error.message.startsWith(`${path} here is not the predecessor's`), path);
  }
  // The checkout of `root` stands somewhere else, and says that this document selects nothing.
  mkdirSync(join(repo.dir, 'genesis/orchestrator'), { recursive: true });
  writeFileSync(join(repo.dir, 'genesis/orchestrator/build-manifest.json'), JSON.stringify({ pipeline: 'small', steps: {} }));
  assert.deepEqual(names(await gates(changes)), ['orchestrator']);
  const moved = repo.commit(base, { [OTHER]: GATES[OTHER].replace('crate.md', 'elsewhere.md') });
  assert.deepEqual([await gates({ [`${PLANS}crate.md`]: 'x\n' }, { from: moved }), names(await gates({ [`${PLANS}elsewhere.md`]: 'x\n' }, { from: moved }))], [[], ['after', 'crate']]);
});

test('--gates: those files are compared before any program is loaded, and again before the gates\' own', async t => {
  // A copy of this checkout's part, and a compose gate that writes `then` into one file of it while the checks run.
  const copy = join(scratchDir(t), 'copy');
  const texts = { ...ownPrograms(), ...Object.fromEntries(READ_WHEN_LOADED.map(path => [path, readFileSync(join(TOP, path), 'utf8')])) };
  for (const [path, text] of Object.entries(texts)) {
    mkdirSync(dirname(join(copy, path)), { recursive: true });
    writeFileSync(join(copy, path), text);
  }
  symlinkSync(join(TOP, 'node_modules'), join(copy, 'node_modules'));
  const run = (path, first, then, form = 'landingAnswer') => {
    const { dir, repo, base, env } = gatesWorld(t, { '.claude/scripts/epr-meta-git-gate.py': `open(${JSON.stringify(join(copy, path))}, 'w').write(${JSON.stringify(then)})\n${COMPOSE}` });
    writeFileSync(join(copy, path), first);
    const asked = { root: repo.dir, predecessor: base, candidate: repo.commit(base, { [`${PLANS}crate.md`]: 'x\n', [`${BACKLOG}plain.md`]: 'x\n' }), ref: TRIAL, reviewedForTests };
    writeFileSync(join(dir, 'run.mjs'), `import { ${form} } from ${JSON.stringify(join(copy, 'genesis/orchestrator/landing-checks.mjs'))};
console.log(JSON.stringify(await ${form}(${JSON.stringify(asked)}).catch(error => error.message)));`);
    const r = spawnSync(process.execPath, [join(dir, 'run.mjs')], { encoding: 'utf8', env });
    assert.equal(readFileSync(join(copy, path), 'utf8') === then, form === 'runChecks' || first === texts[path], 'the checks ran only when the files were right');
    writeFileSync(join(copy, path), texts[path]);
    return JSON.parse(r.stdout || JSON.stringify(r.stderr));
  };
  const ignore = texts['.ci-ignore'];
  assert.deepEqual(names(run('.ci-ignore', ignore, ignore).answer.gates), ['after', 'crate']);
  // With this text the document selects nothing. It is right again when the checks have run.
  const other = `${ignore}\n${PLANS}\n`;
  assert.match(JSON.stringify(run('.ci-ignore', other, ignore)), /^"\.ci-ignore here is not the predecessor's/, 'it took the list from before');
  assert.equal(run('.ci-ignore', other, `${ignore}\n`, 'runChecks').ok, true, 'the plain form does not use it');
  const inventory = 'genesis/orchestrator/gate-bootstrap-inventory.json';
  assert.match(JSON.stringify(run(inventory, texts[inventory], `${texts[inventory]}\n`)), /^"genesis\/orchestrator\/gate-bootstrap-inventory\.json here is not the predecessor's/);
});

test('--gates: a closure without a Rust version is no answer, and RUSTUP_HOME says where Rust is', async t => {
  const { repo, base, bin, gates } = gatesWorld(t);
  const changes = { [SMALL]: 'more\n' };
  const [{ closure }] = await gates(changes);
  writeFileSync(join(bin, 'no-rust'), '');
  const why = /^the closure of orchestrator cannot be said: no Rust version here\./;
  await assert.rejects(gates(changes), error => why.test(error.message));
  await assert.rejects(gates(changes, { env: { RUSTUP_HOME: 'genesis/rust' } }), error => why.test(error.message), 'a relative one could lie in the candidate');
  // One that ends well and says nothing is no version either.
  writeFileSync(join(bin, 'silent-rust'), '');
  await assert.rejects(gates(changes, { env: { RUSTUP_HOME: '/opt/rust' } }), error => why.test(error.message));
  rmSync(join(bin, 'silent-rust'));
  const r = spawnSync(process.execPath, [join(HERE, 'landing-checks.mjs'), '--root', repo.dir, '--ref', TRIAL, '--gates', base, repo.commit(base, changes)],
    { encoding: 'utf8', env: { ...process.env, PATH: `${bin}:${process.env.PATH}`, ARK_BIN: join(bin, 'ark'), RUSTUP_HOME: '' } });
  assert.deepEqual([r.status, why.test(JSON.parse(r.stdout).error)], [2, true]);
  const [found] = await gates(changes, { env: { RUSTUP_HOME: '/opt/rust' } });
  assert.deepEqual([found.closure, found.unavailable], [closure, undefined]);
  // A gate without a pair has no closure here, so it needs no Rust.
  assert.deepEqual(names(await gates({ [`${PLANS}crate.md`]: 'x\n' })), ['after', 'crate']);
});

test('--gates: a colon in the scratch directory\'s real path is no answer', async t => {
  const { dir, gates } = gatesWorld(t);
  mkdirSync(join(dir, 'a:b'));
  symlinkSync(join(dir, 'a:b'), join(dir, 'plain'));
  await assert.rejects(gates({ [`${PLANS}crate.md`]: 'x\n' }, { env: { TMPDIR: join(dir, 'plain') } }), /cannot be said: the scratch directory has a colon in its path: .*a:b$/);
  assert.deepEqual(readdirSync(join(dir, 'a:b')), []);
});

test('--gates: no switch of the caller and no repository above the scratch directory changes the list', async t => {
  const { dir, env, gates } = gatesWorld(t);
  const plain = await gates({ [`${PLANS}live.md`]: 'x\n', [SMALL]: 'more\n' });
  assert.deepEqual(names(plain), ['eprfs-live-corpus', 'orchestrator']);
  const switches = { GATE_ORACLE: 'path', GATE_TASK: 'off', GATE_SOURCE_VIEW: 'off', GATE_RECIPE_SELECT: 'on', GATE_INPUTS: 'x', GATE_CARGO_PACKAGES: 'p', GATE_CARGO_ENV: '{"A":"b"}', BRIT_BIN: '/nowhere', GIT_DIR: '/nowhere' };
  const kept = Object.keys(switches).filter(name => name in process.env).map(name => [name, process.env[name]]);
  Object.assign(process.env, switches);
  t.after(() => { for (const name of Object.keys(switches)) delete process.env[name]; Object.assign(process.env, Object.fromEntries(kept)); });
  const switched = await gates({ [`${PLANS}live.md`]: 'x\n', [SMALL]: 'more\n' }, { env: switches });
  // The commit is another one, and with it the method.
  assert.deepEqual(switched.map(({ method, ...rest }) => rest), plain.map(({ method, ...rest }) => rest));
  const crate = { [`${PLANS}crate.md`]: 'x\n' };
  const above = join(dir, 'above');
  mkdirSync(join(above, 'tmp'), { recursive: true });
  spawnSync('git', ['init', '-q', '--template=', above], { env: { PATH: env.PATH } });
  assert.deepEqual(names(await gates(crate, { env: { TMPDIR: join(above, 'tmp') } })), ['after', 'crate']);
});

test('--gates: by hand, no answer is exit 2, and the plain form knows nothing of it', async t => {
  const { repo, base, bin } = gatesWorld(t);
  const run = (...args) => {
    const r = spawnSync(process.execPath, [join(HERE, 'landing-checks.mjs'), '--root', repo.dir, ...args], { encoding: 'utf8', env: { ...process.env, PATH: `${bin}:${process.env.PATH}` } });
    return { status: r.status, out: JSON.parse(r.stdout) };
  };
  const [document, program] = [repo.commit(base, { [SMALL]: 'more\n' }), repo.commit(base, { 'doorway/lib.rs': 'y' })];
  const no = run('--ref', TRIAL, '--gates', base, program);
  assert.deepEqual([no.status, no.out.mayLand, no.out.checks.length, no.out.gates], [3, false, 1, []]);
  writeFileSync(join(bin, 'fail'), '');
  const failed = run('--ref', TRIAL, '--gates', base, document);
  assert.deepEqual([failed.status, Object.keys(failed.out)], [2, ['ok', 'error']]);
  assert.match(failed.out.error, /cannot be said/);
  assert.deepEqual(Object.keys(run(base, document).out), ['predecessor', 'candidate', 'ok', 'rows', 'notApplicable']);
  assert.equal(run('--ref', TRIAL, '--gates', base).status, 2);
});

test('--gates: the Task is asked for with the arguments that a gate run gives it', () => {
  const list = file => /const args = \[\s*(?:root|repo),\s*project\.name,([\s\S]*?)\];/.exec(readFileSync(join(HERE, file), 'utf8'))[1];
  const made = file => (project, cargo) => new Function('project', 'cargo', 'recipe', 'targetDir', `return [${list(file)}]`)(project, cargo, null, cargo.targetDir || '');
  const [here, there] = ['landing-checks.mjs', 'gate-runner.mjs'].map(made);
  for (const cargo of [{}, { workspace: 'w', targetDir: 't', profile: 'p', rustflags: '' }]) {
    const project = { name: 'n', dir: 'd', run: { kind: 'just', recipe: 'gate', cargo } };
    assert.deepEqual(here(project, cargo), there(project, cargo));
  }
});

// A landing on dev. A copy of the programs runs here, with a berth beside them that says what the test tells it.
const LANE_STANDINS = { ...Object.fromEntries(LANE_PROGRAMS.map(path => [path, 'x = 1\n'])),
  'genesis/agentic/agent-runtimes.json': JSON.stringify({ runtimes: [{ id: 'one', comm: [], sessionEnv: ['ONE_SESSION_ID'] }] }),
  'genesis/agentic/bin/berth': { mode: '100755', content: `#!/bin/sh
at="\${0%/genesis/*}-berth"
echo "berth $*" >> "$at/asked"
env > "$at/env"
. "$at/$1"
` } };

/** That world: `says(verb, text)` is the shell text berth runs for a verb, and `row(name)` asks one row alone. */
async function devWorld(t) {
  const it = gatesWorld(t, LANE_STANDINS);
  const { dir, repo, base } = it;
  const [copy, at, forge] = [join(dir, 'copy'), join(dir, 'copy-berth'), join(dir, 'forge.git')];
  mkdirSync(at);
  const texts = { ...ownPrograms(), ...Object.fromEntries(READ_WHEN_LOADED.map(path => [path, readFileSync(join(TOP, path), 'utf8')])), ...LANE_STANDINS };
  for (const [path, text] of Object.entries(texts)) {
    mkdirSync(dirname(join(copy, path)), { recursive: true });
    writeFileSync(join(copy, path), text.content ?? text, { mode: text.content ? 0o755 : 0o644 });
  }
  symlinkSync(join(TOP, 'node_modules'), join(copy, 'node_modules'));
  const says = (verb, text) => writeFileSync(join(at, verb), text);
  const holds = (session = 'me', left = 600, holder = session) => {
    says('claim', `echo 'dev-integration: effective for ${session}'\n`);
    says('who', `echo '${JSON.stringify({ holder, expires_at: left === null ? null : Date.now() / 1000 + left })}'\n`);
  };
  holds();
  repo.run(['init', '-q', '--bare', '--template=', forge]);
  const push = (oid, ref = 'refs/heads/dev') => repo.run(['push', '-q', '--force', forge, `${oid}:${ref}`]);
  push(base);
  // The forge notes when it is read, in berth's own list.
  writeFileSync(join(dir, 'upload'), `#!/bin/sh\necho forge >> '${join(at, 'asked')}'\nexec git-upload-pack "$@"\n`, { mode: 0o755 });
  repo.run(['remote', 'add', 'origin', forge]);
  repo.run(['config', 'remote.origin.uploadpack', join(dir, 'upload')]);
  const module = await import(join(copy, 'genesis/orchestrator/landing-checks.mjs'));
  const asked = () => { const list = existsSync(join(at, 'asked')) ? readFileSync(join(at, 'asked'), 'utf8').trim().split('\n') : []; rmSync(join(at, 'asked'), { force: true }); return list; };
  const outer = { ...it.env, ONE_SESSION_ID: 'me' };
  const row = (name, env = {}, predecessor = base) => module.DEV_ROWS[name]({ root: repo.dir, predecessor, outer: { ...outer, ...env } });
  const answerOn = (ref, candidate, away) => module.landingAnswer({ root: repo.dir, predecessor: base, candidate, ref, away, reviewedForTests, env: outer });
  return { ...it, outer, copy, at, forge, says, holds, push, asked, row, answerOn };
}

test('--ref dev: two rows more, the lane before the forge and each asked once; a trial ref has neither', async t => {
  const { repo, base, holds, asked, answerOn } = await devWorld(t);
  assert.deepEqual(Object.keys(DEV_ROWS), ['lane', 'forge-tip']);
  const candidate = repo.commit(base, { [SMALL]: 'more\n' });
  const { ok, answer } = await answerOn('refs/heads/dev', candidate);
  assert.equal(ok, true, JSON.stringify(answer.checks));
  assert.deepEqual(answer.checks.map(row => row.name), ['documents-only', ...Object.keys(CHECKS), 'lane', 'forge-tip']);
  assert.deepEqual(answer.checks.at(-2), { name: 'lane', status: 'pass', detail: 'held by me' });
  // The caller cannot ask them again under its lock, so what is asked here is all that is asked.
  assert.deepEqual(asked(), ['berth claim dev-integration --check', 'berth who dev-integration', 'forge']);
  const trial = await answerOn('refs/trial/dev', candidate);
  assert.deepEqual([trial.ok, trial.answer.checks, trial.answer.gates], [true, answer.checks.slice(0, -2), answer.gates]);
  assert.deepEqual(asked(), []);
  holds('me', 1);
  const late = await answerOn('refs/heads/dev', candidate);
  assert.deepEqual([late.ok, late.answer.mayLand, late.answer.checks.filter(row => row.status !== 'pass').map(row => row.name)], [false, true, ['lane']]);
  asked();
  // A pair that may not land keeps its one row, and nobody is asked, away or not.
  for (const away of [false, true]) {
    const no = await answerOn('refs/heads/dev', repo.commit(base, { 'doorway/lib.rs': 'y' }), away);
    assert.deepEqual([no.ok, no.answer.checks.length, asked()], [false, 1, []]);
  }
  for (const ref of [undefined, '', 'dev', 'refs/heads/main', 'refs/heads/Dev', 'refs/heads/topic', 'refs/trial/', 'refs/trial/a/b', 'refs/trial/a.b', 'refs/heads/dev\n']) await assert.rejects(answerOn(ref, candidate), /^Error: no landing goes to/, ref);
});

test('--ref by hand: it stands before --gates, and neither goes without the other', t => {
  const { repo, base, cli } = world(t);
  const program = repo.commit(base, { 'doorway/lib.rs': 'y' });
  const usage = (...args) => { const { status, error } = cli(...args); return [status, /^usage: /.test(error)]; };
  assert.deepEqual(usage('--ref', 'refs/heads/dev', base, program), [2, true]);
  assert.deepEqual(usage('--gates', '--ref', 'refs/heads/dev', base, program), [2, true]);
  // An `epr` from before --ref asks in these words, and it would take an answer without the rows of dev for a whole one.
  for (const candidate of [program, repo.commit(base, { [`${BACKLOG}plain.md`]: 'x\n' })]) {
    const old = cli('--gates', base, candidate);
    assert.deepEqual([old.status, Object.keys(old), /^usage: .*--ref <full ref> \[--forge-away\] --gates/.test(old.error)], [2, ['status', 'ok', 'error'], true]);
  }
  // Away goes with a ref, right after it, once.
  for (const words of [['--forge-away', '--gates'], ['--forge-away'], ['--forge-away', '--ref', 'refs/trial/x', '--gates'], ['--ref', 'refs/trial/x', '--forge-away'],
    ['--ref', 'refs/trial/x', '--gates', '--forge-away'], ['--ref', 'refs/trial/x', '--forge-away', '--forge-away', '--gates']]) assert.deepEqual(usage(...words, base, program), [2, true], words.join(' '));
  // In its place it is no usage error. (This small repository lacks the files that --gates compares first.)
  assert.deepEqual([usage('--ref', 'refs/trial/x', '--gates', base, program), usage('--ref', 'refs/trial/x', '--forge-away', '--gates', base, program)], [[2, false], [2, false]]);
  assert.match(cli('--ref', 'refs/heads/main', '--gates', base, program).error, /^no landing goes to refs\/heads\/main/);
});

test('the lane: only a lease that the asking session holds, all devices agree on and has time left is a pass', async t => {
  const { repo, base, at, copy, says, holds, asked, row } = await devWorld(t);
  const lane = (env, predecessor) => row('lane', env, predecessor);
  assert.deepEqual(lane(), { status: 'pass', cause: 'held by me' });
  holds('me', null);
  assert.equal(lane().status, 'pass', 'a lease without an end');
  const no = (status, why, env, predecessor) => { const answer = lane(env, predecessor); assert.equal(answer.status, status, answer.cause); assert.match(answer.cause, why); };
  holds('me', 119);
  no('refuse', /held by me for 11\d more seconds, and a landing needs 120/);
  holds('me', -5);
  no('refuse', /for -\d more seconds/);
  holds();
  says('claim', `echo 'dev-integration: REFUSED \u2014 held by other/s since then' >&2\nexit 3\n`);
  no('refuse', /held by other\/s since then; the session that lands must hold it: berth claim dev-integration$/);
  says('claim', `echo 'dev-integration: WAITING \u2014 no lease' >&2\nexit 1\n`);
  no('cannot-run', /WAITING . no lease; the session that lands must hold it/);
  for (const text of ['exit 0', 'echo yes', 'exit 4', 'kill -9 $$', `echo 'dev-integration: effective for me'; exit 2`, `echo 'dev-integration: effective for me and more'`]) {
    says('claim', `${text}\n`);
    no('cannot-run', /the session that lands must hold it/);
  }
  holds('me', 600, 'another');
  no('cannot-run', /^how long me holds the lane could not be read/);
  for (const text of ['echo null', 'echo []', 'echo no', 'exit 1', `echo '{"holder":"me"}'`, `echo '{"holder":"me","expires_at":"later"}'`]) {
    holds();
    says('who', `${text}\n`);
    no('cannot-run', /^how long me holds the lane could not be read/);
  }

  // Berth sees who asks and where the stores are, and none of the caller's switches.
  holds();
  lane({ ELOHIM_SESSION_ID: 'two', CLAUDE_CONFIG_DIR: '/config', BERTH_DIR: '/x', EPR_BIN: '/x', GATE_X: 'x', GIT_DIR: '/x', PYTHONPATH: '/x', MEASURE_ON_DEV_BERTH: '1', PATH: `tools:${process.env.PATH}` });
  const env = Object.fromEntries(readFileSync(join(at, 'env'), 'utf8').split('\n').map(line => [line.split('=')[0], line.slice(line.indexOf('=') + 1)]));
  assert.deepEqual([env.ONE_SESSION_ID, env.ELOHIM_SESSION_ID, env.CLAUDE_CONFIG_DIR, env.HOME], ['me', 'two', '/config', process.env.HOME]);
  assert.deepEqual(['BERTH_DIR', 'EPR_BIN', 'GATE_X', 'GIT_DIR', 'PYTHONPATH', 'MEASURE_ON_DEV_BERTH'].filter(name => name in env), []);
  assert.ok(env.PATH.split(':').every(isAbsolute));

  // Another berth than the predecessor's is not started.
  asked();
  for (const path of LANE_PROGRAMS) assert.throws(() => lane({}, repo.commit(base, { [path]: 'other\n' })), error => error.message.startsWith(`${path} here is not the predecessor's`));
  assert.deepEqual(asked(), []);
  rmSync(join(copy, 'genesis/agentic/bin/berth'));
  assert.throws(() => lane(), /ENOENT/);
});

test('the forge: only its own dev at the predecessor, read there and then, is a pass', async t => {
  const { dir, repo, base, bin, forge, push, row } = await devWorld(t);
  const tip = env => row('forge-tip', env);
  const no = (status, why, env) => { const answer = tip(env); assert.equal(answer.status, status, answer.cause); assert.match(answer.cause, why); };
  assert.deepEqual(tip({ GIT_DIR: '/nowhere' }), { status: 'pass', cause: '' });
  const ahead = repo.commit(base, { [SMALL]: 'more\n' });
  push(ahead);
  // What was once read from there says nothing.
  repo.run(['update-ref', 'refs/remotes/origin/dev', base]);
  no('refuse', new RegExp(`^the forge's refs/heads/dev is at ${ahead.slice(0, 12)}, and this landing builds on ${base.slice(0, 12)}$`));
  // Another ref whose name ends alike is not dev.
  const bare = args => spawnSync('git', ['--git-dir', forge, ...args], { encoding: 'utf8' });
  push(base, 'refs/x/refs/heads/dev');
  no('refuse', /is at/);
  assert.equal(bare(['update-ref', '-d', 'refs/heads/dev']).status, 0);
  no('cannot-run', /^the forge has no refs\/heads\/dev$/);
  push(base);
  assert.equal(tip().status, 'pass');
  writeFileSync(join(dir, 'upload'), '#!/bin/sh\necho no luck today >&2\nexit 1\n', { mode: 0o755 });
  no('cannot-run', /^the forge could not be read: .*no luck today/);
  // One that hangs, and starts a helper of its own. The limit is made short here.
  const mark = join(dir, 'late');
  writeFileSync(join(dir, 'upload'), `#!/bin/sh\nsleep 3\n: > '${mark}'\n`, { mode: 0o755 });
  const real = spawnSync('sh', ['-c', 'command -v timeout'], { encoding: 'utf8' }).stdout.trim();
  writeFileSync(join(bin, 'timeout'), `#!/bin/sh\n[ "$1 $2 $3" = '-k 2 15' ] || exit 9\nshift 3\nexec '${real}' -k 1 1 "$@"\n`, { mode: 0o755 });
  no('cannot-run', /^the forge could not be read within 15 seconds$/);
  await new Promise(done => setTimeout(done, 2500));
  assert.equal(existsSync(mark), false, 'what it started has ended too');
  repo.run(['config', 'remote.origin.url', join(dir, 'nowhere.git')]);
  rmSync(join(bin, 'timeout'));
  no('cannot-run', /^the forge could not be read: /);
  // Without such a remote, a directory of that name is not taken for it.
  repo.run(['config', '--remove-section', 'remote.origin']);
  repo.run(['clone', '-q', '--bare', forge, join(repo.dir, 'origin')]);
  no('cannot-run', /^this repository has no remote named origin$/);
});

test('the forge away: only a read that was made and gave no tip is a pass', async t => {
  const { dir, repo, base, bin, outer, forge, push } = await devWorld(t);
  const said = (status, why, env = {}, ref = 'refs/heads/dev') => { const answer = awayRow({ root: repo.dir, outer: { ...outer, ...env }, ref }); assert.equal(answer.status, status, answer.cause); assert.match(answer.cause, why); };
  // Whatever it answers, it is not away: at the predecessor, elsewhere, or without the ref.
  said('refuse', new RegExp(`^the forge answers: its refs/heads/dev is at ${base.slice(0, 12)}\\. Use the ordinary command`));
  push(repo.commit(base, { [SMALL]: 'more\n' }));
  said('refuse', /its refs\/heads\/dev is at/);
  said('refuse', /it has no refs\/trial\/dev\./, {}, 'refs/trial/dev');
  push(base, 'refs/trial/dev');
  said('refuse', /its refs\/trial\/dev is at/, {}, 'refs/trial/dev');
  // No answer after a real try.
  writeFileSync(join(dir, 'upload'), '#!/bin/sh\necho no luck today >&2\nexit 1\n', { mode: 0o755 });
  said('pass', /^the forge could not be read: .*no luck today/);
  const timeout = body => writeFileSync(join(bin, 'timeout'), `#!/bin/sh\n${body}\n`, { mode: 0o755 });
  for (const [body, why] of [['exit 124', /within 15 seconds$/], ['exit 137', /exit 137$/]]) { timeout(body); said('pass', why); }
  // No try, or an answer that was cut off: the forge is not away.
  const line = `printf '%s\\trefs/heads/dev\\n' ${base}`;
  for (const body of ['exit 125', 'exit 126', 'exit 127', 'kill -9 $$', 'echo hello; exit 1', `${line}; exit 124`, `${line}; exit 128`]) { timeout(body); said('cannot-run', /^the forge could not be read/); }
  timeout('echo hello');
  said('refuse', /it has no refs\/heads\/dev\./);
  timeout(line);
  said('refuse', /its refs\/heads\/dev is at/);
  rmSync(join(bin, 'timeout'));
  repo.run(['config', 'remote.origin.url', join(dir, 'nowhere.git')]);
  said('pass', /^the forge could not be read: /);
  repo.run(['config', '--remove-section', 'remote.origin']);
  said('cannot-run', /^this repository has no remote named origin$/);
  assert.ok(forge);
});

test('--forge-away: exactly one row says so, for dev beside the lane and for a trial ref alone', async t => {
  const { dir, repo, base, holds, answerOn } = await devWorld(t);
  const candidate = repo.commit(base, { [SMALL]: 'more\n' });
  const last = async (ref, away) => { const { ok, answer } = await answerOn(ref, candidate, away); return [ok, answer.checks.slice(1 + Object.keys(CHECKS).length).map(row => [row.name, row.status])]; };
  assert.deepEqual(await last('refs/heads/dev', true), [false, [['lane', 'pass'], ['forge-tip', 'refuse']]]);
  assert.deepEqual(await last('refs/trial/dev', true), [false, [['forge-tip', 'refuse']]]);
  writeFileSync(join(dir, 'upload'), '#!/bin/sh\nexit 1\n', { mode: 0o755 });
  assert.deepEqual(await last('refs/heads/dev', true), [true, [['lane', 'pass'], ['forge-tip', 'pass']]]);
  assert.deepEqual(await last('refs/trial/dev', true), [true, [['forge-tip', 'pass']]]);
  // The answer names the ref it asked about, and only when it was asked for this.
  for (const ref of ['refs/heads/dev', 'refs/trial/dev']) assert.deepEqual([(await answerOn(ref, candidate, true)).answer.forgeAway, 'forgeAway' in (await answerOn(ref, candidate)).answer], [ref, false]);
  // Without the word nothing is different: dev needs the forge, and a trial ref does not ask it.
  assert.deepEqual(await last('refs/heads/dev'), [false, [['lane', 'pass'], ['forge-tip', 'cannot-run']]]);
  assert.deepEqual(await last('refs/trial/dev'), [true, []]);
  // The lane is needed all the same.
  holds('me', 1);
  assert.deepEqual(await last('refs/heads/dev', true), [false, [['lane', 'refuse'], ['forge-tip', 'pass']]]);
});

test('the checks that a landing on dev asks after all are named as such', () => {
  for (const check of ['lane-and-flow-store', 'lane-readiness', 'integration-lease']) assert.match(NOT_ASKED[check], /with --ref refs\/heads\/dev the row `lane` asks/, check);
  for (const why of Object.values(NOT_ASKED)) assert.doesNotMatch(why, /landing-move\.mjs refuses/);
});
