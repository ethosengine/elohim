// Fence-scope is a reading beside the existing sibling-governance fence. It decides nothing itself: the
// shadow records it, and the live rule (GATE_FENCE_SCOPE=on, armed by the hook) lets gate-runner.mjs
// take a green by it. Push readings pin the table and the bootstrap declaration to the remote tip.
//
// Every module here runs from the pushed checkout, so a push could change its own judge. The reading
// therefore rests on the native check (gate-fence-answer.mjs), which runs from the device's landed epr:
// without its word that the judge is unchanged, no per-gate reading is made.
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
/** The cause when no native answer was handed over at all, as for a gate run by hand. */
export const NO_NATIVE_ANSWER = 'no native answer';

/** `GATE_FENCE_SCOPE=shadow|off`, default shadow. `on` reads as shadow here; the live rule is fenceLive (gate-runner.mjs). */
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

/** The class the table's own sections give a path, which is all the native check knows of one. */
export function tableClass(path, { table, imports }) {
  if (imports.has(path)) return 'DEC';
  if (matchesAny(table.verifier.globs, path)) return 'VERIFIER';
  if (matchesAny(table.grant.globs, path)) return 'GRANT';
  if (matchesAny(table.substrate.globs, path)) return 'SUB';
  return !matchesAny(table.perGate.globs, path) && matchesAny(table.judge.globs, path)
    && !matchesAny(table.judge.except, path) ? 'DEC' : null;
}

/**
 * The class of one path, or null when no fence question arises for it:
 * DEC, VERIFIER, GRANT, SUB, or GATE (per gate: its own key and machinery decide).
 */
export function fenceClass(path, destination) {
  const ruled = tableClass(path, destination);
  if (ruled) return ruled;
  if (!isSiblingGovernancePath(path) && !destination.certified(path)) return null;
  return matchesAny(destination.table.perGate.globs, path) ? 'GATE' : 'DEC';
}

const plainFile = pair => pair.every(mode => ['100644', '100755', '000000'].includes(mode));

/**
 * What the native answer `judge-unchanged` and this reading of the same table disagree on, or null.
 * Paths the sections do not name are no disagreement: the native check leaves those to the governance
 * list and the bootstrap declaration, which only this side reads.
 */
