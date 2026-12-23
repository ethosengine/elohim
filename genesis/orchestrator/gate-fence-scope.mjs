// Fence-scope is a reading beside the existing sibling-governance fence. It never supplies a
// candidate or changes a decision. Push readings pin the table and the bootstrap declaration to
// the remote tip. Enforcement would also require an independently installed
// classifier and a reconciled ledger of skipped and interrupted observations.
//
// Two questions about one path are kept apart here:
//   (a) is it in the bootstrap inventory that certifies a carried execution? Carry asks that of the
//       whole joined inventory (gateMachineryInventoryAt paths and digest), and still does.
//   (b) does THIS gate run it? Only the recipe half of that inventory answers (`programs`).
// The per-gate comparison uses (b). A path that (a) names and the table does not put with one gate
// or with the crossing code belongs to the shared judge, so no certified path is left unjudged.

import { posix } from 'node:path';
import { rawModes } from './gate-grade.mjs';
import { COMPILER_GATE_INPUTS, isManifestPath, isSiblingGovernancePath, RECIPE_PROGRAMS } from './gate-governance-paths.mjs';
import { globCovers, readCovers } from './gate-input-audit.mjs';

export const FENCE_SCOPE_TABLE = 'genesis/orchestrator/gate-fence-scope.json';
export const BOOTSTRAP_DECLARATION = 'genesis/orchestrator/gate-bootstrap-inventory.json';
export const FENCE_SCOPE_DESTINATION = 'origin/dev';

/** `GATE_FENCE_SCOPE=shadow|off`, default shadow. There is deliberately no `on`. */
export function fenceScopeMode(env = process.env) {
  return env?.GATE_FENCE_SCOPE === 'off' ? 'off' : 'shadow';
}

const strings = (value, name) => {
  if (!Array.isArray(value) || value.some(item => typeof item !== 'string' || !item)) {
    throw new Error(`fence-scope table ${name} must be non-empty strings`);
  }
  return [...new Set(value)];
};

/**
 * Table version 2, the ruled classes. `judge` is DEC: globs with named exceptions. `verifier` and
 * `grant` are native code outside the two ruled SUB entries: named apart, refused like DEC until
 * someone rules otherwise. `substrate` is SUB. `perGate` names the governance files one gate runs
 * or keys; a governance or certified path in none of these is DEC.
 */
export function parseFenceScopeTable(text) {
  let value;
  try { value = JSON.parse(text); } catch { throw new Error('fence-scope table is not JSON'); }
  if (value?.version !== 2) throw new Error('fence-scope table version is not 2');
  const table = {
    version: 2,
    judge: {
      globs: strings(value?.judge?.globs, 'judge.globs'),
      except: strings(value?.judge?.except, 'judge.except'),
      // An optional floor: these modules and their literal imports are DEC as well.
      importRoots: strings(value?.judge?.importRoots ?? [], 'judge.importRoots'),
    },
    verifier: { globs: strings(value?.verifier?.globs, 'verifier.globs') },
    grant: { globs: strings(value?.grant?.globs, 'grant.globs') },
    substrate: { globs: strings(value?.substrate?.globs, 'substrate.globs') },
    perGate: { globs: strings(value?.perGate?.globs, 'perGate.globs') },
  };
  if (fenceClass(FENCE_SCOPE_TABLE, { table, imports: new Set(), certified: () => false }) !== 'DEC') {
    throw new Error('fence-scope table does not classify itself as DEC');
  }
  return table;
}

// `<dir>/**` is a subtree, `<dir>/**/*<suffix>` the files under it with that ending, else exact.
function matches(glob, path) {
  const at = glob.indexOf('/**/*');
  return at < 0 ? globCovers(glob, path)
    : path.startsWith(glob.slice(0, at + 1)) && path.endsWith(glob.slice(at + 5));
}
const matchesAny = (globs, path) => globs.some(glob => matches(glob, path));

/**
 * What the bootstrap declaration certifies for a carried execution, as a path test: the same
 * selection bootstrapInventoryAt makes from a commit, less the governance list, which fenceClass
 * asks for itself. Module pins are told by their mode (see `classes` in pushFenceReading).
 */
