/**
 * Storage build inputs — one dependency surface, three lists kept honest
 *
 * The storage binary is compiled in Docker from a build context that includes
 * its sibling path-dep crates. Three lists describe that one surface:
 *
 *   1. the `path = "…"` closure of elohim/elohim-storage/Cargo.toml (the truth)
 *   2. the Dockerfile's COPY sources (what reaches the compiler)
 *   3. the edge manifest's `cargo-build-storage` source globs (what re-triggers
 *      the build)
 *
 * A crate in (1) missing from (2) fails the image build. A path in (2) missing
 * from (3) is worse: a change to that crate alone matches nothing, the
 * orchestrator does not rebuild edge, and the fleet runs a STALE storage binary
 * with no red anywhere (backlog edge-buildmanifest-sibling-crate-source-globs).
 * Every crate carved out of elohim-storage widens that hole unless this holds.
 *
 * Run:
 *   node --test genesis/orchestrator/storage-build-inputs.test.mjs
 */
import { test } from 'node:test';
import { spawnSync } from 'node:child_process';
import assert from 'node:assert/strict';
import { existsSync, readFileSync, mkdtempSync, writeFileSync, rmSync } from 'node:fs';
import { walkGraph } from './graph-walker.mjs';
import { CONTINUATION, COPY_LINE, FROM_FLAG, VALUED_FLAG, dockerfileStages } from './dockerfile-copies.mjs';
import { dirname, join, normalize, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { tmpdir } from 'node:os';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '..', '..');
const STORAGE = 'elohim/elohim-storage';

/** Repo-relative dirs of every `path = "…"` dependency, transitively. */
function pathDepClosure(crateDir, seen = new Set()) {
  const manifest = join(root, crateDir, 'Cargo.toml');
  if (!existsSync(manifest)) return seen;
  const text = readFileSync(manifest, 'utf8');
  for (const m of text.matchAll(/\bpath\s*=\s*"([^"]+)"/g)) {
    const dep = relative(root, resolve(root, crateDir, m[1]));
    if (dep.startsWith('..') || seen.has(dep) || dep === STORAGE) continue;
    if (!existsSync(join(root, dep, 'Cargo.toml'))) continue; // a [[bin]]/[lib] path, not a crate
    seen.add(dep);
    pathDepClosure(dep, seen);
  }
  return seen;
}

const storageDockerfile = () => readFileSync(join(root, STORAGE, 'Dockerfile'), 'utf8');

/**
 * Build-context sources for the runtime image; sdk-check is an independent CI target. Parsed by
 * dockerfile-copies.mjs, the rule closure-input-digest.sh applies (indented or lowercase COPY,
 * continuations, valued flags; a --from copy is no context source).
 */
function dockerCopySources({ includeSdkCheck = false, text = storageDockerfile() } = {}) {
  const sources = new Set();
  for (const stage of dockerfileStages(text)) {
    if (stage.name === 'sdk-check' && !includeSdkCheck) continue;
    for (const copy of stage.copies) {
      for (const p of copy.sources ?? []) sources.add(normalize(p).replace(/\/$/, ''));
    }
  }
  return sources;
}

function manifestSources() {
  const manifest = JSON.parse(readFileSync(join(root, 'elohim/holochain/build-manifest.json'), 'utf8'));
  return manifest.steps['cargo-build-storage'].inputs.sources;
}

/** True when `path` (a file or dir) falls under a `dir/**` glob or equals a literal source. */
function covered(path, globs) {
  return globs.some(g => {
    if (g.endsWith('/**')) {
      const base = g.slice(0, -3);
      return path === base || path.startsWith(`${base}/`) || base.startsWith(`${path}/`);
    }
    return g === path || g.startsWith(`${path}/`);
  });
}

test('every path-dep crate in the storage closure reaches the Docker build context', () => {
  const copies = [...dockerCopySources()];
  const missing = [...pathDepClosure(STORAGE)].filter(
    dep => !copies.some(c => dep === c || dep.startsWith(`${c}/`)),
  );
  assert.deepEqual(missing, [], `path-dep crates the storage Dockerfile never COPYs: ${missing.join(', ')}`);
});

test('every runtime source the storage Dockerfile copies re-triggers the edge build', () => {
  const globs = manifestSources();
  const unwatched = [...dockerCopySources()].filter(src => !covered(src, globs));
  assert.deepEqual(
    unwatched,
    [],
    `copied into the storage image but absent from cargo-build-storage sources — a change there ships a stale binary: ${unwatched.join(', ')}`,
  );
});

test('SDK validation helpers stay in the isolated check stage, outside runtime dispatch inputs', () => {
  const docker = readFileSync(join(root, STORAGE, 'Dockerfile'), 'utf8');
  // If the runtime ever consumes this stage, its inputs must join the runtime closure.
  assert.doesNotMatch(docker, /^FROM\s+sdk-check\b|^COPY\s+--from=sdk-check\b/gmi);
  const runtime = dockerCopySources();
  const all = dockerCopySources({ includeSdkCheck: true });
  for (const path of ['genesis/orchestrator/cargo-lint.mjs', 'genesis/orchestrator/gate-steps.sh']) {
    assert.ok(all.has(path), `${path} must be available to the SDK gate`);
    assert.ok(!runtime.has(path), `${path} is a validation input, not a runtime input`);
    assert.ok(!covered(path, manifestSources()), `${path} must not widen runtime dispatch`);
  }
});

/** stage name -> { parent, sdk: [[source, dest]] } for every build-context COPY of elohim/sdk. */
function sdkCopiesByStage(text = storageDockerfile()) {
  const stages = new Map();
  for (const stage of dockerfileStages(text)) {
    const sdk = [];
    for (const copy of stage.copies) {
      for (const src of copy.sources ?? []) {
        if (src === 'elohim/sdk' || src.startsWith('elohim/sdk/')) sdk.push([src.replace(/\/$/, ''), copy.dest.replace(/\/$/, '')]);
      }
    }
    stages.set(stage.name, { parent: stage.parent, sdk });
  }
  return stages;
}

