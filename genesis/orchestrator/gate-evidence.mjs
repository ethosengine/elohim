// Gate evidence by input closure — F1 of the brit evidence-by-identity plan.
//
// A gate verdict is derived data. It is a function of declared inputs and repository reads,
// the recipe that ran, and the environment the recipe ran under — never of the
// branch, the push range, or the checkout that happened to carry them. This module keys a
// project's gate run on exactly that closure and asks brit whether a signed attestation
// already exists for it (`brit-build-ref build find --inputs-hash`), then records the run's
// own verdict after it finishes (`build put`), so the next push whose closure is unchanged
// — a rebase, a docs-only commit, the integrator's fast-forward — can read the evidence
// instead of paying the recipe again (elohim-storage: 1875 s on average, measured).
//
// Reuse is opt-in, and gate-runner.mjs's `decideReuse` is its one decision for the Task path and
// the direct path. The sibling channel is asked first: an admitted sibling's red for the same
// closure runs the gate before this workspace's newest green is considered; a sibling green stands
// in only when this workspace has none, under D5's red, dirt, selector and governance fences. Just
// before a local green is accepted its rows are read again (a newer local red refuses it) and its
// attested output must parse as a CID. Evidence reads are fail-open toward running: a missing
// brit, fingerprint or required git object runs the gate. A failed sibling-channel read is an
// empty candidate list, so a local green stays eligible, as before E11.
//
// Every read here is brit's VERIFIED read (`build find`, `build get`, `signer`): stdout holds
// only what brit verified; a stored note that fails verification is `unverifiable: <commit>
// <reason>` on stderr at exit 0. Such a note is absent to this reader and is named once on the
// warn stream with its ref and reason, never counted as a hit and never dropped silently. The
// writer reads the commit's note before `build put`, and brit's two refusals (`REFUSED
// concurrent update`, `refusing to write`) are expected outcomes, never a gate failure.

import { rawModes } from './gate-grade.mjs';
import { tsGates, tsInventory, tsMatcher } from './gate-typescript.mjs';
import { COMPILER_GATE_INPUTS, RECIPE_PROGRAMS, isManifestPath, isSiblingGovernancePath, manifestsAt } from './gate-governance-paths.mjs';
export { COMPILER_GATE_INPUTS, SIBLING_REUSE_GOVERNANCE_PATHS, isSiblingGovernancePath } from './gate-governance-paths.mjs';
import { RUSTUP_GUARD, pinMissing } from './gate-rustup-guard.mjs';
import { nativeGateKey, nativeGateState, usesNativeClosure } from './gate-source-state.mjs';
import { spawnSync } from 'child_process';
import { createHash, createPrivateKey, createPublicKey } from 'crypto';
import { isDeepStrictEqual } from 'util';
import { accessSync, closeSync, constants, existsSync, fstatSync, mkdtempSync, openSync, readFileSync, readSync, rmSync, statSync, writeFileSync } from 'fs';
import { tmpdir } from 'os';
import { basename, delimiter, dirname, isAbsolute, join, posix, relative, resolve } from 'path';
import { ciGlobMatch } from './graph-walker.mjs';
import { SUITE_READ_LISTS, UNAUDITED_RECIPE_PROJECTS, declaresDeviceEpr, deviceEprReaders, formatsPathDependencies, formattedFiles, globCovers, isReadPattern, narrowApplies, narrowGlobs, narrowKeep, narrowReadSet, readCovers, readSetVariants, suiteReadSet } from './gate-input-audit.mjs';
import { closureDigest, dirtyInView, gitEnv, packageClosure, suiteInventory, TREE_TSX_ENV, treeLoaderDigest } from './suite-inventory.mjs';
import {
  WRITER_BUILD_EPOCH, britWriterEnv, buildNotesRef, commitBound, expectedRefusal, heldNotes, misplacedLine, misplacedNotes, newerNoteThan, noteEpoch,
  readBuildNote, signedFor, unverifiableNotes,
} from './scripts/brit-attest.mjs';
import { LEGACY_ALL, refusesInputsFlag } from './gate-inputs.mjs';
import { deviceEpr, deviceHead } from './device-epr.mjs';
import { ENVELOPE_REFUSED_ENV, TREE_ENV_MARKER, envelopeDeclaration, envelopeRow, gateEnvelope } from './suite-env.mjs';
import { recipeBody } from './gate-read-recipe.mjs';
import { gateMachineryInventoryAt, recipeClosureAt, recipeNamesAt } from './gate-recipe-key.mjs';
import { gateTriggerSteps, MEASURE_PROJECTS } from './pipeline-registry.mjs';
import { resolveStep } from './manifest-utils.mjs';

/** The attestation step name a gate PROJECT writes under: one closure per project, not per manifest step. */
export function attestationStep(project) {
  return `gate:${project.name}`;
}

/** The notes ref a gate project's attestations live under (brit's segment encoding). */
export function attestationRef(project) {
  return buildNotesRef(attestationStep(project));
}

const BUILD_REF_ENV = ['BRIT_BUILD_REF_BIN', 'BRIT_BUILD_REF'];

/** The brit-build-ref a recording run writes with, as gateEvidence resolves it. */
export function buildRefBinOf(env = process.env) {
  return resolveBin('brit-build-ref', BUILD_REF_ENV, env);
}
const stderrWarn = line => process.stderr.write(line);
const gateVerdictCapabilities = new Map();

/** Trusted process environment for carry-only Cargo/rustc evaluation outside a candidate tree. */
export function carryExecutionEnv(env, cargoEnv, cargoHome) {
  const fenced = { ...env, ...cargoEnv, CARGO_HOME: cargoHome, ...RUSTUP_GUARD };
  for (const key of ['RUSTC', 'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER',
    'CARGO_BUILD_RUSTC', 'CARGO_BUILD_RUSTC_WRAPPER']) {
    delete fenced[key];
  }
  for (const key of Object.keys(fenced)) {
    if (/^CARGO_TARGET_.*_RUNNER$/.test(key)) delete fenced[key];
  }
  return fenced;
}

/** A withheld gate has no reusable verdict writer; its policy row is the user-facing reason. */
export function gateReuseWithheldReason(project, root) {
  try {
    const policy = JSON.parse(readFileSync(resolve(root, 'genesis/agentic/pool-policy.json'), 'utf8'));
    const reason = policy?.gate_reuse?.withheld?.[project.name];
    return typeof reason === 'string' && reason.trim() ? reason : null;
  } catch {
    return null;
  }
}

/** No key means no verdict can be written; the line names why, from the policy when it says. */
export function noKeyLine(error, project, root) {
  const withheld = gateReuseWithheldReason(project, root);
  return `unavailable (${error})${withheld ? `; not recorded — ${withheld}` : ''}`;
}

function isExecutable(path) {
  try {
    accessSync(path, constants.X_OK);
    return true;
  } catch {
    return false;
  }
}

/**
 * The first executable among the named env keys, else `<name>` on PATH, else null.
 * `BRIT_BUILD_REF` is accepted beside `BRIT_BUILD_REF_BIN` because a2o's household
 * attestation already resolves the same binary by that name.
 */
export function resolveBin(name, envKeys, env = process.env) {
  for (const key of envKeys) {
    const declared = (env[key] || '').trim();
    if (!declared) continue;
    const path = isAbsolute(declared) ? declared : join(process.cwd(), declared);
    return isExecutable(path) ? path : null;
  }
  for (const dir of (env.PATH || '').split(delimiter).filter(Boolean)) {
    const candidate = join(dir, name);
    if (isExecutable(candidate)) return candidate;
  }
  return null;
}

// The largest step (gate-genesis, 5,060 inputs) takes 16 s alone and ran past 60 s twice while the tree
// suite read six gates at once (2026-12-27). A cut reading is no key, so a gate would lose its reuse.
const FINGERPRINT_TIMEOUT_MS = 180_000;

/**
 * `brit build fingerprint <manifest> --step <s> --commit <c>` per declared step of the gate
 * project, followed by the input class's `britArgs` (gate-inputs.mjs; LEGACY_ALL passes none, so
 * the call is today's byte for byte). A project that declares only gate `inputs` (no manifest
 * steps) has no fingerprint yet — that is reported, not guessed. A failure for want of the class's
 * flag says so (`refusedFlag`).
 */
export function stepFingerprints(project, commit, { britBin, root, spawn = spawnSync, inputs = LEGACY_ALL }) {
  if (!project.steps || project.steps.length === 0) {
    return { error: 'gate-only inputs, no step fingerprint' };
  }
  const manifest = resolve(root, project.manifestPath);
  const out = [];
  for (const step of project.steps) {
    const r = spawn(britBin, ['build', 'fingerprint', manifest, '--step', step, '--commit', commit, ...inputs.britArgs], {
      cwd: root,
      encoding: 'utf8',
      timeout: FINGERPRINT_TIMEOUT_MS,
    });
    if (r.status !== 0) {
      return {
        error: `fingerprint of ${step} failed: ${(r.stderr || '').trim().split('\n').pop() || `exit ${r.status}`}`,
        refusedFlag: inputs.britArgs.length > 0 && refusesInputsFlag(r),
      };
    }
    let parsed;
    try {
      parsed = JSON.parse(r.stdout);
    } catch {
      return { error: `fingerprint of ${step}: not JSON` };
    }
    const row = (parsed.fingerprints || []).find(f => f.step === step);
    if (!row || !row.fingerprint) return { error: `fingerprint of ${step}: absent from output` };
    out.push({ step, fingerprint: row.fingerprint });
  }
  return { fingerprints: out };
}

/** The manifest file's blob at the commit: a recipe or input-glob edit moves the key. */
export function manifestBlob(root, commit, manifestPath, spawn = spawnSync) {
  const rel = relative(root, resolve(root, manifestPath)).split('\\').join('/');
  return gitRead(root, ['rev-parse', `${commit}:${rel}`], spawn)?.trim() || null;
}

/**
 * What can steer a gate from outside its own tree, its recipe and the root `.cargo/config.toml`.
 * `configs`: cargo reads `.cargo/config.toml` (and the older `.cargo/config`) in every folder above
 * the one it runs in, so those above `dir` are key rows. Null when there is none, and then the key is
 * what it was; `unreadable` when the commit could not be listed, which no readable key equals.
 * `packages`: the first committed path inside a `node_modules` folder. Node would load it in place of
 * an installed package, the gate's own programs included, so the caller refuses evidence.
 */
export function steeringFiles(root, commit, dir, spawn = spawnSync, shared = {}) {
  shared.treeRows ||= new Map();
  const at = JSON.stringify([resolve(root), commit]);
  if (!shared.treeRows.has(at)) {
    const listing = gitRead(root, ['ls-tree', '-r', '-z', commit], spawn);
    const rows = listing === null ? null : listing.split('\0')
      .map(entry => /^\d{6} \w+ ([0-9a-f]+)\t(.+)$/.exec(entry)).filter(Boolean).map(([, oid, path]) => ({ path, oid }));
    shared.treeRows.set(at, rows && {
      configs: rows.filter(({ path }) => /(^|\/)\.cargo\/config(\.toml)?$/.test(path)),
      packages: rows.find(({ path }) => /(^|\/)node_modules(\/|$)/.test(path))?.path ?? null,
    });
  }
  const found = shared.treeRows.get(at);
  if (!found) return { configs: { unreadable: true }, packages: null };
  const rel = relative(root, resolve(root, dir)).split('\\').join('/');
  const configs = found.configs.filter(({ path }) => {
    const folder = path.slice(0, path.lastIndexOf('.cargo/'));
    return path !== '.cargo/config.toml' && folder !== `${rel}/` && `${rel}/`.startsWith(folder) && rel !== '';
  });
  return { configs: configs.length > 0 ? configs : null, packages: found.packages };
}

/**
 * A habit atom (`<dir>/…/.epr-meta/<id>.habit.md`) is a habit's evidence ledger. No gate recipe
 * reads one, and a DELTA line in one is the deliverable every finished lane writes, so keying a
 * project's tree on it made a docs-only DELTA re-run that crate's whole gate (elohim-storage,
 * 25–86 min; backlog gate-key-dirtree-rekeys-on-habit-atom-edit). A gate that does read habit
 * atoms names them in its audited reads, or keys on the whole commit tree; both stay in the
 * material independently of this.
 */
export const isHabitAtom = path => /(^|\/)\.epr-meta\/[^/]+\.habit\.md$/.test(path);

/**
 * The project directory's tree at `commit`, minus regular-file habit atoms. A symlink or gitlink
 * whose path looks like an atom stays keyed. With no atom to drop it is the plain tree OID, so keys
 * for such directories are unchanged; with atoms it is a digest of the remaining
 * `<mode> <type> <oid>\t<path>` entries. Null when the directory is absent; an unreadable listing
 * keeps the plain tree OID (conservative: the atoms stay in the key).
 */
export function projectTree(root, commit, dir, spawn = spawnSync) {
  const oid = manifestBlob(root, commit, dir, spawn);
  if (!oid) return null;
  const rel = relative(root, resolve(root, dir)).split('\\').join('/');
  const listing = gitRead(root, ['ls-tree', '-r', '-z', commit, '--', rel], spawn);
  if (listing === null) return oid;
  const entries = listing.split('\0').filter(Boolean);
  const kept = entries.filter(entry => {
    const tab = entry.indexOf('\t');
    if (tab < 0) return true;
    const [mode, type] = entry.slice(0, tab).split(' ');
    const path = entry.slice(tab + 1);
    return !(type === 'blob' && (mode === '100644' || mode === '100755') && isHabitAtom(path));
  });
  if (kept.length === entries.length) return oid;
  return `tree-minus-habit-atoms:${createHash('sha256').update(kept.sort().join('\n')).digest('hex')}`;
}

/**
 * Which of `paths` are directories at `commit`, from ONE `git cat-file --batch-check` (a read set can
 * hold hundreds of paths). Any failure answers the empty set, so every path keeps its plain object id:
 * conservative, the old key.
 */
export function readDirectories(root, commit, paths, spawn = spawnSync) {
  if (paths.length === 0) return new Set();
  try {
    const r = spawn('git', ['cat-file', '--batch-check=%(objecttype)'], {
      cwd: root, encoding: 'utf8', maxBuffer: 16 * 1024 * 1024,
      input: `${paths.map(path => `${commit}:${path}`).join('\n')}\n`,
    });
    if (r?.status !== 0 || typeof r.stdout !== 'string') return new Set();
    const types = r.stdout.split('\n');
    if (types.length < paths.length) return new Set();
    return new Set(paths.filter((_, index) => types[index] === 'tree'));
  } catch {
    return new Set();
  }
}

/**
 * The object id of each of `paths` that is a file at `commit`, from ONE `git cat-file --batch-check`: the
 * id manifestBlob answers, without a process a path (a gate that formats its dependencies reads some 800).
 * A path it cannot answer (a submodule, an absent file, a failed listing) is left to manifestBlob.
 */
function blobOids(root, commit, paths, spawn) {
  const found = new Map();
  if (!paths.length) return found;
  try {
    const r = spawn('git', ['cat-file', '--batch-check=%(objecttype) %(objectname)'], {
      cwd: root, encoding: 'utf8', maxBuffer: 16 * 1024 * 1024,
      input: `${paths.map(path => `${commit}:${path}`).join('\n')}\n`,
    });
    const rows = r?.status === 0 && typeof r.stdout === 'string' ? r.stdout.split('\n') : [];
    if (rows.length !== paths.length + 1) return found;
    paths.forEach((path, index) => {
      const blob = /^blob ([0-9a-f]{40,64})$/.exec(rows[index]);
      if (blob) found.set(path, blob[1]);
    });
  } catch { /* one process a path instead */ }
  return found;
}

/**
 * The key for one audited read path. A directory read (a dependency's crate root, read through a
 * CARGO_MANIFEST_DIR construction) keys its tree minus habit atoms, as a project's own tree does
 * (`projectTree`): a habit DELTA in a dependency's `.epr-meta` re-keyed every dependent gate, about 13
 * projects and some 259 min for one `elohim/epr/.epr-meta` delta (backlog row 128). A directory at or
 * inside `.epr-meta` keeps its full tree because that read names governance on purpose. File reads
 * keep their blob id.
 */
export function readPathOid(root, commit, path, directories, spawn = spawnSync) {
  const governancePath = /(^|\/)\.epr-meta(?:\/|$)/.test(path);
  return directories.has(path) && !governancePath
    ? projectTree(root, commit, path, spawn)
    : manifestBlob(root, commit, path, spawn);
}

