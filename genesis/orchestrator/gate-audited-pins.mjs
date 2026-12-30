// Preflight check `audited-pins`: does each digest pin of the gate machinery hold the bytes it was
// reviewed at? A pin stands for a review, and a change that forgets one is found late: the
// orchestrator gates turn red after the long gates have run (arrival backlog row 226).
//
// Two files hold the pins. gate-bootstrap-inventory.json holds them as data (`sha256`, `fileSha256`
// and `bodySha256`), and gate-recipe-key.mjs as literals in its code. Both are read as text from the
// commit judged, never imported: an import would judge a pushed commit by the checkout's own pins.
// A digest in either file in a form not known here is named in a WARN, so a new kind of pin
// cannot be passed over in silence; a test holds the two real files to the known forms.
//
// Under a push the tip of each pushed ref is judged by its own bytes, REFUSED for dev or main and WARN for
// any other ref. Without a push the working files are read, and it only warns. It rewrites nothing.
//
// Not seen here: the digests in other programs (installed packages, jars, suite probes, and the
// REVIEWED table of landing-checks.mjs, which has its own row). Some pinned files select no gate, so
// pre-push asks this alone first (`gate-preflight.mjs --audited-pins`).
//
// By hand, for every pin in the working files: node genesis/orchestrator/gate-audited-pins.mjs [root]
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { lstatSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { gitEnv } from './suite-inventory.mjs';

export const INVENTORY = 'genesis/orchestrator/gate-bootstrap-inventory.json';
export const RECIPE_KEY = 'genesis/orchestrator/gate-recipe-key.mjs';
const CHECK = 'audited-pins';
const HEX = /^[0-9a-f]{64}$/;
const JUST_TIMEOUT = 10_000;
/** The gate projects whose tests hold these pins: they go red on a stale one whatever the push changed. */
const PIN_PROJECTS = ['orchestrator', 'orchestrator-tree', 'agentic-tools'];
const sha = bytes => createHash('sha256').update(bytes).digest('hex');
const row = (level, why = '', cure = '') => ({ check: CHECK, level, why, cure });

/**
 * Every pin of the two texts, `{ file, pin, path, sha256, mode? }`, or with `recipe` in place of a
 * whole-file digest for a recipe body of the root justfile; and `unknown`, each digest not understood.
 * A pin that is missing, or no digest at all, is held too and so never matches. Throws when the
 * inventory is not JSON.
 */
export function heldPins(inventoryText, keyText) {
  const pins = [];
  const unknown = [];
  const inventory = JSON.parse(inventoryText);
  const claimed = new Set();
  const hold = (pin, path, sha256, more = {}) => {
    claimed.add(pin);
    pins.push({ file: INVENTORY, pin, path, sha256, ...more });
  };
  const named = (table, prefix) => {
    for (const [path, value] of Object.entries(table ?? {})) {
      const at = `${prefix}[${JSON.stringify(path)}]`;
      hold(`${at}.sha256`, path, value.sha256, { mode: value.mode ?? 'nothing' });
      named(value.fixtureInputs, `${at}.fixtureInputs`);
    }
  };
  named(inventory.programs, 'programs');
  named(inventory.recipes, 'recipes');
  for (const [project, step] of Object.entries(inventory.cargoSteps ?? {})) {
    const at = `cargoSteps[${JSON.stringify(project)}]`;
    if (step.fileSha256 !== undefined || step.bodySha256 === undefined) hold(`${at}.fileSha256`, `${step.dir}/justfile`, step.fileSha256);
    if (step.bodySha256 !== undefined) hold(`${at}.bodySha256`, 'justfile', step.bodySha256, { recipe: `_gate-${project}` });
    named(step.fixtureInputs, `${at}.fixtureInputs`);
  }
  for (const [cwd, config] of Object.entries(inventory.lookup?.cargo?.workspaceConfigs ?? {})) {
    hold(`lookup.cargo.workspaceConfigs[${JSON.stringify(cwd)}].sha256`, `${config.directory ?? cwd}/.cargo/config.toml`, config.sha256, { mode: config.mode ?? 'nothing' });
  }
  const walk = (value, at) => {
    if (value && typeof value === 'object') {
      for (const [name, next] of Object.entries(value)) {
        const plain = ['sha256', 'fileSha256', 'bodySha256', 'fixtureInputs', 'cargo', 'workspaceConfigs'].includes(name);
        walk(next, !at ? name : plain ? `${at}.${name}` : `${at}[${JSON.stringify(name)}]`);
      }
    } else if (typeof value === 'string' && HEX.test(value) && !claimed.has(at)
        // The installed package closures: no committed file has these digests.
        && !/^lookup\["node"\].*\["authenticated(?:Package)?Closure"\]$/.test(at)) {
      unknown.push(`${INVENTORY} ${at}`);
    }
  };
  walk(inventory, '');

  const constant = name => new RegExp(`^const ${name} = '([^']+)';$`, 'm').exec(keyText)?.[1];
  const suite = /^const NAMED_SUITE = \{\n([\s\S]*?)^\};$/m.exec(keyText)?.[1] ?? '';
  const suitePath = { runner: 'path', list: 'list', file: 'file' };
  keyText.split('\n').forEach((line, i) => {
    // A pin is found by where it stands, so a mistyped value is a pin that does not match. Only a whole
    // literal is a value: one that goes on after its quote is a form this check does not know.
    const known = new Set();
    let sites = [...line.matchAll(/^const \w+_SHA256 = |sha\(sources\.get\((?:runner|list|file)\) \?\? ''\) [!=]== /g)].length;
    const keep = (pin, path, sha256) => { if (path) { sites -= 1; known.add(sha256); pins.push({ file: RECIPE_KEY, pin, path, sha256 }); } };
    const program = /^const (\w+)_SHA256 = (['"`])([^'"`]*)\2;\s*(?:\/\/.*)?$/.exec(line);
    if (program) keep(`${program[1]}_SHA256`, constant(`${program[1]}_PROGRAM`), program[3]);
    for (const [, name, , sha256] of line.matchAll(/sha\(sources\.get\((runner|list|file)\) \?\? ''\) [!=]== (['"`])([^'"`]*)\2(?=\s*(?:&&|\|\||[);]))/g)) {
      keep(`NAMED_SUITE ${name}`, new RegExp(`^\\s+${suitePath[name]}: '([^']+)'`, 'm').exec(suite)?.[1], sha256);
    }
    const strange = [...line.matchAll(/['"`]([0-9a-f]{64})['"`]/g)].some(([, digest]) => !known.has(digest));
    if (sites > 0 || strange) unknown.push(`${RECIPE_KEY} line ${i + 1}`);
  });
  return { pins, unknown };
}

/** The bytes and mode of each path in the working files, null for one that is gone. */
const workingFiles = root => paths => paths.map(path => {
  try {
    const stat = lstatSync(join(root, path));
    if (!stat.isFile()) return null;
    return { bytes: readFileSync(join(root, path)), mode: stat.mode & 0o100 ? '100755' : '100644' };
  } catch (error) {
    if (error.code === 'ENOENT' || error.code === 'ENOTDIR') return null;
    throw error;
  }
});

/** The same of one commit, in two processes for all paths. */
const committedFiles = (root, commit, spawn) => paths => {
  // As gate-bootstrap-inventory.mjs reads: no replacement object, graft or fetch stands in for the commit.
  const env = { ...gitEnv(), GIT_NO_REPLACE_OBJECTS: '1', GIT_NO_LAZY_FETCH: '1', GIT_GRAFT_FILE: '/dev/null', GIT_ALLOW_PROTOCOL: '' };
  const git = (args, options) => {
    const r = spawn('git', ['--literal-pathspecs', '-C', root, ...args], { maxBuffer: 256 * 1024 * 1024, env, ...options });
    if (r.status !== 0) throw new Error(`git ${args[0]}: ${String(r.stderr || r.error?.message || `exit ${r.status}`).trim().split('\n')[0]}`);
    return r.stdout;
  };
  const entries = new Map(git(['ls-tree', '-z', '--full-tree', commit, '--', ...new Set(paths)]).toString('utf8').split('\0').filter(Boolean)
    .map(entry => { const [mode, type, oid] = entry.split('\t', 1)[0].split(' '); return [entry.slice(entry.indexOf('\t') + 1), { mode, type, oid }]; }));
  const oids = [...new Set([...entries.values()].filter(entry => entry.type === 'blob').map(entry => entry.oid))];
  const out = oids.length ? git(['cat-file', '--batch'], { input: oids.map(oid => `${oid}\n`).join('') }) : Buffer.alloc(0);
  const blobs = new Map();
  let at = 0;
  for (const oid of oids) {
    const end = out.indexOf(10, at);
    const head = out.toString('utf8', at, end);
    const size = Number(/^[0-9a-f]+ blob (\d+)$/.exec(head)?.[1] ?? NaN);
    if (Number.isNaN(size)) throw new Error(`git cat-file gave no bytes of ${oid}`);
    blobs.set(oid, out.subarray(end + 1, end + 1 + size));
    at = end + 2 + size;
  }
  return paths.map(path => {
    const entry = entries.get(path);
    return entry?.type === 'blob' ? { bytes: blobs.get(entry.oid), mode: entry.mode } : null;
  });
};

/** gate-recipe-key.mjs writes a recipe body with its keys sorted before it takes the digest. */
const canonical = value => (Array.isArray(value) ? value.map(canonical)
  : value && typeof value === 'object' ? Object.fromEntries(Object.keys(value).sort().map(key => [key, canonical(value[key])])) : value);

/** The recipes of a root justfile as `just` dumps them, or why they cannot be compared. */
function dumpedRecipes(text, keyText, { env, spawn }) {
  // As gate-recipe-key.mjs: `just` would read an imported file, from anywhere on this device.
  if (/^(?:import|mod)\??[ \t]/m.test(text)) return { why: 'the justfile has an import or module, which no recipe key accepts' };
  const clean = Object.fromEntries(Object.entries(env).filter(([name]) => !name.startsWith('JUST_')));
  const options = { encoding: 'utf8', env: clean, timeout: JUST_TIMEOUT, killSignal: 'SIGKILL', maxBuffer: 64 * 1024 * 1024 };
  const failed = r => r.error?.message || String(r.stderr || '').trim().split('\n')[0] || `exit ${r.status}`;
  const asked = spawn('just', ['--version'], options);
  if (asked.status !== 0) return { why: `just did not run (${failed(asked)})` };
  const version = String(asked.stdout).trim();
  const admitted = [.../ADMITTED_JUST = Object\.freeze\(\[([^\]]*)\]\)/.exec(keyText)?.[1].matchAll(/'([^']+)'/g) ?? []].map(found => found[1]);
  if (!admitted.includes(version)) return { why: `${version} is not an admitted version (${admitted.join(', ') || 'none read'})` };
  const dir = mkdtempSync(join(tmpdir(), 'gate-audited-pins-'));
  try {
    writeFileSync(join(dir, 'justfile'), text);
    const r = spawn('just', ['--justfile', join(dir, 'justfile'), '--working-directory', dir, '--dump', '--dump-format', 'json'], { ...options, cwd: dir });
    if (r.status !== 0) return { why: `just --dump failed (${failed(r)})` };
    return { recipes: JSON.parse(r.stdout).recipes ?? {} };
  } finally { rmSync(dir, { recursive: true, force: true }); }
}

function judge({ read, changed, projects, red, env, spawn }) {
  const [inventory, key] = read([INVENTORY, RECIPE_KEY]);
  if (!inventory) return null; // a tree without the gate machinery
  const keyText = key?.bytes.toString('utf8') ?? '';
  let held;
  try { held = heldPins(inventory.bytes.toString('utf8'), keyText); } catch (error) {
    return row(red, `${INVENTORY} could not be read: ${String(error.message).split('\n')[0]}`, 'repair the file; every orchestrator gate reads it');
  }
  const { pins, unknown } = held;
  const own = new Set([INVENTORY, RECIPE_KEY, ...pins.map(pin => pin.path)]);
  if (changed && !changed.some(path => own.has(path)) && !projects.some(project => PIN_PROJECTS.includes(project.name))) return null;
  const paths = [...own];
  const files = new Map(read(paths).map((file, i) => [paths[i], file]));
  const stale = [];
  const notes = unknown.map(where => `${where} holds a digest in a form this check does not know`);
  let dumped = null;
  for (const pin of pins) {
    const file = files.get(pin.path);
    let now = file ? sha(file.bytes) : null;
    if (pin.recipe && file) {
      dumped ??= dumpedRecipes(file.bytes.toString('utf8'), keyText, { env, spawn });
      if (dumped.why) { notes.push(`${pin.file} ${pin.pin} not compared: ${dumped.why}`); continue; }
      const recipe = dumped.recipes[pin.recipe];
      now = recipe ? sha(JSON.stringify(canonical(recipe.body))) : null;
    }
    const gone = pin.recipe && file ? `the recipe ${pin.recipe} is gone` : 'the file is gone';
    if (now !== pin.sha256) {
      stale.push({ ...pin, says: `${pin.file} ${pin.pin} (pinned ${String(pin.sha256 ?? 'nothing').slice(0, 12)}, ${now ? `now ${now.slice(0, 12)}` : gone})`, now });
    }
    if (file && pin.mode && file.mode !== pin.mode) {
      const name = pin.pin.replace(/\.sha256$/, '.mode');
      stale.push({ ...pin, pin: name, says: `${pin.file} ${name} (pinned ${pin.mode}, now ${file.mode})`, now: file.mode });
    }
  }
  if (!stale.length && !notes.length) return row('ok', `${pins.length} pins`);
  if (!stale.length) {
    return row('WARN', notes.join('; '), [dumped?.why && 'put an admitted just first on PATH and ask again, or let a device that has one compare the recipe bodies',
      unknown.length && 'bring gate-audited-pins.mjs into step with the new form'].filter(Boolean).join('; '));
  }
  const moves = stale.map(({ file, pin, path, now }) => `${file} ${pin} → ${now ?? `remove it, or restore ${path}`}`);
  const chain = stale.some(pin => pin.file === RECIPE_KEY) ? `. ${RECIPE_KEY} is pinned in ${INVENTORY}: set its own pins first, then ask again` : '';
  return row(red, [`${stale.length} stale pin${stale.length === 1 ? '' : 's'}: ${stale.map(pin => pin.says).join('; ')}`, ...notes].join('; '),
    `a pin stands for a review: read each change, then set ${moves.join('; ')}${chain}. To list them: node genesis/orchestrator/gate-audited-pins.mjs`);
}

/** The rows of this push, or of the working files without one; null when nothing here was touched. */
export function checkAuditedPins({ root, env = process.env, changed = null, projects = [], spawn = spawnSync }) {
  const refs = String(env.GATE_PUSH_REFS ?? '').split('\n').map(line => line.trim().split(/\s+/)).filter(fields => fields.length === 3);
  if (!refs.length) {
    const found = judge({ read: workingFiles(root), changed, projects, red: 'WARN', env, spawn });
    return found && [found];
  }
  const commits = new Map();
  for (const [ref, commit] of refs) {
    if (/^0+$/.test(commit)) continue;
    if (/^refs\/heads\/(dev|main)$/.test(ref)) commits.set(commit, 'REFUSED');
    else if (!commits.has(commit)) commits.set(commit, 'WARN');
  }
  const rows = [...commits].map(([commit, red]) => {
    try { return judge({ read: committedFiles(root, commit, spawn), changed, projects, red, env, spawn }); } catch (error) {
      return row(red, `the pins of ${commit.slice(0, 12)} could not be compared: ${String(error?.message || error).split('\n')[0]}`,
        'node genesis/orchestrator/gate-audited-pins.mjs compares the working files');
    }
  }).filter(Boolean);
  return rows.length ? rows : null;
}

if (process.argv[1] && import.meta.url === new URL(`file://${process.argv[1]}`).href) {
  const root = process.argv[2] || fileURLToPath(new URL('../..', import.meta.url));
  const rows = checkAuditedPins({ root }) ?? [];
  for (const r of rows) process.stdout.write(`${r.level} ${r.check}: ${r.why}${r.cure ? `\n  cure: ${r.cure}` : ''}\n`);
  if (rows.some(r => r.level !== 'ok')) process.exitCode = 1;
}
