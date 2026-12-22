// Independent cases of one test file, run a bounded number at a time, each child bounded in time.
import { spawn } from 'node:child_process';
import { availableParallelism } from 'node:os';

/** Lanes for one test file: half of what this process may use, from two to six. The runner already
 * runs other files beside it. availableParallelism() counts a cgroup CPU quota, which nproc does not. */
export const laneWidth = (available = availableParallelism()) => Math.max(2, Math.min(6, Math.floor(available / 2)));

/** `run(item, lane)` over `items` in `width` lanes; the results in item order. A lane runs one item at
 * a time, so a lane may own a fixture. Every started item settles before the first failure is thrown. */
export async function inLanes(items, width, run) {
  const results = new Array(items.length);
  const failures = [];
  let next = 0;
  await Promise.all(Array.from({ length: Math.min(width, items.length) }, async (_, lane) => {
    while (next < items.length && !failures.length) {
      const index = next++;
      try { results[index] = await run(items[index], lane); } catch (error) { failures.push({ index, error }); }
    }
  }));
  if (failures.length) throw failures.sort((a, b) => a.index - b.index)[0].error;
  return results;
}

/**
 * `command args`, answered when it closes its streams or at `timeout` ms, whichever is first:
 * `{ status, signal, stdout, stderr, timedOut }`. At the deadline the child's process group is killed
 * with SIGKILL and `status` is null whatever the child exited with, so a hung child never reads as
 * green: 'close' alone would wait for every descendant that holds a stream, and a SIGTERM may be
 * ignored. The child leads its own group (detached), so nothing outside it is signalled. A descendant
 * that left the group is not killed: it cannot hold the answer, which the timer gives, and the
 * streams are destroyed so that it cannot keep this process alive either.
 * Rejects when the command cannot start.
 */
export function runBounded(command, args, { timeout, input = '', ...options }) {
  return new Promise((resolve, reject) => {
    const child = spawn(command, args, { ...options, detached: true, stdio: ['pipe', 'pipe', 'pipe'] });
    const out = { stdout: '', stderr: '' };
    for (const name of ['stdout', 'stderr']) child[name].setEncoding('utf8').on('data', text => { out[name] += text; });
    const timer = setTimeout(() => {
      try { process.kill(-child.pid, 'SIGKILL'); } catch { /* the whole group has exited */ }
      for (const stream of child.stdio) stream.destroy();
      out.stderr += `\n[test] ${command} timed out after ${timeout} ms and was killed\n`;
      resolve({ status: null, signal: 'SIGKILL', ...out, timedOut: true });
    }, timeout);
    child.once('error', error => { clearTimeout(timer); reject(error); });
    child.once('close', (status, signal) => { clearTimeout(timer); resolve({ status, signal, ...out, timedOut: false }); });
    child.stdin.on('error', () => {}); // a child that exits without reading closes this pipe
    child.stdin.end(input);
  });
}
