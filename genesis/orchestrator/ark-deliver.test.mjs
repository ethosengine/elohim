// The landing's ark leg (ark-deliver.sh): what it registers, what it offers, and that every refusal
// is one line and exit 0. The real script runs in a scratch repository against stub programs that
// record how they were called.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const HERE = fileURLToPath(new URL('.', import.meta.url));
const SOURCE = 'c'.repeat(40);
const TRIPLE = 'x86_64-unknown-linux-gnu';
const RELEASE = 'bafkrstubarkrelease';
const OUTPUT = 'bafkrstubarkoutput';

const LOG = `const { appendFileSync, writeFileSync, mkdirSync } = require('node:fs');
const args = process.argv.slice(2);
appendFileSync(process.env.STUB_LOG, JSON.stringify({ args, commit: process.env.ARK_SOURCE_COMMIT ?? null,
  leaked: Object.keys(process.env).filter(name => process.env[name].includes('fixture-credential')),
  offline: process.env.CARGO_NET_OFFLINE ?? null, cflags: process.env.CFLAGS_x86_64_unknown_linux_gnu ?? null, install: process.env.RUSTUP_AUTO_INSTALL ?? null }) + '\\n');
const value = flag => args[args.indexOf(flag) + 1];
`;
const STUB_EPR = `#!/usr/bin/env node
${LOG}
if (args[3] === 'source-state') {
  if (process.env.STUB_NO_ARK) { console.error('REFUSED tool-unknown: ark'); process.exit(2); }
  console.log(JSON.stringify({ head: '${SOURCE}', clean: !process.env.STUB_DIRTY
    && !require('node:fs').existsSync(process.env.STUB_LOG + '.edited') }));
} else if (args[3] === 'ingest') {
  if (process.env.STUB_STORE_REFUSES) { console.error('REFUSED source-mismatch: another commit'); process.exit(2); }
  console.log(JSON.stringify({ cid: '${RELEASE}', bins: process.env.STUB_NAMES_NO_BIN ? undefined : { ark: '${OUTPUT}' } }));
} else if (args[1] === 'describe') writeFileSync(value('--out'), '{}');
else if (args[1] === 'key') console.log('bafkrstubinput');
else if (args[1] === 'put') console.log(JSON.stringify({ output: process.env.STUB_PUT_OUTPUT ?? '${OUTPUT}', crosses: true }));
`;
const STUB_CARGO = `#!/usr/bin/env node
${LOG}
if (process.env.STUB_BUILD_FAILS) { console.error('error: could not compile'); process.exit(101); }
mkdirSync(process.env.CARGO_TARGET_DIR + '/debug', { recursive: true });
writeFileSync(process.env.CARGO_TARGET_DIR + '/debug/ark', 'ark');
if (process.env.STUB_EDITED_IN_BUILD) writeFileSync(process.env.STUB_LOG + '.edited', '');
if (process.env.STUB_COMMIT_IN_BUILD) require('node:child_process').execFileSync('git', ['-c', 'user.name=t',
  '-c', 'user.email=t@t', '-c', 'commit.gpgsign=false', '-c', 'core.hooksPath=/dev/null', 'commit', '-q', '--allow-empty', '-m', 'next']);
`;

