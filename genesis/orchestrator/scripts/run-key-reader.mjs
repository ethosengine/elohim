// A detached Linux reader owns a session. Descendants may change process group;
// a child that creates a new session with setsid is beyond this cleanup boundary.
import { spawn } from 'node:child_process';
import { readdirSync, readFileSync } from 'node:fs';

function killGroup(id) {
  try { process.kill(-id, 'SIGKILL'); }
  catch (error) { if (error.code !== 'ESRCH') throw error; }
}

function killReaderSession(sid) {
  if (!sid) return; // spawn failed
  killGroup(sid);
  if (process.platform !== 'linux') return;

  // A process group cannot span sessions. Signal each discovered group as a
  // unit, then rescan for groups created during the first traversal.
  const signalled = new Set([sid]);
  let previousSize;
  do {
    previousSize = signalled.size;
    for (const pid of readdirSync('/proc')) {
      if (!/^\d+$/.test(pid)) continue;
      let stat;
      try { stat = readFileSync('/proc/' + pid + '/stat', 'utf8'); }
      catch (error) {
        if (['ENOENT', 'ESRCH', 'EACCES', 'EPERM'].includes(error.code)) continue;
        throw error;
      }
      // comm can contain spaces and parentheses. Fields 5 and 6 are pgrp and session.
      const [, , group, session] = stat.slice(stat.lastIndexOf(')') + 2).split(' ');
      if (Number(session) === sid && !signalled.has(Number(group))) {
        killGroup(Number(group));
        signalled.add(Number(group));
      }
    }
  } while (signalled.size !== previousSize);
}

export function runKeyReader(reader, project, commit, deadline) {
  return runReaderCommand(process.execPath, [reader, project, commit], deadline);
}

export function runReaderCommand(command, args, deadline) {
  const child = spawn(command, args, {
    detached: true, stdio: ['ignore', 'pipe', 'pipe'],
  });
  const cleanup = () => killReaderSession(child.pid);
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
