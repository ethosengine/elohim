import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

test('the shadow archives exact bytes and preserves a reading when the other project is unavailable', t => {
  const cwd = mkdtempSync(join(tmpdir(), 'runner-gate-keys-'));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const commit = 'a'.repeat(40);
  const script = fileURLToPath(new URL('./scripts/runner-gate-keys.mjs', import.meta.url));
  const reader = join(cwd, 'genesis/docs/superpowers/specs/evidence/2026-12-05-jenkins-carrier/read-material.mjs');
  mkdirSync(dirname(reader), { recursive: true });
  writeFileSync(join(cwd, 'git'), '#!/bin/sh\necho ' + commit + '\n', { mode: 0o755 });
  const material = '{"runner":"sample"}';
  writeFileSync(reader, `
    import { createHash } from 'node:crypto';
    const project = process.argv[2];
    if (project === 'eprfs') throw Error('missing compiler');
    const bytes = ${JSON.stringify(material)};
    console.error(project, createHash('sha256').update(bytes).digest('hex'));
    process.stdout.write(bytes);
  `);
  execFileSync(process.execPath, [script, commit, 'out'], { cwd, stdio: 'pipe',
    env: { ...process.env, PATH: cwd, EDGE_RUNNER_NODE: 'runner-one', NODE_NAME: 'pod-one' } });
  const report = JSON.parse(readFileSync(join(cwd, 'out/reading.json')));
  assert.equal(report.commit, commit);
  assert.equal(report.runner, 'runner-one');
  assert.equal(report.agent, 'pod-one');
  assert.match(report.projects.eprfs.unavailable, /missing compiler/);
  assert.equal(readFileSync(join(cwd, 'out/eprfs-error.txt'), 'utf8').trim(), report.projects.eprfs.unavailable);
  assert.equal(readFileSync(join(cwd, 'out', report.projects.orchestrator.file), 'utf8'), material);
});