function deliver(t, { workspaces = ['elohim/eprfs'], env = {}, landing } = {}) {
  const dir = mkdtempSync(join(tmpdir(), 'ark-deliver-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const repo = join(dir, 'repo');
  for (const path of ['genesis/orchestrator', 'genesis/agentic', 'elohim/ark']) mkdirSync(join(repo, path), { recursive: true });
  copyFileSync(join(HERE, 'ark-deliver.sh'), join(repo, 'genesis/orchestrator/ark-deliver.sh'));
  writeFileSync(join(repo, 'genesis/orchestrator/c-baseline.mjs'), '');
  // Names the device's epr, and notes the read when the runner's observation reaches it.
  writeFileSync(join(repo, 'genesis/orchestrator/device-epr.mjs'), `import { writeFileSync } from 'node:fs';
if (process.env.GATE_DEVICE_EPR_READS) writeFileSync(process.env.GATE_DEVICE_EPR_READS, 'read');
console.log(process.env.STUB_DEVICE_EPR);
`);
  writeFileSync(join(repo, 'genesis/agentic/pool-policy.json'), JSON.stringify({
    declared_targets: { [TRIPLE]: { isa: 'x86-64', cflags: '-march=x86-64', env: { CC_ENABLE_DEBUG_OUTPUT: '1' }, workspaces } },
  }));
  const stubs = join(dir, 'stubs');
  mkdirSync(stubs);
  for (const [name, body] of [['epr', STUB_EPR], ['cargo', STUB_CARGO],
    ['rustc', `#!/bin/sh\necho 'host: ${TRIPLE}'\n`]]) {
    writeFileSync(join(stubs, name), body);
    chmodSync(join(stubs, name), 0o755);
  }
  const clean = Object.fromEntries(Object.entries(process.env)
    .filter(([name]) => !/^(GIT_|CARGO_|RUST|C(XX)?FLAGS|ARK_|EPR_|GATE_)/.test(name)));
  const git = (...args) => spawnSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@t', '-c', 'commit.gpgsign=false',
    '-c', 'core.hooksPath=/dev/null', ...args], { cwd: repo, env: clean, encoding: 'utf8' });
  git('init', '-q');
  git('add', '.');
  git('commit', '-qm', 'fixture');
  const head = git('rev-parse', 'HEAD').stdout.trim();
  const log = join(dir, 'calls.log');
  const run = spawnSync('bash', ['genesis/orchestrator/ark-deliver.sh', landing ?? head], {
    cwd: repo, encoding: 'utf8',
    env: { ...clean, PATH: `${stubs}:${process.env.PATH}`, EPR_PRODUCER_BIN: join(stubs, 'epr'), STUB_DEVICE_EPR: join(stubs, 'epr'),
      CARGO_TARGET_DIR: join(dir, 'slot'), STUB_LOG: log, ...env },
  });
  const calls = existsSync(log) ? readFileSync(log, 'utf8').trim().split('\n').map(line => JSON.parse(line)) : [];
  return { head, calls, status: run.status, lines: run.stdout.trim().split('\n') };
}
const flag = (call, name) => call.args[call.args.indexOf(name) + 1];

test('a landed ark is built from its source commit and registered under it', t => {
  const { calls, status, lines, head } = deliver(t);
  assert.equal(status, 0);
  const build = calls.find(call => call.args[0] === 'build');
  assert.deepEqual(build.args.slice(0, 6), ['build', '--locked', '-p', 'elohim-ark', '--bin', 'ark']);
  assert.equal(build.commit, SOURCE);
  const ingest = calls.find(call => call.args[3] === 'ingest');
  assert.deepEqual(ingest.args.slice(0, 3), ['bin', '--tool', 'ark']);
  assert.equal(flag(ingest, '--source-commit'), SOURCE);
  assert.ok(lines[0].startsWith(`[ark] release ${RELEASE} registered, built from ${SOURCE.slice(0, 12)}`), lines[0]);
  assert.ok(lines[0].includes(head.slice(0, 12)));
  // With no C baseline declared for the workspace a sibling would refuse it, so nothing is offered.
  assert.equal(calls.some(call => call.args[0] === 'artifact'), false);
  assert.ok(lines[1].includes('not offered') && lines[1].includes('declares no C baseline for the elohim workspace'), lines[1]);
});

test('the device epr it drives is no read of the gate that runs it', t => {
  const reads = join(mkdtempSync(join(tmpdir(), 'ark-deliver-reads-')), 'reads');
  t.after(() => rmSync(join(reads, '..'), { recursive: true, force: true }));
  const { lines } = deliver(t, { env: { EPR_PRODUCER_BIN: '', GATE_DEVICE_EPR_READS: reads } });
  assert.ok(lines[0].startsWith(`[ark] release ${RELEASE} registered`), lines[0]);
  assert.equal(existsSync(reads), false);
});

