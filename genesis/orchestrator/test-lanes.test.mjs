// runBounded (test-lanes.mjs): a hung child ends at its deadline and never reads as an exit status.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { laneWidth, runBounded } from './test-lanes.mjs';

test('one file takes half of what the process may use, from two lanes to six', () => {
  assert.deepEqual([1, 4, 8, 10, 24].map(cores => laneWidth(cores)), [2, 2, 4, 5, 6]);
  assert.ok(laneWidth() >= 2 && laneWidth() <= 6);
});

const elapsed = async run => { const from = Date.now(); return { r: await run(), ms: Date.now() - from }; };
const gone = async pid => {
  for (const end = Date.now() + 5000; Date.now() < end; await new Promise(done => setTimeout(done, 25))) {
    try { process.kill(pid, 0); } catch (error) { return error.code === 'ESRCH'; }
  }
  return false;
};

test('a child that ends in time keeps its status, streams and input, and is no timeout', async () => {
  const r = await runBounded('bash', ['-c', 'cat; echo err >&2; exit 7'], { timeout: 20000, input: 'in\n' });
  assert.deepEqual(r, { status: 7, signal: null, stdout: 'in\n', stderr: 'err\n', timedOut: false });
  const killed = await runBounded('bash', ['-c', 'kill -KILL $$'], { timeout: 20000 });
  assert.deepEqual([killed.status, killed.signal, killed.timedOut], [null, 'SIGKILL', false]);
});

test('a sleeping grandchild that holds the pipes ends at the deadline, red, whether or not its parent exited 0', async () => {
  for (const [name, script] of [
    ['parent waits', 'sleep 30 & echo $!; wait'],
    ['parent exited 0', 'sleep 30 & echo $!; exit 0'],
  ]) {
    const { r, ms } = await elapsed(() => runBounded('bash', ['-c', script], { timeout: 700 }));
    assert.deepEqual([r.status, r.timedOut], [null, true], name);
    assert.ok(ms >= 650 && ms < 8000, `${name}: ${ms} ms`);
    assert.match(r.stdout, /^\d+\n$/, `${name}: what was printed before the deadline is kept`);
    assert.ok(await gone(Number(r.stdout)), `${name}: the grandchild was killed`);
    assert.match(r.stderr, /timed out after 700 ms/, `${name}: the output says why`);
  }
});

test('a child that ignores TERM and would exit 0 later is red at the deadline, and is dead', async () => {
  const { r, ms } = await elapsed(() => runBounded('bash',
    ['-c', "trap '' TERM; echo $$; for i in $(seq 200); do sleep 0.1; done; echo late; exit 0"], { timeout: 700 }));
  assert.deepEqual([r.status, r.timedOut], [null, true]);
  assert.match(r.stdout, /^\d+\n$/, 'it never reached its exit 0');
  assert.ok(ms < 8000, `${ms} ms`);
  assert.ok(await gone(Number(r.stdout)), 'SIGKILL ended it');
});

test('a grandchild outside the process group cannot hold the answer past the deadline', async () => {
  const { r, ms } = await elapsed(() => runBounded('setsid', ['--fork', 'sleep', '3'], { timeout: 700 }));
  assert.deepEqual([r.status, r.timedOut], [null, true]);
  assert.ok(ms < 2500, `${ms} ms`);
});

test('a grandchild outside the process group cannot keep the calling process alive', async () => {
  // Its own node process: the streams, if left open, would hold that process until the sleep ends.
  const script = `import { runBounded } from ${JSON.stringify(new URL('./test-lanes.mjs', import.meta.url).href)};
    const r = await runBounded('setsid', ['--fork', 'sleep', '12'], { timeout: 500 }); console.log(r.timedOut);`;
  const { r, ms } = await elapsed(() => runBounded(process.execPath, ['--input-type=module', '-e', script], { timeout: 20000 }));
  assert.deepEqual([r.status, r.stdout, r.timedOut], [0, 'true\n', false]);
  assert.ok(ms < 9000, `${ms} ms`);
});

test('a command that cannot start rejects', async () => {
  await assert.rejects(runBounded('/nonexistent/program', [], { timeout: 20000 }), { code: 'ENOENT' });
});
