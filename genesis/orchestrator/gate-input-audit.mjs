#!/usr/bin/env node
// Static hints for repository reads outside a gate's declared input closure.
// This is deliberately not a Rust compiler: unrecognized transformations and
// repository walks need explicit gate-reads declarations or remain unresolved.

import { spawnSync } from 'child_process';
import { readFileSync } from 'fs';
import { dirname, matchesGlob, posix, relative, resolve } from 'path';
import { fileURLToPath } from 'url';
import { pythonReads } from './gate-python-reads.mjs';
import { recipeBody, recipeReader } from './gate-read-recipe.mjs';
import { loadGateRegistry } from './pipeline-registry.mjs';

/**
 * A repository-wide basename read: `**\/<name>` names every tracked file whose last path segment
 * is exactly `<name>` (for example every `.epr-meta` manifest). It is the only wildcard a
 * gate-reads declaration may carry; it lets a walk over one file kind leave tree scope.
 */
/**
 * Gate projects whose recipe runs tests this audit cannot read (it scans Rust only): their closure
 * keys on the whole commit tree, whatever Rust read set their cargo workspace has. E9 (review of
 * E7): orchestrator declares the eprfs workspace only to build its EPR_BIN, while its recipe runs a
 * node, python and shell suite whose reads span the repository (every build-manifest.json through the
 * registry tests, every .rs through the REAL read-set tests, .husky, scripts/ci, genesis/scripts/ci,
 * app/elohim-app/scripts/__tests__, ...); keyed on eprfs's Rust reads, a change to one of them could
 * reuse a green the suite never judged.
 * E11: the suite declares those reads itself. orchestrator runs only the files that name every
 * read, in a view holding only those bytes (suite-run.mjs), and keys on their union
 * (SUITE_READ_LISTS); the files whose reads cannot be named, the python suites and the Jenkins
 * lint run in orchestrator-tree, which keeps the whole-tree key.
 */
export const UNAUDITED_RECIPE_PROJECTS = Object.freeze(['orchestrator-tree']);

/**
 * A reader of this device's head epr declares it (finding 6, ruled 2026-12-06), as a gate-reads
 * declaration does: a test file whose assertions read the real head, or a recipe that hands the head
 * to its tests, carries this marker, and a gate running it keys the head epr's CID. The declaration
 * is checked by observation, not by a scan: the gate runner records each read of the head during the
 * recipe (device-epr.mjs DEVICE_EPR_READS_ENV) and turns a gate red that read it undeclared.
 */
export const DEVICE_EPR_MARKER = 'gate-reads: device-epr-head';

/** Whether text declares itself a reader of the device head epr. */
export function declaresDeviceEpr(text) {
  return String(text ?? '').includes(DEVICE_EPR_MARKER);
}

/**
 * The files under `dir` at `commit` that declare DEVICE_EPR_MARKER, in path order. `named`, when
 * given (a suite list's named files), narrows to those the gate runs. One grep; a grep that cannot
 * answer throws, and the caller refuses that gate's evidence.
 */
export function deviceEprReaders({ root, commit, dir, named = null, spawn = spawnSync }) {
  const r = spawn('git', ['grep', '-l', '-F', DEVICE_EPR_MARKER, commit, '--', dir === '.' ? '.' : dir],
    { cwd: root, encoding: 'utf8', maxBuffer: 1 << 26 });
  if (r?.status !== 0 && r?.status !== 1) {
    throw new Error(`device-epr reader scan failed: ${String(r?.stderr || `exit ${r?.status}`).trim().split('\n')[0]}`);
  }
  return String(r.stdout || '').split('\n').filter(Boolean)
    .map(line => line.slice(line.indexOf(':') + 1))
    .filter(path => !path.endsWith('gate-input-audit.mjs') && !path.endsWith('gate-input-audit.test.mjs'))
    .filter(path => !named || named.has(path))
    .sort();
}

/** Gate projects whose suite declares its own reads, by the repo-relative path of the list. */
export const SUITE_READ_LISTS = Object.freeze({ orchestrator: 'genesis/orchestrator/suite-reads.json' });

/**
 * Reads every named-side run makes besides the ones the list declares: what shapes the
 * node_modules the view copies (the lock, the workspace, the root manifest's overrides, and
 * .npmrc's hoisting, which a bare import resolves through).
 */
export const SUITE_IMPLICIT_READS = Object.freeze(['.npmrc', 'package.json', 'pnpm-lock.yaml', 'pnpm-workspace.yaml']);

/**
 * The read set of a suite list's named side, in readSet's shape: every declared read, every named
 * test file outside the list's own directory (inside it, the project tree keys it), and the
 * implicit reads. Null when the text is not a list, so the key falls back to the whole tree.
 * suite-run.mjs builds the named half's view from this same set, so the view is never wider.
 */
export function suiteReadSet(text, listPath) {
  let list;
  try { list = JSON.parse(text); } catch { return null; }
  if (!Array.isArray(list?.groups)) return null;
  const dir = posix.dirname(listPath);
  const paths = new Set(SUITE_IMPLICIT_READS);
  for (const group of list.groups) {
    for (const entry of group.files || []) {
      if (entry.tree) continue;
      if (!Array.isArray(entry.reads) || typeof entry.file !== 'string') return null;
      const file = posix.normalize(posix.join(dir, entry.file));
      if (!(file === dir || file.startsWith(`${dir}/`))) paths.add(file);
      for (const read of entry.reads) paths.add(read);
    }
  }
  return { paths: [...paths].sort(), unresolved: [] };
}

