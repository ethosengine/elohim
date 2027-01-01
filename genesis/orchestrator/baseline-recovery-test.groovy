// Run from genesis/orchestrator after pnpm install with just test-baseline-recovery.
// Exercise the production methods with Jenkins steps backed by local fixture data.
import groovy.json.JsonOutput
import groovy.json.JsonSlurper
import org.codehaus.groovy.runtime.InvokerHelper

def source = new File('Jenkinsfile').text
def methods = ['checkoutCandidate', 'loadPipelineBaselines', 'analyzeChangeset', 'changeRequestBase', 'commitPresent', 'archivePipelineBaselines',
               'autoModeAnalyze', 'applyAlreadyBuiltFilter', 'runBuildGraph', 'maintainBuildStateContinuity', 'noteSkippedRange',
               'previousRunCommit', 'owedRange', 'noteOwedCut', 'noteHeldCut', 'notePassedCut', 'rangeNames', 'undelivered', 'sentClass', 'holdBarrierConsumers',
               'carriedIn', 'nameUndelivered', 'carryUndelivered', 'putCarried', 'dropCarried', 'settleCarried', 'barrierProducerOf', 'barrierRunId',
               'runClassFor', 'gateOnlyRun', 'rangeCutShort', 'recordPipelineResult', 'recordGenesisResult', 'buildCiSummary',
               'triggerPipeline', 'runClassBelowDeploy']
// A one-line method also brings the method after it; that one is not called here.
def methodText = { name ->
    def match = source =~ /(?ms)^(?:boolean|def) ${name}\([^\n]*\).*?^\}/
    assert match.find(): "missing Jenkinsfile method ${name}"
    match.group()
}
def scriptClass = new GroovyShell().parse(methods.collect(methodText).join('\n')).class

// Run one of the Jenkinsfile's own shell commands the way Jenkins does: sh -e, and a non-zero exit stops the run.
def realShell = { File repo, String command ->
    def builder = new ProcessBuilder('sh', '-e', '-c', command).directory(repo)
    builder.environment().putAll([GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_SYSTEM: '/dev/null', GIT_TERMINAL_PROMPT: '0',
        GIT_AUTHOR_NAME: 'fixture', GIT_AUTHOR_EMAIL: 'f@localhost', GIT_COMMITTER_NAME: 'fixture', GIT_COMMITTER_EMAIL: 'f@localhost'])
    def process = builder.start()
    def out = new StringBuilder(), err = new StringBuilder()
    process.waitForProcessOutput(out, err)
    assert process.exitValue() == 0: "${command}\n${err}"
    out.toString()
}

