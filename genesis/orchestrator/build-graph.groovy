// build-graph.groovy
// Build Graph Walker for Jenkins Orchestrator
//
// Discovers per-pipeline build-manifest.json files, composes them into
// a unified DAG, and walks it against a changeset to determine the
// minimal set of build steps needed. Zero guessing.
//
// Usage (from Jenkinsfile):
//   def buildGraph = load('genesis/orchestrator/build-graph.groovy')
//   def result = buildGraph.walkBuildGraph(changedFiles)

import groovy.json.JsonSlurper
import groovy.json.JsonOutput
// (java.security.MessageDigest is sandbox-rejected by Jenkins script-security;
// sha256() shells out to `sha256sum` via writeFile + sh instead.)

// ============================================================
// DISCOVERY & PARSING
// ============================================================

/**
 * Discover and parse all build-manifest.json files in the workspace.
 * CPS-compatible (uses pipeline steps: sh, readFile).
 */
def discoverAndParseManifests() {
    def paths = sh(
        script: "find . -name 'build-manifest.json' -not -path '*/node_modules/*' -not -path '*/.superpowers/*' -not -path '*/.claude/*' -not -path '*/local-dev/*' | sort",
        returnStdout: true
    ).trim().split('\n').findAll { it }

    echo "Found ${paths.size()} build manifests: ${paths.join(', ')}"

    def manifests = []
    for (def path : paths) {
        def content = readFile(file: path)
        def manifest = parseManifest(content, path)
        manifests.add(manifest)
    }
    return manifests
}

@NonCPS
def parseManifest(String content, String filePath) {
    def manifest = deepCopy(new JsonSlurper().parseText(content))
    manifest._filePath = filePath
    return manifest
}

// ============================================================
// COMPOSITION
// ============================================================

/**
 * Compose all manifests into a unified build graph.
 * Returns [steps: [:], pipelines: [:]] where each step has qualified name.
 */
@NonCPS
def composeGraph(List manifests) {
    // _validationErrors collects structural problems (duplicate pipelines,
    // missing dependencies, cycles) as Strings. @NonCPS functions cannot
    // `throw new RuntimeException(...)` under the Jenkins script-security
    // sandbox, so errors are accumulated and surfaced by walkBuildGraph
    // (CPS context) via error(...).
    def graph = [steps: [:], pipelines: [:], _validationErrors: []]

    for (def manifest : manifests) {
        def pipeline = manifest.pipeline
        if (graph.pipelines.containsKey(pipeline)) {
            graph._validationErrors.add(
                ("Duplicate pipeline name '${pipeline}' in ${manifest._filePath} " +
                 "and ${graph.pipelines[pipeline]._filePath}").toString()
            )
            continue  // skip this manifest; keep collecting other errors
        }
        graph.pipelines[pipeline] = manifest

        manifest.steps.each { stepName, stepDef ->
            // .toString() everywhere we build a map key or a value that will be
            // compared against a map key. Groovy interpolation produces GString,
            // but JSON-parsed values are String, and GString.equals(String) is
            // ALWAYS false — which causes containsKey() to silently fail with
            // the paradoxical "Step X depends on Y which does not exist.
            // Available steps: ... Y ..." error.
            def qualifiedName = "${pipeline}:${stepName}".toString()
            graph.steps[qualifiedName] = [
                pipeline: pipeline,
                localName: stepName,
                description: stepDef.description,
                inputs: stepDef.inputs,
                outputs: stepDef.outputs,
                depends: (stepDef.depends ?: []).collect { dep ->
                    (dep.contains(':') ? dep : "${pipeline}:${dep}").toString()
                },
                executor: stepDef.executor,
                manualOnly: manifest.manualOnly ?: false,
                // steps[].class (rakia schema); absent reads as build. Bracket
                // access on purpose: `stepDef.class` on a Map is a key lookup
                // today, but reads as getClass() to every reviewer.
                runClass: (stepDef['class'] ?: 'build').toString()
            ]
        }
    }

    // Externalize cross-pipeline deps pointing at pipelines with no manifest.
    // These are real dependencies (Sprint 2 will add their manifests and they
    // become internal) but the graph can't validate or cycle-check them yet.
    // Record them in graph._externalDeps and remove from step.depends.
    graph._externalDeps = [] as Set
    graph.steps.each { name, step ->
        step.depends = step.depends.findAll { dep ->
            if (graph.steps.containsKey(dep)) return true
            def targetPipeline = dep.split(':', 2)[0]
            if (!graph.pipelines.containsKey(targetPipeline)) {
                graph._externalDeps.add(dep)
                return false  // prune from the internal graph
            }
            return true  // intra-manifest gap — real error, keep for validation
        }
    }

    // Validate: every remaining dependency target exists
    graph.steps.each { name, step ->
        step.depends.each { dep ->
            if (!graph.steps.containsKey(dep)) {
                graph._validationErrors.add(
                    ("Step '${name}' depends on '${dep}' which does not exist. " +
                     "Available steps: ${graph.steps.keySet().sort().join(', ')}").toString()
                )
            }
        }
    }

    // Detect cycles (accumulates into graph._validationErrors)
    detectCycles(graph)

    return graph
}

