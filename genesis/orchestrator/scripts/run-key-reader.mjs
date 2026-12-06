// Each canonical reader invokes other tools. Stop the whole process group even when
// the reader exits early and one of its children still owns a pipe to the collector.
import { spawn } from 'node:child_process';

export function runKeyReader(reader, project, commit, deadline) {
  const child = spawn(process.execPath, [reader, project, commit], {
    detached: true, stdio: ['ignore', 'pipe', 'pipe'],
  });
  const killGroup = () => {
    if (!child.pid) return;
    try { process.kill(-child.pid, 'SIGKILL'); }
    catch (error) { if (error.code !== 'ESRCH') throw error; }
  };
  const terminate = () => { killGroup(); process.exit(143); };
  // The shell's OS deadline signals the collector even if Jenkins cannot cancel the step.
  process.once('SIGTERM', terminate);
  process.once('exit', killGroup);
  return new Promise(resolve => {
    let reason;
    const stdout = [], stderr = [];
    let received = 0;
    function stop(code) {
      reason = code;
      killGroup();
      child.stdout.destroy();
      child.stderr.destroy();
    }
    const timer = setTimeout(() => stop('READER_TIMEOUT (Error)'), Math.max(1, deadline - performance.now()));
    for (const [stream, chunks] of [[child.stdout, stdout], [child.stderr, stderr]]) {
      stream.on('data', chunk => {
        received += chunk.length;
        if (received > 8 * 1024 * 1024) stop('READER_OUTPUT_LIMIT (Error)');
        else chunks.push(chunk);
      });
    }
    child.once('error', () => { reason = 'READER_SPAWN_FAILED (Error)'; });
    child.once('close', status => {
      clearTimeout(timer);
      killGroup();
      process.off('SIGTERM', terminate);
      process.off('exit', killGroup);
      if (status !== 0 && !reason) reason = 'READER_EXIT (Error)';
      resolve({ reason, stdout: Buffer.concat(stdout), stderr: Buffer.concat(stderr) });
    });
  });
}
