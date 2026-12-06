import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, dirname, join, relative, resolve } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

import { runHcFixture } from './hc-shell-fixture.mjs';
import { walkGraph, walkGraphCi } from './graph-walker.mjs';
import { loadManifests } from './manifest-utils.mjs';
import { loadSuite, plan } from './suite-run.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const scripts = resolve(here, '../../app/elohim-app/scripts');

test('every hc shell test runs in the suite or has a one-line reason for staying outside it', () => {
  const suite = loadSuite();
  const isHcTest = path => /^hc-.*\.test\.sh$/.test(basename(path));
  const discovered = readdirSync(scripts, { recursive: true, withFileTypes: true })
    .filter(entry => !entry.isDirectory() && isHcTest(entry.name))
    .map(entry => relative(scripts, resolve(entry.parentPath, entry.name)));
  const gated = plan(suite, 'all').filter(step => step.runner === 'bash')
    .map(step => relative(scripts, resolve(here, step.args[0])))
    .filter(path => !path.startsWith('../') && isHcTest(path));
  const exemptions = Object.entries(suite.hcNotGated);
  for (const [file, details] of exemptions) {
    for (const key of ['needs', 'runner']) {
      const value = details[key];
      assert.ok(typeof value === 'string' && value.trim() && !/[\r\n]/.test(value),
        file + ' needs one line for ' + key);
    }
  }
  // Comparing sorted lists also rejects duplicates, stale entries and exemptions for gated tests.
  assert.deepEqual([...gated, ...exemptions.map(([file]) => file)].sort(), discovered.sort(),
    'add each hc shell test to a bash group in suite-reads.json or to hcNotGated with its reason');
});

test('hc-start.sh and nested shell fixtures select both local halves and preserve CI dispatch', () => {
  const manifests = loadManifests(resolve(here, '../..'));
  for (const path of ['app/elohim-app/scripts/hc-start.sh',
    'app/elohim-app/scripts/hc-example.test.sh', 'app/elohim-app/scripts/__tests__/nested/again/hc-example.test.sh']) {
    const names = walkGraph(manifests, [path]).projects.map(p => p.name);
    for (const half of ['orchestrator', 'orchestrator-tree']) assert.ok(names.includes(half), path + ' must select ' + half);
    const ci = walkGraphCi(manifests, [path]);
    assert.deepEqual(ci.errors, []);
    assert.deepEqual(ci.pipelines, [], path + ' has no build dispatch');
  }
});

test('a failed or undeclared tool cannot be hidden by a passing shell fixture', t => {
  const dir = mkdtempSync(join(tmpdir(), 'hc-hidden-failure-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const script = join(dir, 'hc-tool-failure.test.sh');
  const run = (body, status, diagnostic) => {
    writeFileSync(script, body);
    const messages = [];
    const result = runHcFixture(script, {
      cwd: dir, env: process.env, probes: loadSuite().treeTools, report: line => messages.push(line),
      spawn: (cmd, args, options) => spawnSync(cmd, args, { ...options, stdio: 'pipe' }),
    });
    assert.equal(result.status, status);
    if (diagnostic) assert.match(messages.join('\n'), diagnostic);
    else assert.deepEqual(messages, []);
  };
  run('grep -q missing /dev/null || true', 0);
  run('stat "$HOME/absent" || true', 1, /stat exited 1/);
  run('python3 -c "raise RuntimeError()" || true', 1, /python3 exited 1/);
  run('undeclared_hc_fixture_tool || true', 1, /undeclared tool undeclared_hc_fixture_tool/);
});