@NonCPS
def detectCycles(Map graph) {
    // If composeGraph already recorded structural errors (duplicate pipelines,
    // missing dependencies), the graph may reference steps that don't exist.
    // Running dfs over that would NPE. Skip — walkBuildGraph will surface the
    // prior errors via error() and the user can fix those first.
    if (graph._validationErrors && graph._validationErrors.size() > 0) return

    def visited = [] as Set
    def inStack = [] as Set

    for (def stepName : graph.steps.keySet()) {
        if (!visited.contains(stepName)) {
            dfsDetectCycle(graph, stepName, visited, inStack, [])
        }
    }
}

@NonCPS
def dfsDetectCycle(Map graph, String node, Set visited, Set inStack, List path) {
    def step = graph.steps[node]
    if (step == null) return  // defense: missing dep already recorded by composeGraph

    visited.add(node)
    inStack.add(node)
    path = path + [node]

    for (def dep : step.depends) {
        if (!visited.contains(dep)) {
            dfsDetectCycle(graph, dep, visited, inStack, path)
        } else if (inStack.contains(dep)) {
            def cycleStart = path.indexOf(dep)
            def cycle = path.subList(cycleStart, path.size()) + [dep]
            graph._validationErrors.add(("Dependency cycle detected: ${cycle.join(' -> ')}").toString())
            inStack.remove(node)
            return  // abort this dfs branch; other branches may still find more cycles
        }
    }

    inStack.remove(node)
}

// ============================================================
// CHANGE DETECTION
// ============================================================

@NonCPS
def matchesGlob(String filePath, String pattern) {
    def normalizedFile = filePath.startsWith('./') ? filePath.substring(2) : filePath
    def normalizedPattern = pattern.startsWith('./') ? pattern.substring(2) : pattern

    // Sentinel-placeholder substitution for ** tokens. The naive sequence
    // ('**' -> '.*', then '*' -> '[^/]*') corrupts '.*' into '.[^/]*',
    // because the second replace also fires on the '*' that just landed
    // from the first. The corrupted regex 'src/.[^/]*' only matches files
    // one segment deep under src; anything nested fails silently.
    //
    // Found via the doorway thumbnail regression: edits to
    // doorway/doorway-service/src/server/http.rs (three levels deep under
    // src) bypassed change detection on orchestrator #765 because the
    // pattern 'doorway/doorway-service/src/**' compiled to
    // 'doorway/doorway-service/src/.[^/]*' instead of '.../src/.*'.
    //
    // Substituting ** tokens with long sentinel strings before the single-*
    // pass, then resolving the sentinels last, keeps the two replacements
    // from interfering. The sentinel strings are deliberately verbose so no
    // legitimate path or glob can contain them literally.
    final String SS = '__GLOBSTARSTARSLASH_SENTINEL__'
    final String DS = '__GLOBSTARSTAR_SENTINEL__'
    def regex = normalizedPattern
        .replace('.', '\\.')
        .replace('**/', SS)         // **/  -> optional dir segments (resolved below)
        .replace('**',  DS)         // **   -> any chars including / (resolved below)
        .replace('*', '[^/]*')      // *    -> segment-bounded wildcard
        .replace('?', '[^/]')       // ?    -> single non-slash char
        .replace(SS, '(.+/)?')      // resolve **/  placeholder
        .replace(DS, '.*')          // resolve **   placeholder

    return normalizedFile.matches(regex)
}

