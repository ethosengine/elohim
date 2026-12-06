#!/usr/bin/env bash
# closure-input-digest.sh <build-storage|build-doorway|build-doorway-app|build-agent-sdk> [--material|--sources]
# Run at repo root. stdout: sha256:<hex>, or its canonical material list, or
# (--sources, for tests) the closure paths it enumerated, before any dirty check.
# Exit 0: complete clean closure; exit 1: cannot judge (no key); exit 2: usage.
# HEAD oids describe tracked inputs; dirty inputs refuse. Untracked generated
# outputs and mutable base tags retain the existing digest's accepted gap.
# The material's SHA256 is also the key: salt and step are material entries.
set -euo pipefail
export GIT_OPTIONAL_LOCKS=0
STEP="${1:-}"
case "$STEP" in
    build-storage) DOCKERFILE=elohim/elohim-storage/Dockerfile ;;
    build-doorway) DOCKERFILE=doorway/doorway-service/Dockerfile ;;
    build-doorway-app) DOCKERFILE=doorway/doorway-app/Dockerfile ;;
    build-agent-sdk) DOCKERFILE=elohim/elohim-agent/elohim-agent-sdk/Dockerfile ;;
    *) echo 'usage: closure-input-digest.sh <build-storage|build-doorway|build-doorway-app|build-agent-sdk> [--material|--sources]' >&2; exit 2 ;;
esac
[ "$#" -le 2 ] && { [ "$#" -eq 1 ] || [ "$2" = --material ] || [ "$2" = --sources ]; } || exit 2
die() { echo "closure-input-digest: $*" >&2; exit 1; }