export function certifiedPaths(text) {
  let value;
  try { value = JSON.parse(text); } catch { throw new Error('bootstrap declaration is not JSON'); }
  const ark = value?.lookup?.ark;
  const configs = value?.lookup?.cargo?.workspaceConfigs;
  if (!value?.programs || !value.data || typeof ark?.root !== 'string' || !Array.isArray(ark.suffixes) || !configs) {
    throw new Error('bootstrap declaration is incomplete');
  }
  const exact = new Set([...Object.keys(value.programs), ...Object.keys(value.data),
    'genesis/orchestrator/gate-bootstrap-inventory.mjs', BOOTSTRAP_DECLARATION,
    ...Object.entries(configs).map(([cwd, config]) => `${config.directory ?? cwd}/.cargo/config.toml`)]);
  return path => exact.has(path) || isManifestPath(path)
    || (path.startsWith(`${ark.root}/`) && ark.suffixes.some(suffix => path.endsWith(suffix)));
}

/**
 * Whether a path no class names could still be one the bootstrap reader observes as a lookup (a
 * committed `json.py`, a `node_modules`, a cargo or toolchain file). A cheap test of names that asks
 * for the full inventories and never answers for them: it says yes to more than they observe, and to
 * all they do observe. What it cannot see, a file where a directory was, pushFenceReading adds.
 */
export function certifiedLookups(text) {
  let lookup;
  try { ({ lookup } = JSON.parse(text)); } catch { throw new Error('bootstrap declaration is not JSON'); }
  const { python, node, ark, cargo } = lookup ?? {};
  if (!Array.isArray(python?.roots) || !Array.isArray(python.auditedModules?._lib) || !Array.isArray(node?.packages)
      || typeof ark?.familyOverride !== 'string' || !Array.isArray(cargo?.configNames) || !Array.isArray(cargo.toolchainNames)) {
    throw new Error('bootstrap declaration names no lookups');
  }
  const roots = python.roots.map(({ path }) => (path === '.' ? '' : `${path}/`));
  const helpers = [...new Set(python.auditedModules._lib.map(path => `${posix.dirname(path)}/`))];
  const segments = new Set(['node_modules', ark.familyOverride, ...cargo.configNames.map(name => name.split('/')[0]), ...cargo.toolchainNames]);
  const places = [...roots, ...helpers, `${ark.root}/`, `${node.store}/`,
    ...node.packages.flatMap(pkg => [pkg.link, ...pkg.shadowPaths]).map(path => `${path}/`)];
  const importable = relative => {
    const parts = relative.split('/');
    // Python imports identifiers, so a hook script named `a-b.py` shadows nothing.
    const file = /^[\p{ID_Start}_][\p{ID_Continue}]*\.(?:.*\.)?(?:py|pyc|so|pyd)$/u.test(parts.at(-1));
    if (parts.length === 1) return file;
    if (parts.length === 2) return file && (parts[0] === '__pycache__' || parts[1].startsWith('__init__.'));
    return parts.length === 3 && file && parts[1] === '__pycache__' && parts[2].startsWith('__init__.');
  };
  return path => path.split('/').some(part => segments.has(part)) || places.some(place => place.startsWith(`${path}/`))
    || helpers.some(dir => path.startsWith(dir)) || roots.some(root => path.startsWith(root) && importable(path.slice(root.length)));
}

/**
 * The class of one path, or null when no fence question arises for it:
 * DEC, VERIFIER, GRANT, SUB, or GATE (per gate: its own key and machinery decide).
 */
export function fenceClass(path, { table, imports, certified }) {
  if (imports.has(path)) return 'DEC';
  if (matchesAny(table.verifier.globs, path)) return 'VERIFIER';
  if (matchesAny(table.grant.globs, path)) return 'GRANT';
  if (matchesAny(table.substrate.globs, path)) return 'SUB';
  const perGate = matchesAny(table.perGate.globs, path);
  if (!perGate && matchesAny(table.judge.globs, path) && !matchesAny(table.judge.except, path)) return 'DEC';
  if (!isSiblingGovernancePath(path) && !certified(path)) return null;
  return perGate ? 'GATE' : 'DEC';
}