// A governance path is never a source change. `.epr-meta` is the compose-gate
// manifest (a file, or a directory of habit atoms and rules) that sits INSIDE
// the tree it governs, so a source glob like `elohim/elohim-storage/src/**`
// matches it. Orchestrator #1987 (2026-10-06) rebuilt and rolled the edge
// fleet for an edit to elohim/elohim-storage/src/.epr-meta, twenty minutes
// after a conductor roll. Rules and evidence ledgers change what agents may
// write, not what the binary does.
@NonCPS
def isGovernancePath(String filePath) {
    def normalized = filePath.startsWith('./') ? filePath.substring(2) : filePath
    return normalized.split('/').any { it == '.epr-meta' }
}

@NonCPS
def checkSourceChanges(List changedFiles, Map step) {
    def sources = step.inputs?.sources ?: []
    if (sources.isEmpty()) return [stale: false]

    for (def file : changedFiles) {
        if (isGovernancePath(file)) continue
        for (def pattern : sources) {
            if (matchesGlob(file, pattern)) {
                return [stale: true, reason: "source: ${file} matches ${pattern}"]
            }
        }
    }
    return [stale: false]
}

@NonCPS
def extractFunctionBody(String fileContent, String functionName) {
    def pattern = ~/def\s+${functionName}\s*\([^)]*\)\s*\{/
    def matcher = pattern.matcher(fileContent)
    if (!matcher.find()) return null

    int start = matcher.end()
    int depth = 1
    int pos = start
    while (pos < fileContent.length() && depth > 0) {
        char c = fileContent.charAt(pos)
        if (c == '{' as char) depth++
        else if (c == '}' as char) depth--
        pos++
    }
    return fileContent.substring(start, pos - 1).trim()
}

// NOT @NonCPS — uses writeFile + sh pipeline steps. The Jenkins script-security
// sandbox rejects java.security.MessageDigest.getInstance, so the previous
// pure-Groovy implementation can't run. Shelling out to sha256sum is the
// established pattern in this file for sandbox compatibility (see commits
// 5285bed8, 9bc80528 for prior sandbox fixes).
def sha256(String content) {
    // Filename is keyed on content.hashCode so identical inputs reuse the
    // same temp file (idempotent under concurrency) and different inputs
    // get different files. Cleanup happens in the same shell as the read
    // so no leftover files even on early failure of subsequent steps.
    def tmpFile = ".build-graph-sha256-${content.hashCode()}.tmp"
    writeFile file: tmpFile, text: content
    def hash = sh(
        script: "sha256sum '${tmpFile}' | cut -d' ' -f1 && rm -f '${tmpFile}'",
        returnStdout: true,
    ).trim()
    return hash
}

def checkBuildProcessChanges(Map step, Map buildState, String qualifiedName, List changedFiles) {
    def refs = step.inputs?.buildProcess ?: []
    if (refs.isEmpty()) return [stale: false, hashes: [:]]

    // Cold-start semantics: when there is no previous build state at all,
    // hash comparison is meaningless (every previousHash will be null, which
    // would mark every buildProcess-referencing step stale — producing a
    // false-positive divergence against the legacy PIPELINES algorithm and
    // locking the pipeline out of ever reaching a successful build to
    // archive state from). Instead, fall back to changeset membership:
    // a buildProcess file is "stale" on cold start only if it's actually in
    // the current changeset. Hashes are still computed + returned so the
    // next run (with a baseline) can do real comparisons.
    def coldStart = (buildState?.lastSuccessfulCommit == null)
    def currentHashes = [:]

    for (def ref : refs) {
        def parts = ref.split('@', 2)
        def fileName = parts[0]
        def funcName = parts.length > 1 ? parts[1] : null

        def fileContent
        try {
            fileContent = readFile(file: fileName)
        } catch (Exception e) {
            echo "WARNING: Cannot read '${fileName}' referenced by '${qualifiedName}': ${e.message}"
            return [stale: true, reason: "buildProcess: cannot read ${fileName}", hashes: [:]]
        }

        String contentToHash
        if (funcName) {
            contentToHash = extractFunctionBody(fileContent, funcName)
            if (contentToHash == null) {
                echo "WARNING: Function '${funcName}' not found in '${fileName}' (referenced by '${qualifiedName}')"
                return [stale: true, reason: "buildProcess: function ${funcName} not found in ${fileName}", hashes: [:]]
            }
        } else {
            contentToHash = fileContent
        }

        def currentHash = sha256(contentToHash)
        currentHashes[ref] = currentHash

        if (coldStart) {
            if (changedFiles != null && changedFiles.contains(fileName)) {
                def label = funcName ? "${fileName}@${funcName}" : fileName
                return [stale: true, reason: "buildProcess: ${label} in changeset (cold start)", hashes: currentHashes]
            }
            continue
        }

        def previousHash = buildState?.stepStates?.get(qualifiedName)?.buildProcessHashes?.get(ref)
        if (previousHash == null) {
            // No stored hash — either a new buildProcess ref or a hash-algorithm migration
            // (e.g. MessageDigest → sha256sum across recent orchestrator fixes). In both cases
            // comparing is meaningless. Fall back to cold-start semantics: only stale if the
            // file is actually in the current changeset. Current hash is still recorded so the
            // next run can do a real comparison.
            if (changedFiles != null && changedFiles.contains(fileName)) {
                def label = funcName ? "${fileName}@${funcName}" : fileName
                return [stale: true, reason: "buildProcess: ${label} in changeset (no prior hash)", hashes: currentHashes]
            }
            continue
        }
        if (currentHash != previousHash) {
            def label = funcName ? "${fileName}@${funcName}" : fileName
            return [stale: true, reason: "buildProcess: ${label} hash changed", hashes: currentHashes]
        }
    }

    return [stale: false, hashes: currentHashes]
}

