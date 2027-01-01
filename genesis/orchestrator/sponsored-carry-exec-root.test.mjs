// Both programs as they are started, over the real execution-root comparison (gate-recipe-fixtures.mjs execRootFixture).
// The runner is a stand-in adapter whose candidate is hostile: it leaves its own green beside the supervisor's record.
import assert from 'node:assert/strict';
import test from 'node:test';
import { spawn, spawnSync } from 'node:child_process';
import { mkdirSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { PATH, commitFiles, execRootFixture, git, skip } from './gate-recipe-fixtures.mjs';
import { ENVIRONMENT, EVENT, carry, material, missRow } from './sponsored-carry-fixture.mjs';

const HERE = import.meta.dirname;
const project = 'schema-dna';
const DATA = 'elohim/holochain/dna/elohim/zomes/content_store_integrity/src/lib.rs';

test('a miss goes out and its red comes back, and a candidate that edits its gate is never run', { skip }, async t => {
  const { root, base } = execRootFixture(t);
  git(root, ['update-ref', 'refs/remotes/origin/dev', base]);
  git(root, ['switch', '-qc', 'self/one']);
  const commit = commitFiles(root, { [DATA]: 'candidate data\n' }, 'data only');
  const edited = commitFiles(root, { 'elohim/sdk/schemas/scripts/check-dna.mjs': 'process.exit(0);\n' }, 'the gate says yes');
  const other = `bafyrei${'f'.repeat(52)}`;
  const f = carry(t, { misses: [missRow(project, { commit }), missRow(project, { commit: edited, event: other })], grant: { projects: [project] } });

  const put = (name, text, mode) => { writeFileSync(join(f.dir, name), text, { mode }); return join(f.dir, name); };
  put('verified', JSON.stringify({ device: f.pins.device, issuedAtMs: 0, expiresAtMs: Date.now() + 600_000, misses: f.misses, means: '' }));
  put('granted', JSON.stringify({ status: 'verified', commitment: f.pins.grant, checks: [{ passed: true }], verifiedBound: f.bound }));
  writeFileSync(join(f.dir, 'head/current/epr'), `#!/bin/sh
case "$1 $2" in 'peer miss-verify') cat >/dev/null; exec cat '${f.dir}/verified';; 'flow carry') exec cat '${f.dir}/granted';; esac
exit 1
`, { mode: 0o755 });
  const box = join(f.dir, 'box');
  const adapter = put('adapter.mjs', `import { writeFileSync } from 'node:fs';
export const adapter = {
  measure: job => ({ material: ${JSON.stringify(material(project))}, execRootCommit: job.execRootCommit, environment: '${ENVIRONMENT}', gateChanged: false }),
  launch: () => {
    writeFileSync('${box}/0-candidate.carry', JSON.stringify({ result: 'SUCCESS', exitStatus: 0 }));
    return { runId: 'gate-worker#7' };
  },
  outcome: ({ runId }) => ({ runId, environment: '${ENVIRONMENT}', observedBy: 'container-runtime', ended: 'exited', exitCode: 101 }),
  stop: () => {},
};
`);
  const missRecord = put('export.json', f.missRecord);
  const pins = put('pins.json', JSON.stringify(f.pins));
  const config = put('config.json', JSON.stringify({ ...f.pins, execRoot: base, root, adapter, state: join(f.dir, 'state'), outbox: box,
    keyFile: put('key', f.service.privateKey.export({ type: 'pkcs8', format: 'pem' }), 0o600) }));
  mkdirSync(join(f.dir, 'home'));
  const env = { PATH, HOME: join(f.dir, 'home'), EPR_STORE: join(f.dir, 'head') };
  const supervise = event => {
    const r = spawnSync(process.execPath, [join(HERE, 'scripts/jenkins-supervisor.mjs'), '--config', config, '--miss-record', missRecord, '--event', event],
      { env, encoding: 'utf8', timeout: 50_000 });
    assert.ok(r.stdout, r.stderr);
    return { status: r.status, ...JSON.parse(r.stdout) };
  };

  const refused = supervise(other);
  assert.deepEqual([refused.status, refused.state], [1, 'declined'], JSON.stringify(refused));
  assert.match(refused.why, /^execution root: .*check-dna\.mjs/);
  assert.deepEqual(readdirSync(box), []);

  const waiter = spawn(process.execPath, [join(HERE, 'sponsored-carry.mjs'), 'wait', '--pins', pins, '--inbox', box, '--export', missRecord,
    '--event', EVENT, '--for', '50', '--root', root], { env, stdio: ['ignore', 'pipe', 'inherit'] });
  t.after(() => waiter.kill('SIGKILL'));
  let said = '';
  waiter.stdout.on('data', data => { said += data; });
  const ended = new Promise(done => waiter.on('close', done));
  const returned = supervise(EVENT);
  assert.deepEqual([returned.status, returned.state, returned.exitStatus], [0, 'returned', 101], JSON.stringify(returned));
  assert.equal(await ended, 1, said);
  assert.match(said, /0-candidate\.carry refused: its name is not its address/);
  assert.match(said, new RegExp(`${project} ${commit.slice(0, 9)} jenkins \\(human:someone\\) run gate-worker#7: red for this exact closure, exit 101`));
});
