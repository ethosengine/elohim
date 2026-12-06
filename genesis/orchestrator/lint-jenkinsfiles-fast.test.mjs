// scripts/lint-jenkinsfiles-fast.sh, remote phase: the Jenkins validator's answer decides whether a
// Jenkinsfile is red, and only a verdict does. A 5xx (the proxy or Jenkins unavailable) is a WARN and
// a skip, a 200 "successfully validated" is OK, a 200 with an error body is FAIL (exit 1), and an
// unreachable Jenkins is a warning and exit 0. Origin: on 2026-12-06 a one-minute 503 from the proxy
// in front of Jenkins (its /login had answered 200 just before) failed ten files in a dev landing; the
// 5xx skip had no test. A fake validator on 127.0.0.1 stands in for Jenkins; the CPS method-size hook
// runs for real over a tiny declarative pipeline.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, '../..');
const SCRIPT = join(HERE, 'scripts', 'lint-jenkinsfiles-fast.sh');
const PIPELINE = "pipeline {\n  agent any\n  stages {\n    stage('x') { steps { echo 'hi' } }\n  }\n}\n";

// A fake Jenkins: /login answers 200; the validator answers the given status and body.
async function jenkins(t, status, body) {
  const server = createServer((req, res) => {
    req.resume();
    if (req.url.startsWith('/login')) { res.writeHead(200).end('login'); return; }
    res.writeHead(status, { 'content-type': 'text/plain' }).end(body);
  });
  await new Promise(done => server.listen(0, '127.0.0.1', done));
  t.after(() => new Promise(done => server.close(done)));
  return `http://127.0.0.1:${server.address().port}`;
}

// Runs the script over one fresh Jenkinsfile; async so the in-process server can answer curl.
function lint(t, url) {
  const dir = mkdtempSync(join(tmpdir(), 'lint-jf-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const file = join(dir, 'Jenkinsfile');
  writeFileSync(file, PIPELINE);
  const env = { ...process.env, JENKINS_URL: url, LINT_CONNECT_TIMEOUT: '2', LINT_MAX_TIME: '5' };
  return new Promise((done, fail) => {
    const child = spawn('bash', [SCRIPT, file], { cwd: ROOT, env });
    let out = '';
    child.stdout.on('data', d => { out += d; });
    child.stderr.on('data', d => { out += d; });
    child.on('error', fail);
    child.on('close', status => done({ status, out }));
  });
}

test('a 503 from the validator is a skip, not a red (2026-12-06)', async t => {
  const r = await lint(t, await jenkins(t, 503, '<html>503 Service Unavailable</html>'));
  assert.equal(r.status, 0, r.out);
  assert.match(r.out, /WARN .*\(validator answered HTTP 503\) — skipping, CI will validate/);
  assert.doesNotMatch(r.out, /FAIL/);
});

test('a validated Jenkinsfile prints OK and exits 0', async t => {
  const r = await lint(t, await jenkins(t, 200, 'Jenkinsfile successfully validated.'));
  assert.equal(r.status, 0, r.out);
  assert.match(r.out, /\[jenkinsfile-lint\] OK /);
});

test('a 200 with an error body is still red', async t => {
  const r = await lint(t, await jenkins(t, 200, 'Errors encountered validating Jenkinsfile:\nWorkflowScript: 3: Expected a stage'));
  assert.equal(r.status, 1, r.out);
  assert.match(r.out, /\[jenkinsfile-lint\] FAIL /);
  assert.match(r.out, /Expected a stage/);
});

test('an unreachable Jenkins warns and exits 0', async t => {
  // Bind then close to get a port nothing listens on.
  const probe = createServer();
  await new Promise(done => probe.listen(0, '127.0.0.1', done));
  const port = probe.address().port;
  await new Promise(done => probe.close(done));
  const r = await lint(t, `http://127.0.0.1:${port}`);
  assert.equal(r.status, 0, r.out);
  // The login probe's 000 prints "000000" on a refused connection, so the
  // script's own "unreachable" branch is not what answers; the per-file curl failure (rc=7) does.
  assert.match(r.out, /(WARNING: Jenkins unreachable at .*|WARN .* \(curl rc=\d+\)) — skipping,? \(?CI will validate/);
  assert.doesNotMatch(r.out, /FAIL/);
});