@NonCPS
def propagateStaleness(Map graph, Map staleMap) {
    def changed = true
    while (changed) {
        changed = false
        graph.steps.each { name, step ->
            if (staleMap[name]?.stale) return

            def staleDep = step.depends.find { dep -> staleMap[dep]?.stale }
            if (staleDep) {
                staleMap[name] = [stale: true, reason: "depends: ${staleDep}"]
                changed = true
            }
        }
    }
    return staleMap
}

def detectAllStaleness(Map graph, List changedFiles, Map buildState) {
    def staleMap = [:]
    def allHashes = [:]

    for (def entry : graph.steps.entrySet()) {
        def name = entry.key
        def step = entry.value

        def sourceResult = checkSourceChanges(changedFiles, step)
        if (sourceResult.stale) {
            staleMap[name] = sourceResult
            continue
        }

        def processResult = checkBuildProcessChanges(step, buildState, name, changedFiles)
        allHashes[name] = processResult.hashes
        if (processResult.stale) {
            staleMap[name] = [stale: true, reason: processResult.reason]
            continue
        }

        staleMap[name] = [stale: false]
    }

    staleMap = propagateStaleness(graph, staleMap)

    return [staleMap: staleMap, buildProcessHashes: allHashes]
}

// ============================================================
// EXECUTION PLANNING
// ============================================================

def topoSortAndLevel(Map graph, Set staleSteps) {
    if (staleSteps.isEmpty()) return []

    def levels = []
    def placed = new HashSet()
    def remaining = new HashSet(staleSteps)

    while (!remaining.isEmpty()) {
        def level = remaining.findAll { name ->
            def step = graph.steps[name]
            step.depends.every { dep ->
                !remaining.contains(dep) || placed.contains(dep)
            }
        } as Set

        if (level.isEmpty()) {
            echo "WARNING: Cannot resolve remaining steps, adding all: ${remaining}"
            levels.add(remaining.sort() as List)
            break
        }

        levels.add(level.sort() as List)
        placed.addAll(level)
        remaining.removeAll(level)
    }

    return levels
}

@NonCPS
def groupByPipeline(Set staleSteps, Map graph) {
    def pipelineSteps = [:]
    staleSteps.each { name ->
        def step = graph.steps[name]
        def pipeline = step.pipeline
        if (!pipelineSteps.containsKey(pipeline)) {
            pipelineSteps[pipeline] = []
        }
        pipelineSteps[pipeline].add(step.localName)
    }
    return pipelineSteps
}

// ============================================================
// RUN CLASSES
// ============================================================
//
// Mirror of pipeline-registry.mjs (RUN_CLASSES / deriveRunClass /
// planRunClasses), pinned by run-class.test.mjs. Highest first: a dispatch's
// class is the highest class among its stale steps, and a class executes only
// the steps at or below it.

@NonCPS
def runClassRank(String cls) {
    def RUN_CLASS_ORDER = ['build', 'deploy', 'verify', 'measure', 'profile']
    int i = RUN_CLASS_ORDER.indexOf(cls ?: 'build')
    return RUN_CLASS_ORDER.size() - 1 - (i < 0 ? 0 : i)
}