/**
 * One digest for a `**\/<name>` read: sha256 over the sorted `<blob oid> <path>` lines of every
 * tracked file at `commit` whose basename is `<name>`. Null when the listing cannot be read.
 */
export function patternDigest(root, commit, pattern, spawn = spawnSync) {
  const listing = gitRead(root, ['ls-tree', '-r', '-z', commit], spawn);
  if (listing === null) return null;
  const name = pattern.slice(3);
  const lines = listing.split('\0').filter(Boolean).flatMap(entry => {
    const tab = entry.indexOf('\t');
    const [, type, oid] = entry.slice(0, tab).split(' ');
    const path = entry.slice(tab + 1);
    return type === 'blob' && (path === name || path.endsWith(`/${name}`)) ? [`${oid} ${path}`] : [];
  }).sort();
  return createHash('sha256').update(lines.join('\n')).digest('hex');
}

function gitRead(root, args, spawn) {
  try {
    const r = spawn('git', args, { cwd: root, encoding: 'utf8', maxBuffer: 16 * 1024 * 1024 });
    return r.status === 0 ? r.stdout : null;
  } catch {
    return null;
  }
}

/** The full sha `rev` names (`HEAD`, a short sha, a ref), or `rev` itself when git cannot say. */
function resolvedCommit(root, rev, spawn) {
  const sha = gitRead(root, ['rev-parse', '--verify', '--quiet', `${rev}^{commit}`], spawn)?.trim();
  return sha && /^[0-9a-f]{40,64}$/.test(sha) ? sha : rev;
}

function recipeAt(project, root, commit, spawn) {
  // run-local-gate.sh selects the project justfile for `just`, the root for `root-just`.
  // Evidence falls back to the root when the project's justfile is absent at the commit.
  const path = project.run.kind === 'root-just' ? 'justfile' : join(project.dir, 'justfile');
  const blob = manifestBlob(root, commit, path, spawn);
  if (blob || path === 'justfile') return { path, blob };
  return { path: 'justfile', blob: manifestBlob(root, commit, 'justfile', spawn) };
}

function stepInputs(project, root, commit, spawn) {
  try {
    const path = relative(root, resolve(root, project.manifestPath)).split('\\').join('/');
    const manifest = JSON.parse(gitRead(root, ['show', `${commit}:${path}`], spawn));
    const steps = project.steps.map(step => manifest.steps[step].inputs);
    const sources = steps.flatMap(inputs => inputs.sources);
    const gate = manifest.gate?.projects?.[project.name]?.inputs;
    const extra = [...(gate?.sources ?? []), ...(gate?.buildProcess ?? [])]
      .filter(path => !path.startsWith('!') && !sources.some(source => globCovers(source, path)));
    return sources.every(source => typeof source === 'string') ? { sources, steps, extra } : null;
  } catch {
    return null;
  }
}

// These scans exceed two seconds on the larger Rust gates. Retain only process-local
// results, partitioned by repository, project and commit (and tree for moving refs).
const readSets = new Map();
// The real audit's rows behind a retained read set, for the narrowing shadow alone (narrowedReadsAt).
const readRows = new Map();

const defaultClock = () => process.hrtime.bigint();

function elapsedMs(clock, started) {
  const elapsed = clock() - started;
  return typeof elapsed === 'bigint' ? Number(elapsed) / 1_000_000 : Number(elapsed);
}

function readSetsAt(project, root, commit, sources, extra, tree, spawn, variants, clock) {
  const emptyTiming = () => ({ sharedMs: 0, variantMs: Object.fromEntries(variants.map(({ name }) => [name, 0])) });
  // A suite that declares its reads, and runs where only those bytes exist, keys on its list at the commit.
  const list = SUITE_READ_LISTS[project.name];
  if (list) {
    const started = clock();
    const text = gitRead(root, ['show', `${commit}:${list}`], spawn);
    const read = text === null ? null : suiteReadSet(text, list);
    return {
      sets: new Map(variants.map(({ name }) => [name, read])),
      timing: { ...emptyTiming(), sharedMs: elapsedMs(clock, started) },
    };
  }
  if (!project.run.cargo || !sources || UNAUDITED_RECIPE_PROJECTS.includes(project.name)) {
    return { sets: new Map(variants.map(({ name }) => [name, null])), timing: emptyTiming() };
  }
  const narrowed = variants.filter(({ variant }) => variant.narrowCrate);
  if (narrowed.length) {
    // The narrowing shadow starts from the real audit's rows, so the real variant is read with it.
    const others = variants.filter(({ variant }) => !variant.narrowCrate);
    const base = readSetsAt(project, root, commit, sources, extra, tree, spawn,
      [...others, { name: 'narrow-base', variant: {} }], clock);
    base.timing.sharedMs += base.timing.variantMs['narrow-base'] || 0;
    delete base.timing.variantMs['narrow-base'];
    const rowsKey = JSON.stringify([resolve(root), project.name, commit, tree]);
    for (const { name, variant } of narrowed) {
      const started = clock();
      base.sets.set(name, narrowedReadsAt(project, root, commit, spawn, readRows.get(rowsKey), variant.narrowCrate));
      base.timing.variantMs[name] = elapsedMs(clock, started);
    }
    return base;
  }
  const keyOf = variant => JSON.stringify([resolve(root), project.name, commit, tree,
    variant.excludeDependencyTests === true, variant.resolveFormatJoin === true]);
  const missing = variants.filter(({ variant }) => !readSets.has(keyOf(variant)));
  let timing = emptyTiming();
  if (missing.length === 0) {
    return { sets: new Map(variants.map(({ name, variant }) => [name, readSets.get(keyOf(variant))])), timing };
  }
  try {
    const sharedStarted = clock();
    const names = gitRead(root, ['ls-tree', '-r', '--name-only', '-z', commit], spawn);
    if (names === null) {
      for (const { variant } of missing) readSets.set(keyOf(variant), null);
      return { sets: new Map(variants.map(({ name, variant }) => [name, readSets.get(keyOf(variant)) ?? null])), timing };
    }
    const files = new Set(names.split('\0').filter(Boolean));
    if (![...files].some(file => file.endsWith('.rs') && sources.some(source => globCovers(source, file)))) {
      for (const { variant } of missing) readSets.set(keyOf(variant), null);
      timing.sharedMs = elapsedMs(clock, sharedStarted);
      return { sets: new Map(variants.map(({ name, variant }) => [name, readSets.get(keyOf(variant)) ?? null])), timing };
    }
    const contents = new Map();
    const audited = readSetVariants({
      root, project, sources, listFiles: () => [...files], clock,
      readFile: path => {
        const rel = relative(root, path).split('\\').join('/');
        if (!files.has(rel)) throw Object.assign(new Error(`absent at ${commit}: ${rel}`), { code: 'ENOENT' });
        if (!contents.has(rel)) {
          const text = gitRead(root, ['show', `${commit}:${rel}`], spawn);
          if (text === null) throw new Error(`unreadable at ${commit}: ${rel}`);
          contents.set(rel, text);
        }
        return contents.get(rel);
      },
    }, missing);
    // A Cargo recipe can build tools outside its step (e.g. ARK_BIN for eprfs).
    // Include the committed gate-only inputs in every read variant without widening CI dispatch.
    const paths = extra.flatMap(glob => {
      const path = glob.replace(/\/\*\*$/, '');
      if (!path.includes('*') || isReadPattern(path)) return [path];
      return [...files].filter(file => ciGlobMatch(file, glob));
    });
    // `cargo fmt --all` reads packages no step declares; each file no step row or the gate's own tree holds is a read.
    const show = path => {
      if (!contents.has(path)) {
        const text = files.has(path) ? gitRead(root, ['show', `${commit}:${path}`], spawn) : null;
        if (text === null) throw new Error(`unreadable at ${commit}: ${path}`);
        contents.set(path, text);
      }
      return contents.get(path);
    };
    if (recipeFormatsAll(project, show, path => files.has(path))) {
      paths.push(...formattedFiles({ files, start: project.dir, read: show })
        .filter(file => !file.startsWith(`${project.dir}/`) && !sources.some(source => globCovers(source, file))));
    }
    for (const { name, variant } of missing) {
      const read = audited.sets.get(name);
      if (!variant.excludeDependencyTests && !variant.resolveFormatJoin) {
        readRows.set(JSON.stringify([resolve(root), project.name, commit, tree]),
          { rows: audited.rows.get(name), extra: paths });
      }
      readSets.set(keyOf(variant), paths.length
        ? { ...read, paths: [...new Set([...read.paths, ...paths])].sort() } : read);
    }
    timing = audited.timing;
    timing.sharedMs += elapsedMs(clock, sharedStarted) - audited.timing.sharedMs
      - Object.values(audited.timing.variantMs).reduce((a, b) => a + b, 0);
    return { sets: new Map(variants.map(({ name, variant }) => [name, readSets.get(keyOf(variant))])), timing };
  } catch {
    for (const { variant } of missing) readSets.set(keyOf(variant), null);
    return { sets: new Map(variants.map(({ name, variant }) => [name, readSets.get(keyOf(variant)) ?? null])), timing };
  }
}

/** Every tracked path at `commit`, or null. */
function trackedPaths(root, commit, spawn) {
  return gitRead(root, ['ls-tree', '-r', '--name-only', '-z', commit], spawn)?.split('\0').filter(Boolean) ?? null;
}

/**
 * Whether the gate's recipe, or a program it names, runs `cargo fmt --all`. A project's own justfile is
 * read whole, so a recipe that depends on another is seen; of the shared root justfile, its recipe alone.
 * A recipe or program `has` does not know is not asked: the key is refused for its absence (gateKeyMaterials).
 */
function recipeFormatsAll(project, show, has = () => true) {
  const own = project.run.kind === 'root-just' ? 'justfile' : join(project.dir, 'justfile');
  if (own !== 'justfile' && has(own)) return formatsPathDependencies(show(own));
  if (!has('justfile')) return false;
  const programs = (RECIPE_PROGRAMS[project.run.recipe] || []).filter(has);
  return formatsPathDependencies([recipeBody({ ...project, run: { ...project.run, kind: 'root-just' } }, show), ...programs.map(show)].join('\n'));
}

/**
 * The files of `crate` this gate's recipe reads and its proposed narrower read leaves out, at `commit`:
 * `[{ path, by }]`. Only the one reader found is looked for, `cargo fmt --all` in the recipe or in a
 * program it names; an empty answer is not a proof that no other step reads the crate. It formats every
 * target of a path dependency and each module one names, by the rustfmt configuration beside them, so
 * every Rust file counts: one that is no target today costs a move, a missed one a false hold.
 */
export function recipeCrateReads(project, { root, commit, spawn = spawnSync, crate, files = null }) {
  const show = path => {
    const text = gitRead(root, ['show', `${commit}:${path}`], spawn);
    if (text === null) throw new Error(`${path} could not be read while reading the recipe`);
    return text;
  };
  if (!recipeFormatsAll(project, show)) return [];
  const tracked = files ?? trackedPaths(root, commit, spawn);
  if (!tracked) throw new Error('the tracked paths could not be read');
  const keep = narrowKeep(crate);
  return [...tracked].filter(path => path.startsWith(`${crate}/`)
      && (path.endsWith('.rs') || /\/\.?rustfmt\.toml$/.test(path)) && !keep.some(glob => ciGlobMatch(path, glob)))
    .sort().map(path => ({ path, by: 'cargo fmt --all' }));
}

/** narrowReadSet at `commit` from the real audit's rows, with the gate-only inputs; null without them. */
function narrowedReadsAt(project, root, commit, spawn, held, crate) {
  const files = held && trackedPaths(root, commit, spawn);
  if (!files) return null;
  const tracked = new Set(files);
  try {
    const read = narrowReadSet({
      root, project, rows: held.rows, files, crate,
      also: recipeCrateReads(project, { root, commit, spawn, crate, files }).map(row => row.path),
      readFile: path => {
        const rel = relative(root, path).split('\\').join('/');
        if (!tracked.has(rel)) throw Object.assign(new Error(`absent at ${commit}: ${rel}`), { code: 'ENOENT' });
        const text = gitRead(root, ['show', `${commit}:${rel}`], spawn);
        if (text === null) throw new Error(`unreadable at ${commit}: ${rel}`);
        return text;
      },
    });
    const wide = held.extra.filter(path => !isReadPattern(path) && readCovers(path, crate));
    return {
      ...read, paths: [...new Set([...read.paths, ...held.extra])].sort(),
      narrow: { ...read.narrow, blockers: [...read.narrow.blockers, ...wide.map(path => ({ file: project.manifestPath, line: 0, path }))] },
    };
  } catch {
    return null;
  }
}

/**
 * The step-input row with `crate` narrowed (narrowGlobs), from brit itself: the manifest on disk, which
 * is the one stepFingerprints hands brit, is written with the narrowed globs beside a `.git` pointer in a
 * temporary directory and fingerprinted at `commit`. No checkout, ref, index or manifest is touched.
 * `{ fingerprints, globs }` or `{ error }`.
 */
export function narrowedStepFingerprints(project, commit, { britBin, root, spawn = spawnSync, inputs = LEGACY_ALL, crate }) {
  let dir = null;
  try {
    const files = trackedPaths(root, commit, spawn);
    const gitDir = gitRead(root, ['rev-parse', '--absolute-git-dir'], spawn)?.trim();
    if (!files || !gitDir) return { error: 'the tracked paths or the git directory could not be read' };
    const manifest = JSON.parse(readFileSync(resolve(root, project.manifestPath), 'utf8'));
    const globs = new Set();
    const also = recipeCrateReads(project, { root, commit, spawn, crate, files }).map(row => row.path);
    for (const step of project.steps) {
      const declared = manifest.steps[step].inputs;
      for (const field of ['sources', 'buildProcess']) {
        if (!Array.isArray(declared[field])) continue;
        declared[field] = narrowGlobs(declared[field], { crate, files, also });
        for (const glob of declared[field]) globs.add(glob);
      }
    }
    dir = mkdtempSync(join(tmpdir(), 'gate-read-narrow-'));
    writeFileSync(join(dir, '.git'), `gitdir: ${gitDir}\n`);
    writeFileSync(join(dir, 'build-manifest.json'), JSON.stringify(manifest));
    const fp = stepFingerprints({ ...project, manifestPath: join(dir, 'build-manifest.json') }, commit, { britBin, root, spawn, inputs });
    return fp.error ? { error: fp.error } : { fingerprints: fp.fingerprints, globs: [...globs] };
  } catch (error) {
    return { error: String(error?.message || error).split('\n')[0] };
  } finally {
    if (dir) rmSync(dir, { recursive: true, force: true });
  }
}

function gitlinksAt(root, commit, sources, spawn) {
  if (!sources) return null;
  const tree = gitRead(root, ['ls-tree', '-r', commit], spawn);
  if (tree === null) return null;
  return tree.split('\n').flatMap(line => {
    const match = /^160000 commit (\S+)\t(.+)$/.exec(line);
    if (!match) return [];
    const [, sha, path] = match;
    // Deliberately simple: a/b/** matches the a/b/ prefix; all other globs are exact paths.
    return sources.some(source => source.endsWith('/**') ? path.startsWith(source.slice(0, -2)) : path === source)
      ? [{ path, sha }] : [];
  }).sort((a, b) => a.path.localeCompare(b.path));
}

export function rustcHash(project, root, env, cargoEnv, spawn, execution = null) {
  try {
    const options = execution
      ? { cwd: execution.cwd, encoding: 'utf8', env: execution.env }
      : { cwd: resolve(root, project.dir), encoding: 'utf8', env: { ...env, ...cargoEnv, ...RUSTUP_GUARD } };
    // This read runs before run-local-gate.sh refuses an uninstalled pin, so it asks first.
    if (pinMissing(options.env?.RUSTUP_TOOLCHAIN, options.env, spawn)) return null;
    const r = spawn('rustc', ['-vV'], {
      ...options,
    });
    return r.status === 0 ? createHash('sha256').update(r.stdout).digest('hex') : null;
  } catch {
    return null;
  }
}

// The pinned brit (76ba95d8a0) has no `signer` verb: clap answers with this usage error, exit 2.
const SIGNER_UNKNOWN = /^error: unrecognized subcommand 'signer'/;