def fixture = { int number, Map history, String force = '', Map knownFiles = [:] ->
    def prior = null
    history.keySet().sort().each { n ->
        assert n < number
        prior = [number: n, result: 'SUCCESS', previousCompletedBuild: prior]
    }
    def state = [copies: [], dirs: [], messages: [], commands: [], published: [], files: [:], dir: '.', clean: false]
    def env = [JOB_NAME: 'orch/dev', BRANCH_NAME: 'dev', BUILD_NUMBER: "${number}"]
    def build = [number: number, result: null, previousCompletedBuild: prior]
    def binding = new Binding([env: env, currentBuild: build, params: [FORCE_COMMIT: force], BARRIER_PAIRS: ['elohim-holochain': 'elohim-edge'],
                               BARRIER_FAILED_START: 'FAILED_START', BARRIER_NOT_PROVISIONED: 'NOT_PROVISIONED'])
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
    binding.setVariable('archiveArtifacts', { Map opts -> state.published << state.files[state.dir]; state.resultThen = build.result })
    binding.setVariable('echo', { message -> state.messages << message.toString() })
    binding.setVariable('error', { message -> throw new IllegalStateException(message.toString()) })
    binding.setVariable('sh', { options ->
        String command = options instanceof Map ? options.script : options
        state.commands << command
        if (state.repo) return realShell(state.repo, (state.prelude ?: '') + command)
        if (command.contains('--git-path shallow')) return "${state.boundaries == null ? 0 : state.boundaries}\n"
        if (command.startsWith('git cat-file')) return knownFiles.keySet().any { command.contains(it) } ? 'commit' : 'missing'
        if (command.startsWith('git diff ')) return knownFiles.find { key, files -> command.contains(key) }?.value ?: ''
        if (command.startsWith('git rev-parse --is-shallow-repository')) {
            return (state.shallow == 'stuck' || (state.shallow && !state.commands.any { it.contains('--unshallow') })) ? 'true' : 'false'
        }
        if (command.startsWith('git merge-base HEAD refs/remotes/origin/dev ')) {
            // A shallow history answers with a common commit that is not the last one.
            return state.shallow == 'stuck' || (state.shallow && !state.commands.any { it.contains('--unshallow') }) ? 'e' * 40 : "${state.mergeBase ?: ''}\n"
        }
        if (command.startsWith('git rev-list --count ')) return state.untagged
        if (command.startsWith('git log -5 ')) return state.untaggedNames ?: ''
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
    assert request.state.messages.any { it.contains('[owed] earlier runs left 60b3e157..(unknown) unsettled') }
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
// The first run of a change request compares all of it: its last commit can be a note (PR 224 compared an
// empty one). Without a common commit it compares the last commit, as a first run of a branch does.
[['dev', base, 'whole.txt'], ['dev', null, 'note.md'], [null, base, 'note.md']].each { target, found, expected ->
    def first = fixture(1, [:], '', [(base): 'whole.txt', 'HEAD~1': 'note.md'])
    first.env.CHANGE_TARGET = target
    first.state.mergeBase = found
    assert first.script.autoModeAnalyze().changedFiles == [expected]: "${target} ${found}"
    assert target || !first.state.commands.any { it.contains('merge-base') || it.contains('shallow') }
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
// A run that dispatches nothing cannot settle what an earlier run owes. B went red and its cut is
// held. C is [skip ci], or somebody asks for MODE=status. The next run must still see B's file.
[['[skip ci]', 'status'], ['FAILURE', 'ABORTED', 'NOT_BUILT']].combinations().each { kind, red ->
    def idle = fixture(43, [(41): full, (42): full], '', [(base): 'b.txt'])
    idle.build.previousCompletedBuild.result = red
    idle.build.previousCompletedBuild.buildVariables = [LOADED_GLOBAL_BASELINE: base, GIT_COMMIT_FULL: 'b' * 40]
    idle.env.GIT_COMMIT_FULL = head
    if (kind == 'status') {
        idle.script.params.MODE = 'status'
        idle.script.autoModeAnalyze()
        idle.script.archivePipelineBaselines('plan')
    } else {
        idle.env.SKIP_CI = 'true'
    }
    idle.script.archivePipelineBaselines('post')
    def saved = idle.state.published.last()
    assert saved == full: "${kind} after ${red} moved the cut"
    def next = fixture(44, [(42): full, (43): saved], '', [(base): 'b.txt\nc.txt'])
    assert next.script.autoModeAnalyze().changedFiles == ['b.txt', 'c.txt']
}
// Only an owed cut is held. After a run that owes nothing, [skip ci] still lets its own push go;
// a status run never does.
[[[SKIP_CI: 'true'], null, head], [[:], 'status', base]].each { flags, mode, expected ->
    def clear = fixture(43, [(42): full], '', [(base): 'c.txt'])
    clear.build.previousCompletedBuild.buildVariables = [GIT_COMMIT_FULL: base]
    clear.env.putAll([GIT_COMMIT_FULL: head] + flags)
    clear.script.params.MODE = mode
    if (mode) clear.script.autoModeAnalyze()
    clear.script.archivePipelineBaselines('post')
    assert clear.state.published.last().__global__ == expected
}
// A skip tip can be checked out over an ordinary push that waited in the queue. Only a range whose
// every commit carries the tag lets go; an unanswered count holds. The three spellings are written out
// here, for the tip and for the range, so that neither place can lose one unseen.
assert source.contains('if (commitMsg =~ /(?i)\\[(skip ci|ci skip|no ci)\\]/) {'): 'Checkout reads other skip tags on the tip'
assert source.contains("def commitMsg = sh(script: 'git log -1 --format=%B', returnStdout: true).trim()"): 'a tag in the body of the tip is not read'
String untaggedRange = "-E -i --invert-grep --grep='\\[(skip ci|ci skip|no ci)\\]' ${base}..HEAD || true"
['0': head, '1': base, '': base].each { untagged, expected ->
    def waiting = fixture(43, [(42): full], '', [(base): 'p1.txt'])
    waiting.build.previousCompletedBuild.buildVariables = [GIT_COMMIT_FULL: base]
    waiting.env.putAll([SKIP_CI: 'true', GIT_COMMIT_FULL: head])
    waiting.state.untagged = untagged
    waiting.state.untaggedNames = 'abc1234 feat: p1\n'
    waiting.script.noteSkippedRange('docs [skip ci]')
    waiting.script.archivePipelineBaselines('post')
    assert waiting.state.commands.findAll { it.startsWith('git rev-list ') } == ["git rev-list --count ${untaggedRange}"]
    assert waiting.state.commands.findAll { it.startsWith('git log ') } ==
        (untagged == '0' ? [] : ["git log -5 --format='%h %s' ${untaggedRange}"])
    // A held cut is no mystery: the log names the commit that holds it.
    assert waiting.state.messages.any { it.contains('carry no skip tag') && it.endsWith('\nabc1234 feat: p1') } == (untagged != '0')
    assert waiting.state.published.last().__global__ == expected: "untagged='${untagged}'"
}
assert source.contains("env.SKIP_CI = 'true'\n                        }\n                        noteSkippedRange(commitMsg)\n")
// The same rule against real Git, with the production commands. A clone that is cut short inside the range must
// never be read as "every commit is tagged": it fetches the rest once, and holds when it cannot.
def scratch = new File('skip-range').absoluteFile
def gitCase = { String name, Closure build ->
    def origin = new File(scratch, "${name}/origin")
    assert origin.mkdirs()
    def git = { String command -> realShell(origin, "git ${command}").trim() }
    git('init -q -b dev .')
    git('config uploadpack.allowAnySHA1InWant true') // the forge also hands out a commit by its id
    def commit = { String message -> git("commit -q --allow-empty -m '${message}'"); git('rev-parse HEAD') }
    [origin: origin, git: git, commit: commit, since: build(git, commit)]
}
def cloneOf = { Map from, int depth ->
    def repo = new File(from.origin.parentFile, "clone-${depth}-${from.origin.parentFile.list().size()}")
    realShell(scratch, "git clone -q --no-tags --depth=${depth} 'file://${from.origin}' '${repo}'")
    repo
}
def skipRun = { File repo, String since, String prelude = '' ->
    def run = fixture(43, [(42): [__global__: since, 'elohim-edge': since]])
    run.build.previousCompletedBuild.buildVariables = [GIT_COMMIT_FULL: since]
    run.state.repo = repo
    run.state.prelude = prelude
    run.env.putAll([SKIP_CI: 'true', GIT_COMMIT_FULL: realShell(repo, 'git rev-parse HEAD').trim()])
    run.script.noteSkippedRange('docs [skip ci]')
    run.state.repo = null
    int asked = run.state.commands.size()
    run.script.archivePipelineBaselines('post')
    assert run.state.commands.size() == asked: 'post has no history to ask'
    [moved: run.state.published.last().__global__ == run.env.GIT_COMMIT_FULL, log: run.state.messages.join('\n'),
     deepened: run.state.commands.count { it.contains('--unshallow') }]
}
// Each spelling lets its commit go, in any letter case and also from the message body.
['[skip ci]', '[ci skip]', '[no ci]', '[Skip CI]', '[CI SKIP]', '[No Ci]'].eachWithIndex { tag, i ->
    def tagged = gitCase("tag-${i}") { git, commit ->
        String since = commit('feat: built')
        commit("docs: a ${tag}")
        commit("docs: b\n\n${tag}")
        since
    }
    assert skipRun(tagged.origin, tagged.since).with { moved && deepened == 0 }: tag
}
def mixed = gitCase('mixed') { git, commit ->
    String since = commit('feat: built')
    ['docs: a [skip ci]', 'feat: waits skip ci', 'docs: b [ci skip]', 'docs: c [no ci]'].each { commit(it) }
    since
}
assert skipRun(mixed.origin, mixed.since).with {
    !moved && deepened == 0 && log.contains('[baseline] 1 commits since') && log.contains(' feat: waits skip ci')
}
// Git does not know the previous commit, and cannot fetch it.
assert skipRun(mixed.origin, 'd' * 40).with { !moved && log.contains('unknown number of commits') }
// A linear history: the untagged commit lies behind the end of a two-commit clone.
def linear = gitCase('linear') { git, commit ->
    String since = commit('feat: built')
    ['feat: hidden', 'docs: a [skip ci]', 'docs: b [skip ci]', 'docs: c [skip ci]'].each { commit(it) }
    since
}
assert skipRun(cloneOf(linear, 2), linear.since).with {
    !moved && deepened == 1 && log.contains('[baseline] 1 commits since') && log.contains(' feat: hidden')
}
def cutOff = { Map from, int depth, String fetched ->
    def repo = cloneOf(from, depth)
    if (fetched) realShell(repo, "git fetch -q --no-tags --depth=1 origin ${fetched}")
    realShell(repo, "git remote set-url origin 'file://${scratch}/gone'")
    repo
}
assert skipRun(cutOff(linear, 2, linear.since), linear.since).with {
    !moved && deepened == 1 && log.contains('still cut short') && log.contains('unknown number of commits')
}
// The same clone, with a Git that dies in the middle of the walk. It has named no boundary by then, and that is not a 0.
String dyingWalk = 'git() { case "$*" in "rev-list --count"*) command git "$@";; rev-list*) command git "$@" | head -n 1; return 137;; *) command git "$@";; esac; }; '
def halfWalked = cutOff(linear, 2, linear.since)
assert realShell(halfWalked, "${dyingWalk}git rev-list ${linear.since}..HEAD || true").readLines().size() == 1
assert skipRun(halfWalked, linear.since, dyingWalk).with { !moved && deepened == 1 && log.contains('still cut short') }
// Every commit tagged: a clone that ends inside the range is completed once and lets go. One that ends at or
// below the previous commit is whole for this question, so nothing more is fetched.
def allTagged = gitCase('all-tagged') { git, commit ->
    commit('feat: older')
    String since = commit('feat: built')
    ['docs: a [skip ci]', 'docs: b [skip ci]', 'docs: c [skip ci]'].each { commit(it) }
    since
}
[[2, 1], [3, 1], [4, 0], [5, 0]].each { depth, deepens ->
    assert skipRun(cloneOf(allTagged, depth), allTagged.since).with { moved && deepened == deepens }: "depth ${depth}"
}
// A merge: one side reaches the previous commit, and the other is cut above an untagged commit.
def merged = gitCase('merged') { git, commit ->
    commit('feat: root')
    git('switch -q -c side')
    ['feat: on the side', 'docs: s1 [skip ci]', 'docs: s2 [skip ci]'].each { commit(it) }
    git('switch -q dev')
    String since = commit('feat: built')
    commit('docs: a [skip ci]')
    git("merge -q --no-ff -m 'docs: merge [skip ci]' side")
    since
}
def oneSide = cloneOf(merged, 3)
realShell(oneSide, "git merge-base --is-ancestor ${merged.since} HEAD") // reachable, and still not whole
assert skipRun(oneSide, merged.since).with {
    !moved && deepened == 1 && log.contains('[baseline] 1 commits since') && log.contains(' feat: on the side')
}
assert skipRun(cutOff(merged, 3, null), merged.since).with { !moved && deepened == 1 && log.contains('still cut short') }
scratch.deleteDir()
// No answer about the boundary is not an answer: only a plain 0 is.
['', 'fatal: no'].each { boundaries ->
    def unsure = fixture(43, [(42): full])
    unsure.build.previousCompletedBuild.buildVariables = [GIT_COMMIT_FULL: base]
    unsure.env.putAll([SKIP_CI: 'true', GIT_COMMIT_FULL: head])
    unsure.state.boundaries = boundaries
    unsure.state.untagged = '0'
    unsure.script.noteSkippedRange('docs [skip ci]')
    unsure.script.archivePipelineBaselines('post')
    assert unsure.state.published.last().__global__ == base
}
// [owed:let-go] is a word about the whole range from the cut, so it also counts when nobody could count the
// commits: the previous run recorded no commit, or Git gave no answer. Without the word both hold.
[[null, '0'], [base, '']].each { previous, untagged ->
    [' [owed:let-go]', ''].each { word ->
        def unknown = fixture(43, [(42): full])
        unknown.build.previousCompletedBuild.buildVariables = [GIT_COMMIT_FULL: previous]
        unknown.env.putAll([SKIP_CI: 'true', GIT_COMMIT_FULL: head])
        unknown.state.untagged = untagged
        unknown.script.noteSkippedRange("docs [skip ci]${word}")
        unknown.script.archivePipelineBaselines('post')
        assert unknown.state.published.last().__global__ == (word ? head : base): "${previous} '${untagged}'${word}"
        assert unknown.state.messages.any { it.contains('[owed]') && it.contains('LET GO on purpose: 60b3e157..1351b119') } == !!word
    }
}
// "Owed" means that the cut is behind the previous run's commit. A commit that is already settled and then
// runs again and ends red leaves no range, also with FORCE_COMMIT or a fixed mode. So a skipped tip lets
// its own commits go, and an ordinary one compares from the settled commit.
[['FAILURE', 'ABORTED', 'NOT_BUILT'], [[:], [FORCE_COMMIT: 'c' * 40], [MODE: 'rebuild-edge']]].combinations().each { red, asked ->
    def again = fixture(43, [(42): full], '', [(base): '', ('c' * 40): 'old.txt'])
    again.build.previousCompletedBuild.buildVariables = [GIT_COMMIT_FULL: base]
    again.env.GIT_COMMIT_FULL = base
    again.script.params.putAll(asked)
    if (!asked.MODE) again.script.autoModeAnalyze()
    again.script.archivePipelineBaselines('plan')
    again.build.result = red
    again.script.archivePipelineBaselines('post')
    assert again.state.published.last() == full && again.env.LOADED_GLOBAL_BASELINE == base
    assert again.state.messages.any { it.contains('no range is held, the cut is this commit') }
    def afterwards = { fixture(44, [(42): full, (43): again.state.published.last()], '', [(base): 'next.txt']).with { next ->
        next.build.previousCompletedBuild.result = red
        next.build.previousCompletedBuild.buildVariables = [LOADED_GLOBAL_BASELINE: base, GIT_COMMIT_FULL: base]
        next.env.GIT_COMMIT_FULL = head
        next
    } }
    def skipped = afterwards()
    skipped.env.SKIP_CI = 'true'
    skipped.state.untagged = '0'
    skipped.script.noteSkippedRange('docs [skip ci]')
    skipped.script.archivePipelineBaselines('post')
    assert skipped.state.published.last().__global__ == head && !skipped.state.messages.any { it.contains('[owed]') }
    assert afterwards().script.autoModeAnalyze().changedFiles == ['next.txt']
}
// Two ordinary commits waited under one skipped tip. The next ordinary push sees both.
def two = fixture(43, [(42): full], '', [(base): ''])
two.build.previousCompletedBuild.buildVariables = [GIT_COMMIT_FULL: base]
two.env.putAll([SKIP_CI: 'true', GIT_COMMIT_FULL: head])
two.state.untagged = '2\n'
two.script.noteSkippedRange('docs [skip ci]')
two.script.archivePipelineBaselines('post')
assert two.state.messages.any { it.contains('2 commits since 60b3e157 carry no skip tag') }
def afterTwo = fixture(44, [(43): two.state.published.last()], '', [(base): 'p1.txt\np2.txt\nnext.txt'])
afterTwo.build.previousCompletedBuild.buildVariables = [GIT_COMMIT_FULL: head]
assert afterTwo.script.autoModeAnalyze().changedFiles == ['p1.txt', 'p2.txt', 'next.txt']
// [owed:let-go] drops owed work on purpose, and only beside the skip tag on a run that is neither
// red nor MODE=status. "owed" is what makes it owed: a red run before, or an untagged commit under the tip.
[['red', '0'], ['queued', '1']].each { owed, untagged ->
    [['docs [skip ci] [owed:let-go]', null, null, head], ['docs [skip ci] [OWED:LET-GO]', null, null, head],
     ['docs [skip ci]', null, null, base], ['docs [owed:let-go]', null, 'FAILURE', base],
     ['docs [skip ci] [owed:let-go]', null, 'FAILURE', base], ['docs [skip ci] [owed:let-go]', null, 'ABORTED', base],
     ['docs [skip ci] [owed:let-go]', 'status', null, base]].each { message, mode, result, expected ->
        def tip = fixture(43, [(41): full, (42): full], '', [(base): 'b.txt'])
        tip.build.previousCompletedBuild.buildVariables =
            [LOADED_GLOBAL_BASELINE: base, GIT_COMMIT_FULL: owed == 'red' ? 'b' * 40 : base]
        if (owed == 'red') tip.build.previousCompletedBuild.result = 'FAILURE'
        tip.build.result = result
        tip.script.params.MODE = mode
        tip.env.GIT_COMMIT_FULL = head
        if (message.contains('[skip ci]')) tip.env.SKIP_CI = 'true'
        tip.state.untagged = untagged
        tip.script.noteSkippedRange(message)
        tip.script.archivePipelineBaselines('post')
        String at = "${owed}, '${message}', mode=${mode}, result=${result}"
        assert tip.state.published.last().__global__ == expected: at
        assert tip.state.messages.any { it.contains('[owed]') && it.contains('LET GO on purpose: 60b3e157..1351b119') } == (expected == head): at
        assert tip.state.messages.any { it.contains('[owed] held for the next run: 60b3e157..1351b119') } == (expected == base): at
        assert tip.state.messages.any { it.contains('[owed:let-go] ignored') } == !message.contains('[skip ci]'): at
    }
}
// Alone the word is inert: an ordinary run with it still compares what is owed.
def alone = fixture(43, [(41): full, (42): full], '', [(base): 'b.txt\nc.txt'])
alone.build.previousCompletedBuild.result = 'FAILURE'
alone.build.previousCompletedBuild.buildVariables = [LOADED_GLOBAL_BASELINE: base, GIT_COMMIT_FULL: 'b' * 40]
alone.env.GIT_COMMIT_FULL = head
alone.script.noteSkippedRange('fix: c [owed:let-go]')
assert !alone.env.OWED_LET_GO && !alone.env.SKIP_CI
assert alone.script.autoModeAnalyze().changedFiles == ['b.txt', 'c.txt']
// A run that loads a cut other than the previous run's commit names the range. A clean one says nothing.
assert alone.state.messages.any {
    it.contains('[owed] earlier runs left 60b3e157..bbbbbbbb unsettled') && it.contains('covers 60b3e157..1351b119')
}
[(base): false, (head): true].each { previous, owes ->
    def loads = fixture(43, [(42): full], '', [(base): 'c.txt'])
    loads.build.previousCompletedBuild.buildVariables = [GIT_COMMIT_FULL: previous]
    loads.script.autoModeAnalyze()
    assert loads.state.messages.any { it.contains('[owed]') } == owes
}
// A run that holds the cut names what it selected and did not deliver. It never guesses: without an
// answer from the range it says so, also when it dispatched a fixed set. A pipeline that went green below
// the class the range asked for built nothing of it, so it is named; one the range asked only to verify is not.
def done = [elohim: head, 'elohim-edge': head]
[[[RANGE_PIPELINES: 'elohim-edge=build,elohim=build', PIPELINES_TO_RUN: 'elohim-edge,elohim,elohim-genesis'], [elohim: head], 'delivered: elohim-edge, elohim-genesis', false],
 [[RANGE_PIPELINES: 'elohim=build', PIPELINES_TO_RUN: 'elohim'], done, 'delivered: none', false],
 [[RANGE_PIPELINES: 'none', PIPELINES_TO_RUN: ''], done, 'delivered: none', false],
 [[RANGE_PIPELINES: 'elohim-edge=build', PIPELINES_TO_RUN: 'elohim-edge', EDGE_VALIDATE_ONLY_FROM_TAG: 'true'], done, 'delivered: elohim-edge', false],
 [[RANGE_PIPELINES: 'elohim-edge=build', PIPELINES_TO_RUN: 'elohim-edge', DEPLOY_ONLY_FROM_TAG: 'true'], done, 'delivered: elohim-edge', false],
 [[RANGE_PIPELINES: 'elohim-edge=build', PIPELINES_TO_RUN: 'elohim-edge', BY_PARAMETER: true], done, 'delivered: elohim-edge', false],
 [[RANGE_PIPELINES: 'elohim-edge=build,elohim=deploy', PIPELINES_TO_RUN: 'elohim-edge,elohim',
   PIPELINE_RUN_CLASSES: 'elohim-edge=measure,elohim=measure'], done, 'delivered: elohim-edge, elohim', false],
 [[RANGE_PIPELINES: 'elohim-edge=verify', PIPELINES_TO_RUN: 'elohim-edge', PIPELINE_RUN_CLASSES: 'elohim-edge=verify'], done, 'delivered: none', false],
 [[RANGE_PIPELINES: 'elohim=build', PIPELINES_TO_RUN: 'elohim-edge', EDGE_VALIDATE_ONLY_FROM_TAG: 'true'], done, 'delivered: none', false],
 [[RANGE_PIPELINES: 'elohim-edge=build', PIPELINES_TO_RUN: 'elohim-edge', EDGE_VALIDATE_ONLY_FROM_TAG: 'true', BRANCH_NAME: 'topic'], done, 'delivered: none', false],
 [[PIPELINES_TO_RUN: 'elohim-edge'], [:], 'delivered: elohim-edge', true],
 [[:], [:], null, true]].each { flags, recorded, names, unasked ->
    ['status', 'auto'].each { mode ->
        def holds = fixture(43, [(42): full])
        holds.env.putAll([GIT_COMMIT_FULL: head, LOADED_GLOBAL_BASELINE: base,
                          PIPELINE_BASELINES: JsonOutput.toJson(full + recorded)] + flags)
        holds.script.params.putAll([MODE: mode, DEPLOY_ONLY: flags.BY_PARAMETER])
        if (mode == 'auto') holds.build.result = 'FAILURE'
        holds.script.archivePipelineBaselines('post')
        def line = holds.state.messages.find { it.contains('[owed] held for the next run: 60b3e157..1351b119') }
        assert line && line.contains('Selected here') == (names != null) && (!names || line.split('[.] ').any { it.endsWith(names) }): "${flags} ${line}"
        assert line.contains('did not work out which pipelines the range needs') == unasked: line
        assert !holds.state.messages.any { it.contains('the cut moves past') }
    }
}
// A green or UNSTABLE run still moves the cut when a tag or a fixed mode left selected work out. That work is lost, so the log names it. An ordinary green run,
// a rerun of the same commit and a skip tip over tagged commits have nothing to say.
[[[RANGE_PIPELINES: 'elohim-edge=build,elohim=build', PIPELINES_TO_RUN: 'elohim-edge', EDGE_VALIDATE_ONLY_FROM_TAG: 'true'], ['elohim-edge': head], null, base, 'delivered: elohim-edge, elohim'],
 [[RANGE_PIPELINES: 'elohim=build', PIPELINES_TO_RUN: 'elohim-edge', EDGE_VALIDATE_ONLY_FROM_TAG: 'true'], ['elohim-edge': head], null, base, 'delivered: elohim'],
 [[RANGE_PIPELINES: 'elohim-edge=build,elohim=build', PIPELINES_TO_RUN: 'elohim-edge,elohim'], ['elohim-edge': head], 'UNSTABLE', base, 'delivered: elohim'],
 [[PIPELINES_TO_RUN: 'elohim-edge'], done, null, base, 'did not work out which pipelines the range needs'],
 [[RANGE_PIPELINES: 'elohim-edge=build,elohim=build', PIPELINES_TO_RUN: 'elohim-edge,elohim'], done, null, base, null],
 [[RANGE_PIPELINES: 'elohim=build', PIPELINES_TO_RUN: 'elohim,elohim-genesis'], done, 'UNSTABLE', base, null],
 [[RANGE_PIPELINES: 'none', PIPELINES_TO_RUN: ''], [:], null, base, null],
 [[PIPELINES_TO_RUN: 'elohim-edge'], done, null, head, null],
 [[SKIP_CI: 'true'], [:], null, base, null]].each { flags, recorded, result, cut, says ->
    def passes = fixture(43, [(42): full])
    passes.build.previousCompletedBuild.buildVariables = [GIT_COMMIT_FULL: cut]
    passes.build.result = result
    passes.env.putAll([GIT_COMMIT_FULL: head, LOADED_GLOBAL_BASELINE: cut,
                       PIPELINE_BASELINES: JsonOutput.toJson(full + recorded + [__global__: cut])] + flags)
    passes.script.archivePipelineBaselines('post')
    assert passes.state.published.last().__global__ == head
    def lines = passes.state.messages.findAll { it.contains('[owed]') }
    assert lines.size() == (says ? 1 : 0): "${flags} ${lines}"
    assert !says || (lines[0].contains('the cut moves past 60b3e157..1351b119, and no later run compares it again') && lines[0].endsWith(says)): lines
}
// Row 322. A pipeline whose deploy was refused, whose job is missing or whose record the barrier put back delivered
// nothing. The UNSTABLE run moves the cut, and the checkpoint names the pipeline until it delivers. No run sends it for that.
// The answers go through the production handlers.
def oldEdge = 'a' * 40
def ordinary = [success: true, unstable: true, result: 'UNSTABLE', duration: 1000]
def refusal = ordinary + [deployRefused: true]
def missingJob = [success: true, skipped: true, result: 'NOT_PROVISIONED', error: 'No item named elohim-edge found']
def greenRun = [success: true, unstable: false, result: 'SUCCESS', duration: 1000]
def redRun = [success: false, unstable: false, result: 'FAILURE', duration: 1000]
def howTo = ['elohim-edge': '[build:edge] [edge:roll]', elohim: '[build:app]', 'elohim-holochain': '[build:dna]; a run waits for it only beside a pipeline that needs it, like elohim-edge']
def owedLine = { name, commit -> "undelivered: ${name} since ${commit.take(8)}, send it with ${howTo[name]}".toString() }
// The App's archived intent makes the same UNSTABLE a readiness refusal; its own pass sends it again.
def readiness = ordinary + [readiness: true]
// Sends the answers through the handlers as one level does, then runs post. `prior` is what the run loaded.
def settleRun = { Map flags, Map answers, Map prior = [:] ->
    def run = fixture(43, [(42): full])
    run.build.previousCompletedBuild.buildVariables = [GIT_COMMIT_FULL: base]
    def before = full + ['elohim-edge': oldEdge, elohim: oldEdge] + prior
    run.env.putAll([GIT_COMMIT_FULL: head, LOADED_GLOBAL_BASELINE: before.__global__ ?: '', PIPELINE_BASELINES: JsonOutput.toJson(before)] + flags)
    def vars = run.script.binding
    vars.setVariable('unstable', { message -> run.build.result = 'UNSTABLE' })
    vars.setVariable('readinessRefusal', { name, result -> result.readiness ? [intentCid: 'x', commit: head] : null })
    def records = [:] + before
    def results = answers.collectEntries { name, answer -> [(name): [:] + answer] }
    results.each { name, answer -> run.script.recordPipelineResult(name, answer, records) }
    run.script.holdBarrierConsumers(results.keySet().toList(), results, records)
    run.env.BUILD_RESULTS = JsonOutput.toJson(results)
    run.env.PIPELINE_BASELINES = JsonOutput.toJson(records)
    run.build.description = 'auto: x'
    if (results.values().any { it.unstable || it.skipped }) run.build.result = 'UNSTABLE'
    if (results.values().any { !it.success }) run.build.result = 'FAILURE'
    run.script.archivePipelineBaselines('post')
    run
}
def both = [RANGE_PIPELINES: 'elohim-edge=build,elohim=build,elohim-holochain=build', PIPELINES_TO_RUN: 'elohim-holochain,elohim-edge,elohim']
def barrier = ordinary + [barrierRun: 'dna#1']
[['refused deploy', both, ['elohim-edge': refusal, elohim: greenRun], ['elohim-edge']],
 ['missing job', both, ['elohim-edge': missingJob, elohim: greenRun], ['elohim-edge']],
 ['two at once', both, ['elohim-edge': refusal, elohim: missingJob], ['elohim-edge', 'elohim']],
 ['App publish refused', both, ['elohim-edge': greenRun, elohim: refusal], ['elohim']],
 // Edge ended UNSTABLE before its deploy stage could say so; only the producer's verdict tells. DNA is owed with it,
 // also when only a sweettest had selected DNA.
 ['barrier', both, ['elohim-holochain': ordinary, 'elohim-edge': barrier, elohim: greenRun], ['elohim-edge', 'elohim-holochain']],
 ['barrier, DNA to verify', [RANGE_PIPELINES: 'elohim-edge=build,elohim-holochain=verify', PIPELINE_RUN_CLASSES: 'elohim-holochain=verify', PIPELINES_TO_RUN: 'elohim-holochain,elohim-edge'],
  ['elohim-holochain': ordinary, 'elohim-edge': barrier], ['elohim-edge', 'elohim-holochain']],
 ['late but green DNA', both, ['elohim-holochain': greenRun, 'elohim-edge': barrier + [deployRefused: true]], ['elohim-edge']],
 // The range asked for a build, so a refused redeploy of old images leaves it owed.
 ['deploy-only refused', both + [DEPLOY_ONLY_FROM_TAG: 'true'], ['elohim-edge': refusal], ['elohim-edge']],
 ['validate-only, job missing', both + [EDGE_VALIDATE_ONLY_FROM_TAG: 'true'], ['elohim-edge': missingJob], ['elohim-edge']],
 // Not the range's own work, but somebody asked for it.
 ['fixed mode', [PIPELINES_TO_RUN: 'elohim-edge'], ['elohim-edge': refusal], ['elohim-edge']],
 // Delivered, somebody else's to send again, or nothing that a later run should build.
 ['tests unstable', both, ['elohim-edge': ordinary, elohim: ordinary], []],
 ['green barrier', both, ['elohim-holochain': greenRun, 'elohim-edge': barrier, elohim: greenRun], []],
 ['App not ready', both, ['elohim-edge': greenRun, elohim: readiness], []],
 ['pending pass', [RANGE_PIPELINES: 'none', PIPELINES_TO_RUN: 'elohim', PENDING_DEPLOY_DISPATCH: 'elohim'], [elohim: refusal], []],
 ['deploy-only alone', [RANGE_PIPELINES: 'none', PIPELINES_TO_RUN: 'elohim-edge', DEPLOY_ONLY_FROM_TAG: 'true'], ['elohim-edge': refusal], []],
 ['verify only', [RANGE_PIPELINES: 'elohim-edge=verify', PIPELINE_RUN_CLASSES: 'elohim-edge=verify', PIPELINES_TO_RUN: 'elohim-edge'], ['elohim-edge': missingJob], []],
 // Off dev and main the range asked only to verify, and the run sends a full Edge build all the same.
 ['gate-only build', [BRANCH_NAME: 'topic', RANGE_PIPELINES: 'elohim-edge=verify', PIPELINE_RUN_CLASSES: 'elohim-edge=build', PIPELINES_TO_RUN: 'elohim-edge'], ['elohim-edge': missingJob], ['elohim-edge']],
 ['green validate-only', both + [EDGE_VALIDATE_ONLY_FROM_TAG: 'true'], ['elohim-edge': greenRun], []]].each { at, flags, answers, waits ->
    def run = settleRun(flags, answers)
    def saved = run.state.published.last()
    assert saved.__global__ == head: at
    assert (saved.__undelivered__ ?: [:]) == waits.collectEntries { [(it): head] }: at
    assert saved.containsKey('__undelivered__') == !!waits: at
    waits.each { if (it != 'elohim-holochain') assert saved[it] == oldEdge: at }
    // The log and the description say it, beside what they held. Without a name nothing is said and no colour changes.
    def says = waits.collect { owedLine(it, head) }
    assert run.state.messages.findAll { it.contains('undelivered: ') } == says.collect { "⚠️  [owed] ${it}".toString() }: at
    assert run.build.description == (['auto: x'] + says).join(' | '): at
    assert run.build.result == (answers.values().any { it.unstable || it.skipped } ? 'UNSTABLE' : null): at
    // What is carried is not lost.
    assert !run.state.messages.any { it.contains('the cut moves past') && waits.any { name -> it =~ /delivered: .*\b${name}(,|$)/ } }: at
    if (at == 'App not ready') assert saved.__pendingDeploy__ && saved.elohim == oldEdge
}
// A name leaves the map when its own build delivers. Else its first commit stays. The name never changes the
// run's result.
def owedEdge = [__undelivered__: ['elohim-edge': base]]
[['green', both, ['elohim-edge': greenRun], null], ['tests unstable', both, ['elohim-edge': ordinary], null],
 ['fixed mode', [PIPELINES_TO_RUN: 'elohim-edge'], ['elohim-edge': greenRun], null],
 ['refused again', both, ['elohim-edge': refusal], base], ['job missing', both, ['elohim-edge': missingJob], base],
 ['refused by tag', [RANGE_PIPELINES: 'elohim-edge=build', PIPELINES_TO_RUN: 'elohim-edge', FORCE_BUILD_PIPELINES: 'elohim-edge'], ['elohim-edge': refusal], base],
 ['put back by the barrier', both, ['elohim-holochain': ordinary, 'elohim-edge': barrier], base],
 ['validate-only', both + [EDGE_VALIDATE_ONLY_FROM_TAG: 'true'], ['elohim-edge': greenRun], base],
 ['measure', both + [PIPELINE_RUN_CLASSES: 'elohim-edge=measure'], ['elohim-edge': greenRun], base],
 ['deploy-only', both + [DEPLOY_ONLY_FROM_TAG: 'true'], ['elohim-edge': greenRun], base],
 ['not sent', both, [elohim: greenRun], base],
 ['red', both, ['elohim-edge': redRun], base],
 ['delivered beside a red App', both, ['elohim-edge': greenRun, elohim: redRun], null],
 ['aborted', both, ['elohim-edge': redRun + [wasted: true, result: 'ABORTED']], base]].each { at, flags, answers, left ->
    def run = settleRun(flags, answers, owedEdge)
    assert run.state.published.last().__undelivered__?.get('elohim-edge') == left: at
    assert run.state.messages.any { it.contains(owedLine('elohim-edge', base)) } == !!left: at
    assert run.build.result == (answers.values().any { !it.success } ? 'FAILURE' : answers.values().any { it.unstable || it.skipped } ? 'UNSTABLE' : null): at
    assert run.state.resultThen == run.build.result: at
}
// DNA and the App leave with a SUCCESS that the run waited for. DNA needs no Edge beside it. UNSTABLE is a verdict on
// which Edge refuses its deploy, and for the App it can be a readiness refusal whose evidence is missing.
def owedDna = [__undelivered__: ['elohim-holochain': base]], owedApp = [__undelivered__: [elohim: base]]
def started = [success: true, dispatched: true, result: 'DISPATCHED']
[['green', ['elohim-holochain': greenRun, 'elohim-edge': greenRun], null], ['green alone', ['elohim-holochain': greenRun], null],
 ['green, Edge failed', ['elohim-holochain': greenRun, 'elohim-edge': redRun], null], ['not waited for', ['elohim-holochain': started], base],
 ['unstable alone', ['elohim-holochain': ordinary], base], ['unstable, Edge failed', ['elohim-holochain': ordinary, 'elohim-edge': redRun], base],
 ['unstable, Edge refused', ['elohim-holochain': ordinary, 'elohim-edge': barrier], base], ['failed', ['elohim-holochain': redRun], base]].each { at, answers, left ->
    def run = settleRun(both, answers, owedDna)
    assert run.state.published.last().__undelivered__?.get('elohim-holochain') == left: at
    assert run.state.messages.any { it.contains('elohim-holochain: accepted into the queue; start and result unknown. It stays undelivered') } == (at == 'not waited for'): at
}
[['green', greenRun, null], ['unstable, evidence missing', ordinary, base], ['not ready', readiness, base], ['refused', refusal, base]].each { at, answer, left ->
    assert settleRun(both, [elohim: answer], owedApp).state.published.last().__undelivered__?.get('elohim') == left: at
}
// The App can stand in both maps. A refusal of the re-dispatch drops the intent and leaves the name; so does a green
// re-dispatch, because it is sent as a deploy and not as a build.
def notReady = settleRun(both, [elohim: readiness], owedApp).state.published.last()
assert notReady.__pendingDeploy__
def passFlags = [RANGE_PIPELINES: 'none', PIPELINES_TO_RUN: 'elohim', PENDING_DEPLOY_DISPATCH: 'elohim', PIPELINE_RUN_CLASSES: 'elohim=deploy']
[refusal, redRun, greenRun].each { answer ->
    def after = settleRun(passFlags, [elohim: answer], notReady).state.published.last()
    assert after.__undelivered__ == [elohim: base] && !after.containsKey('__pendingDeploy__'): answer
}
def appBoth = settleRun(both, [elohim: missingJob], [__pendingDeploy__: [intentCid: 'old', commit: base]]).state.published.last()
assert appBoth.__undelivered__ == [elohim: head] && appBoth.__pendingDeploy__.intentCid == 'old'
// No run ever waits for these two, so an accepted dispatch clears the name, and the log says what that is worth.
['elohim-storybook', 'elohim-steward'].each { name ->
    def flags = [RANGE_PIPELINES: "${name}=build".toString(), PIPELINES_TO_RUN: name]
    def run = settleRun(flags, [(name): started], [__undelivered__: [(name): base]])
    assert !run.state.published.last().containsKey('__undelivered__') && run.build.result == null
    assert run.state.messages.any { it.contains("${name}: accepted into the queue; start and result unknown. No later run names it") }
    assert settleRun(flags, [(name): missingJob], [__undelivered__: [(name): base]]).state.published.last().__undelivered__ == [(name): base]
}
assert !settleRun(both, ['elohim-holochain': started]).state.messages.any { it.contains('accepted into the queue') }
// A red run holds the cut and saves the name.
def redBeside = settleRun(both, ['elohim-edge': refusal, elohim: redRun]).state.published.last()
assert redBeside.__global__ == base && redBeside.__undelivered__ == ['elohim-edge': head]
// A deploy that was refused before the child ended red is stored like any other; the red handling stays.
[redRun, redRun + [wasted: true, result: 'ABORTED']].each { ended ->
    def run = settleRun(both, [elohim: ended + [deployRefused: true]])
    assert run.state.published.last().__undelivered__ == [elohim: head] && run.state.published.last().__global__ == base && run.build.result == 'FAILURE'
    assert !settleRun(passFlags, [elohim: ended + [deployRefused: true]]).state.published.last().containsKey('__undelivered__')
}
// The names in the log are the ones Checkout reads. A pipeline without a tag says how it goes out.
def aliases = new GroovyShell().evaluate(source.find(/(?s)def buildTagAliases = (\[.*?\n +\])/) { all, list -> list })
def tagged = fixture(43, [(42): full])
tagged.script.nameUndelivered(aliases.collectEntries { tag, name -> [(name): head] } + ['elohim-storybook': head])
aliases.each { tag, name -> assert tagged.state.messages.any { it.contains("undelivered: ${name} since 1351b119, send it with [build:${tag}]") }: name }
assert tagged.state.messages.count { it.contains('send it with') } == aliases.size()
assert tagged.state.messages.any { it.endsWith('undelivered: elohim-storybook since 1351b119, no build tag; it goes out with a change to its own files. [skip ci] [owed:let-go] drops it with every other name and all owed work') }
assert tagged.build.description.startsWith('undelivered: ')

// The next run. These two checkpoints are what the handlers save; timer-dispatch.test.mjs ('row 322') reads the same
// two lines and gives them to the filter, so that the two halves cannot drift.
String CHECKPOINT_EDGE_REFUSED = '{"__global__":"1351b1194333711ab95b07f2ba64c0a0df9d4e78","elohim-edge":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","elohim":"1351b1194333711ab95b07f2ba64c0a0df9d4e78","__undelivered__":{"elohim-edge":"1351b1194333711ab95b07f2ba64c0a0df9d4e78"}}'
String CHECKPOINT_APP_MISSING = '{"__global__":"1351b1194333711ab95b07f2ba64c0a0df9d4e78","elohim-edge":"1351b1194333711ab95b07f2ba64c0a0df9d4e78","elohim":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","__undelivered__":{"elohim":"1351b1194333711ab95b07f2ba64c0a0df9d4e78"}}'
def refusedRun = settleRun(both, ['elohim-edge': refusal, elohim: greenRun]).state.published.last()
[(CHECKPOINT_EDGE_REFUSED): refusedRun, (CHECKPOINT_APP_MISSING): settleRun(both, ['elohim-edge': greenRun, elohim: missingJob]).state.published.last()].each { text, saved ->
    assert new JsonSlurper().parseText(text) == saved.subMap(['__global__', 'elohim-edge', 'elohim', '__undelivered__'])
    def next = fixture(44, [(43): saved], '', [(head): 'doc.md'])
    next.build.previousCompletedBuild.result = 'UNSTABLE'
    next.build.previousCompletedBuild.buildVariables = [LOADED_GLOBAL_BASELINE: base, GIT_COMMIT_FULL: head]
    next.env.GIT_COMMIT_FULL = 'c' * 40
    assert next.script.autoModeAnalyze().changedFiles == ['doc.md']
    def owed = saved.__undelivered__.keySet().toList()
    next.script.archivePipelineBaselines('plan') // an abort from here on leaves this checkpoint
    assert next.state.published.last() == saved
    // What the filter is asked: the names stand in the records only, never among what is sent or forced.
    ['WEBHOOK', 'TIMER'].each { trigger ->
        def question = [:]
        next.env.BUILD_TRIGGER = trigger
        next.script.binding.setVariable('writeJSON', { Map opts -> question = opts.json })
        next.script.binding.setVariable('sh', { options -> 1 })
        assert next.script.applyAlreadyBuiltFilter([]) == []
        assert question == [trigger: trigger, headSha: 'c' * 40, pipelines: [], baselines: saved, forced: []]
    }
}
// The third run, a documents push or the timer after two refusals, sends nothing and still names the first commit.
def third = settleRun([RANGE_PIPELINES: 'none', PIPELINES_TO_RUN: ''], [:], settleRun(both, ['elohim-edge': refusal], owedEdge).state.published.last())
assert third.state.published.last().__undelivered__ == ['elohim-edge': base] && third.build.result == null
assert third.build.description == 'auto: x | ' + owedLine('elohim-edge', base)
// A run that ends red, is aborted, only reads, or skips keeps the map; the word beside the skip tag drops it, also
// when the UNSTABLE run left no range owed.
[['docs [skip ci]', null, null, true], ['docs [skip ci] [owed:let-go]', null, null, false],
 ['docs [skip ci] [owed:let-go]', null, 'FAILURE', true], ['docs [skip ci] [owed:let-go]', 'status', null, true],
 ['docs [owed:let-go]', null, null, true], ['docs', 'status', null, true], ['docs', null, 'FAILURE', true],
 ['docs', null, 'ABORTED', true]].each { message, mode, result, stays ->
    def tip = fixture(44, [(43): refusedRun], '', [(head): 'doc.md'])
    tip.build.previousCompletedBuild.result = 'UNSTABLE'
    tip.build.previousCompletedBuild.buildVariables = [LOADED_GLOBAL_BASELINE: base, GIT_COMMIT_FULL: head]
    tip.build.result = result
    tip.script.params.MODE = mode
    tip.env.GIT_COMMIT_FULL = 'c' * 40
    tip.state.untagged = '0'
    if (message.contains('[skip ci]')) { tip.env.SKIP_CI = 'true' }
    tip.script.noteSkippedRange(message)
    if (!tip.env.SKIP_CI) tip.script.autoModeAnalyze()
    tip.script.archivePipelineBaselines('post')
    String at = "'${message}', mode=${mode}, result=${result}"
    assert tip.state.published.last().__undelivered__ == (stays ? ['elohim-edge': head] : null): at
    assert tip.state.messages.any { it.contains('LET GO on purpose: elohim-edge. No later run names them') } == !stays: at
    assert tip.state.messages.any { it.contains(owedLine('elohim-edge', head)) } == stays: at
    assert tip.build.result == result && (tip.build.description == owedLine('elohim-edge', head)) == stays: at
}
// A lost archive between does not lose the map, because the cut has moved past the work. A later checkpoint without
// it does: the name was delivered. An old checkpoint has no map, and one that is no map is nothing.
assert fixture(45, [(43): refusedRun, (44): null]).script.loadPipelineBaselines().__undelivered__ == ['elohim-edge': head]
assert !fixture(45, [(43): refusedRun, (44): full]).script.loadPipelineBaselines().containsKey('__undelivered__')
// The same when that later checkpoint has no usable cut and the loader takes the cut from the older one.
assert fixture(45, [(43): refusedRun, (44): [__global__: 'b' * 40]]).with { !script.loadPipelineBaselines().containsKey('__undelivered__') && state.copies == [44, 43] }
assert fixture(45, [(44): full]).with { script.loadPipelineBaselines() == full }
assert fixture(45, [(44): full + [__undelivered__: 'x']]).script.loadPipelineBaselines() == full
// A damaged entry goes, the good one and the cut stay, and the map cannot outgrow one env string.
['elohim-app': 'x' * 200000, 'elohim-epr': head.take(8), ('a' * 65): head, 'Not a name': head, 'elohim-dna': null].each { name, since ->
    assert fixture(45, [(44): full + [__undelivered__: [(name): since, 'elohim-edge': head]]]).script.loadPipelineBaselines() == full + [__undelivered__: ['elohim-edge': head]]: name
}
assert fixture(45, [(44): full + [__undelivered__: (1..5000).collectEntries { [("job-${it}".toString()): head] }]]).script.loadPipelineBaselines().__undelivered__.size() == 32
// A first run loaded no cut. It saves its own commit like any other, and the name goes on without a cut to hold.
def firstRefused = settleRun(both, ['elohim-edge': refusal, elohim: greenRun], [__global__: null]).state.published.last()
assert firstRefused.__global__ == head
assert fixture(44, [(43): firstRefused]).script.loadPipelineBaselines().__undelivered__ == ['elohim-edge': head]
// With no per-pipeline record at all, the checkpoint still carries the marker that the next run asks for.
def bare = fixture(3, [(2): [__global__: base, __emptyPipelineBaseline__: base]])
bare.env.putAll([GIT_COMMIT_FULL: head, LOADED_GLOBAL_BASELINE: base, RANGE_PIPELINES: 'elohim-edge=build', PIPELINES_TO_RUN: 'elohim-edge',
                 PIPELINE_BASELINES: JsonOutput.toJson([__global__: base] + owedEdge)])
bare.build.result = 'UNSTABLE'
bare.script.archivePipelineBaselines('post')
def afterBare = fixture(4, [(3): bare.state.published.last()])
afterBare.build.previousCompletedBuild.result = 'UNSTABLE'
assert afterBare.script.loadPipelineBaselines() == [__global__: head] + owedEdge
// The names change no parameter of what is sent. An Edge build that goes out without a DNA run while DNA is stored says
// so once, in every mode.
def everyName = [__undelivered__: ['elohim-edge', 'elohim-holochain', 'elohim', 'elohim-genesis', 'elohim-steward'].collectEntries { [(it): base] }]
[[:], [MODE: 'rebuild-edge'], [FORCE_COMMIT: base], [DEPLOY_ONLY: true]].each { params ->
    [['elohim-holochain', null], ['elohim', null], ['elohim-genesis', null], ['elohim-steward', null], ['elohim-edge', null], ['elohim-edge', 'NOT_PROVISIONED'],
     ['elohim-edge', 'dna#1'], ['elohim-edge', null, [EDGE_VALIDATE_ONLY_FROM_TAG: 'true']]].each { name, run, flags = [:] ->
        def calls = [[:], everyName].collect { map ->
            def sends = fixture(43, [(42): full])
            sends.script.params.putAll(params)
            sends.env.putAll([PIPELINE_BASELINES: JsonOutput.toJson(full + map), GIT_COMMIT_FULL: head] + flags)
            def call = null
            [getPipelineMetadata: { which -> [jenkinsPath: 'x', deploymentCheck: true] }, booleanParam: { Map opts -> opts }, stringParam: { Map opts -> opts },
             changedPathsParam: { files -> files.join(',') }, barrierParams: { who, runs -> [] }, orchestratorRevisionParam: { -> [:] },
             build: { Map opts -> call = opts; throw new Exception("No item named ${opts.job} found") }].each { step, body -> sends.script.binding.setVariable(step, body) }
            sends.script.triggerPipeline(name, 'dev', true, ['doc.md'], false, run ? ['elohim-holochain': run] : [:])
            [call: call, warned: sends.state.messages.count { it.contains('elohim-edge goes out without elohim-holochain, undelivered since 60b3e157') }]
        }
        assert calls[0].call.parameters.any { it.value == 'doc.md' } && calls[1].call == calls[0].call: "${name} ${params} ${flags}"
        boolean warns = name == 'elohim-edge' && run != 'dna#1' && !flags && !params.DEPLOY_ONLY
        assert calls*.warned == [0, warns ? 1 : 0]: "${name} ${params} ${run} ${flags}"
    }
}
// Genesis has its own result handler. A job that Jenkins does not have delivered nothing: it gets no record at
// this commit, the run turns UNSTABLE, and the checkpoint carries its name (row 322). A dispatch that threw is the same.
assert source.count('v?.unstable || v?.skipped }') == 2: 'the console list leaves out what the count holds'
String counts = source.readLines().findAll { it =~ /^ +def (successCount|unstableCount) = results\.count / }.join('\n')
[['missing', base, 'UNSTABLE'], ['SUCCESS', head, null], ['UNSTABLE', head, null], ['ABORTED', base, null], ['FAILURE', base, 'UNSTABLE'], ['ERROR', base, 'UNSTABLE']]
    .each { answer, record, result ->
    def seeds = fixture(43, [(42): full])
    seeds.build.previousCompletedBuild.buildVariables = [GIT_COMMIT_FULL: base]
    def recorded = full + ['elohim-genesis': base]
    seeds.env.putAll([GIT_COMMIT_FULL: head, LOADED_GLOBAL_BASELINE: base, RANGE_PIPELINES: 'elohim-genesis=build', PIPELINES_TO_RUN: 'elohim-genesis'])
    def genesisResult = [success: answer in ['SUCCESS', 'UNSTABLE'], unstable: answer == 'UNSTABLE', wasted: answer == 'ABORTED', result: answer]
    def vars = seeds.script.binding
    vars.setVariable('unstable', { message -> seeds.state.messages << message.toString(); seeds.build.result = 'UNSTABLE' })
    if (answer in ['missing', 'ERROR']) {
        // The real dispatch turns Jenkins' refusal into the answer that the handler reads.
        vars.setVariable('getPipelineMetadata', { name -> [jenkinsPath: 'genesis/Jenkinsfile'] })
        vars.setVariable('booleanParam', { Map opts -> opts })
        vars.setVariable('stringParam', { Map opts -> opts })
        vars.setVariable('changedPathsParam', { files -> '' })
        vars.setVariable('barrierParams', { name, runs -> [] })
        vars.setVariable('build', { Map opts -> throw new Exception(answer == 'ERROR' ? 'no such parameter' : "No item named ${opts.job} found") })
        genesisResult = seeds.script.triggerPipeline('elohim-genesis', 'dev', true, [])
        assert answer == 'ERROR' ? genesisResult.result == 'ERROR' && !genesisResult.success : genesisResult.success && genesisResult.skipped
    }
    seeds.script.recordGenesisResult(genesisResult, recorded)
    // The summary that post archives says the same: a missing job is no success.
    def results = ['elohim-edge': [success: true, result: 'SUCCESS'], 'elohim-genesis': genesisResult]
    def (succeeded, unstables) = new GroovyShell(new Binding(results: results)).evaluate("${counts}\n[successCount, unstableCount]")
    int failures = answer in ['FAILURE', 'ERROR'] ? 1 : 0
    vars.setVariable('calculateTriagePriority', { failed, unhealthy -> 'x' })
    vars.setVariable('categorizeFailure', { name -> 'x' })
    vars.setVariable('getRemediationHint', { name -> 'x' })
    seeds.build.startTimeInMillis = 0L
    def summary = seeds.script.buildCiSummary(results, [:], [:], [:], succeeded, unstables, failures, 0, 0)
    String said = answer == 'missing' ? 'UNSTABLE' : answer
    assert summary.pipelines.find { it.name == 'elohim-genesis' }.status == said
    assert succeeded == (said == 'SUCCESS' ? 2 : 1) && unstables == (said == 'UNSTABLE' ? 1 : 0): answer
    if (answer != 'ABORTED') assert summary.summary.overall_status == (answer == 'ERROR' ? 'FAILURE' : said)
    assert recorded['elohim-genesis'] == record && seeds.build.result == result: answer
    assert seeds.state.messages.any { it.contains('elohim-genesis: SUCCESS') } == (record == head): answer
    assert seeds.state.messages.any { it.contains('elohim-genesis') && it.contains('Jenkins multibranch job missing') } == (answer == 'missing')
    seeds.env.PIPELINE_BASELINES = JsonOutput.toJson(recorded)
    seeds.env.BUILD_RESULTS = JsonOutput.toJson(results)
    seeds.script.archivePipelineBaselines('post')
    // A missing job and a dispatch that threw are carried. A Genesis that ran and failed, or was aborted, is only named.
    assert seeds.state.published.last().__global__ == head
    assert seeds.state.published.last().__undelivered__ == (answer in ['missing', 'ERROR'] ? ['elohim-genesis': head] : null): answer
    assert seeds.state.messages.any { it.contains('the cut moves past') && it.endsWith('not delivered: elohim-genesis') } == (answer in ['ABORTED', 'FAILURE']): answer
    // A carried Genesis is settled by its own green run, through the same handler.
    // The archived summary names what is stored; its status does not depend on it.
    def told = seeds.script.buildCiSummary([:], [:], [:], [:], 0, 0, 0, 0, 0).summary
    assert told.undelivered == (answer in ['missing', 'ERROR'] ? ['elohim-genesis': head] : [:]) && told.overall_status == 'SUCCESS': answer
    def carriedSeeds = full + [__undelivered__: ['elohim-genesis': base]]
    if (answer != 'missing') seeds.script.recordGenesisResult(genesisResult, carriedSeeds)
    assert carriedSeeds.containsKey('__undelivered__') == !(answer in ['SUCCESS', 'UNSTABLE']): answer
}
assert source.contains("results['elohim-genesis'] = genesisResult\n\n                            recordGenesisResult(genesisResult, pipelineBaselines)\n")
def settled = fixture(43, [(42): full])
settled.build.previousCompletedBuild.buildVariables = [GIT_COMMIT_FULL: base]
settled.env.GIT_COMMIT_FULL = base
settled.script.params.MODE = 'status'
settled.script.archivePipelineBaselines('post')
assert settled.state.messages.any { it.contains('no range is held, the cut is this commit') }
// The range's own answer is recorded before a tag narrows the set. FORCE_COMMIT and manual modes ask another
// question. It leaves out what this job never sends: itself, and off dev/main all but Edge.
def routing = new GroovyShell().parse(['applyBuildGraphRouting', 'gateOnlyRun', 'dependentsOf'].collect(methodText).join('\n')).class
def own = 'elohim-orchestrator'
def routed = { Map ask, List stale, Map more = [:] ->
    def env = [JOB_NAME: "${own}/dev", BRANCH_NAME: ask.branch ?: 'dev', CHANGE_ID: ask.change, RUN_CLASS_FROM_TAG: ask.runTag, FORCE_BUILD_PIPELINES: ask.tag,
               EDGE_VALIDATE_ONLY_FROM_TAG: ask.validate,
               PIPELINE_BASELINES: JsonOutput.toJson(full + [__undelivered__: (ask.carried ?: []).collectEntries { [(it): head] }])]
    def said = []
    def script = InvokerHelper.createScript(routing, new Binding([env: env, params: [FORCE_COMMIT: ask.force ?: '', SKIP_GENESIS: !ask.genesis],
        echo: { message -> said << message.toString() }, writeJSON: { Map opts -> }, readJSON: { Map opts -> new JsonSlurper().parseText(opts.text) }, sh: { Map opts -> 0 },
        runBuildGraph: { files -> [pipelineSteps: stale.collectEntries { [(it): [ask.step ?: 'build']] }, runClasses: ask.classes ?: [:]] },
        getPipelineMetadata: { name -> [jenkinsPath: 'Jenkinsfile', triggersGenesis: name == 'elohim-edge', dependsOn: name == 'elohim-edge' ? ['elohim-holochain', 'elohim-conductor'] : []] },
        runClassBelowDeploy: { String c -> c == 'verify' },
        applyAlreadyBuiltFilter: { names -> names.findAll { !(it in (ask.built ?: [])) } }, applyDeployPendingPass: { m, names, classes -> names }]))
    def sent = script.applyBuildGraphRouting(ask.mode ?: 'auto', [], [:], ask.fixed ?: ['elohim'])
    [sent: sent, env: env, said: said, script: script]
}
[['auto', '', 'measure', ['elohim-edge'], 'elohim-edge=build', []], ['status', '', null, ['elohim-edge'], 'elohim-edge=build', ['elohim-edge']],
 ['auto', '', null, [], 'none', []], ['auto', base, null, ['elohim-edge'], null, ['elohim-edge']],
 ['auto', '', null, [own, 'elohim-eprfs'], 'elohim-eprfs=build', ['elohim-eprfs']], ['auto', '', null, [own], 'none', []],
 ['auto', '', null, ['elohim', 'elohim-edge'], 'elohim-edge=build', ['elohim', 'elohim-edge'], 'topic'],
 ['rebuild-app', '', null, ['elohim-edge'], null, ['elohim']]].each { mode, force, runTag, stale, range, dispatched, branch = 'dev' ->
    def out = routed([mode: mode, force: force, runTag: runTag, branch: branch], stale)
    assert out.sent == dispatched && out.env.RANGE_PIPELINES == range: "${mode} ${force} ${runTag} ${stale} ${branch}"
}
// Off dev and main Edge always goes. A change request that selects eprfs sends it too, and the range names it, so a red one
// stays owed. A bare branch, another pipeline, dev and main are as they were.
[[[branch: 'PR-7', change: '7'], ['elohim-eprfs', 'elohim'], ['elohim-edge', 'elohim-eprfs'], 'elohim-eprfs=build'],
 [[branch: 'PR-7', change: '7'], ['elohim'], ['elohim-edge'], 'none'], [[branch: 'topic'], ['elohim-eprfs'], ['elohim-edge'], 'none'],
 [[:], ['elohim-eprfs', 'elohim'], ['elohim-eprfs', 'elohim'], 'elohim-eprfs=build,elohim=build'],
 [[branch: 'main'], ['elohim-eprfs'], ['elohim-eprfs'], 'elohim-eprfs=build']].each { ask, stale, dispatched, range ->
    def out = routed(ask, stale)
    def classes = out.env.PIPELINE_RUN_CLASSES
    assert out.script.applyGateOnlyOverride(out.sent) == dispatched && out.env.RANGE_PIPELINES == range: "${ask} ${stale}"
    assert out.env.PIPELINE_RUN_CLASSES == (ask.branch in ['PR-7', 'topic'] ? 'elohim-edge=build' : classes)
}
// The eprfs run goes to the change request's own job, never to dev's.
def early = fixture(1, [:])
early.env.putAll([BRANCH_NAME: 'PR-7', CHANGE_ID: '7', GIT_COMMIT_FULL: head, PIPELINE_RUN_CLASSES: 'elohim-edge=build'])
def sentTo = []
[getPipelineMetadata: { which -> [jenkinsPath: 'x'] }, booleanParam: { Map opts -> opts }, stringParam: { Map opts -> opts }, changedPathsParam: { files -> '' },
 barrierParams: { who, runs -> [] }, orchestratorRevisionParam: { -> [:] },
 build: { Map opts -> sentTo << opts.job; throw new Exception("No item named ${opts.job} found") }].each { step, body -> early.script.binding.setVariable(step, body) }
['elohim-edge', 'elohim-eprfs'].each { early.script.triggerPipeline(it, 'PR-7', true, []) }
assert sentTo == ['elohim-edge/PR-7', 'elohim-eprfs/PR-7']
// The narrow form of the gate-only tag, and the words that are refused before anything is dispatched.
def tagging = new GroovyShell().parse(['gateOnlyTagApplies', 'gateOnlyTags', 'gateOnlyScope', 'applyGateOnlyTag', 'gateOnlyRun'].collect(methodText).join('\n')).class
def askedTag = { String message, Map more = [BRANCH_NAME: 'PR-7', CHANGE_ID: '7'] ->
    def said = []
    try {
        InvokerHelper.createScript(tagging, new Binding([env: more, echo: { said << it.toString() }, readFile: { "name: 'GATE_ONLY'" },
            error: { throw new IllegalStateException(it.toString()) }])).applyGateOnlyTag(message)
    } catch (IllegalStateException e) { said << "ERROR ${e.message}".toString() }
    said
}
assert askedTag('x [edge:gate-only]') == ['[edge:gate-only] — edge quality gates and local builds; no publish or deploy']
assert askedTag('x [Edge:gate-only:Doorway]') == ['[edge:gate-only:doorway] — the doorway device gate alone; no other gate, image, publish or deploy']
assert askedTag('x [edge:gate-only:storage]')[0].startsWith('ERROR [edge:gate-only:storage] refused: use either [edge:gate-only] (the full set) or [edge:gate-only:doorway]')
assert askedTag('[edge:gate-only] [edge:gate-only:doorway]')[0].startsWith('ERROR [edge:gate-only] [edge:gate-only:doorway] refused')
assert askedTag('[edge:gate-only:doorway]', [BRANCH_NAME: 'topic', EDGE_VALIDATE_ONLY_FROM_TAG: 'true'])[0].contains('conflict')
assert askedTag("plain") == []
['dev', 'main'].each { onto -> ['', ':doorway', ':storage'].each { assert askedTag("x [edge:gate-only${it}]", [BRANCH_NAME: onto]) == [] } }
// Stored names change no selection, order, class or line of the plan, whatever chose it.
[['nothing selected', [genesis: true], [], []], ['status', [mode: 'status'], ['elohim'], ['elohim']], ['Edge by its own files', [:], ['elohim-edge'], ['elohim-edge']],
 ['Edge by tag', [tag: 'elohim-edge', genesis: true], [], ['elohim-edge', 'elohim-genesis']], ['DNA dropped by the filter', [built: ['elohim-holochain']], ['elohim-holochain', 'elohim-edge'], ['elohim-edge']],
 ['DNA to verify only', [classes: ['elohim-holochain': 'verify']], ['elohim-edge', 'elohim-holochain'], ['elohim-edge', 'elohim-holochain']],
 ['another branch', [branch: 'topic'], ['elohim-edge'], ['elohim-edge']], ['FORCE_COMMIT', [force: base], ['elohim-edge'], ['elohim-edge']],
 ['fixed mode', [mode: 'rebuild-edge', fixed: ['elohim-edge']], [], ['elohim-edge']], ['measure', [runTag: 'measure'], ['elohim-edge'], []]].each { at, ask, stale, dispatched ->
    def (without, with) = [[], everyName.__undelivered__.keySet()].collect { routed(ask + [carried: it], stale) }
    [without, with].each { it.env.remove('PIPELINE_BASELINES') }
    assert with.sent == dispatched && [with.sent, with.env, with.said] == [without.sent, without.env, without.said]: at
}
// The conductor moves while DNA is stored, and its build fails. Nothing is left that could reach the fleet.
def conductor = routed([carried: ['elohim-holochain']], ['elohim-conductor', 'elohim-edge'])
assert conductor.sent - 'elohim-conductor' - conductor.script.dependentsOf(['elohim-conductor'], conductor.sent) == []
// A previous run that recorded no commit proves nothing, so the cut stays. With no per-pipeline
// record yet, the marker follows the held cut, so the next run can use it.
def emptySet = [__global__: base, __emptyPipelineBaseline__: base]
def idleDocs = fixture(13, [(12): emptySet])
idleDocs.env.putAll([SKIP_CI: 'true', GIT_COMMIT_FULL: head])
idleDocs.script.archivePipelineBaselines('post')
assert idleDocs.state.published.last() == emptySet
assert fixture(14, [(13): idleDocs.state.published.last()]).script.loadPipelineBaselines().__global__ == base
// A first run has no cut to keep. It saves its own commit, or the branch could never start.
def firstIdle = fixture(1, [:])
firstIdle.env.putAll([SKIP_CI: 'true', GIT_COMMIT_FULL: head])
firstIdle.script.noteSkippedRange('docs [skip ci]')
assert firstIdle.state.messages.any {
    it.contains('first run: it has no cut to keep. If it ends without a red result and is not a MODE=status run, it saves its own commit')
}
firstIdle.script.archivePipelineBaselines('post')
assert fixture(2, [(1): firstIdle.state.published.last()]).script.loadPipelineBaselines().__global__ == head
// The same words stay true when it ends red: it saves nothing.
def firstRed = fixture(1, [:])
firstRed.env.putAll([SKIP_CI: 'true', GIT_COMMIT_FULL: head])
firstRed.build.result = 'FAILURE'
firstRed.script.archivePipelineBaselines('post')
assert firstRed.state.published.last().isEmpty()
// MODE=status saves no cut on a first run either, so the second run asks for FORCE_COMMIT. Loud, and nothing is lost.
def firstStatus = fixture(1, [:])
firstStatus.script.params.MODE = 'status'
firstStatus.env.GIT_COMMIT_FULL = head
firstStatus.script.archivePipelineBaselines('post')
assert firstStatus.state.published.last().isEmpty()
try { fixture(2, [(1): firstStatus.state.published.last()]).script.loadPipelineBaselines(); assert false } catch (IllegalStateException e) { assert e.message.contains('supply FORCE_COMMIT') }
// A status run on an operator's FORCE_COMMIT with no history proves no cut either.
def forcedStatus = fixture(88, [(87): null], base, [(base): 'b.txt'])
forcedStatus.script.params.MODE = 'status'
forcedStatus.env.GIT_COMMIT_FULL = head
forcedStatus.script.autoModeAnalyze()
forcedStatus.script.archivePipelineBaselines('post')
assert forcedStatus.state.published.last().isEmpty()
// The first run of a change request was red and saved nothing; status then loads the merge base.
// It keeps that cut, so the next run still compares the whole request.
def askedRequest = fixture(2, [(1): [:]], '', [(base): 'whole.txt'])
askedRequest.build.previousCompletedBuild.result = 'FAILURE'
askedRequest.env.putAll([CHANGE_TARGET: 'dev', GIT_COMMIT_FULL: head])
askedRequest.script.params.MODE = 'status'
askedRequest.state.mergeBase = base
askedRequest.script.autoModeAnalyze()
askedRequest.script.archivePipelineBaselines('post')
assert askedRequest.state.published.last() == emptySet
def afterAsked = fixture(3, [(1): [:], (2): askedRequest.state.published.last()], '', [(base): 'whole.txt'])
assert afterAsked.script.autoModeAnalyze().changedFiles == ['whole.txt']
// The build-process hashes are the other half of the record. Status leaves the ones it loaded.
['status', 'auto', null].each { mode ->
    def files = [:], archived = []
    def env = [JOB_NAME: 'orch/dev', BUILD_NUMBER: '43']
    def graph = new Expando(
        walkBuildGraph: { changed -> files['build-state.json'] = 'loaded'; [previousState: [lastSuccessfulCommit: base]] },
        formatPerFileMatrix: { a, b, c -> '' },
        saveBuildState: { a, b, c, d, e -> files['build-state.json'] = 'walked'; archived << 'walked' })
    def script = InvokerHelper.createScript(scriptClass, new Binding([env: env, params: [MODE: mode],
        load: { path -> graph }, echo: { message -> }, lastCompleted: { -> 'previous' },
        dir: { String path, Closure action -> action() },
        copyArtifacts: { Map opts -> assert opts.selector == 'previous'; files[opts.filter] = 'loaded' },
        fileExists: { name -> files.containsKey(name) }, readFile: { name -> files[name] },
        writeFile: { Map opts -> files[opts.file] = opts.text },
        archiveArtifacts: { Map opts -> archived << files[opts.artifacts] }]))
    script.runBuildGraph([])
    script.maintainBuildStateContinuity()
    assert archived == (mode == 'status' ? ['loaded'] : ['walked', 'walked']): "MODE=${mode}"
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