/** pipeline → the highest class among its stale steps. */
@NonCPS
def deriveRunClasses(Map pipelineSteps, Map graph) {
    def out = [:]
    pipelineSteps.each { pipeline, localNames ->
        String best = null
        localNames.each { localName ->
            String cls = graph.steps["${pipeline}:${localName}".toString()]?.runClass ?: 'build'
            if (best == null || runClassRank(cls) > runClassRank(best)) best = cls
        }
        out[pipeline.toString()] = best ?: 'build'
    }
    return out
}

// A manifest-only change caps a pipeline at verify: when every changed file
// that made any of its stale steps stale is a build-manifest.json, nothing it
// builds or deploys changed. Conservative: a step stale by build-process hash
// or by propagation (reason not "source:"), or one with a stale dependency,
// leaves its pipeline uncapped. Forced pipelines are reset to build by the
// orchestrator after this. JS mirror: capManifestOnly in pipeline-registry.mjs.
@NonCPS
def manifestOnlyPipelines(Map pipelineSteps, Map graph, Map staleMap, List changedFiles) {
    def out = [] as Set
    for (def entry : pipelineSteps.entrySet()) {
        String pipeline = entry.key.toString()
        boolean onlyManifests = true
        int triggers = 0
        for (def localName : entry.value) {
            String q = "${pipeline}:${localName}".toString()
            def step = graph.steps[q]
            String reason = staleMap[q]?.reason?.toString() ?: ''
            if (step == null || !reason.startsWith('source:')) { onlyManifests = false; break }
            for (def dep : (step.depends ?: [])) {
                if (staleMap[dep.toString()]?.stale) { onlyManifests = false; break }
            }
            if (!onlyManifests) break
            for (def file : (changedFiles ?: [])) {
                String f = file.toString()
                for (def pattern : (step.inputs?.sources ?: [])) {
                    if (matchesGlob(f, pattern.toString())) {
                        triggers++
                        if (f != 'build-manifest.json' && !f.endsWith('/build-manifest.json')) onlyManifests = false
                        break
                    }
                }
            }
            if (!onlyManifests) break
        }
        if (onlyManifests && triggers > 0) out.add(pipeline)
    }
    return out
}

/** Caps each manifest-only pipeline at verify (never raises); returns the plan lines. */
@NonCPS
def capManifestOnlyRunClasses(Map runClasses, Set manifestOnly) {
    def lines = []
    for (def pipeline : manifestOnly) {
        String p = pipeline.toString()
        String cls = runClasses[p] ?: 'build'
        if (runClassRank(cls) > runClassRank('verify')) {
            runClasses[p] = 'verify'
            lines.add("RUN-CLASS ${p}: manifest-only change → verify (no build, no deploy)".toString())
        }
    }
    return lines
}

/**
 * [run:<cls>] tag → the non-manual pipelines declaring at least one step at or
 * below <cls>. Only the three sub-deploy classes are run tags. A step with no
 * executor stage is run by no pipeline (`just measure` runs it), so it selects none.
 */
@NonCPS
def runClassSelections(Map graph) {
    def out = [:]
    ['verify', 'measure', 'profile'].each { tag ->
        def pipelines = [] as LinkedHashSet
        graph.steps.each { name, step ->
            if (!step.manualOnly && step.executor?.stage && runClassRank(step.runClass) <= runClassRank(tag)) {
                pipelines.add(step.pipeline.toString())
            }
        }
        out[tag] = pipelines.toList()
    }
    return out
}

/** step → class for one manifest's steps map; absent reads as build. */
@NonCPS
def stepClassesOf(Map steps) {
    def out = [:]
    (steps ?: [:]).each { name, stepDef ->
        out[name.toString()] = (stepDef['class'] ?: 'build').toString()
    }
    return out
}

// ============================================================
// DECISION MATRIX
// ============================================================

