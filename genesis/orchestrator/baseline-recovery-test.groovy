// Run from genesis/orchestrator after pnpm install with just test-baseline-recovery.
// Exercise the production methods with Jenkins steps backed by local fixture data.
import groovy.json.JsonOutput
import groovy.json.JsonSlurper
import org.codehaus.groovy.runtime.InvokerHelper

def source = new File('Jenkinsfile').text
def methods = ['checkoutCandidate', 'loadPipelineBaselines', 'analyzeChangeset', 'changeRequestBase', 'commitPresent', 'archivePipelineBaselines',
               'autoModeAnalyze', 'applyAlreadyBuiltFilter'].collect { name ->
    def match = source =~ /(?ms)^(?:boolean|def) ${name}\([^\n]*\).*?^\}/
    assert match.find(): "missing Jenkinsfile method ${name}"
    match.group()
}.join('\n')
def scriptClass = new GroovyShell().parse(methods).class

def fixture = { int number, Map history, String force = '', Map knownFiles = [:] ->
    def prior = null
    history.keySet().sort().each { n ->
        assert n < number
        prior = [number: n, result: 'SUCCESS', previousCompletedBuild: prior]
    }
    def state = [copies: [], dirs: [], messages: [], commands: [], published: [], files: [:], dir: '.', clean: false]
    def env = [JOB_NAME: 'orch/dev', BUILD_NUMBER: "${number}"]
    def build = [number: number, result: null, previousCompletedBuild: prior]
    def binding = new Binding([env: env, currentBuild: build, params: [FORCE_COMMIT: force]])
    def json = new JsonSlurper()
    binding.setVariable('specific', { String n -> n.toInteger() })
    binding.setVariable('dir', { String path, Closure action ->
        def from = state.dir
        state.dir = path
        // Simulate a stale artifact in a reused workspace.
        state.files[path] = [__global__: 'f' * 40, decoy: 'f' * 40]
        state.clean = false
        state.dirs << path
        try { action() } finally { state.dir = from }
    })
    binding.setVariable('deleteDir', { -> state.files.remove(state.dir); state.clean = true })
    binding.setVariable('copyArtifacts', { Map opts ->
        assert state.clean && opts.projectName == env.JOB_NAME && opts.filter == 'pipeline-baselines.json'
        assert opts.optional && state.dir.endsWith("/${number}/${opts.selector}")
        state.copies << opts.selector
        if (history[opts.selector] != null) state.files[state.dir] = history[opts.selector]
    })
    binding.setVariable('fileExists', { name -> state.files.containsKey(state.dir) })
    binding.setVariable('readJSON', { Map opts ->
        opts.file ? state.files[state.dir] : json.parseText(opts.text)
    })
    binding.setVariable('writeJSON', { Map opts ->
        if (opts.returnText) return JsonOutput.toJson(opts.json)
        state.files[state.dir] = json.parseText(JsonOutput.toJson(opts.json))
    })
    binding.setVariable('archiveArtifacts', { Map opts -> state.published << state.files[state.dir] })
    binding.setVariable('echo', { message -> state.messages << message.toString() })
    binding.setVariable('error', { message -> throw new IllegalStateException(message.toString()) })
    binding.setVariable('sh', { options ->
        String command = options instanceof Map ? options.script : options
        state.commands << command
        if (command.startsWith('git cat-file')) return knownFiles.keySet().any { command.contains(it) } ? 'commit' : 'missing'
        if (command.startsWith('git diff ')) return knownFiles.find { key, files -> command.contains(key) }?.value ?: ''
        if (command.startsWith('git rev-parse --is-shallow-repository')) {
            return (state.shallow == 'stuck' || (state.shallow && !state.commands.any { it.contains('--unshallow') })) ? 'true' : 'false'
        }
        if (command.startsWith('git merge-base HEAD refs/remotes/origin/dev ')) {
            // A shallow history answers with a common commit that is not the last one.
            return state.shallow == 'stuck' || (state.shallow && !state.commands.any { it.contains('--unshallow') }) ? 'e' * 40 : "${state.mergeBase ?: ''}\n"
        }
        assert command.startsWith('git fetch '): command
        ''
    })
    [script: InvokerHelper.createScript(scriptClass, binding), env: env, build: build, state: state]
}

