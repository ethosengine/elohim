// The GroovyShell fixture exercises method control flow. Its mocked pipeline steps
// cannot observe Jenkins build-result changes or validate the declarative pipeline.
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import test from 'node:test';
import { runKeyReader } from './scripts/run-key-reader.mjs';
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
  const env = { ...process.env, PATH: cwd, EDGE_RUNNER_NODE: 'runner-one', NODE_NAME: 'pod-one' };
  const run = directory => spawnSync(process.execPath, [script, commit, directory], { cwd, env, encoding: 'utf8' });
  const partial = run('out');
  assert.equal(partial.status, 0, partial.stderr);
  assert.equal(partial.stderr, '');
  const report = JSON.parse(readFileSync(join(cwd, 'out/reading.json')));
  assert.equal(report.commit, commit);
  assert.equal(report.runner, 'runner-one');
  assert.equal(report.agent, 'pod-one');
  assert.equal(report.projects.eprfs.unavailable, 'READER_EXIT (Error)');
  assert.equal(readFileSync(join(cwd, 'out/eprfs-error.txt'), 'utf8').trim(), report.projects.eprfs.unavailable);
  assert.equal(readFileSync(join(cwd, 'out', report.projects.orchestrator.file), 'utf8'), material);
  writeFileSync(reader, "throw Error('private reader detail')");
  const bothFailed = run('both');
  assert.equal(bothFailed.status, 0, bothFailed.stderr);
  assert.equal(bothFailed.stderr, '');
  const failed = JSON.parse(readFileSync(join(cwd, 'both/reading.json')));
  for (const project of ['eprfs', 'orchestrator']) {
    assert.equal(failed.projects[project].unavailable, 'READER_EXIT (Error)');
    assert.equal(readFileSync(join(cwd, 'both', project + '-error.txt'), 'utf8'), 'READER_EXIT (Error)\n');
  }
});