@NonCPS
def formatDecisionMatrix(Map graph, Map staleMap) {
    def lines = []
    lines.add('╔══════════════════════════════════════════════════════════════════════════╗')
    lines.add('║                       BUILD GRAPH DECISION MATRIX                        ║')
    lines.add('╠══════════════════════════════════════════════════════════════════════════╣')

    def sortedSteps = graph.steps.entrySet().sort { a, b ->
        def cmp = a.value.pipeline <=> b.value.pipeline
        cmp != 0 ? cmp : a.key <=> b.key
    }

    def currentPipeline = ''
    for (def entry : sortedSteps) {
        def name = entry.key
        def step = entry.value
        def info = staleMap[name] ?: [stale: false]

        if (step.pipeline != currentPipeline) {
            currentPipeline = step.pipeline
            def pipelineHeader = "║ [${currentPipeline}]"
            lines.add(pipelineHeader.padRight(76) + '║')
        }

        def status
        def icon
        if (step.manualOnly) {
            status = 'MANUAL'
            icon = '🔒'
        } else if (info.stale) {
            status = 'BUILD '
            icon = '🔨'
        } else {
            status = 'SKIP  '
            icon = '⏭️ '
        }

        def reason = info.stale ? info.reason : 'no changes'
        if (step.manualOnly && info.stale) {
            reason = "would build (${info.reason}) but manual-only"
        }

        def displayName = step.localName.padRight(26)
        def line = "║ ${icon} ${displayName}│ ${status} │ ${reason}"
        if (line.length() > 75) {
            line = line.substring(0, 72) + '...'
        }
        lines.add(line.padRight(76) + '║')
    }

    lines.add('╚══════════════════════════════════════════════════════════════════════════╝')
    return lines.join('\n')
}

@NonCPS
def formatPerFileMatrix(Map graph, Map staleMap, List changedFiles) {
    def lines = []
    lines.add('╔══════════════════════════════════════════════════════════════════════════╗')
    lines.add('║                       PER-FILE ROUTING MATRIX                            ║')
    lines.add('╠══════════════════════════════════════════════════════════════════════════╣')

    if (changedFiles == null || changedFiles.isEmpty()) {
        lines.add('║ (no changed files)                                                       ║')
        lines.add('╚══════════════════════════════════════════════════════════════════════════╝')
        return lines.join('\n')
    }

    // Build file -> [matched step qualified names] map by inspecting staleMap reasons.
    // Reason formats produced by checkSourceChanges / checkBuildProcessChanges:
    //   "source: <file> matches <pattern>"
    //   "buildProcess: cannot read <file>"
    //   "buildProcess: function <fn> not found in <file>"
    //   "buildProcess: <file> hash changed"           (label = file)
    //   "buildProcess: <file>@<fn> hash changed"      (label = file@func)
    //   "depends: <stepName>"                         (propagated, no file)
    def fileRouting = [:]
    for (def file : changedFiles) {
        fileRouting[file] = []
    }

    graph.steps.each { qualifiedName, step ->
        def info = staleMap[qualifiedName]
        if (!info?.stale) return
        def reason = info.reason ?: ''
        String matchedFile = null

        def srcMatcher = (reason =~ /^source: (\S+) matches /)
        if (srcMatcher.find()) {
            matchedFile = srcMatcher.group(1)
        } else {
            def bpReadMatcher = (reason =~ /^buildProcess: cannot read (\S+)$/)
            if (bpReadMatcher.find()) {
                matchedFile = bpReadMatcher.group(1)
            } else {
                def bpFnMatcher = (reason =~ /^buildProcess: function \S+ not found in (\S+)$/)
                if (bpFnMatcher.find()) {
                    matchedFile = bpFnMatcher.group(1)
                } else {
                    def bpHashMatcher = (reason =~ /^buildProcess: (\S+) hash changed$/)
                    if (bpHashMatcher.find()) {
                        // Strip optional @function suffix to get the file path
                        matchedFile = bpHashMatcher.group(1).split('@')[0]
                    }
                }
            }
        }

        if (matchedFile != null && fileRouting.containsKey(matchedFile)) {
            fileRouting[matchedFile].add(qualifiedName)
        }
    }

    def routedCount = 0
    def skippedCount = 0
    for (def entry : fileRouting.entrySet()) {
        def file = entry.key
        def steps = entry.value
        if (steps.isEmpty()) {
            skippedCount++
        } else {
            def displayFile = file.length() > 45 ? '...' + file.substring(file.length() - 42) : file
            def shown = steps.take(2).join(', ')
            def extra = steps.size() > 2 ? ' +' + (steps.size() - 2) : ''
            def status = "→ ${shown}${extra}"
            def line = "║ ${displayFile.padRight(45)} ${status}"
            if (line.length() > 75) line = line.substring(0, 72) + '...'
            lines.add(line.padRight(76) + '║')
            routedCount++
        }
    }

    lines.add('╠══════════════════════════════════════════════════════════════════════════╣')
    def summary = "║ ${routedCount} routed, ${skippedCount} skipped of ${changedFiles.size()} changed files"
    lines.add(summary.padRight(76) + '║')
    lines.add('╚══════════════════════════════════════════════════════════════════════════╝')

    return lines.join('\n')
}