/**
 * The signer-preference rule, owned HERE for every orchestrator reader (delivery-series.mjs
 * delegates; genesis/a2o/scripts/lib/household-attestation.ts `resolveWorkspaceIdentity` is the
 * a2o-side port of the same rule, kept separate only because that module runs under tsx and
 * node type-stripping with node builtins alone — its test pins the same streams).
 *
 * `brit-build-ref signer --json` is the authority (it loads the key exactly as `build put` would
 * and never mints one): its `{"agentId": …}` is the answer, null included, and a brit that
 * cannot load the key (exit 1) or prints no JSON answers null — never second-guessed by reading
 * the file. The seed read under `<git-common-dir>/brit/agent-key` stands in only when no
 * brit-build-ref resolves or the resolved one predates the verb (the pin before 7e4a83115e,
 * clap usage error exit 2), so the answer is the same on either side of the pin move.
 *
 * @returns {{agentId: string|null, via: 'signer'|'agent-key'}} `via` names who answered.
 */
export function signerIdentity(root, spawn = spawnSync, { env = process.env, buildRefBin = resolveBin('brit-build-ref', BUILD_REF_ENV, env) } = {}) {
  if (buildRefBin) {
    let r = null;
    try {
      r = spawn(buildRefBin, ['--repo', root, 'signer', '--json'], { cwd: root, encoding: 'utf8', timeout: 15_000, env });
    } catch {
      r = null;
    }
    if (r && r.status === 0) {
      try {
        const id = JSON.parse(r.stdout).agentId;
        return { agentId: typeof id === 'string' && /^[0-9a-f]{64}$/.test(id) ? id : null, via: 'signer' };
      } catch {
        return { agentId: null, via: 'signer' };
      }
    }
    const predatesVerb = r?.status === 2 && SIGNER_UNKNOWN.test(String(r.stderr || '').trim());
    if (r && !predatesVerb) return { agentId: null, via: 'signer' };
  }
  return { agentId: seedAgentId(root, spawn), via: 'agent-key' };
}

/** The hex ed25519 public key brit-build-ref signs this repository's attestations with (see `signerIdentity`). */
export function selfAgentId(root, spawn = spawnSync, options = {}) {
  return signerIdentity(root, spawn, options).agentId;
}

/** The public key derived from the seed at `<git-common-dir>/brit/agent-key`, or null. Pre-`signer` brit only. */
function seedAgentId(root, spawn) {
  try {
    const common = gitRead(root, ['rev-parse', '--git-common-dir'], spawn)?.trim();
    if (!common) return null;
    const seed = readFileSync(resolve(root, common, 'brit/agent-key'));
    if (seed.length !== 32) return null;
    const key = Buffer.concat([Buffer.from('302e020100300506032b657004220420', 'hex'), seed]);
    const priv = createPrivateKey({ key, format: 'der', type: 'pkcs8' });
    const pub = createPublicKey(priv).export({ format: 'jwk' });
    return Buffer.from(pub.x, 'base64url').toString('hex');
  } catch {
    return null;
  }
}

function sortedObject(value) {
  if (Array.isArray(value)) return value.map(sortedObject);
  if (value && typeof value === 'object') {
    return Object.fromEntries(Object.keys(value).sort().map(k => [k, sortedObject(value[k])]));
  }
  return value;
}

function recipePrograms(project) {
  return project.run?.kind === 'root-just' && Object.hasOwn(RECIPE_PROGRAMS, project.run.recipe)
    ? RECIPE_PROGRAMS[project.run.recipe]
    : [];
}

function programInputs(project) {
  return [...COMPILER_GATE_INPUTS, ...recipePrograms(project)];
}

/**
 * The closure material: the canonical JSON (sorted keys, no whitespace) of everything the
 * verdict is a function of. A gate run as an ark Task names these exact bytes as its input
 * (`ark task spec --material`), where they become an eprfs tree; CID math stays in Rust.
 */
export function closureMaterial({ project, fingerprints, manifestBlob: blob, cargoEnv, nativeKey, compilerTools = null, recipeFile = null, runner = null, dirTree = null, cargoConfig = null, cargoConfigsAbove = null, rustc = null, gitlinks = null, packages = [], reads = null, suite = null, deviceEpr = null, envelope = null }) {
  return JSON.stringify(sortedObject({
    v: 3,
    ...(nativeKey ? { native: nativeKey } : {}),
    project: project.name,
    run: project.run,
    manifest: blob,
    steps: fingerprints,
    env: cargoEnv || {},
    recipeFile,
    compilerTools,
    runner,
    dirTree,
    cargoConfig,
    rustc,
    gitlinks,
    packages,
    reads,
    // Only a gate with a cargo config in a folder above its own, other than the root's, carries this.
    ...(cargoConfigsAbove ? { cargoConfigsAbove } : {}),
    // Only a suite project carries this, so no other gate's key changes.
    ...(suite ? { suite } : {}),
    // Only a gate whose tests read this device's epr carries this (finding 6), so no other key moves.
    ...(deviceEpr ? { deviceEpr } : {}),
    // Only a gate with a declared envelope carries this (orchestrator-tree, suite-env.mjs), so no other key moves.
    ...(envelope ? { envelope } : {}),
  }));
}

/**
 * The device-epr row of a gate's key (finding 6, ruled 2026-12-06): what of the gate declares it
 * reads this device's head epr (DEVICE_EPR_MARKER in its recipe body, or in a file it runs), and
 * that head, tagged: `{ cid }`, or `{ unreadable: true }` when it cannot be read, never a bare value
 * a store directory could also yield. Null when nothing the gate runs declares it, so its key is
 * what it was. A scan that cannot be read throws, and the caller refuses that gate's evidence.
 */