String base = '60b3e15703d3f33a6770e3b877c11f65707f9991'
String head = '1351b1194333711ab95b07f2ba64c0a0df9d4e78'
// Actual archived pipeline-baselines.json from dev #2541 and #2543; #2542 had no artifact.
def full = [__global__: base, 'elohim-edge': '501af520fe9a1d1fca3546cd015a9fcf4ba73693',
            'elohim-genesis': '501af520fe9a1d1fca3546cd015a9fcf4ba73693',
            elohim: 'fc64a661da8c555a8c97d78e44c9bb7e6f74686c',
            'elohim-holochain': '6b5873989ae49fb76cbd10a0656f6276db1cdcbd',
            'elohim-steward': 'ecfc49f75055b923e2f82a0fd91adfc9dcc1dbff',
            'elohim-storybook': '71a40ca6402e1722936d2c1eb82ab13173948030',
            'elohim-epr': '501af520fe9a1d1fca3546cd015a9fcf4ba73693', 'elohim-eprfs': base,
            'elohim-conductor': '230c06042b4d0826e759d2ed7f15a0daf2370aa8']
def sparse = [__global__: head]
def sampledFile = 'genesis/orchestrator/gate-recipe-key.mjs'
for (incident in [[2543, [(2541): full, (2542): null]], [2544, [(2541): full, (2542): null, (2543): sparse]]]) {
    def run = fixture(incident[0], incident[1], '', [(base): sampledFile])
    def cursor = run.build.previousCompletedBuild
    while (cursor) {
        if (cursor.number == 2542) cursor.result = 'FAILURE'
        if (cursor.number == 2541) {
            cursor.result = 'FAILURE'
            cursor.buildVariables = [LOADED_GLOBAL_BASELINE: base]
        }
        cursor = cursor.previousCompletedBuild
    }
    assert run.script.autoModeAnalyze().changedFiles == [sampledFile]
    assert new JsonSlurper().parseText(run.env.PIPELINE_BASELINES) == full
    assert run.env.LOADED_GLOBAL_BASELINE == base
    assert run.state.copies == incident[1].keySet().sort().reverse()
    assert run.state.commands.last() == "git diff --name-only ${base}..HEAD"
    assert run.state.messages.any { it.contains('using #2541') }
}
assert fixture(42, [(40): null, (41): full]).with {
    script.loadPipelineBaselines() == full && state.copies == [41]
}
def recovered = fixture(46, [(41): full + [__pendingDeploy__: [intentCid: 'old']],
    (42): [], (43): sparse, (44): [:], (45): ['elohim-eprfs': head, elohim: 'bad']])
assert recovered.script.loadPipelineBaselines() == full + ['elohim-eprfs': head]
assert recovered.state.copies == [45, 44, 43, 42, 41]
assert fixture(44, [(42): full + [__pendingDeploy__: [intentCid: 'old']], (43): null])
    .script.loadPipelineBaselines() == full
// An old interrupted run could have archived its own HEAD at plan, before dispatch.
for (recordedBase in [base, null]) {
    def interrupted = fixture(47, [(45): full, (46): full + [__global__: head, 'elohim-eprfs': head]])
    interrupted.build.previousCompletedBuild.result = 'ABORTED'
    interrupted.build.previousCompletedBuild.buildVariables = [LOADED_GLOBAL_BASELINE: recordedBase]
    assert interrupted.script.loadPipelineBaselines() == full + ['elohim-eprfs': head]
    assert interrupted.state.copies == [46, 45]
}
// #2540 was SUCCESS and its checkpoint is byte-identical to #2541's.
// The same recovery works if the failed #2541 build variables are unavailable.
def archivedOnly = fixture(2544, [(2540): full, (2541): full, (2542): null, (2543): sparse])
archivedOnly.build.previousCompletedBuild.previousCompletedBuild.previousCompletedBuild.result = 'FAILURE'
assert archivedOnly.script.loadPipelineBaselines() == full
assert archivedOnly.state.copies == [2543, 2542, 2541, 2540]