// ============================================================
// BUILD STATE PERSISTENCE
// ============================================================

def loadBuildState() {
    try {
        // Use lastCompleted() (not lastSuccessful()) so build state advances on
        // UNSTABLE runs too. Aligns with loadPipelineBaselines() in Jenkinsfile.
        // Previous lastSuccessful() selector meant that a string of UNSTABLE
        // orchestrator runs (common when genesis flakes) would freeze
        // build-state.json at a stale commit, locking the graph walker into
        // cold-start mode every run.
        copyArtifacts(
            projectName: env.JOB_NAME,
            selector: lastCompleted(),
            filter: 'build-state.json',
            optional: true,
            fingerprintArtifacts: false
        )
        if (fileExists('build-state.json')) {
            def content = readFile(file: 'build-state.json')
            return parseJson(content)
        }
    } catch (Exception e) {
        echo "No previous build state found: ${e.message}"
    }
    return [version: '1.0', lastSuccessfulCommit: null, stepStates: [:]]
}

@NonCPS
def parseJson(String content) {
    return deepCopy(new JsonSlurper().parseText(content))
}

/**
 * Deep-convert LazyMap/LazyList from JsonSlurper into regular HashMap/ArrayList.
 * LazyMap is not CPS-serializable and breaks when crossing @NonCPS → pipeline boundary.
 *
 * The previous implementation round-tripped through JSON, but
 * `new JsonSlurper().parseText(...)` ALSO returns LazyMap — so the round-trip
 * was a no-op and the resulting graph state still threw NotSerializableException
 * the moment it crossed back into CPS. The bug was masked for months by the
 * try/catch in runBuildGraphShadow swallowing the exception. Sprint 1 removed
 * that try/catch; this is the fix.
 */
@NonCPS
def deepCopy(obj) {
    if (obj instanceof Map) {
        def m = [:]
        obj.each { k, v -> m[k] = deepCopy(v) }
        return m
    }
    if (obj instanceof List) {
        def l = []
        obj.each { l.add(deepCopy(it)) }
        return l
    }
    return obj
}

def saveBuildState(Map graph, Map staleMap, Map buildProcessHashes, String commitHash, Map previousState) {
    def stepStates = [:]

    graph.steps.each { name, step ->
        def info = staleMap[name]
        def previousStepState = previousState?.stepStates?.get(name)
        stepStates[name] = [
            lastBuiltCommit: info?.stale ? commitHash : (previousStepState?.lastBuiltCommit ?: null),
            buildProcessHashes: buildProcessHashes[name] ?: [:],
            outputVerified: false
        ]
    }

    def state = [
        version: '1.0',
        lastSuccessfulCommit: commitHash,
        stepStates: stepStates
    ]

    writeFile(file: 'build-state.json', text: serializeJson(state))
    archiveArtifacts(artifacts: 'build-state.json', fingerprint: true)
}

@NonCPS
def serializeJson(Object data) {
    return JsonOutput.prettyPrint(JsonOutput.toJson(data))
}

// ============================================================
// MAIN ENTRY POINT
// ============================================================