export function deviceEprRow(project, { root, commit, spawn, env, listText = null }) {
  let named = null;
  let list = null;
  // An unreadable list is not judged here: the named listing's own check refuses it after.
  try { list = listText === null ? null : JSON.parse(listText); } catch { list = null; }
  if (list !== null) {
    named = new Set((list.groups || []).flatMap(group => (group.files || [])
      .filter(entry => !entry.tree && typeof entry.file === 'string')
      .map(entry => posix.normalize(posix.join(project.dir, entry.file)))));
  }
  const body = project.run?.recipe
    ? recipeBody(project, path => gitRead(root, ['show', `${commit}:${path}`], spawn) || '') : '';
  let readers = deviceEprReaders({ root, commit, dir: project.dir, named, spawn });
  if (project.dir === '.') {
    // A gate rooted at the repository runs what its recipe names, not every file under it: a file
    // counts when the recipe body names its path or a glob covering it. A reader such a gate
    // reaches only through a sub-recipe is not found here; the recipe declares it itself.
    const words = body.split(/[\s'"]+/).filter(word => word.includes('/'));
    readers = readers.filter(path => words.some(word => word === path || (word.includes('*') && globCovers(word, path))));
  }
  if (declaresDeviceEpr(body)) readers = [`recipe:${project.run.recipe}`, ...readers];
  if (readers.length === 0) return null;
  let head;
  // The key's own read is not the recipe's: it never lands in the runner's record.
  const { GATE_DEVICE_EPR_READS: _observed, ...keyEnv } = env || {};
  try { head = { cid: deviceHead({ env: keyEnv }).cid }; } catch { head = { unreadable: true }; }
  return { readers, head };
}

/**
 * The closure key: sha256 over the closure material. It is an index key into brit's
 * `inputs_hash` field, not a content address of its own.
 */
export function closureKey(closure) {
  return createHash('sha256').update(closureMaterial(closure)).digest('hex');
}

// Machine-written observations, never recipe inputs. Keep this promise beside the
// dirty-tree decision; gate-input-audit.test.mjs checks every registered gate.
// Cursors are the harvesters' progress, not configuration (other JSON stays input).
export const GATE_EXHAUST = Object.freeze([
  '.claude/data/*.jsonl',
  '.claude/data/ci-cursor.json',
  '.claude/data/governance-cursor.json',
  '.claude/data/runtime-cursor.json',
]);

/**
 * Paths under the project's dir, manifest, declared inputs, reads and recipe that are modified,
 * staged, or untracked. The closure key names the COMMIT's bytes; the recipe runs
 * against the WORKING TREE. When these differ, a verdict must not be recorded against the
 * commit, and a hit for the commit says nothing about the bytes about to be gated.
 */
export function dirtyPaths(project, { root, spawn = spawnSync, commit = 'HEAD', sources = stepInputs(project, root, commit, spawn)?.sources, recipePath = recipeAt(project, root, commit, spawn).path, reads = { scope: 'tree' } }) {
  if (!sources) return null;
  // A basename read (`**\/.epr-meta`) is a glob pathspec, so a NEW untracked match anywhere is dirt too.
  const pathspec = path => (isReadPattern(path) ? `:(glob)${path}` : path);
  const ts = tsGates.find(gate => gate.project === project.name);
  const paths = [...(ts ? tsMatcher(ts).paths : []), ...programInputs(project), 'genesis/orchestrator/run-local-gate.sh', project.dir, project.manifestPath, ...sources.map(source => source.endsWith('/**') ? source.slice(0, -2) : source), recipePath,
    ...(reads.scope === 'paths' ? reads.oids.map(row => pathspec(row.path)) : ['.'])];
  const out = gitRead(root, ['status', '--porcelain', '--untracked-files=normal', '--', ...new Set(paths),
    ...GATE_EXHAUST.map(path => `:(top,glob,exclude)${path}`)], spawn);
  if (out === null) return null;
  return out.split('\n').map(line => line.slice(3).trim()).filter(Boolean);
}

/**
 * The dirt the recording decision reads for one gate: a suite asks its builder's own status call
 * with its flags, any other gate asks dirtyPaths with the sources, recipe and reads its key was
 * made from. The check before the run and the one after it both come here, so they cannot differ.
 */
function inputDirt(project, { matcher, sources, recipePath, reads }, { root, spawn }) {
  try {
    return matcher ? dirtyInView(matcher, { cwd: root }) : dirtyPaths(project, { root, spawn, sources, recipePath, reads });
  } catch { return null; }
}

/**
 * Why the tree a gate just ran on is not the clean commit its key names, or null when it still is.
 * `evidence` is what gateEvidence answered before the run; `head` is HEAD now. An edit made and
 * reverted during the run is not seen: this compares two moments, it does not watch the run.
 */
export function changedDuringRun(project, evidence, { root, commit, head, spawn = spawnSync }) {
  if (evidence.dirty !== false || !evidence.fenceInputs) return 'the working tree was not clean before the run';
  if (!head || head !== commit) return `HEAD is ${head ? head.slice(0, 9) : 'unreadable'}, not the gated commit`;
  const dirty = inputDirt(project, evidence.fenceInputs, { root, spawn });
  if (dirty === null) return 'the working tree could not be read after the run';
  return dirty.length ? `${dirty.length} declared input path${dirty.length === 1 ? '' : 's'} changed during the run, first ${dirty[0]}` : null;
}

/**
 * `brit-build-ref build find` for this project's closure: `{ rows, unverifiable }` or `{ error }`.
 * `rows` are the attestations brit verified (stdout). Each note brit could not verify under this
 * step's ref — whatever closure it claims — is listed in `unverifiable` and named once on `warn`
 * with the ref, commit and brit's reason; it is never a row. A non-zero exit is a failed read.
 */
// The misplaced notes this process has already named (by ref and attached commit).
const misplacedSaid = new Set();
/** Forget which misplaced notes were named (tests; a gate process runs once). */
export function clearMisplacedSaid() {
  misplacedSaid.clear();
}

export function findEvidence(project, key, { buildRefBin, root, spawn = spawnSync, warn = stderrWarn }) {
  // `--repo` is a top-level option of brit-build-ref: it precedes the subcommand.
  const r = spawn(
    buildRefBin,
    ['--repo', root, 'build', 'find', '--step', attestationStep(project), '--inputs-hash', key],
    { cwd: root, encoding: 'utf8', timeout: 60_000 }
  );
  if (r.status !== 0) return { error: `build find failed: ${(r.stderr || '').trim().split('\n').pop() || `exit ${r.status}`}` };
  let rows;
  try {
    rows = JSON.parse(r.stdout);
  } catch {
    return { error: 'build find: not JSON' };
  }
  if (!Array.isArray(rows)) return { error: 'build find: not an array' };
  const unverifiable = unverifiableNotes(r.stderr);
  for (const note of unverifiable) {
    warn(`[gate] ${project.name} evidence: unverifiable note on ${attestationRef(project)} at ${note.commit}: ${note.reason}; it vetoes reuse until replaced or removed\n`);
  }
  // Epoch decides the row's shape (brit-attest.mjs noteEpoch, the one reader): absent/1 frozen,
  // 2 and 3 envelope (read as is: `sig`/`key`/`scheme` ride on the row; 3 also its signed commit),
  // anything else held. A held note (brit's `held:` line, or a row whose epoch
  // this reader does not implement) is named once and is never a row and never reuse evidence.
  const held = heldNotes(r.stderr);
  // An epoch-3 note that verifies but was signed for another commit (brit 0.3.16's
  // `misplaced-attestation:` line, or a row whose signed commit is not its own): a miss, named once
  // loudly, never a row, never a veto (signedFor in brit-attest.mjs says why).
  const misplaced = misplacedNotes(r.stderr);
  const admitted = [];
  for (const row of rows) {
    const read = noteEpoch(row?.attestation);
    const signed = read.held ? null : signedFor(row?.attestation, row?.commit);
    if (read.held) held.push({ commit: row?.commit ?? '', reason: read.held });
    else if (signed) misplaced.push({ commit: row.commit, signed });
    else admitted.push(row);
  }
  // Named once per gate process for each note, however many times this closure is read.
  for (const note of misplaced) {
    const said = `${attestationRef(project)}\0${note.commit}`;
    if (misplacedSaid.has(said)) continue;
    misplacedSaid.add(said);
    warn(`[gate] ${project.name} evidence: ${misplacedLine(attestationRef(project), note)}\n`);
  }
  for (const note of held) {
    warn(`[gate] ${project.name} evidence: held note on ${attestationRef(project)} at ${note.commit}: ${note.reason}; this reader does not admit it\n`);
  }
  const heldAt = new Set(held.map(note => note.commit));
  return { rows: admitted.filter(row => !heldAt.has(row?.commit)), unverifiable, held, misplaced };
}

export function ageOf(iso, now = Date.now()) {
  const then = Date.parse(iso);
  if (Number.isNaN(then)) return 'age unknown';
  const s = Math.max(0, Math.round((now - then) / 1000));
  if (s < 90) return `${s}s ago`;
  if (s < 5400) return `${Math.round(s / 60)}m ago`;
  if (s < 172_800) return `${Math.round(s / 3600)}h ago`;
  return `${Math.round(s / 86_400)}d ago`;
}

// Resolve the recipe that the named project actually ran at this revision. The
// carrier supplies only the public project name; only committed manifests supply paths.
function projectAt(root, commit, name, spawn) {
  const projects = manifestsAt(root, commit, spawn, new Map()).flatMap(({ path, content }) => {
    if (!Object.hasOwn(content?.gate?.projects || {}, name)) return [];
    const config = content.gate.projects[name];
    if (!config || typeof config.dir !== 'string' || !/^[\w.][\w./-]*$/.test(config.dir) ||
        config.dir.split('/').includes('..')) return [null];
    const steps = gateTriggerSteps(config, content);
    if (steps.some(step => !Object.hasOwn(content.steps || {}, step))) return [null];
    return [{ ...config, name, manifestPath: path, pipeline: content.pipeline, steps }];
  });
  return projects.length === 1 ? projects[0] : null;
}

/**
 * What of the manifests decides which gates run and on what, for one revision: every gate project
 * entry (by manifest), and every step definition a gate project triggers on (gateTriggerSteps, the
 * registry's own rule) together with the steps those name in `depends`, one hop, as the graph walker
 * propagates staleness. A step a gated step depends on but that no manifest defines is recorded as
 * null, so renaming or removing it (or its pipeline) changes the view.
 */
function gateGovernanceView(manifests) {
  const stepIndex = new Map();
  for (const { path, content } of manifests) {
    for (const [name, def] of Object.entries(content?.steps || {})) {
      stepIndex.set(resolveStep(name, content.pipeline), { manifest: path, def });
    }
  }
  const projects = {};
  const steps = {};
  const want = key => { if (!Object.hasOwn(steps, key)) steps[key] = stepIndex.get(key) ?? null; };
  for (const { path, content } of manifests) {
    const gate = content?.gate?.projects;
    if (!gate || typeof gate !== 'object') continue;
    projects[path] = { pipeline: content.pipeline ?? null, projects: gate };
    for (const config of Object.values(gate)) {
      if (!config || typeof config !== 'object') continue;
      const trigger = content.steps ? gateTriggerSteps(config, content) : (config.steps || []);
      for (const name of Array.isArray(trigger) ? trigger : []) {
        const key = resolveStep(String(name), content.pipeline);
        want(key);
        const depends = stepIndex.get(key)?.def?.depends;
        for (const dep of Array.isArray(depends) ? depends : []) want(resolveStep(String(dep), content.pipeline));
      }
    }
  }
  return { projects, steps };
}

/**
 * Whether the manifests change what any gate runs or is selected by, base against HEAD: a gate
 * project entry added, removed or edited, or a step a gate project triggers on or depends on (one
 * hop) edited, narrowed, renamed or removed. The rest of a manifest is not governance. Fail closed.
 */
function manifestsGovernanceChange(root, base, head, spawn) {
  const cache = new Map();
  let a, b;
  try {
    a = gateGovernanceView(manifestsAt(root, base, spawn, cache));
    b = gateGovernanceView(manifestsAt(root, head, spawn, cache));
  } catch (error) {
    return { changed: true, why: `build-manifest ${error.message}`, paths: [] };
  }
  const same = (x, y) => JSON.stringify(sortedObject(x ?? null)) === JSON.stringify(sortedObject(y ?? null));
  for (const path of [...new Set([...Object.keys(a.projects), ...Object.keys(b.projects)])].sort()) {
    if (!same(a.projects[path], b.projects[path])) {
      const named = `build-manifest gate.projects ${path}`;
      return { changed: true, why: `governance-class change: ${named}`, paths: [named] };
    }
  }
  for (const key of [...new Set([...Object.keys(a.steps), ...Object.keys(b.steps)])].sort()) {
    if (!same(a.steps[key], b.steps[key])) {
      const named = `build-manifest step ${key}`;
      return { changed: true, why: `governance-class change: ${named}`, paths: [named] };
    }
  }
  return { changed: false };
}

// One answer per (root, HEAD, ranges) for the life of the process: the reuse decision asks once
// per project with a sibling green, and a manifest-touching push otherwise repeats ~54 git reads each.
// Keyed on the resolved commits, so a moved HEAD or base is a new question. Fail-closed answers are
// not kept (a later ask may read what this one could not).
const governanceAnswers = new Map();

/** Forget remembered governance answers (tests). */
export function clearSiblingGovernanceCache() {
  governanceAnswers.clear();
}

/**
 * Whether this checkout can show a commit as something else: a replace ref, or a graft. Such a view
 * could hide a change from the reads here and from the per-process recipe caches filled before them,
 * so no sibling verdict stands in while one exists.
 */
export function rewrittenHistory(root, spawn) {
  if (process.env.GIT_GRAFT_FILE || process.env.GIT_REPLACE_REF_BASE) return true;
  const replaced = gitRead(root, ['for-each-ref', '--count=1', 'refs/replace/'], spawn);
  const grafts = gitRead(root, ['rev-parse', '--git-path', 'info/grafts'], spawn)?.trim();
  return replaced === null || replaced.trim() !== '' || !grafts || existsSync(resolve(root, grafts));
}

const PUSHED_REF = /^(\S+) ([a-f0-9]{40}(?:[a-f0-9]{24})?) ([a-f0-9]{40}(?:[a-f0-9]{24})?)$/;

/**
 * Every range this push must keep free of governance changes, as `{ ranges }` or `{ why }`.
 * HEAD against the integration branch always counts. Under pre-push, GATE_PUSH_REFS adds each
 * pushed branch against the destination the remote reported, whatever `origin/dev` says here; a new
 * branch has no destination and is held to the integration branch. The hook may rebase HEAD after
 * the list was made, so a pushed commit is read as itself and never assumed to be HEAD.
 */
export function governanceRanges(root, head, refs, spawn) {
  const integration = commit => gitRead(root, ['merge-base', commit, 'origin/dev'], spawn)?.trim() ||
    gitRead(root, ['merge-base', commit, 'dev'], spawn)?.trim();
  const ranges = new Map();
  const add = (base, commit) => ranges.set(`${base} ${commit}`, { base, head: commit });
  const base = integration(head);
  if (!base) return { why: 'integration merge base unavailable' };
  add(base, head);
  for (const line of String(refs ?? '').split('\n').filter(Boolean)) {
    const [, ref, pushed, tip] = PUSHED_REF.exec(line) ?? [];
    if (!ref) return { why: 'pushed ref list unreadable' };
    if (!ref.startsWith('refs/heads/')) continue;
    const created = /^0+$/.test(tip);
    if (created && /^refs\/heads\/(?:dev|main)$/.test(ref)) return { why: `${ref} has no destination to compare` };
    const against = created ? integration(pushed)
      : gitRead(root, ['merge-base', tip, pushed], spawn)?.trim();
    // No fetch here: a destination this checkout does not hold is a refusal, and the gate runs.
    if (!against) return { why: `push destination of ${ref} unavailable` };
    add(against, pushed);
  }
  return { ranges: [...ranges.values()] };
}

/** Whether this push, or HEAD outside one, changes sibling-reuse governance. Fail closed. */
export function siblingGovernanceChange({ root, env = process.env, spawn = spawnSync, project = null, projectName = null,
  pushRefs = env.GATE_PUSH_REFS }) {
  // HEAD is named once, as a commit, and that commit is what every read below uses. The symbolic
  // name would let a per-process cache (gate-recipe-key's memoRead keys its reads on the literal
  // revision) answer for a HEAD that has since moved.
  const head = gitRead(root, ['rev-parse', '--verify', 'HEAD^{commit}'], spawn)?.trim();
  if (!head) return { changed: true, why: 'HEAD unresolvable' };
  const { ranges, why } = governanceRanges(root, head, pushRefs, spawn);
  if (!ranges) return { changed: true, why };
  const key = JSON.stringify([resolve(root), head, ranges, projectName || project?.name, project?.dir, project?.run?.kind, project?.run?.recipe]);
  if (governanceAnswers.has(key)) return governanceAnswers.get(key);
  if (projectName) {
    try {
      project = projectAt(root, head, projectName, spawn);
      if (!project) return { changed: true, why: 'candidate gate project absent or ambiguous', paths: [] };
    } catch (error) {
      return { changed: true, why: `candidate gate project unreadable: ${error.message}`, paths: [] };
    }
  }
  let answer;
  for (const range of ranges) {
    answer = governanceChangeAt({ root, ...range, env, spawn, project });
    if (answer.changed) break;
  }
  if (!answer.changed && rewrittenHistory(root, spawn)) {
    return { changed: true, why: 'this checkout replaces or grafts commits', paths: [] };
  }
  if (!answer.changed || answer.paths?.length) governanceAnswers.set(key, answer);
  return answer;
}

function recipeGovernanceChange(root, base, head, recipe, options) {
  const named = `${options.file} recipe ${recipe}`;
  const before = recipeClosureAt(root, base, recipe, options);
  if (!before.digest) {
    return { changed: true, why: `${named} closure unavailable at ${base.slice(0, 9)}: ${before.why}`, paths: [] };
  }
  const after = recipeClosureAt(root, head, recipe, options);
  if (!after.digest) {
    return { changed: true, why: `${named} closure unavailable at HEAD: ${after.why}`, paths: [] };
  }
  return before.digest === after.digest ? null : { changed: true, why: `governance-class change: ${named}`, paths: [named] };
}

export function governanceChangeAt({ root, base, head, env, spawn, project,
  inventoryAt = (commit, options) => gateMachineryInventoryAt(root, commit, project.run.recipe, options) }) {
  const diff = gitRead(root, ['diff', '--raw', '--no-abbrev', '--no-renames', '--ignore-submodules=none', '-z', base, head], spawn);
  const modes = diff === null ? null : rawModes(diff);
  if (!modes) return { changed: true, why: 'governance diff unavailable' };
  const changedNames = Object.keys(modes);
  const paths = changedNames.filter(isSiblingGovernancePath);
  if (paths.length > 0) {
    return { changed: true, why: `governance-class change: ${paths[0]}`, paths };
  }
  const pinMoved = Object.values(modes).some(pair => pair.includes('160000'));
  if (pinMoved || changedNames.some(isManifestPath)) {
    const manifests = manifestsGovernanceChange(root, base, head, spawn);
    if (manifests.changed) return manifests;
  }
  // Preserve the ordinary sibling decision for the existing gate. This check can
  // establish a change from a partial inventory; it never attests an execution root.
  if (project?.run?.recipe && changedNames.length && ['root-just', 'just'].includes(project.run.kind)) {
    const file = project.run.kind === 'just' ? join(project.dir, 'justfile') : 'justfile';
    const options = { env, spawn, file };
    if (modes[file]) {
      if (!modes[file].every(mode => mode === '100644' || mode === '100755')) {
        return { changed: true, why: `project justfile missing or not a regular file: ${file}`, paths: [] };
      }
      const change = recipeGovernanceChange(root, base, head, project.run.recipe, options);
      if (change) return change;
    }
    const snapshots = [base, head].map(commit => inventoryAt(commit, { ...options, project }));
    const named = new Set(snapshots.flatMap(read => read.paths));
    // The comparisons above own the semantics of manifests, module pins and
    // recipe files. Their unrelated bytes can change independently of this gate.
    const reached = changedNames.filter(path => named.has(path) && path !== file && path !== 'justfile' &&
      !isManifestPath(path) && !modes[path].includes('160000'));
    if (reached.length) return { changed: true, why: `gate recipe program changed: ${reached[0]}`, paths: reached };
  }
  if (!changedNames.includes('justfile')) return { changed: false, paths: [] };

  const beforeNames = recipeNamesAt(root, base, { env, spawn });
  if (beforeNames.why) {
    return { changed: true, why: `justfile recipes unavailable at ${base.slice(0, 9)}: ${beforeNames.why}`, paths: [] };
  }
  const afterNames = recipeNamesAt(root, head, { env, spawn });
  if (afterNames.why) {
    return { changed: true, why: `justfile recipes unavailable at HEAD: ${afterNames.why}`, paths: [] };
  }
  const before = new Set(beforeNames.names);
  const after = new Set(afterNames.names);
  const gateRecipes = [...new Set([...before, ...after])]
    .filter(name => name === 'gate' || name.startsWith('_gate-'))
    .sort();
  for (const recipe of gateRecipes) {
    const named = `justfile recipe ${recipe}`;
    if (!before.has(recipe) || !after.has(recipe)) {
      return { changed: true, why: `governance-class change: ${named}`, paths: [named] };
    }
    const change = recipeGovernanceChange(root, base, head, recipe, { env, spawn, file: 'justfile' });
    if (change) return change;
  }
  return { changed: false, paths: [] };
}

/**
 * The committed half of a carried run's execution-root start check (X2). E is a commit the carrier
 * pinned, never a working tree. The candidate must not change governance against its own merge base
 * with E (matching a newer E cannot excuse its own machinery edits) nor against E itself, and both
 * commits need complete machinery inventories with the same digest and the same lookup resolution.
 * The answer is what each checkout must hold on disk: E's committed machinery rows for both, and
 * each commit's own lookup reads (they are candidate data, so only their resolution must match E).
 * Any unreadable or unresolved read answers `ok: false`; it never establishes a match.
 */
export function execRootExpectation({ root, execRoot, commit, project: name, env = process.env, spawn = spawnSync }) {
  const fullId = /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/;
  const refuse = (why, paths = []) => ({ ok: false, why, paths });
  if (!fullId.test(execRoot || '') || !fullId.test(commit || '')) return refuse('execution root and candidate must name full commit IDs');
  if (name === 'orchestrator-tree' && execRoot !== commit) return refuse('tree fixtures require the execution root commit');
  for (const id of new Set([execRoot, commit])) {
    if (gitRead(root, ['cat-file', '-t', id], spawn)?.trim() !== 'commit') return refuse('execution root or candidate commit unavailable');
  }
  const mergeBase = gitRead(root, ['merge-base', commit, execRoot], spawn)?.trim();
  if (!mergeBase || !fullId.test(mergeBase)) return refuse('candidate has no readable merge base with the execution root');
  let project;
  try {
    project = projectAt(root, execRoot, name, spawn);
  } catch (error) {
    return refuse(`gate project unreadable at the execution root: ${error.message}`);
  }
  if (!project?.run?.recipe || !['root-just', 'just'].includes(project.run.kind) ||
      !/^[A-Za-z_][A-Za-z0-9_-]*$/.test(project.run.recipe)) {
    return refuse('no unique supported gate recipe at the execution root');
  }
  for (const against of new Set([mergeBase, execRoot])) {
    const change = governanceChangeAt({ root, base: against, head: commit, env, spawn, project });
    if (change.changed) return refuse(change.why || 'governance change', change.paths || []);
  }
  const file = project.run.kind === 'just' ? join(project.dir, 'justfile') : 'justfile';
  const [atE, atC] = [execRoot, commit].map(id =>
    gateMachineryInventoryAt(root, id, project.run.recipe, { file, project, env, spawn, fresh: true }));
  for (const inventory of [atE, atC]) {
    if (!inventory.digest || !inventory.lookupInventory) {
      return refuse(`execution-root coverage incomplete: ${inventory.unresolved[0] || inventory.unavailable || file}`);
    }
  }
  if (atE.digest !== atC.digest) return refuse('covered machinery differs from the execution root');
  const resolution = inventory => JSON.stringify(inventory.lookupInventory.targets.map(({ path, mode, lookup }) => [path, mode, lookup]));
  if (resolution(atE) !== resolution(atC)) return refuse('lookup resolution differs from the execution root');
  const { node, python, ark, cargo } = atE.bootstrap.lookup || {};
  const names = value => Array.isArray(value) && value.every(name => typeof name === 'string' && name);
  if (!node?.store || !Array.isArray(node.packages) || !Array.isArray(python?.roots) || !ark?.familyOverride ||
      !names(cargo?.configNames) || !names(cargo?.toolchainNames) || !names(cargo?.audited) ||
      !names(atE.cargoCwds) || JSON.stringify(atE.cargoCwds) !== JSON.stringify(atC.cargoCwds)) {
    return refuse('execution-root lookup declaration unreadable');
  }
  const lookups = {
    node: { store: node.store, packages: node.packages.map(({ name: pkg, version, link, target, entry, shadowPaths }) =>
      ({ name: pkg, version, link, target, entry, shadowPaths })) },
    python: { roots: python.roots.map(({ path }) => path), audited: Object.values(python.auditedModules).flat().sort(),
      helpers: [...python.auditedModules._lib].sort() },
    ark: { root: ark.root, familyOverride: ark.familyOverride },
    // H6: each directory cargo or rustup runs in, checked from there up to the checkout root on
    // disk (only the audited configuration may exist), and the device's configuration above the
    // checkout and in CARGO_HOME digested at both ends of the run, never compared with E.
    cargo: { cwds: [...atE.cargoCwds], configNames: [...cargo.configNames], toolchainNames: [...cargo.toolchainNames],
      audited: [...cargo.audited] },
  };
  // The gate's `just` reads its recipe file live from the checkout, and the registry walk reads every
  // build-manifest.json it finds on disk: both are held to each checkout's own commit on disk.
  // W5: the carried launch is `just gate <project>` in each checkout, so the root justfile is read
  // for a just-kind project as well; it is held to each checkout's own commit like the project's.
  const launch = new Map();
  if (project.run.kind === 'just') {
    for (const id of new Set([execRoot, commit])) {
      const row = /^(\d{6}) (\w+) ([0-9a-f]+)\tjustfile\0?$/.exec(
        gitRead(root, ['ls-tree', '-z', '--full-tree', id, '--', 'justfile'], spawn) || '');
      if (!row || row[2] !== 'blob' || !['100644', '100755'].includes(row[1])) {
        return refuse('gate launch recipe file missing or not a regular file: justfile');
      }
      launch.set(id, { path: 'justfile', mode: row[1], oid: row[3], lookup: 'gate launch recipe file' });
    }
  }
  const recipeFiles = (inventory, id) => [...(inventory.lookupInventory.recipeFiles || []),
    ...(launch.has(id) ? [launch.get(id)] : [])];
  const described = inventory => (inventory.lookupInventory.recipeFiles || []).length > 0;
  if (!described(atE) || !described(atC)) return refuse('gate recipe file undescribed');
  const manifests = new Map();
  for (const id of new Set([execRoot, commit])) {
    const listed = committedManifestsAt(root, id, spawn);
    if (!listed) return refuse('committed build manifests unreadable');
    manifests.set(id, listed);
  }
  const expect = (inventory, id) => ({ rows: atE.inputs, selectors: inventory.lookupInventory.selectors,
    targets: inventory.lookupInventory.targets, listings: inventory.lookupInventory.listings, lookups,
    recipeFiles: recipeFiles(inventory, id), manifests: manifests.get(id), manifestSkips: [...MANIFEST_WALK_SKIPS] });
  return { ok: true, execRoot, commit, mergeBase, trusted: expect(atE, execRoot), candidate: expect(atC, commit) };
}

// manifest-utils.mjs discoverManifests: the directory names its walk never enters. A checkout's
// manifests on disk must be exactly the regular committed ones outside these directories.
const MANIFEST_WALK_SKIPS = Object.freeze(['.claude', '.git', '.superpowers', '.worktrees', 'local-dev', 'node_modules']);

/** The regular `build-manifest.json` blobs committed at `commit` that the registry walk would read
 * from a checkout of it (module pins are not checked out in a carry worktree), or null. */
function committedManifestsAt(root, commit, spawn) {
  const listing = gitRead(root, ['ls-tree', '-r', '-z', '--full-tree', commit], spawn);
  if (listing === null) return null;
  const found = [];
  for (const row of listing.split('\0')) {
    const match = /^(\d{6}) (\w+) ([0-9a-f]+)\t([\s\S]+)$/.exec(row);
    if (!match || !isManifestPath(match[4])) continue;
    const [, mode, type, oid, path] = match;
    if (path.split('/').slice(0, -1).some(part => MANIFEST_WALK_SKIPS.includes(part))) continue;
    if (type !== 'blob' || !['100644', '100755'].includes(mode)) continue;
    found.push({ path, mode, oid });
  }
  return found.sort((a, b) => a.path < b.path ? -1 : a.path > b.path ? 1 : 0);
}

// The manifest registry is independently read at its immutable pins above. Row 141,
// the governance fence and this strict comparison use the same machinery inventory.
function execRootInventory(root, commit, project, env, run) {
  const file = project.run.kind === 'just' ? join(project.dir, 'justfile') : 'justfile';
  const inventory = gateMachineryInventoryAt(root, commit, project.run.recipe, { file, project, env, run, fresh: true });
  if (!inventory.digest) {
    throw new Error(`execution-root coverage incomplete: ${inventory.unresolved[0] || inventory.unavailable || file}`);
  }
  return inventory.digest;
}

/** Independently compare the record's E with its verdict commit, using only local Git
 * objects and the lander's machinery readers. The ordinary sibling fence may decide
 * no known file changed from a partial inventory; execution-root equality cannot.
 */
export function execRootRefusal({ root, base, head, project: name, spawn = spawnSync, deadline }) {
  const fullId = /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/;
  if (!fullId.test(base) || !fullId.test(head)) return 'execution root and verdict must name full commit IDs';
  // These fixtures inspect history. Equal tree IDs cannot prove equal parents.
  if (name === 'orchestrator-tree' && base !== head) return 'tree fixtures require the execution root commit';
  const env = { ...gitEnv(), GIT_NO_REPLACE_OBJECTS: '1', GIT_GRAFT_FILE: '/dev/null',
    GIT_NO_LAZY_FETCH: '1', GIT_ALLOW_PROTOCOL: '' };
  // A read cut by the admission budget (gate-grant.mjs CARRY_ADMIT_TIMEOUT_MS) can be swallowed as
  // an unreadable answer on the way out; once one is, the check says it timed out and never admits.
  let timedOut = false;
  const run = (bin, args, opts) => {
    const left = Math.floor(deadline - performance.now());
    if (left <= 0) {
      timedOut = true;
      throw new Error('execution-root check timed out');
    }
    const r = spawn(bin, args, { ...opts, env, timeout: Math.min(left, opts?.timeout || left), killSignal: 'SIGKILL' });
    if (r?.error?.code === 'ETIMEDOUT') timedOut = true;
    return r;
  };
  const answer = execRootAnswer({ root, base, head, name, env, run, fullId });
  return timedOut ? 'execution-root check unavailable: execution-root check timed out' : answer;
}

function execRootAnswer({ root, base, head, name, env, run, fullId }) {
  try {
    for (const commit of new Set([base, head])) {
      if (gitRead(root, ['cat-file', '-t', commit], run)?.trim() !== 'commit') return 'execution root or verdict commit unavailable';
    }
    const dev = gitRead(root, ['rev-parse', '--verify', 'refs/remotes/origin/dev^{commit}'], run)?.trim();
    if (!dev || !fullId.test(dev) || gitRead(root, ['merge-base', '--is-ancestor', base, dev], run) === null) {
      return 'execution root is outside or unreadable in the lander’s origin/dev history';
    }
    const mergeBase = gitRead(root, ['merge-base', dev, head], run)?.trim();
    if (!mergeBase || !fullId.test(mergeBase)) return 'verdict has no readable merge base with origin/dev';

    const project = projectAt(root, base, name, run);
    if (!project?.run?.recipe || !['root-just', 'just'].includes(project.run.kind) ||
        !/^[A-Za-z_][A-Za-z0-9_-]*$/.test(project.run.recipe)) {
      return 'no unique supported gate recipe at the execution root';
    }
    // Matching a later E cannot excuse machinery changes on the verdict's own branch.
    // Own carried evidence arrives here without the ordinary sibling merge-base fence.
    for (const against of new Set([mergeBase, base])) {
      const change = governanceChangeAt({ root, base: against, head, project, spawn: run, env });
      if (change.changed) return change.why;
    }
    const tree = gitRead(root, ['rev-parse', '--verify', `${base}^{tree}`], run)?.trim();
    const other = gitRead(root, ['rev-parse', '--verify', `${head}^{tree}`], run)?.trim();
    if (!tree || !other) return 'execution-root or verdict tree unavailable';
    const inventory = execRootInventory(root, base, project, env, run);
    if (tree !== other && inventory !== execRootInventory(root, head, project, env, run)) return 'covered machinery differs from the execution root';
    return EXEC_ROOT_MATCH;
  } catch (error) {
    return `execution-root check unavailable: ${String(error.message).split('\n')[0]}`;
  }
}

/** execRootRefusal's one admitting answer (X2b): E is in the lander's own origin/dev history and
 * the verdict commit's covered machinery equals E's, read with the lander's own code. Every other
 * answer is a refusal's reason. */
export const EXEC_ROOT_MATCH = 'committed machinery matches the execution root';

/**
 * The checkout whose flow store this device's peer daemon crosses: the main worktree of the git
 * common dir. A gate runs in whichever linked worktree pushed, but that worktree's own
 * `.eprfs/status/flows.jsonl` is never served or folded into, so a verdict written there never
 * reaches a sibling and a sibling's verdict is never read there (G1, landing 37). A submodule
 * (common dir under `.git/modules/`), a bare repository or an unreadable answer keeps `root`.
 */
export function deviceRoot(root, spawn = spawnSync) {
  const common = gitRead(root, ['rev-parse', '--path-format=absolute', '--git-common-dir'], spawn)?.trim();
  if (!common || !isAbsolute(common) || basename(common) !== '.git') return root;
  return dirname(common);
}

/**
 * How much of one `epr peer verdicts` answer is read. A row is about 2 KB, so an honest answer stays
 * far below it, where node's default of 1 MiB is near. It is no cure: a larger limit is only a limit
 * further away. The cure is that an answer past it refuses reuse (siblingAnswerRefusal).
 */
export const SIBLING_READ_MAX_BUFFER = 64 * 1024 * 1024;
const DEFAULT_SIBLING_READ_TIMEOUT_MS = 5_000;
const MAX_SIBLING_READ_RETRY_TIMEOUT_MS = 30_000;

function siblingReadTimeout(env) {
  const configured = Number(env.GATE_SIBLING_READ_TIMEOUT_MS);
  return Number.isFinite(configured) && configured > 0
    ? Math.round(configured)
    : DEFAULT_SIBLING_READ_TIMEOUT_MS;
}

function seconds(timeoutMs) {
  return `${timeoutMs / 1_000} s`;
}

function shortLine(value, fallback) {
  const line = String(value ?? '').trim().split(/\r?\n/, 1)[0].trim() || fallback;
  return line.length > 240 ? `${line.slice(0, 237)}...` : line;
}

function siblingReadFailure(kind, detail) {
  return { candidates: [], error: { kind, detail }, why: `sibling read failed: ${detail}` };
}

function readSiblingVerdicts(project, key, { device, env, spawn, timeout }) {
  try {
    // A device read: sibling verdicts are read by the device's head epr, not the session's pin.
    const r = spawn(deviceEpr({ env }), [
      'peer', 'verdicts', '--project', project.name, '--closure', key, '--json', '--root', device,
    ], { cwd: device, encoding: 'utf8', timeout, maxBuffer: SIBLING_READ_MAX_BUFFER });
    // Only spawnSync's own timeout is a timeout. A signal kill without it (an OOM kill, a segfault)
    // is an exit: retrying it would mislabel the failure and spend the longer bound for nothing.
    if (r?.error?.code === 'ETIMEDOUT') {
      return siblingReadFailure('timeout', `timeout after ${seconds(timeout)}`);
    }
    if (!r || typeof r !== 'object') return siblingReadFailure('spawn', 'spawn returned no result');
    // The child ran and answered with more than was read: an answer cut short, not a failed spawn.
    if (r.error?.code === 'ENOBUFS') {
      return siblingReadFailure('overflow', `the answer is over ${SIBLING_READ_MAX_BUFFER / (1024 * 1024)} MiB`);
    }
    if (r.error) return siblingReadFailure('spawn', shortLine(r.error.message ?? r.error.code ?? r.error, 'spawn error'));
    if (r.status === null && r.signal) return siblingReadFailure('exit', `killed by ${r.signal}`);
    if (r.status !== 0) {
      const code = r.status ?? 'unknown';
      const stderr = shortLine(r.stderr, '');
      return siblingReadFailure('exit', `exit ${code}${stderr ? `: ${stderr}` : ''}`);
    }
    let rows;
    try {
      rows = JSON.parse(r.stdout);
    } catch (error) {
      return siblingReadFailure('parse', shortLine(error?.message, 'invalid JSON'));
    }
    if (!Array.isArray(rows)) return siblingReadFailure('parse', 'not an array');
    return { candidates: rows.map(row => ({ source: 'sibling', ...row })) };
  } catch (error) {
    return siblingReadFailure('spawn', shortLine(error?.message ?? error, 'spawn error'));
  }
}

/**
 * Why a sibling read refuses this workspace's own green too, or null. The reader answered and the
 * answer was lost (too long, not JSON, not an array), so it may have held a red that vetoes the
 * reuse. A sibling that could not be asked at all (a timeout, no epr, a nonzero exit) is a miss.
 */
export function siblingAnswerRefusal(read) {
  if (!['overflow', 'parse'].includes(read?.error?.kind)) return null;
  return `sibling verdicts unreadable (${read.error.detail}), so a sibling red could be hidden`;
}

/**
 * Admitted sibling verdict rows from the native device-channel read. Any failure is a miss for a
 * sibling's green; siblingAnswerRefusal says which ones refuse the own green as well.
 */
export function siblingVerdicts(project, key, { root, env = process.env, spawn = spawnSync }) {
  const device = deviceRoot(root, spawn);
  const timeout = siblingReadTimeout(env);
  const options = { device, env, spawn };
  const first = readSiblingVerdicts(project, key, { ...options, timeout });
  if (first.error?.kind !== 'timeout') return first;

  const retryTimeout = Math.min(timeout * 4, MAX_SIBLING_READ_RETRY_TIMEOUT_MS);
  const retry = readSiblingVerdicts(project, key, { ...options, timeout: retryTimeout });
  if (!retry.error) {
    return { ...retry, retried: true, firstAttempt: first.why };
  }
  if (retry.error.kind === 'timeout') {
    const detail = `timeout after ${seconds(retryTimeout)} (first attempt timed out after ${seconds(timeout)})`;
    return {
      candidates: [],
      error: { kind: 'timeout', detail },
      why: `sibling read failed: timeout after ${seconds(timeout)}; retry timed out after ${seconds(retryTimeout)}`,
    };
  }
  return {
    ...retry,
    why: `${first.why}; retry ${retry.why.replace(/^sibling read failed: /, '')}`,
  };
}

/**
 * Whether a row's attested output id parses as a CID (version 1: varint codec, varint multihash
 * code, varint length and exactly that many digest bytes; or a 34-byte version 0 sha2-256), the
 * parse ark performed before accepting a local derivation (elohim/ark/cli/src/brit_index.rs
 * record_of).
 */
export function attestedOutputParses(row) {
  const bytes = row?.attestation?.outputCid;
  if (!Array.isArray(bytes) || !bytes.every(b => Number.isInteger(b) && b >= 0 && b <= 255)) return false;
  if (bytes.length === 34 && bytes[0] === 0x12 && bytes[1] === 0x20) return true;
  let at = 0;
  const varint = () => {
    let value = 0;
    for (let shift = 0; shift < 63 && at < bytes.length; shift += 7) {
      const byte = bytes[at++];
      value += (byte & 0x7f) * 2 ** shift;
      if (byte < 0x80) return value;
    }
    return null;
  };
  if (varint() !== 1) return false;
  if (varint() === null || varint() === null) return false;
  const length = varint();
  return length !== null && length > 0 && bytes.length - at === length;
}

/** A sibling row that makes a typed claim: `epr peer verdicts` verified it or refused it by name. */
export function typedCandidate(candidate) {
  return candidate?.derivation != null || candidate?.derivationRefused != null;
}

/**
 * The cause when the native reader held a typed row's derivation instead of judging it, else null.
 * `epr peer verdicts` holds a note whose epoch or signature scheme it does not know, and prints the
 * row with `derivationRefused` starting `held: ` (elohim/eprfs/epr-cli/src/peer/verdict_derivation.rs,
 * `verify`). Ruling D7 of the native-dev-plane design (2026-11-04, section 7) says of an unknown
 * epoch: "treat it as absent for every decision". So a held row is never a hit, never read as a
 * legacy row, and never a refusal that ends the sibling search.
 */
export function heldDerivation(candidate) {
  const cause = candidate?.derivationRefused;
  return typeof cause === 'string' && cause.startsWith('held: ') ? cause.slice('held: '.length) : null;
}

/**
 * Whether a typed sibling row stands in as a Computed verdict for THIS gate (station F1r, consumer
 * half). `epr peer verdicts` has already checked what the record proves by itself (the signed
 * note, its signer, the output tree made from the exact result bytes); this binds it to the gate:
 * the signed key is the method and projected input this device's own Task would be keyed on
 * (`expected`, from gate-task.mjs prepareTask; `{ why }` when it has none), and the signed result
 * is the full keyed pass on the commit the row names, the reading gate_produce.rs made before it
 * wrote the record. Returns `{ ok: true }` or `{ ok: false, why }`; a row that is not bound is a
 * miss for that row and is never read again as an unsigned success.
 */
export function computedBinding(candidate, expected) {
  if (candidate?.derivationRefused != null) return { ok: false, why: `derivation refused: ${candidate.derivationRefused}` };
  const derivation = candidate?.derivation;
  if (!derivation || typeof derivation !== 'object') return { ok: false, why: 'no derivation on the row' };
  if (derivation.basis !== 'computed') return { ok: false, why: `basis ${derivation.basis} is not computed` };
  if (derivation.deterministic !== true) return { ok: false, why: 'the record is not deterministic' };
  if (derivation.inputForm !== 'projected') return { ok: false, why: `input form ${derivation.inputForm} is not projected` };
  if (derivation.signerBinding !== 'device-key' && derivation.signerBinding !== 'channel-claim') {
    return { ok: false, why: `signer binding ${derivation.signerBinding} is not one this reader knows` };
  }
  const result = derivation.result;
  if (!result || typeof result !== 'object' || result.v !== 1 || result.verdict !== 'pass'
    || result.full !== true || result.bytes !== 'key' || result.commit !== candidate.commit) {
    return { ok: false, why: 'the signed result is not a full keyed pass on the row\'s commit' };
  }
  // The native peer reader reconstructs the corpus key from the signed execution
  // context. Compare its method driver and closure to the local checkout independently.
  if (result.project === 'eprfs-live-corpus' || expected?.driver) {
    if (derivation.corpusVerified !== 1) return { ok: false, why: 'native reader did not verify the corpus execution' };
    if (result.project !== 'eprfs-live-corpus' || !expected?.driver || result.driver !== expected.driver
      || !expected.closure || result.closure !== expected.closure) {
      return { ok: false, why: 'corpus driver or closure differs' };
    }
    return { ok: true };
  }
  if (!expected || typeof expected.method !== 'string' || typeof expected.input !== 'string') {
    return { ok: false, why: `no local derivation to compare (${expected?.why || 'this gate has no native Task here'})` };
  }
  if (derivation.method !== expected.method) return { ok: false, why: `method differs (sibling ${String(derivation.method).slice(0, 16)}…, here ${expected.method.slice(0, 16)}…)` };
  if (derivation.input !== expected.input) return { ok: false, why: `input differs (sibling ${String(derivation.input).slice(0, 16)}…, here ${expected.input.slice(0, 16)}…)` };
  return { ok: true };
}

/**
 * Whether a typed sibling row is this workspace's own execution: its derivation is signed by the
 * key this workspace signs with (`selfId`, 64 hex; the reader prints the signer as a multikey,
 * `ed01` + that key), or the row names that key as its agent. Such a record can cross back through
 * a sibling's channel, and it proves nothing a sibling did, so it never counts as
 * `independence: sibling`. With no workspace key to compare, the answer is yes: unknown is not
 * independent.
 */
export function ownDerivation(candidate, selfId) {
  if (typeof selfId !== 'string' || selfId === '') return true;
  const self = selfId.toLowerCase();
  const signer = String(candidate?.derivation?.signer ?? '').toLowerCase();
  const key = /^ed01[0-9a-f]{64}$/.test(signer) ? signer.slice(4) : signer;
  if (!/^[0-9a-f]{64}$/.test(key)) return true;
  return key === self || String(candidate?.agentId ?? '').toLowerCase() === self;
}

/**
 * A green older than a red is not a reusable verdict, even if the report shows it.
 *
 * Sibling rows come in two kinds. A legacy row keeps the policy it had. A typed row (a Produce
 * with a signed derivation) is reused only when `bindDerivation(row)` answers `{ ok: true }`, and
 * the decision then says `basis: 'computed'`. A typed row the native reader refused is a miss for
 * the closure with its cause; one it held (`heldDerivation`, D7) is absent, named only when nothing
 * else answers; one that is not bound to this gate is skipped with its cause, and so
 * is one this workspace's own key signed (`ownDerivation`), before any binder is asked. None of
 * them is ever reused as if it were a legacy row.
 */
export function reusableHit(evidence, {
  selfId, enabled, mode, selectorCheck, candidates = [], admitCandidate = () => false, governanceWhy = null,
  bindDerivation = candidate => computedBinding(candidate, null),
}) {
  if (mode !== 'reuse') return { reuse: false, why: 'report-only' };
  if (!enabled) return { reuse: false, why: 'project not enabled for reuse' };
  if (selfId == null) return { reuse: false, why: 'no workspace key' };
  // D5 (steward-space spec :850): a red of any provenance or verification state vetoes. brit
  // cannot say what closure or verdict a note it will not vouch for carried, so one unverifiable
  // note under this step is read as a possible red: the gate runs, and the line names the cure.
  const vetoed = (evidence.unverifiable || [])[0];
  if (vetoed) {
    return { reuse: false, why: `unverifiable note under this step at ${String(vetoed.commit || '').slice(0, 9)}: ${vetoed.reason} (a red of any verification state vetoes; replace or remove the note)` };
  }
  const siblings = candidates.filter(candidate =>
    candidate?.source === 'sibling'
    && candidate.project === evidence.project
    && candidate.closure === evidence.key
    && admitCandidate(candidate));
  // A red from either device for this closure runs the gate, before this workspace's green is
  // accepted. Cross-device clocks are display-only, so verdicts are never time-ordered.
  if (siblings.some(candidate => candidate.success !== true)) {
    return { reuse: false, why: 'sibling verdict is red' };
  }
  const row = [...(evidence.rows || [])].sort(
    (a, b) => Date.parse(b.attestation?.builtAt || 0) - Date.parse(a.attestation?.builtAt || 0)
  )[0];
  // This workspace's own green can sit at another commit of the same closure, with a path that
  // selects this gate changed since. That refuses the own row only: a sibling's green is checked
  // against its own commit below, and may be at this very commit. The own reason is the answer
  // when no sibling verdict stands in, and leads the line when one is looked at and refused.
  let ownWhy = null;
  if (row?.attestation?.success === true && row.attestation.agentId === selfId) {
    if (evidence.dirty !== false) return { reuse: false, why: evidence.dirty === true ? 'declared inputs dirty' : 'working tree state unknown' };
    // Only @3 signs the tested commit. An @1/@2 attachment can be copied
    // without invalidating the signature. Keep the row for history and red
    // vetoes, but never pass that attachment to the path selector. A miss
    // falls through to siblings or the normal gate and its fresh put.
    const signed = noteEpoch(row.attestation).commit;
    if (commitBound('gate:' + evidence.project, row.attestation, row.commit)) {
      const selected = selectorCheck(signed);
      if (selected.ok) return { reuse: true, row };
      ownWhy = selected.message;
    } else {
      ownWhy = 'no signed commit matching this attachment; fresh gate required unless a sibling qualifies';
    }
  }
  const refuse = why => ({ reuse: false, why: ownWhy == null ? why : `${ownWhy}; no sibling verdict stands in (${why})` });

  if (siblings.length === 0) {
    if (ownWhy != null) return { reuse: false, why: ownWhy };
    // `closedBy`: today's fence alone keeps the sibling's green out. Dirt or a red of this workspace would too.
    const alone = evidence.dirty === false && !(evidence.rows || []).some(local => local.attestation?.success === false);
    if (governanceWhy) return { reuse: false, why: governanceWhy, ...(alone ? { closedBy: 'governance' } : {}) };
    if (!row) return { reuse: false, why: 'no attestation for this closure yet' };
    if (row.attestation?.success !== true) return { reuse: false, why: 'newest attestation is red' };
    return { reuse: false, why: `signer ${String(row.attestation.agentId || 'unsigned').slice(0, 12)} is not this workspace` };
  }
  if ((evidence.rows || []).some(local => local.attestation?.success === false)) {
    return refuse('local attestation is red');
  }
  if (evidence.dirty !== false) return { reuse: false, why: evidence.dirty === true ? 'declared inputs dirty' : 'working tree state unknown' };
  // A held row (D7: an unknown note epoch or scheme) is absent for this decision: it neither ends
  // the search as a refusal nor stands as a hit. Its own red success slot was read above, under the
  // ordering rule, because that slot is the verdict record's and not the held note's.
  const refused = siblings.find(candidate => candidate.derivationRefused != null && heldDerivation(candidate) == null);
  if (refused) return refuse(`sibling derivation refused: ${refused.derivationRefused}`);
  let held = null;
  // Sibling rows arrive in store order, not by commit. Each is judged on its own: a typed row
  // must be bound to this gate, and every row must pass the selector for its own commit. A row
  // refused there does not end the search, so a stale row read first cannot hide one at this
  // commit. Typed rows are tried before legacy ones; the first reason of each kind is kept.
  let unbound = null;
  let unselected = null;
  const selections = new Map();
  const selectedAt = commit => {
    if (!selections.has(commit)) selections.set(commit, selectorCheck(commit));
    return selections.get(commit);
  };
  const stands = candidate => {
    const selected = selectedAt(candidate.commit);
    if (selected.ok) return true;
    unselected ||= selected.message;
    return false;
  };
  for (const typed of siblings.filter(typedCandidate)) {
    const heldWhy = heldDerivation(typed);
    if (heldWhy != null) {
      held ||= heldWhy;
      continue;
    }
    let bound;
    if (ownDerivation(typed, selfId)) {
      bound = { ok: false, why: 'the record is signed by this workspace\'s own key or names no signer, so it is not a sibling\'s execution' };
    } else {
      try {
        bound = bindDerivation(typed);
      } catch (error) {
        bound = { ok: false, why: `binding unreadable (${String(error?.message || error)})` };
      }
    }
    if (bound?.ok !== true) {
      unbound ||= bound?.why || 'not bound';
      continue;
    }
    if (stands(typed)) return { reuse: true, row: typed, independence: 'sibling', basis: 'computed' };
  }
  for (const legacy of siblings.filter(row => !typedCandidate(row))) {
    if (stands(legacy)) return { reuse: true, row: legacy, independence: 'sibling' };
  }
  if (unselected != null) return refuse(unselected);
  if (unbound != null) return refuse(`sibling computed verdict not bound to this gate: ${unbound}`);
  return refuse(`sibling derivation held: ${held}; this reader treats it as absent`);
}

/**
 * One line a person can read: the newest green attestation first, else the newest red,
 * each with who signed it and how old it is. A miss is a miss.
 */
export function describeEvidence(rows, now = Date.now()) {
  if (!rows || rows.length === 0) return 'miss';
  const byNewest = [...rows].sort(
    (a, b) => Date.parse(b.attestation?.builtAt || 0) - Date.parse(a.attestation?.builtAt || 0)
  );
  const green = byNewest.find(r => r.attestation?.success === true);
  const pick = green || byNewest[0];
  const a = pick.attestation || {};
  const signer = String(a.agentId || 'unsigned').slice(0, 12);
  const verdict = a.success === true ? 'green' : 'red';
  const more = rows.length > 1 ? `, ${rows.length} attestations` : '';
  return `hit ${verdict} (signer ${signer}, ${ageOf(a.builtAt, now)}, commit ${String(pick.commit || '').slice(0, 9)}${more})`;
}

/**
 * Compute several canonical closure variants from one commit snapshot. Everything except the
 * audited read set is collected once; overlapping read sets share their object fingerprints.
 */
export function gateKeyMaterials(project, {
  env = process.env, root, commit, cargoEnv, spawn = spawnSync, inputs = null,
  variants = [{ name: 'real', variant: {} }], boundedSuite = false,
  britBin = resolveBin('brit', ['BRIT_BIN'], env), clock = defaultClock, shared = {}, suiteCheck = null,
  execution = null, landingIntent = false,
} = {}) {
  const started = clock();
  const timing = {
    totalMs: 0,
    readSetAuditSharedMs: 0,
    readSetAuditMs: Object.fromEntries(variants.map(({ name }) => [name, 0])),
    fingerprintingMs: 0,
    suiteInventoryMs: 0,
    keyCompositionMs: Object.fromEntries(variants.map(({ name }) => [name, 0])),
  };
  const timed = (field, run) => {
    const at = clock();
    const value = run();
    timing[field] += elapsedMs(clock, at);
    return value;
  };
  const finish = entries => {
    timing.totalMs = elapsedMs(clock, started);
    return { results: entries, timing };
  };
  const unavailable = (line, dirty = false) => finish(variants.map(entry => ({
    ...entry, closure: { line, ...(dirty ? { dirty: true } : {}) },
  })));

  if (project.run?.kind === 'attested') return unavailable('unavailable (attested project, no local recipe)');
  // A declared envelope (suite-env.mjs): the key reads the same constructed environment the run gets.
  // gate-runner hands it built (gateChildEnv); any other caller gets it built here by the same function.
  // One that cannot be built keys nothing.
  const declaredEnvelope = envelopeDeclaration(project, root);
  if (declaredEnvelope) {
    if (!env[TREE_ENV_MARKER] && !env[ENVELOPE_REFUSED_ENV]) {
      const built = gateEnvelope(project, env, root);
      env = built.refused ? { [ENVELOPE_REFUSED_ENV]: built.refused } : built.env;
    }
    if (env[ENVELOPE_REFUSED_ENV]) return unavailable(`unavailable (${env[ENVELOPE_REFUSED_ENV]}; nothing is reused or recorded)`);
  }
  if (!britBin) return unavailable('unavailable (brit not on BRIT_BIN/BRIT_BUILD_REF_BIN or PATH)');
  // Only a landing intent can identify a gate with explicit inputs but no
  // build step by its entire tree. Never synthesize a Brit step fingerprint,
  // hide a failed step lookup, or enable a verdict lookup or put for this key.
  const gateOnly = landingIntent && Array.isArray(project.steps) && project.steps.length === 0 &&
    Array.isArray(project.inputs?.sources) && project.inputs.sources.length > 0;
  const common = timed('fingerprintingMs', () => {
    // A carry reads an untrusted candidate checkout. Its native evaluator still needs the
    // candidate's Git objects, but every non-Git child runs from the trusted execution fence.
    // Ordinary gates omit `execution` and retain their historical cwd and environment.
    const nativeRun = execution
      ? (bin, args, options) => spawn(bin, args, bin === 'git'
        ? options
        : { ...options, cwd: execution.cwd, env: execution.env })
      : spawn;
    // The evaluator runs rustc and cargo under the pin, so an absent pin is named before it starts.
    const pin = cargoEnv?.RUSTUP_TOOLCHAIN;
    const native = !usesNativeClosure(project) ? undefined
      : pinMissing(pin, env, nativeRun) ? { miss: `toolchain pin ${pin} is not installed; run: rustup toolchain install ${pin}` }
        : nativeGateState(project, { root, env, run: nativeRun, toolchain: pin, commit });
    if (native?.miss) return { error: `unavailable (${native.miss})`, dirty: true };
    const fp = gateOnly ? { fingerprints: [] }
      : stepFingerprints(project, commit, { britBin, root, spawn, inputs: inputs?.cls ?? LEGACY_ALL });
    if (fp.error) return { error: noKeyLine(fp.error, project, root) };
    const blob = manifestBlob(root, commit, project.manifestPath, spawn);
    if (!blob) return { error: `unavailable (manifest ${project.manifestPath} absent at ${String(commit).slice(0, 9)})` };
    const recipe = recipeAt(project, root, commit, spawn);
    const runner = manifestBlob(root, commit, 'genesis/orchestrator/run-local-gate.sh', spawn);
    const compilerTools = programInputs(project).map(path => ({ path, oid: manifestBlob(root, commit, path, spawn) }));
    const missingProgram = compilerTools.find(row => recipePrograms(project).includes(row.path) && !row.oid);
    if (missingProgram) return { error: `unavailable (program ${missingProgram.path} absent at ${String(commit).slice(0, 9)})` };
    const dirTree = project.dir === '.'
      ? gitRead(root, ['rev-parse', `${commit}^{tree}`], spawn)?.trim() || null
      : projectTree(root, commit, project.dir, spawn);
    for (const [piece, oid] of Object.entries({ recipeFile: recipe.blob, runner, dirTree })) {
      if (!oid) return { error: `unavailable (${piece} absent at ${String(commit).slice(0, 9)})` };
    }
    const steering = steeringFiles(root, commit, project.dir, spawn, shared);
    if (steering.packages) return { error: `unavailable (${steering.packages} is committed; a committed node_modules can replace a program the gate runs)` };
    const declared = gateOnly ? null : stepInputs(project, root, commit, spawn);
    const sources = gateOnly ? project.inputs.sources : declared?.sources ?? null;
    const tree = gitRead(root, ['rev-parse', `${commit}^{tree}`], spawn)?.trim() || null;
    if (!tree) return { error: `unavailable (read tree absent at ${String(commit).slice(0, 9)})` };
    // Finding 6: a gate that declares it reads this device's epr keys its head; a gate whose own
    // scan cannot be read is refused evidence, and no other gate is made head-dependent by it.
    let deviceEpr;
    try {
      deviceEpr = deviceEprRow(project, {
        root, commit, spawn, env: execution?.env ?? env,
        listText: SUITE_READ_LISTS[project.name] ? gitRead(root, ['show', `${commit}:${SUITE_READ_LISTS[project.name]}`], spawn) : null,
      });
    } catch (error) {
      return { error: `unavailable (${String(error?.message || error).split('\n')[0]}; nothing is reused or recorded)` };
    }
    shared.rustc ||= new Map();
    const rustcCacheParts = [resolve(root), project.dir, cargoEnv || {}, env.RUSTUP_TOOLCHAIN || null];
    const rustcCacheKey = JSON.stringify(execution
      ? [...rustcCacheParts, execution.cwd, execution.env]
      : rustcCacheParts);
    if (!shared.rustc.has(rustcCacheKey)) {
      shared.rustc.set(rustcCacheKey, rustcHash(project, root, env, cargoEnv, spawn, execution));
    }
    return {
      nativeKey: native?.key, fp, blob, recipe, runner, compilerTools, dirTree, sources, extra: declared?.extra.filter(path => path !== recipe.path) ?? [], tree, steps: declared?.steps,
      cargoConfig: manifestBlob(root, commit, '.cargo/config.toml', spawn),
      cargoConfigsAbove: steering.configs,
      rustc: shared.rustc.get(rustcCacheKey),
      deviceEpr,
      gitlinks: gitlinksAt(root, commit, sources, spawn),
      packages: (env.GATE_CARGO_PACKAGES || '').trim().split(/\s+/).filter(Boolean).sort(),
    };
  });
  if (common.error) return unavailable(common.error, common.dirty);
  let envelope = null;
  if (declaredEnvelope) {
    try {
      envelope = timed('fingerprintingMs', () => envelopeRow(declaredEnvelope.decl, env, { deviceEprHead: common.deviceEpr?.head?.cid ?? null }));
      if (declaredEnvelope.tsx) {
        envelope.tsx = treeLoaderDigest(root);
        if (env[TREE_TSX_ENV] !== envelope.tsx) throw new Error('tsx package closure changed since the envelope was built');
      }
    } catch (error) {
      return unavailable(`unavailable (a tool or the epr the envelope runs cannot be identified: ${String(error?.message || error).split('\n')[0]}; nothing is reused or recorded)`);
    }
  }

  const audited = readSetsAt(project, root, commit, common.sources, common.extra, common.tree, spawn, variants, clock);
  timing.readSetAuditSharedMs += audited.timing.sharedMs;
  for (const [name, ms] of Object.entries(audited.timing.variantMs)) timing.readSetAuditMs[name] += ms;

  // Deliberately conservative tier for gates whose reads cannot be named: eprfs walks the
  // repository and JS gates read many manifests. A basename read keys every tracked match.
  const readPaths = [...new Set([...audited.sets.values()]
    .flatMap(read => read?.paths ?? [])
    .filter(path => !isReadPattern(path)))];
  const directories = timed('fingerprintingMs', () => readDirectories(root, commit, readPaths, spawn));
  const pathOids = timed('fingerprintingMs', () => blobOids(root, commit, readPaths, spawn));
  const fingerprintedReads = new Map();
  const readsFor = entry => timed('fingerprintingMs', () => {
    const read = audited.sets.get(entry.name);
    const signature = JSON.stringify(read);
    if (fingerprintedReads.has(signature)) return fingerprintedReads.get(signature);
    const readOid = path => {
      if (!pathOids.has(path)) {
        pathOids.set(path, isReadPattern(path)
          ? patternDigest(root, commit, path, spawn)
          : readPathOid(root, commit, path, directories, spawn));
      }
      return pathOids.get(path);
    };
    const named = !gateOnly && read && read.unresolved.length === 0
      ? read.paths.map(path => ({ path, oid: readOid(path) })) : null;
    const reads = named && !named.some(row => isReadPattern(row.path) && row.oid === null)
      ? { scope: 'paths', oids: named }
      : { scope: 'tree', oid: common.tree };
    const scope = reads.scope === 'paths' ? `paths (${read.paths.length} reads)`
      : `tree (${read ? 'unresolved' : 'unknown'} reads)`;
    const result = { read, reads, scope };
    fingerprintedReads.set(signature, result);
    return result;
  });
  const byVariant = new Map(variants.map(entry => [entry.name, readsFor(entry)]));
  const suiteNamed = Boolean(SUITE_READ_LISTS[project.name]);
  for (const { name } of variants) {
    const { read, reads } = byVariant.get(name);
    if (suiteNamed && reads.scope !== 'paths') {
      const cause = read ? 'a declared **/<name> walk could not be listed' : `${SUITE_READ_LISTS[project.name]} is unreadable or not a suite list`;
      return unavailable(`unavailable (the named listing at ${String(commit).slice(0, 9)}: ${cause}; nothing is reused or recorded)`);
    }
  }

  // The suite inventory and package closure do not vary with an audit variant.
  let suite = null;
  if (suiteNamed) {
    try {
      suite = timed('suiteInventoryMs', () => {
        const list = SUITE_READ_LISTS[project.name];
        const listText = gitRead(root, ['show', `${commit}:${list}`], spawn);
        const inventory = suiteInventory({
          root, commit: resolvedCommit(root, commit, spawn), listText, env: gitEnv(),
          ...(boundedSuite ? { spawn } : {}),
        });
        const modules = JSON.parse(listText).modules || {};
        shared.packageClosures ||= new Map();
        const packageKey = JSON.stringify(modules);
        if (!shared.packageClosures.has(packageKey)) {
          const traversal = boundedSuite && suiteCheck ? { check: suiteCheck } : {};
          shared.packageClosures.set(packageKey,
            closureDigest(packageClosure(root, modules, traversal), root, traversal));
        }
        return { inventory: inventory.digest, packages: shared.packageClosures.get(packageKey), node: process.version,
          commit: inventory.commit, matcher: inventory.matcher };
      });
    } catch (error) {
      return unavailable(`unavailable (${String(error?.message || error).split('\n')[0]})`);
    }
  }

  const ts = tsGates.find(gate => gate.project === project.name);
  let tsView;
  if (ts) {
    try {
      tsView = tsInventory(root, resolvedCommit(root, commit, spawn), ts);
    } catch (error) {
      return unavailable('unavailable (' + error.message.split('\n')[0] + ')');
    }
  }
  const results = variants.map(entry => {
    const { read, reads, scope } = byVariant.get(entry.name);
    // The narrowing shadow (no decision asks for it): both rows that name the crate, or no key at all.
    const crate = entry.variant.narrowCrate;
    let fingerprints = suiteNamed ? [] : common.fp.fingerprints;
    let narrow = null;
    if (crate) {
      const refused = why => ({ ...entry, closure: { line: `unavailable (narrowed read: ${why})` } });
      if (!narrowApplies(project, common.sources, crate)) return refused(`this gate does not declare ${crate} whole`);
      if (!read?.narrow) return refused('the audited reads could not be narrowed');
      const steps = timed('fingerprintingMs', () => narrowedStepFingerprints(project, commit,
        { britBin, root, spawn, inputs: inputs?.cls ?? LEGACY_ALL, crate }));
      if (steps.error) return refused(steps.error);
      fingerprints = steps.fingerprints;
      narrow = { ...read.narrow, globs: steps.globs, paths: read.paths };
    }
    const at = clock();
    const material = closureMaterial({
      project, fingerprints,
      manifestBlob: common.blob, cargoEnv, nativeKey: common.nativeKey,
      recipeFile: common.recipe.blob, compilerTools: common.compilerTools,
      runner: common.runner, dirTree: common.dirTree, cargoConfig: common.cargoConfig,
      cargoConfigsAbove: common.cargoConfigsAbove,
      rustc: common.rustc, gitlinks: common.gitlinks, packages: common.packages, reads,
      deviceEpr: common.deviceEpr,
      envelope,
      suite: tsView ? { inventory: tsView.digest, packages: ts.packages, node: process.version }
        : suite && { inventory: suite.inventory, packages: suite.packages, node: suite.node },
    });
    const key = createHash('sha256').update(material).digest('hex');
    timing.keyCompositionMs[entry.name] += elapsedMs(clock, at);
    return {
      ...entry,
      closure: {
        project: project.name, key, material, britBin,
        fingerprints,
        ...(narrow ? { narrow } : {}),
        nativeKey: common.nativeKey,
        // Include patterns themselves in the dirty check so a new, untracked match vetoes reuse.
        sources: common.sources && [...common.sources, ...common.extra], steps: common.steps, recipePath: common.recipe.path,
        reads, scope,
        ...(suite ? { suite: { inventory: suite.inventory, packages: suite.packages, node: suite.node,
          commit: suite.commit, matcher: suite.matcher } } : {}),
      },
    };
  });
  return finish(results);
}

/**
 * Compute the canonical closure material without reading or writing the evidence store. `variant`
 * changes only the audited Rust read set; omitted, this is the exact material gateEvidence keys.
 */
export function gateKeyMaterial(project, options = {}) {
  const { variant = {}, ...sharedOptions } = options;
  return gateKeyMaterials(project, {
    ...sharedOptions, variants: [{ name: 'real', variant }],
  }).results[0].closure;
}

/**
 * Resolve the closure and look for evidence. Returns `{ key, rows, line }` on a resolved
 * closure (rows may be empty) or `{ line }` alone when the closure is unavailable.
 */
export function gateEvidence(project, { env = process.env, root, commit, cargoEnv, spawn = spawnSync, now = Date.now(), warn = stderrWarn, inputs = null, execution = null } = {}) {
  if (project.run?.kind === 'attested') return { line: 'unavailable (attested project, no local recipe)' };
  const britBin = resolveBin('brit', ['BRIT_BIN'], env);
  const buildRefBin = resolveBin('brit-build-ref', BUILD_REF_ENV, env);
  if (!britBin || !buildRefBin) {
    return { line: `unavailable (${!britBin ? 'brit' : 'brit-build-ref'} not on BRIT_BIN/BRIT_BUILD_REF_BIN or PATH)` };
  }
  const closure = gateKeyMaterial(project, { env, root, commit, cargoEnv, spawn, inputs, britBin, execution });
  if (!closure.key) return { line: closure.line, ...(closure.dirty === true ? { dirty: true } : {}) };
  const { key, material, fingerprints, nativeKey, sources, recipePath, reads, scope, suite } = closure;
  const found = findEvidence(project, key, { buildRefBin, root, spawn, warn });
  if (found.error) return { key, material, line: `unavailable (${found.error}); closure scope ${scope}` };
  const dirty = inputDirt(project, { matcher: suite?.matcher, sources, recipePath, reads }, { root, spawn });
  let line = `${describeEvidence(found.rows, now)}; closure scope ${scope}`;
  const ignored = found.unverifiable.length;
  if (ignored > 0) line += `; ${ignored} unverifiable note${ignored === 1 ? '' : 's'} (reuse vetoed)`;
  const moved = found.misplaced.length;
  if (moved > 0) line += `; ${moved} misplaced note${moved === 1 ? '' : 's'} (not counted)`;
  if (dirty === null) line += '; working tree state unknown, nothing will be recorded';
  else if (dirty.length > 0) line += `; working tree dirty under ${project.dir} (${dirty.length} path${dirty.length === 1 ? '' : 's'}): the evidence names the commit, not these bytes, and nothing will be recorded`;
  const checkoutMismatch = env.GATE_EVIDENCE_RECORD === '0';
  if (checkoutMismatch) line += '; pushed commit is not checked out, nothing will be recorded';
  return {
    project: project.name,
    key,
    material,
    // What gate-inputs' shadow compares with: the brit that keyed this and the step fingerprints.
    britBin,
    fingerprints,
    // Reuse the key's declarations in the shadow, and in the check after the run (changedDuringRun),
    // without changing the key material.
    fenceInputs: dirty?.length !== 0 || checkoutMismatch ? null : {
      matcher: suite?.matcher,
      dir: project.dir, recipePath, reads, sources, steps: closure.steps, gate: project.inputs,
    },
    rows: found.rows,
    unverifiable: found.unverifiable,
    misplaced: found.misplaced,
    line,
    buildRefBin,
    nativeKey,
    ...(suite ? { suite: { inventory: suite.inventory, packages: suite.packages, node: suite.node, commit: suite.commit } } : {}),
    dirty: checkoutMismatch ? true : dirty === null ? null : dirty.length > 0,
  };
}

/** Why the native source closure is not the one that the key `nativeKey` was made from, or null. Null for a gate without one. */
export function nativeClosureMoved(project, nativeKey, { root, env, commit, cargoEnv, spawn = spawnSync }) {
  if (!usesNativeClosure(project)) return null;
  const now = nativeGateKey(project, { root, env, run: spawn, toolchain: cargoEnv?.RUSTUP_TOOLCHAIN, commit });
  return nativeKey && now && JSON.stringify(nativeKey) === JSON.stringify(now) ? null : 'source closure dirty, changed, or unavailable after gate';
}

/**
 * Record this run's verdict against the closure: `build put` with the manifest file's own
 * CID, a stored verdict node as the output, and `--success` as observed (red is stored too —
 * a known-red closure is information). The commit's note is read first (brit's verified
 * `build get`): an unverifiable note, a note for another closure, or a failed read is named on
 * `warn` before the write replaces it; the same closure and verdict is refreshed silently. A note
 * that names a newer epoch than this writer writes (newerNoteThan: an older brit's held "note
 * epoch N" above WRITER_BUILD_EPOCH, a verified view above it, or a misplaced @3 under a writer at
 * 2) is never replaced: the result is status 1, `refused: 'newer note'`, and the run's verdict is
 * unrecorded, said on its line. Any other held note is named and written over, as before.
 * brit's expected refusals come back as `status` 1 with `refused` naming the class and a
 * one-line `stderr` that says so; any other failure passes through. Returns the spawn result
 * shape; never throws. A successful put is read back so its signed `builtAt` can date the
 * crossing observation; an unavailable read-back leaves `builtAt` absent rather than inventing
 * a second clock. The read-back note itself is returned as `buildNote` when it is a commit-bound
 * brit.build@3 note, for emitGateVerdict to cross. A red that kept an earlier green (`keptGreen`)
 * signed nothing, so it returns no note: the stored green's is never handed on for that red.
 */
export function recordEvidence(project, key, { corpus = null, success, seconds, cost, commit, buildRefBin, root, sourceRoot = root, jobs, dirty, nativeKey, env = process.env, cargoEnv, spawn = spawnSync, warn = stderrWarn }) {
  if (dirty !== false) {
    return { status: 1, stdout: '', stderr: dirty === null ? 'working tree state unknown' : `working tree dirty under ${project.dir}` };
  }
  // `sourceRoot`: the checkout whose tested source is re-read (a carrier's candidate; otherwise `root`).
  const moved = nativeClosureMoved(project, nativeKey, { root: sourceRoot, env, commit, cargoEnv, spawn });
  if (moved) return { status: 1, stdout: '', refused: 'closure changed', stderr: moved };
  const ref = attestationRef(project);
  const existing = readBuildNote(attestationStep(project), commit, { buildRefBin, root, spawn });
  if (success === false && existing.state === 'verified'
      && (WRITER_BUILD_EPOCH < 3 || commitBound(attestationStep(project), existing.node, commit))
      && existing.node.success === true && existing.node.inputsHash === key
      && typeof existing.node.agentId === 'string'
      && existing.node.agentId === selfAgentId(root, spawn, { env, buildRefBin })) {
    warn(`[gate] ${project.name} evidence: kept green for closure ${key.slice(0, 12)}; this run was red for the same closure (a flake: the red stays in this run log and cycle row, and the stored green stands)\n`);
    // No separate observation is emitted: a measure for it is not declared. The runner still
    // records this run's red cycle and its live verdict, which is where the flake is counted.
    return { status: 0, stdout: '', stderr: '', keptGreen: true };
  }
  // The warn names the commit brit read, not the caller's rev (`HEAD` under `just gate`): the
  // unverifiable line carries brit's resolved sha; the other two resolve it here.
  const sha = existing.state === 'unverifiable' ? existing.commit : resolvedCommit(root, commit, spawn);
  // Never written over a note that names a newer epoch than this writer writes
  // (WRITER_BUILD_EPOCH in scripts/brit-attest.mjs): an older brit's held "note epoch N", a
  // verified view above it, or a misplaced @3. The run's verdict is then unrecorded, and the line
  // says so; under brit 0.3.16 its own put refuses the same (expectedRefusal kind `newer note`),
  // and this check also covers an older brit. Any other held note is written over, as before.
  const newer = newerNoteThan(existing);
  if (newer) {
    return {
      status: 1, stdout: '', refused: 'newer note',
      stderr: `${ref} at ${sha} holds ${newer}; this run's ${success ? 'green' : 'red'} verdict is unrecorded, not written over it`,
    };
  }
  if (existing.state === 'held') {
    warn(`[gate] ${project.name} evidence: ${ref} at ${sha} holds a note this reader does not implement (${existing.reason}); writing anyway\n`);
  } else if (existing.state === 'misplaced') {
    // Reached only when this writer writes @3: brit replaces a same-epoch note (last writer wins).
    warn(`[gate] ${project.name} evidence: ${misplacedLine(ref, existing)}; replacing it\n`);
  } else if (existing.state === 'unverifiable') {
    warn(`[gate] ${project.name} evidence: unverifiable note on ${ref} at ${sha}: ${existing.reason}; replacing it\n`);
  } else if (existing.state === 'unreadable') {
    // The gate's rule is last run wins, named: the read above only names what the put replaces,
    // and a verdict that cost a run is not withheld because the name could not be read (brit's own
    // put still refuses a concurrent update). brit-attest.mjs defers the same state, because a
    // harvest retries for free; the two rules are deliberate and named in both places.
    warn(`[gate] ${project.name} evidence: ${ref} at ${sha} could not be read (${existing.reason}); writing anyway\n`);
  } else if (existing.state === 'verified' && (existing.node.inputsHash !== key || existing.node.success !== success)) {
    const held = `${existing.node.success === true ? 'green' : 'red'}, signer ${String(existing.node.agentId || 'unsigned').slice(0, 12)}`;
    warn(`[gate] ${project.name} evidence: ${ref} at ${sha} holds closure ${String(existing.node.inputsHash).slice(0, 12)} (${held}); replacing it with closure ${key.slice(0, 12)}\n`);
  }
  const verdict = { ...(corpus ? { corpus } : {}), exit: success ? 0 : 1, seconds: Math.round(seconds), ...(jobs ? { jobs } : {}), ...(cost ? { cost } : {}) };
  const args = [
    '--repo', root,
    'build', 'put',
    '--step', attestationStep(project),
    '--manifest-path', resolve(root, project.manifestPath),
    '--output-json', JSON.stringify(verdict),
    '--inputs-hash', key,
    '--success', success ? 'true' : 'false',
    '--duration-ms', String(Math.round(seconds * 1000)),
    '--commit', commit,
  ];
  let r;
  try {
    // At the repository's held build-note epoch (BRIT_BUILD_EPOCH = WRITER_BUILD_EPOCH, scripts/brit-attest.mjs).
    r = spawn(buildRefBin, args, { cwd: root, encoding: 'utf8', timeout: 60_000, env: britWriterEnv(env) });
  } catch (error) {
    return { status: 1, stdout: '', stderr: String(error) };
  }
  if (r.status === 0) {
    const recorded = readBuildNote(attestationStep(project), commit, { buildRefBin, root, spawn });
    const builtAt = recorded.state === 'verified'
      && recorded.node.inputsHash === key
      && recorded.node.success === success
      && typeof recorded.node.builtAt === 'string'
      && Number.isFinite(Date.parse(recorded.node.builtAt))
      ? recorded.node.builtAt : null;
    // A granted eprfs-live-corpus carry crosses as a typed Produce, which has its own signature.
    if (corpus) return { ...r, builtAt, verdict };
    if (!builtAt) return r;
    return { ...r, builtAt, ...(commitBound(attestationStep(project), recorded.node, sha) ? { buildNote: recorded.node } : {}) };
  }
  const refusal = expectedRefusal(r.stderr, r.status);
  if (refusal?.kind === 'newer note') {
    return { ...r, status: 1, refused: refusal.kind, stderr: `a newer note stands (${refusal.line}); this run's ${success ? 'green' : 'red'} verdict is unrecorded, not written over it` };
  }
  return refusal
    ? { ...r, status: 1, refused: refusal.kind, stderr: `expected refusal (${refusal.kind}), not a failure: ${refusal.line}` }
    : r;
}

/**
 * Record one draw on a sibling's verified Produce (station F1r, consumer half): after a gate
 * reused a Computed sibling verdict, the device's head epr writes a `Use` event naming the
 * original Produce. `epr flow gate-use` finds and judges the folded record itself; only the
 * Produce's CID, the gate, its closure and the commit gated here are handed to it. Never a gate:
 * a refusal, an epr that predates the verb, a timeout or a throw is one line and `null`. Returns
 * the Use record's CID when it was written.
 */
export function emitGateUse(project, key, {
  row, commit, root, env = process.env, spawn = spawnSync, warn = line => process.stderr.write(line),
}) {
  const said = why => {
    warn(`[gate] ${project.name} Use not recorded: ${why}\n`);
    return null;
  };
  try {
    const produce = row?.derivation?.produce;
    if (typeof produce !== 'string' || !produce) return said('the reused row names no Produce');
    const device = deviceRoot(root, spawn);
    const sha = gitRead(root, ['rev-parse', '--verify', `${commit}^{commit}`], spawn)?.trim();
    if (!sha) return said(`commit ${commit} does not resolve`);
    const used = spawn(deviceEpr({ env }), ['flow', 'gate-use', '--root', device], {
      cwd: device, encoding: 'utf8', timeout: 30_000,
      input: JSON.stringify({ produce, project: project.name, closure: key, commit: sha }),
    });
    if (used?.status === 0 && String(used.stdout || '').trim()) {
      const cid = String(used.stdout).trim().split('\n').pop();
      warn(`[gate] ${project.name} Use ${cid} (of Produce ${produce})\n`);
      return cid;
    }
    return said(used?.error?.message || String(used?.stderr || '').trim().split('\n')[0] || `gate-use exit ${used?.status}`);
  } catch (error) {
    return said(String(error?.message || error));
  }
}

function buildPutIdentity(stdout) {
  const text = String(stdout || '').trim();
  if (!text) return {};
  try {
    const value = JSON.parse(text);
    return {
      ...(value.attestationId || value.id || value.cid ? { attestationId: value.attestationId || value.id || value.cid } : {}),
      ...(value.agentId || value.attestation?.agentId ? { agentId: value.agentId || value.attestation.agentId } : {}),
    };
  } catch {
    return { attestationId: text.split('\n').pop() };
  }
}

/**
 * The `buildNote` slot of a crossing verdict: the signed brit.build@3 note this run wrote, as the
 * unpadded base64url of the JSON brit stores (`{epoch, scheme, key, sig, body}`; `build get` prints
 * the body's fields flat beside the envelope's, and adds `cid`). `epr peer verdicts` on another
 * device re-encodes it, checks its signature and compares it with the row's other slots
 * (elohim/eprfs/epr-cli/src/peer/signed_build.rs, which also says what the signature does not
 * cover: carry, grant, hostClass and seconds). Evidence only: no reuse or admission decision reads
 * it. Null, so the row crosses as it always did, unless the note is this very verdict's.
 */
export function buildNoteSlot(note, { project, closure, commit, success, attestationId }) {
  if (!note || !attestationId || (note.cid && note.cid !== attestationId)
    || note.stepName !== attestationStep(project)
    || note.inputsHash !== closure || note.success !== success
    || !commitBound(attestationStep(project), note, commit)) return null;
  const { cid: _cid, epoch, scheme, key, sig, ...body } = note;
  return Buffer.from(JSON.stringify({ body, epoch, key, scheme, sig })).toString('base64url');
}

/**
 * The reds `GATE_ANSWERS` asks this run to answer, each `<device>/<CID>` as `epr flow landing` names it, or
 * null when one is no such name. A run that answers a red has to be made afresh, knowing it.
 */
export function answeredReds(asked) {
  const names = [...new Set(String(asked ?? '').split(',').map(name => name.trim()).filter(Boolean))].sort();
  return names.every(name => /^did:key:z[A-Za-z0-9]+\/baf[a-z2-7]{20,}$/.test(name)) ? names : null;
}

/** The result that `gate-produce` signed as the record `cid`, from the end of the device's flow log, or null. */
function signedResult(device, cid, tail = 8 * 1024 * 1024) {
  try {
    const log = join(device, '.eprfs/status/flows.jsonl');
    const fd = openSync(log, 'r');
    let text;
    try {
      const { size } = fstatSync(fd);
      const bytes = Buffer.alloc(Math.min(size, tail));
      text = bytes.toString('utf8', 0, readSync(fd, bytes, 0, bytes.length, size - bytes.length));
    } finally { closeSync(fd); }
    const row = JSON.parse(text.split('\n').findLast(line => line.includes(`"${cid}"`) && line.includes('env:resultBytes=')));
    const slot = row.cid === cid && row.record.classifiedAs.find(word => word.startsWith('env:resultBytes='));
    return JSON.parse(Buffer.from(slot.slice('env:resultBytes='.length), 'base64').toString('utf8'));
  } catch { return null; }
}

/** Append one completed gate verdict to this device's crossing flow. Best effort, never a gate. */
export function emitGateVerdict(project, key, {
  success, seconds, commit, put, root, env = process.env, spawn = spawnSync,
  warn = line => process.stderr.write(line), capabilityCache = gateVerdictCapabilities, required = false,
  carried = null, native = null, answers = [], notice = warn, runId = null,
}) {
  // A device act: the standing read and the crossing verdict run the device's head epr.
  const epr = deviceEpr({ env });
  // A landing holds the flow log for up to 23 s. A green lost to that is made again; a red is waited for.
  const boundMs = success ? 5_000 : 60_000;
  const failed = reason => {
    warn(`[gate] ${project.name} verdict crossing: not emitted (${reason})\n`);
    return false;
  };
  // The verdict is written where the daemon crosses from, never to the pushing worktree's store.
  const device = deviceRoot(root, spawn);
  const capabilityKey = `${epr}\0${device}`;
  let standing;
  try {
    const leases = spawn(epr, ['peer', 'leases', '--json', '--root', device], {
      cwd: device, encoding: 'utf8', timeout: boundMs,
    });
    if (leases.status !== 0) return failed('device standing unavailable');
    standing = JSON.parse(leases.stdout);
  } catch {
    return failed('device standing unavailable');
  }
  // Without device standing nothing crosses, and that is no failure, unless the caller's verdict
  // has no other home (`required`: a carried red the store did not keep).
  if (standing?.standing !== 'device') return required ? failed('this checkout has no device standing') : true;
  // A sibling checks the commit against its own tree, so `HEAD` must cross as the sha it named here.
  const sha = gitRead(root, ['rev-parse', '--verify', `${commit}^{commit}`], spawn)?.trim();
  if (!sha) return failed(`commit ${commit} does not resolve`);
  const identity = buildPutIdentity(put?.stdout);
  if (success && carried?.grant && ['eprfs-live-corpus', ...MEASURE_PROJECTS].includes(project.name)) {
    if (!native?.corpus?.targets || !carried.carry) return failed('missing corpus receipt');
    const receipt = {
      project: project.name, commit: sha, closure: key, attestationId: identity.attestationId,
      verdict: native,
    };
    try {
      const produced = spawn(epr, ['flow', 'gate-produce', '--root', device], {
        cwd: device, encoding: 'utf8', timeout: 30_000, input: JSON.stringify(receipt),
      });
      const cid = produced.stdout?.trim();
      if (produced.status !== 0 || !/^baf[a-z2-7]{20,}$/.test(cid)) {
        return failed(produced.error?.message || produced.stderr?.trim().split('\n')[0] || 'missing corpus Produce CID');
      }
      warn(`[gate] ${project.name} Produce ${cid}\n`);
      // An epr that predates the view or the household drops it from the result it signs and says nothing.
      // This warns and does not fail: the record is appended by now and a sibling may already have read it,
      // so "not published" would be untrue. A receipt with neither (every other gate's) asks nothing.
      const named = ['view', 'household'].filter(name => native.corpus[name]);
      const result = named.length ? signedResult(device, cid) : null;
      for (const name of named) {
        const lacks = !result ? `could not be read back for its ${name}`
          : !result[name] ? `names no ${name} (this device's epr is older)`
            : isDeepStrictEqual(result[name], native.corpus[name]) ? null : `names another ${name}`;
        if (lacks) notice(`[gate] ${project.name} WARNING: its signed result ${lacks}\n`);
      }
      return true;
    } catch (error) { return failed(error.message); }
  }
  if (native && success && !carried && project.name === 'orchestrator') {
    try {
      const resultFile = join(native.run, 'output', 'result.json');
      if (statSync(resultFile).size > 64 * 1024) return failed('native result exceeds the peer event limit');
      const receipt = {
        commit: sha, closure: key, attestationId: identity.attestationId,
        record: native.record, resultBytes: readFileSync(resultFile).toString('base64'),
        ...(answers.length ? { answers } : {}),
      };
      const produced = spawn(epr, ['flow', 'gate-produce', '--root', device], {
        cwd: device, encoding: 'utf8', timeout: 30_000, input: JSON.stringify(receipt),
      });
      if (produced.status === 0) {
        warn(`[gate] ${project.name} Produce ${produced.stdout.trim()}\n`);
        return true;
      }
      // During a rolling upgrade the old device head can still cross its ordinary gate verdict.
      // A failed verification, timeout or unknown append outcome must never be downgraded.
      if (produced.status !== 2 || !String(produced.stderr).startsWith('epr flow: invalid arguments: unknown flow subcommand `gate-produce`')) {
        return failed(produced.error?.message || produced.stderr?.trim().split('\n')[0] || `gate-produce exit ${produced.status}`);
      }
      warn(`[gate] ${project.name} device epr predates gate-produce; crossing the ordinary verdict\n`);
    } catch (error) {
      return failed(error.message);
    }
  }
  if (success && answers.length) {
    warn(`[gate] ${project.name}: this pass has no signed derivation, so it answers no red\n`);
  }
  const fields = {
    project: project.name,
    closure: key,
    commit: sha,
    success: success ? 'true' : 'false',
    seconds: String(Math.round(seconds)),
    // This slot participates in the event CID only. It never changes a closure or its order.
    ...(runId ? { runId } : {}),
    ...identity,
    // A carried verdict names its carry claim and grant (F3 note a): the admission's pairing then
    // holds it to that claim's carrier record, not to any record whose builtAt shares its second.
    ...(carried?.carry ? { carry: carried.carry } : {}),
    ...(carried?.grant ? { grant: carried.grant } : {}),
  };
  // A verdict is dated by the commit it judged (--dated-by) and carries the recorded run's
  // `builtAt` as observedAt. An epr older than --dated-by does not refuse the flag: its structured-note arm
  // reads only the flags it knows and would silently date by HEAD while carrying observedAt, a new
  // field over the old date's meaning. So the epr is asked first (its note help names the flag);
  // one that does not know it writes the exact legacy form (HEAD-dated, no observedAt), which
  // every reader shows as observed unknown.
  const observedAt = Number.isFinite(Date.parse(put?.builtAt))
    ? new Date(put.builtAt).toISOString().replace(/\.\d{3}Z$/, 'Z') : null;
  const buildNote = buildNoteSlot(put?.buildNote, {
    project, closure: key, commit: sha, success, attestationId: identity.attestationId,
  });
  const noteArgs = dated => {
    const args = [
      'flow', 'note', '--kind', 'observation', '--measure', 'gate-verdict@1', '--subject', '.',
      '--value', '1', '--reason', 'verdict', ...(dated ? ['--dated-by', sha] : []),
    ];
    // The reader holds the note to the row's observed second, so it crosses only beside one.
    const slots = dated && observedAt ? { ...fields, observedAt, ...(buildNote ? { buildNote } : {}) } : fields;
    for (const [name, value] of Object.entries(slots)) args.push('--env', `${name}=${value}`);
    args.push('--root', device);
    return args;
  };
  try {
    const probe = () => {
      try {
        const help = spawn(epr, ['flow', 'note', '--help', '--root', device], { cwd: device, encoding: 'utf8', timeout: 5_000 });
        const output = `${help.stdout || ''}${help.stderr || ''}`;
        return help.status === 0 && output.trim()
          ? { ok: true, dated: /--dated-by/.test(output) }
          : { ok: false };
      } catch {
        return { ok: false };
      }
    };
    let capability = capabilityCache.get(capabilityKey);
    if (!capability) {
      capability = probe();
      if (!capability.ok) capability = probe();
      capabilityCache.set(capabilityKey, capability);
    }
    const dated = capability.ok && capability.dated;
    if (capability.ok && !dated) {
      warn(`[gate] ${project.name} verdict crossing: this epr predates --dated-by; written in the legacy form (observed unknown)\n`);
    } else if (!capability.ok) {
      warn(`[gate] ${project.name} verdict crossing: --dated-by capability probe failed twice; written without --dated-by or observedAt\n`);
    }
    const emitted = spawn(epr, noteArgs(dated), { cwd: device, encoding: 'utf8', timeout: boundMs });
    if (emitted.status === 0) return true;
    // A call the bound killed has no exit status. Whether its append reached the store is not
    // known, and it is not retried: say both, so the line is not read as a refusal.
    if (emitted.status == null && (emitted.signal || emitted.error?.code === 'ETIMEDOUT')) {
      return failed(`killed by the ${boundMs / 1000} s bound${emitted.signal ? ` (${emitted.signal})` : ''}; the append is unconfirmed`);
    }
    return failed((emitted.stderr || '').trim().split('\n').pop() || `exit ${emitted.status}`);
  } catch (error) {
    return failed(String(error?.message || error).split('\n')[0]);
  }
}
