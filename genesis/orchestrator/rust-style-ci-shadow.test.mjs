// The Rust Style Gate stage's selection shadow (rust-style-ci-shadow.sh, called by rust-style-ci.sh):
// one line before the paid run saying whether the rust-style gate's declared closure would have
// selected the stage, one after saying whether the paid result agrees, and nothing decided. Each
// scenario runs the real CI script over a fixture repository holding the real build-manifest.json;
// gate-steps.sh is a stub that records that the paid run happened and exits with a chosen status.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, unlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const HERE = dirname(fileURLToPath(import.meta.url));
const COPIED = ['rust-style-ci.sh', 'rust-style-build-env.sh', 'rust-style-ci-shadow.sh', 'build-manifest.json'];
const LINE = 'rust-style selection shadow: ';
const gitEnv = {
  GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_NOSYSTEM: '1',
  GIT_AUTHOR_NAME: 'Style fixture', GIT_AUTHOR_EMAIL: 'style@example.invalid',
  GIT_COMMITTER_NAME: 'Style fixture', GIT_COMMITTER_EMAIL: 'style@example.invalid',
};

function git(cwd, ...args) {
  const result = spawnSync('git', args, { cwd, encoding: 'utf8', env: { ...process.env, ...gitEnv } });
  assert.equal(result.status, 0, `git ${args.join(' ')}: ${result.stderr}`);
  return result.stdout.trim();
}

function put(root, rel, text) {
  mkdirSync(dirname(join(root, rel)), { recursive: true });
  writeFileSync(join(root, rel), text);
}

function commit(root, message) {
  git(root, 'add', '-A');
  git(root, 'commit', '-q', '--allow-empty', '-m', message);
  return git(root, 'rev-parse', 'HEAD');
}