def walkBuildGraph(List changedFiles) {
    echo '=== Build Graph Walker ==='
    echo "Analyzing ${changedFiles.size()} changed files"

    def manifests = discoverAndParseManifests()
    echo "Parsed ${manifests.size()} build manifests"

    def graph = composeGraph(manifests)

    // Surface structural validation errors from composeGraph (duplicate pipelines,
    // missing dependencies, cycles). @NonCPS cannot throw under the sandbox, so
    // composeGraph accumulates errors; walkBuildGraph (CPS) turns them into a
    // loud orchestrator failure here.
    if (graph._validationErrors && graph._validationErrors.size() > 0) {
        error """
═══════════════════════════════════════════════════════════════════════════════
  ❌ BUILD GRAPH VALIDATION FAILED
═══════════════════════════════════════════════════════════════════════════════
  composeGraph found ${graph._validationErrors.size()} structural error(s) in the
  manifest graph:

  ${graph._validationErrors.collect { '  • ' + it }.join('\n')}

  Fix the offending build-manifest.json file(s) and push again.
═══════════════════════════════════════════════════════════════════════════════
"""
    }

    echo "Composed graph: ${graph.steps.size()} steps across ${graph.pipelines.size()} pipelines"
    if (graph._externalDeps && graph._externalDeps.size() > 0) {
        echo "ℹ️  ${graph._externalDeps.size()} external dep(s) to unmanaged pipelines (Sprint 2): ${graph._externalDeps.sort().join(', ')}"
    }

    def buildState = loadBuildState()
    if (buildState.lastSuccessfulCommit) {
        echo "Previous build state: commit ${buildState.lastSuccessfulCommit}, ${buildState.stepStates.size()} step hashes"
    } else {
        echo "No previous build state — buildProcess staleness will be determined from the current changeset only (cold start)"
    }

    def detection = detectAllStaleness(graph, changedFiles, buildState)
    def staleMap = detection.staleMap
    def buildProcessHashes = detection.buildProcessHashes

    echo formatDecisionMatrix(graph, staleMap)

    def staleSteps = staleMap.findAll { k, v -> v.stale && !graph.steps[k].manualOnly }.keySet() as Set
    def manualStaleSteps = staleMap.findAll { k, v -> v.stale && graph.steps[k].manualOnly }.keySet() as Set

    def levels = topoSortAndLevel(graph, staleSteps)
    def pipelineSteps = groupByPipeline(staleSteps, graph)

    echo "Rebuild set: ${staleSteps.size()} steps across ${pipelineSteps.size()} pipelines"
    def runClasses = deriveRunClasses(pipelineSteps, graph)
    try {
        def capLines = capManifestOnlyRunClasses(runClasses, manifestOnlyPipelines(pipelineSteps, graph, staleMap, changedFiles))
        for (int i = 0; i < capLines.size(); i++) {
            echo capLines[i]
        }
    } catch (Exception e) {
        echo "RUN-CLASS cap skipped: ${e.message}"
        runClasses = deriveRunClasses(pipelineSteps, graph)
    }
    if (levels) {
        levels.eachWithIndex { level, i ->
            echo "  Level ${i}: ${level.join(', ')}"
        }
    }
    if (manualStaleSteps) {
        echo "Manual-only steps with changes (not auto-triggered): ${manualStaleSteps.join(', ')}"
    }

    def pipelineRegistry = [:]
    graph.pipelines.each { name, manifest ->
        // Build deploymentCheck map from deployment.targets.<env>.healthCheck.
        // Returns null if no targets — preserves the legacy PIPELINES behavior
        // where pipelines without deployments have deploymentCheck: null.
        def deploymentCheck = null
        def targets = manifest.deployment?.targets
        if (targets) {
            deploymentCheck = [:]
            targets.each { envName, target ->
                if (target?.healthCheck) {
                    deploymentCheck[envName] = target.healthCheck
                }
            }
            if (deploymentCheck.isEmpty()) {
                deploymentCheck = null
            }
        }

        pipelineRegistry[name] = [
            jenkinsPath: manifest.jenkinsPath,
            // Cross-repo dispatch: a pipeline whose Jenkins job tracks a different
            // repository pins its job name and branch (elohim-conductor → the
            // elohim-edgenode job on che-devworkspaces). Emitted as '' rather than
            // null when unset — readJSON turns a null into JSONNull, which is
            // Groovy-TRUTHY and would route every pipeline down the cross-repo path.
            jenkinsJob: manifest.jenkinsJob ?: name,
            jenkinsBranch: manifest.jenkinsBranch ?: '',
            manualOnly: manifest.manualOnly == true,
            triggersGenesis: manifest.triggersGenesis == true,
            cascades: manifest.cascades == null ? true : (manifest.cascades == true),
            dependsOn: manifest.dependsOn ?: [],
            longRunning: manifest.longRunning == true,
            deploymentCheck: deploymentCheck,
            stepClasses: stepClassesOf(manifest.steps),
        ]
    }

    return [
        graph: graph,
        staleMap: staleMap,
        staleSteps: staleSteps,
        levels: levels,
        pipelineSteps: pipelineSteps,
        runClasses: runClasses,
        runClassSelections: runClassSelections(graph),
        buildProcessHashes: buildProcessHashes,
        previousState: buildState,
        pipelineRegistry: pipelineRegistry
    ]
}

return this
