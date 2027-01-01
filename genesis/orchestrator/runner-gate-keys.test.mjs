// The GroovyShell fixture exercises method control flow. Its mocked pipeline steps
// cannot observe Jenkins build-result changes or validate the declarative pipeline.
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, statSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import test from 'node:test';
import { runKeyReader } from './scripts/run-key-reader.mjs';
import { fileURLToPath } from 'node:url';

const PROJECTS = JSON.parse(readFileSync(new URL('./scripts/runner-gate-projects.json', import.meta.url), 'utf8'));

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
  assert.deepEqual(Object.keys(failed.projects).sort(), ['doorway', 'elohim-storage', 'eprfs', 'orchestrator', 'steward-node']);
  for (const project of PROJECTS) {
    assert.equal(typeof failed.projects[project].seconds, 'number');
    assert.equal(failed.projects[project].unavailable, 'READER_EXIT (Error)');
    assert.equal(readFileSync(join(cwd, 'both', project + '-error.txt'), 'utf8'), 'READER_EXIT (Error)\n');
  }
});

// A stand-in checkout whose reader is `body`, for the collector's own behaviour.
function collectorFixture(t, body, { head = 'a'.repeat(40), build = '3' } = {}) {
  const cwd = mkdtempSync(join(tmpdir(), 'runner-gate-collector-'));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const commit = 'a'.repeat(40);
  const reader = join(cwd, 'genesis/docs/superpowers/specs/evidence/2026-12-05-jenkins-carrier/read-material.mjs');
  mkdirSync(dirname(reader), { recursive: true });
  writeFileSync(join(cwd, 'git'), '#!/bin/sh\necho ' + head + '\n', { mode: 0o755 });
  writeFileSync(reader, body);
  const script = fileURLToPath(new URL('./scripts/runner-gate-keys.mjs', import.meta.url));
  const result = spawnSync(process.execPath, [script, commit, 'out', '8'], { cwd, env: { ...process.env, PATH: cwd, BUILD_NUMBER: build }, encoding: 'utf8' });
  assert.equal(result.status, 0, result.stderr);
  return { cwd, projects: JSON.parse(readFileSync(join(cwd, 'out/reading.json'), 'utf8')).projects };
}

test("each missing prerequisite keeps its own fixed reason and none of the reader's words", t => {
  const { projects } = collectorFixture(t, `
    const said = {
      doorway: 'unavailable (suite-run: module js-yaml is not installed in .; run: just dev prep)',
      eprfs: 'native evaluator /private/epr did not run (ENOENT)',
      'elohim-storage': 'offline native resolution fell back to the whole checkout; check rustc and restore the cache',
      orchestrator: 'suite-run: submodule elohim/rakia at 0 is in no object store here',
      'steward-node': 'toolchain pin 1.0 is not installed',
    };
    throw Error(said[process.argv[2]]);
  `);
  assert.deepEqual(Object.fromEntries(Object.entries(projects).map(([name, entry]) => [name, entry.unavailable])), {
    doorway: 'PACKAGE_MISSING (Error)', eprfs: 'EVALUATOR_UNAVAILABLE (Error)', 'elohim-storage': 'CRATES_UNAVAILABLE (Error)',
    orchestrator: 'SUBMODULE_UNAVAILABLE (Error)', 'steward-node': 'TOOLCHAIN_UNAVAILABLE (Error)',
  });
});

test('material is a key only from this commit, with the compiler, and with the digest its reader named', t => {
  const reader = (material, named = material) => `
    import { createHash } from 'node:crypto';
    console.error(process.argv[2], createHash('sha256').update(${JSON.stringify(named)}).digest('hex'));
    process.stdout.write(${JSON.stringify(material)});
  `;
  const all = (fixture, reason) => {
    for (const name of PROJECTS) {
      assert.equal(fixture.projects[name].unavailable, reason);
      assert.equal(fixture.projects[name].key, undefined);
    }
  };
  all(collectorFixture(t, reader('{"rustc":null}')), 'TOOLCHAIN_UNAVAILABLE (Error)');
  all(collectorFixture(t, reader('{"rustc":"one"}', 'other')), 'MATERIAL_UNVERIFIED (Error)');
  all(collectorFixture(t, reader('{"rustc":"one"}'), { head: 'b'.repeat(40) }), 'CHECKOUT_MISMATCH (Error)');
});