/** A repository whose base commit holds the real CI scripts, the real manifest and one crate. */
function fixture(t) {
  const dir = mkdtempSync(join(tmpdir(), 'rust-style-shadow-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const root = join(dir, 'repo');
  mkdirSync(root);
  git(root, 'init', '-q', '-b', 'dev');
  for (const name of COPIED) put(root, `genesis/orchestrator/${name}`, readFileSync(join(HERE, name), 'utf8'));
  put(root, 'genesis/orchestrator/gate-steps.sh',
    'echo paid >> "$STYLE_TEST_MARKER"\nexit "${STYLE_TEST_PAID_RC:-0}"\n');
  put(root, 'crates/a/Cargo.toml', '[package]\nname = "a"\nversion = "0.1.0"\n');
  put(root, 'crates/a/src/lib.rs', 'pub fn a() {}\n');
  put(root, 'docs/readme.md', '# fixture\n');
  const base = commit(root, 'base');
  git(root, 'update-ref', 'refs/remotes/origin/dev', base);
  // node and rustup stubs keep the paid run from installing or downloading anything.
  const bin = join(dir, 'bin');
  mkdirSync(bin);
  for (const tool of ['node', 'rustup']) {
    writeFileSync(join(bin, tool), '#!/bin/sh\nexit 0\n');
    chmodSync(join(bin, tool), 0o755);
  }
  const marker = join(dir, 'paid');
  return { dir, root, base, bin, marker };
}

/** Run rust-style-ci.sh as the Jenkins stage does (no arguments); `inner` runs only the paid body. */
function run(fx, { rc = 0, env = {}, inner = false, cwd = fx.root } = {}) {
  if (existsSync(fx.marker)) unlinkSync(fx.marker);
  const result = spawnSync('bash', [join(fx.root, 'genesis/orchestrator/rust-style-ci.sh')], {
    cwd,
    encoding: 'utf8',
    env: {
      ...process.env, ...gitEnv,
      PATH: `${fx.bin}:${process.env.PATH}`,
      BRANCH_NAME: 'feature/style', CHANGE_TARGET: '', GIT_PREVIOUS_SUCCESSFUL_COMMIT: '',
      STYLE_TEST_MARKER: fx.marker, STYLE_TEST_PAID_RC: String(rc),
      RUST_STYLE_CI_PAID: inner ? '1' : '',
      ...env,
    },
  });
  const lines = result.stderr.split('\n').filter(line => line.startsWith(LINE)).map(line => line.slice(LINE.length));
  const paid = existsSync(fx.marker) ? readFileSync(fx.marker, 'utf8').split('\n').filter(Boolean).length : 0;
  return { status: result.status, lines, paid, stderr: result.stderr, stdout: result.stdout };
}

/** The shadow's two lines, and the stage's status equal to the paid body's own for rc 0 and 1. */
function assertStage(fx, verdictPattern, opts = {}) {
  let first = null;
  for (const rc of [0, 1]) {
    const today = run(fx, { ...opts, rc, inner: true });
    const staged = run(fx, { ...opts, rc });
    assert.equal(today.lines.length, 0, 'the paid body alone prints no shadow line');
    assert.equal(staged.status, today.status, `exit status unchanged: ${staged.stderr}`);
    assert.equal(staged.paid, today.paid, 'the paid run runs exactly as often as before');
    assert.equal(staged.stdout, today.stdout);
    assert.equal(staged.lines.length, 2, staged.stderr);
    assert.match(staged.lines[0], verdictPattern);
    first ??= staged;
    const word = staged.lines[0].split(' ')[0];
    if (word === 'would-skip' && staged.status !== 0) assert.match(staged.lines[1], /^DISAGREE \(would-skip; the paid run exited \d+\)$/);
    else assert.match(staged.lines[1], /^agree \(/);
  }
  return first;
}

const changeCases = [
  ['a .rs change', root => put(root, 'crates/a/src/lib.rs', 'pub fn a() { let _x = 1; }\n'), 'crates/a/src/lib.rs'],
  ['a Cargo.toml-only change', root => put(root, 'crates/a/Cargo.toml', '[package]\nname = "a"\nversion = "0.1.1"\n'), 'crates/a/Cargo.toml'],
  ['a clippy.toml-only change', root => put(root, 'crates/a/clippy.toml', 'msrv = "1.80"\n'), 'crates/a/clippy.toml'],
  ['a rustfmt.toml-only change', root => put(root, 'rustfmt.toml', 'max_width = 100\n'), 'rustfmt.toml'],
  ['a root .cargo/config.toml-only change', root => put(root, '.cargo/config.toml', '[build]\nincremental = false\n'), '.cargo/config.toml'],
  ['a governance-only change to the policy file', root => put(root, '.epr-meta/rust-style-policy.json', '{}\n'), '.epr-meta/rust-style-policy.json'],
  ['a governance-only change to a package manifest', root => put(root, 'crates/a/.epr-meta/manifest.md', '# a\n'), 'crates/a/.epr-meta/manifest.md'],
  ['a legacy single-file .epr-meta', root => put(root, 'crates/a/.epr-meta', 'rust-style-strict@1\n'), 'crates/a/.epr-meta'],
  ['a change to the policies the checker reads', root => put(root, '.claude/epr-meta/policies.yaml', 'x: 1\n'), '.claude/epr-meta/policies.yaml'],
  ["a change to the checker's buildProcess (the CI wrapper)", root => put(root, 'genesis/orchestrator/rust-style-ci.sh',
    `${readFileSync(join(root, 'genesis/orchestrator/rust-style-ci.sh'), 'utf8')}# fixture edit\n`), 'genesis/orchestrator/rust-style-ci.sh'],
  ["a change to the checker's buildProcess (its crate)", root => put(root, 'genesis/orchestrator/rust-style/Cargo.lock', 'version = 4\n'), 'genesis/orchestrator/rust-style/Cargo.lock'],
  ['a change to the manifest that declares the closure', root => put(root, 'genesis/orchestrator/build-manifest.json',
    `${readFileSync(join(root, 'genesis/orchestrator/build-manifest.json'), 'utf8')}\n`), 'genesis/orchestrator/build-manifest.json'],
];

test('nothing declared changed: would-skip, and a failed paid run is a DISAGREE line', t => {
  const fx = fixture(t);
  put(fx.root, 'docs/readme.md', '# fixture, edited\n');
  const head = commit(fx.root, 'docs only');
  const first = assertStage(fx, /^would-skip \(0 of the gate's declared paths changed in [0-9a-f]{12}\.\.[0-9a-f]{12}\)$/);
  assert.equal(first.lines[1], 'agree (would-skip; the paid run passed)');
  assert.ok(first.lines[0].includes(`${fx.base.slice(0, 12)}..${head.slice(0, 12)}`));
  const failed = run(fx, { rc: 1 });
  assert.equal(failed.status, 1);
  assert.equal(failed.lines[1], 'DISAGREE (would-skip; the paid run exited 1)');
});

for (const [name, change, path] of changeCases) {
  test(`${name}: would-run naming the path`, t => {
    const fx = fixture(t);
    change(fx.root);
    commit(fx.root, name);
    const first = assertStage(fx, new RegExp(`^would-run \\(1 changed in [0-9a-f]{12}\\.\\.[0-9a-f]{12}, first: ${path.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}\\)$`));
    assert.equal(first.lines[1], 'agree (would-run; the paid run exited 0)');
  });
}

test('a path changed and restored inside the range still counts, through the per-commit walk', t => {
  const fx = fixture(t);
  put(fx.root, 'crates/a/src/lib.rs', 'pub fn b() {}\n');
  commit(fx.root, 'change');
  put(fx.root, 'crates/a/src/lib.rs', 'pub fn a() {}\n');
  commit(fx.root, 'restore');
  assertStage(fx, /^would-run \(1 changed in .*, first: crates\/a\/src\/lib\.rs\)$/);
});

test('the declared paths are read from the manifest entry, not from the script', t => {
  const fx = fixture(t);
  const manifestPath = join(fx.root, 'genesis/orchestrator/build-manifest.json');
  const manifest = JSON.parse(readFileSync(manifestPath, 'utf8'));
  manifest.gate.projects['rust-style'].inputs.sources = manifest.gate.projects['rust-style'].inputs.sources
    .filter(pattern => pattern !== '**/Cargo.toml');
  writeFileSync(manifestPath, `${JSON.stringify(manifest, null, 2)}\n`);
  const narrowed = commit(fx.root, 'narrow the declared closure');
  git(fx.root, 'update-ref', 'refs/remotes/origin/dev', narrowed);
  put(fx.root, 'crates/a/Cargo.toml', '[package]\nname = "a"\nversion = "0.2.0"\n');
  commit(fx.root, 'Cargo.toml only');
  assertStage(fx, /^would-skip \(0 of the gate's declared paths changed/);
});

test('missing baseline: unmeasured, counted as would-run, and the paid refusal keeps its status', t => {
  const fx = fixture(t);
  put(fx.root, 'docs/readme.md', '# edited\n');
  commit(fx.root, 'docs');
  // An integration job without a trusted successful commit.
  const integration = assertStage(fx, /^unmeasured \(no trusted baseline: Rust style UNMEASURED: integration job needs GIT_PREVIOUS_SUCCESSFUL_COMMIT/,
    { env: { BRANCH_NAME: 'dev' } });
  assert.equal(integration.status, 2);
  assert.equal(integration.paid, 0);
  assert.equal(integration.lines[1], 'agree (unmeasured counts as would-run; the paid run exited 2)');
  // A feature branch whose integration ref is absent.
  git(fx.root, 'update-ref', '-d', 'refs/remotes/origin/dev');
  const feature = assertStage(fx, /^unmeasured \(no trusted baseline: Rust style UNMEASURED: trusted baseline object missing/);
  assert.equal(feature.status, 2);
});

test('a baseline outside a shallow clone: unmeasured without fetching, and the paid run still fetches it', t => {
  const fx = fixture(t);
  put(fx.root, 'docs/readme.md', '# one\n');
  commit(fx.root, 'one');
  put(fx.root, 'docs/readme.md', '# two\n');
  commit(fx.root, 'two');
  const clone = join(fx.dir, 'clone');
  git(fx.dir, 'clone', '-q', '--depth', '1', '--no-local', `file://${fx.root}`, clone);
  const shallow = { ...fx, root: clone };
  const result = run(shallow, { env: { BRANCH_NAME: 'dev', GIT_PREVIOUS_SUCCESSFUL_COMMIT: fx.base } });
  assert.equal(result.status, 0, result.stderr);
  assert.equal(result.paid, 1, 'the paid run fetched the baseline and ran');
  assert.match(result.lines[0], /^unmeasured \(no trusted baseline: Rust style UNMEASURED: trusted baseline object missing/);
  assert.equal(result.lines[1], 'agree (unmeasured counts as would-run; the paid run exited 0)');
  assert.equal((result.stderr.match(/outside the shallow clone; fetching full history/g) || []).length, 1, 'only the paid run fetches');
});

test('an unreadable manifest: unmeasured, the stage unchanged', t => {
  const fx = fixture(t);
  put(fx.root, 'docs/other/build-manifest.json', '{ not json\n');
  commit(fx.root, 'broken manifest');
  assertStage(fx, /^unmeasured \(unreadable manifest docs\/other\/build-manifest\.json/);
});

test('no manifest declares rust-style, or two do: unmeasured', t => {
  const fx = fixture(t);
  const manifestPath = join(fx.root, 'genesis/orchestrator/build-manifest.json');
  const manifest = JSON.parse(readFileSync(manifestPath, 'utf8'));
  const entry = manifest.gate.projects['rust-style'];
  put(fx.root, 'docs/build-manifest.json', `${JSON.stringify({ gate: { projects: { 'rust-style': entry } } })}\n`);
  commit(fx.root, 'second declaration');
  assertStage(fx, /^unmeasured \(gate project rust-style is declared in both /);
  delete manifest.gate.projects['rust-style'];
  writeFileSync(manifestPath, `${JSON.stringify(manifest)}\n`);
  unlinkSync(join(fx.root, 'docs/build-manifest.json'));
  commit(fx.root, 'no declaration');
  assertStage(fx, /^unmeasured \(no tracked build-manifest\.json declares gate project rust-style\)$/);
});

test('the shadow failing or missing never changes the stage', t => {
  const fx = fixture(t);
  put(fx.root, 'docs/readme.md', '# edited\n');
  commit(fx.root, 'docs');
  const shadow = join(fx.root, 'genesis/orchestrator/rust-style-ci-shadow.sh');
  // A shadow that fails loudly and prints garbage.
  writeFileSync(shadow, 'echo garbage; echo boom >&2; exit 7\n');
  for (const rc of [0, 1, 3]) {
    const today = run(fx, { rc, inner: true });
    const staged = run(fx, { rc });
    assert.equal(staged.status, today.status);
    assert.equal(staged.status, rc);
    assert.equal(staged.paid, 1);
  }
  // perl absent from PATH: the shadow says so and the stage is unchanged.
  writeFileSync(shadow, readFileSync(join(HERE, 'rust-style-ci-shadow.sh'), 'utf8'));
  const noPerl = join(fx.dir, 'noperl');
  mkdirSync(noPerl);
  for (const tool of ['bash', 'git', 'mktemp', 'grep', 'tail', 'rm', 'dirname', 'cat']) {
    const found = spawnSync('bash', ['-c', `command -v ${tool}`], { encoding: 'utf8' }).stdout.trim();
    if (found) spawnSync('ln', ['-s', found, join(noPerl, tool)]);
  }
  const withoutPerl = assertStage(fx, /^unmeasured \(perl is not installed\)$/, { env: { PATH: `${fx.bin}:${noPerl}` } });
  assert.equal(withoutPerl.status, 0);
  // The shadow missing entirely.
  unlinkSync(shadow);
  for (const rc of [0, 1]) {
    const staged = run(fx, { rc });
    assert.equal(staged.status, rc);
    assert.equal(staged.paid, 1);
    assert.deepEqual(staged.lines, ['unmeasured (rust-style-ci-shadow.sh is missing)']);
  }
});

test('--print-base and --print-shadow print no shadow line', t => {
  const fx = fixture(t);
  for (const arg of ['--print-base', '--print-shadow']) {
    const result = spawnSync('bash', [join(fx.root, 'genesis/orchestrator/rust-style-ci.sh'), arg], {
      cwd: fx.root, encoding: 'utf8',
      env: { ...process.env, ...gitEnv, BRANCH_NAME: 'feature/style', CHANGE_TARGET: '' },
    });
    assert.equal(result.status, 0, result.stderr);
    assert.ok(!result.stderr.includes(LINE));
  }
});

test('whole CI comparison predicts a skip only on the paid repeat, including the same baseline', async t => {
  const { observe } = await import('./ci-stage-shadow.mjs');
  const fx = fixture(t);
  const env = { JOB_NAME: 'fixture/dev', BUILD_NUMBER: '1' };
  const exec = (cmd, ...args) => cmd === 'git' ? git(fx.root, ...args) : cmd;
  let previous;
  const cases = [
    ['docs', root => put(root, 'docs/readme.md', '# edited')],
    ...changeCases.slice(0, 7),
    ['mixed', root => { put(root, 'docs/readme.md', '# mixed'); changeCases[0][1](root); put(root, 'other.rs', ''); }],
  ];
  for (const [label, edit] of cases) {
    edit(fx.root);
    env.GIT_COMMIT_FULL = commit(fx.root, label);
    for (const expected of ['would-run', 'would-skip']) {
      let pending;
      const lines = observe(env, fx.base, exec, () => previous, data => { pending = data; });
      assert.ok(lines[2].includes(expected), label + ': ' + lines[2]);
      const paid = run(fx);
      assert.equal(paid.paid, 1);
      assert.equal(paid.status, 0, paid.stderr);
      previous = pending;
      env.STAGE_PRIOR = env.BUILD_NUMBER;
      env.BUILD_NUMBER = String(Number(env.BUILD_NUMBER) + 1);
    }
  }
});

test('missing baseline prints five conservative decisions and preserves paid refusal, including with shadow off', t => {
  const fx = fixture(t);
  for (const mode of ['on', 'off']) {
    const result = run(fx, { env: { BUILD_NUMBER: '44', BRANCH_NAME: 'dev', CI_STAGE_SHADOW: mode } });
    assert.equal(result.status, 2);
    assert.equal(result.paid, 0);
    const lines = result.stdout.split('\n').filter(line => line.startsWith('ci-stage-shadow stage='));
    assert.equal(lines.length, mode === 'off' ? 0 : 5);
    assert.ok(lines.every(line => line.includes('would-run reason=observation-unavailable')));
  }
});

test('phase timing preserves verdict bytes and the original failure', () => {
  const result = spawnSync('bash', ['-c', `
    source "$1/rust-style-build-env.sh"
    RUST_STYLE_TIMING=1 style_phase scan bash -c 'printf verdict; exit 17'
  `, '_', HERE], { encoding: 'utf8' });
  assert.equal(result.stdout, 'verdict');
  assert.equal(result.status, 17);
  assert.match(result.stderr, /rust-style-time phase=scan rc=17 start=\d+\.\d+ end=\d+\.\d+/);
});

test('only validated checker bytes from the pinned producer are reusable', async t => {
  const { generateKeyPairSync, sign } = await import('node:crypto');
  const { offer, restore, closure } = await import('./rust-style/cache.mjs');
  const fx = fixture(t);
  const image = 'sha256:' + 'a'.repeat(64);
  const input = 'genesis/orchestrator/rust-style/Cargo.lock';
  for (const path of [input, '.cargo/config.toml', 'genesis/orchestrator/cargo-lint.mjs']) put(fx.root, path, 'one');
  const keyOf = (flags = '', tool = '1') =>
    closure(fx.root, image, { HOME: fx.dir, RUSTFLAGS: flags }, () => tool);
  const key = keyOf();
  const peer = fixture(t);
  for (const path of [input, '.cargo/config.toml', 'genesis/orchestrator/cargo-lint.mjs']) put(peer.root, path, 'one');
  const job = (root, id, extra = {}) => closure(root, image, {
    HOME: fx.dir, RUSTFLAGS: '', CARGO_TARGET_DIR: join(root, '.rust-style-target'),
    GIT_COMMIT: id, GIT_PREVIOUS_SUCCESSFUL_COMMIT: id, GIT_PREVIOUS_COMMIT: id,
    NODE_NAME: id, NODE_LABELS: id, HOSTNAME: id, ...extra,
  }, () => '1');
  assert.equal(job(fx.root, 'one'), job(peer.root, 'two'));
  for (const name of ['HOST', 'NODE_EXTRA_CA_CERTS', 'GIT_EXEC_PATH', 'CARGO_TARGET_DIR']) {
    assert.notEqual(job(fx.root, 'one'), job(fx.root, 'one', { [name]: 'other' }));
  }
  for (const name of ['NODE_OPTIONS', 'RUST_STYLE_SHADOW_BIN', 'GIT_CONFIG_GLOBAL', 'LD_PRELOAD']) {
    assert.throws(() => closure(fx.root, image, { HOME: fx.dir, [name]: 'changed' }, () => '1'), /override/);
  }
  assert.notEqual(key, closure(fx.root, image, { HOME: fx.dir, RUSTFLAGS: '', LIBRARY_PATH: 'changed' }, () => '1'));
  assert.notEqual(key, keyOf('changed'));
  assert.notEqual(key, keyOf('', '2'));
  put(fx.root, input, 'two');
  assert.notEqual(key, keyOf());
  const pair = generateKeyPairSync('ed25519');
  const pem = k => k.publicKey.export({ type: 'spki', format: 'pem' });
  const target = () => mkdtempSync(join(fx.dir, 'target-'));
  const load = (id = key, signer = pair, dest = target()) => restore(id, pem(signer), fx.dir, dest);
  assert.throws(() => load(), /ENOENT/);
  const names = ['epr-rust-style', 'epr-rust-style-checks', 'epr-rust-style-v2'];
  for (const name of names) put(fx.bin, name, name);
  const store = join(fx.dir, key);
  offer(key, fx.bin, store);
  assert.throws(() => load(), /ENOENT/);
  const manifest = readFileSync(join(store, 'manifest.json'));
  put(store, 'manifest.sig', sign(null, manifest, pair.privateKey));
  assert.throws(() => load(key, generateKeyPairSync('ed25519')), /untrusted/);
  const dest = target();
  load(key, pair, dest);
  for (const name of names) {
    assert.equal(readFileSync(join(dest, name), 'utf8'), name);
    // offer writes mode 0500. Replace the fixture as its directory owner
    // so the test exercises damaged bytes even without root privileges.
    const replace = bytes => {
      const path = join(store, name);
      unlinkSync(path);
      writeFileSync(path, bytes, { flag: 'wx', mode: 0o500 });
    };
    replace('broken');
    assert.throws(() => load(), /damaged/);
    replace(name);
  }
  put(store, 'manifest.json', manifest + ' ');
  assert.throws(() => load(), /untrusted/);
});

test('verified hits still scan v1, shadow and companion without cargo and retain the strongest exit', t => {
  const fx = fixture(t);
  for (const [tool, rc] of [['cargo', 99], ['epr-rust-style', 1], ['epr-rust-style-v2', 0], ['epr-rust-style-checks', 2]]) {
    put(fx.bin, tool, `#!/bin/sh\necho ${tool} >> "${fx.marker}"\necho ${tool}\nexit ${rc}\n`);
    chmodSync(join(fx.bin, tool), 0o755);
  }
  const result = spawnSync('bash', ['-c', `
    source "$1/rust-style-build-env.sh"
    style_validated_pair="$2/epr-rust-style"
    RUST_STYLE_SHADOW_V2=1 rust_style_reach "$1" "$style_validated_pair" --base HEAD --head HEAD
  `, '_', HERE, fx.bin], { encoding: 'utf8', env: { ...process.env, PATH: fx.bin + ':' + process.env.PATH } });
  assert.equal(result.status, 2, result.stderr);
  assert.equal(readFileSync(fx.marker, 'utf8'), 'epr-rust-style\nepr-rust-style-v2\nepr-rust-style-checks\n');
});