function disagreement(native, base, modes, destination) {
  if (native.base !== base) return `base ${native.base}`;
  // The native check cannot follow an import floor, and says whole-push for one.
  if (destination.table.judge.importRoots.length) return FENCE_SCOPE_TABLE;
  const crossing = new Set(native.substrate);
  for (const [path, pair] of Object.entries(modes)) {
    const kind = plainFile(pair) ? tableClass(path, destination) : 'DEC';
    if (kind === 'SUB' ? !crossing.delete(path) : kind) return path;
  }
  return crossing.size ? [...crossing][0] : null;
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
  if (result?.status === 0) return String(result.stdout ?? '');
  // `git show` exits the same way for a path the revision lacks and for one it could not read.
  const listed = spawn('git', ['ls-tree', '-z', ref, '--', path], { cwd: root, encoding: 'utf8' });
  if (listed?.status !== 0 || listed.error || listed.stdout !== '') throw new Error(`${path} unreadable at the destination`);
  return null;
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
  const imports = literalImportClosure(table.judge.importRoots, path => gitShow(root, ref, path, spawn));
  return keep({ state: 'read', ref, table, imports, certified: certifiedPaths(gitShow(root, ref, BOOTSTRAP_DECLARATION, spawn)) });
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

/**
 * One short line for a person, or none when the rule had nothing to say. What a second device
 * compares is in the ledger row (fenceScopeStep). A path here is text from the push, so no control,
 * format or line-breaking character of it is printed as itself.
 */
export function fenceScopeLine(project, { answer, reason, why, told, mode = 'shadow' }) {
  // `told`: the hook has printed why there is no native answer, once for the push.
  if (answer === 'not-applicable' || told) return '';
  const said = answer === 'proposed-admit' ? `proposed admit (${why})`
    : answer === 'would-refuse' ? `would refuse: ${reason}` : `unobserved: ${reason}`;
  const shown = (said.length > 240 ? `${said.slice(0, 240)}...` : said)
    .replace(/[\p{C}\p{Zl}\p{Zp}]/gu, char => `\\u{${char.codePointAt(0).toString(16)}}`);
  return `[gate] ${project} fence-scope (${mode}): ${shown}\n`;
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
 * The most bytes one fence row takes in the reading ledger. The native reader drops a row over 64 KiB
 * whole, and it trims its file to 1 MiB, so a push of many gates must not write rows near that limit.
 */
export const FENCE_ROW_BYTES = 16 * 1024;

/** Percent-encoded; a lone surrogate, as a cut error text can end in, is replaced and not thrown on. */
const encoded = value => encodeURIComponent(String(value).toWellFormed());

/**
 * The native gate-reading ledger refuses fields it does not know (epr-cli flow/reading.rs), so the
 * whole answer is in the row's free-text `step`: answer, deciding paths, then `name=value` pairs
 * for the deciding step, T, b, c, the row's own commit, the reader release and its source commit,
 * the native answer, the signed build note an admission rests on, and `mode=live` for a reading of the live rule. Every value is percent-encoded. `row(step)` is the
 * serialized row the step goes into: the pairs are always kept, then as many paths as fit that row in
 * FENCE_ROW_BYTES, then `+<count>` for the rest.
 */
export function fenceScopeStep(project, reading, row = step => step) {
  const answer = reading.answer;
  const fields = { step: reading.step, T: reading.tip, b: reading.base, c: reading.head, mint: reading.mint,
    reader: reading.reader, source: reading.source, native: reading.native,
    why: /^(?:unobserved$|read$|range$|native-)/.test(reading.step) ? reading.reason : null, note: reading.note, mode: reading.mode };
  const pairs = Object.entries(fields).filter(([, value]) => value)
    .map(([name, value]) => `${name}=${encoded(value)}`).join(';');
  const step = listed => `${project}:fence-scope:${answer}:${listed.join(',') || 'none'}:${pairs}`;
  const total = reading.paths.length;
  // A step is ASCII once encoded, so each path adds its own length and a comma.
  let room = FENCE_ROW_BYTES - Buffer.byteLength(row(step([`+${total}`]))) - 1;
  const listed = [];
  for (const path of reading.paths) {
    listed.push(encoded(path));
    if ((room -= listed.at(-1).length + 1) < 0) { listed.pop(); break; }
  }
  return step(listed.length < total ? [...listed, `+${total - listed.length}`] : listed);
}

/** A shadow that was cut or failed: recorded as such, and no reading of the rule. */
export function unobservedFence({ env, head, why }) {
  return { answer: 'unobserved', step: 'unobserved', reason: String(why).slice(0, 300), paths: [], head,
    tip: pushDestination(env.GATE_FENCE_REFS, head) };
}

const objectId = value => typeof value === 'string' && /^[a-f0-9]{40}(?:[a-f0-9]{24})?$/.test(value) && !/^0+$/.test(value);

/**
 * The one branch a push moves, `{ ref, head, tip }`, or null. `refs` is GATE_FENCE_REFS, which the hook makes for
 * this shadow alone: the first two branches of the push as `<ref> <pushed> <destination>`, a deleted one too.
 * The live fence's list (GATE_PUSH_REFS) leaves deletions out, and a push that deletes a branch is not one of
 * dev alone. With a second one at another commit the strictest answer would have to hold for both, so the whole-push fence stands. A new branch has no tip.
 */
export function pushedBranch(refs) {
  const branches = String(refs ?? '').split('\n').map(line => line.split(' '))
    .filter(([ref]) => ref.startsWith('refs/heads/'));
  if (branches.length !== 1 || branches[0].length !== 3) return null;
  const [ref, head, tip] = branches[0];
  return objectId(head) && objectId(tip) ? { ref, head, tip } : null;
}

/** Whether `dev` is the one branch a push names, whatever else its line holds. */
function pushesOnlyDev(refs) {
  const names = String(refs ?? '').split('\n').map(line => line.split(' ')[0]).filter(ref => ref.startsWith('refs/heads/'));
  return names.length === 1 && names[0] === 'refs/heads/dev';
}

/** The tip the pushed branch has now, or null when `head` is not what that branch is moved to. */
export function pushDestination(refs, head) {
  const branch = pushedBranch(refs);
  return branch?.head === head ? branch.tip : null;
}

/**
 * Whether the gate's closure key certainly binds this path's bytes: the path-bound pieces of
 * closureMaterial (gate-evidence.mjs) and nothing inferred. A step's source globs are left out, so
 * a program they alone cover reads as unkeyed, which refuses.
 */
export function keyedPath(path, inputs, recipe) {
  // The key was made without this program's bytes: its object could not be named.
  if (inputs.unnamed?.includes(path)) return false;
  if (path === 'genesis/orchestrator/run-local-gate.sh' || COMPILER_GATE_INPUTS.includes(path)
      || (Object.hasOwn(RECIPE_PROGRAMS, recipe ?? '') && RECIPE_PROGRAMS[recipe].includes(path))) return true;
  if (inputs.matcher) return inputs.matcher.has(path);
  return inputs.reads?.scope === 'tree' || inputs.dir === '.' || path === inputs.recipePath
    || path.startsWith(`${inputs.dir}/`)
    || Boolean(inputs.reads?.oids?.some(row => typeof row?.path === 'string' && readCovers(row.path, path)));
}

/**
 * A shadow's spawn whose budget cut reads as EBUDGET, never as an answer. Another error stays what it is. The recipe readers keep
 * one result per process and share it with the live fence of the next gate; they leave out exactly
 * this code, so a cut here cannot be remembered as a fact about the repository.
 */
export function cutAsBudget(run) {
  const none = error => ({ status: null, signal: null, stdout: '', stderr: '', error });
  const cut = error => none(Object.assign(new Error(error.message), { code: 'EBUDGET' }));
  return (command, args, options) => {
    try {
      const answer = run(command, args, options);
      return answer?.error?.code === 'ETIMEDOUT' ? cut(answer.error) : answer;
    } catch (error) { return ['EBUDGET', 'ETIMEDOUT'].includes(error?.code) ? cut(error) : none(error); }
  };
}

const OID = '(?:[0-9a-f]{40}|[0-9a-f]{64})';
const FILE_MODE = '(?:100644|100755|100664|120000|160000)';
const TREE_RECORD = new RegExp(`^(?:(?:100644|100755|100664|120000) blob|040000 tree|160000 commit) ${OID}\\t[^]+$`);
const RAW_RECORD = new RegExp(`^:(?:000000 ${FILE_MODE} ${OID} ${OID} A|${FILE_MODE} 000000 ${OID} ${OID} D|${FILE_MODE} ${FILE_MODE} ${OID} ${OID} [MT])$`);

/** Whether a tree listing is whole: every record ended, of a shape Git writes, and no path named twice. */
export function wholeListing(args, text) {
  const records = String(text ?? '').split(args.includes('-z') ? '\0' : '\n');
  if (records.pop() !== '') return false;
  const shape = args.includes('--name-only') ? /^[^]+$/ : TREE_RECORD;
  return records.every(record => shape.test(record)) && new Set(records.map(record => record.slice(record.indexOf('\t') + 1))).size === records.length;
}

/** Raw `-z` diff text without the named paths; text that is no such diff is left for its reader to refuse. */
export function withoutPaths(text, drop) {
  if (!rawModes(text)) return text;
  const fields = String(text ?? '').split('\0');
  let kept = '';
  for (let i = 0; i + 1 < fields.length; i += 2) if (!drop.has(fields[i + 1])) kept += `${fields[i]}\0${fields[i + 1]}\0`;
  return kept;
}

const saysNo = text => {
  try {
    const { admit, reason } = JSON.parse(text);
    return admit === false && typeof reason === 'string';
  } catch {
    return false;
  }
};

/**
 * The proposed per-gate rule for one gate and one push (design section 2.2), as a reading.
 * `inventory(commit, run)` is gateMachineryInventoryAt for the gate; only its `programs` half says
 * what the gate runs. `ordinary(base, run, governed, inventoryAt)` is today's per-gate governance check with the
 * governance paths taken out of the diff. `recipe` is a root-just gate's recipe name. `binding(row)`
 * is whether a typed row is bound; `noted(row)` is whether an untyped one is, by a signed build note whose
 * signer is the row's own device (signedBuildBinding; ruling 4 of 2026-12-26). An admission under crossing code
 * that rests on such a note names it, its signer and the signer's roster row. `held(row)` is heldDerivation (gate-evidence.mjs):
 * the native reader could not judge that typed row, so it is absent here as it is for reusableHit.
 * `rewritten(run)` is the live fence's question whether this checkout replaces or grafts commits;
 * `versionLost()` whether a `just --version` failed. The `programs` half compared here is the ruled definition of a gate's
 * machinery (ruling 2 of 2026-12-26). An admission is `proposed-admit` because nothing reuses a green for it.
 *
 * A read that failed is no refusal of one row (design 2.2 step 6): once `unread` holds its cause, this
 * reading admits nothing and every refusal of it is of step `read`. `failed(cut)` is told of each such read, and
 * `cut` says that only time ended it. After the destination is read, any
 * non-zero exit is such a failure, whatever the helper that asked makes of it. A healthy reading has
 * none (0 in 3373 reads over 65 gates, 2026-12-23) but the admission reader's 1, which is its no. In a live reading
 * it is one only where the reader also printed that refusal.
 *
 * `native(facts)` is readFenceAnswer (gate-fence-answer.mjs) for this gate: `{ answer }`, or `{ why }`. It
 * is asked before any per-gate question. The rule's trigger comes first where it can be read; where it
 * cannot, the native word is still owed, and a reading without it is `unobserved`.
 *
 * `ranges(told)` is governanceRanges (gate-evidence.mjs) over the answers that today's fence was given when it decided,
 * each passed through `told(command, args, answer)`, which marks a failed one. They are not asked again: `origin/dev`
 * may have moved since, and then a range that the decision read would be missing here. The merge base with the
 * destination is asked here a second time, on its own: both ends are ids, so no fetch moves it. The rule reads
 * one range, so it speaks only for a push of `dev` alone whose every such range is that one: on another branch an
 * earlier push could have changed the judge, and this one would look clean.
 *
 * `live` is set by the live rule. No answer of the shadow depends on it.
 *
 * Not covered: a rakia selection that exits 0 without a reason it should name, and a `just --version` that
 * exits 0 with empty or damaged text. The live decision trusts the same programs in the same way.
 */
export function pushFenceReading({ root, env, spawn, head, project, key, inputs, candidates, recipe = null,
  reader, inventory, ordinary, ranges: fenced, eligible, admit, binding, noted, held, rewritten, versionLost,
  native = () => ({ why: NO_NATIVE_ANSWER }), live = false, failed = () => {} }) {
  const at = { head, tip: pushDestination(env.GATE_FENCE_REFS, head), reader: reader?.cid, source: reader?.commit, ...(live ? { mode: 'live' } : {}) };
  let unread = null;
  // What follows from a read that failed before is told no second time.
  const lose = why => {
    if (!unread) failed(false);
    return (unread ??= why);
  };
  let strict = false;
  const lost = () => unread ?? (versionLost() ? lose('just --version') : null);
  const refuse = (step, reason, paths = [], extra = {}) => ({ answer: 'would-refuse',
    ...(lost() ? { step: 'read', reason: `a read did not finish: ${unread}`.slice(0, 300) } : { step, reason }), paths, ...at, ...extra });
  const unobserved = (reason, extra = {}) => ({ answer: 'unobserved', step: 'unobserved', reason: reason.slice(0, 300), paths: [], ...at, ...extra });
  // The native word when it ends the reading, else null. It is bound to this push, or it is a cause.
  let heard;
  const nativeEnd = tableBlob => {
    heard = native({ ref: pushedBranch(env.GATE_FENCE_REFS)?.ref ?? null, tip: at.tip, tableBlob });
    if (!heard.answer) {
      // To the live rule a device head that moved is no failed read: it costs this gate and no other one.
      if (live && heard.why === 'reader.cid differs') return refuse('reader', 'the device head is not the release that read the rows');
      return unobserved(heard.why === NO_NATIVE_ANSWER ? heard.why : `native answer: ${heard.why}`, heard.told ? { told: true } : {});
    }
    const { answer, step, why, judge, verifier, grant, checkout } = heard.answer;
    at.native = answer;
    if (answer === 'judge-unchanged') return null;
    const paths = { table: [FENCE_SCOPE_TABLE], 'shared-judge': judge, verifier, grant, checkout }[step];
    return refuse(`native-${step}`, why.slice(0, 300), paths);
  };
  const offDev = pushesOnlyDev(env.GATE_FENCE_REFS) ? null : 'the push is not of refs/heads/dev alone';
  if (!at.tip) return nativeEnd(null) ?? (offDev ? refuse('range', offDev) : refuse('destination', 'destination unavailable'));
  // One question has one answer in a reading, whoever asks it again: a second answer that differs could let one
  // step check what another step did not see. The two commits of a merge base are one question in either order.
  const answers = new Map();
  const once = (command, args, options) => {
    const asked = command === 'git' && args[0] === 'merge-base' && args.length === 3 ? [args[0], ...args.slice(1).sort()] : args;
    const question = JSON.stringify([command, asked, options?.cwd, options?.input, options?.encoding, command === 'git' ? null : options?.env]);
    if (!answers.has(question)) {
      const answer = spawn(command, args, options);
      if (command === 'git' && args[0] === 'ls-tree' && answer?.status === 0 && !wholeListing(args, answer.stdout)) {
        lose('git ls-tree (listing cut, malformed or naming a path twice)');
      }
      answers.set(question, answer);
    }
    return answers.get(question);
  };
  const told = (command, args, answer) => {
    const no = args[0] === 'flow' && args[1] === 'carry' && args[2] === 'admit-verdict' && answer?.status === 1 && (!live || saysNo(answer.stdout));
    if (!answer || answer.error || answer.signal || (strict && answer.status !== 0 && !no)) {
      failed(answer?.error?.code === 'EBUDGET');
      unread ??= `${posix.basename(command)} ${args[0]} (${answer?.error?.message ?? answer?.signal ?? `exit ${answer?.status}`})`;
    }
    return answer;
  };
  const watched = (command, args, options) => told(command, args, once(command, args, options));
  const read = (command, args, options) => watched(command, args, command !== 'git' ? options : {
    ...options, env: { ...(options?.env ?? process.env), GIT_NO_REPLACE_OBJECTS: '1', GIT_GRAFT_FILE: '/dev/null' },
  });
  function objects(...args) {
    const r = read('git', args, { cwd: root, encoding: 'utf8', maxBuffer: 32 * 1024 * 1024 });
    if (r.error) throw r.error;
    if (r.status !== 0) throw Error('unreadable ' + args[0]);
    return r.stdout;
  }
  const tableAtTip = () => {
    const listed = objects('ls-tree', '-z', at.tip, '--', FENCE_SCOPE_TABLE);
    const blob = /^\d+ blob ([0-9a-f]+)\t[^\0]+\0$/.exec(listed)?.[1];
    if (listed && !blob) throw new Error('fence table entry unreadable at the destination');
    return blob ?? null;
  };
  at.base = objects('merge-base', at.tip, head).trim();
  if (!objectId(at.base)) return nativeEnd(tableAtTip()) ?? refuse('destination', 'merge base unavailable');
  // A name that is not UTF-8 reads as another name, and rawModes keeps one entry per name, so a range
  // with an undecodable or repeated path is not classed at all: it counts as a read that failed.
  const ranges = new Map();
  // 16 MiB is the live check's own limit for this read: a range that it cannot read is not read here.
  const changes = (a, b) => {
    const { status, stdout: text } = read('git', ['diff', '--raw', '--no-abbrev', '--no-renames', '--ignore-submodules=none', '-z', a, b],
      { cwd: root, encoding: 'utf8', maxBuffer: 16 * 1024 * 1024 });
    if (status === 0 && text.includes('\uFFFD')) return { why: lose('git diff (changed path undecodable)') };
    const modes = status === 0 && text.split('\0').every((field, i, all) => i % 2 || i === all.length - 1 || RAW_RECORD.test(field)) ? rawModes(text) : null;
    if (!modes) return { why: lose(`range ${a}..${b} unavailable`) };
    if (Object.keys(modes).length !== text.split('\0').length >> 1) return { why: lose('git diff (changed path listed twice)') };
    ranges.set(`${a} ${b}`, { names: Object.keys(modes), text });
    return { modes };
  };
  // The helpers below ask for ranges too. Each range is read once, strictly, by the function above, so a second
  // answer that differs cannot admit. A rename shows under both names.
  const ranged = (command, args, options) => {
    if (command !== 'git' || args[0] !== 'diff') return read(command, args, options);
    const ends = args.slice(-2);
    if (ends.every(objectId) && !ranges.has(ends.join(' '))) changes(...ends);
    const known = ranges.get(ends.join(' '));
    if (known && args[1] === '--raw') return { status: 0, stdout: known.text, stderr: '' };
    if (known && args[1] === '--name-only' && !args.includes('-z')) {
      // The live selector's own read: Git quotes some names there, and spawnSync cuts it at its default
      // 1 MiB, which its warnings count toward too: 64 KiB is kept for them. Where that text may differ
      // from this one, the range has no answer here.
      const stdout = known.names.map(name => `${name}\n`).join('');
      if (stdout.length <= (1024 - 64) * 1024 && !known.names.some(name => /[^ -~]|["\\]/.test(name))) return { status: 0, stdout, stderr: '' };
    }
    lose('git diff (a range that has no full answer)');
    return { status: 1, stdout: '', stderr: '' };
  };
  const { modes, why: unclassable } = changes(at.base, head);
  if (unclassable) return nativeEnd(tableAtTip()) ?? refuse('destination', unclassable);
  const destination = readDestinationFenceScope({ root, ref: at.tip, spawn: read });
  const apart = what => unobserved(`native and script readings disagree: ${what}`);
  // A table this side cannot use is one the native check refuses the whole push for.
  if (!destination.table) return nativeEnd(tableAtTip()) ?? apart(FENCE_SCOPE_TABLE);
  // A module pin or a link is certified by its mode, not its name.
  const classes = diff => Object.entries(diff).map(([path, pair]) => [
    plainFile(pair) ? fenceClass(path, destination) : 'DEC', path]);
  const ruled = classes(modes).filter(([kind]) => kind);
  // The rule covers a push that touches the governance list, DEC or SUB. Every other keeps today's
  // answer, whose per-gate check compares the changed names with the joined inventory itself.
  if (!ruled.length) return { answer: 'not-applicable', step: 'trigger', reason: 'no governance path changed', paths: [], ...at };
  const ended = nativeEnd(tableAtTip());
  if (ended) return ended;
  strict = true;
  // Today's fence also compares from the integration branch. A range it reads and this one does not is not judged here.
  if (offDev) return refuse('range', offDev);
  // Without a green sibling it read none, and the row step below refuses.
  if (candidates.some(row => row.success === true)) {
    const asked = fenced(told);
    // A lost read ends it even where the helper went on to a second name for the branch.
    if (unread || !asked.ranges) return unobserved(`a range of today's fence could not be read: ${unread ?? asked.why}`);
    const other = asked.ranges.find(range => range.base !== at.base || range.head !== head);
    if (other) return refuse('range', `today's fence also compares ${other.base}..${other.head}`);
  }
  // Two independent readings of one judge. Where they differ one of them is wrong, and neither is believed.
  const split = disagreement(heard.answer, at.base, modes, destination);
  if (split) return apart(split);
  const snapshots = new Map();
  const machinery = id => {
    if (!snapshots.has(id)) snapshots.set(id, inventory(id, read));
    return snapshots.get(id);
  };
  const complete = item => Boolean(item?.programs?.digest && item.programs.lookupInventory && item.bootstrap?.digest
    // The joined list adds one finding of its own: the halves saw different bytes for one path.
    && !item.unresolved?.length
    && ![item.programs, item.bootstrap].some(half => half.unavailable || half.unresolved.length));
  // The declaration at T names what it certifies; what the inventories saw must agree with it.
  const stray = (diff, items) => Object.keys(diff).filter(path => !fenceClass(path, destination)
    && items.some(item => item?.bootstrap?.paths?.includes(path)));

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
  // Signed rows first, as reusableHit tries them; the rest keep the order of the store.
  const listed = candidates.filter(row => row.source === 'sibling' && row.project === project && row.closure === key)
    .sort((a, b) => (b.derivation != null) - (a.derivation != null));
  // A held row that is red, or whose build note is refused, is still evidence against the closure.
  const matching = listed.filter(row => row.success !== true || signedBuildRefusal(row) || !held(row));
  // A refused build note contests the row on every range, not only where a binding is asked for: the
  // reader holds evidence against it. A held one reads as absent.
  if (!matching.length || matching.some(row => row.success !== true || row.derivationRefused != null || signedBuildRefusal(row))) {
    return refuse('row', 'no uncontested sibling green');
  }
  // Step 2: under a crossing change an unsigned row is out before any other question is asked of it.
  const unbound = row => row.derivation != null ? 'substrate, derivation mismatch' : 'substrate, legacy row';
  const bound = row => (row.derivation != null ? binding(row) : noted(row));
  if (crossing.length && !matching.some(bound)) return refuse('substrate', unbound(matching[0]), crossing);

  // Step 3: each per-gate path against this gate's own key and the programs its recipe runs.
  const ends = [...new Set([at.base, at.tip, head])].map(machinery);
  const missed = stray(modes, ends);
  if (missed.length) return refuse('shared-judge', `${PREFIX.DEC} ${missed[0]}`, missed);
  const open = ends.find(item => !complete(item));
  if (open || !inputs) {
    const cause = open?.unresolved?.[0] ?? open?.programs?.unresolved?.[0] ?? open?.bootstrap?.unresolved?.[0];
    return refuse(ends.some(item => item?.programs?.unavailable || item?.bootstrap?.unavailable) ? 'read' : 'per-gate', `incomplete coverage${cause ? ` (${cause})` : ''}`, ruled.map(([, path]) => path));
  }
  const programs = new Set(ends.flatMap(item => item.programs.paths));
  const local = ruled.filter(([kind]) => kind === 'GATE').map(([, path]) => [
    keyedPath(path, inputs, recipe) ? 'K' : programs.has(path) ? 'J' : inputs.reads?.scope === 'paths' ? 'U' : '?', path]);
  for (const [kind, why] of [['J', 'machinery outside the key'], ['?', 'incomplete coverage']]) {
    const hit = local.filter(row => row[0] === kind).map(([, path]) => path);
    if (hit.length) return refuse('per-gate', `${why} ${hit[0]}`, hit);
  }
  // Step 5: everything the push changes beside those paths still meets today's per-gate check.
  const today = ordinary(at.base, ranged, new Set(ruled.map(([, path]) => path)), machinery);
  if (today.changed) return refuse('ordinary', today.why, today.paths ?? []);
  if (rewritten(watched)) return refuse('ordinary', 'this checkout replaces or grafts commits');

  const described = [...crossing.map(path => `S:${path}`), ...local.map(([kind, path]) => `${kind}:${path}`)];
  // Step 4, per row: minted where the shared judge and this gate's programs are the candidate's.
  const judge = row => {
    const mint = row.commit;
    const no = (step, reason) => refuse(step, reason, described, objectId(mint) ? { mint } : {});
    if (crossing.length && !bound(row)) return no('substrate', unbound(row));
    if (!objectId(mint)) return no('mint', `minting commit unavailable ${mint}`);
    // Git answers `missing`, silently and with exit 0, only for an object it does not have.
    const kept = read('git', ['cat-file', '--batch-check'], { cwd: root, encoding: 'utf8', input: `${mint}\n` });
    if (kept.status !== 0 || kept.stderr || !(kept.stdout === `${mint} missing\n` || /^[0-9a-f]+ (?:blob|commit|tag|tree) [0-9]+\n$/.test(kept.stdout ?? ''))
        || !kept.stdout.startsWith(`${mint} `)) lose(`cat-file ${mint}`);
    if (!kept.stdout?.startsWith(`${mint} commit `)) return no('mint', `minting commit unavailable ${mint}`);
    const diff = changes(mint, head);
    if (diff.why) return no('mint', `row minted across an unreadable range at ${mint}: ${diff.why}`);
    const since = classes(diff.modes).map(([kind]) => kind);
    const signed = crossing.length > 0 || since.includes('SUB');
    if ((signed || row.derivation != null) && !bound(row)) return no('substrate', unbound(row));
    const judged = since.some(kind => ['DEC', 'VERIFIER', 'GRANT'].includes(kind));
    if (!judged && !complete(machinery(mint))) return no('read', `inventory at ${mint} incomplete`);
    const [late] = judged ? [] : stray(diff.modes, [machinery(mint), ...ends]);
    if (late) return no('mint', `row minted under unclassed certified path ${late}`);
    if (judged || machinery(mint).programs.digest !== machinery(head).programs.digest) {
      return no('mint', `row minted under different machinery at ${mint}`);
    }
    if (!eligible(row, ranged)) return no('ordinary', 'ordinary reuse checks failed');
    const result = admit(row, read);
    // An admission that said nothing readable is a failed read, whatever the program's exit was.
    if (live && result.reason === 'admission-unreadable') lose('the admission of the row (unreadable)');
    if (!result.admit || lost()) return no('admission', String(result.reason));
    // A carried row is admitted by a check that reads whole inventories of its own, which `read` does not see.
    if (result.reason === 'exec-root') return no('admission', 'carried row, which a reading does not judge');
    const keyed = local.filter(([kind]) => kind === 'K').map(([, path]) => path);
    const why = [crossing.length && `signed row over substrate: ${crossing[0]}`, keyed.length && `K: ${keyed[0]}`,
      keyed.length < local.length && 'not run or keyed by this gate'].filter(Boolean).join('; ');
    return { answer: 'proposed-admit', step: crossing.length ? 'substrate' : 'per-gate', why, paths: described,
      reason: 'bound', ...at, mint,
      ...(signed && row.derivation == null ? { note: row.signedBuild.note, signer: row.signedBuild.signer, rosterRow: row.signedBuild.signerRead.rowCid } : {}) };
  };
  // Only a refusal decided from finished reads tries the next row. The selector, admission and a typed
  // row's binding do not say whether they could read, so their first no ends the reading.
  let first = null;
  for (const row of matching) {
    const said = judge(row);
    if (said.answer === 'proposed-admit' || (said.step !== 'mint' && (said.step !== 'substrate' || row.derivation != null))) return said;
    first ??= said;
  }
  return first;
}
