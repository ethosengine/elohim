// Fence-scope is a reading beside the existing sibling-governance fence. It never supplies a
// candidate or changes a decision. Push readings pin the table and imports to
// the remote tip. Enforcement would also require an independently installed
// classifier and a reconciled ledger of skipped and interrupted observations.

import { posix } from 'node:path';
import { deviceEprResolution } from './device-epr.mjs';
import { classifyChange, rawModes } from './gate-grade.mjs';
import { isSiblingGovernancePath } from './gate-governance-paths.mjs';
import { isReadPattern, readCovers } from './gate-input-audit.mjs';
import { stripFunctionSuffix } from './gate-inputs.mjs';

export const FENCE_SCOPE_TABLE = 'genesis/orchestrator/gate-fence-scope.json';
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

export function parseFenceScopeTable(text) {
  let value;
  try { value = JSON.parse(text); } catch { throw new Error('fence-scope table is not JSON'); }
  if (value?.version !== 1) throw new Error('fence-scope table version is not 1');
  const table = {
    version: 1,
    judge: {
      importRoots: strings(value?.judge?.importRoots, 'judge.importRoots'),
      exact: strings(value?.judge?.exact, 'judge.exact'),
    },
    keyed: { exact: strings(value?.keyed?.exact, 'keyed.exact') },
    substrate: {
      prefixes: strings(value?.substrate?.prefixes, 'substrate.prefixes'),
      exact: strings(value?.substrate?.exact, 'substrate.exact'),
    },
  };
  if (!table.judge.exact.includes(FENCE_SCOPE_TABLE)) {
    throw new Error('fence-scope table does not classify itself as J');
  }
  return table;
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
  if (result?.error?.code === 'EBUDGET') throw result.error;
  return result?.status === 0 ? String(result.stdout ?? '') : null;
}

const destinationCache = new Map();