test('the stage reports collection and archive outcomes with at most one warning', t => {
  const cwd = mkdtempSync(join(tmpdir(), 'runner-gate-keys-jenkins-'));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const repo = fileURLToPath(new URL('../../', import.meta.url));
  const source = readFileSync(join(repo, 'genesis/orchestrator/Jenkinsfile'), 'utf8');
  assert.ok(source.indexOf("stage('Runner gate keys") > source.indexOf("stage('Execute Builds"));
  const stage = source.slice(source.indexOf("stage('Runner gate keys"), source.indexOf("stage('Post Actual Build Graph"));
  assert.match(stage, /!env\.CHANGE_ID && env\.BRANCH_NAME == 'dev' && env\.SKIP_CI != 'true'/);
  const methods = source.slice(source.indexOf('def runnerShadowOwnTimeout('), source.indexOf('\npipeline {'));
  const bash = execFileSync('which', ['bash'], { encoding: 'utf8' }).trim();
  const mkdir = execFileSync('which', ['mkdir'], { encoding: 'utf8' }).trim();
  const bin = join(cwd, 'bin');
  mkdirSync(bin);
  symlinkSync(mkdir, join(bin, 'mkdir'));
  const env = { ...process.env, PATH: bin, GIT_COMMIT_FULL: 'b'.repeat(40) };
  symlinkSync(execFileSync('which', ['rm'], { encoding: 'utf8' }).trim(), join(bin, 'rm'));
  mkdirSync(join(cwd, 'runner-gate-keys'));
  writeFileSync(join(cwd, 'runner-gate-keys/stale.json'), 'previous build');
  const timeout = execFileSync('which', ['timeout'], { encoding: 'utf8' }).trim();
  const failed = spawnSync(timeout, ['-k', '5', '70', bash, join(repo, 'scripts/ci/runner-gate-keys.sh'), '123'], { cwd, env, encoding: 'utf8' });
  assert.equal(failed.status, 1);
  assert.equal(existsSync(join(cwd, 'runner-gate-keys/stale.json')), false);
  assert.equal(readFileSync(join(cwd, 'runner-gate-keys/collection-id'), 'utf8'), '123\n');
  assert.equal(failed.stderr, '');
  assert.equal(readFileSync(join(cwd, 'runner-gate-keys/collector-error.txt'), 'utf8').trim(), 'NODE_UNAVAILABLE (CommandNotFound)');
  const mock = `
    // Count actual Pipeline step calls, including those in unexercised branches.
    // The coreutils timeout inside the shell command is a string literal.
    def ast = new org.codehaus.groovy.ast.builder.AstBuilder().buildFromString(
      org.codehaus.groovy.control.CompilePhase.CONVERSION, false, new File('methods.groovy').text)
    def method = ast.find { it instanceof org.codehaus.groovy.ast.ClassNode }
                    .getMethods('archiveRunnerGateKeys').first()
    def calls = []
    method.code.visit(new org.codehaus.groovy.ast.CodeVisitorSupport() {
      void visitMethodCallExpression(org.codehaus.groovy.ast.expr.MethodCallExpression call) {
        if (call.methodAsString == 'timeout') calls << call.lineNumber
        super.visitMethodCallExpression(call)
      }
    })
    assert calls.size() == 1 : "shadow must have just its outer Jenkins timeout (lines \${calls})"
    def env = [NODE_NAME:'agent', EDGE_RUNNER_NODE:'edge', GIT_COMMIT_FULL:'built']
    def reason = new File('runner-gate-keys/collector-error.txt').text
    def expectedEnv = new LinkedHashMap(env)
    def bounded = false
    for (collection in ['ok', 'project errors', 'interrupted', 'failed']) {
      for (archiveFails in [false, true]) {
        def deadlines = [], warnings = [], archived = [], written = [:]
        def report = [commit:'built', runner:'edge', projects:[:]]
        if (collection != 'project errors') report.projects.eprfs = [file:'eprfs.json', key:'example']
        if (collection == 'ok') report.projects.orchestrator = [file:'orchestrator.json', key:'example']
        def stamp
        def binding = new Binding([env:env, timeout:{opts, body -> assert opts.unit == 'SECONDS'; deadlines << opts.time; bounded = true; try { body() } finally { bounded = false }},
          container:{name, body -> body()}, dir:{name, body -> body()},
          sh:{opts ->
            assert opts.returnStatus
            def prefix = 'timeout -k 5 70 bash scripts/ci/runner-gate-keys.sh '
            assert opts.script.startsWith(prefix)
            stamp = opts.script.substring(prefix.size())
            assert stamp.isLong()
            if (collection == 'interrupted') throw new IOException('collector stopped')
            return collection == 'failed' ? 1 : 0
          },
          fileExists:{path ->
            if (path.endsWith('collector-error.txt')) return collection == 'failed'
            return path != 'reading.json' || collection != 'failed'
          }, readJSON:{opts -> report},
          readFile:{path ->
            if (path.endsWith('collection-id')) return stamp
            return path.endsWith('runner-node.txt') ? 'edge' : reason
          },
          writeFile:{opts -> written[opts.file] = opts.text}, writeJSON:{opts -> written[opts.file] = opts.json},
          echo:{line -> assert bounded; warnings << line}, archiveArtifacts:{opts ->
            assert !opts.fingerprint
            archived << opts.artifacts
            if (archiveFails) throw new IOException('private exception detail')
          }])
        new GroovyShell(binding).evaluate(new File('methods.groovy').text + '\\narchiveRunnerGateKeys()')
        assert env == expectedEnv
        assert deadlines == [90]
        assert written['reading.json'].stageSeconds >= 0
        if (collection == 'interrupted') {
          assert archived[0].contains('runner-gate-keys/eprfs.json')
          assert written['reading.json'].projects.eprfs.key == 'example'
          assert written['orchestrator-error.txt'].trim() == 'COLLECTION_INTERRUPTED (IOException)'
        }
        assert warnings.size() == ((archiveFails || collection != 'ok') ? 1 : 0)
        if (archiveFails) assert warnings[0].endsWith('Archive unavailable (IOException)')
        assert archived.size() == 1
        if (collection == 'failed') {
          assert written['reading.json'].commit == 'built'
          assert written['reading.json'].runner == 'edge'
          for (p in ['eprfs', 'orchestrator']) {
            assert archived[0].contains(p + '-error.txt')
            assert written[p+'-error.txt'] == reason
            assert written['reading.json'].projects[p].unavailable == reason.trim()
          }
        }
      }
    }
  `;
  const interruptions = `
    class ExceededTimeout {}
    class UserInterruption {}
    class FlowInterruptedException extends Exception {
      boolean actual = true
      def causes
      boolean isActualInterruption() { actual }
    }
    for (event in ['self', 'foreign', 'user', 'mixed']) {
      def failure = new FlowInterruptedException(causes: event == 'user' ? [new UserInterruption()] : [new ExceededTimeout()])
      if (event == 'mixed') failure.causes << new UserInterruption()
      boolean crossed = false, propagated = false
      def bindings = new Binding([timeout:{ opts, body ->
        try { body() } catch (FlowInterruptedException e) {
          crossed = true
          if (event in ['self', 'mixed']) e.actual = false
          throw e
        }
      }, container:{ name, body -> body() }, sh:{ opts -> throw failure }])
      try { new GroovyShell(bindings).evaluate(new File('methods.groovy').text + '\\narchiveRunnerGateKeys()') }
      catch (FlowInterruptedException e) { assert e.is(failure); propagated = true }
      assert crossed
      assert propagated == (event != 'self')
    }
  `;
  writeFileSync(join(cwd, 'methods.groovy'), methods);
  writeFileSync(join(cwd, 'exercise.groovy'), mock + interruptions);
  const classpath = join(repo, 'genesis/orchestrator/node_modules/npm-groovy-lint/lib/java/groovy/lib/*');
  execFileSync('java', ['-cp', classpath, 'groovy.ui.GroovyMain', 'exercise.groovy'], { cwd });
});

test('the reader deadline terminates a descendant holding a pipe after its parent exits', async t => {
  const cwd = mkdtempSync(join(tmpdir(), 'runner-gate-process-'));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const script = join(cwd, 'reader.mjs');
  const pidFile = join(cwd, 'descendant.pid');
  writeFileSync(script, `
    import { spawn } from 'node:child_process';
    spawn(process.execPath, ['-e', \`process.on('SIGTERM', () => {});
      require('node:fs').writeFileSync(process.argv[1], String(process.pid));
      setInterval(() => {}, 1000);\`, process.argv[2]], { stdio: 'inherit' }).unref();
  `);
  const result = await runKeyReader(script, pidFile, 'unused', performance.now() + 2000);
  assert.equal(result.reason, 'READER_TIMEOUT (Error)');
  const pid = Number(readFileSync(pidFile, 'utf8'));
  // SIGKILL can still be pending when the timeout returns. A zombie has exited even if PID 1
  // has yet to reap it. A surviving descendant keeps the assertion failing.
  await t.waitFor(() => {
    try {
      const stat = readFileSync('/proc/' + pid + '/stat', 'utf8');
      assert.equal(stat[stat.lastIndexOf(')') + 2], 'Z');
    } catch (error) {
      if (error.code !== 'ENOENT' && error.code !== 'ESRCH') throw error;
    }
  }, { interval: 10, timeout: 2000 });
});
