import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, relative, resolve } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

import { HC_NOT_RUN_EXIT, runHcFixture } from './hc-shell-fixture.mjs';
import { walkGraph, walkGraphCi } from './graph-walker.mjs';
import { loadManifests } from './manifest-utils.mjs';
import { git } from './suite-inventory.mjs';
import { loadSuite, plan } from './suite-run.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../..');
const scriptsDir = 'app/elohim-app/scripts';
const scripts = join(root, scriptsDir);

function committedShellTests(cwd) {
  return git(['ls-tree', '-rz', '--name-only', 'HEAD', '--', scriptsDir], { cwd })
    .split('\0').filter(path => path.endsWith('.test.sh')).map(path => relative(scriptsDir, path)).sort();
}

function gatedScripts(suite) {
  return plan(suite, 'all').filter(step => step.runner === 'bash')
    .map(step => relative(scripts, resolve(here, step.args[0])))
    .filter(path => !path.startsWith('../') && path.endsWith('.test.sh'));
}

function assertShellInventory(cwd, listed) {
  // Reject missing, duplicate, stale and simultaneously gated/manual entries.
  assert.deepEqual(listed.sort(), committedShellTests(cwd),
    'list every committed shell test in a bash group or hcNotGated');
}

test('every committed shell test runs in the suite or names its environment, runner and trigger', () => {
  const suite = loadSuite();
  const gated = gatedScripts(suite);
  const exemptions = Object.entries(suite.hcNotGated);
  for (const [file, details] of exemptions) {
    for (const key of ['needs', 'runner', 'when']) {
      const value = details[key];
      assert.ok(typeof value === 'string' && value.trim() && !/[\r\n]/.test(value),
        file + ' needs one line for ' + key);
    }
  }
  assertShellInventory(root, [...gated, ...exemptions.map(([file]) => file)]);
});

test('hc-start.sh and nested shell fixtures select both local halves and preserve CI dispatch', () => {
  const manifests = loadManifests(resolve(here, '../..'));
  for (const path of ['app/elohim-app/scripts/hc-start.sh',
    'app/elohim-app/scripts/hc-example.test.sh', 'app/elohim-app/scripts/__tests__/nested/again/x.test.sh']) {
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

test('inventory follows HEAD across all subdirectories and ignores untracked files', t => {
  const dir = mkdtempSync(join(tmpdir(), 'shell-inventory-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const checkout = args => git(args, { cwd: dir });
  checkout(['init', '--quiet', '--template=']);
  const nested = join(dir, scriptsDir, 'nested', 'deep');
  mkdirSync(nested, { recursive: true });
  const tracked = join(nested, 'x.test.sh');
  writeFileSync(tracked, '');
  checkout(['add', '--', tracked]);
  checkout(['-c', 'user.name=fixture', '-c', 'user.email=fixture@localhost', 'commit', '-qm', 'inventory']);
  rmSync(tracked);
  writeFileSync(join(nested, 'untracked.test.sh'), '');
  assert.throws(() => assertShellInventory(dir, []), /nested\/deep\/x\.test\.sh/);
  assertShellInventory(dir, ['nested/deep/x.test.sh']);
});

// Scan literal absolute paths conservatively, including generated shebangs, embedded
// Bash/Python and JavaScript command arguments. Bind exceptions to their surrounding
// syntax so permission to use an interpreter in a shebang cannot also launch it directly.
const absolutePathExceptions = [
  { path: '/usr/bin/env', before: '#!', after: ' bash', reason: 'Bash shebang resolves through the controlled PATH' },
  { path: '/bin/sh', before: '#!', reason: 'interpreter for the generated wrappers and the fake hc executable' },
  { path: '/bin/false', before: 'MONGOD_BIN=', reason: 'declared no-op mongod stub in the storage caller' },
  { path: '/bin/false', before: "MONGOD_BIN: '", reason: 'the same stub in the gate environment' },
  { path: '/dev/null', before: '>', reason: 'output redirection for deliberately quiet probes' },
  ...['/proc/{pid}/stat', '/proc/{caller.pid}/cmdline', '/proc/{child}/cmdline', '/proc/{child}/exe']
    .map(path => ({ path, before: "Path(f'", after: "')", reason: 'inspect the PID, command line or executable of a fixture-owned process' })),
  { path: '/membership', before: "*$'", after: '\\n', reason: 'suffix of the expected membership directory' },
  { path: '/f', before: "'logs'", after: "'", reason: 'Python pathlib division followed by a formatted filename' },
];

function unapprovedAbsolutePaths(source) {
  const findings = [];
  for (const [index, line] of source.split('\n').entries()) {
    if (/^\s*(?:#(?!!)|\/\/)/.test(line)) continue;
    const tokens = /(?:^|[\s'"`(=,!;\[<>|&])((?:\/[\w.+:@${}*?=-]+)+)/g;
    for (const match of line.matchAll(tokens)) {
      const path = match[1];
      const start = match.index + match[0].length - path.length;
      const allowed = absolutePathExceptions.some(rule => rule.path === path
        && line.slice(0, start).endsWith(rule.before) && line.slice(start + path.length).startsWith(rule.after ?? ''));
      if (!allowed) findings.push(`${index + 1}: ${path}`);
    }
  }
  return findings;
}

test('gated shell tests and fixture helpers use only declared absolute paths', () => {
  const files = [...gatedScripts(loadSuite()).map(path => join(scripts, path)),
    join(scripts, '__tests__/hc-test-report.sh'), join(here, 'hc-shell-fixture.mjs')];
  for (const file of files) {
    assert.deepEqual(unapprovedAbsolutePaths(readFileSync(file, 'utf8')), [], relative(root, file));
  }
  for (const line of ['exec /usr/bin/curl', '"/opt/tools/hidden"', "spawn('/bin/sh')", '#!/usr/bin/python3']) {
    assert.equal(unapprovedAbsolutePaths(line).length, 1, line);
  }
});

test('a tool that vanishes between the probe and the fixture is NOT RUN (73), never a red', t => {
  const dir = mkdtempSync(join(tmpdir(), 'hc-vanished-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const script = join(dir, 'hc-vanished.test.sh');
  writeFileSync(script, 'true\n');
  const messages = [];
  let spawned = false;
  const result = runHcFixture(script, {
    cwd: dir, env: { PATH: join(dir, 'bin-gone') }, probes: [['vanished-hc-tool', '--version']],
    report: line => messages.push(line), spawn: () => { spawned = true; return { status: 0 }; },
  });
  assert.equal(result.status, HC_NOT_RUN_EXIT);
  assert.equal(HC_NOT_RUN_EXIT, 73);
  assert.match(result.notRun, /vanished-hc-tool does not resolve on PATH at fixture time/);
  assert.match(messages.join('\n'), /NOT RUN: vanished-hc-tool/);
  assert.equal(spawned, false, 'the fixture does not start');
});