for (const [build, lead] of [['3', null], ['4', PROJECTS.at(-1)], ['5', PROJECTS.at(-2)]]) test(`build ${build} reads one project at a time, ${lead ?? 'in list order'} first, and a last one that hangs costs only itself`, t => {
  const order = lead ? [lead, ...PROJECTS.filter(name => name !== lead)] : PROJECTS;
  const last = order.at(-1);
  const { cwd, projects } = collectorFixture(t, `
    import { createHash } from 'node:crypto';
    import { appendFileSync } from 'node:fs';
    const project = process.argv[2];
    appendFileSync('order', '+' + project + ' ');
    await new Promise(done => setTimeout(done, project === ${JSON.stringify(last)} ? 60_000 : 200));
    appendFileSync('order', '- ');
    console.error(project, createHash('sha256').update(project).digest('hex'));
    process.stdout.write(project);
  `, { build });
  for (const name of order.slice(0, -1)) assert.equal(projects[name].file, name + '.json');
  assert.equal(projects[last].unavailable, 'READER_TIMEOUT (Error)');
  assert.equal(readFileSync(join(cwd, 'order'), 'utf8'), order.map(name => '+' + name + ' ').join('- '));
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
  const failed = spawnSync(timeout, ['-k', '5', '90', bash, join(repo, 'scripts/ci/runner-gate-keys.sh'), '123'], { cwd, env, encoding: 'utf8' });
  assert.equal(failed.status, 1);
  assert.equal(existsSync(join(cwd, 'runner-gate-keys/stale.json')), false);
  assert.equal(readFileSync(join(cwd, 'runner-gate-keys/collection-id'), 'utf8'), '123\n');
  assert.equal(failed.stderr, '');
  assert.equal(readFileSync(join(cwd, 'runner-gate-keys/collector-error.txt'), 'utf8').trim(), 'NODE_UNAVAILABLE (CommandNotFound)');
  const names = JSON.stringify(PROJECTS).replaceAll('"', "'");
  const mock = `
    def names = ${names}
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
    for (collection in ['ok', 'project errors', 'interrupted', 'failed', 'unprepared']) {
      for (archiveFails in [false, true]) {
        def deadlines = [], warnings = [], archived = [], written = [:]
        def report = [commit:'built', runner:'edge', projects:[:]]
        if (collection != 'project errors') report.projects.eprfs = [file:'eprfs.json', key:'example']
        if (collection == 'interrupted') report.projects.doorway = [unavailable:'READER_TIMEOUT (Error)', seconds:41.1]
        if (collection == 'ok') names.each { report.projects[it] = [file:it + '.json', key:'example'] }
        def stamp, inside, toolsFrom, readFrom, prepared
        def binding = new Binding([env:env, params:[:], timeout:{opts, body -> assert opts.unit == 'SECONDS'; deadlines << opts.time; bounded = true; try { body() } finally { bounded = false }},
          container:{name, body -> inside = name; body()}, dir:{name, body -> body()},
          sh:{opts ->
            assert opts.returnStatus
            if (opts.script.startsWith('bash scripts/ci/runner-gate-keys.sh --tools ')) { toolsFrom = inside; prepared = opts.script.tokenize(' ').last(); return collection == 'unprepared' ? 1 : 0 }
            assert collection != 'unprepared' : 'no reading without the hand-over'
            readFrom = inside
            def prefix = 'timeout -k 5 90 bash scripts/ci/runner-gate-keys.sh '
            assert opts.script.startsWith(prefix)
            stamp = opts.script.substring(prefix.size())
            assert stamp.isLong()
            assert prepared == stamp : 'the hand-over must name this build'
            if (collection == 'interrupted') throw new IOException('collector stopped')
            return collection == 'failed' ? 1 : 0
          },
          fileExists:{path ->
            if (collection == 'unprepared') return true
            if (path.endsWith('collector-error.txt')) return collection == 'failed'
            return path != 'reading.json' || collection != 'failed'
          }, readJSON:{opts -> opts.file == 'genesis/orchestrator/scripts/runner-gate-projects.json' ? names : report},
          readFile:{path ->
            if (path.endsWith('collection-id')) return stamp ?: 'an earlier build'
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
        assert deadlines == [120]
        assert toolsFrom == 'builder' && readFrom == (collection == 'unprepared' ? null : 'rust-style')
        if (collection == 'unprepared') {
          assert written['reading.json'].projects.every { it.value.unavailable == 'TOOLS_NOT_PREPARED (Error)' }
        }
        assert written['reading.json'].stageSeconds >= 0
        assert written['reading.json'].projects.keySet() == names as Set
        if (collection == 'interrupted') {
          assert archived[0].contains('runner-gate-keys/eprfs.json')
          assert written['reading.json'].projects.eprfs.key == 'example'
          assert written['reading.json'].projects.doorway == [unavailable:'READER_TIMEOUT (Error)', seconds:41.1]
          assert written['orchestrator-error.txt'].trim() == 'COLLECTION_INTERRUPTED (IOException)'
        }
        assert warnings.size() == ((archiveFails || collection != 'ok') ? 1 : 0)
        if (archiveFails) assert warnings[0].endsWith('Archive unavailable (IOException)')
        assert archived.size() == 1
        if (collection == 'failed') {
          assert written['reading.json'].commit == 'built'
          assert written['reading.json'].runner == 'edge'
          for (p in names) {
            assert archived[0].contains(p + '-error.txt')
            assert written[p+'-error.txt'] == reason
            assert written['reading.json'].projects[p].unavailable == reason.trim()
          }
        }
      }
    }
  `;
  const statusOnly = `
    new GroovyShell(new Binding([params:[MODE:'status'], timeout:{ opts, body -> assert false : 'a status run reads no key' }]))
      .evaluate(new File('methods.groovy').text + '\\narchiveRunnerGateKeys()')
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
      def bindings = new Binding([params:[:], timeout:{ opts, body ->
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
  writeFileSync(join(cwd, 'exercise.groovy'), mock + statusOnly + interruptions);
  const classpath = join(repo, 'genesis/orchestrator/node_modules/npm-groovy-lint/lib/java/groovy/lib/*');
  execFileSync('java', ['-cp', classpath, 'groovy.ui.GroovyMain', 'exercise.groovy'], { cwd });
});

// A checkout below another one borrows its packages, so this runs outside the repository.
test('the real reader loads with only the packages the script supplies', t => {
  const cwd = mkdtempSync(join(tmpdir(), 'runner-gate-reader-'));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const repo = fileURLToPath(new URL('../../', import.meta.url));
  const reader = 'genesis/docs/superpowers/specs/evidence/2026-12-05-jenkins-carrier/read-material.mjs';
  mkdirSync(join(cwd, dirname(reader)), { recursive: true });
  for (const file of [reader, '.ci-ignore', '.gitmodules']) cpSync(join(repo, file), join(cwd, file));
  cpSync(join(repo, 'genesis/orchestrator'), join(cwd, 'genesis/orchestrator'), {
    recursive: true, filter: path => !path.includes('node_modules'),
  });
  const read = () => spawnSync(process.execPath, [reader], { cwd, encoding: 'utf8' });
  assert.match(read().stderr, /Cannot find package/);
  const shell = readFileSync(join(repo, 'scripts/ci/runner-gate-keys.sh'), 'utf8');
  const supplied = shell.match(/for package in ([a-z ]+);/)[1].split(' ');
  for (const name of supplied) {
    const from = [join(repo, 'genesis/orchestrator/node_modules', name), join(repo, 'node_modules', name)].find(existsSync);
    cpSync(realpathSync(from), join(cwd, 'node_modules', name), { recursive: true });
    assert.deepEqual(JSON.parse(readFileSync(join(cwd, 'node_modules', name, 'package.json'), 'utf8')).dependencies ?? {}, {});
  }
  assert.match(read().stderr, /usage: node read-material/);
});

test('the script takes only pinned bytes, leaves files another user can replace, and tidies up', t => {
  const cwd = mkdtempSync(join(tmpdir(), 'runner-gate-tools-'));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const script = fileURLToPath(new URL('../../scripts/ci/runner-gate-keys.sh', import.meta.url));
  const collector = join(cwd, 'genesis/orchestrator/scripts/runner-gate-keys.mjs');
  mkdirSync(dirname(collector), { recursive: true });
  // The stand-in reports what the real collector would have been given.
  writeFileSync(collector, `
    import { existsSync, writeFileSync } from 'node:fs';
    writeFileSync(process.argv[3] + '/seen.json', JSON.stringify({
      node: process.execPath, runner: process.env.EDGE_RUNNER_NODE, brit: process.env.BRIT_BIN,
      epr: process.env.EPR_BIN, eprHeld: existsSync(process.env.EPR_BIN ?? ''),
      britHeld: existsSync(process.env.BRIT_BIN ?? ''), token: process.env.NPM_TOKEN ?? null,
      packages: existsSync('node_modules/yaml') || existsSync('node_modules/picomatch') }));
  `);
  const bin = join(cwd, 'bin');
  mkdirSync(bin);
  // Under the gate, `node` on PATH is a wrapper that runs another file: the hand-over needs the program.
  symlinkSync(process.execPath, join(bin, 'node'));
  // Every download answers with bytes nobody pinned.
  writeFileSync(join(bin, 'curl'), '#!/bin/sh\nwhile [ "$1" != -o ]; do shift; done\necho other > "$2"\n');
  chmodSync(join(bin, 'curl'), 0o755);
  const temporary = join(cwd, 'tmp');
  const env = { ...process.env, PATH: bin + ':' + process.env.PATH, WORKSPACE_TMP: temporary, NPM_TOKEN: 'private',
    BRIT_BIN: '/somewhere/else/brit', EPR_BIN: '/somewhere/else/epr', EDGE_RUNNER_NODE: 'edge-one', GIT_COMMIT_FULL: 'a'.repeat(40) };
  const run = (...args) => spawnSync('bash', [script, ...args], { cwd, env, encoding: 'utf8' });
  const seen = () => JSON.parse(readFileSync(join(cwd, 'runner-gate-keys/seen.json'), 'utf8'));
  assert.equal(run('--tools', '7').status, 0);
  env.EDGE_RUNNER_NODE = '';
  const result = run('7');
  assert.equal(result.status, 0, result.stderr);
  assert.deepEqual(seen(), { node: realpathSync(join(temporary, 'runner-gate-tools/bin/node')), runner: 'edge-one',
    brit: join(temporary, 'runner-gate-tools/bin/brit'), britHeld: false,
    epr: join(temporary, 'runner-gate-tools/bin/epr'), eprHeld: false, token: null, packages: false });
  assert.equal(existsSync(join(cwd, 'node_modules')), false);
  assert.equal(statSync(join(cwd, 'runner-gate-keys')).mode & 0o777, 0o777);
  assert.equal(statSync(join(cwd, 'runner-gate-keys/seen.json')).mode & 0o666, 0o666);
  assert.equal(statSync(join(temporary, 'runner-gate-tools/bin/node')).mode & 0o002, 0, 'a tool is not everyone\'s to write');
  // A supplied evaluator is taken with its pinned bytes and refused with any others.
  const evaluator = join(cwd, 'supplied-epr');
  writeFileSync(evaluator, 'evaluator');
  env.RUNNER_GATE_EPR = evaluator;
  for (const pin of ['', createHash('sha256').update('another').digest('hex')]) {
    env.RUNNER_GATE_EPR_SHA256 = pin;
    assert.equal(run('7').status, 0);
    assert.equal(seen().eprHeld, false);
  }
  env.RUNNER_GATE_EPR_SHA256 = createHash('sha256').update('evaluator').digest('hex');
  assert.equal(run('7').status, 0);
  assert.equal(seen().eprHeld, true);
  assert.equal(statSync(seen().epr).mode & 0o777, 0o755);
  // A hand-over left by another build is not used.
  assert.equal(run('8').status, 0);
  assert.equal(seen().brit, '/somewhere/else/brit');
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

const COMMIT = 'c'.repeat(40);
const MATERIAL = {
  v: 3, project: 'doorway', rustc: 'one', gitlinks: [], env: { JOBS: 'private-one' },
  reads: { oids: [{ path: 'a.rs', oid: '1' }, { path: 'b.rs', oid: null }] },
};

/** Writes one side's reading; each project is its material, or the reason it has none. */
function partialSide(t, projects, commit = COMMIT) {
  const directory = mkdtempSync(join(tmpdir(), 'compare-gate-keys-'));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  const reading = { commit, projects: {} };
  for (const [name, material] of Object.entries(projects)) {
    if (typeof material === 'string') {
      reading.projects[name] = { unavailable: material };
      continue;
    }
    const bytes = JSON.stringify(material);
    writeFileSync(join(directory, name + '.json'), bytes);
    reading.projects[name] = { key: createHash('sha256').update(bytes).digest('hex'), file: name + '.json' };
  }
  writeFileSync(join(directory, 'reading.json'), JSON.stringify(reading));
  return directory;
}

/** A whole reading: every project not given is the same on any two sides. */
const side = (t, projects, commit) =>
  partialSide(t, { ...Object.fromEntries(PROJECTS.map(project => [project, { project }])), ...projects }, commit);

/** The lines after the commit, without those of the projects `side` filled in alike. */
function compare(...directories) {
  const script = fileURLToPath(new URL('./scripts/compare-gate-keys.mjs', import.meta.url));
  const result = spawnSync(process.execPath, [script, ...directories], { encoding: 'utf8' });
  return { status: result.status, lines: result.stdout.trimEnd().split('\n').slice(1).filter(line => !/^(?!doorway:).*: same /.test(line)), stderr: result.stderr };
}

test('the comparison passes equal material and names a changed field by its path', t => {
  const runner = side(t, { doorway: MATERIAL });
  const equal = compare(runner, side(t, { doorway: MATERIAL }));
  assert.equal(equal.status, 0, equal.stderr);
  assert.match(equal.lines.join(), /^doorway: same [a-f0-9]{64}$/);
  const changed = structuredClone(MATERIAL);
  changed.reads.oids[0].oid = '2';
  const result = compare(runner, side(t, { doorway: changed }));
  assert.equal(result.status, 1);
  assert.match(result.lines[0], /^doorway: differs, runner [a-f0-9]{64}, device [a-f0-9]{64}$/);
  assert.deepEqual(result.lines.slice(1), ['  reads.oids[a.rs].oid: runner "1", device "2"']);
});

test('the comparison names a field only one side has, apart from null, and shows no environment value', t => {
  const device = structuredClone(MATERIAL);
  delete device.rustc;
  device.suite = { node: 'v24' };
  device.gitlinks = [{ path: 'sophia', oid: '3' }];
  device.reads.oids.pop();
  device.reads.oids[0].oid = null;
  device.env.JOBS = 'private-two';
  const result = compare(side(t, { doorway: MATERIAL }), side(t, { doorway: device }));
  assert.equal(result.status, 1);
  assert.deepEqual(result.lines.slice(1), [
    '  env.JOBS: values differ (not shown)',
    '  gitlinks[sophia]: absent on runner',
    '  reads.oids[a.rs].oid: runner "1", device null',
    '  reads.oids[b.rs]: absent on device',
    '  rustc: absent on device',
    '  suite: absent on runner',
  ]);
  const reordered = { project: 'doorway', ...structuredClone(MATERIAL) };
  assert.deepEqual(compare(side(t, { doorway: MATERIAL }), side(t, { doorway: reordered })).lines.slice(1),
    ['  material: in another order']);
});

test('the comparison shows where long values part, and names a changed order beside other differences', t => {
  const material = (rustc, oids, steps) => ({ ...MATERIAL, rustc, reads: { oids }, steps });
  const result = compare(
    side(t, { doorway: material('x'.repeat(120) + 'one', [{ path: 'a', n: 1 }, { path: 'b', n: 2 }], [{ step: 's', n: 1 }]) }),
    side(t, { doorway: material('x'.repeat(120) + 'two', [{ path: 'b', n: 2 }, { path: 'a', n: 9 }], [{ step: 'r', n: 0 }, { step: 's', n: 1 }]) }));
  assert.deepEqual(result.lines.slice(1), [
    '  reads.oids: in another order',
    '  reads.oids[a].n: runner 1, device 9',
    '  rustc: runner ...one", device ...two"',
    '  steps[r]: absent on runner',
  ]);
  // Rows that share a name are told apart by position, so none hides another.
  const twice = n => ({ ...MATERIAL, reads: { oids: [{ path: 'a', n }, { path: 'a', n: 2 }] } });
  assert.deepEqual(compare(side(t, { doorway: twice(1) }), side(t, { doorway: twice(3) })).lines.slice(1),
    ['  reads.oids[0].n: runner 1, device 3']);
});

test('a project that neither reading holds is named, so a reading cut short is not equal', t => {
  const result = compare(partialSide(t, { doorway: MATERIAL }), partialSide(t, { doorway: MATERIAL }));
  assert.equal(result.status, 1);
  assert.match(result.lines[0], /^doorway: same /);
  assert.deepEqual(result.lines.slice(1), PROJECTS.filter(name => name !== 'doorway').sort().map(name =>
    `${name}: unavailable on runner: not in its reading; unavailable on device: not in its reading`));
});

test('the comparison names an unavailable side with its reason and every field it lacks', t => {
  const result = compare(partialSide(t, { doorway: 'EVALUATOR_UNAVAILABLE (Error)', eprfs: 'X (Error)', 'elohim-storage': { project: 'elohim-storage' }, 'steward-node': { project: 'steward-node' } }),
    side(t, { doorway: MATERIAL, eprfs: 'Y (Error)', orchestrator: { project: 'orchestrator' } }));
  assert.equal(result.status, 1);
  assert.deepEqual(result.lines, [
    'doorway: unavailable on runner: EVALUATOR_UNAVAILABLE (Error)',
    '  absent on runner: env, gitlinks, project, reads, rustc, v',
    'eprfs: unavailable on runner: X (Error); unavailable on device: Y (Error)',
    'orchestrator: unavailable on runner: not in its reading',
    '  absent on runner: project',
  ]);
});

test('the comparison refuses what it cannot compare', t => {
  const good = side(t, { doorway: MATERIAL });
  const refused = (directory, expected) => {
    const result = compare(good, directory);
    assert.equal(result.status, 2);
    assert.match(result.stderr, expected);
    assert.doesNotMatch(result.stderr, /private/);
  };
  const broken = (file, text) => {
    const directory = side(t, { doorway: MATERIAL });
    writeFileSync(join(directory, file), text);
    return directory;
  };
  const reading = projects => broken('reading.json', JSON.stringify({ commit: COMMIT, projects }));
  refused(side(t, { doorway: MATERIAL }, 'd'.repeat(40)), /of two commits/);
  refused(join(good, 'nowhere'), /device reading\.json cannot be read \(ENOENT\)/);
  refused(broken('reading.json', '{"private'), /not a JSON object/);
  refused(broken('reading.json', '{"commit":"abc","projects":{}}'), /no full commit/);
  refused(reading({}), /names no project/);
  refused(reading({ '../doorway': { unavailable: 'X' } }), /malformed project name/);
  refused(reading({ doorway: { key: 'f'.repeat(64), file: '../private.json' } }), /has neither a key with its file nor a reason/);
  refused(reading({ doorway: null }), /has neither a key with its file nor a reason/);
  refused(broken('doorway.json', '{"private":1}'), /does not hash to the key/);
  refused(side(t, { doorway: { project: 'eprfs' } }), /is not the material of doorway/);
  refused(side(t, { doorway: [] }), /not a JSON object/);
  assert.equal(compare(good).status, 2);
});
