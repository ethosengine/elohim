// Real Linux sessions, with the two production deadline callbacks fired on demand
// after the child announces setpgid and the project before it has saved its reading.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { killReaderSession } from './scripts/run-key-reader.mjs';

function running(pid) {
  try {
    const stat = readFileSync('/proc/' + pid + '/stat', 'utf8');
    return stat.slice(stat.lastIndexOf(')') + 2)[0] !== 'Z';
  } catch (error) {
    if (error.code === 'ENOENT') return false;
    throw error;
  }
}

async function until(check, message) {
  const deadline = performance.now() + 15_000;
  while (!check()) {
    assert.ok(performance.now() < deadline, message);
    await sleep(20);
  }
}

const script = fileURLToPath(new URL('./scripts/runner-gate-keys.mjs', import.meta.url));
for (const [stop, status] of [['reader timeout', 0], ['collector timeout', 124], ['SIGTERM', 143], ['exit', 42]]) {
  test(stop + ' cleans a reader session across process groups and preserves its sibling', { skip: process.platform !== 'linux' }, async t => {
    const cwd = mkdtempSync(join(tmpdir(), 'reader-sessions-'));
    t.after(() => rmSync(cwd, { recursive: true, force: true }));
    const python = execFileSync('which', ['python3'], { encoding: 'utf8' }).trim();
    const commit = 'a'.repeat(40);
    writeFileSync(join(cwd, 'git'), '#!/bin/sh\necho ' + commit + '\n', { mode: 0o755 });
    writeFileSync(join(cwd, 'worker.py'), `
import os, signal
os.setpgid(0, 0)
with open('identity.tmp', 'w') as f:
    f.write(f'{os.getpid()} {os.getpgrp()} {os.getsid(0)}')
os.rename('identity.tmp', 'identity')
while True: signal.pause()
`);
    const reader = join(cwd, 'genesis/docs/superpowers/specs/evidence/2026-12-05-jenkins-carrier/read-material.mjs');
    mkdirSync(dirname(reader), { recursive: true });
    writeFileSync(reader, `
      import { createHash } from 'node:crypto';
      import { spawn } from 'node:child_process';
      if (process.argv[2] === 'eprfs') {
        spawn(${JSON.stringify(python)}, ['worker.py'], { stdio: 'inherit' }).unref();
      } else {
        const data = 'unchanged bytes';
        process.stdout.write(data);
        console.error('doorway', createHash('sha256').update(data).digest('hex'));
      }
    `);
    writeFileSync(join(cwd, 'timers.mjs'), `
      let watchdog;
      const readers = [];
      const schedule = globalThis.setTimeout;
      globalThis.setTimeout = (fn, delay, ...args) => {
        if (delay === 60_000) watchdog = fn;
        else if (delay > 40_000 && delay <= 52_000) readers.push(fn);
        return schedule(fn, delay, ...args);
      };
      process.on('message', message => {
        if (message === 'exit') process.exit(42);
        if (message === 'collector timeout') watchdog();
        if (message === 'reader timeout') for (const callback of readers) callback();
      });
      process.channel.unref();
    `);
    const sibling = spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)'], { detached: true, stdio: 'ignore' });
    t.after(() => sibling.kill('SIGKILL'));
    const child = spawn(process.execPath, ['--import', join(cwd, 'timers.mjs'), script, commit, 'out'], {
      cwd, env: { ...process.env, PATH: cwd, BUILD_NUMBER: '3' }, stdio: ['ignore', 'ignore', 'inherit', 'ipc'],
    });
    t.after(() => child.kill('SIGTERM'));
    const exited = once(child, 'exit');
    const identity = join(cwd, 'identity');
    await until(() => existsSync(identity) && existsSync(join(cwd, 'out/doorway.json')),
      'reader group and successful sibling artifact should be ready');
    const [pid, group, session] = readFileSync(identity, 'utf8').split(' ').map(Number);
    t.after(() => { if (running(pid)) process.kill(pid, 'SIGKILL'); });
    assert.equal(pid, group);
    assert.notEqual(group, session);
    assert.notEqual(session, sibling.pid);
    assert.ok(running(pid));
    if (stop === 'SIGTERM') child.kill('SIGTERM');
    else child.send(stop);
    assert.deepEqual(await exited, [status, null]);
    await until(() => !running(pid), 'reader descendant survived session cleanup');
    assert.ok(running(sibling.pid), 'sibling session survived cleanup');
    assert.equal(readFileSync(join(cwd, 'out/doorway.json'), 'utf8'), 'unchanged bytes');
    if (stop === 'reader timeout') assert.equal(readFileSync(join(cwd, 'out/eprfs-error.txt'), 'utf8').trim(), 'READER_TIMEOUT (Error)');
  });
}

function procFixture(t) {
  const proc = mkdtempSync(join(tmpdir(), 'reader-proc-'));
  t.after(() => rmSync(proc, { recursive: true, force: true }));
  function write(pid, group, sid, start) {
    mkdirSync(join(proc, String(pid)), { recursive: true });
    const fields = ['S', 1, group, sid, ...Array(15).fill(0), start, 0];
    writeFileSync(join(proc, String(pid), 'stat'), `${pid} (name ) with spaces) ${fields.join(' ')}\n`);
  }
  return { proc, write };
}

test('a reused leader PID cancels cleanup, even if the replacement session has the same ID', t => {
  const { proc, write } = procFixture(t);
  write(100, 100, 100, 1001);
  write(110, 110, 100, 1011);
  const signals = [];
  killReaderSession(100, '1000', { proc, signal: group => signals.push(group) });
  assert.deepEqual(signals, []);
});

test('a gone leader permits only observed member groups; a reused PID between passes stops cleanup', t => {
  const { proc, write } = procFixture(t);
  write(110, 110, 100, 1011);
  write(200, 200, 200, 2000);
  const signals = [];
  killReaderSession(100, '1000', { proc, signal(group) {
    signals.push(group);
    write(100, 100, 100, 2001); // another process acquired the original numeric PID
    write(120, 120, 100, 2002);
  } });
  assert.deepEqual(signals, [110]);
});

test('session cleanup stops after twenty passes or two seconds while groups continue appearing', t => {
  for (const millisecondsPerSignal of [0, 500]) {
    const { proc, write } = procFixture(t);
    write(100, 100, 100, 1000);
    let elapsed = 0, count = 0;
    killReaderSession(100, '1000', { proc, now: () => elapsed, signal() {
      count++;
      write(100 + count, 100 + count, 100, 1000 + count);
      elapsed += millisecondsPerSignal;
    } });
    assert.equal(count, millisecondsPerSignal ? 4 : 20);
  }
});
