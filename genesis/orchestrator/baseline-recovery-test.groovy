// Run from genesis/orchestrator after pnpm install with just test-baseline-recovery.
// Exercise the production methods with Jenkins steps backed by local fixture data.
import groovy.json.JsonOutput
import groovy.json.JsonSlurper
import org.codehaus.groovy.runtime.InvokerHelper

def source = new File('Jenkinsfile').text
def methods = ['checkoutCandidate', 'loadPipelineBaselines', 'analyzeChangeset', 'changeRequestBase', 'commitPresent', 'archivePipelineBaselines',
               'autoModeAnalyze', 'applyAlreadyBuiltFilter', 'runBuildGraph', 'maintainBuildStateContinuity', 'noteSkippedRange',
               'previousRunCommit', 'owedRange', 'noteOwedCut', 'noteHeldCut', 'notePassedCut', 'rangeNames', 'undelivered', 'refusedInRange', 'holdBarrierConsumers',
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
// A green run still moves the cut when a tag or a fixed mode left selected work out, and so does an UNSTABLE one
// without a refusal or a missing job. That work is lost, so the log names it. An ordinary green run,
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
// Row 322. A selected pipeline whose deploy was refused, whose job is missing or whose record the barrier put back
// delivered nothing, so an UNSTABLE run keeps the cut it loaded. The answers go through the production handlers.
def oldEdge = 'a' * 40
def ordinary = [success: true, unstable: true, result: 'UNSTABLE', duration: 1000]
def refusal = ordinary + [deployRefused: true]
def missingJob = [success: true, skipped: true, result: 'NOT_PROVISIONED', error: 'No item named elohim-edge found']
def greenRun = [success: true, unstable: false, result: 'SUCCESS', duration: 1000]
// The App's archived intent makes the same UNSTABLE a readiness refusal; its own pass sends it again.
def readiness = ordinary + [readiness: true]
// Sends the answers through the handlers as one level does, then runs post. `cut` is what the run loaded.
def settleRun = { Map flags, Map answers, String cut = base ->
    def run = fixture(43, [(42): full])
    run.build.previousCompletedBuild.buildVariables = [GIT_COMMIT_FULL: base]
    def before = full + ['elohim-edge': oldEdge, elohim: oldEdge]
    if (cut) { before.__global__ = cut } else { before.remove('__global__') }
    run.env.putAll([GIT_COMMIT_FULL: head, LOADED_GLOBAL_BASELINE: cut ?: '', PIPELINE_BASELINES: JsonOutput.toJson(before)] + flags)
    def vars = run.script.binding
    vars.setVariable('BARRIER_PAIRS', ['elohim-holochain': 'elohim-edge'])
    vars.setVariable('unstable', { message -> run.build.result = 'UNSTABLE' })
    vars.setVariable('readinessRefusal', { name, result -> result.readiness ? [intentCid: 'x', commit: head] : null })
    def records = [:] + before
    def results = answers.collectEntries { name, answer -> [(name): [:] + answer] }
    results.each { name, answer -> run.script.recordPipelineResult(name, answer, records) }
    run.script.holdBarrierConsumers(results.keySet().toList(), results, records)
    run.env.BUILD_RESULTS = JsonOutput.toJson(results)
    run.env.PIPELINE_BASELINES = JsonOutput.toJson(records)
    if (results.values().any { it.unstable || it.skipped }) run.build.result = 'UNSTABLE'
    run.script.archivePipelineBaselines('post')
    run
}
def both = [RANGE_PIPELINES: 'elohim-edge=build,elohim=build,elohim-holochain=build', PIPELINES_TO_RUN: 'elohim-holochain,elohim-edge,elohim']
[['refused deploy', both, ['elohim-edge': refusal, elohim: greenRun], 'elohim-edge'],
 ['missing job', both, ['elohim-edge': missingJob, elohim: greenRun], 'elohim-edge'],
 ['two at once', both, ['elohim-edge': refusal, elohim: missingJob], 'elohim-edge, elohim'],
 ['App publish refused', both, ['elohim-edge': greenRun, elohim: refusal], 'elohim'],
 // Edge ended UNSTABLE before its deploy stage could say so; only the producer's verdict tells.
 ['barrier', both, ['elohim-holochain': ordinary, 'elohim-edge': ordinary + [barrierRun: 'dna#1'], elohim: greenRun], 'elohim-edge'],
 ['deploy-only refused', both + [DEPLOY_ONLY_FROM_TAG: 'true'], ['elohim-edge': refusal], 'elohim-edge'],
 // Delivered, or somebody else's to send again: the cut moves.
 ['tests unstable', both, ['elohim-edge': ordinary, elohim: ordinary], null],
 ['green barrier', both, ['elohim-holochain': greenRun, 'elohim-edge': ordinary + [barrierRun: 'dna#1'], elohim: greenRun], null],
 ['App not ready', both, ['elohim-edge': greenRun, elohim: readiness], null],
 // Not the range's own work: the same range would not select it.
 ['fixed mode', [PIPELINES_TO_RUN: 'elohim-edge'], ['elohim-edge': refusal], null],
 ['pending pass', [RANGE_PIPELINES: 'none', PIPELINES_TO_RUN: 'elohim', PENDING_DEPLOY_DISPATCH: 'elohim'], [elohim: refusal], null],
 ['green validate-only', both + [EDGE_VALIDATE_ONLY_FROM_TAG: 'true'], ['elohim-edge': greenRun], null]].each { at, flags, answers, waits ->
    def run = settleRun(flags, answers)
    def saved = run.state.published.last()
    assert saved.__global__ == (waits ? base : head): at
    assert run.state.messages.any { it.contains('[owed] held for the next run: 60b3e157..1351b119') } == !!waits: at
    assert run.state.messages.any { it.contains("nothing delivered for ${waits} ") } == !!waits: at
    assert !waits || !run.state.messages.any { it.contains('the cut moves past') }: at
    if (at == 'App not ready') assert saved.__pendingDeploy__ && saved.elohim == oldEdge
}
// The Done-when: Edge was refused, everything else went green. The next run accepts the checkpoint of the UNSTABLE
// run, compares the whole range again, and hands the filter a record that only lets it drop the finished App. What
// the filter answers to exactly this record is in timer-dispatch.test.mjs ('row 322').
def refusedRun = settleRun(both, ['elohim-edge': refusal, elohim: greenRun])
def nextAfter = { int number, String cut ->
    def next = fixture(number, [(43): refusedRun.state.published.last()], '', [(cut): 'elohim/elohim-storage/src/lib.rs\ndoc.md'])
    next.build.previousCompletedBuild.result = 'UNSTABLE'
    next.build.previousCompletedBuild.buildVariables = [LOADED_GLOBAL_BASELINE: base, GIT_COMMIT_FULL: head]
    next.env.GIT_COMMIT_FULL = 'c' * 40
    next
}
def secondTry = nextAfter(44, base)
assert secondTry.script.autoModeAnalyze().changedFiles == ['elohim/elohim-storage/src/lib.rs', 'doc.md']
assert secondTry.state.copies == [43] && secondTry.env.LOADED_GLOBAL_BASELINE == base
assert secondTry.state.messages.any { it.contains('[owed] earlier runs left 60b3e157..1351b119 unsettled') }
def question = [:]
secondTry.script.binding.setVariable('writeJSON', { Map opts -> question = opts.json })
secondTry.script.binding.setVariable('sh', { options -> 1 }) // the filter is Node; this side checks what it is asked
assert secondTry.script.applyAlreadyBuiltFilter(['elohim-edge', 'elohim']) == ['elohim-edge', 'elohim']
assert question.headSha == 'c' * 40
assert ['__global__', 'elohim-edge', 'elohim'].collect { question.baselines[it] } == [base, oldEdge, head]
// A person's way out when the job stays missing: the skip tip alone keeps the range, the word lets it go.
[['docs [skip ci]', base], ['docs [skip ci] [owed:let-go]', 'c' * 40]].each { message, expected ->
    def out = nextAfter(44, base)
    out.env.SKIP_CI = 'true'
    out.state.untagged = '0'
    out.script.noteSkippedRange(message)
    out.script.archivePipelineBaselines('post')
    assert out.state.published.last().__global__ == expected: message
}
// A first run loaded no cut. Without one in its checkpoint no later run could start, so it saves its own commit and
// says what that costs.
def firstRefused = settleRun(both, ['elohim-edge': refusal, elohim: greenRun], null)
assert firstRefused.state.published.last().__global__ == head
assert firstRefused.state.messages.any { it.contains('[owed] elohim-edge delivered nothing, and this run loaded no cut that it could hold') }
assert fixture(44, [(43): firstRefused.state.published.last()]).script.loadPipelineBaselines().__global__ == head
// With no per-pipeline record at all, the held checkpoint still carries the marker that the next run asks for.
def bare = fixture(3, [(2): [__global__: base, __emptyPipelineBaseline__: base]])
bare.env.putAll([GIT_COMMIT_FULL: head, LOADED_GLOBAL_BASELINE: base, RANGE_PIPELINES: 'elohim-edge=build', PIPELINES_TO_RUN: 'elohim-edge',
                 PIPELINE_BASELINES: JsonOutput.toJson([__global__: base]), BUILD_RESULTS: JsonOutput.toJson(['elohim-edge': missingJob])])
bare.build.result = 'UNSTABLE'
bare.script.archivePipelineBaselines('post')
def afterBare = fixture(4, [(3): bare.state.published.last()])
afterBare.build.previousCompletedBuild.result = 'UNSTABLE'
assert afterBare.script.loadPipelineBaselines().__global__ == base
// Genesis has its own result handler. A job that Jenkins does not have delivered nothing: it gets no record at
// this commit, the run turns UNSTABLE, and the cut stays, so the next run selects it again (row 322).
assert source.count('v?.unstable || v?.skipped }') == 2: 'the console list leaves out what the count holds'
String counts = source.readLines().findAll { it =~ /^ +def (successCount|unstableCount) = results\.count / }.join('\n')
[['missing', base, 'UNSTABLE'], ['SUCCESS', head, null], ['UNSTABLE', head, null], ['ABORTED', base, null], ['FAILURE', base, 'UNSTABLE']]
    .each { answer, record, result ->
    def seeds = fixture(43, [(42): full])
    seeds.build.previousCompletedBuild.buildVariables = [GIT_COMMIT_FULL: base]
    def recorded = full + ['elohim-genesis': base]
    seeds.env.putAll([GIT_COMMIT_FULL: head, LOADED_GLOBAL_BASELINE: base, RANGE_PIPELINES: 'elohim-genesis=build', PIPELINES_TO_RUN: 'elohim-genesis'])
    def genesisResult = [success: answer in ['SUCCESS', 'UNSTABLE'], unstable: answer == 'UNSTABLE', wasted: answer == 'ABORTED', result: answer]
    def vars = seeds.script.binding
    vars.setVariable('unstable', { message -> seeds.state.messages << message.toString(); seeds.build.result = 'UNSTABLE' })
    if (answer == 'missing') {
        // The real dispatch turns Jenkins' refusal into the answer that the handler reads.
        vars.setVariable('getPipelineMetadata', { name -> [jenkinsPath: 'genesis/Jenkinsfile'] })
        vars.setVariable('booleanParam', { Map opts -> opts })
        vars.setVariable('stringParam', { Map opts -> opts })
        vars.setVariable('changedPathsParam', { files -> '' })
        vars.setVariable('barrierParams', { name, runs -> [] })
        vars.setVariable('build', { Map opts -> throw new Exception("No item named ${opts.job} found") })
        genesisResult = seeds.script.triggerPipeline('elohim-genesis', 'dev', true, [])
        assert genesisResult.success && genesisResult.skipped
    }
    seeds.script.recordGenesisResult(genesisResult, recorded)
    // The summary that post archives says the same: a missing job is no success.
    def results = ['elohim-edge': [success: true, result: 'SUCCESS'], 'elohim-genesis': genesisResult]
    def (succeeded, unstables) = new GroovyShell(new Binding(results: results)).evaluate("${counts}\n[successCount, unstableCount]")
    int failures = answer == 'FAILURE' ? 1 : 0
    vars.setVariable('calculateTriagePriority', { failed, unhealthy -> 'x' })
    vars.setVariable('categorizeFailure', { name -> 'x' })
    vars.setVariable('getRemediationHint', { name -> 'x' })
    seeds.build.startTimeInMillis = 0L
    def summary = seeds.script.buildCiSummary(results, [:], [:], [:], succeeded, unstables, failures, 0, 0)
    String said = answer == 'missing' ? 'UNSTABLE' : answer
    assert summary.pipelines.find { it.name == 'elohim-genesis' }.status == said
    assert succeeded == (said == 'SUCCESS' ? 2 : 1) && unstables == (said == 'UNSTABLE' ? 1 : 0): answer
    if (answer != 'ABORTED') assert summary.summary.overall_status == said
    assert recorded['elohim-genesis'] == record && seeds.build.result == result: answer
    assert seeds.state.messages.any { it.contains('elohim-genesis: SUCCESS') } == (record == head): answer
    assert seeds.state.messages.any { it.contains('elohim-genesis') && it.contains('Jenkins multibranch job missing') } == (answer == 'missing')
    seeds.env.PIPELINE_BASELINES = JsonOutput.toJson(recorded)
    seeds.env.BUILD_RESULTS = JsonOutput.toJson(results)
    seeds.script.archivePipelineBaselines('post')
    // A missing job is waited for: the cut stays. A Genesis that ran and failed, or was aborted, still lets it go.
    assert seeds.state.published.last().__global__ == (answer == 'missing' ? base : head): answer
    assert seeds.state.messages.any { it.contains('the cut moves past') && it.endsWith('not delivered: elohim-genesis') } == (answer in ['ABORTED', 'FAILURE']): answer
    assert seeds.state.messages.any { it.contains('[owed] held for the next run') && it.endsWith('not delivered: elohim-genesis') } == (answer == 'missing'): answer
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
def routing = new GroovyShell().parse(['applyBuildGraphRouting', 'gateOnlyRun'].collect(methodText).join('\n')).class
def own = 'elohim-orchestrator'
[['auto', '', 'measure', ['elohim-edge'], 'elohim-edge=build', []], ['status', '', null, ['elohim-edge'], 'elohim-edge=build', ['elohim-edge']],
 ['auto', '', null, [], 'none', []], ['auto', base, null, ['elohim-edge'], null, ['elohim-edge']],
 ['auto', '', null, [own, 'elohim-eprfs'], 'elohim-eprfs=build', ['elohim-eprfs']], ['auto', '', null, [own], 'none', []],
 ['auto', '', null, ['elohim', 'elohim-edge'], 'elohim-edge=build', ['elohim', 'elohim-edge'], 'topic'],
 ['rebuild-app', '', null, ['elohim-edge'], null, ['elohim']]].each { mode, force, runTag, stale, range, dispatched, branch = 'dev' ->
    def env = [JOB_NAME: "${own}/dev", BRANCH_NAME: branch, RUN_CLASS_FROM_TAG: runTag]
    def script = InvokerHelper.createScript(routing, new Binding([env: env, params: [FORCE_COMMIT: force, SKIP_GENESIS: true],
        echo: { message -> }, writeJSON: { Map opts -> }, readJSON: { Map opts -> [:] }, sh: { Map opts -> 0 },
        runBuildGraph: { files -> [pipelineSteps: stale.collectEntries { [(it): ['build']] }, runClasses: [:]] },
        getPipelineMetadata: { name -> [jenkinsPath: 'Jenkinsfile'] }, runClassBelowDeploy: { String c -> false },
        applyAlreadyBuiltFilter: { names -> names }, applyDeployPendingPass: { m, names, classes -> names }]))
    assert script.applyBuildGraphRouting(mode, [], [:], ['elohim']) == dispatched
    assert env.RANGE_PIPELINES == range: "${mode} ${force} ${runTag} ${stale} ${branch}"
}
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