/** Every way the storage Dockerfile's elohim/sdk COPYs disagree with cargo-build-storage's sources. */
function sdkDrift(text = storageDockerfile()) {
  const declared = manifestSources().filter(g => g.startsWith('elohim/sdk/'));
  const stages = sdkCopiesByStage(text);
  const spell = ([src]) => (/\.[a-z]+$/.test(src.split('/').at(-1)) ? src : `${src}/**`);
  const drift = [];
  for (const stage of ['check', 'builder']) {
    const chain = sdkCopyChain(stages, stage);
    for (const [src, dest] of chain) {
      if (dest !== src.replace(/^elohim\//, '/')) drift.push(`${stage}: ${src} lands at ${dest}, not the same path under /sdk`);
    }
    const copied = [...new Set(chain.map(spell))].sort();
    if (JSON.stringify(copied) !== JSON.stringify([...declared].sort())) {
      drift.push(`${stage}: copies [${copied.filter(c => !declared.includes(c)).join(', ')}] undeclared, `
        + `declares [${declared.filter(d => !copied.includes(d)).join(', ')}] uncopied`);
    }
  }
  return drift;
}

/** The elohim/sdk COPY sources reaching `stage` through its FROM chain, as manifest-glob spellings. */
function sdkCopyChain(stages, stage) {
  const out = [];
  for (let name = stage, seen = new Set(); stages.has(name) && !seen.has(name); name = stages.get(name).parent) {
    seen.add(name);
    out.push(...stages.get(name).sdk);
  }
  return out;
}

// Evidence 2026-11-25-edge-sdk-reads: the manifest's elohim/sdk sources are what selects an Edge
// build and the storage gate; the Dockerfile's sdk COPYs are what the image closure key hashes
// (closure-input-digest.sh adds every COPY source). One set, or a change selects nothing yet moves
// the image, or ships a stale binary.
test('the storage image copies exactly the elohim/sdk subtrees cargo-build-storage declares', () => {
  const declared = manifestSources().filter(g => g.startsWith('elohim/sdk/'));
  assert.ok(!declared.includes('elohim/sdk/**'), 'elohim/sdk/** is back: name the subtrees the build reads');
  assert.deepEqual(sdkDrift(), [], "the Dockerfile's elohim/sdk COPYs and cargo-build-storage's elohim/sdk sources differ");
});

// The digest script is a node heredoc that cannot import dockerfile-copies.mjs; hold the two to one rule.
test('dockerfile-copies.mjs reads COPY with the same regexes closure-input-digest.sh uses', () => {
  const digest = readFileSync(join(root, 'scripts/ci/closure-input-digest.sh'), 'utf8');
  for (const [name, re] of Object.entries({ CONTINUATION, COPY_LINE, FROM_FLAG, VALUED_FLAG })) {
    assert.ok(digest.includes(`/${re.source}/`), `${name} /${re.source}/ is not the digest's rule`);
  }
});

// Review of ci/edge-sdk-narrow (2026-11-25): each spelling below is a valid Docker COPY the digest
// keys, and each was invisible to a column-zero, uppercase-only parser, so unequal lists passed.
for (const [name, line] of [
  ['an indented COPY', '    COPY elohim/sdk/schemas/v1/agent /sdk/schemas/v1/agent'],
  ['a lowercase copy', 'copy elohim/sdk/schemas/v1/agent /sdk/schemas/v1/agent'],
  ['an indented, flagged COPY', '  COPY --chown=1000:1000 --chmod=644 elohim/sdk/schemas/v1/agent /sdk/schemas/v1/agent'],
  ['a continued COPY', 'COPY \\\n    elohim/sdk/schemas/v1/agent \\\n    /sdk/schemas/v1/agent'],
]) {
  test(`${name} of an undeclared sdk subtree is a drift and an unwatched source`, () => {
    const text = storageDockerfile().replace(/^FROM deps AS builder\n/m, m => `${m}${line}\n`);
    assert.notEqual(text, storageDockerfile(), 'the builder stage was not found');
    assert.ok(sdkDrift(text).some(d => d.startsWith('builder:') && d.includes('elohim/sdk/schemas/v1/agent/**')), sdkDrift(text).join('; '));
    const unwatched = [...dockerCopySources({ text })].filter(src => !covered(src, manifestSources()));
    assert.deepEqual(unwatched, ['elohim/sdk/schemas/v1/agent']);
  });
}

test('a --from stage copy of an sdk path is no context source and no drift', () => {
  const text = storageDockerfile().replace(/^FROM deps AS builder\n/m,
    m => `${m}  COPY --link --from=check /sdk/schemas/v1/agent /sdk/schemas/v1/agent\n`);
  assert.deepEqual(sdkDrift(text), []);
  assert.deepEqual([...dockerCopySources({ text })].sort(), [...dockerCopySources()].sort());
});

test('an agent script, test, adapter or package fixture under elohim-agent selects no storage input', () => {
  const declared = manifestSources();
  const copies = [...dockerCopySources()];
  const content = JSON.parse(readFileSync(join(root, 'elohim/holochain/build-manifest.json'), 'utf8'));
  for (const glob of ['elohim/sdk/**', 'elohim/sdk/domains/**', 'elohim/sdk/domains/elohim-agent/**']) {
    assert.ok(!declared.includes(glob), `cargo-build-storage declares ${glob}`);
  }
  // manifest.json alone is read: the observation-kind registry walks every pillar's manifest
  // (observation_kinds.rs embedded_set_matches_the_pillar_manifests_on_disk).
  for (const path of [
    'elohim/sdk/domains/elohim-agent/scripts/x.py',
    'elohim/sdk/domains/elohim-agent/scripts/brit-first.test.py',
    'elohim/sdk/domains/elohim-agent/tests/fixtures/package.json',
    'elohim/sdk/domains/elohim-agent/adapter/src/lib.rs',
    'elohim/sdk/domains/elohim-agent/schemas/session-event.schema.json',
    'elohim/sdk/domains/elohim-agent/manifest/content-types/skill.json',
    'elohim/sdk/domains/elohim-agent/CLAUDE.md',
  ]) {
    assert.ok(!covered(path, declared), `${path} matches a cargo-build-storage source`);
    assert.ok(!copies.some(c => path === c || path.startsWith(`${c}/`)), `${path} is copied into the storage image`);
    const { pipelines } = walkGraph([{ content }], [path]);
    assert.ok(!pipelines.some(p => p.name === 'elohim-edge'), `${path} selects an Edge build`);
  }
});

// The Dockerfile builds storage from /app with every sibling crate COPY'd flat beside it, so each
// of storage's own relative path deps is re-rooted by a `sed 's|path = "<rel>"|…|'` line. A COPY
// without its rewrite still fails the image: cargo looks for /<crate>/Cargo.toml (edge #1484,
// elohim-epr-index at ../epr-index — COPY'd, never re-rooted, invisible to the native gates).
test("every direct path dep of storage is re-rooted by the Dockerfile's sed rewrites", () => {
  const cargo = readFileSync(join(root, STORAGE, 'Cargo.toml'), 'utf8');
  const docker = storageDockerfile();
  const copyDests = dockerfileStages(docker).flatMap(s => s.copies)
    .filter(c => c.sources?.length === 1 && c.dest.startsWith('/')).map(c => c.dest.replace(/\/$/, ''));
  const unrooted = [...cargo.matchAll(/\bpath\s*=\s*"(\.\.\/[^"]+)"/g)]
    .map(m => m[1])
    .filter(rel => existsSync(join(root, STORAGE, rel, 'Cargo.toml')))
    .filter(rel => !docker.includes(`s|path = "${rel}"|`))
    // …or COPY'd to the absolute place the unrewritten path resolves to from /app (/sdk, /vendor).
    .filter(rel => {
      const abs = resolve('/app', rel);
      return !copyDests.some(d => abs === d || abs.startsWith(`${d}/`));
    });
  assert.deepEqual(
    unrooted,
    [],
    `storage path deps with no Dockerfile path rewrite (cargo resolves them outside /app): ${unrooted.join(', ')}`,
  );
});

// The same fixture exercises both scripts with fake Git/registry commands only.
// Including it here makes the existing orchestrator test lane run the shell suite.
// The suite runs ~30 closure derivations (32 s alone at load 5.7); under the
// pre-push plate it passed 120 s, so the bound is a hang bound, not a speed bound.
test('closure images: derivation, fail-closed oracle and nerdctl config-label builder contract', () => {
  const result = spawnSync('bash', ['scripts/ci/closure-image.test.sh'], {
    cwd: root, encoding: 'utf8', timeout: 600000,
  });
  assert.equal(result.status, 0, result.stdout + result.stderr);
});

// ---------------------------------------------------------------- image keys leave out run kind and recipe
//
// closure-input-digest.sh keys elohim/holochain/build-manifest.json into every image without each gate
// project's run.kind and run.recipe (how a device dispatches its local gate). That is sound only while
// nothing an image build runs reads those two leaves from the manifest. This guard is a test, not a
// refusal in the script: a red here blocks a landing, where it is cheap and visible, and never fails an
// Edge build.
//
// What it reads: every file the four closures enumerate (`--sources`) that is a script (.sh, .bash,
// .js, .mjs, .cjs, .py, .groovy) or the Edge Jenkinsfile (whole, a superset of the helpers the digest
// follows). Comments are stripped, quote-aware (# for shell and Python; // and /* */ for JS and Groovy).
// Only a file that names the manifest (build-manifest.json, a *BUILD_MANIFEST variable, or a
// gate.projects chain) is judged, and in it, a read is: a chain from `projects` through any key to
// run.kind or run.recipe (dot, optional chaining or bracket literal keys, so a jq path counts too); a
// line holding both `projects` and `.run.kind` / `.run.recipe` (a jq pipeline); or kind/recipe read off
// a name bound, by const/let/var or for-of, from an expression naming `projects`, the manifest, or
// another such name. Strings are not stripped, because jq and `node -e` programs live in them.
//
// Residuals, lexical by construction: a destructuring (`const { kind } = run`) or a computed key
// (`run[leaf]`) is not seen; a string that spells out the whole chain counts as a read; a JS comment
// inside a shell-quoted `node -e` program is not stripped; and a source inside a directory input is not
// scanned (only file inputs are), because this suite's view holds only the reads suite-reads.json
// declares for this file, and declaring every directory input would key the orchestrator gate on them.

const SCRIPT = /\.(?:sh|bash|[cm]?js|py|groovy)$/;
const LEAF = String.raw`(?:\??\.(?:kind|recipe)\b|\??\.?\[\s*['"](?:kind|recipe)['"]\s*\])`;
const RUN = String.raw`(?:\??\.run\b|\??\.?\[\s*['"]run['"]\s*\])`;
const KEY = String.raw`(?:\??\.[\w$-]+|\??\.?\[\s*(?:'[^']*'|"[^"]*"|[\w$]+)\s*\])`;

function stripComments(text, language) {
  let out = '', quote = null;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quote) {
      out += c;
      if (c === '\\' && quote !== "'") out += text[++i] ?? '';
      else if (c === quote) quote = null;
      continue;
    }
    const hash = language !== 'c' && c === '#' && (i === 0 || /\s/.test(text[i - 1]));
    const line = language === 'c' && c === '/' && text[i + 1] === '/';
    if (hash || line) { while (i < text.length && text[i] !== '\n') i++; out += '\n'; continue; }
    if (language === 'c' && c === '/' && text[i + 1] === '*') {
      const end = text.indexOf('*/', i + 2);
      i = end < 0 ? text.length : end + 1;
      out += ' ';
      continue;
    }
    if (c === "'" || c === '"' || (language === 'c' && c === '`')) quote = c;
    out += c;
  }
  return out;
}