test('with the C baseline of the workspace declared the release is offered to the other devices', t => {
  const { calls, status, lines, head } = deliver(t, { workspaces: ['elohim/eprfs', 'elohim'] });
  assert.equal(status, 0);
  assert.equal(calls.find(call => call.args[0] === 'build').cflags, '-march=x86-64');
  // describe resolves the whole workspace offline, so its crates are fetched first.
  const fetched = calls.findIndex(call => call.args[0] === 'fetch');
  const describe = calls.find(call => call.args[1] === 'describe');
  assert.ok(fetched >= 0 && fetched < calls.indexOf(describe));
  assert.equal(flag(describe, '--target-isa'), 'x86-64');
  assert.ok(describe.args.includes(`ARK_SOURCE_COMMIT=${SOURCE}`));
  const put = calls.find(call => call.args[1] === 'put');
  assert.equal(flag(put, '--release'), RELEASE);
  assert.equal(flag(put, '--release-bin'), 'ark');
  assert.equal(flag(put, '--commit'), head);
  assert.equal(flag(put, '--expect-output'), OUTPUT, 'put may record only the ingested bytes');
  assert.ok(put.args.includes('--cross'));
  assert.equal(lines.at(-1), `[ark] release ${RELEASE} offered to this person's other devices`);
});

test('no cargo downloads a toolchain, and the variable that says so stays out of the method', t => {
  // The hook and the gate runner export it too, so the script inherits it.
  const { calls } = deliver(t, { workspaces: ['elohim/eprfs', 'elohim'], env: { RUSTUP_AUTO_INSTALL: '0' } });
  const seen = name => calls.filter(call => call.args[0] === name || call.args[1] === name).map(call => call.install);
  assert.deepEqual([...seen('build'), ...seen('fetch'), ...seen('describe')], ['0', '0', '0']);
  assert.deepEqual([...seen('key'), ...seen('put')], [null, null]);
  const describe = calls.find(call => call.args[1] === 'describe');
  assert.equal(describe.args.some(arg => arg.startsWith('RUSTUP_AUTO_INSTALL')), false);
});

test('an ingest answer that names no bin pins no output, and the release is offered', t => {
  const { calls, lines } = deliver(t, { workspaces: ['elohim/eprfs', 'elohim'], env: { STUB_NAMES_NO_BIN: '1' } });
  assert.equal(calls.find(call => call.args[1] === 'put').args.includes('--expect-output'), false);
  assert.equal(lines.at(-1), `[ark] release ${RELEASE} offered to this person's other devices`);
});

test('an offline device stays offline, and a put of other bytes is not reported as an offer', t => {
  const offline = deliver(t, { workspaces: ['elohim/eprfs', 'elohim'], env: { CARGO_NET_OFFLINE: 'true' } });
  const seen = name => offline.calls.filter(call => call.args[0] === name || call.args[1] === name).map(call => call.offline);
  assert.deepEqual([...seen('build'), ...seen('fetch')], ['true', 'true']);
  assert.deepEqual([...seen('key'), ...seen('put')], [null, null]);
  assert.equal(offline.lines.at(-1), `[ark] release ${RELEASE} offered to this person's other devices`);
  const other = deliver(t, { workspaces: ['elohim/eprfs', 'elohim'], env: { STUB_PUT_OUTPUT: 'bafkrother' } });
  assert.match(other.lines.at(-1), /not offered .*put recorded bafkrother, not the ingested/);
});

test('both producers keep the same build variables', () => {
  const block = name => /\n# Only the CARGO_\* and RUST\*[^]*?\ndone\n/.exec(readFileSync(join(HERE, name), 'utf8'))?.[0];
  assert.ok(block('ark-deliver.sh'));
  assert.equal(block('ark-deliver.sh'), block('eprfs-produce.sh'));
});

