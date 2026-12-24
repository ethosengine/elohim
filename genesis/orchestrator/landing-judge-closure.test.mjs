// Holds the judge list (landing-judge.mjs) to the files that decide what a check or a gate does: the
// crates of epr and ark, the files those include when they are compiled, the data files the rule
// engine names, and the programs the build manifests name.
//
// It reads literal names only. A path a program puts together from parts, or takes from another
// file, is not found here.
import assert from 'node:assert/strict';
import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs';
import { join, posix } from 'node:path';
import { test } from 'node:test';
import { judgePath } from './landing-judge.mjs';

const TOP = join(import.meta.dirname, '../..');
const text = path => readFileSync(join(TOP, path), 'utf8');
const isFile = path => existsSync(join(TOP, path)) && statSync(join(TOP, path)).isFile();
const under = (dir, ending) => readdirSync(join(TOP, dir), { recursive: true }).filter(name => name.endsWith(ending)
  && !/(^|\/)(target|node_modules)\//.test(name)).map(name => posix.join(dir, name));

/** The directories of every crate the epr and ark binaries are built from. */
function crates() {
  // Follows `path` dependencies, direct or through the workspace, but not those only tests use.
  const manifest = dir => readFileSync(join(TOP, dir, 'Cargo.toml'), 'utf8');
  const sections = text => text.split(/^(?=\[)/m).filter(part => !/^\[[^\]]*dev-dependencies/.test(part)).join('');
  const seen = new Set();
  const visit = dir => {
    if (seen.has(dir)) return;
    seen.add(dir);
    const text = sections(manifest(dir));
    const follow = (from, path) => { const at = posix.join(from, path); if (!path.endsWith('.rs')) visit(at); };
    if (dir !== 'elohim') for (const [, path] of text.matchAll(/^[\w-]+\s*=\s*\{[^}]*\bpath\s*=\s*"([^"]+)"/gm)) follow(dir, path);
    for (const [, name] of text.matchAll(/^([\w-]+)(?:\.workspace\s*=\s*true|\s*=\s*\{[^}]*\bworkspace\s*=\s*true)/gm)) {
      for (let root = dir; root !== '.'; root = posix.dirname(root)) {
        if (!existsSync(join(TOP, root, 'Cargo.toml')) || !/^\[workspace\]/m.test(manifest(root))) continue;
        const path = new RegExp(`^${name}\\s*=\\s*\\{[^}]*\\bpath\\s*=\\s*"([^"]+)"`, 'm').exec(manifest(root))?.[1];
        if (path) follow(root, path);
        break;
      }
    }
  };
  for (const dir of ['elohim/eprfs/epr-cli', 'elohim/eprfs/eprfs-peer', 'elohim/ark/cli']) visit(dir);
  assert.ok(seen.size > 15, [...seen].join(' '));
  return seen;
}

test('the crates that admission, the roster and ark are built from are all in the judge', () => {
  for (const dir of crates()) assert.ok(judgePath(`${dir}/src/lib.rs`), dir);
});

test('every file those crates include when they are compiled is in the judge', () => {
  const found = new Set();
  for (const dir of crates()) {
    // `elohim` is the workspace root, whose members are walked on their own.
    if (dir === 'elohim') continue;
    for (const file of under(dir, '.rs')) {
      for (const [, own, path] of text(file).replace(/^\s*\/\/.*$/gm, '').matchAll(/include(?:_str|_bytes)?!\(\s*(concat!\(\s*env!\("CARGO_MANIFEST_DIR"\)\s*,\s*)?"([^"]+)"/g)) {
        const target = posix.normalize(own ? `${dir}/${path}` : posix.join(posix.dirname(file), path));
        if (!isFile(target)) continue;
        found.add(target);
        assert.ok(judgePath(target), `${target}, included by ${file}`);
      }
    }
  }
  // Both spellings are read, and one of each leaves its crate.
  for (const path of ['elohim/sdk/schemas/v1/manifest/producer-declaration.schema.json', 'elohim/sdk/schemas/v1/enums/reach-reason.schema.json']) assert.ok(found.has(path), path);
});

test('every data file the rule engine and epr name is in the judge', () => {
  // The projection of the habit atoms carries no rule: the habit-register check compares it with them.
  const free = new Set(['genesis/manifests/habits.yaml']);
  const found = new Set();
  for (const file of [...under('.claude/scripts', '.py').filter(name => !name.includes('/__tests__/')), ...under('elohim/eprfs/epr-cli/src', '.rs')]) {
    for (const [, path] of text(file).matchAll(/["'`]((?:[\w.@-]+\/)+[\w.@-]+\.(?:json|ya?ml|toml))["'`]/g)) {
      if (free.has(path) || !isFile(path)) continue;
      found.add(path);
      assert.ok(judgePath(path), `${path}, named by ${file}`);
    }
  }
  assert.ok(found.has('elohim/sdk/schemas/v1/registries/governance-validators.json'), [...found].join(' '));
});

test('every program a build manifest names is in the judge', () => {
  const program = /\.(?:[cm]?js|sh|bash|py|groovy)$|(^|\/)Jenkinsfile[^/]*$/;
  const strings = value => (typeof value === 'string' ? [value] : value && typeof value === 'object' ? Object.values(value).flatMap(strings) : []);
  const found = new Set();
  const walk = dir => {
    for (const entry of readdirSync(join(TOP, dir), { withFileTypes: true })) {
      const path = posix.join(dir, entry.name);
      if (entry.isDirectory()) { if (!['node_modules', 'target', 'dist', '.git', '.worktrees', 'local-dev'].includes(entry.name) && !existsSync(join(TOP, path, '.git'))) walk(path); continue; }
      if (entry.name !== 'build-manifest.json') continue;
      for (const word of strings(JSON.parse(text(path))).flatMap(value => value.split(/[\s"'`;&|()=,]+/)).filter(value => program.test(value))) {
        for (const name of [posix.normalize(word), posix.join(dir, word)]) {
          if (name.startsWith('..') || !isFile(name)) continue;
          found.add(name);
          assert.ok(judgePath(name), `${name}, named by ${path}`);
        }
      }
    }
  };
  walk('.');
  assert.ok(found.has('app/scripts/check-cem-fresh.mjs') && found.has('elohim/holochain/Jenkinsfile'), [...found].join(' '));
});