def docs = fixture(1, [:], '', ['HEAD~1': 'doc.md'])
assert docs.script.autoModeAnalyze().changedFiles == ['doc.md']
for (n in 1..12) {
    docs.env.GIT_COMMIT_FULL = n.toString().padLeft(40, '0')
    docs.script.archivePipelineBaselines('post')
    def checkpoint = docs.state.published.last()
    assert checkpoint.__emptyPipelineBaseline__ == docs.env.GIT_COMMIT_FULL
    docs = fixture(n + 1, [(n): checkpoint], '', [(docs.env.GIT_COMMIT_FULL): 'doc.md'])
    assert docs.script.autoModeAnalyze().changedFiles == ['doc.md']
    assert docs.state.copies == [n]
}
// Legacy first-build archives have no marker. A later sparse archive cannot self-certify.
assert fixture(2, [(1): sparse]).script.loadPipelineBaselines() == sparse

def progress = fixture(2544, [(2541): full, (2542): null, (2543): sparse], '', [(base): sampledFile])
progress.script.autoModeAnalyze()
progress.env.GIT_COMMIT_FULL = head
progress.script.archivePipelineBaselines('plan')
assert progress.state.published.last() == full
progress.env.PIPELINE_BASELINES = JsonOutput.toJson(full + ['elohim-eprfs': head])
progress.script.archivePipelineBaselines('execute')
assert progress.state.published.last() == full + ['elohim-eprfs': head]
progress.build.result = 'FAILURE'
progress.script.archivePipelineBaselines('post')
assert progress.state.published.last() == full + ['elohim-eprfs': head]
progress.build.result = 'SUCCESS'
progress.script.archivePipelineBaselines('post')
assert progress.state.published.last() == full + ['elohim-eprfs': head, __global__: head]