# Node is a builder dependency; deploy consumes the key saved in build.env.
# Follow the gate/build helper calls and their shell recipes transitively.
# The whole Jenkinsfile blob is also a material, so rewiring changes the key.
# Unsupported source syntax refuses rather than silently dropping an input.
# The Edge manifest is read from its HEAD object and enters the key as a
# projection (below), not as its blob id.
closure_sources() {
    node - "$STEP" "$DOCKERFILE" "$MANIFEST" "$TMP_MANIFEST" "$TMP_PROJECTION" <<'JS'
const fs = require('node:fs');
const { createHash } = require('node:crypto');
const { dirname } = require('node:path');
const step = process.argv[2], dockerfile = process.argv[3];
const manifest = process.argv[4], manifestBytes = process.argv[5], projectionOut = process.argv[6];
// The manifest's part of an image key is the canonical JSON (keys sorted, no
// whitespace) of its HEAD object with exactly two leaves removed from every
// gate project: the kind and the recipe of its run entry. They say how a device
// dispatches its local gate, and no image build reads them (closure-image.test.sh
// fails on a closure script that does). Everything else stays, gate cargo env
// included, so a new field is keyed until a ruling lets it out.
const DISPATCH_LEAVES = ['kind', 'recipe'];
const plain = v => v !== null && typeof v === 'object' && !Array.isArray(v);
function canonical(v) {
  if (Array.isArray(v)) return `[${v.map(canonical).join(',')}]`;
  if (plain(v)) return `{${Object.keys(v).sort().map(k => `${JSON.stringify(k)}:${canonical(v[k])}`).join(',')}}`;
  return JSON.stringify(v);
}
// JSON.parse keeps the last of two equal keys in one object, so a duplicate
// would key bytes other than the ones a reader of the first sees: refuse it.
// The text has already parsed, so a string token is the only thing to skip over.
function duplicateKey(text) {
  const stack = [];
  for (let i = 0; i < text.length; i++) {
    const c = text[i], top = stack[stack.length - 1];
    if (c === '"') {
      let j = i + 1;
      while (text[j] !== '"') j += text[j] === '\\' ? 2 : 1;
      if (top && top.expectKey) {
        const key = JSON.parse(text.slice(i, j + 1));
        if (top.keys.has(key)) return key;
        top.keys.add(key);
        top.expectKey = false;
      }
      i = j;
    } else if (c === '{') stack.push({ keys: new Set(), expectKey: true });
    else if (c === '[') stack.push(null);
    else if (c === '}' || c === ']') stack.pop();
    else if (c === ',' && top) top.expectKey = true;
  }
  return null;
}
let parsed, projected;
try {
  const text = fs.readFileSync(manifestBytes, 'utf8');
  parsed = JSON.parse(text);
  projected = JSON.parse(text);
  const duplicate = duplicateKey(text);
  if (duplicate !== null) throw Error(`duplicate key ${JSON.stringify(duplicate)}`);
} catch (error) { throw Error(`unparseable ${manifest} at HEAD: ${error.message}`); }
if (!plain(projected)) throw Error(`${manifest} is not a JSON object`);
if (plain(projected.gate) && projected.gate.projects !== undefined) {
  if (!plain(projected.gate.projects)) throw Error(`${manifest}: gate.projects is not an object`);
  for (const [name, project] of Object.entries(projected.gate.projects)) {
    if (!plain(project)) throw Error(`${manifest}: gate project ${name} is not an object`);
    if (project.run === undefined) continue;
    if (!plain(project.run)) throw Error(`${manifest}: gate project ${name} has a run entry that is not an object`);
    for (const leaf of DISPATCH_LEAVES) delete project.run[leaf];
  }
}
fs.writeFileSync(projectionOut, createHash('sha256').update(canonical(projected)).digest('hex'));
const jenkins = 'elohim/holochain/Jenkinsfile';
const doorwayApp = step === 'build-doorway-app';
const agentSdk = step === 'build-agent-sdk';
const standaloneImage = doorwayApp || agentSdk;
const sources = new Set([manifest, jenkins, dockerfile,
  'scripts/ci/closure-input-digest.sh', 'scripts/ci/harbor-oracle.sh']);
if (doorwayApp) sources.add('scripts/ci/build-doorway-app-image.sh');
else if (agentSdk) sources.add('scripts/ci/build-agent-sdk-image.sh');
else for (const source of ['scripts/ci/build-storage-image.sh',
  'scripts/ci/storage-input-digest.sh', 'elohim/holochain-conductor']) sources.add(source);
for (const path of ['.dockerignore', `${dockerfile}.dockerignore`]) if (fs.existsSync(path)) sources.add(path);
function add(source) {
  source = source.replace(/^\.\//, '').replace(/\/\*\*$/, '').replace(/\/$/, '');
  if (!source || /[\s*?\[\]$]/.test(source) || source.startsWith('/'))
    throw Error(`unsupported input: ${source}`);
  sources.add(source);
}
const manifestStep = standaloneImage ? step : `cargo-${step}`;
const inputs = parsed.steps[manifestStep].inputs;
for (const source of [...inputs.sources, ...(inputs.buildProcess || [])]) add(source);
const docker = fs.readFileSync(dockerfile, 'utf8').replace(/\\\r?\n/g, ' ');
let copies = 0;
for (const line of docker.split('\n')) {
  const copy = line.match(/^\s*COPY\s+(.+)$/i);
  if (!copy || /--from(?:=|\s)/.test(copy[1])) continue;
  const args = copy[1].replace(/--[\w-]+=\S+\s*/g, '').trim();
  const parts = args.startsWith('[') ? JSON.parse(args) : args.split(/\s+/);
  if (parts.length < 2) throw Error('unparsed COPY');
  parts.slice(0, -1).forEach(source => {
    if (doorwayApp) {
      // dist/ is the derived Angular output. The tracked app + workspace
      // closure produces it; only tracked sources from the thin image context
      // belong in the key.
      if (source === 'dist' || source.startsWith('dist/')) return;
      add(`doorway/doorway-app/${source}`);
    } else if (agentSdk) add(`elohim/elohim-agent/elohim-agent-sdk/${source}`);
    else add(source);
  });
  copies++;
}
if (!copies) throw Error('no COPY sources');
const jenkinsText = fs.readFileSync(jenkins, 'utf8');
const defs = new Map([...jenkinsText.matchAll(/^def (\w+)\([^\n]*\) \{\n([\s\S]*?)^\}/gm)].map(m => [m[1], m[2]]));
const helpers = doorwayApp ? ['runDoorwayAppStageBody']
  : agentSdk ? ['runAgentSdkStageBody']
  : ['runQualityGates', step === 'build-storage' ? 'runStorageStageBody' : 'runDoorwayStageBody'];
const seenHelpers = new Set(), recipeTexts = [];
while (helpers.length) {
  const name = helpers.pop();
  if (seenHelpers.has(name)) continue;
  seenHelpers.add(name);
  const body = defs.get(name);
  if (!body) throw Error(`missing recipe helper ${name}`);
  recipeTexts.push(body);
  for (const call of body.matchAll(/\b(\w+)\(/g)) if (defs.has(call[1])) helpers.push(call[1]);
}
function queueHelper(path) {
  if (!fs.existsSync(path)) throw Error(`missing referenced shell helper: ${path}`);
  add(path);
  pending.push(path);
}
function references(text, directory = 'scripts/ci') {
  const code = text.replace(/^\s*(?:#|\/\/).*$/gm, '');
  // Explicit local paths still name an input when the file has gone missing.
  for (const [, name] of code.matchAll(/(?:\bscripts\/ci|\$(?:CI|\{CI\}))\/([\w./-]+\.sh)\b/g))
    queueHelper(`scripts/ci/${name}`);
  for (const [, name] of code.matchAll(/(?:\$(?:SCRIPT_DIR|\{SCRIPT_DIR\})|\$\(dirname "\$0"\))\/([\w./-]+\.sh)\b/g))
    queueHelper(`${directory}/${name}`);
  // Preserve discovery by basename. A bare shell call names a helper, while
  // a path elsewhere in the repository need not exist under scripts/ci.
  for (const m of code.matchAll(/\b([\w.-]+\.sh)\b/g)) {
    const path = `scripts/ci/${m[1]}`;
    const prefix = code.slice(0, m.index);
    const called = /(?:\b(?:bash|sh|source)|(?:^|\s)\.)[ \t]+["']?(?:\.\/)?$/.test(prefix)
      || /(?:^|[\n;&|])[ \t]*["']?(?:\.\/)?$/.test(prefix);
    if (called || fs.existsSync(path))
      queueHelper(path);
  }
}
const pending = [...sources].filter(p => p.endsWith('.sh')), seen = new Set();
for (const body of recipeTexts) references(body);
while (pending.length) {
  const path = pending.pop();
  if (seen.has(path)) continue;
  seen.add(path);
  references(fs.readFileSync(path, 'utf8'), dirname(path));
}
console.log([...sources].sort().join('\n'));
JS
}

# Object id of <path> in HEAD; for a path inside a submodule, the gitlink of
# the nearest enclosing submodule. Empty on failure.
resolve_oid() {
    local path="$1" probe oid
    oid="$(git rev-parse -q --verify "HEAD:${path}" 2>/dev/null || true)"
    if [ -n "${oid}" ]; then
        printf '%s' "${oid}"
        return 0
    fi
    probe="${path}"
    while [ "${probe}" != "${probe%/*}" ]; do
        probe="${probe%/*}"
        # A gitlink shows as mode 160000 / type commit in the parent tree.
        if git ls-tree HEAD -- "${probe}" 2>/dev/null | awk '{print $2}' | grep -qx commit; then
            GITLINK_OF_LAST="${probe}"
            git rev-parse -q --verify "HEAD:${probe}" 2>/dev/null || true
            return 0
        fi
    done
    return 0
}

MANIFEST=elohim/holochain/build-manifest.json
TMP_OID="$(mktemp)" TMP_MANIFEST="$(mktemp)" TMP_PROJECTION="$(mktemp)"
trap 'rm -f "${TMP_OID}" "${TMP_MANIFEST}" "${TMP_PROJECTION}"' EXIT
git cat-file blob "HEAD:${MANIFEST}" > "${TMP_MANIFEST}" 2>/dev/null || die "cannot read ${MANIFEST} in HEAD"

SOURCES="$(closure_sources)" || die "cannot enumerate closure"
PROJECTION="$(cat "${TMP_PROJECTION}")"
[[ "${PROJECTION}" =~ ^[0-9a-f]{64}$ ]] || die "no projection of ${MANIFEST}"
# --sources: the enumerated closure paths, for tests that read them; no key.
if [ "${2:-}" = '--sources' ]; then printf '%s\n' "${SOURCES}"; exit 0; fi

LINES="salt v3 step ${STEP}"$'\n'
STATUS_PATHS=()
for src in ${SOURCES}; do
    GITLINK_OF_LAST=""
    # Not a command substitution: resolve_oid must set GITLINK_OF_LAST here.
    resolve_oid "${src}" > "${TMP_OID}"
    oid="$(cat "${TMP_OID}")"
    [ -n "${oid}" ] || die "cannot resolve '${src}' in HEAD — refusing to guess"
    if [ "${src}" = "${MANIFEST}" ]; then
        LINES+="${src} image-projection-sha256:${PROJECTION}"$'\n'
    else
        LINES+="${src} ${oid}"$'\n'
    fi
    if [ -z "${GITLINK_OF_LAST}" ] && git ls-tree HEAD -- "${src}" 2>/dev/null | awk '{print $2}' | grep -qx commit; then
        GITLINK_OF_LAST="${src}"
    fi
    if [ -n "${GITLINK_OF_LAST}" ]; then
        # A pathspec INSIDE a submodule makes `git status` fatal, and an
        # uncloned `update = none` submodule is normal in CI. Judge a gitlink
        # by its checkout instead: absent/uncloned is fine (the build cannot
        # read it either); a clone must match the pin and its tracked files.
        if [ -e "${GITLINK_OF_LAST}/.git" ]; then
            checked="$(git -C "${GITLINK_OF_LAST}" rev-parse HEAD 2>/dev/null || true)"
            pinned="$(git rev-parse -q --verify "HEAD:${GITLINK_OF_LAST}" 2>/dev/null || true)"
            [ -n "${checked}" ] && [ "${checked}" = "${pinned}" ] \
                || die "submodule ${GITLINK_OF_LAST} checked out at ${checked:-?}, HEAD pins ${pinned:-?} — cannot judge"
            sub_status="$(git -C "${GITLINK_OF_LAST}" status --porcelain --untracked-files=no --ignore-submodules=untracked)" \
                || die "cannot read tracked status of submodule ${GITLINK_OF_LAST}"
            [ -z "${sub_status}" ] || die "tracked inputs modified in submodule ${GITLINK_OF_LAST} — cannot judge"
        fi
    else
        STATUS_PATHS+=("${src}")
    fi
done

# The Docker build reads the WORKSPACE, not HEAD. A tracked input edited in
# place (a pipeline step rewriting a source before the build) would make the
# HEAD ids lie, so any such modification voids the digest. Untracked files are
# not considered: build outputs regenerated deterministically from tracked
# sources are the normal case under these paths.
DIRTY="$(git status --porcelain --untracked-files=no -- "${STATUS_PATHS[@]}" 2>&1 || echo '?? status-failed')"
[ -z "${DIRTY}" ] || die "tracked closure inputs modified in the workspace — cannot judge: $(printf '%s' "${DIRTY}" | head -3 | tr '\n' ' ')"

if [ "${2:-}" = '--material' ]; then printf '%s' "${LINES}"; exit 0; fi
printf 'sha256:%s\n' "$(printf '%s' "${LINES}" | sha256sum | awk '{print $1}')"