// Row 327: the method records CARGO_* and RUST* values, and this person's other devices can read it.
test('a registry credential reaches neither the method nor any command, and the release is offered', t => {
  const { calls, lines } = deliver(t, { workspaces: ['elohim/eprfs', 'elohim'],
    env: { CARGO_REGISTRY_TOKEN: 'fixture-credential', CARGO_REGISTRY_PASSWORD: 'fixture-credential',
      RUST_UPLOAD_TOKEN: 'fixture-credential', CARGO_HTTP_PROXY: 'http://user:fixture-credential@proxy.invalid:8080',
      CARGO_REGISTRIES_X_KEY: 'fixture-credential', RUST_STYLE_TRIAL: '1', CARGO_PROFILE_DEV_DEBUG: '0' } });
  assert.equal(calls.some(call => call.args.some(arg =>
    /fixture-credential|CARGO_REGISTRY_|RUST_UPLOAD_TOKEN|CARGO_HTTP_PROXY/.test(arg))), false);
  assert.deepEqual(calls.flatMap(call => call.leaked), [], 'no command inherits a credential');
  const describe = calls.find(call => call.args[1] === 'describe');
  assert.deepEqual(describe.args.filter(arg => /^(CARGO_|RUST)/.test(arg)), ['CARGO_PROFILE_DEV_DEBUG=0']);
  assert.ok(lines.some(line => /^\[ark\] build variables unset and not recorded: .*CARGO_REGISTRIES_X_KEY/.test(line)));
  assert.equal(lines.some(line => line.includes('fixture-credential')), false);
  assert.equal(lines.at(-1), `[ark] release ${RELEASE} offered to this person's other devices`);
});

for (const [name, options, said] of [
  ['a device whose epr knows no ark tool', { env: { STUB_NO_ARK: '1' } }, 'tool-unknown: ark'],
  ['dirty sources', { env: { STUB_DIRTY: '1' } }, 'dirty'],
  ['a failed build', { env: { STUB_BUILD_FAILS: '1' } }, 'could not compile'],
  ['an edit while it was built', { env: { STUB_EDITED_IN_BUILD: '1' } }, 'changed while it was built'],
  ['another HEAD while it was built', { env: { STUB_COMMIT_IN_BUILD: '1' } }, 'changed while it was built'],
  ['a run outside the gate slot', { env: { CARGO_TARGET_DIR: '' } }, 'no gate slot'],
  ['a store that refuses it', { env: { STUB_STORE_REFUSES: '1' } }, 'source-mismatch'],
  ['a HEAD that is not the landing', { landing: 'd'.repeat(40) }, 'HEAD is not the landing commit'],
  ['the leg turned off', { env: { ARK_PRODUCER: 'off' } }, 'ARK_PRODUCER=off'],
]) {
  test(`${name} registers nothing, says why in one line and fails no push`, t => {
    const { status, lines } = deliver(t, options);
    assert.equal(status, 0);
    assert.equal(lines.length, 1);
    assert.ok(lines[0].startsWith('[ark] release not registered (') && lines[0].includes(said), lines[0]);
  });
}

// The gate's slot and pinned toolchain come from gate-runner alone: a second way to find a slot is
// how the registered bytes stopped being the tested ones in a linked worktree.
test('the landing runs it as a recipe of the ark gate', () => {
  const hook = readFileSync(join(HERE, '../../.husky/pre-push.bash'), 'utf8');
  const block = hook.slice(hook.indexOf('# ── Ark release ──'), hook.indexOf('# ── Ark release: end'));
  assert.match(block, /gate-runner\.mjs --target elohim-ark --recipe _ark-deliver/);
  assert.doesNotMatch(block, /bash genesis\/orchestrator\/ark-deliver\.sh/);
  assert.doesNotMatch(readFileSync(join(HERE, 'ark-deliver.sh'), 'utf8'), /cargo-pool|pool-lib/);
  assert.match(readFileSync(join(HERE, '../../justfile'), 'utf8'), /\n_ark-deliver:\n {4}bash genesis\/orchestrator\/ark-deliver\.sh /);
});
