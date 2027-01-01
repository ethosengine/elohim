#!/usr/bin/env node
// Dead-token canary — every var(--name) must reach a declaration that exists.
//
// WHY THIS EXISTS: 184 custom properties (`--text-color-secondary`,
// `--surface-border`, `--radius-md`, …) were read in 1442 places and declared in
// none. CSS says nothing about that. Each one quietly painted its hard-coded
// light fallback, in both themes, so dark pages carried white cards and grey text.
//
// THE RULE: a name read by var() is alive when
//   - the graphos token artifact, which every bundle loads, declares it, or
//   - the component that reads it declares or sets it (same directory), or
//   - it is an override seam: an element publishes it, or a component documents it
//     where it is read, as `@cssprop --name`, for its host to set.
// A name one component declares for itself does not reach another component, so
// that does not count. Stories and specs do not count either: they never ship.
//
// AND THE OTHER WAY ROUND: a component may not declare a name the palette or its
// aliases already hold. That is how /doorway came to wear a second palette: it said
// `--text-primary: #f9fafb` for itself, every use read as alive, and in the dark
// theme half the page was slate and the rest forest.
//
// Tokens live in elohim-library/projects/graphos/tokens. The cure for a red is
// nearly always to bind the semantic name that file already has.
//
// usage: lint-dead-tokens.mjs [--list] [<srcDir> ...]
//   Reports uses inside <srcDir>s (default: everything that ships).
//   --list prints every dead name with its count and exits 0.
import { readdirSync, readFileSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const APP = resolve(dirname(fileURLToPath(import.meta.url)), '..');
// First-party source that reaches a browser through one of the three bundles.
const SHIPPED = [
  'elohim-app/src',
  'lamad/src',
  '../doorway/doorway-app/src',
  'elohim-elements',
  'elohim-library/projects',
];
const SKIP_DIR = new Set([
  'node_modules',
  'dist',
  'coverage',
  '.angular',
  '__docs__',
  'generated',
  'assets',
]);
const SOURCE = /\.(?:css|scss|ts|html)$/;
// Loaded at the document root, so what they declare reaches every component.
const GLOBAL = /graphos\/tokens\//;
// binding.css is not here: a host sets an element's own properties on purpose.
const SHARED = /graphos\/tokens\/(?:palette|aliases)\.css$/;
const REDECLARED = /(?:^|[\s;{])(--[\w-]+)\s*:/g;
const NEVER_SHIPS = /\.(?:spec|test|stories|d)\.ts$/;

function* sources(dir) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) {
      if (!SKIP_DIR.has(entry.name)) yield* sources(path);
    } else if (SOURCE.test(entry.name) && !NEVER_SHIPS.test(entry.name)) {
      yield path;
    }
  }
}

const SEAM = /@css(?:prop|property)\s+(?:\{[^}]*\}\s+)?(?:\[)?(--[\w-]+)/g;
const DECLARED = [
  /(?:^|[\s;{"'`])(--[\w-]+)\s*:/g, //           --x: value   (stylesheet, style="", object key)
  /['"`](--[\w-]+)['"`]\s*[\]:,]/g, //           '--x': v, ['--x'], setProperty('--x', …)
  /\[style\.(--[\w-]+)(?:\.\w+)?\]/g, //         [style.--x]="…"
  /@property\s+(--[\w-]+)/g,
];
const USED = /var\(\s*(--[\w-]+)(?!\$\{|[\w-])/g; // `var(--scale-${n})` is built at run time
const blank = text => text.replace(/[^\n]/g, ' ');
/** Comments describe, they do not paint; blank them but keep the line numbers. */
const withoutComments = text =>
  text.replace(/\/\*[\s\S]*?\*\/|<!--[\s\S]*?-->/g, blank).replace(/(^|\s)\/\/[^\n]*/g, blank);

const alive = new Set();
const shared = new Set(); // what palette.css and aliases.css declare, for every page
const declarations = []; // the same names, declared again by a component
const ownedBy = new Map(); // directory -> names its component declares or sets
const uses = [];
for (const root of SHIPPED) {
  for (const file of sources(join(APP, root))) {
    const text = readFileSync(file, 'utf8');
    if (!text.includes('--')) continue;
    const dir = dirname(file);
    if (!ownedBy.has(dir)) ownedBy.set(dir, new Set());
    const reach = GLOBAL.test(file) ? alive : ownedBy.get(dir);
    for (const [, name] of text.matchAll(SEAM)) alive.add(name);
    const code = withoutComments(text);
    for (const pattern of DECLARED) for (const [, name] of code.matchAll(pattern)) reach.add(name);
    for (const { 1: name, index } of code.matchAll(REDECLARED)) {
      if (SHARED.test(file)) shared.add(name);
      else if (!GLOBAL.test(file)) declarations.push({ file, code, name, at: index + 1 });
    }
    for (const use of code.matchAll(USED)) uses.push({ file, code, name: use[1], at: use.index });
  }
}

const args = process.argv.slice(2);
const list = args.includes('--list');
const targets = args.filter(a => !a.startsWith('--')).map(a => resolve(a));
const inTarget = file =>
  targets.length === 0 || targets.some(t => !relative(t, file).startsWith('..'));
const dead = uses.filter(
  u => !alive.has(u.name) && !ownedBy.get(dirname(u.file)).has(u.name) && inTarget(u.file)
);

const twice = declarations.filter(d => shared.has(d.name) && inTarget(d.file));
const where = ({ file, code, at }) =>
  `${relative(process.cwd(), file)}:${code.slice(0, at).split('\n').length}`;

if (list) {
  const counts = new Map();
  for (const { name } of dead) counts.set(name, (counts.get(name) ?? 0) + 1);
  for (const [name, n] of [...counts].sort((a, b) => b[1] - a[1])) console.log(`${n}\t${name}`);
  console.log(`${counts.size} undefined name(s), ${dead.length} use(s)`);
  process.exit(0);
}
for (const use of dead) console.error(`dead token: ${where(use)}  var(${use.name})`);
for (const d of twice) console.error(`redeclared token: ${where(d)}  ${d.name}`);
if (dead.length > 0) {
  console.error(
    `\n${dead.length} var() use(s) name a property nothing declares, so they paint their fallback in both themes.`
  );
  console.error(
    'Bind a token from app/elohim-library/projects/graphos/tokens/, or, when a host is meant to'
  );
  console.error('set it, document it where it is read: /* @cssprop --name - what it paints */');
}
if (twice.length > 0) {
  console.error(
    `\n${twice.length} declaration(s) give a shared token a second value, so this component leaves the palette.`
  );
  console.error(
    'Delete the line and use the token. For a value of its own, choose a name of its own.'
  );
}
if (dead.length + twice.length > 0) process.exit(1);
console.log('lint-dead-tokens: clean');