/** The destination's table and import closure. Missing table is a distinct, fail-closed state. */
export function readDestinationFenceScope({
  root, ref = FENCE_SCOPE_DESTINATION, spawn,
}) {
  const cacheKey = `${root}\0${ref}`;
  if (destinationCache.has(cacheKey)) return destinationCache.get(cacheKey);
  const text = gitShow(root, ref, FENCE_SCOPE_TABLE, spawn);
  if (text === null) {
    const absent = { state: 'absent', ref, table: null, imports: new Set() };
    destinationCache.set(cacheKey, absent);
    return absent;
  }
  const table = parseFenceScopeTable(text);
  const imports = literalImportClosure(table.judge.importRoots, path => gitShow(root, ref, path, spawn));
  const read = { state: 'read', ref, table, imports };
  destinationCache.set(cacheKey, read);
  return read;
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

const unknownJudge = path =>
  /^genesis\/orchestrator\/gate-[^/]*\.mjs$/.test(path)
  || /^genesis\/orchestrator\/suite-[^/]*$/.test(path);

// Over-approximate globs by their literal parent. A wildcard in the first
// component can reach the whole tree. Basename walks have their own grammar.
function couldRead(pattern, path) {
  if (typeof pattern !== 'string' || !pattern || pattern.includes('\\') ||
      posix.normalize(pattern) !== pattern || pattern.startsWith('/') || pattern.startsWith('..')) return true;
  if (isReadPattern(pattern)) return path.split('/').includes(pattern.slice(3));
  const parts = pattern.split('/');
  const wildcard = parts.findIndex(part => /[^a-zA-Z0-9_.-]/.test(part));
  return readCovers(wildcard < 0 ? pattern : parts.slice(0, wildcard).join('/') || '.', path);
}

// A missing audit, suite inventory or whole-tree key proves no exclusion.
function unrelatedDocument(path, inputs, modes) {
  if (!path.endsWith('.md') || path.includes('\uFFFD') || path.split('/').includes('.epr-meta')) return false;
  const pair = modes?.[path];
  if (!Array.isArray(pair) || pair.length !== 2 || !pair.includes('100644') ||
      !pair.every(mode => mode === '100644' || mode === '000000')) return false;
  if (classifyChange({ base: true, files: [path], modes },
    { isGovernance: isSiblingGovernancePath }).cls !== 'documentation') return false;
  const { dir, recipePath, reads, sources, steps, gate } = inputs ?? {};
  if (reads?.scope !== 'paths' || !Array.isArray(reads.oids) ||
      !Array.isArray(sources) || !Array.isArray(steps) || !steps.length) return false;
  if (couldRead(dir, path) || couldRead(recipePath, path) ||
      sources.some(source => couldRead(source, path)) ||
      reads.oids.some(row => couldRead(row?.path, path))) return false;
  for (const declaration of gate ? [...steps, gate] : steps) {
    if (!Array.isArray(declaration?.sources) || declaration.sources.some(p => couldRead(p, path))) return false;
    const programs = declaration.buildProcess ?? [];
    if (!Array.isArray(programs) || programs.some(p => typeof p !== 'string' ||
      couldRead(stripFunctionSuffix(p), path))) return false;
  }
  return true;
}

/** J wins over K and S: an R1 file remains judge material even inside the substrate tree. */
export function classifyFencePath(path, { table, imports = new Set() }, inputs, modes) {
  if (imports.has(path) || table.judge.exact.includes(path) || unknownJudge(path)) return 'J';
  if (table.keyed.exact.includes(path)) return 'K';
  if (table.substrate.exact.includes(path)
      || table.substrate.prefixes.some(prefix => path.startsWith(prefix))) return 'S';
  return unrelatedDocument(path, inputs, modes) ? null : 'J';
}

const matchingGreen = (candidate, project, key) => candidate?.source === 'sibling'
  && candidate.success === true && candidate.project === project && candidate.closure === key;

/** Pure classification of one observed sibling read and one push range. */
export function evaluateFenceScope({
  project, key, paths = [], candidates = [], destination, readerAdmitted = false, inputs, modes,
}) {
  if (candidates.length === 0) return null;
  if (!candidates.some(candidate => matchingGreen(candidate, project, key))) {
    return { answer: 'no-sibling-green', paths: [], reason: null };
  }
  if (destination.state === 'absent') {
    return { answer: 'would-refuse', paths: [FENCE_SCOPE_TABLE], reason: 'table-absent' };
  }
  const classified = paths.map(path => ({ path, cls: classifyFencePath(path, destination, inputs, modes) }))
    .filter(row => row.cls);
  const judges = classified.filter(row => row.cls === 'J');
  if (judges.length) {
    return { answer: 'would-refuse', paths: judges.map(row => row.path), reason: 'judge' };
  }
  const substrate = classified.filter(row => row.cls === 'S');
  if (substrate.length && !readerAdmitted) {
    return {
      answer: 'would-refuse', paths: substrate.map(row => row.path),
      reason: 'substrate-reader-not-admitted',
    };
  }
  if (classified.length === 0) return { answer: 'not-applicable', paths: [], reason: null };
  return { answer: 'would-admit', paths: classified.map(row => row.path), reason: 'key-unchanged' };
}

export function fenceScopeLine(project, reading) {
  const prefix = `[gate] ${project} fence-scope (shadow): `;
  if (reading.head) {
    return prefix + (reading.answer === 'would-admit' ? 'would admit ' : 'would refuse: ') + JSON.stringify(reading)
      + (reading.reason === BOUND_BUILD_NOTE ? ' (rests on a signed build note, not a typed derivation: not counted toward CD-fence-scope until the steward rules)' : '');
  }
  if (reading.reason === 'table-absent') return `${prefix}table absent at destination; the fence holds`;
  if (reading.reason === 'range-unavailable') return `${prefix}would refuse: governance range unavailable; the fence holds`;
  if (reading.answer === 'no-sibling-green') return `${prefix}no sibling green to judge`;
  if (reading.answer === 'not-applicable') return `${prefix}not applicable (no governance path changed)`;
  if (reading.answer === 'would-refuse') {
    const why = reading.reason === 'substrate-reader-not-admitted'
      ? ' (the verdict reader is not an admitted store release)'
      : '';
    return `${prefix}would refuse: J path ${reading.paths[0]}${why}`;
  }
  return `${prefix}would admit a sibling green (the push changes only S/K paths, first: ${reading.paths[0]}; key unchanged)`;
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
 * the row can sign with a key of its own (signed_build.rs). The note binds the row only when that
 * signer reads as the row's own device: its device key, or a key the roster binds to it alone.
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
  if (signed.signerBinding !== 'device-key') {
    const read = signed.signerRead;
    if (read?.answer !== 'one-device') return { ok: false, why: `the signer names itself and the roster reads it as ${read?.answer ?? 'nothing'}` };
    if (typeof candidate.device !== 'string' || !candidate.device || read.device !== candidate.device) {
      return { ok: false, why: 'the signer is another device\'s key than the row\'s own' };
    }
  }
  if (!/^ed01[0-9a-f]{64}$/.test(signed.signer)) return { ok: false, why: 'the signer is not an Ed25519 multikey' };
  if (typeof selfId !== 'string' || !selfId || signed.signer === `ed01${selfId.toLowerCase()}`) {
    return { ok: false, why: 'the note is signed by this workspace\'s own key, or that key is unknown' };
  }
  return { ok: true };
}

/**
 * The reason of an admit that rests on a sibling's signed build note and not on a typed derivation.
 * Ruling 3 of the fence-scope design speaks of a signed, typed row; whether a build note is one is
 * not ruled. So the line says it is not counted toward CD-fence-scope, and the ledger's step
 * carries its own answer.
 */
export const BOUND_BUILD_NOTE = 'bound-build-note';

/** The existing native gate-reading ledger carries the answer and exact deciding paths. */
export function fenceScopeStep(project, reading) {
  const paths = reading.paths.length
    ? reading.paths.map(path => encodeURIComponent(path)).join(',')
    : 'none';
  const answer = reading.reason === BOUND_BUILD_NOTE ? `${reading.answer}-${BOUND_BUILD_NOTE}` : reading.answer;
  return `${project}:fence-scope:${answer}:${paths}`;
}

/**
 * Read and classify one shadow. Off and an unobserved sibling channel perform no read or spawn.
 * `range` is supplied by gate-runner's bounded, cached push-range reader.
 */
export function fenceScopeShadow({
  project, key, range, candidates, root, env = process.env, spawn, inputs,
  resolveReader = deviceEprResolution,
}) {
  if (fenceScopeMode(env) === 'off' || !Array.isArray(candidates) || candidates.length === 0) return null;
  const destination = readDestinationFenceScope({ root, spawn });
  if (destination.state === 'read' && (!range?.base || range?.unavailable)) {
    return {
      answer: 'would-refuse', paths: ['<governance-range-unavailable>'],
      reason: 'range-unavailable',
    };
  }
  let readerAdmitted = false;
  if (destination.state === 'read') {
    const hasSubstrate = (range?.files || []).some(path =>
      classifyFencePath(path, destination) === 'S');
    if (hasSubstrate) readerAdmitted = resolveReader({ env, warn: () => {} }).source === 'head';
  }
  return evaluateFenceScope({
    project, key, paths: range?.files || [], candidates, destination, readerAdmitted, inputs, modes: range?.modes,
  });
}

const objectId = value => typeof value === 'string' && /^[a-f0-9]{40}(?:[a-f0-9]{24})?$/.test(value) && !/^0+$/.test(value);

export function pushDestination(refs, head) {
  const matches = String(refs ?? '').split('\n').map(line => line.split(' '))
    .filter(([ref, candidate]) => ref.startsWith('refs/heads/') && candidate === head);
  if (!objectId(head) || matches.length !== 1 || matches[0].length !== 3 || !objectId(matches[0][2])) return null;
  return matches[0][2];
}

export function scopeClass(path, destination, machinery, inputs, modes) {
  if (path.startsWith('.husky/') || path === FENCE_SCOPE_TABLE || destination.imports.has(path)
      || /(?:^|\/)(?:push-changed-files\.sh|gate-bootstrap-inventory\.json|pool-policy\.json|build-manifest\.json)$/.test(path)
      || modes[path]?.some(mode => !['100644', '100755', '000000'].includes(mode))) return 'D';
  // Include the verifier's crate and native peer dependencies conservatively.
  if (/^(?:elohim\/(?:eprfs|epr-rea|epr|epr-index|elohim-live-session|placement|ark|elohim-settings)|crates\/(?:elohim-address|seam-contracts|elohim-host-contract|consent-grant|elohim-blob-store)|bridges\/did)\//.test(path)
      || destination.table.substrate.exact.includes(path)
      || destination.table.substrate.prefixes.some(prefix => path.startsWith(prefix))) return 'S';
  if (destination.table.judge.exact.includes(path) || unknownJudge(path)) return 'D';
  const program = machinery.has(path);
  if (!program && isSiblingGovernancePath(path)) return 'D';
  if (!inputs) return 'J';
  if (inputs.matcher) return inputs.matcher.has(path) ? 'K' : program ? 'J' : 'U';
  const declarations = [...(inputs.steps ?? []), inputs.gate].filter(Boolean);
  const keyed = [...(inputs.sources ?? []), ...declarations.flatMap(step => step.sources ?? [])];
  if (inputs.reads?.scope === 'tree' || path === inputs.recipePath ||
      path.startsWith(inputs.dir + '/') || keyed.some(pattern => couldRead(pattern, path)) ||
      inputs.reads?.oids?.some(row => couldRead(row.path, path))) return 'K';
  if (declarations.some(step => step.buildProcess?.some(p => couldRead(stripFunctionSuffix(p), path)))) return 'J';
  if (program || inputs.reads?.scope !== 'paths' || !Array.isArray(inputs.reads.oids)) return 'J';
  return 'U';
}

export function pushFenceReading({ root, env, spawn, head, project, key, inputs, candidates,
  reader, inventory, eligible, admit, binding }) {
  const tip = pushDestination(env.GATE_PUSH_REFS, head);
  const refuse = (reason, paths = []) => ({ answer: 'would-refuse', reason, paths, head, tip });
  if (!tip) return refuse('destination unavailable');
  const read = (command, args, options) => spawn(command, args, command !== 'git' ? options : {
    ...options, env: { ...(options?.env ?? process.env), GIT_NO_REPLACE_OBJECTS: '1', GIT_GRAFT_FILE: '/dev/null' },
  });
  function objects(...args) {
    const r = read('git', args, { cwd: root, encoding: 'utf8', maxBuffer: 32 * 1024 * 1024 });
    if (r.error || r.status !== 0) throw Error('unobserved ' + args[0]);
    return r.stdout;
  }
  const base = objects('merge-base', tip, head).trim();
  if (!objectId(base)) return refuse('merge base unavailable');
  const changes = (a, b) => rawModes(objects('diff', '--raw', '--no-abbrev', '--no-renames',
    '--ignore-submodules=none', '-z', a, b));
  const modes = changes(base, head);
  if (!modes) return refuse('range unavailable');
  const destination = readDestinationFenceScope({ root, ref: tip, spawn: read });
  if (!destination.table) return refuse('table-absent', [FENCE_SCOPE_TABLE]);
  const paths = Object.keys(modes);
  const shared = paths.filter(p => p.startsWith('.husky/') || p === FENCE_SCOPE_TABLE ||
    destination.imports.has(p) || p === 'genesis/orchestrator/gate-bootstrap-inventory.json');
  if (shared.length) return refuse('shared judge', shared);
  const snapshots = new Map();
  const at = id => {
    if (!snapshots.has(id)) snapshots.set(id, inventory(id, read));
    return snapshots.get(id);
  };
  const ends = [...new Set([base, tip, head])].map(at);
  const complete = item => item.digest && item.lookupInventory && !item.unavailable && !item.unresolved.length;
  if (!ends.every(complete) || !inputs) return refuse('incomplete machinery coverage', paths);
  const programs = new Set(ends.flatMap(item => item.paths));
  const classes = paths.map(p => [scopeClass(p, destination, programs, inputs, modes), p]);
  const described = classes.map(([kind, path]) => kind + ':' + path);
  if (classes.some(([kind]) => kind === 'D')) return refuse('shared judge', described);
  if (classes.some(([kind]) => kind === 'J')) return refuse('machinery outside key', described);
  if (!reader || !objectId(reader.commit) ||
      objects('merge-base', reader.commit, tip).trim() !== reader.commit) return refuse('reader provenance unavailable', described);
  const matching = candidates.filter(row => row.source === 'sibling' && row.project === project && row.closure === key);
  // A refused build note contests the row on every range, not only where a binding is asked for: the
  // reader holds evidence against it. A held one reads as absent.
  if (!matching.length || matching.some(row => row.success !== true || row.derivationRefused != null || signedBuildRefusal(row))) {
    return refuse('no uncontested sibling green', described);
  }
  const reasons = [];
  const crossing = classes.some(([kind]) => kind === 'S');
  for (const row of matching) {
    const mint = row.commit;
    if (!objectId(mint) || read('git', ['cat-file', '-t', mint], { cwd: root, encoding: 'utf8' }).stdout?.trim() !== 'commit') {
      reasons.push('minting commit unavailable');
      continue;
    }
    const diff = changes(mint, head);
    const mintedClasses = diff && Object.keys(diff).map(p => scopeClass(p, destination, programs, inputs, diff));
    const mustBind = crossing || mintedClasses?.includes('S') || row.derivation;
    if (mustBind && !binding(row)) {
      reasons.push(row.derivation ? 'derivation mismatch' : 'legacy crossing');
      continue;
    }
    const minted = at(mint);
    if (!complete(minted) || minted.digest !== at(head).digest || !diff ||
        mintedClasses.some(kind => ['D', 'J'].includes(kind))) {
      reasons.push('different minting machinery');
      continue;
    }
    if (!eligible(row, read)) { reasons.push('ordinary reuse checks failed'); continue; }
    const result = admit(row, read);
    if (!result.admit) { reasons.push(result.reason); continue; }
    return { answer: 'would-admit', paths: described, reason: mustBind && !row.derivation ? BOUND_BUILD_NOTE : 'bound',
      head, tip, mint, reader: reader.cid };
  }
  return refuse(reasons.join(', '), described);
}
