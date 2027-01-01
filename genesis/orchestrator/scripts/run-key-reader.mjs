// A detached Linux reader owns a session. Descendants may change process group;
// a child that creates a new session with setsid is beyond this cleanup boundary.
import { spawn } from 'node:child_process';
import { readdirSync, readFileSync } from 'node:fs';

function killGroup(id) {
  try { process.kill(-id, 'SIGKILL'); }
  catch (error) { if (error.code !== 'ESRCH') throw error; }
}

function procStat(pid, proc) {
  let stat;
  try { stat = readFileSync(proc + '/' + pid + '/stat', 'utf8'); }
  catch (error) {
    if (error.code === 'ENOENT' || error.code === 'ESRCH') return null;
    if (error.code === 'EACCES' || error.code === 'EPERM') return {}; // present, identity unknown
    throw error;
  }
  // comm can contain spaces and parentheses. pgrp, session and starttime are
  // fields 5, 6 and 22, with field 3 immediately after the final ') '.
  const fields = stat.slice(stat.lastIndexOf(')') + 2).split(' ');
  return { group: Number(fields[2]), sid: Number(fields[3]), start: fields[19] };
}

export function killReaderSession(sid, start, { proc = '/proc', signal = killGroup, now = () => performance.now() } = {}) {
  if (!sid || !start) return;
  const deadline = now() + 2000;
  const signalled = new Set();
  const stillOurs = () => {
    const leader = procStat(sid, proc);
    return leader === null || (leader.sid === sid && leader.start === start);
  };
  for (let pass = 0; pass < 20 && now() < deadline; pass++) {
    if (!stillOurs()) return;
    const previousSize = signalled.size;
    for (const pid of readdirSync(proc)) {
      if (now() >= deadline) return;
      if (!/^\d+$/.test(pid)) continue;
      const member = procStat(pid, proc);
      if (member?.sid !== sid || !member.start || signalled.has(member.group)) continue;
      // A live member pins its session and group even after the leader exits.
      // Recheck identity directly before signalling the observed group.
      if (!stillOurs()) return;
      const current = procStat(pid, proc);
      if (current?.start !== member.start || current.sid !== sid || current.group !== member.group) continue;
      signal(member.group);
      signalled.add(member.group);
    }
    if (signalled.size === previousSize) return;
  }
}

export function runKeyReader(reader, project, commit, deadline) {
  return runReaderCommand(process.execPath, [reader, project, commit], deadline);
}

/** Call at once after a detached spawn. The returned function kills whatever that session still holds. */
export function sessionCleanup(child) {
  // The synchronous snapshot precedes delivery of the child's exit event.
  const linux = process.platform === 'linux';
  const start = linux && child.pid ? procStat(child.pid, '/proc')?.start : null;
  return () => {
    if (linux) killReaderSession(child.pid, start);
    else if (child.pid && child.exitCode === null && child.signalCode === null) killGroup(child.pid);
  };
}

/** `options` may add cwd, env, uid and gid. */
export function runReaderCommand(command, args, deadline, options = {}) {
  const child = spawn(command, args, {
    ...options, detached: true, stdio: ['ignore', 'pipe', 'pipe'],
  });
  const cleanup = sessionCleanup(child);
  const terminate = () => process.exit(143); // exit handlers clean up every active reader
  process.once('SIGTERM', terminate);
  process.once('exit', cleanup);
  return new Promise(resolve => {
    const stdout = [], stderr = [];
    let received = 0, finished = false;
    function finish(reason) {
      if (finished) return;
      finished = true;
      clearTimeout(timer);
      cleanup();
      child.stdout.destroy();
      child.stderr.destroy();
      child.unref();
      process.off('SIGTERM', terminate);
      process.off('exit', cleanup);
      resolve({ reason, stdout: Buffer.concat(stdout), stderr: Buffer.concat(stderr) });
    }
    // Neither a stuck child nor an inherited pipe can make a timeout wait for 'close'.
    const timer = setTimeout(() => finish('READER_TIMEOUT (Error)'), Math.max(1, deadline - performance.now()));
    for (const [stream, chunks] of [[child.stdout, stdout], [child.stderr, stderr]]) {
      stream.on('data', chunk => {
        received += chunk.length;
        if (received > 8 * 1024 * 1024) finish('READER_OUTPUT_LIMIT (Error)');
        else chunks.push(chunk);
      });
    }
    child.once('error', () => finish('READER_SPAWN_FAILED (Error)'));
    child.once('close', status => finish(status === 0 ? undefined : 'READER_EXIT (Error)'));
  });
}