export function isReadPattern(path) {
  return /^\*\*\/[^/*\\]+$/.test(path);
}

/** Does a read (exact path, directory prefix, `.`, or `**\/<name>`) cover a repo-relative file? */
export function readCovers(read, file) {
  if (read === '.') return true;
  if (isReadPattern(read)) {
    const name = read.slice(3);
    return file === name || file.endsWith(`/${name}`);
  }
  return file === read || file.startsWith(`${read}/`);
}

/**
 * Deliberately simpler than full glob syntax: a terminal /** is a subtree; otherwise exact.
 * Manifest `sources` globs also drive CI dispatch, so a basename read is NOT a source glob here —
 * reads are matched by readCovers.
 */
export function globCovers(glob, path) {
  if (glob === '**') return true;
  if (!glob.endsWith('/**')) return glob === path;
  const prefix = glob.slice(0, -3);
  return path === prefix || path.startsWith(`${prefix}/`);
}

/** Reject exhaust in declared sources, recipe path references, or audited reads.
 * Include prospective names as well as today's files: a newly named ledger must
 * not evade the promise just because it hasn't been written yet.
 */
export function exhaustInputs({ exhaust, files = [], sources = [], reads = [], recipe = '' }) {
  const references = [...recipe.replace(/^\s*#.*$/gm, '').matchAll(/\.claude\/data(?:\/[\w.*?{}[\]/-]+)?/g)]
    .map(match => match[0]);
  const inputs = [...sources, ...reads, ...references];
  const candidates = [...files, ...exhaust, ...inputs].map(path => path.replace(/\*\*/g, 'probe').replace(/[?*]/g, 'probe'));
  // A basename read can name a future ledger without its directory prefix.
  candidates.push(...reads.filter(isReadPattern).map(path => `.claude/data/${path.slice(3)}`));
  const excluded = candidates.filter(path => exhaust.some(pattern => matchesGlob(path, pattern)));
  return [...new Set(inputs.filter(input => excluded.some(path =>
    globCovers(input, path) || matchesGlob(path, input) || readCovers(input.replace(/\/\*\*$/, ''), path))))];
}

/**
 * Station Attest-narrow-cargo-reads, in shadow: the dependency crate whose whole tree the large cargo
 * gates key on, and the two entries its proposed narrower read keeps. No key a decision reads uses it.
 */
export const NARROW_CRATE = 'elohim/eprfs/device-runtime';
const NARROW_KEEP = Object.freeze(['src/**', 'Cargo.toml']);

/** The narrowed read's globs for a crate: `<crate>/src/**` and `<crate>/Cargo.toml`. */
export const narrowKeep = crate => NARROW_KEEP.map(entry => `${crate}/${entry}`);

/** Does a gate project declare `crate` whole in `globs` without owning it (its own gate never narrows)? */
export function narrowApplies(project, globs, crate = NARROW_CRATE) {
  const owns = project.dir === '.' || crate === project.dir || crate.startsWith(`${project.dir}/`)
    || project.dir.startsWith(`${crate}/`);
  const audited = !SUITE_READ_LISTS[project.name] && !UNAUDITED_RECIPE_PROJECTS.includes(project.name);
  return Boolean(project.run?.cargo) && audited && !owns && (globs || []).some(glob => globCovers(glob, `${crate}/probe`));
}

/**
 * `globs` with `crate` narrowed to narrowKeep. A `<crate>/**` glob is replaced; a wider `<dir>/**` is
 * written out as `dir`'s other entries at that commit (`files`, every tracked path), so everything beside
 * the crate stays matched. `also` are the crate's files the gate's recipe reads besides (exact paths).
 * Throws, narrowing nothing, for a glob it cannot split exactly.
 */
export function narrowGlobs(globs, { crate = NARROW_CRATE, files, also = [] }) {
  const unwritable = also.find(path => /[*?[\]{}!\\]/.test(path));
  if (unwritable) throw new Error(`the file ${unwritable} cannot be written as a glob`);
  const keep = [...narrowKeep(crate), ...also];
  const all = [...files];
  const inCrate = all.filter(file => file.startsWith(`${crate}/`));
  const out = new Set();
  for (const glob of globs) {
    if (!globCovers(glob, `${crate}/probe`)) {
      const outside = !glob.startsWith('!') && inCrate.find(file =>
        !keep.some(kept => globCovers(kept, file)) && matchesGlob(file, glob));
      if (outside) throw new Error(`the glob ${glob} matches ${outside} and cannot be split`);
      out.add(glob);
      continue;
    }
    // Walk from the glob's own directory down to the crate, keeping every sibling on the way.
    let dir = glob === '**' ? '' : glob.slice(0, -3);
    while (dir !== crate) {
      const prefix = dir ? `${dir}/` : '';
      const next = crate.slice(prefix.length).split('/')[0];
      for (const file of all) {
        if (!file.startsWith(prefix)) continue;
        const [entry, ...rest] = file.slice(prefix.length).split('/');
        if (entry === next) continue;
        if (/[*?[\]{}!\\]/.test(entry)) throw new Error(`the entry ${prefix}${entry} cannot be written as a glob`);
        out.add(rest.length ? `${prefix}${entry}/**` : `${prefix}${entry}`);
      }
      dir = `${prefix}${next}`;
    }
    for (const kept of keep) out.add(kept);
  }
  return [...out];
}

/** Whether a recipe's text runs `cargo fmt --all`, which formats every local path dependency's targets. */
export function formatsPathDependencies(text) {
  return /\bcargo\s+fmt\b(?:(?!:::|\s--\s|[\n;|&]).)*\s--all(?=\s|$)/m.test(String(text ?? '').replace(/\\\n\s*/g, ' '));
}

/**
 * The files `cargo fmt --all` reads from the crate at `start`, among `files` (every tracked path): each
 * Rust file, manifest (its edition and targets) and rustfmt configuration of every package it formats, the
 * manifest of each workspace those belong to, and a configuration above one. It
 * formats every local path dependency, and with each one every member of that one's workspace, and theirs
 * (cargo-fmt's get_targets_recursive over `cargo metadata --no-deps`). Read from the manifests' text, wide
 * where text cannot decide: every `path =` that leads to a package counts, whatever table holds it, and
 * every Rust file of a package counts, a target or not. A file belongs to the nearest package above it.
 */
export function formattedFiles({ files, start, read }) {
  const tracked = files instanceof Set ? files : new Set(files);
  const manifestOf = dir => (dir === '.' ? 'Cargo.toml' : `${dir}/Cargo.toml`);
  const texts = new Map();
  const textOf = dir => {
    if (!texts.has(dir)) texts.set(dir, tracked.has(manifestOf(dir)) ? read(manifestOf(dir)).replace(/^\s*#.*$/gm, '') : null);
    return texts.get(dir);
  };
  const strings = text => [...text.matchAll(/"([^"\n]*)"|'([^'\n]*)'/g)].map(m => m[1] ?? m[2]);
  const packageDirs = [...tracked].filter(path => posix.basename(path) === 'Cargo.toml').map(path => posix.dirname(path));
  const seen = new Set();
  const visit = dir => {
    if (seen.has(dir) || textOf(dir) === null) return;
    seen.add(dir);
    const text = textOf(dir);
    for (const [, , path] of text.matchAll(/\bpath\s*=\s*(["'])([^"'\n]*)\1/g)) visit(posix.join(dir, path));
    if (/^\s*\[workspace\]/m.test(text)) {
      for (const [, list] of text.matchAll(/^\s*(?:default-)?members\s*=\s*\[([^\]]*)\]/gm)) {
        for (const member of strings(list)) {
          const glob = posix.join(dir, member);
          for (const at of packageDirs) if (at === glob || matchesGlob(at, glob)) visit(at);
        }
      }
      return;
    }
    // A member's workspace is the one it names, or the nearest above it.
    const named = text.match(/^\s*workspace\s*=\s*(["'])([^"'\n]*)\1/m);
    if (named) { visit(posix.join(dir, named[2])); return; }
    for (let up = dir; up !== '.';) {
      up = posix.dirname(up);
      if (/^\s*\[workspace\]/m.test(textOf(up) ?? '')) { visit(up); return; }
    }
  };
  visit(posix.normalize(start));
  const packages = new Set(packageDirs);
  const owner = path => {
    for (let dir = posix.dirname(path); ; dir = posix.dirname(dir)) if (packages.has(dir) || dir === '.') return dir;
  };
  return [...tracked].filter(path => {
    if (/(?:^|\/)\.?rustfmt\.toml$/.test(path)) {
      const dir = posix.dirname(path);
      return seen.has(owner(path)) || [...seen].some(at => dir === '.' || at.startsWith(`${dir}/`));
    }
    if (posix.basename(path) === 'Cargo.toml') return seen.has(posix.dirname(path));
    return path.endsWith('.rs') && seen.has(owner(path));
  }).sort();
}

export function repositoryFiles(root) {
  const result = spawnSync('git', ['ls-files', '-z', '--cached', '--others', '--exclude-standard', '--', '*.rs'], {
    cwd: root, encoding: 'utf8', maxBuffer: 16 * 1024 * 1024,
  });
  if (result.status !== 0) throw new Error(result.error?.message || result.stderr || 'git ls-files failed');
  return [...new Set(result.stdout.split('\0').filter(Boolean))];
}

/**
 * `// gate-reads: <path>` names a read for every gate whose sources cover the file.
 * `// gate-reads(<project>): <path>` names it for that gate project alone: the statement it sits
 * above runs only in that project's recipe (eprfs's live-corpus legs run in `eprfs-live-corpus`,
 * which the workspace recipe skips by name), so another project scanning the same file neither
 * keys on the read nor reports it unresolved. A scan that names no project counts every
 * declaration, scoped or not (reverse-dependency narrowing must see every read).
 */
const DECLARATION = /^\/\/\s*gate-reads(?:\(([A-Za-z0-9_.-]+)\))?:\s*(\S.*?)\s*$/;

/**
 * Every `gate-reads` declaration a Rust source carries, scoped or not, as the audit reads it.
 * The grammar is pinned for this parser and for epr-cli's `assert_declared_reads` by one fixture,
 * elohim/eprfs/epr-cli/tests/fixtures/gate-reads-grammar.tsv.
 */
export function declarationsIn(text) {
  return tokens(text).declarations.map(({ project, path, line }) => ({ project, path, line }));
}

// Search the same working tree as manifest selection. The literal search only shortlists
// files; the closure audit binds a declaration to a real read and preserves its project scope.
function declarationFiles(root) {
  // About 1 s on this tree; 2 s ran out on a loaded device and the selection came back empty.
  // Same bound as the recipe reader's cargo call: the hook bounds the whole selector at 60 s.
  const result = spawnSync('git', ['grep', '-l', '-z', '--untracked', '--no-recurse-submodules', '-F', 'gate-reads', '--', '*.rs'], {
    cwd: root, encoding: 'utf8', timeout: 30_000, killSignal: 'SIGKILL',
  });
  if (result.status === 1 && !result.stderr) return [];
  if (result.status !== 0 || result.stderr) throw new Error(result.error?.message || result.stderr || 'cannot list Rust declarations');
  return result.stdout.split('\0').filter(Boolean);
}

// Step sources can include dependencies whose tests the gate never runs. These are
// candidates for recipe review, including when a declaration is bound to a real Rust read.
export function declaredReadSelection({ root, manifests, registry, changed, selected, listFiles = declarationFiles, read = readFileSync }) {
  const chosen = new Set(selected.map(project => project.name));
  const byManifest = new Map(manifests.map(({ path, content }) => [path, content]));
  const projectsWithSources = [];
  const candidates = new Map();
  const unverified = [];
  const unavailable = [];
  const unexamined = [];
  const verified = new Map();
  const reviews = [];
  const contents = new Map();
  const readPath = path => {
    if (!contents.has(path)) contents.set(path, read(resolve(root, path), 'utf8'));
    return contents.get(path);
  };
  const execution = recipeReader(resolve(root), readPath, directModule);
  const match = (name, declaration, reader, reason) => {
    for (const path of changed.filter(path => readCovers(declaration, path))) {
      if (!candidates.has(name)) candidates.set(name, path);
      const row = { name, path, reader, reason };
      reviews.push(row);
      if (reason && !verified.has(name)) verified.set(name, row);
    }
  };
  for (const project of registry.values()) {
    if (chosen.has(project.name)) continue;
    const list = SUITE_READ_LISTS[project.name];
    if (list) {
      try {
        const reads = suiteReadSet(read(resolve(root, list), 'utf8'), list);
        if (!reads) throw new Error('invalid suite list');
        if (reads.paths.some(input => changed.some(path => readCovers(input, path)))) {
          const executes = project.run.kind === 'just' && project.dir === posix.dirname(list) &&
            recipeBody(project, readPath).trim() === 'node suite-run.mjs named';
          const entries = JSON.parse(readPath(list)).groups.flatMap(group => group.files || []).filter(e => !e.tree);
          for (const input of reads.paths) {
            if (!changed.some(path => readCovers(input, path))) continue;
            const files = entries.filter(entry => entry.reads.includes(input) ||
              posix.join(posix.dirname(list), entry.file) === input).map(e => e.file);
            const reader = files.join(', ') || 'named-suite installation inputs';
            match(project.name, input, reader, executes ? project.run.recipe + ' / suite-run.mjs named / ' + reader : null);
          }
        }
      } catch (e) { unavailable.push(`${list}: ${e.message}`); }
    } else if (project.run.cargo && !UNAUDITED_RECIPE_PROJECTS.includes(project.name)) {
      const manifest = byManifest.get(project.manifestPath);
      const sources = project.steps.flatMap(step => manifest.steps[step].inputs?.sources || []);
      if (sources.length) projectsWithSources.push({ ...project, sources });
      else unexamined.push(project.name);
    } else {
      unexamined.push(project.name);
    }
  }
  if (projectsWithSources.length) {
    try {
      for (const file of listFiles(root)) {
        const interested = projectsWithSources.filter(project => project.sources.some(glob => globCovers(glob, file)));
        if (!interested.length) continue;
        try {
          const text = read(resolve(root, file), 'utf8');
          const parsed = tokens(text);
          if (!parsed.declarations.some(d => changed.some(p => readCovers(d.path, p)))) continue;
          const bound = [];
          const crate = nearestCrate(resolve(root), file, read);
          auditFile(resolve(root), file, text, crate, null, { onDeclaration: d => bound.push(d) }, parsed);
          for (const project of interested) {
            for (const d of bound) {
              if ((d.project && d.project !== project.name) || !changed.some(p => readCovers(d.path, p))) continue;
              let reason = null;
              try {
                reason = execution(project, crate, file, (leg, features, modulePath) => testReading(parsed, d.use, leg, features, modulePath));
              } catch (error) { unavailable.push(project.name + ': ' + error.message); }
              match(project.name, d.path, file + ':' + d.line, reason);
            }
          }
          // Lexing proves a declaration exists. The audit may still be unable to
          // connect it to a read (e.g. a const used elsewhere), or it may be stale.
          for (const d of parsed.declarations) {
            const path = changed.find(p => readCovers(d.path, p) &&
              !bound.some(b => b.offset === d.offset && readCovers(b.path, p)));
            if (!path) continue;
            const projects = interested.filter(p => !d.project || d.project === p.name).map(p => p.name);
            if (projects.length) unverified.push({ file, line: d.line, path, projects });
          }
        } catch (e) { unavailable.push(`${file}: ${e.message}`); }
      }
    } catch (e) { unavailable.push(e.message); }
  }
  return { candidates, verified, reviews, unverified, unavailable: [...new Set(unavailable)], unexamined };
}

/** Every `gate-reads(<project>)` scope a Rust source names, in order of appearance. */
export function declarationScopes(text) {
  return declarationsIn(text).filter(d => d.project);
}

// Keep strings atomic and discard comments, preserving locations. In particular,
// neither examples in doc comments nor Rust source inside fixture strings are reads.
function tokens(text) {
  const out = [];
  const declarations = [];
  const pattern = /\s+|\/\/[^\n]*|(?:br|r)(#*)"[\s\S]*?"\1|b?"(?:\\[\s\S]|[^"\\])*"|b?'(?:\\(?:u\{[\da-fA-F]+\}|x[\da-fA-F]{2}|.)|[^'\\\n])'|[A-Za-z_][A-Za-z_0-9]*|\d+|::|./gy;
  let offset = 0;
  let line = 1;
  const stack = [];
  while (offset < text.length) {
    let raw;
    if (text.startsWith('/*', offset)) {
      let end = offset + 2;
      let depth = 1;
      while (end < text.length && depth) {
        if (text.startsWith('/*', end)) { depth++; end += 2; }
        else if (text.startsWith('*/', end)) { depth--; end += 2; }
        else end++;
      }
      raw = text.slice(offset, end);
    } else {
      pattern.lastIndex = offset;
      raw = pattern.exec(text)[0];
    }
    const declaration = raw.match(DECLARATION);
    if (declaration && /^\s*$/.test(text.slice(text.lastIndexOf('\n', offset - 1) + 1, offset))) {
      declarations.push({ path: declaration[2], project: declaration[1] || null, offset, line });
    }
    if (!/^\s|^\/\//.test(raw) && !raw.startsWith('/*')) {
      const token = { text: raw, offset, line };
      const rawString = raw.match(/^(?:br|r)(#*)"([\s\S]*)"\1$/);
      if (rawString) token.value = rawString[2];
      else if (/^b?"/.test(raw)) {
        try { token.value = JSON.parse(raw.replace(/^b/, '')); } catch { /* unsupported Rust escape */ }
      }
      const index = out.length;
      out.push(token);
      if (['(', '[', '{'].includes(raw)) stack.push(index);
      else if ([')', ']', '}'].includes(raw)) {
        const open = stack.pop();
        if (open !== undefined) out[open].close = index;
      }
    }
    line += raw.split('\n').length - 1;
    offset += raw.length;
  }
  return { ts: out, declarations };
}

function functionsIn(ts) {
  const functions = [];
  for (let i = 0; i < ts.length; i++) {
    if (ts[i].text !== 'fn') continue;
    let body = i + 2;
    while (body < ts.length && !['{', ';'].includes(ts[body].text)) {
      body = (ts[body].close ?? body) + 1;
    }
    if (ts[body]?.text === '{' && ts[body].close !== undefined) {
      functions.push({ name: ts[i + 1].text, start: i, body, end: ts[body].close });
    }
  }
  return functions;
}

// Unconditional, top-level sibling module in a Cargo target. Configured and relocated
// modules remain diagnostic until their attributes and calling test can both be followed.
function directModule(source, name) {
  const { ts } = tokens(source);
  if (ts[0]?.text === '#' && ts[1]?.text === '!') return false;
  for (let i = 0; i < ts.length; i++) {
    if (ts[i].text === 'mod' && ts[i + 1]?.text === name && ts[i + 2]?.text === ';' &&
        (i === 0 || [';', '}'].includes(ts[i - 1].text))) return true;
    i = ts[i].close ?? i;
  }
  return false;
}

function attributes(ts, item) {
  const attrs = [];
  while (item > 0 && ts[item - 1].text === ']') {
    let start = item - 2;
    while (start > 0 && ts[start].close !== item - 1) start--;
    if (ts[start - 1]?.text !== '#') break;
    attrs.push(ts.slice(start + 1, item - 1).map(t => t.text).join(''));
    item = start - 1;
  }
  return attrs;
}

// A direct local call chain from an enabled #[test] to the observed read. Unsupported
// cfg expressions, duplicate function names and calls across modules confer no witness.
// A recipe's test filter and --skip are matched as libtest matches them: a substring of the
// test's full path in its target (modulePath, then each enclosing inline module, then the name).
function testReading(parsed, use, leg, features, modulePath = []) {
  const { ts } = parsed;
  if (use == null || ts.some((t, i) => t.text === '#' && ts[i + 1]?.text === '!' &&
      ts[i + 3]?.text.startsWith('cfg'))) return null;
  const valid = attr => attr === 'test' || attr === 'cfg(test)' ||
    (/^cfg\(feature="[^"]+"\)$/.test(attr) && features.has(attr.slice(13, -2)));
  const fns = functionsIn(ts);
  const moduleAt = i => ts.findLastIndex((t, j) => j < i && t.text === '{' && t.close > i &&
    ts[j - 2]?.text === 'mod');
  const owner = fns.findLast(fn => fn.body < use && use < fn.end);
  if (!owner) return null;
  const scope = moduleAt(owner.start);
  for (let m = scope; m >= 0; m = moduleAt(m - 2)) {
    if (!attributes(ts, m - 2).every(valid)) return null;
  }
  const local = fns.filter(fn => moduleAt(fn.start) === scope);
  const inline = [];
  for (let m = scope; m >= 0; m = moduleAt(m - 2)) inline.unshift(ts[m - 1].text);
  const testPath = name => [...modulePath, ...inline, name].join('::');
  const queue = [{ fn: owner, tail: owner.name }];
  const seen = new Set();
  for (let i = 0; i < queue.length; i++) {
    const { fn, tail } = queue[i];
    if (seen.has(fn.name) || local.filter(f => f.name === fn.name).length !== 1) continue;
    seen.add(fn.name);
    const attrs = attributes(ts, fn.start);
    if (!attrs.every(valid) || ts.slice(fn.body, fn.end).some((t, n) =>
      t.text === '#' && ts[fn.body + n + 2]?.text.startsWith('cfg'))) continue;
    if (attrs.includes('test') && (!leg.skip || !testPath(fn.name).includes(leg.skip)) &&
        (!leg.filter || testPath(fn.name).includes(leg.filter))) return tail;
    for (const caller of local) {
      if (ts.slice(caller.body + 1, caller.end).some((t, n) => {
        const j = caller.body + 1 + n;
        return t.text === fn.name && ts[j + 1]?.text === '(' && !['.', '::', 'fn'].includes(ts[j - 1]?.text);
      })) queue.push({ fn: caller, tail: caller.name + ' -> ' + tail });
    }
  }
  return null;
}

function callAt(ts, start) {
  let end = start;
  if (!/^[A-Za-z_]\w*$/.test(ts[end]?.text || '')) return null;
  while (ts[end + 1]?.text === '::' && /^[A-Za-z_]\w*$/.test(ts[end + 2]?.text || '')) end += 2;
  if (ts[end + 1]?.text === '!') end++;
  const open = end + 1;
  if (ts[open]?.text !== '(' || ts[open].close === undefined) return null;
  return { name: ts.slice(start, open).map(t => t.text).join(''), open, end: ts[open].close + 1 };
}

function argumentsOf(ts, call) {
  const args = [];
  let start = call.open + 1;
  for (let i = start; i < call.end - 1; i++) {
    if (ts[i].text === ',') { args.push([start, i]); start = i + 1; }
    else if (ts[i].close !== undefined) i = ts[i].close;
  }
  if (start < call.end - 1) args.push([start, call.end - 1]);
  return args;
}

function stringValue(ts, start, end, crate, constants) {
  if (end === start + 1) {
    const value = ts[start]?.value ?? constants.get(ts[start]?.text);
    return value === undefined ? null : { value, manifest: false };
  }
  const call = callAt(ts, start);
  if (!call || call.end !== end) return null;
  const args = argumentsOf(ts, call);
  if (call.name === 'env!' && args.length === 1 && ts[args[0][0]]?.value === 'CARGO_MANIFEST_DIR') {
    return crate ? { value: crate, manifest: true } : null;
  }
  if (call.name !== 'concat!') return null;
  const parts = args.map(([a, b]) => stringValue(ts, a, b, crate, constants));
  const dynamic = parts.findIndex(p => !p || p.prefix);
  if (dynamic !== -1) {
    const known = parts.slice(0, dynamic + (parts[dynamic]?.prefix ? 1 : 0));
    // A macro argument can name any descendant. Hash the directory containing
    // the literal prefix, never the unfinished filename or a later literal.
    if (!known.some(p => p.prefix || (!p.manifest && p.value.includes('/')))) return null;
    const value = known.map(p => p.value).join('');
    return { value: value.slice(0, value.lastIndexOf('/') + 1), manifest: known.some(p => p.manifest), prefix: true };
  }
  return { value: parts.map(p => p.value).join(''), manifest: parts.some(p => p.manifest) };
}

function formatJoinDirectory(ts, start, end) {
  const call = callAt(ts, start);
  if (!call || call.name !== 'format!' || call.end !== end) return null;
  const args = argumentsOf(ts, call);
  if (args.length === 0 || args[0][1] !== args[0][0] + 1) return null;
  const template = ts[args[0][0]]?.value;
  if (typeof template !== 'string') return null;
  const dynamic = template.indexOf('{');
  if (dynamic < 0) return null;
  // The dynamic value may choose a filename in the literal directory, but it must not choose a
  // descendant (or climb back out of one). Such a suffix cannot be represented by one directory
  // key, so leave the read at the crate fallback instead.
  const dynamicSuffix = template.slice(dynamic);
  if (dynamicSuffix.includes('/') || dynamicSuffix.includes('\\') || dynamicSuffix.includes('..')) return null;
  const prefix = template.slice(0, dynamic);
  if (!prefix) return null;
  if (prefix.endsWith('/')) return prefix.replace(/\/+$/, '');
  const slash = prefix.lastIndexOf('/');
  return slash < 0 ? null : prefix.slice(0, slash);
}

function pathExpression(ts, start, crate, constants, bindings, helpers = new Map(), variant = {}) {
  while (ts[start]?.text === '&') start++;
  const call = callAt(ts, start);
  let result;
  if (call && /(?:^|::)(?:Path::new|PathBuf::from)$/.test(call.name)) {
    const args = argumentsOf(ts, call);
    const str = args.length === 1 && stringValue(ts, ...args[0], crate, constants);
    if (!str?.manifest) {
      if (!ts.slice(call.open + 1, call.end - 1).some(t => t.value === 'CARGO_MANIFEST_DIR')) return null;
      result = { path: crate, end: call.end, dynamic: true, origin: start };
    } else result = { path: resolve(str.value), end: call.end, dynamic: false, prefix: str.prefix, origin: start };
  } else if (call && ['concat!', 'env!'].includes(call.name)) {
    const str = stringValue(ts, start, call.end, crate, constants);
    if (!str?.manifest) {
      if (!ts.slice(call.open + 1, call.end - 1).some(t => t.value === 'CARGO_MANIFEST_DIR')) return null;
      result = { path: crate, end: call.end, dynamic: true, origin: start };
    } else result = { path: resolve(str.value), end: call.end, dynamic: false, prefix: str.prefix, origin: start };
  } else if (call && helpers.has(call.name) && argumentsOf(ts, call).length === 0 && !bindings.has(call.name)) {
    result = { ...helpers.get(call.name), end: call.end, origin: start, helper: call.name };
  } else if (bindings.get(ts[start]?.text)) {
    result = { ...bindings.get(ts[start].text), end: start + 1 };
  } else return null;

  while (ts[result.end]?.text === '.' || ts[result.end]?.text === '?') {
    if (ts[result.end].text === '?') { result.end++; continue; }
    const method = callAt(ts, result.end + 1);
    if (!method) break;
    const args = argumentsOf(ts, method);
    if (method.name === 'join') {
      const str = args.length === 1 && stringValue(ts, ...args[0], crate, constants);
      const formatDir = !str && variant.resolveFormatJoin && args.length === 1
        ? formatJoinDirectory(ts, ...args[0]) : null;
      if (args.length !== 1 || result.prefix) result.dynamic = true;
      else if (formatDir) {
        const candidate = !result.dynamic && resolve(result.path, formatDir);
        const rel = candidate && variant.root
          ? relative(variant.root, candidate).split('\\').join('/') : null;
        if (candidate && (!rel || (rel !== '..' && !rel.startsWith('../')))
            && (!variant.pathExists || variant.pathExists(candidate))) result.path = candidate;
        result.prefix = true;
      } else if (!str) result.prefix = true;
      else if (!result.dynamic) {
        result.path = resolve(result.path, str.value);
        result.prefix = str.prefix;
      }
    } else if (result.prefix && ['parent', 'ancestors'].includes(method.name)) result.dynamic = true;
    else if (method.name === 'parent' && result.path) result.path = dirname(result.path);
    else if (method.name === 'ancestors') {
      const nth = ts[method.end]?.text === '.' && callAt(ts, method.end + 1);
      const count = nth && argumentsOf(ts, nth);
      if (nth?.name !== 'nth' || count.length !== 1 || count[0][1] !== count[0][0] + 1 || !/^\d+$/.test(ts[count[0][0]].text)) {
        result.dynamic = true;
      } else {
        for (let n = Number(ts[count[0][0]].text); n > 0 && result.path; n--) result.path = dirname(result.path);
        result.end = nth.end;
        continue;
      }
    } else if (!['canonicalize', 'unwrap', 'expect', 'to_path_buf', 'as_path', 'clone'].includes(method.name)) {
      // A method we cannot interpret may transform the path. Do not certify its prefix.
      result.dynamic = true;
    }
    result.end = method.end;
  }
  return result;
}

function nearestCrate(root, file, readFile) {
  for (let dir = dirname(resolve(root, file)); ; dir = dirname(dir)) {
    try { readFile(resolve(dir, 'Cargo.toml'), 'utf8'); return dir; }
    catch (error) { if (error.code !== 'ENOENT' && error.code !== 'ENOTDIR') throw error; }
    if (dir === root || dirname(dir) === dir) return null;
  }
}

/** Literal modules a Rust source includes with `#[path = "..."]`. */
function pathIncludedModules(text) {
  const { ts } = tokens(text);
  const paths = [];
  for (let i = 0; i < ts.length - 5; i++) {
    if (ts[i].text !== '#' || ts[i + 1].text !== '[' || ts[i + 1].close !== i + 5) continue;
    if (ts[i + 2].text === 'path' && ts[i + 3].text === '=' && typeof ts[i + 4].value === 'string') {
      paths.push(ts[i + 4].value);
    }
  }
  return paths;
}

function auditFile(root, file, text, crate, projectName = null, variant = {}, parsed = tokens(text)) {
  const { ts, declarations } = parsed;
  const functions = functionsIn(ts);
  const constants = new Map();
  for (let i = 0; i < ts.length; i++) {
    if (ts[i].text !== 'const') continue;
    let eq = i + 2;
    while (eq < ts.length && !['=', ';', '{'].includes(ts[eq].text)) eq++;
    if (ts[eq]?.text === '=' && ts[eq + 1]?.value !== undefined) constants.set(ts[i + 1].text, ts[eq + 1].value);
  }
  // One helper level only: recognize zero-argument functions whose entire body
  // is a literal manifest chain, without consulting other helpers recursively.
  const helpers = new Map();
  for (const fn of functions) {
    if (functions.filter(other => other.name === fn.name).length !== 1 ||
        ts[fn.start + 2]?.text !== '(' || ts[fn.start + 2].close !== fn.start + 3) continue;
    const path = pathExpression(ts, fn.body + 1, crate, constants, new Map(), new Map(), variant) ?? boundTail(fn);
    if (path && path.end === fn.end && !path.dynamic && !path.prefix) helpers.set(fn.name, path);
  }
  // Review of E7 (doorway's schema_dir): one `let NAME = <manifest chain>;` then a tail chain on
  // NAME is the same literal path as the chain written in one expression. Nothing else is.
  function boundTail(fn) {
    const name = ts[fn.body + 2]?.text;
    if (ts[fn.body + 1]?.text !== 'let' || !/^[a-z_]\w*$/.test(name || '') || name === 'mut' || ts[fn.body + 3]?.text !== '=') return null;
    const bound = pathExpression(ts, fn.body + 4, crate, constants, new Map(), new Map(), variant);
    if (!bound || bound.dynamic || bound.prefix || ts[bound.end]?.text !== ';') return null;
    return pathExpression(ts, bound.end + 1, crate, constants,
      new Map([[name, { path: bound.path, dynamic: false, origin: bound.origin }]]), new Map(), variant);
  }
  const usedHelpers = new Set();
  const candidates = [];
  // Only the selection shadow observes resolved reads. Path construction alone (a
  // copy destination, for example) remains part of the existing audit, never a witness.
  const observedReads = variant.onDeclaration ? [] : null;
  // Observer-only: a literal manifest concat bound to a const, consumed as the entire
  // source argument. Resolve only an unambiguous name in its declaring lexical block.
  const literalConsts = new Map();
  if (observedReads) {
    for (let i = 0; i < ts.length; i++) {
      if (ts[i].text !== 'const') continue;
      const name = ts[i + 1]?.text;
      let eq = i + 2;
      while (eq < ts.length && !['=', ';', '{'].includes(ts[eq].text)) eq++;
      const call = ts[eq]?.text === '=' && callAt(ts, eq + 1);
      if (call?.name !== 'concat!' || ts[call.end]?.text !== ';') continue;
      const str = stringValue(ts, eq + 1, call.end, crate, new Map());
      if (!str?.manifest || str.prefix) continue;
      if (ts.some((t, j) => j !== i + 1 && t.text === name &&
          (ts[j + 1]?.text === ':' || ['let', 'mut', 'as', 'static', 'const'].includes(ts[j - 1]?.text)))) continue;
      const scope = ts.findLastIndex((t, j) => j < i && t.text === '{' && t.close > i);
      literalConsts.set(name, { path: str.value, origin: i, scope, end: ts[scope]?.close ?? ts.length });
    }
  }
  const scopes = [new Map()];
  const mutableSeeds = new Set();
  const add = (start, path, how, kind, origin = start) => {
    candidates.push({ file, line: ts[start].line, path, how, kind, origin });
  };
  const repoPath = path => path ? relative(root, path).split('\\').join('/') || '.' : '.';
  const addPath = (start, path, kind = 'construction') => {
    if (path.helper) usedHelpers.add(path.helper);
    const rel = repoPath(path.path);
    const unresolved = path.dynamic || rel === '.' || rel === '..' || rel.startsWith('../');
    add(start, unresolved ? text.slice(ts[start].offset, ts[path.end - 1].offset + ts[path.end - 1].text.length).replace(/\s+/g, ' ') : rel,
      unresolved ? 'unresolved' : 'CARGO_MANIFEST_DIR', kind, path.origin);
  };
  for (let i = 0; i < ts.length; i++) {
    const bindings = scopes.at(-1);
    if (ts[i].text === '{') { scopes.push(new Map(bindings)); continue; }
    if (ts[i].text === '}') { if (scopes.length > 1) scopes.pop(); continue; }
    if (ts[i].text === 'let') {
      const name = i + (ts[i + 1]?.text === 'mut' ? 2 : 1);
      let eq = name + 1;
      while (eq < ts.length && !['=', ';', '{'].includes(ts[eq].text)) eq++;
      const value = ts[eq]?.text === '=' && pathExpression(ts, eq + 1, crate, constants, bindings, helpers, variant);
      bindings.set(ts[name]?.text, null); // shadowed fixture roots/callables must not inherit a live path
      if (value) {
        if (ts[i + 1]?.text === 'mut') {
          value.dynamic = true;
          mutableSeeds.add(eq + 1);
        }
        if (observedReads && ts[value.end]?.text !== ';') value.incompleteBinding = true;
        bindings.set(ts[name].text, value);
      }
    }
    const call = callAt(ts, i);
    if (!call || ['fn', '.', '::'].includes(ts[i - 1]?.text)) continue;
    if (['include_str!', 'include_bytes!'].includes(call.name)) {
      const args = argumentsOf(ts, call);
      const str = args.length === 1 && stringValue(ts, ...args[0], crate, constants);
      // Rust's plain include paths are source-relative, unlike manifest-based paths.
      const path = str && (relative(root, resolve(str.manifest ? crate : dirname(resolve(root, file)), str.value)).split('\\').join('/') || '.');
      const unresolved = !str || path === '.' || path === '..' || path.startsWith('../');
      add(i, unresolved ? text.slice(ts[i].offset, ts[call.end - 1].offset + 1).replace(/\s+/g, ' ') : path,
        unresolved ? 'unresolved' : call.name.slice(0, -1), 'read');
      if (!unresolved && !str.prefix) observedReads?.push({ path, origin: i, use: i });
      i = call.end - 1;
      continue;
    }
    const readCall = /(?:^|::)(?:fs::read\w*|File::open|read_to_string|read_dir)$/.test(call.name);
    if (readCall || (observedReads && call.name === 'std::fs::copy')) {
      const args = argumentsOf(ts, call);
      const value = args.length && pathExpression(ts, args[0][0], crate, constants, bindings, helpers, variant);
      if (observedReads && args.length && args[0][1] === args[0][0] + 1 && !bindings.has(ts[args[0][0]].text)) {
        const bound = literalConsts.get(ts[args[0][0]].text);
        if (bound && i > bound.scope && i < bound.end) {
          observedReads.push({ path: repoPath(bound.path), origin: bound.origin, use: i });
        }
      }
      if (observedReads && value && value.end === args[0][1] && !value.dynamic && !value.prefix && !value.incompleteBinding) {
        const path = repoPath(value.path);
        if (path !== '.' && path !== '..' && !path.startsWith('../')) {
          observedReads.push({ path, origin: value.origin, use: i });
        }
      }
      if (readCall && value) { addPath(i, { ...value, end: call.end }, 'read'); i = call.end - 1; continue; }
    }
    const path = pathExpression(ts, i, crate, constants, new Map(), bindings.has(call.name) ? new Map() : helpers, variant);
    if (path) {
      if (mutableSeeds.has(i)) path.dynamic = true;
      addPath(i, path);
      i = path.end - 1;
    } else if (call.name === 'env!' && ts[call.open + 1]?.value === 'CARGO_MANIFEST_DIR') {
      add(i, 'CARGO_MANIFEST_DIR (unresolved context)', 'unresolved', 'construction');
      i = call.end - 1;
    }
  }
  // A named base subsequently read at a concrete descendant is only construction.
  // Keep root/dynamic candidates: a descendant does not prove the rest of a walk.
  const helperOrigins = new Set([...usedHelpers].map(name => helpers.get(name).origin));
  const owner = offset => functions.filter(fn => ts[fn.body].offset < offset && offset < ts[fn.end].offset).at(-1);
  // A declaration (or a stack of them) names the reads of the ONE statement it sits above:
  // the rows whose construction begins there, and the rows derived from that construction
  // through bindings (they share its origin). Another walk in the same function stays
  // unresolved, so a fixed-read declaration cannot mask a data-derived walk beside it.
  const statementAfter = offset => {
    const from = ts.findIndex(token => token.offset > offset);
    if (from < 0) return null;
    let to = from;
    for (let j = from; j < ts.length; j++) {
      to = j;
      if (ts[j].text === ';') break;
      if ([')', ']', '}'].includes(ts[j].text)) { to = j - 1; break; }
      if (ts[j].close === undefined) continue;
      j = ts[j].close;
      to = j;
      if (ts[j].text === '}' && !['.', '?', ';', 'else'].includes(ts[j + 1]?.text)) break;
    }
    return { from, to };
  };
  const spans = declarations.map(declaration => ({ ...declaration, span: statementAfter(declaration.offset) }));
  const declarationsAt = (origin, line) => {
    const fn = owner(ts[origin].offset);
    return spans.filter(declaration => {
      if (!declaration.span || origin < declaration.span.from || origin > declaration.span.to) return false;
      const declarationFn = owner(declaration.offset);
      return (fn && declarationFn === fn) ||
        (!declarationFn && declaration.line <= line && line - declaration.line <= 15);
    }).filter(({ path }) => {
      if (isReadPattern(path)) return true;
      const rel = relative(root, resolve(root, path));
      return !path.startsWith('/') && !path.includes('\\') && !path.includes('*') && rel !== '..' && !rel.startsWith('../');
    });
  };
  const attached = d => text.slice(d.offset, ts[d.span.from].offset).trimEnd().split('\n')
    .every(line => DECLARATION.test(line.trim()));
  for (const read of observedReads || []) {
    // A declaration can sit at the consuming call or at the bound construction it reads.
    // Publish the concrete path only: a basename or directory annotation must not turn
    // one literal read into a claim about its siblings.
    const origins = read.origin === read.use ? [read.use] : [read.origin, read.use];
    for (const origin of origins) {
      for (const d of declarationsAt(origin, ts[origin].line)) {
        if ((!d.project || !projectName || d.project === projectName) && attached(d) && readCovers(d.path, read.path)) {
          variant.onDeclaration({ ...d, path: read.path, use: read.use });
        }
      }
    }
  }
  return candidates.filter(row => !helperOrigins.has(row.origin)).filter(row => row.how === 'unresolved' || row.kind === 'read' ||
    candidates.some(other => other.kind === 'read' && other.path === row.path) ||
    !candidates.some(other => other.origin === row.origin && other.kind === 'read' && other.how !== 'unresolved' && other.path.startsWith(`${row.path}/`)),
  ).flatMap(({ kind, origin, ...row }) => {
    // Under the narrowing shadow a row that names the whole crate is a join the audit could not follow,
    // so it reads the statement's own declarations as an unresolved row does; with none it stays whole.
    const wholeCrate = variant.declaredCrateRoot && row.path === variant.declaredCrateRoot;
    if (row.how !== 'unresolved' && !(wholeCrate && declarationsAt(origin, row.line).length)) return [row];
    const declared = declarationsAt(origin, row.line);
    const mine = declared.filter(({ project }) => !project || !projectName || project === projectName);
    if (observedReads) {
      // A declared dynamic walk is still a closure input. Promote only a path the
      // function actually looks up. Other declarations remain in the diagnostic list.
      const fn = owner(ts[origin].offset);
      for (const d of mine.filter(attached)) {
        const lookup = fn && ts.slice(fn.body + 1, fn.end).some((t, j) => {
          const i = fn.body + 1 + j;
          if (t.text !== 'join' || ts[i - 1]?.text !== '.') return false;
          const call = callAt(ts, i);
          const args = call && argumentsOf(ts, call);
          return args?.length === 1 && stringValue(ts, ...args[0], crate, constants)?.value === d.path;
        });
        variant.onDeclaration({ ...d, use: lookup ? origin : null });
      }
    }
    if (mine.length) return mine.map(({ path }) => ({ ...row, path, how: 'gate-reads' }));
    // Every declaration on this statement names another gate project: that project's recipe runs
    // the read and keys on it; this project's recipe never executes the statement.
    return declared.length ? [] : [row];
  });
}

/**
 * Synchronous injected IO: listFiles(root) returns repo-relative file names;
 * readFile(absolutePath, 'utf8') returns text and throws ENOENT for absent files.
 * Scan source-matched Rust files, including tests in other declared crates.
 * Literal chains, local bindings and one-level local helpers are interpreted.
 * Mutation/ancestor searches and other data-derived paths require declarations or review of the printed
 * unresolved roots; this audit is not a proof of an arbitrary Rust read closure.
 * A named Python program adds the files it loads (how: 'program').
 */
function scanVariants({
  root, sources, project = null, readFile = readFileSync, listFiles = repositoryFiles,
}, variants, measureVariant = (_name, run) => run()) {
  root = resolve(root);
  const files = [...new Set(listFiles(root))].sort();
  const contents = new Map();
  const cachedRead = (path, encoding = 'utf8') => {
    if (!contents.has(path)) contents.set(path, readFile(path, encoding));
    return contents.get(path);
  };
  const pathExists = target => {
    const rel = relative(root, target).split('\\').join('/');
    return rel !== '..' && !rel.startsWith('../')
      && files.some(file => file === rel || file.startsWith(`${rel}/`));
  };
  const sourceFiles = files.filter(file => file.endsWith('.rs') && sources.some(glob => globCovers(glob, file)));
  const prepared = sourceFiles.map(file => ({
    file,
    crate: nearestCrate(root, file, cachedRead),
    text: cachedRead(resolve(root, file), 'utf8'),
  }));
  const includedDependencyTests = new Set();
  if (variants.some(({ variant }) => variant.excludeDependencyTests) && project) {
    for (const { file, crate, text } of prepared) {
      if (!crate) continue;
      const inCrate = relative(crate, resolve(root, file)).split('\\').join('/');
      if (inCrate.startsWith('tests/')) continue;
      for (const path of pathIncludedModules(text)) {
        const included = relative(root, resolve(dirname(resolve(root, file)), path)).split('\\').join('/');
        if (included !== '..' && !included.startsWith('../')) includedDependencyTests.add(included);
      }
    }
  }
  const found = new Map(variants.map(({ name }) => [name, new Map()]));
  for (const { file, crate, text } of prepared) {
    for (const { name, variant } of variants) {
      measureVariant(name, () => {
        if (variant.excludeDependencyTests && project && crate) {
          const projectDir = resolve(root, project.dir);
          const fromProject = relative(projectDir, crate).split('\\').join('/');
          const crateInProject = fromProject === '' || (fromProject !== '..' && !fromProject.startsWith('../'));
          const inCrate = relative(crate, resolve(root, file)).split('\\').join('/');
          if (!crateInProject && inCrate.startsWith('tests/') && !includedDependencyTests.has(file)) return;
        }
        const rows = auditFile(root, file, text, crate, project?.name ?? null,
          { ...variant, root, pathExists });
        for (const row of rows) found.get(name).set(JSON.stringify(row), row);
      });
    }
  }
  // A test that runs a repository program reads what the program loads: a named Python program brings the
  // files its text names (gate-python-reads.mjs, which says what it cannot follow and a declaration must).
  const programText = path => {
    try { return cachedRead(resolve(root, path), 'utf8'); }
    catch (error) {
      if (['ENOENT', 'ENOTDIR', 'EISDIR'].includes(error.code)) return null;
      throw error;
    }
  };
  const programs = new Map();
  for (const [name, rows] of found) {
    measureVariant(name, () => {
      for (const { path, how } of [...rows.values()]) {
        // Only a name a Python program can have is opened: `.py`, or no extension at all (a shebang decides).
        if (how === 'unresolved' || isReadPattern(path) || path === '.' || !/(?:^|\/)(?:[^/.]+|[^/]+\.py)$/.test(path)) continue;
        if (!programs.has(path)) programs.set(path, pythonReads(path, programText));
        for (const { file, line, path: loaded } of programs.get(path)) {
          const row = { file, line, path: loaded, how: 'program' };
          rows.set(JSON.stringify(row), row);
        }
      }
    });
  }
  return new Map([...found].map(([name, rows]) => [name, [...rows.values()]]));
}

export function scan({ root, sources, project = null, readFile = readFileSync, listFiles = repositoryFiles, variant = {} }) {
  return scanVariants({ root, sources, project, readFile, listFiles }, [{ name: 'only', variant }]).get('only');
}

/**
 * The read set a gate would have if it read `crate` as narrowKeep, from the rows its real audit found
 * (`rows`). Only the crate's own files are scanned again, with the two joins that name the whole crate
 * followed: a `join(format!(…))` to its literal directory, and a join of a computed path to the reads
 * its own `gate-reads` declaration names (a declaration scoped to another gate project says that
 * project's recipe alone runs the statement). Every other row, the crate's tests' reads of other
 * files included, stays as the real key has it: no dependency test is excluded.
 *
 * `narrow.blockers` names each read that still covers the whole crate (its row stays, so the key is not
 * narrowed); `narrow.outside` each read of the crate outside narrowKeep, which stays in the read set too.
 * `also` are the crate's files the gate's recipe itself reads, beside what the audit of its sources finds.
 */
export function narrowReadSet({ root, project, rows, files, readFile, crate = NARROW_CRATE, also = [] }) {
  const crateRows = scan({
    root, project, readFile, listFiles: () => files, sources: [`${crate}/**`],
    variant: { resolveFormatJoin: true, declaredCrateRoot: crate },
  });
  const all = [...rows.filter(row => !row.file.startsWith(`${crate}/`)), ...crateRows];
  const named = all.filter(row => row.how !== 'unresolved');
  const keep = narrowKeep(crate);
  const blockers = all.filter(row => (row.how === 'unresolved') || (!isReadPattern(row.path) && readCovers(row.path, crate)));
  const outside = named.filter(row => row.path.startsWith(`${crate}/`) && !keep.some(glob => globCovers(glob, row.path)));
  return {
    paths: [...new Set([...named.map(row => row.path), ...keep.map(glob => glob.replace(/\/\*\*$/, '')), ...also])].sort(),
    unresolved: all.filter(row => row.how === 'unresolved').map(({ file, line, path }) => ({ file, line, expr: path })),
    narrow: {
      crate,
      blockers: blockers.map(({ file, line, path }) => ({ file, line, path })),
      outside: [...new Set(outside.map(row => row.path))].sort(),
      formatted: [...also],
    },
  };
}

/** Every named repository read, including declared files and directory prefixes. */
export function readSet(options) {
  const rows = scan(options);
  return {
    paths: [...new Set(rows.filter(row => row.how !== 'unresolved').map(row => row.path))].sort(),
    unresolved: rows.filter(row => row.how === 'unresolved').map(({ file, line, path }) => ({ file, line, expr: path })),
  };
}

/** Derive several audit variants from one repository listing and one shared source-file cache. */
export function readSetVariants(options, variants) {
  const clock = options.clock || (() => process.hrtime.bigint());
  const elapsedMs = started => {
    const elapsed = clock() - started;
    return typeof elapsed === 'bigint' ? Number(elapsed) / 1_000_000 : Number(elapsed);
  };
  const variantMs = Object.fromEntries(variants.map(({ name }) => [name, 0]));
  const started = clock();
  const rows = scanVariants(options, variants, (name, run) => {
    const at = clock();
    const result = run();
    variantMs[name] += elapsedMs(at);
    return result;
  });
  const totalMs = elapsedMs(started);
  const sets = new Map([...rows].map(([name, found]) => [name, {
    paths: [...new Set(found.filter(row => row.how !== 'unresolved').map(row => row.path))].sort(),
    unresolved: found.filter(row => row.how === 'unresolved')
      .map(({ file, line, path }) => ({ file, line, expr: path })),
  }]));
  return { sets, rows, timing: { sharedMs: Math.max(0, totalMs - Object.values(variantMs).reduce((a, b) => a + b, 0)), variantMs } };
}

export function auditProject(options) {
  const { project, sources } = options;
  return { undeclared: scan(options).filter(row => row.how === 'unresolved' ||
    !(globCovers(`${project.dir}/**`, row.path) || sources.some(glob => globCovers(glob, row.path)))) };
}

function main(name) {
  if (!name) throw new Error('Usage: node gate-input-audit.mjs <project-name>');
  const root = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
  const project = loadGateRegistry(root).get(name);
  if (!project) throw new Error(`Unknown gate project: ${name}`);
  const manifest = JSON.parse(readFileSync(resolve(root, project.manifestPath), 'utf8'));
  const sources = [...new Set(project.steps.flatMap(step => manifest.steps[step].inputs?.sources || []))];
  const { undeclared } = auditProject({ root, project, sources });
  for (const row of undeclared) console.log(`${row.file}:${row.line}: ${row.how === 'unresolved' ? 'unresolved' : 'undeclared'} ${row.path} (${row.how})`);
  return undeclared.some(row => row.how !== 'unresolved') ? 1 : 0;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try { process.exitCode = main(process.argv[2]); }
  catch (error) { console.error(error.message); process.exitCode = 1; }
}
