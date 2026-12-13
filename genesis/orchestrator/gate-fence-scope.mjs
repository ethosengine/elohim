// Fence-scope is a reading beside the existing sibling-governance fence. It never supplies a
// candidate, changes a decision, or changes a closure key. Its classification and the judge's
// transitive JS import closure are read from the destination tip, so candidate bytes cannot bless
// themselves. The first landing therefore holds: its destination has no table yet.
//
// Before ON:
// - the classifier and table run from the destination or an admitted installed binary, never the candidate module;
// - the destination is the push's actual remote ref, not local origin/dev;
// - classify actor.rs (channel_standing, revocation), the epr-rea SidecarFlowStore shape, the native key derivation, eprfs-peer key.rs, rules.rs, steward_scope.rs and head_table.rs, and the hook, the justfile recipes and push-changed-files.sh;
// - a commit field on the ledger row, and rows on the stopped, slot-busy and exception paths;
// - a test of a candidate that edits the table or the module.

import { posix } from 'node:path';
import { deviceEprResolution } from './device-epr.mjs';
import { classifyChange } from './gate-grade.mjs';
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

/** The existing native gate-reading ledger carries the answer and exact deciding paths. */
export function fenceScopeStep(project, reading) {
  const paths = reading.paths.length
    ? reading.paths.map(path => encodeURIComponent(path)).join(',')
    : 'none';
  return `${project}:fence-scope:${reading.answer}:${paths}`;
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
