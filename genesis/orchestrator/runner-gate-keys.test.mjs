import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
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

test('a missing builder Node produces structured errors, one warning and an archive', t => {
  const cwd = mkdtempSync(join(tmpdir(), 'runner-gate-keys-jenkins-'));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const repo = fileURLToPath(new URL('../../', import.meta.url));
  const source = readFileSync(join(repo, 'genesis/orchestrator/Jenkinsfile'), 'utf8');
  assert.ok(source.indexOf("stage('Runner gate keys") > source.indexOf("stage('Execute Builds"));
  const methods = source.slice(source.indexOf('def runnerShadowInterruption('), source.indexOf('\npipeline {'));
  const bash = execFileSync('which', ['bash'], { encoding: 'utf8' }).trim();
  const mkdir = execFileSync('which', ['mkdir'], { encoding: 'utf8' }).trim();
  const bin = join(cwd, 'bin');
  mkdirSync(bin);
  symlinkSync(mkdir, join(bin, 'mkdir'));
  const env = { ...process.env, PATH: bin, GIT_COMMIT_FULL: 'b'.repeat(40) };
  const failed = spawnSync(bash, [join(repo, 'scripts/ci/runner-gate-keys.sh')], { cwd, env, encoding: 'utf8' });
  assert.equal(failed.status, 1);
  assert.equal(failed.stderr, '');
  assert.match(readFileSync(join(cwd, 'runner-gate-keys/collector-error.txt'), 'utf8'), /node is unavailable/);
  const mock = `
    def env = [NODE_NAME:'agent', EDGE_RUNNER_NODE:'edge', GIT_COMMIT_FULL:'built']
    def deadlines = [], warnings = [], archived = [], written = [:]
    def reason = new File('runner-gate-keys/collector-error.txt').text
    def binding = new Binding([env:env, timeout:{opts, body -> deadlines << opts.time; body()},
      container:{name, body -> body()}, dir:{name, body -> body()}, deleteDir:{},
      sh:{opts -> assert opts.returnStatus; return 1}, fileExists:{path -> true}, readFile:{path -> path.endsWith('runner-node.txt') ? 'edge' : reason},
      writeFile:{opts -> written[opts.file] = opts.text}, writeJSON:{opts -> written[opts.file] = opts.json},
      echo:{line -> warnings << line}, archiveArtifacts:{opts -> archived << opts.artifacts}])
    new GroovyShell(binding).evaluate(new File('methods.groovy').text + '\\narchiveRunnerGateKeys()')
    assert deadlines == [5, 4]
    assert warnings.size() == 1
    assert archived.size() == 1
    assert written['reading.json'].commit == 'built'
    assert written['reading.json'].runner == 'edge'
    for (p in ['eprfs', 'orchestrator']) {
      assert archived[0].contains(p + '-error.txt')
      assert written[p+'-error.txt'] == reason
      assert written['reading.json'].projects[p].unavailable == reason.trim()
    }
  `;
  writeFileSync(join(cwd, 'methods.groovy'), methods);
  writeFileSync(join(cwd, 'exercise.groovy'), mock);
  const classpath = join(repo, 'genesis/orchestrator/node_modules/npm-groovy-lint/lib/java/groovy/lib/*');
  execFileSync('java', ['-cp', classpath, 'groovy.ui.GroovyMain', 'exercise.groovy'], { cwd });
});