/** The manifest reads of run.kind or run.recipe in one file's text, as `line: text` rows. */
export function manifestDispatchReads(path, text) {
  const language = /\.(?:sh|bash|py)$/.test(path) ? 'hash' : 'c';
  const code = stripComments(text, language);
  if (!/build-manifest\.json|BUILD_MANIFEST|\bgate\??\.projects\b/.test(code)) return [];
  const bound = new Set(), runBound = new Set();
  const bindings = [...code.matchAll(/\b(?:const|let|var)\s+([A-Za-z_$][\w$]*)\s*=\s*([^;\n]*)/g),
    ...code.matchAll(/for\s*\(\s*(?:const|let|var)\s+(?:\[\s*[\w$]*\s*,\s*)?([A-Za-z_$][\w$]*)\s*\]?\s+of\s+([^\n]*)/g)];
  for (let grew = true; grew;) {
    grew = false;
    for (const [, name, expr] of bindings) {
      if (bound.has(name)) continue;
      if (/projects|build-manifest|BUILD_MANIFEST/.test(expr) || [...bound].some(b => new RegExp(String.raw`(?<![\w$.])${b.replace(/\$/g, '\\$')}\b`).test(expr))) {
        bound.add(name);
        if (new RegExp(`${RUN}\\s*$`).test(expr.trim())) runBound.add(name);
        grew = true;
      }
    }
  }
  const patterns = [new RegExp(String.raw`projects(?:['"]\s*\])?\s*${KEY}\s*${RUN}\s*${LEAF}`)];
  for (const name of bound) {
    const id = String.raw`(?<![\w$.])${name.replace(/\$/g, '\\$')}`;
    patterns.push(new RegExp(String.raw`${id}\s*${RUN}\s*${LEAF}`));
    if (runBound.has(name)) patterns.push(new RegExp(String.raw`${id}\s*${LEAF}`));
  }
  const rows = [];
  code.split('\n').forEach((line, index) => {
    const jq = /\bprojects\b/.test(line) && /\.run\.(?:kind|recipe)\b/.test(line);
    if (jq || patterns.some(p => p.test(line))) rows.push(`${path}:${index + 1}: ${line.trim()}`);
  });
  return rows;
}

test('the dispatch-leaf guard: manifest reads of run kind or recipe fail, benign spellings pass', () => {
  const sh = body => `#!/usr/bin/env bash\nM=elohim/holochain/build-manifest.json\n${body}\n`;
  const mjs = body => `import { readFileSync } from 'node:fs';\nconst m = JSON.parse(readFileSync('elohim/holochain/build-manifest.json', 'utf8'));\n${body}\n`;
  const fail = [
    ['direct.sh', sh(`node -e 'console.log(JSON.parse(require("fs").readFileSync(process.argv[1])).gate.projects.doorway.run.kind)' "$M"`)],
    ['jq.sh', sh(`jq -r '.gate.projects["elohim-storage"].run.recipe' "$M"`)],
    ['jq-pipe.sh', sh(`jq -r '.gate.projects | to_entries[] | .value.run.kind' "$M"`)],
    ['chain.mjs', mjs('const project = m.gate.projects.doorway;\nconsole.log(project.run.recipe);')],
    ['optional.mjs', mjs('console.log(m.gate?.projects?.doorway?.run?.kind);')],
    ['bracket.mjs', mjs("console.log(m.gate.projects['doorway']['run']['kind']);")],
    ['run-bound.mjs', mjs('for (const [name, p] of Object.entries(m.gate.projects)) { const run = p.run; console.log(run.kind); }')],
    ['storage.py', '#!/usr/bin/env python3\nimport json\nm = json.load(open("elohim/holochain/build-manifest.json"))\nprint(m["gate"]["projects"]["elohim-storage"]["run"]["recipe"])\n'],
  ];
  for (const [path, text] of fail) assert.notDeepEqual(manifestDispatchReads(path, text), [], `${path} should be a read`);
  const pass = [
    ['trailing.sh', sh('true # run.kind\ntrue # gate.projects.doorway.run.kind')],
    ['quoted.sh', sh('echo "run.recipe"\nprintf %s \'run.kind\'')],
    ['block.mjs', mjs('/* m.gate.projects.doorway.run.kind */\n// m.gate.projects.doorway.run.recipe\nconsole.log(m.steps);')],
    ['other.mjs', mjs('const other = { run: { kind: 1 } };\nconsole.log(other.run.kind, other.run.recipe);')],
    ['cargo.sh', sh(`node -e 'console.log(JSON.parse(require("fs").readFileSync(process.argv[1])).gate?.projects?.["elohim-storage"]?.run?.cargo?.env?.CARGO_BUILD_JOBS)' "$M"`)],
    ['unrelated.mjs', 'const project = load();\nconsole.log(project.run.kind);\n'],
  ];
  for (const [path, text] of pass) assert.deepEqual(manifestDispatchReads(path, text), [], `${path} should pass`);
});

test('no script, Python source or Jenkinsfile helper in an image closure reads run kind or recipe from the manifest', t => {
  // The suite's view is a copy, not a repository: answer the one git read --sources makes (the
  // manifest at HEAD) from the copied bytes, which are the committed bytes the gate keys.
  const bin = mkdtempSync(join(tmpdir(), 'closure-guard-'));
  t.after(() => rmSync(bin, { recursive: true, force: true }));
  writeFileSync(join(bin, 'git'), '#!/usr/bin/env bash\n[ "$1" = cat-file ] && [ "$2" = blob ] && [ "${3#HEAD:}" != "$3" ] || exit 1\nexec cat "${3#HEAD:}"\n', { mode: 0o755 });
  const files = new Set();
  for (const step of ['build-storage', 'build-doorway', 'build-doorway-app', 'build-agent-sdk']) {
    const listed = spawnSync('bash', ['scripts/ci/closure-input-digest.sh', step, '--sources'], {
      cwd: root, encoding: 'utf8', env: { ...process.env, PATH: `${bin}:${process.env.PATH}` },
    });
    assert.equal(listed.status, 0, `${step} --sources: ${listed.stderr}`);
    for (const path of listed.stdout.split('\n').filter(Boolean)) {
      if (SCRIPT.test(path) || path === 'elohim/holochain/Jenkinsfile') files.add(path);
    }
  }
  assert.ok(files.has('scripts/ci/storage-quality-gate.sh'), 'the storage quality gate is in the closure');
  const reads = [];
  for (const path of [...files].sort()) {
    assert.ok(existsSync(join(root, path)), `${path} is in an image closure but not in this suite's view: declare it in suite-reads.json`);
    const text = readFileSync(join(root, path), 'utf8');
    reads.push(...manifestDispatchReads(path === 'elohim/holochain/Jenkinsfile' ? 'Jenkinsfile.groovy' : path, text));
  }
  assert.deepEqual(reads, [], 'image keys leave out gate run kind and recipe; key them again or remove these reads');
});

test('every rollout restart in the edge Jenkinsfile is earned by a pod-inputs fingerprint change', () => {
  const edge = readFileSync(join(root, 'elohim/holochain/Jenkinsfile'), 'utf8');
  const restarts = [...edge.matchAll(/kubectl rollout restart /g)].map(m => m.index);
  assert.ok(restarts.length >= 3, `expected the generic, storage and doorway arms, got ${restarts.length}`);
  for (const at of restarts) {
    const before = edge.slice(Math.max(0, at - 900), at);
    const guard = before.lastIndexOf('podInputsBefore && podInputsBefore == podInputsAfter');
    assert.ok(guard >= 0, `restart at ${at} is not guarded by the fingerprint comparison`);
    assert.match(before.slice(guard), /\} else \{/, `restart at ${at} sits outside the else arm of the comparison`);
  }
});

test('closure reuse shares one decision across gates, release builds and pushes', () => {
  const edge = readFileSync(join(root, 'elohim/holochain/Jenkinsfile'), 'utf8');
  assert.match(edge, /def runQualityGates\(\) \{\s*decideImageClosures\(\)/);
  assert.equal((edge.match(/^\s+decideImageClosures\(\)/gm) ?? []).length, 1);
  for (const [kind, title] of [['STORAGE', 'Storage'], ['DOORWAY', 'Doorway']]) {
    assert.ok(edge.includes(`closurePresent('${kind}', 'Quality Gate: ${title}')`));
    assert.ok(edge.includes(`closurePresent('${kind}', 'Build ${title}')`));
    assert.ok(edge.includes(`pushClosureImage('${kind}', 'elohim-${title.toLowerCase()}')`));
    assert.ok(edge.includes(`${kind}_CLOSURE_MATERIAL=`));
  }
  assert.ok(edge.includes("closurePresent('DOORWAY_APP', 'Build Doorway App')"));
  assert.ok(edge.includes("pushClosureImage('DOORWAY_APP', 'doorway-app')"));
  assert.ok(edge.includes("closurePresent('AGENT_SDK', 'Build Agent SDK')"));
  assert.ok(edge.includes("pushClosureImage('AGENT_SDK', 'elohim-agent-sdk')"));
  assert.match(edge, /if \(closurePresent\(kind, "Push \$\{imageName\}"\)\) \{[\s\S]*?return/);
  assert.doesNotMatch(edge, /push-harbor-(tracked|untracked)\.sh' elohim-(doorway|storage)/);
  assert.doesNotMatch(edge, /push-harbor-untracked\.sh' doorway-app/);
  assert.doesNotMatch(edge, /push-harbor-untracked\.sh' elohim-agent-sdk/);
  assert.doesNotMatch(edge, /scripts\/ci\/push-harbor-dev-latest-aliases\.sh/);
  assert.match(edge, /def doorwayTag = "closure-\$\{doorwayKey\.substring\(7, 23\)\}"/);
  assert.match(edge, /def storageTag = "closure-\$\{storageKey\.substring\(7, 23\)\}"/);
  assert.match(edge, /def doorwayAppTag = doorwayAppKey \? "closure-\$\{doorwayAppKey\.substring\(7, 23\)\}" : doorwayAppFallbackTag/);
  assert.match(edge, /def doorwayAppKey = closureKey\('build-doorway-app', true\)/);
  assert.match(edge, /def agentSdkTag = agentSdkKey \? "closure-\$\{agentSdkKey\.substring\(7, 23\)\}" : agentSdkFallbackTag/);
  assert.match(edge, /def agentSdkKey = closureKey\('build-agent-sdk', true\)/);
  assert.equal((edge.match(/AGENT_SDK_TAG_PLACEHOLDER/g) ?? []).length, 3);
  assert.ok(edge.includes('s/AGENT_SDK_TAG_PLACEHOLDER/${versions.AGENT_SDK_TAG ?: versions.EDGENODE_TAG}/g'));
  assert.equal((edge.match(/s\|AGENT_SDK_TAG_PLACEHOLDER\|\$\{versions\.AGENT_SDK_TAG \?: versions\.EDGENODE_TAG\}\|g/g) ?? []).length, 2);
});

test('agent-sdk closure is exactly its standalone Docker context and build process', () => {
  const manifest = JSON.parse(readFileSync(join(root, 'elohim/holochain/build-manifest.json'), 'utf8'));
  const step = manifest.steps['build-agent-sdk'];
  assert.deepEqual(step.inputs.sources, ['elohim/elohim-agent/elohim-agent-sdk/**']);
  assert.deepEqual(step.inputs.buildProcess, [
    'elohim/holochain/Jenkinsfile',
    'scripts/ci/build-agent-sdk-image.sh',
    'scripts/ci/closure-input-digest.sh',
    'scripts/ci/harbor-oracle.sh',
  ]);
  const sdk = join(root, 'elohim/elohim-agent/elohim-agent-sdk');
  const docker = readFileSync(join(sdk, 'Dockerfile'), 'utf8');
  const copied = [...docker.matchAll(/^COPY\s+(?!--from)(.+)$/gm)]
    .flatMap(m => m[1].trim().split(/\s+/).filter(p => !p.startsWith('--')).slice(0, -1));
  for (const source of copied) assert.ok(existsSync(join(sdk, source)), `agent-sdk Docker COPY source is absent: ${source}`);
  const pkg = JSON.parse(readFileSync(join(sdk, 'package.json'), 'utf8'));
  for (const group of ['dependencies', 'devDependencies', 'peerDependencies', 'optionalDependencies']) {
    for (const [name, version] of Object.entries(pkg[group] ?? {})) {
      assert.doesNotMatch(String(version), /^(workspace:|file:|link:)/, `${name} reaches outside the standalone Docker context`);
    }
  }
});

test('doorway-app closure follows every workspace dependency used by its build', () => {
  const manifest = JSON.parse(readFileSync(join(root, 'elohim/holochain/build-manifest.json'), 'utf8'));
  const sources = manifest.steps['build-doorway-app'].inputs.sources;
  const packages = new Map();
  const workspaceDirs = readFileSync(join(root, 'pnpm-workspace.yaml'), 'utf8')
    .split('\n')
    .map(line => line.match(/^\s*-\s+(.+?)\s*$/)?.[1]?.replace(/^['"]|['"]$/g, ''))
    .filter(Boolean);
  for (const dir of workspaceDirs) {
    const path = join(root, dir, 'package.json');
    if (!existsSync(path)) continue;
    const json = JSON.parse(readFileSync(path, 'utf8'));
    if (json.name) packages.set(json.name, {dir, json});
  }
  const pending = ['doorway-app', 'elohim-core', 'elohim-imagodei'];
  const closure = new Set();
  while (pending.length) {
    const name = pending.pop();
    if (closure.has(name)) continue;
    const pkg = packages.get(name);
    assert.ok(pkg, `workspace package ${name} was not found`);
    closure.add(name);
    for (const group of ['dependencies', 'devDependencies', 'peerDependencies', 'optionalDependencies']) {
      for (const [dep, version] of Object.entries(pkg.json[group] ?? {})) {
        if (String(version).startsWith('workspace:')) pending.push(dep);
      }
    }
  }
  const expected = [...closure].map(name => `${packages.get(name).dir}/**`).sort();
  for (const source of expected) assert.ok(sources.includes(source), `missing doorway-app workspace input ${source}`);
  for (const source of [
    'pnpm-lock.yaml',
    'pnpm-workspace.yaml',
    'package.json',
    '.npmrc',
    'patches/@angular__build@22.1.0.patch',
    'app/elohim-elements/custom-elements-manifest.config.mjs',
  ]) {
    assert.ok(sources.includes(source), `missing doorway-app build input ${source}`);
  }
});

test('held storage readiness is sampled once; only changed inputs wait for rollout', () => {
  const edge = readFileSync(join(root, 'elohim/holochain/Jenkinsfile'), 'utf8');
  const deploy = edge.slice(edge.indexOf('def deployHumanManifest('), edge.indexOf('def deployDoorwayManifest('));
  assert.match(deploy, /podInputsBefore && podInputsBefore == podInputsAfter/);
  assert.match(deploy, /if \(!reportHeldStorageReadiness\(humanConfig\)\) return false\s*\} else \{/);
  assert.match(deploy, /rollout restart statefulset[\s\S]*?waitForRolloutWithEvidence\('statefulset', humanConfig.resourcePrefix, humanConfig.namespace, '600s'\)\s*\}/);
  const helper = edge.match(/def reportHeldStorageReadiness\(Map human\) \{([\s\S]*?)^\}/m)[1];
  assert.equal((helper.match(/kubectl get pod/g) ?? []).length, 1);
  assert.match(helper, /unstable\("\$\{human.resourcePrefix\}: held, NotReady \(pre-existing\)"\)/);
  assert.doesNotMatch(helper, /rollout|timeout|sleep|waitFor/);
  assert.match(edge, /outcomes\[hc.resourcePrefix\] = deployHumanManifest\(hc, envFile, allHumans\)/);
  const held = deploy.match(/if \(!reportHeldStorageReadiness\(humanConfig\)\) return false/)[0];
  assert.ok(deploy.indexOf(held) < deploy.indexOf('CONDUCTOR_DEPLOY_QUEUE['));
  assert.match(deploy, /return true\s*\}/);
  const readiness = new Function('ready', 'human', 'echo', 'unstable', helper.slice(helper.indexOf("    if (ready")).replace(/"(\$\{human.resourcePrefix\}[^"\n]*)"/g, '`$1`'));
  for (const status of ['False', '', 'Unknown', 'True']) {
    let queued = false;
    const outcomes = {};
    const humanConfig = {resourcePrefix: 'peer'};
    const reportHeldStorageReadiness = () => readiness(status, humanConfig, () => {}, () => {});
    const runHeld = new Function('reportHeldStorageReadiness', 'humanConfig', 'enqueue', `${held}; enqueue(); return true`);
    outcomes.peer = runHeld(reportHeldStorageReadiness, humanConfig, () => { queued = true; });
    assert.equal(outcomes.peer, status === 'True');
    assert.equal(queued, status === 'True');
  }
});

test('deploy readers receive the selected closure and preserve unselected images', () => {
  const edge = readFileSync(join(root, 'elohim/holochain/Jenkinsfile'), 'utf8');
  const writer = edge.match(/def writeDeploymentVersions\([^\n]+\) \{([\s\S]*?)^\}/m)[1];
  assert.match(writer, /selected = params.DEPLOY_ONLY != true && shouldRunStep\("cargo-build-\$\{kind.toLowerCase\(\)\}"\)/);
  assert.match(writer, /\['TAG', 'CLOSURE', 'DIGEST'\]/);
  assert.match(writer, /selected \? \(env\.getProperty\(key\) \?: ''\) : ''/);
  assert.equal((edge.match(/^\s+writeDeploymentVersions\(/gm) ?? []).length, 4);
  assert.match(edge, /def storageInputs = versions.STORAGE_CLOSURE \?: ''/);
  assert.match(edge, /def pushClosureImage[^\n]+\{\s*def step = kind == 'DOORWAY_APP' \? 'build-doorway-app' : kind == 'AGENT_SDK' \? 'build-agent-sdk' : "cargo-build-\$\{kind.toLowerCase\(\)\}"/);
  assert.match(edge, /if \(!shouldRunStep\(step\) && !fallback\) return/);
});


test('each closure recipe change selects both edge build steps through the installed graph matcher', () => {
  const content = JSON.parse(readFileSync(join(root, 'elohim/holochain/build-manifest.json'), 'utf8'));
  for (const file of ['build-storage-image.sh', 'closure-input-digest.sh', 'harbor-oracle.sh', 'storage-input-digest.sh']) {
    const path = `scripts/ci/${file}`;
    for (const step of ['cargo-build-storage', 'cargo-build-doorway']) assert.ok(content.steps[step].inputs.buildProcess.includes(path));
    const result = walkGraph([{content}], [path]);
    const edge = result.pipelines.find(p => p.name === 'elohim-edge');
    assert.ok(edge, JSON.stringify(result));
    for (const name of ['cargo-build-storage', 'cargo-build-doorway']) assert.ok(edge.steps.some(step => step.name === name));
  }
});

test('doorway-app closure recipe and real inputs select its manifest step', () => {
  const content = JSON.parse(readFileSync(join(root, 'elohim/holochain/build-manifest.json'), 'utf8'));
  for (const path of ['scripts/ci/build-doorway-app-image.sh', 'scripts/ci/closure-input-digest.sh', 'scripts/ci/harbor-oracle.sh', 'doorway/doorway-app/src/main.ts', 'pnpm-lock.yaml']) {
    const result = walkGraph([{content}], [path]);
    const edge = result.pipelines.find(p => p.name === 'elohim-edge');
    assert.ok(edge, JSON.stringify(result));
    assert.ok(edge.steps.some(step => step.name === 'build-doorway-app'), path);
  }
});

test('agent-sdk closure recipe and real inputs select its manifest step', () => {
  const content = JSON.parse(readFileSync(join(root, 'elohim/holochain/build-manifest.json'), 'utf8'));
  for (const path of ['scripts/ci/build-agent-sdk-image.sh', 'scripts/ci/closure-input-digest.sh', 'scripts/ci/harbor-oracle.sh', 'elohim/elohim-agent/elohim-agent-sdk/src/server.ts', 'elohim/elohim-agent/elohim-agent-sdk/package.json']) {
    const result = walkGraph([{content}], [path]);
    const edge = result.pipelines.find(p => p.name === 'elohim-edge');
    assert.ok(edge, JSON.stringify(result));
    assert.ok(edge.steps.some(step => step.name === 'build-agent-sdk'), path);
  }
});

test('two clean checkouts retain each live closure image; DEPLOY_ONLY uses the same source and missing evidence refuses', () => {
  const edge = readFileSync(join(root, 'elohim/holochain/Jenkinsfile'), 'utf8');
  assert.match(edge, /params.DEPLOY_ONLY == true \|\| !shouldRunStep\("cargo-build-\$\{kind.toLowerCase\(\)\}"\)/);
  assert.match(edge, /versions.putAll\(readProperties\(text: live\)\)/);
  assert.match(edge, /workloadImageVersions\('STORAGE', "statefulset\/\$\{humanConfig.resourcePrefix\}"/);
  assert.match(edge, /workloadImageVersions\('DOORWAY', "deployment\/\$\{depName\}"/);
  assert.match(edge, /def deployOnlyEnvFilePreflight[^\n]+\{[\s\S]*?writeDeploymentVersions\(envFile, targetEnv\)/);
  const tmp = mkdtempSync(join(root, 'scripts/ci/.live-image-test-'));
  const state = join(tmp, 'state.json');
  const kubectl = join(tmp, 'kubectl');
  writeFileSync(kubectl, `#!/usr/bin/env node
const fs = require('node:fs');
const a = process.argv.slice(2), path = process.env.LIVE_STATE;
const state = JSON.parse(fs.readFileSync(path));
const row = state[a[1]];
if (!row || process.env.LIVE_FAIL === '1') process.exit(1);
if (a[0] === 'annotate') {
  for (const arg of a) if (arg.startsWith('elohim.host/')) { const i = arg.indexOf('='); row[arg.slice(0, i)] = arg.slice(i+1); }
  fs.writeFileSync(path, JSON.stringify(state));
} else if (a.at(-1).includes('containers')) process.stdout.write(row.image);
else if (a.at(-1).includes('closure-image')) process.stdout.write(row['elohim.host/closure-image'] || '');
else if (a.at(-1).includes('image-closure')) process.stdout.write(row['elohim.host/image-closure'] || '');
else process.exit(2);
`, {mode: 0o755});
  const invoke = (...args) => spawnSync('bash', ['scripts/ci/storage-workload-image.sh', ...args], {cwd: root, encoding: 'utf8', env: {...process.env, KUBECTL: kubectl, LIVE_STATE: state}});
  const props = text => Object.fromEntries(text.trim().split('\n').map(line => {const i = line.indexOf('='); return [line.slice(0, i), line.slice(i+1)];}));
  try {
    const live = {};
    const kinds = [['STORAGE', 'statefulset/peer', 'storage', 'a'], ['DOORWAY', 'deployment/doorway', 'doorway', 'b']];
    // First clean checkout: both selected images deploy, then record their live identity.
    for (const [kind, workload, image, hex] of kinds) live[workload] = {image: `harbor.ethosengine.com/ethosengine/elohim-${image}:closure-${hex.repeat(16)}@sha256:${hex.repeat(64)}`};
    writeFileSync(state, JSON.stringify(live));
    for (const [kind, workload, , hex] of kinds) {
      const recorded = invoke('--record-image', kind, workload, 'alpha', `sha256:${hex.repeat(64)}`, live[workload].image);
      assert.equal(recorded.status, 0, recorded.stderr);
    }
    // Next run starts from the untouched checked-in env again, as git clean would.
    const checkout = () => props(readFileSync(join(root, 'genesis/orchestrator/environments/alpha.env'), 'utf8'));
    const firstStorage = invoke('--live', 'STORAGE', 'statefulset/peer', 'alpha').stdout;
    const secondCheckout = checkout();
    assert.notEqual(secondCheckout.STORAGE_TAG, props(firstStorage).STORAGE_TAG);
    // A doorway-only second deploy changes just the doorway's live pod template.
    const deployed = JSON.parse(readFileSync(state));
    const nextDoorway = `harbor.ethosengine.com/ethosengine/elohim-doorway:closure-${'c'.repeat(16)}@sha256:${'c'.repeat(64)}`;
    deployed['deployment/doorway'].image = nextDoorway;
    writeFileSync(state, JSON.stringify(deployed));
    assert.equal(invoke('--record-image', 'DOORWAY', 'deployment/doorway', 'alpha', `sha256:${'c'.repeat(64)}`, nextDoorway).status, 0);
    assert.equal(invoke('--live', 'STORAGE', 'statefulset/peer', 'alpha').stdout, firstStorage);
    // Both an unselected doorway and DEPLOY_ONLY now retain the second deployment.
    kinds[1][3] = 'c';
    live['deployment/doorway'].image = nextDoorway;
    for (const [kind, workload, , hex] of kinds) {
      const clean = checkout();
      const retained = invoke('--live', kind, workload, 'alpha');
      assert.equal(retained.status, 0, retained.stderr);
      const resolved = {...clean, ...props(retained.stdout)};
      assert.equal(resolved[`${kind}_REF`], live[workload].image);
      assert.equal(resolved[`${kind}_DIGEST`], `sha256:${hex.repeat(64)}`);
      assert.equal(resolved[`${kind}_CLOSURE`], `sha256:${hex.repeat(64)}`);
      assert.notEqual(resolved[`${kind}_TAG`], clean[`${kind}_TAG`]);
      // Selection of the other image has no effect on this workload's identity.
      assert.equal(invoke('--live', kind, workload, 'alpha').stdout, retained.stdout);
    }
    // Deploy-only sidecars also come from the pod template, not computed HEAD tags.
    const sidecars = JSON.parse(readFileSync(state));
    sidecars['deployment/sidecar'] = {image: 'harbor.ethosengine.com/ethosengine/doorway-app:live-ui'};
    writeFileSync(state, JSON.stringify(sidecars));
    const sidecar = invoke('--live-container', 'deployment/sidecar', 'alpha', 'doorway-app', 'doorway-app');
    assert.equal(sidecar.status, 0, sidecar.stderr);
    assert.equal(sidecar.stdout.trim(), 'live-ui');
    assert.notEqual(invoke('--live-container', 'deployment/missing', 'alpha', 'doorway-app', 'doorway-app').status, 0);
    assert.match(edge, /retainDoorwaySidecars\(manifest, "deployment\/\$\{depName\}"/);
    for (const mutation of ['missing', 'mismatch', 'no-digest', 'unknown-closure']) {
      const snapshot = JSON.parse(readFileSync(state));
      const broken = JSON.parse(JSON.stringify(snapshot));
      const row = broken['statefulset/peer'];
      if (mutation === 'missing') delete broken['statefulset/peer'];
      if (mutation === 'mismatch') row['elohim.host/closure-image'] = 'stale';
      if (mutation === 'no-digest') row.image = row.image.split('@')[0];
      if (mutation === 'unknown-closure') delete row['elohim.host/image-closure'];
      writeFileSync(state, JSON.stringify(broken));
      const result = invoke('--live', 'STORAGE', 'statefulset/peer', 'alpha');
      assert.notEqual(result.status, 0, mutation);
      assert.equal(result.stdout, '');
      assert.match(result.stderr, /REFUSED/);
      writeFileSync(state, JSON.stringify(snapshot));
    }
  } finally { rmSync(tmp, {recursive: true, force: true}); }
});

// The same hole one hop out: a sibling crate COPY'd flat to /app/<crate> carries its OWN relative
// path deps, written for the repo layout. Each must resolve, from /app/<crate> and after any sed
// rewrite of that crate's Cargo.toml, under some COPY destination — or cargo fails at resolve time
// inside Docker while every native gate is green (elohim-facings' `../sdk/domains/lamad/types`
// read /app/sdk/... when the crate was COPY'd to /sdk; the chrome-trust-edge port, 2026-10-29).
test('every path dep of a flat-copied sibling crate resolves inside the Docker build context', () => {
  const docker = readFileSync(join(root, STORAGE, 'Dockerfile'), 'utf8');
  // Only the dep-sources stage builds against these copies; later stages re-COPY sources only.
  const stage = docker.split(/^FROM\s/m).find(s => /\bAS dep-sources\b/.test(s.split('\n')[0])) ?? '';
  const logical = stage.replace(/\\\n/g, ' ').split('\n');
  const copies = logical
    .map(l => l.match(/^COPY\s+(?!--from)(\S+)\s+(\S+?)\/?\s*$/))
    .filter(Boolean)
    .map(([, src, dest]) => ({ src: normalize(src).replace(/\/$/, ''), dest: resolve('/app', dest) }));
  const under = abs => copies.some(c => abs === c.dest || abs.startsWith(`${c.dest}/`));
  // `sed … 's|path = "<old>"|path = "<new>"|' … <file>` rewrites, keyed by the file they edit.
  const rewrites = [];
  for (const line of logical.filter(l => /\bsed\b/.test(l))) {
    for (const cmd of line.split('&&')) {
      const files = cmd.trim().split(/\s+/).filter(t => /^[^'"|]*Cargo\.toml$/.test(t));
      for (const m of cmd.matchAll(/s\|path = "([^"]+)"\|path = "([^"]+)"\|/g)) {
        for (const file of files) rewrites.push({ file: resolve('/app', file), from: m[1], to: m[2] });
      }
    }
  }
  const unresolved = [];
  for (const { src, dest } of copies) {
    if (src === STORAGE || !existsSync(join(root, src, 'Cargo.toml'))) continue;
    const cargo = readFileSync(join(root, src, 'Cargo.toml'), 'utf8');
    for (const [, rel] of cargo.matchAll(/\bpath\s*=\s*"(\.\.\/[^"]+)"/g)) {
      if (!existsSync(join(root, src, rel, 'Cargo.toml'))) continue;
      const rw = rewrites.find(r => r.file === `${dest}/Cargo.toml` && r.from === rel);
      const abs = resolve(dest, rw ? rw.to : rel);
      if (!under(abs)) unresolved.push(`${src}: ${rel} -> ${abs}`);
    }
  }
  assert.deepEqual(
    unresolved,
    [],
    `sibling-crate path deps that resolve outside every COPY destination in the storage image: ${unresolved.join('; ')}`,
  );
});
