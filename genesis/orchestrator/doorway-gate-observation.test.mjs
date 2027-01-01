// CD-jenkins-shadow: the Edge step that runs the local doorway gate once for a gate-only commit.
// Jenkins and BuildKit are stood in for. A real build result, solve and compile are not proven here.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const repo = fileURLToPath(new URL('../../', import.meta.url));
const read = path => readFileSync(join(repo, path), 'utf8');
const scriptPath = 'genesis/orchestrator/scripts/doorway-gate-observation.sh';
const toolsPath = 'genesis/orchestrator/scripts/gate-tools.sh';
const scratch = t => {
  const dir = mkdtempSync(join(tmpdir(), 'doorway-observation-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
};

test('the gate\'s program list holds the observation script and every script it sources', () => {
  // A change of one of them then counts as a change of the orchestrator gate's own programs.
  const row = /'genesis\/orchestrator\/doorway-gate-observation\.test\.mjs', \[([^\]]*)\]/.exec(read('genesis/orchestrator/gate-recipe-key.mjs'))[1];
  const listed = [...row.matchAll(/'([^']+)'/g)].map(([, path]) => path).sort();
  const sourced = [...read(scriptPath).matchAll(/^\. "\$here\/([\w-]+\.sh)"$/gm)].map(([, name]) => dirname(scriptPath) + '/' + name);
  assert.ok(sourced.includes(toolsPath));
  assert.deepEqual(listed, [scriptPath, ...sourced].sort());
});

test('only a gate-only build of a tagged commit observes, last, and no outcome reaches the build', t => {
  const cwd = scratch(t);
  const source = read('elohim/holochain/Jenkinsfile');
  const method = name => {
    const start = source.indexOf(`\ndef ${name}(`);
    assert.notEqual(start, -1, `${name} is gone`);
    return source.slice(start, source.indexOf('\n}\n', start) + 3);
  };
  writeFileSync(join(cwd, 'methods.groovy'), ['computeValidateOnly', 'isValidateOnly', 'isGateOnly',
    'checkGateOnlyRequest', 'gateOnlyTags', 'gateOnlyScope', 'isDoorwayGateOnly', 'runQualityGates', 'observeDoorwayGate'].map(method).join(''));
  writeFileSync(join(cwd, 'mock.groovy'), `
    def run = { branch, change, message, outcome ->
      def ran = [], said = []
      def env = [BRANCH_NAME: branch, CHANGE_ID: change, WORKSPACE: '/ws']
      def binding = new Binding([env: env, params: [:], error: { throw new Exception(it) },
        echo: { said << it }, parallel: { gates -> ran << 'gates' },
        decideImageClosures: { -> }, shouldRunStep: { step -> true },
        sh: { step ->
          if (step instanceof Map && step.returnStdout) return message
          if (step instanceof Map && step.returnStatus) {
            ran << step.script
            if (outcome instanceof Exception) throw outcome
            return outcome
          }
          return null
        }])
      def failure = null
      try {
        new GroovyShell(binding).evaluate(new File('methods.groovy').text + '\\ncomputeValidateOnly(); runQualityGates()')
      } catch (Exception e) { failure = e }
      [ran: ran, said: said, failure: failure]
    }
    def tag = 'try it [edge:gate-only]'
    def script = "timeout -k 30 45m bash '/ws/${scriptPath}'"
    for (row in [['PR-7', '7', tag], ['PR-7', '7', 'x [EDGE:gate-only]'], ['feat/x', null, tag]]) {
      def seen = run(row[0], row[1], row[2], 0)
      assert seen.ran == ['gates', script] : row
      assert seen.failure == null
    }
    for (row in [['PR-7', '7', 'plain'], ['dev', null, tag], ['main', null, tag]]) {
      assert run(row[0], row[1], row[2], 0).ran == ['gates'] : row
    }
    for (outcome in [1, 124, 137, new IOException('agent lost the step')]) {
      def seen = run('PR-7', '7', tag, outcome)
      assert seen.failure == null : outcome
      assert seen.said.last().contains('the build result is unchanged')
    }
    // An abort stays an abort.
    assert run('PR-7', '7', tag, new Exception('FlowInterruptedException')).failure != null
  `);
  const java = spawnSync('java', ['-cp', join(repo, 'genesis/orchestrator/node_modules/npm-groovy-lint/lib/java/groovy/lib/*'),
    'groovy.ui.GroovyMain', 'mock.groovy'], { cwd, encoding: 'utf8' });
  assert.equal(java.status, 0, java.stderr + java.error);
  const archived = source.match(/archiveArtifacts artifacts: 'gate-execution\.txt[^\n]*/g);
  assert.deepEqual(archived, ["archiveArtifacts artifacts: 'gate-execution.txt,sponsored-gate.json', allowEmptyArchive: true, followSymlinks: false"]);
});

test('the doorway-only tag runs that gate and no other stage, and its outcome is the build result', t => {
  const cwd = scratch(t);
  const source = read('elohim/holochain/Jenkinsfile');
  // Every top-level method a stage condition or the gate stage calls, and every stage with its own condition.
  const method = name => {
    const start = source.indexOf(`\ndef ${name}(`);
    return source.slice(start, source.indexOf('\n}\n', start) + 3);
  };
  const stages = source.split(/^ {8}stage\('/m).slice(1).map(text => {
    const at = text.search(/^ {12}when \{/m);
    return [text.slice(0, text.indexOf("'")), at < 0 || at > text.indexOf('steps {') ? 'when { expression { true } }'
      : text.slice(at, text.indexOf('            steps {'))];
  });
  assert.ok(stages.length >= 18, String(stages.length));
  writeFileSync(join(cwd, 'methods.groovy'), ['computeValidateOnly', 'isValidateOnly', 'isGateOnly', 'checkGateOnlyRequest', 'gateOnlyTags',
    'gateOnlyScope', 'isDoorwayGateOnly', 'skipBuildStage', 'skipPublishStage', 'shouldRunStep', 'runQualityGates', 'observeDoorwayGate'].map(method).join('')
    + `
def expression(Closure c) { held.last() << (c() as boolean); held.last().last() }
def branch(String name) { held.last() << (env.BRANCH_NAME == name); held.last().last() }
def group(Closure c, boolean all) { held << []; c(); def seen = held.pop(); held.last() << (all ? seen.every() : seen.any()); held.last().last() }
def allOf(Closure c) { group(c, true) }
def anyOf(Closure c) { group(c, false) }
def when(Closure c) { held << []; c(); held.pop().every() }
computeValidateOnly()
def stages = [:]
${stages.map(([name, when]) => `stages['${name}'] = ${when.trim()}`).join('\n')}
if (stages['Quality Gate: Doorway']) runQualityGates()
return stages.findAll { it.value }.keySet().toList()
`);
  writeFileSync(join(cwd, 'mock.groovy'), `
    import org.codehaus.groovy.runtime.InvokerHelper
    def pipeline = new GroovyShell().parse(new File('methods.groovy')).class
    def run = { branch, change, message, red = false ->
      def ran = []
      def env = [BRANCH_NAME: branch, CHANGE_ID: change, WORKSPACE: '/ws']
      def binding = new Binding([env: env, params: [:], held: [], error: { throw new Exception(it) }, echo: { }, parallel: { gates -> ran << 'paid gates' },
        decideImageClosures: { -> ran << 'registry credential' }, owesValidationToSibling: { c -> false },
        sh: { step ->
          if (step instanceof Map && step.returnStdout) return message
          ran << (step instanceof Map ? step.script : step)
          if (red) throw new Exception('script returned exit code 1')
          return 0
        }])
      def seen = null, failure = null
      try { seen = InvokerHelper.createScript(pipeline, binding).run() } catch (Exception e) { failure = e.message }
      [ran: ran, stages: seen, failure: failure]
    }
    def gate = "bash '/ws/${scriptPath}' --verdict"
    for (row in [['PR-7', '7', 'x [edge:gate-only:doorway]'], ['self/x', null, 'x\\n\\n[EDGE:Gate-Only:Doorway]']]) {
      def seen = run(row[0], row[1], row[2])
      assert seen.failure == null && seen.ran == [gate] : seen
      assert seen.stages == ['Check Trigger', 'Checkout', 'Setup Version', 'Setup Nix Cache', 'Quality Gate: Doorway'] : seen.stages
      assert run(row[0], row[1], row[2], true).failure == 'script returned exit code 1'
    }
    // The full tag and no tag keep the paid gates and the local image builds.
    for (message in ['x [edge:gate-only]', 'plain']) {
      def seen = run('PR-7', '7', message)
      assert seen.ran.take(1) == ['registry credential'] && seen.ran.contains('paid gates') && !seen.ran.contains(gate) : seen
      assert seen.stages.containsAll(['Build Doorway', 'Build Storage', 'Quality Gate: Doorway App', 'Cleanup']) : seen.stages
    }
    // A name this pipeline does not know stops it before any gate.
    for (name in [':storage', ':doorway,storage', ':', ' doorway', '=doorway', '-doorway']) {
      def seen = run('PR-7', '7', "x [edge:gate-only\${name}]".toString())
      assert seen.ran == [] && seen.failure?.startsWith("[edge:gate-only\${name}] refused: use either") : seen
    }
    assert run('PR-7', '7', '[edge:gate-only] [edge:gate-only:doorway]').failure?.contains('refused')
    // On dev and main the tag is words: whatever it says, the run is that of an untagged commit.
    for (branch in ['dev', 'main']) {
      def plain = run(branch, null, 'plain')
      for (message in ['x [edge:gate-only:doorway]', 'x [edge:gate-only:storage]', 'x [edge:gate-only]']) assert run(branch, null, message) == plain : message
      assert plain.failure == null && plain.stages.contains('Push to Harbor')
    }
  `);
  const java = spawnSync('java', ['-cp', join(repo, 'genesis/orchestrator/node_modules/npm-groovy-lint/lib/java/groovy/lib/*'),
    'groovy.ui.GroovyMain', 'mock.groovy'], { cwd, encoding: 'utf8' });
  assert.equal(java.status, 0, java.stderr + java.error);
});

test('the image and the downloads are the pins the repository already holds', () => {
  const image = read('genesis/orchestrator/scripts/doorway-gate-observation.Dockerfile');
  const toolchain = JSON.parse(read('genesis/agentic/pool-policy.json')).cargo_env_overrides['*'].RUSTUP_TOOLCHAIN;
  assert.match(image, new RegExp(`^FROM rust:${toolchain.replaceAll('.', '\\.')}-bookworm@sha256:[0-9a-f]{64} `, 'm'));
  const pins = text => new Map([...text.matchAll(/fetch (\S+) ([0-9a-f]{64}) \\\n\s+(https:\S+)/g)].map(m => [m[1], m[2] + ' ' + m[3]]));
  const mine = pins(read(toolsPath));
  assert.deepEqual([...mine.keys()], ['brit', 'brit-build-ref', 'picomatch.tgz', 'yaml.tgz', 'just.tgz']);
  const keyReader = pins(read('scripts/ci/runner-gate-keys.sh'));
  assert.equal(keyReader.size, 3);
  for (const [name, pin] of keyReader) assert.equal(mine.get(name), pin, name);
});

function workspace(t) {
  const cwd = scratch(t);
  const bin = join(cwd, 'bin'), ws = join(cwd, 'ws'), forge = join(cwd, 'forge'), served = join(cwd, 'served');
  for (const dir of [bin, ws, forge, served]) mkdirSync(dir);
  const config = join(cwd, 'gitconfig');
  writeFileSync(config, `[user]\n name = t\n email = t@example.invalid\n[url "file://${forge}"]\n insteadOf = https://github.com/ethosengine/elohim.git\n`);
  const env = { PATH: `${bin}:${process.env.PATH}`, HOME: cwd, GIT_CONFIG_GLOBAL: config, GIT_CONFIG_SYSTEM: '/dev/null',
    WORKSPACE_TMP: join(cwd, 'tmp'), BRANCH_NAME: 'PR-7', BUILD_NUMBER: '3', NPM_TOKEN: 'private-token' };
  const git = (dir, ...args) => execFileSync('git', ['-C', dir, ...args], { env, encoding: 'utf8' }).trim();
  const commit = (dir, name) => { writeFileSync(join(dir, name), name); git(dir, 'add', name); git(dir, 'commit', '-qm', name); };
  git(forge, 'init', '-q', '-b', 'dev');
  commit(forge, 'older');
  commit(forge, 'base');
  git(ws, 'init', '-q', '-b', 'work');
  git(ws, 'pull', '-q', `file://${forge}`, 'dev');
  commit(ws, 'one');
  commit(ws, 'two');
  commit(forge, 'dev-moved-on');
  // The script under test, with the pins of the bytes this fixture serves.
  let tools = read(toolsPath);
  const pack = (name, ...files) => {
    const dir = join(cwd, 'pack-' + name);
    for (const file of files) { mkdirSync(dirname(join(dir, file)), { recursive: true }); writeFileSync(join(dir, file), name); }
    execFileSync('tar', ['-czf', join(served, name + '.tgz'), '-C', dir, 'package']);
  };
  writeFileSync(join(served, 'brit'), 'brit');
  writeFileSync(join(served, 'brit-build-ref'), 'reader');
  pack('picomatch', 'package/index.js');
  pack('yaml', 'package/index.js');
  mkdirSync(join(cwd, 'just'));
  writeFileSync(join(cwd, 'just/just'), 'just');
  execFileSync('tar', ['-czf', join(served, 'just.tgz'), '-C', join(cwd, 'just'), 'just']);
  tools = tools.replace(/fetch (\S+) [0-9a-f]{64}/g, (_, name) =>
    `fetch ${name} ${createHash('sha256').update(readFileSync(join(served, name))).digest('hex')}`);
  const path = join(ws, scriptPath);
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, read(scriptPath));
  writeFileSync(join(ws, toolsPath), tools);
  writeFileSync(join(bin, 'curl'), `#!/bin/bash
while [ $# -gt 0 ]; do [ "$1" = -o ] && out=$2; shift; done
name=$(basename "$out" .part)
[ "$name" != "$MISSING" ] || exit 22
cp "${served}/$name" "$out"
[ "$name" != "$ALTERED" ] || echo altered >> "$out"
`, { mode: 0o755 });
  writeFileSync(join(bin, 'buildctl'), `#!/bin/bash
printf '%s\\n' "$@" > "${cwd}/solve"
env > "${cwd}/solve-env"
for a in "$@"; do case "$a" in context=*) c=\${a#context=};; type=local,dest=*) o=\${a#type=local,dest=};; esac; done
{ ls "$c/tools" "$c/node_modules/yaml" "$c/src"; git -C "$c/src" rev-parse HEAD; git -C "$c/src" merge-base origin/dev HEAD; } > "${cwd}/context"
[ -z "$RECEIPT" ] || printf '%s' "$RECEIPT" > "$o/sponsored-gate.json"
[ -z "\$FAILS" ] || printf '#11 4.2 test %s ... FAILED\\n' \$FAILS
exit "\${SOLVE:-0}"
`, { mode: 0o755 });
  const run = (extra, ...args) => {
    rmSync(join(cwd, 'solve'), { force: true });
    writeFileSync(join(ws, 'sponsored-gate.json'), 'an earlier build');
    const result = spawnSync('bash', [path, ...args], { cwd: ws, env: { ...env, ...extra }, encoding: 'utf8' });
    const receipt = join(ws, 'sponsored-gate.json');
    return { ...result, solved: existsSync(join(cwd, 'solve')), receipt: existsSync(receipt) ? readFileSync(receipt, 'utf8') : null };
  };
  return { cwd, ws, forge, git, run };
}

test('the solve gets the commit, its dev baseline and the pinned tools, and hands back only the receipt', t => {
  const { cwd, ws, forge, git, run } = workspace(t);
  const seen = run({ RECEIPT: '{"key":"k"}' });
  assert.equal(seen.status, 0, seen.stderr);
  assert.equal(seen.receipt, '{"key":"k"}');
  assert.match(seen.stdout, /receipt written\n$/);
  const context = readFileSync(join(cwd, 'context'), 'utf8');
  for (const name of ['brit', 'brit-build-ref', 'just', 'node', 'index.js']) assert.match(context, new RegExp(`^${name}$`, 'm'));
  // No checked-out file crosses, and the style baseline is where this work left dev, not dev's tip.
  assert.ok(context.endsWith(`${git(ws, 'rev-parse', 'HEAD')}\n${git(forge, 'rev-parse', 'dev~1')}\n`), context);
  assert.match(readFileSync(join(cwd, 'solve'), 'utf8'), /^build-arg:BRANCH_NAME=PR-7\n--opt\nbuild-arg:BUILD_NUMBER=3$/m);
  assert.doesNotMatch(readFileSync(join(cwd, 'solve'), 'utf8') + readFileSync(join(cwd, 'solve-env'), 'utf8'), /private-token/);
  assert.equal(existsSync(join(cwd, 'tmp/doorway-observation')), false);
});

test('whatever is missing leaves no observation, no old receipt and exit 0', t => {
  const { forge, run } = workspace(t);
  const receipt = '{"key":"k"}';
  const row = (extra, solved, reason) => {
    const seen = run({ RECEIPT: receipt, ...extra });
    assert.deepEqual([seen.status, seen.receipt, seen.solved], [0, null, solved], reason + seen.stderr);
    assert.ok(seen.stdout.includes(`[doorway-observation] no observation: ${reason}`), seen.stdout);
  };
  for (const name of ['brit', 'brit-build-ref', 'picomatch.tgz', 'yaml.tgz', 'just.tgz']) {
    row({ MISSING: name }, false, `TOOL_UNAVAILABLE (${name})`);
    row({ ALTERED: name }, false, `TOOL_UNAVAILABLE (${name})`);
  }
  row({ SOLVE: '1' }, true, 'SOLVE_FAILED (exit 1)');
  row({ RECEIPT: '' }, true, 'NO_VERDICT');
  rmSync(forge, { recursive: true });
  row({}, false, 'DEV_UNAVAILABLE');
});

test('--verdict makes the outcome the exit status: green 0, red 1, and no receipt is never green', t => {
  const { run } = workspace(t);
  for (const [extra, status, said] of [[{ RECEIPT: '{"result":"SUCCESS"}' }, 0, 'GREEN'], [{ RECEIPT: '{"result":"FAILURE"}' }, 1, 'RED'],
    [{ RECEIPT: '' }, 2, 'NO VERDICT'], [{ RECEIPT: '{"result":"SUCCESS"}', MISSING: 'brit' }, 2, 'NO VERDICT'], [{ SOLVE: '1' }, 2, 'NO VERDICT (exit 0)'],
    // A failed cargo test leaves no receipt, and is named. The same test printed twice is named once.
    [{ SOLVE: '1', FAILS: 'b::two a::one b::two' }, 1, 'RED: failed tests: a::one b::two']]) {
    const seen = run(extra, '--verdict');
    assert.equal(seen.status, status, seen.stdout + seen.stderr);
    assert.ok(seen.stdout.trimEnd().split('\n').at(-1).startsWith(`[doorway-observation] ${said}`), seen.stdout);
  }
});

test('inside the image the gate runner observes and records nothing, and its red still exports a receipt', t => {
  const cwd = scratch(t);
  const bin = join(cwd, 'bin'), src = join(cwd, 'src'), out = join(cwd, 'out');
  mkdirSync(bin);
  mkdirSync(src);
  writeFileSync(join(bin, 'node'), `#!/bin/sh
printf '%s\\n' "$*" > "${cwd}/argv"
env > "${cwd}/env"
printf receipt > sponsored-gate.json
exit 1
`, { mode: 0o755 });
  const seen = spawnSync('bash', [join(repo, scriptPath), '--in-image', src, out],
    { cwd, env: { ...process.env, PATH: `${bin}:${process.env.PATH}` }, encoding: 'utf8' });
  assert.equal(seen.status, 0, seen.stderr);
  assert.equal(readFileSync(join(out, 'sponsored-gate.json'), 'utf8'), 'receipt');
  assert.equal(readFileSync(join(cwd, 'argv'), 'utf8'), 'genesis/orchestrator/gate-runner.mjs --target doorway\n');
  const env = new Map(readFileSync(join(cwd, 'env'), 'utf8').split('\n').map(line => line.split(/=(.*)/s)));
  for (const [name, value] of Object.entries({ JENKINS_GATE_OBSERVATION: 'doorway', GATE_RECORD: 'off', GATE_EVIDENCE: 'off', GATE_CARRY_WAIT: 'off' })) {
    assert.equal(env.get(name), value, name);
  }
  assert.equal(existsSync(env.get('CARGO_TARGET_POOL_ROOT')), false, 'the build output must not become a layer');
});

test('the baseline fetch follows no submodule: a private pin that moved on dev would cost the run', () => {
  const script = readFileSync(new URL('./scripts/doorway-gate-observation.sh', import.meta.url), 'utf8');
  const fetches = script.split('\n').filter(line => /^\s*git fetch .*https:/.test(line));
  assert.equal(fetches.length, 1);
  assert.match(fetches[0], / --recurse-submodules=no /);
});
