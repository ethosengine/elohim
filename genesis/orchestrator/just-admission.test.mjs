/**
 * The just admission probe: the behaviour of `just` that gate-recipe-key.mjs relies on when it
 * closes a recipe's nested `just` calls and reads `just --dump --dump-format json`. A `just`
 * version is admitted (added to ADMITTED_JUST) only after this probe passes against that binary.
 * The gate itself never runs the probe; it admits by the version line alone.
 *
 * Run against the just on PATH:
 *   node --test genesis/orchestrator/just-admission.test.mjs
 * Run against a candidate before admitting it:
 *   JUST_PROBE_BIN=/path/to/just node --test genesis/orchestrator/just-admission.test.mjs
 *
 * With JUST_PROBE_BIN unset, the just on PATH must also be admitted, so a device whose image
 * carries an unadmitted just learns it here with the cure, not from five recipe-key tests.
 */
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { ADMITTED_JUST, justPinMismatch, recipeClosureFromText } from './gate-recipe-key.mjs';

const candidate = (process.env.JUST_PROBE_BIN || '').trim();
// `type -P` names the executable file even when a shell function or alias called `just` shadows it.
const onPath = spawnSync('bash', ['-c', 'type -P just'], { encoding: 'utf8' });
// Resolved to an absolute real path: a relative PATH entry (`.`) would otherwise make the fixture's
// symlink point at itself.
const JUST = candidate ? realpathSync(resolve(candidate))
  : (onPath.status === 0 ? realpathSync(resolve(onPath.stdout.trim())) : null);
const skip = JUST ? false : 'just is not installed and JUST_PROBE_BIN is unset';

// The probed binary is the only `just` the fixtures can reach: it is first on PATH under that name,
// so a recipe's nested `just` call is the candidate's own lookup, never the installed one's.
// PATH splits on ':', so the candidate's directory, and the fixtures its nested calls run in, sit
// under a base without one.
const BASE = resolve(tmpdir()).includes(':') ? '/var/tmp' : resolve(tmpdir());
let binDir = null;
if (JUST) {
  binDir = mkdtempSync(join(BASE, 'just-admission-bin-'));
  symlinkSync(JUST, join(binDir, 'just'));
  process.on('exit', () => rmSync(binDir, { recursive: true, force: true }));
}
// No JUST_* variable, as the recipe key requires of a gate's environment.
const env = {
  // PROBE_* too: the golden's x"…" strings read them, and an inherited one would change its dump.
  ...Object.fromEntries(Object.entries(process.env).filter(([key]) => !key.startsWith('JUST_') && !key.startsWith('PROBE_'))),
  PATH: [binDir, '/usr/bin', '/bin'].filter(Boolean).join(':'),
  // Read by the golden fixture's x"…" strings, which just expands when it parses.
  PROBE_EXPANDED: 'expanded-value',
  // Fixed, so the golden's `~` expansion is the same on every device.
  HOME: '/probe-home',
};

const run = (args, cwd) => spawnSync(join(binDir, 'just'), args, { cwd, env, encoding: 'utf8', timeout: 10000, killSignal: 'SIGKILL' });