function relativeImports(source) {
  // A standalone JSDoc type annotation has no runtime dependency. Remove only
  // the complete comment line; an actual import on the same line stays visible.
  const moduleText = String(source).replace(/^[ \t]*\/\*\* @type \{[^*\n]*\} \*\/[ \t]*$/gm, '');
  const found = new Set();
  const staticImport = /\b(?:import|export)\s+(?:[^'";]*?\sfrom\s*)?['"](\.[^'"]+)['"]/g;
  const dynamicImport = /\bimport\s*\(\s*['"](\.[^'"]+)['"]\s*\)/g;
  for (const pattern of [staticImport, dynamicImport]) {
    for (const match of moduleText.matchAll(pattern)) found.add(match[1]);
  }
  return [...found];
}

function importPath(from, specifier) {
  let path = posix.normalize(posix.join(posix.dirname(from), specifier));
  if (!posix.extname(path)) path += '.mjs';
  return path.startsWith('../') || path.startsWith('/') ? null : path;
}

function gitShow(root, ref, path, spawn) {
  const result = spawn('git', ['show', `${ref}:${path}`], { cwd: root, encoding: 'utf8' });
  // Only an exit is an answer about the revision; a read that did not finish is remembered by no one.
  if (result?.error) throw result.error;
  if (result?.signal) throw new Error(`git show was ended by ${result.signal}`);
  return result?.status === 0 ? String(result.stdout ?? '') : null;
}

const destinationCache = new Map();

/**
 * The destination's table, bootstrap declaration and import floor. A missing table, or one this
 * reader cannot read (another version), is a distinct, fail-closed state.
 */
export function readDestinationFenceScope({
  root, ref = FENCE_SCOPE_DESTINATION, spawn,
}) {
  const cacheKey = `${root}\0${ref}`;
  if (destinationCache.has(cacheKey)) return destinationCache.get(cacheKey);
  const keep = read => { destinationCache.set(cacheKey, read); return read; };
  const text = gitShow(root, ref, FENCE_SCOPE_TABLE, spawn);
  if (text === null) return keep({ state: 'absent', ref, table: null, imports: new Set() });
  let table;
  try { table = parseFenceScopeTable(text); } catch (error) {
    return keep({ state: 'unreadable', ref, table: null, imports: new Set(), why: error.message });
  }
  const declaration = gitShow(root, ref, BOOTSTRAP_DECLARATION, spawn);
  const imports = literalImportClosure(table.judge.importRoots, path => gitShow(root, ref, path, spawn));
  return keep({ state: 'read', ref, table, imports, certified: certifiedPaths(declaration), lookups: certifiedLookups(declaration) });
}

/** Resolve literal relative imports through the caller's read of one revision. */
export function literalImportClosure(roots, read, resolve = importPath) {
  const imports = new Set();
  const pending = [...roots];
  while (pending.length) {
    const path = pending.shift();
    if (imports.has(path)) continue;
    imports.add(path);
    const source = read(path);
    if (source === null) throw new Error(`destination import ${path} is unreadable`);
    for (const specifier of relativeImports(source)) {
      const imported = resolve(path, specifier);
      if (imported && !imports.has(imported)) pending.push(imported);
    }
  }
  return imports;
}

/** Tests only: destination objects are immutable, while fixtures reuse process state. */
export function resetFenceScopeCache() {
  destinationCache.clear();
}

const PREFIX = { DEC: 'shared judge', VERIFIER: 'verifier code', GRANT: 'grant policy' };

/** One line per gate: the step that decided, its paths, then what a second device compares. */
export function fenceScopeLine(project, reading) {
  const { answer, reason, tip, base, head, mint, reader, source } = reading;
  const said = answer === 'would-admit' ? `would admit (${reading.why})`
    : answer === 'would-refuse' ? `would refuse: ${reason}`
      : answer === 'unobserved' ? `unobserved: ${reason}` : `not applicable (${reason})`;
  const bound = Object.entries({ T: tip, b: base, c: head, mint, reader, source })
    .filter(([, value]) => value).map(([name, value]) => `${name}=${value}`).join(' ');
  return `[gate] ${project} fence-scope (shadow): ${said}${bound ? ` [${bound}]` : ''}`
    + (reading.note === BOUND_BUILD_NOTE ? ' (experimental: a signed build note binds this untyped row; it is no part of the answer)' : '');
}

/**
 * Whether the native reader refused the signed build note on a sibling row. A held note (an epoch
 * or signature scheme that reader does not know) is absent for every decision, as heldDerivation
 * (gate-evidence.mjs) says of a derivation, so it is not a refusal.
 */
export function signedBuildRefusal(candidate) {
  const cause = candidate?.signedBuildRefused;
  if (cause == null) return null;
  return typeof cause === 'string' && cause.startsWith('held: ') ? null : String(cause);
}

/**
 * Whether an untyped sibling row is bound by its verified signed build note. Read by the fence
 * shadow alone, never by a reuse decision: the note says a key recorded this verdict for this
 * closure and commit, and claims no derivation, so this is not computedBinding's `computed`. A note
 * signed by this workspace's own key says nothing a sibling did, and with no workspace key to
 * compare it is not taken as independent. The note names its own signer, so any process that relays
 * the row can sign with a key of its own (signed_build.rs). The note binds the row only when the
 * roster reads that signer as the row's own device and no other, the device's own key included.
 */
export function signedBuildBinding(candidate, selfId) {
  const refused = signedBuildRefusal(candidate);
  if (refused) return { ok: false, why: `signed build note refused: ${refused}` };
  const signed = candidate?.signedBuild;
  if (!signed || typeof signed !== 'object') return { ok: false, why: 'no verified signed build note on the row' };
  if (candidate.success !== true) return { ok: false, why: 'the row is not green' };
  if (signed.signerBinding !== 'device-key' && signed.signerBinding !== 'self-named') {
    return { ok: false, why: `signer binding ${signed.signerBinding} is not one this reader knows` };
  }
  const read = signed.signerRead;
  if (read?.answer !== 'one-device') return { ok: false, why: `the roster reads the signer as ${read?.answer ?? 'nothing'}` };
  if (typeof candidate.device !== 'string' || !candidate.device || read.device !== candidate.device) {
    return { ok: false, why: 'the signer is another device\'s key than the row\'s own' };
  }
  if (!/^ed01[0-9a-f]{64}$/.test(signed.signer)) return { ok: false, why: 'the signer is not an Ed25519 multikey' };
  if (typeof selfId !== 'string' || !selfId || signed.signer === `ed01${selfId.toLowerCase()}`) {
    return { ok: false, why: 'the note is signed by this workspace\'s own key, or that key is unknown' };
  }
  return { ok: true };
}

/**
 * A marker beside a refusal, never an answer. Ruling 3 of the fence-scope design lets only a signed,
 * typed row stand under crossing code; whether a signed build note is one is not ruled, so the answer
 * stays `would-refuse: substrate, legacy row` and this says the row carried a note that binds it.
 */
export const BOUND_BUILD_NOTE = 'bound-build-note';

/**
 * The most bytes one fence row takes in the reading ledger. The native reader drops a row over 64 KiB
 * whole, and it trims its file to 1 MiB, so a push of many gates must not write rows near that limit.
 */
export const FENCE_ROW_BYTES = 16 * 1024;

/**
 * The native gate-reading ledger refuses fields it does not know (epr-cli flow/reading.rs), so the
 * whole answer is in the row's free-text `step`: answer, deciding paths, then `name=value` pairs
 * for the deciding step, T, b, c, the row's own commit, the reader release and its source commit,
 * and the marker of an experimental note. Every value is percent-encoded. `row(step)` is the
 * serialized row the step goes into: the pairs are always kept, then as many paths as fit that row in
 * FENCE_ROW_BYTES, then `+<count>` for the rest.
 */
export function fenceScopeStep(project, reading, row = step => step) {
  const answer = reading.answer;
  const fields = { step: reading.step, T: reading.tip, b: reading.base, c: reading.head, mint: reading.mint,
    reader: reading.reader, source: reading.source, why: reading.answer === 'unobserved' ? reading.reason : null, note: reading.note };
  const pairs = Object.entries(fields).filter(([, value]) => value)
    .map(([name, value]) => `${name}=${encodeURIComponent(value)}`).join(';');
  const step = listed => `${project}:fence-scope:${answer}:${listed.join(',') || 'none'}:${pairs}`;
  const total = reading.paths.length;
  // A step is ASCII once encoded, so each path adds its own length and a comma.
  let room = FENCE_ROW_BYTES - Buffer.byteLength(row(step([`+${total}`]))) - 1;
  const listed = [];
  for (const path of reading.paths) {
    const encoded = encodeURIComponent(path);
    if ((room -= encoded.length + 1) < 0) break;
    listed.push(encoded);
  }
  return step(listed.length < total ? [...listed, `+${total - listed.length}`] : listed);
}

/** A shadow that was cut or failed: recorded as such, and no reading of the rule. */
export function unobservedFence({ env, head, why }) {
  return { answer: 'unobserved', step: 'unobserved', reason: String(why).slice(0, 300), paths: [], head,
    tip: pushDestination(env.GATE_PUSH_REFS, head) };
}

const objectId = value => typeof value === 'string' && /^[a-f0-9]{40}(?:[a-f0-9]{24})?$/.test(value) && !/^0+$/.test(value);

/**
 * The tip the pushed branch has now, or null. One branch only: with a second one at another commit
 * the strictest answer would have to hold for both, so the whole-push fence stands.
 */
export function pushDestination(refs, head) {
  const branches = String(refs ?? '').split('\n').map(line => line.split(' '))
    .filter(([ref]) => ref.startsWith('refs/heads/'));
  if (!objectId(head) || branches.length !== 1 || branches[0].length !== 3 || branches[0][1] !== head
      || !objectId(branches[0][2])) return null;
  return branches[0][2];
}

/**
 * Whether the gate's closure key certainly binds this path's bytes: the path-bound pieces of
 * closureMaterial (gate-evidence.mjs) and nothing inferred. A step's source globs are left out, so
 * a program they alone cover reads as unkeyed, which refuses.
 */
export function keyedPath(path, inputs, recipe) {
  if (path === 'genesis/orchestrator/run-local-gate.sh' || COMPILER_GATE_INPUTS.includes(path)
      || (Object.hasOwn(RECIPE_PROGRAMS, recipe ?? '') && RECIPE_PROGRAMS[recipe].includes(path))) return true;
  if (inputs.matcher) return inputs.matcher.has(path);
  return inputs.reads?.scope === 'tree' || inputs.dir === '.' || path === inputs.recipePath
    || path.startsWith(`${inputs.dir}/`)
    || Boolean(inputs.reads?.oids?.some(row => typeof row?.path === 'string' && readCovers(row.path, path)));
}

/**
 * A shadow's spawn whose budget cut reads as EBUDGET, never as an answer. The recipe readers keep
 * one result per process and share it with the live fence of the next gate; they leave out exactly
 * this code, so a cut here cannot be remembered as a fact about the repository.
 */
export function cutAsBudget(run) {
  const cut = error => ({ status: null, signal: null, stdout: '', stderr: '',
    error: Object.assign(new Error(error.message), { code: 'EBUDGET' }) });
  return (command, args, options) => {
    try {
      const answer = run(command, args, options);
      return answer?.error?.code === 'ETIMEDOUT' ? cut(answer.error) : answer;
    } catch (error) { return cut(error); }
  };
}

/** Raw `-z` diff text without the named paths. */
export function withoutPaths(text, drop) {
  const fields = String(text ?? '').split('\0');
  let kept = '';
  for (let i = 0; i + 1 < fields.length; i += 2) if (!drop.has(fields[i + 1])) kept += `${fields[i]}\0${fields[i + 1]}\0`;
  return kept;
}

/**
 * The ruled rule for one gate and one push (design section 2.2), as a reading.
 * `inventory(commit, run)` is gateMachineryInventoryAt for the gate; only its `programs` half says
 * what the gate runs. `ordinary(base, run, governed)` is today's per-gate governance check with the
 * governance paths taken out of the diff. `recipe` is a root-just gate's recipe name. `binding(row)`
 * is whether a typed row is bound; `noted(row)` is whether an untyped one carries a signed build note
 * that would bind it, which marks a refusal and changes none.
 */
export function pushFenceReading({ root, env, spawn, head, project, key, inputs, candidates, recipe = null,
  reader, inventory, ordinary, eligible, admit, binding, noted }) {
  const at = { head, tip: pushDestination(env.GATE_PUSH_REFS, head), reader: reader?.cid, source: reader?.commit };
  const refuse = (step, reason, paths = [], extra = {}) =>
    ({ answer: 'would-refuse', step, reason, paths, ...at, ...extra });
  if (!at.tip) return refuse('destination', 'destination unavailable');
  const read = (command, args, options) => spawn(command, args, command !== 'git' ? options : {
    ...options, env: { ...(options?.env ?? process.env), GIT_NO_REPLACE_OBJECTS: '1', GIT_GRAFT_FILE: '/dev/null' },
  });
  function objects(...args) {
    const r = read('git', args, { cwd: root, encoding: 'utf8', maxBuffer: 32 * 1024 * 1024 });
    if (r.error) throw r.error;
    if (r.status !== 0) throw Error('unreadable ' + args[0]);
    return r.stdout;
  }
  at.base = objects('merge-base', at.tip, head).trim();
  if (!objectId(at.base)) return refuse('destination', 'merge base unavailable');
  // A name that is not UTF-8 reads as another name, and rawModes keeps one entry per name, so a range
  // with an undecodable or repeated path is not classed at all.
  const changes = (a, b) => {
    const text = objects('diff', '--raw', '--no-abbrev', '--no-renames', '--ignore-submodules=none', '-z', a, b);
    if (text.includes('\uFFFD')) return { why: 'changed path undecodable' };
    const modes = rawModes(text);
    if (!modes) return { why: 'range unavailable' };
    return Object.keys(modes).length === text.split('\0').length >> 1 ? { modes } : { why: 'changed path listed twice' };
  };
  const { modes, why: unread } = changes(at.base, head);
  if (unread) return refuse('destination', unread);
  const destination = readDestinationFenceScope({ root, ref: at.tip, spawn: read });
  if (!destination.table) {
    return refuse('shared-judge', destination.state === 'absent' ? 'fence table absent at the destination'
      : `fence table at the destination: ${destination.why}`, [FENCE_SCOPE_TABLE]);
  }
  // A module pin or a link is certified by its mode, not its name.
  const classes = diff => Object.entries(diff).map(([path, pair]) => [
    pair.every(mode => ['100644', '100755', '000000'].includes(mode)) ? fenceClass(path, destination) : 'DEC', path]);
  const ruled = classes(modes).filter(([kind]) => kind);
  const names = Object.keys(modes);
  const unclassed = names.filter(path => !fenceClass(path, destination));
  const snapshots = new Map();
  const machinery = id => {
    if (!snapshots.has(id)) snapshots.set(id, inventory(id, read));
    return snapshots.get(id);
  };
  const complete = item => Boolean(item?.programs?.digest && item.programs.lookupInventory && item.bootstrap?.digest
    && ![item.programs, item.bootstrap].some(half => half.unavailable || half.unresolved.length));
  const uncovered = item => {
    const cause = item?.programs?.unresolved?.[0] ?? item?.bootstrap?.unresolved?.[0];
    return `incomplete coverage${cause ? ` (${cause})` : ''}`;
  };
  // The declaration at T names what it certifies; what the inventories saw must agree with it.
  const certifiedIn = (paths, items) => paths.filter(path => items.some(item => item?.bootstrap?.paths?.includes(path)));
  const range = [...new Set([at.base, at.tip, head])];
  const covered = () => {
    const ends = range.map(machinery);
    const missed = certifiedIn(unclassed, ends);
    if (missed.length) return refuse('shared-judge', `${PREFIX.DEC} ${missed[0]}`, missed);
    const open = ends.find(item => !complete(item));
    return open ? refuse('per-gate', uncovered(open), ruled.length ? ruled.map(([, path]) => path) : unclassed.filter(asks)) : null;
  };
  // The inventories cost over a second a commit and gate, so a push that names no governance path
  // pays for them only when a path could be a lookup by its name, or is a file where a directory was.
  const asks = path => destination.lookups(path) || names.some(other => other.startsWith(`${path}/`));
  if (!ruled.length && unclassed.some(asks)) {
    const refusal = covered();
    if (refusal) return refusal;
  }
  // The rule covers a push that touches the governance list, DEC or SUB. Every other keeps today's answer.
  if (!ruled.length) return { answer: 'not-applicable', step: 'trigger', reason: 'no governance path changed', paths: [], ...at };

  // Step 1: the shared judge, and the native code held with it.
  for (const kind of ['DEC', 'VERIFIER', 'GRANT']) {
    const hit = ruled.filter(row => row[0] === kind).map(([, path]) => path);
    if (hit.length) return refuse(kind === 'DEC' ? 'shared-judge' : kind.toLowerCase(), `${PREFIX[kind]} ${hit[0]}`, hit);
  }
  // The reader is checked on every fenced push: a head landed from the candidate must not vouch for itself.
  const crossing = ruled.filter(([kind]) => kind === 'SUB').map(([, path]) => path);
  const over = crossing.length ? 'substrate, ' : '';
  if (!reader || !objectId(reader.commit)) return refuse('reader', `${over}reader provenance unavailable`, crossing);
  if (objects('merge-base', reader.commit, at.tip).trim() !== reader.commit) {
    return refuse('reader', `${over}reader release ${reader.cid} from ${reader.commit} not on the destination`, crossing);
  }
  const matching = candidates.filter(row => row.source === 'sibling' && row.project === project && row.closure === key);
  // A refused build note contests the row on every range, not only where a binding is asked for: the
  // reader holds evidence against it. A held one reads as absent.
  if (!matching.length || matching.some(row => row.success !== true || row.derivationRefused != null || signedBuildRefusal(row))) {
    return refuse('row', 'no uncontested sibling green');
  }
  // Step 2: under a crossing change an unsigned row is out before any other question is asked of it.
  const unbound = row => row.derivation != null ? 'substrate, derivation mismatch' : 'substrate, legacy row';
  const mark = row => (row.derivation == null && noted(row) ? { note: BOUND_BUILD_NOTE } : {});
  const bound = row => row.derivation != null && binding(row);
  if (crossing.length && !matching.some(bound)) return refuse('substrate', unbound(matching[0]), crossing, mark(matching[0]));

  // Step 3: each per-gate path against this gate's own key and the programs its recipe runs.
  const refusal = covered();
  if (refusal) return refusal;
  if (!inputs) return refuse('per-gate', 'incomplete coverage', ruled.map(([, path]) => path));
  const programs = new Set(range.flatMap(id => machinery(id).programs.paths));
  const local = ruled.filter(([kind]) => kind === 'GATE').map(([, path]) => [
    keyedPath(path, inputs, recipe) ? 'K' : programs.has(path) ? 'J' : inputs.reads?.scope === 'paths' ? 'U' : '?', path]);
  for (const [kind, why] of [['J', 'machinery outside the key'], ['?', 'incomplete coverage']]) {
    const hit = local.filter(row => row[0] === kind).map(([, path]) => path);
    if (hit.length) return refuse('per-gate', `${why} ${hit[0]}`, hit);
  }
  // Step 5: everything the push changes beside those paths still meets today's per-gate check.
  const today = ordinary(at.base, read, new Set(ruled.map(([, path]) => path)));
  if (today.changed) return refuse('ordinary', today.why, today.paths ?? []);

  const described = [...crossing.map(path => `S:${path}`), ...local.map(([kind, path]) => `${kind}:${path}`)];
  // Step 4, per row: minted where the shared judge and this gate's programs are the candidate's.
  let last = null;
  for (const row of matching) {
    const mint = row.commit;
    const no = (step, reason, extra) => { last ??= refuse(step, reason, described, { ...(objectId(mint) ? { mint } : {}), ...extra }); };
    if (crossing.length && !bound(row)) { no('substrate', unbound(row), mark(row)); continue; }
    if (!objectId(mint) || read('git', ['cat-file', '-t', mint], { cwd: root, encoding: 'utf8' }).stdout?.trim() !== 'commit') {
      no('mint', `minting commit unavailable ${mint}`);
      continue;
    }
    const diff = changes(mint, head);
    if (diff.why) { no('mint', `row minted across an unreadable range at ${mint}: ${diff.why}`); continue; }
    const since = classes(diff.modes).map(([kind]) => kind);
    if ((crossing.length || since.includes('SUB') || row.derivation != null) && !bound(row)) { no('substrate', unbound(row), mark(row)); continue; }
    const judged = since.some(kind => ['DEC', 'VERIFIER', 'GRANT'].includes(kind));
    const stray = judged ? [] : certifiedIn(Object.keys(diff.modes).filter(path => !fenceClass(path, destination)), [mint, ...range].map(machinery));
    if (stray.length) { no('mint', `row minted under unclassed certified path ${stray[0]}`); continue; }
    if (judged || !complete(machinery(mint)) || machinery(mint).programs.digest !== machinery(head).programs.digest) {
      no('mint', `row minted under different machinery at ${mint}`);
      continue;
    }
    if (!eligible(row, read)) { no('ordinary', 'ordinary reuse checks failed'); continue; }
    const result = admit(row, read);
    if (!result.admit) { no('admission', String(result.reason)); continue; }
    const keyed = local.filter(([kind]) => kind === 'K').map(([, path]) => path);
    const why = [crossing.length && `signed row over substrate: ${crossing[0]}`, keyed.length && `K: ${keyed[0]}`,
      keyed.length < local.length && 'not run or keyed by this gate'].filter(Boolean).join('; ');
    return { answer: 'would-admit', step: crossing.length ? 'substrate' : 'per-gate', why, paths: described,
      reason: 'bound', ...at, mint };
  }
  return last;
}