def noHistory = fixture(88, (76..87).collectEntries { n -> [(n): n == 76 ? full : null] })
noHistory.env.GIT_PREVIOUS_COMMIT = head
try { noHistory.script.autoModeAnalyze(); assert false } catch (IllegalStateException e) {
    assert e.message.contains('no usable checkpoint') && e.message.contains('FORCE_COMMIT')
}
noHistory.script.archivePipelineBaselines('post')
assert noHistory.state.copies == (87..78).toList()
assert noHistory.state.published.empty && noHistory.state.commands.empty
def forced = fixture(47, [(46): full], head, [(head): 'override.txt'])
assert forced.script.autoModeAnalyze().changedFiles == ['override.txt']
assert new JsonSlurper().parseText(forced.env.PIPELINE_BASELINES) == full
assert forced.script.applyAlreadyBuiltFilter(['elohim-eprfs']) == ['elohim-eprfs']
def explicitBootstrap = fixture(88, [(87): sparse], base, [(base): sampledFile])
assert explicitBootstrap.script.autoModeAnalyze().changedFiles == [sampledFile]
explicitBootstrap.env.GIT_COMMIT_FULL = head
explicitBootstrap.script.archivePipelineBaselines('plan')
explicitBootstrap.build.result = 'FAILURE'
explicitBootstrap.script.archivePipelineBaselines('post')
assert explicitBootstrap.state.published.last().isEmpty()
def missingObject = fixture(2544, [(2541): full], '', [:])
try { missingObject.script.autoModeAnalyze(); assert false } catch (IllegalStateException e) {
    assert e.message.contains('unreachable') && missingObject.state.commands.count { it.startsWith('git fetch ') } == 2
    assert !missingObject.state.commands.any { it.startsWith('git diff ') }
}
// A change request whose first run ended red saved an empty checkpoint (PR 221). The next run
// compares the whole request, holds that cut while it is red, and advances once it is green.
[false, true].each { shallow ->
    def request = fixture(2, [(1): [:]], '', [(base): 'whole.txt'])
    request.build.previousCompletedBuild.result = 'FAILURE'
    request.env.CHANGE_TARGET = 'dev'
    request.state.shallow = shallow
    request.state.mergeBase = base
    assert request.script.autoModeAnalyze().changedFiles == ['whole.txt']
    assert request.env.LOADED_GLOBAL_BASELINE == base
    assert request.state.commands.count { it.contains('--unshallow') } == (shallow ? 1 : 0)
    request.env.GIT_COMMIT_FULL = head
    request.build.result = 'FAILURE'
    request.script.archivePipelineBaselines('post')
    def heldCut = request.state.published.last()
    assert heldCut.__global__ == base
    def next = fixture(3, [(1): [:], (2): heldCut], '', [(base): 'whole.txt'])
    next.build.previousCompletedBuild.result = 'FAILURE'
    next.build.previousCompletedBuild.buildVariables = [LOADED_GLOBAL_BASELINE: base]
    assert next.script.autoModeAnalyze().changedFiles == ['whole.txt']
    next.env.GIT_COMMIT_FULL = head
    next.script.archivePipelineBaselines('post')
    assert next.state.published.last().__global__ == head
}
// With no checkpoint to load, a run that stopped before analysis (style red, or [skip ci]) asks Git
// nothing and records no cut.
['FAILURE', null].each { result ->
    def stopped = fixture(2, [(1): [:]], '', [(base): 'whole.txt'])
    stopped.env.CHANGE_TARGET = 'dev'
    stopped.env.GIT_COMMIT_FULL = head
    stopped.state.mergeBase = base
    stopped.build.result = result
    try { stopped.script.archivePipelineBaselines('post'); assert false } catch (IllegalStateException e) {
        assert e.message.contains('no usable checkpoint')
    }
    assert stopped.state.published.empty && stopped.state.commands.empty
}
// No common commit, a history that stays shallow, or a target name the shell should not see, still stops the run.
[[null, 'dev', false], [base, 'dev', 'stuck'], [base, 'dev;id', false], [base, null, false]].each { found, target, shallow ->
    def request = fixture(2, [(1): [:]], '', [(base): 'whole.txt'])
    request.env.CHANGE_TARGET = target
    request.state.mergeBase = found
    request.state.shallow = shallow
    try { request.script.autoModeAnalyze(); assert false } catch (IllegalStateException e) {
        assert e.message.contains('no usable checkpoint')
    }
    assert target == 'dev' || !request.state.commands.any { it.contains('merge-base') }
}
println 'PASS: recovered dev #2541 through absent #2542 and sparse #2543; verified history, overrides, bootstrap and checkpoint writes.'


// Exercise the checkout boundary without contacting a remote.
assert source.contains('def scmVars = checkoutCandidate([')
[0, 1, 2].each { failures ->
    def attempts = [], overrides = []
    def config = [branches: [[name: '*/dev']]]
    def vars = [GIT_PREVIOUS_SUCCESSFUL_COMMIT: base]
    def binding = new Binding([env: [GIT_CONFIG_COUNT: '1']])
    binding.setVariable('retry', { int count, Closure body ->
        assert count == 2
        try { body() } catch (IOException ignored) { body() }
    })
    binding.setVariable('echo', { message -> })
    binding.setVariable('withEnv', { List values, Closure body ->
        overrides.addAll(values.collect { it.toString() })
        body()
    })
    binding.setVariable('checkout', { Map input ->
        assert input == config
        attempts << overrides.size()
        if (attempts.size() <= failures) throw new IOException('early EOF')
        vars
    })
    def candidate = InvokerHelper.createScript(scriptClass, binding)
    try {
        assert candidate.checkoutCandidate(config) == vars
        assert failures < 2
    } catch (IOException failure) {
        assert failures == 2 && failure.message == 'early EOF'
    }
    assert attempts == (failures == 0 ? [0] : [0, 3])
    if (failures) assert overrides == ['GIT_CONFIG_COUNT=2', 'GIT_CONFIG_KEY_1=http.version', 'GIT_CONFIG_VALUE_1=HTTP/1.1']
}
println 'PASS: checkout preserves baseline variables, retries once with HTTP/1.1 and propagates repeated failure.'