function tree(t, files) {
  const root = mkdtempSync(join(BASE, 'just-admission-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  for (const [path, text] of Object.entries(files)) {
    mkdirSync(join(root, path, '..'), { recursive: true });
    writeFileSync(join(root, path), text);
  }
  return root;
}

test('the probed just reports a version line', { skip }, () => {
  const r = run(['--version']);
  assert.equal(r.status, 0, r.stderr);
  // The recipe key hashes the trimmed line verbatim; a prerelease suffix is a version like any other.
  assert.match(r.stdout.trim(), /^just \S+$/);
});

test('the just on PATH is admitted (skipped when probing a candidate)', { skip: skip || (candidate ? 'probing a candidate' : false) }, () => {
  const version = run(['--version']).stdout.trim();
  assert.ok(ADMITTED_JUST.includes(version), justPinMismatch(version));
});

test('a nested just call runs the recipe of the justfile in its directory, not a parent one', { skip }, t => {
  const root = tree(t, {
    justfile: 'helper:\n    @echo parent\n',
    'child/justfile': 'start:\n    just helper\nhelper:\n    @echo child\n',
  });
  const child = join(root, 'child');
  // Launched from the parent, as a gate is launched from the checkout root: the recipe, and the
  // nested call it makes, run in the justfile's directory, never in the caller's.
  for (const args of [['--justfile', join(child, 'justfile'), '--working-directory', child, 'start'], ['--justfile', join(child, 'justfile'), 'start']]) {
    for (const cwd of [child, root]) {
      const r = run(args, cwd);
      assert.equal(r.status, 0, `${args.join(' ')} from ${cwd}: ${r.stderr}`);
      assert.equal(r.stdout.trim(), 'child', `${args.join(' ')} from ${cwd}`);
    }
  }
});

test('a nested call finds the nearest justfile under any counted spelling before a parent one', { skip }, t => {
  for (const name of ['.justfile', 'Justfile', '.JUSTFILE']) {
    const root = tree(t, { justfile: 'helper:\n    @echo parent\n', [`child/${name}`]: 'helper:\n    @echo child\n' });
    const r = run(['helper'], join(root, 'child'));
    assert.equal(r.status, 0, `${name}: ${r.stderr}`);
    assert.equal(r.stdout.trim(), 'child', `child ${name} under a parent justfile`);
  }
});

test('name lookup is case-insensitive and takes a leading dot, as the found-justfile count assumes', { skip }, t => {
  for (const name of ['Justfile', 'JUSTFILE', 'jUsTfIlE', '.justfile', '.Justfile', '.JUSTFILE', '.jUsTfIlE']) {
    const root = tree(t, { [`d/${name}`]: 'helper:\n    @echo found\n' });
    const r = run(['helper'], join(root, 'd'));
    assert.equal(r.status, 0, `${name}: ${r.stderr}`);
    assert.equal(r.stdout.trim(), 'found', name);
  }
});

test('beside any name the gate counts, no other file name is preferred (the gate counts only /^\\.?justfile$/i)', { skip }, t => {
  // A name the gate does not count, which a later just could accept: if one were chosen over the
  // counted file, the gate would inventory one file and the nested call would run another. Each
  // competitor is tried beside every counted spelling, since precedence need not be uniform.
  for (const counted of ['justfile', 'Justfile', 'JUSTFILE', 'jUsTfIlE', '.justfile', '.Justfile', '.JUSTFILE', '.jUsTfIlE']) {
    for (const other of ['justfile.just', '.justfile.just', 'Justfile.just', 'justfile.txt', 'main.just', 'mod.just']) {
      const root = tree(t, { [`d/${counted}`]: 'helper:\n    @echo counted\n', [`d/${other}`]: 'helper:\n    @echo other\n' });
      const r = run(['helper'], join(root, 'd'));
      assert.equal(r.status, 0, `${counted} beside ${other}: ${r.stderr}`);
      assert.equal(r.stdout.trim(), 'counted', `${counted} beside ${other}`);
    }
  }
});

const FIXTURE = [
  'set shell := ["bash", "-c"]',
  'root := justfile_directory()',
  'alias b := build',
  '',
  'build mode="debug": dep',
  '    echo {{ root }} {{ mode }}',
  '    just helper',
  '',
  'dep:',
  '    echo dep',
  '',
  'helper:',
  '    echo helper',
  '',
  'via-default target=`just other`:',
  '    echo {{ target }}',
  '',
  'other:',
  '    echo other',
  '',
  'unrelated:',
  '    echo unrelated',
  '',
].join('\n');

test('the production reader closes the same recipes over the probed just\'s dump', { skip }, () => {
  const closure = recipe => recipeClosureFromText(FIXTURE, recipe, { env, justBin: join(binDir, 'just') });
  // Dependencies and a nested call in a recipe body, read from the dump's body fragments.
  const build = closure('build');
  assert.equal(build.why, undefined, build.why);
  assert.deepEqual(Object.keys(build.members), ['build', 'dep', 'helper']);
  assert.equal(build.programs.nestedJust, true);
  // A nested call in a parameter's default expression, read from the dump's parameters.
  const viaDefault = closure('via-default');
  assert.equal(viaDefault.why, undefined, viaDefault.why);
  assert.deepEqual(Object.keys(viaDefault.members), ['other', 'via-default']);
  // The same call beside a literal body: the default must still be read as a nested call the
  // inventory cannot resolve, so the recipe is named unresolved (observed on just 1.58.0).
  const literal = recipeClosureFromText(
    'via-default target=`just other`:\n    echo literal\n\nother:\n    echo other\n', 'via-default',
    { env, justBin: join(binDir, 'just') });
  assert.equal(literal.why, undefined, literal.why);
  assert.deepEqual(Object.keys(literal.members), ['other', 'via-default']);
  assert.deepEqual(literal.programs.unresolved, ['via-default']);
  assert.equal(literal.programs.nestedJust, false);
  // What the reader leaves unresolved in the main fixture, as observed on just 1.58.0.
  assert.deepEqual(build.programs.unresolved, ['build', 'build: unresolved command echo', 'justfile setting shell']);
});

test('the JSON dump has the top-level shape gate-recipe-key.mjs reads', { skip }, t => {
  const root = tree(t, { justfile: FIXTURE });
  const r = run(['--justfile', join(root, 'justfile'), '--working-directory', root, '--dump', '--dump-format', 'json'], root);
  assert.equal(r.status, 0, r.stderr);
  const dump = JSON.parse(r.stdout);
  for (const key of ['recipes', 'settings', 'aliases', 'assignments', 'first']) assert.ok(Object.hasOwn(dump, key), `dump lacks ${key}`);
  assert.equal(dump.first, 'build');
  assert.equal(dump.aliases.b.target, 'build');
  assert.ok(Object.hasOwn(dump.assignments, 'root'));
  assert.deepEqual(dump.settings.shell, { command: 'bash', arguments: ['-c'] });
});

// The golden: the dump and the reader's closures over GOLDEN_FIXTURE as just 1.58.0 produced them,
// with the fixture's temporary path replaced. A candidate must reproduce both exactly. A version
// whose dump differs in any field, even harmlessly, is refused until a person reviews the
// difference against gate-recipe-key.mjs and records a new golden beside its admission:
//   JUST_PROBE_BIN=<binary> JUST_PROBE_RECORD=1 node --test genesis/orchestrator/just-admission.test.mjs
// writes just-admission.golden.json from that binary instead of comparing.
const GOLDEN_PATH = new URL('./just-admission.golden.json', import.meta.url);
export const GOLDEN_FIXTURE = [
  'set dotenv-load := false',
  'set shell := ["bash", "-c"]',
  '',
  'root := justfile_directory()',
  'input := read("input")',
  'host := `hostname`',
  'export TOOL_MODE := "plain"',
  'unexport UNUSED_TOOL',
  'unexport AN_UNUSED_TOOL',
  'alias b := build',
  '[private]',
  'priv := "y"',
  'eager now := "q"',
  'x_concat := root + "tool.sh"',
  'x_join := root / "tool.sh"',
  'x_rooted := / "tool.sh"',
  'x_shell := shell("just other")',
  'x_if := if host == "a" { "1" } else if host =~ "b+" { "2" } else { "3" }',
  'x_not := if host != "a" { "1" } else if host !~ "c" { "2" } else { "3" }',
  'x_format := f"{{host}}-fmt"',
  'x_assert := assert(host == host, "never")',
  'x_env := env("HOME", "none")',
  'x_fmt0 := f"plain"',
  'x_fmt2 := f"{{host}}-{{root}}"',
  'x_shell2 := shell("echo $1 $2", "b", "a")',
  'x_rev := replace(host, "z", "a")',
  'x_shell1 := shell("$0", "just other")',
  'x_expanded := x"$PROBE_EXPANDED"',
  '[private]',
  '[linux]',
  'alias p := other',
  '',
  '# Build it.',
  'build mode="debug": dep (dep-args read("input")) helper',
  '    echo {{ root }} {{ mode }}',
  '    just helper',
  '    node scripts/tool.mjs {{ input }}',
  '',
  'dep:',
  '    echo dep',
  '',
  'dep-args value:',
  '    echo {{ value }}',
  '',
  '[private]',
  'helper:',
  '    echo helper',
  '',
  'via-default target=`just other`:',
  '    echo literal',
  '',
  'reads-file:',
  '    echo {{ read("input") }}',
  '',
  'script:',
  '    #!/usr/bin/env bash',
  '    set -euo pipefail',
  '    just helper',
  '',
  'exported $TOOL="x":',
  '    just helper',
  '',
  '[arg("target", long="target", short="t", value="v", help="h", pattern="[a-z]+")]',
  'with-arg target:',
  '    just helper',
  '',
  'with-after: && after',
  '    just helper',
  '',
  'after:',
  '    node scripts/extra.mjs',
  '',
  '@quiet-star *rest:',
  '    just helper',
  '',
  'plus +xs:',
  '    just helper',
  '',
  'with-underscore: _prepare',
  '    just helper',
  '',
  '_prepare:',
  '    node scripts/prepare.mjs',
  '',
  'exprs target=shell("just other") path=(root + "tool.sh"):',
  '    echo {{ root / "tool.sh" }} {{ root + "tool.sh" }} {{ target }} {{ path }}',
  '    just helper',
  '',
  'bare-and-self:',
  '    just',
  '    {{ just_executable() }} helper',
  '',
  '[default]',
  'preferred:',
  '    node scripts/preferred.mjs',
  '',
  'ordered: other dep && helper after',
  '    just helper',
  '',
  'two-args: (pair "x" read("input"))',
  '    just helper',
  '',
  'pair first second="d":',
  '    echo {{ first }} {{ second }}',
  '',
  'repeats: (pair "a" "z") (pair "z" "a") (pair "a" "z")',
  '    # comment \\',
  '',
  '    echo hello',
  '    echo hello',
  '    just helper',
  '',
  'expanded: (pair x"$PROBE_EXPANDED") (pair "$PROBE_EXPANDED") (pair x"${PROBE_EXPANDED}") (pair "${PROBE_EXPANDED}") (pair x"${PROBE_ABSENT:-fallback}") (pair "${PROBE_ABSENT:-fallback}") (pair x"~/probe") (pair "~/probe")',
  '    just helper',
  '',
  "quoted: (pair x'$PROBE_EXPANDED') (pair '$PROBE_EXPANDED') (pair x\"\"\"$PROBE_EXPANDED\"\"\") (pair \"\"\"$PROBE_EXPANDED\"\"\") (pair x'''$PROBE_EXPANDED''') (pair '''$PROBE_EXPANDED''')",
  '    just helper',
  '',
  'no-body: helper',
  '',
  'prefixes:',
  '    -false',
  '    @echo quiet-line',
  '    -@true',
  '    @-false',
  '    echo continued \\',
  '      line',
  '    just helper',
  '',
  'other:',
  '    echo other',
  '',
].join('\n');
const GOLDEN_RECIPES = ['build', 'dep-args', 'via-default', 'reads-file', 'script', 'exported', 'with-arg', 'with-after', 'quiet-star', 'plus', 'prefixes', 'with-underscore', 'exprs', 'bare-and-self', 'preferred', 'ordered', 'two-args', 'repeats', 'expanded', 'quoted', 'no-body', 'other'];

// Small justfiles beside the golden fixture, for list shapes it cannot hold at once: a single
// unexport and a single alias attribute (the golden fixture holds two of each).
const SMALL_FIXTURES = {
  // A shell with two arguments.
  multishell: ['set shell := ["sh", "-n", "-c"]', 'helper:', '    just other', 'other:', '    echo other', ''].join('\n'),
  // No unexport at all, and a shell with no arguments.
  plain: ['set shell := ["false"]', 'helper:', '    just other', 'other:', '    echo other', ''].join('\n'),
  singletons: ['unexport PATH', '[private]', 'alias h := helper', '[linux]', '[no-cd]', 'helper:', '    just other', 'other:', '    echo other', ''].join('\n'),
};

const normalize = (value, root) => Array.isArray(value) ? value.map(item => normalize(item, root))
  : value && typeof value === 'object' ? Object.fromEntries(Object.entries(value).map(([key, item]) => [key, normalize(item, root)]))
  : typeof value === 'string' ? value.split(root).join('<fixture>') : value;

function observe(t) {
  const root = tree(t, { justfile: GOLDEN_FIXTURE, input: 'x\n', 'scripts/tool.mjs': '', 'scripts/extra.mjs': '', 'scripts/prepare.mjs': '', 'scripts/preferred.mjs': '' });
  const r = run(['--justfile', join(root, 'justfile'), '--working-directory', root, '--dump', '--dump-format', 'json'], root);
  assert.equal(r.status, 0, r.stderr);
  // Normalized after parsing, so a temporary path that JSON escapes is still replaced.
  const dump = normalize(JSON.parse(r.stdout), root);
  const closures = Object.fromEntries(GOLDEN_RECIPES.map(recipe => {
    const c = recipeClosureFromText(GOLDEN_FIXTURE, recipe, { env, justBin: join(binDir, 'just') });
    // The version-independent part: what was reached and what the inventory reads or refuses.
    return [recipe, { why: c.why ?? null, members: Object.keys(c.members || {}), programs: c.programs ?? null }];
  }));
  const small = Object.fromEntries(Object.entries(SMALL_FIXTURES).map(([name, text]) => {
    const dir = tree(t, { justfile: text });
    const s = run(['--justfile', join(dir, 'justfile'), '--working-directory', dir, '--dump', '--dump-format', 'json'], dir);
    assert.equal(s.status, 0, s.stderr);
    return [name, normalize(JSON.parse(s.stdout), dir)];
  }));
  return { dump, closures, small };
}

test('the dump and the reader\'s closures over the golden fixture equal the recorded ones', { skip }, t => {
  const observed = observe(t);
  if (process.env.JUST_PROBE_RECORD === '1') {
    writeFileSync(GOLDEN_PATH, JSON.stringify({ recordedWith: run(['--version']).stdout.trim(), ...observed }, null, 2) + '\n');
    return;
  }
  const golden = JSON.parse(readFileSync(GOLDEN_PATH, 'utf8'));
  assert.deepEqual(observed.closures, golden.closures, `reader closures differ from those recorded with ${golden.recordedWith}`);
  assert.deepEqual(observed.dump, golden.dump, `dump differs from the one recorded with ${golden.recordedWith}`);
  assert.deepEqual(observed.small, golden.small, `small dumps differ from those recorded with ${golden.recordedWith}`);
});

// Every setting the 1.58.0 dump reports, each with a line that configures it. The reader refuses
// any configured setting (a working directory, dotenv source or interpreter can resolve files
// outside its walk), so a candidate that reports a configured setting as unset would let a nested
// call escape the inventory. The golden dump pins this key set: a new setting fails it first.
const SETTINGS = [
  ['allow_duplicate_recipes', 'set allow-duplicate-recipes'], ['allow_duplicate_variables', 'set allow-duplicate-variables'],
  ['default_list', 'set default-list'], ['default_script', 'set default-script'],
  ['dotenv_command', 'set dotenv-command := "x"'], ['dotenv_filename', 'set dotenv-filename := "x"'],
  ['dotenv_load', 'set dotenv-load'], ['dotenv_override', 'set dotenv-override'], ['dotenv_path', 'set dotenv-path := "x"'],
  ['dotenv_required', 'set dotenv-required'], ['export', 'set export'], ['fallback', 'set fallback'], ['guards', 'set guards'],
  ['ignore_comments', 'set ignore-comments'], ['indentation', 'set indentation := "  "'], ['lazy', 'set lazy'], ['lists', 'set lists'],
  ['no_cd', 'set no-cd'], ['no_exit_message', 'set no-exit-message'], ['positional_arguments', 'set positional-arguments'],
  ['quiet', 'set quiet'], ['shell', 'set shell := ["sh", "-c"]'], ['tempdir', 'set tempdir := "x"'], ['unstable', 'set unstable'],
  ['windows_powershell', 'set windows-powershell'], ['windows_shell', 'set windows-shell := ["sh", "-c"]'],
  ['working_directory', 'set working-directory := "x"'],
];

test('the settings table names every setting the golden dump reports', () => {
  const golden = JSON.parse(readFileSync(GOLDEN_PATH, 'utf8'));
  assert.deepEqual(SETTINGS.map(([key]) => key).sort(), Object.keys(golden.dump.settings).sort());
});

test('each configured setting, alone, makes the reader refuse the recipe that reaches a nested call', { skip }, () => {
  for (const [key, line] of SETTINGS) {
    const c = recipeClosureFromText(`${line}\nstart:\n    just helper\nhelper:\n    echo hi\n`, 'start', { env, justBin: join(binDir, 'just') });
    // Refused either way: the dump did not parse (c.why), or the setting is named unresolved.
    assert.ok(c.why || c.programs.unresolved.includes(`justfile setting ${key}`), `${line}: ${JSON.stringify(c.programs?.unresolved)}`);
  }
});

// Every dump field the golden fixture leaves at its default value, each with the reason that is
// safe. A candidate could report such a field wrongly and still match the golden, so a field is
// listed here only if the reader never reads it, or if setting it already makes the reader refuse
// through another path that a test here checks. A new field, or one the reader starts to read, must
// be exercised in GOLDEN_FIXTURE or reviewed onto this list.
const UNEXERCISED = {
  doc: 'module doc: not behaviour (NOT_BEHAVIOUR)',
  groups: 'derived from attributes: not behaviour (NOT_BEHAVIOUR); any attribute already refuses the recipe',
  module_path: 'not behaviour (NOT_BEHAVIOUR)',
  warnings: 'not behaviour (NOT_BEHAVIOUR)',
  'recipes.*.parameters.*.flag': 'set only through [arg], whose attribute already refuses the recipe',
  'recipes.*.parameters.*.max': 'set only through [arg], whose attribute already refuses the recipe',
  'recipes.*.parameters.*.min': 'set only through [arg], whose attribute already refuses the recipe',
  'recipes.*.parameters.*.multiple': 'set only through [arg(multiple)], which needs `set lists`, a refused setting, and whose attribute refuses the recipe',
  'recipes.*.dependencies.*.star': 'a mapped dependency needs `set lists`, a setting the reader refuses (settings test)',
};

function unexercised(dump) {
  const seen = new Map();
  const note = (key, value) => {
    const set = !(value === false || value === null || value === '' || (Array.isArray(value) && value.length === 0) ||
      (value && typeof value === 'object' && !Array.isArray(value) && Object.keys(value).length === 0));
    seen.set(key, (seen.get(key) || false) || set);
  };
  for (const [key, value] of Object.entries(dump)) if (!['recipes', 'assignments', 'aliases', 'modules', 'settings'].includes(key)) note(key, value);
  for (const a of Object.values(dump.assignments)) for (const [k, v] of Object.entries(a)) note(`assignments.*.${k}`, v);
  for (const a of Object.values(dump.aliases)) for (const [k, v] of Object.entries(a)) note(`aliases.*.${k}`, v);
  for (const r of Object.values(dump.recipes)) {
    for (const [k, v] of Object.entries(r)) note(`recipes.*.${k}`, v);
    for (const param of r.parameters) for (const [k, v] of Object.entries(param)) note(`recipes.*.parameters.*.${k}`, v);
    for (const dep of r.dependencies) for (const [k, v] of Object.entries(dep)) note(`recipes.*.dependencies.*.${k}`, v);
  }
  return [...seen].filter(([, set]) => !set).map(([key]) => key).sort();
}

// Fields whose every value changes behaviour: each must appear in the golden, not just one.
const VARIANTS = { 'recipes.*.parameters.*.kind': ['plus', 'singular', 'star'] };

test('every value of an enumerated dump field appears in the golden', () => {
  const { dump } = JSON.parse(readFileSync(GOLDEN_PATH, 'utf8'));
  const kinds = new Set(Object.values(dump.recipes).flatMap(recipe => recipe.parameters.map(param => param.kind)));
  assert.deepEqual([...kinds].sort(), VARIANTS['recipes.*.parameters.*.kind']);
});

test('every dump field the golden fixture leaves at its default is reviewed as safe to leave so', () => {
  // Settings are exercised one by one by the settings test, not here.
  const { dump } = JSON.parse(readFileSync(GOLDEN_PATH, 'utf8'));
  assert.deepEqual(unexercised(dump), Object.keys(UNEXERCISED).sort());
});

// Every recipe attribute just 1.58.0 accepts on a shell recipe and keeps in the dump on Linux (an
// attribute for another OS drops the recipe, which the reader then cannot find). The reader refuses
// a reached member with any attribute, so a candidate that leaves one out of its dump (a
// [working-directory] above all) would let a nested call be inventoried in the wrong directory.
const ATTRIBUTES = ['confirm', 'confirm("sure?")', 'default', 'doc("d")', 'group("g")', 'linux', 'no-cd',
  'no-exit-message', 'no-quiet', 'positional-arguments', 'private', 'script', 'script("bash")', 'unix',
  'working-directory("sub")', 'parallel', 'metadata("m")', 'env("A", "b")'];

test('each recipe attribute, alone, makes the reader refuse the recipe that reaches a nested call', { skip }, () => {
  const texts = [
    ...ATTRIBUTES.map(attribute => `[${attribute}]\nstart:\n    just helper\nhelper:\n    echo hi\n`),
    '[script]\n[extension(".sh")]\nstart:\n    just helper\nhelper:\n    echo hi\n',
  ];
  for (const text of texts) {
    const c = recipeClosureFromText(text, 'start', { env, justBin: join(binDir, 'just') });
    assert.ok(c.why || c.programs.unresolved.includes('start'), `${text.split('\n')[0]}: ${JSON.stringify(c.programs?.unresolved)}`);
  }
});

// Every expression form just 1.58.0 dumps without a refused setting (the logical operators need
// `set lists`). A candidate that tagged one form as another (`+` as `/`, `shell()` as something
// else) would let the reader read a different expression; the golden holds each form once.
const EXPRESSION_TAGS = ['!=', '!~', '==', '=~', 'assert', 'call', 'concatenate', 'evaluate', 'format', 'if', 'join', 'variable'];

test('the golden holds every expression form', () => {
  const { dump } = JSON.parse(readFileSync(GOLDEN_PATH, 'utf8'));
  const found = new Set();
  const walk = value => {
    if (Array.isArray(value)) {
      if (EXPRESSION_TAGS.includes(value[0])) found.add(value[0]);
      value.forEach(walk);
    } else if (value && typeof value === 'object') Object.values(value).forEach(walk);
  };
  walk(dump);
  assert.deepEqual([...found].sort(), [...EXPRESSION_TAGS].sort());
});
