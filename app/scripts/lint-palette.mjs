#!/usr/bin/env node
// Palette canary: pages take their colours from the graphos tokens, and the ones that do
// not yet may only become fewer.
//
// WHY THIS EXISTS: the token contrast test in elohim-core proves every pair the palette
// offers. It says nothing about a page that steps outside it, and the faults people met
// were all there: 99 buttons and badges with literal white words, 2.5:1 once the action
// colour turned light at night, and whole dashboards that stayed white in the dark theme.
//
// TWO RULES
//   1. No literal white on an action or status colour. Those grounds are light in the
//      dark theme. The words on them are var(--el-on-action), which the contrast test holds.
//   2. No file gains a colour literal (hex, rgb(), hsl()). What each file still has is
//      declared in palette-baseline.json as debt. A file that is not listed has none.
//
// usage: lint-palette.mjs <srcDir> [...more]
//        lint-palette.mjs <srcDir> [...more] --write-baseline
//   --write-baseline records counts that went down. It never records one that went up.
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const SCRIPTS = dirname(fileURLToPath(import.meta.url));
const APP = resolve(SCRIPTS, '..');
const BASELINE = join(SCRIPTS, 'palette-baseline.json');
const ALIASES = join(APP, 'elohim-library/projects/graphos/tokens/aliases.css');

const args = process.argv.slice(2);
const targets = args.filter(a => !a.startsWith('--')).map(a => resolve(a));
if (targets.length === 0) {
  console.error('usage: lint-palette.mjs <srcDir> [...more] [--write-baseline]');
  process.exit(2);
}

const SKIP_DIR = new Set([
  'node_modules',
  'dist',
  'coverage',
  '.angular',
  '__docs__',
  'generated',
  'assets',
]);
const STYLED = /\.(?:css|scss|ts|html)$/;
const NEVER_SHIPS = /\.(?:spec|test|stories|d)\.ts$/;
function* sources(dir) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) {
      if (!SKIP_DIR.has(entry.name)) yield* sources(path);
    } else if (STYLED.test(entry.name) && !NEVER_SHIPS.test(entry.name)) {
      yield path;
    }
  }
}

/** Comments describe, they do not paint; blank them but keep the line numbers. */
const blank = text => text.replace(/[^\n]/g, ' ');
const withoutComments = text =>
  text.replace(/\/\*[\s\S]*?\*\/|<!--[\s\S]*?-->/g, blank).replace(/(^|\s)\/\/[^\n]*/g, blank);

// The solid grounds, and every older name that stands for one.
const SOLID = new Set(
  ['action', 'action-hover', 'success', 'caution', 'error', 'info', 'rest', 'warm'].map(
    n => `--el-${n}`
  )
);
SOLID.add('--lamad-accent-gradient');
const aliases = readFileSync(ALIASES, 'utf8').matchAll(/(--[\w-]+):\s*var\((--el-[\w-]+)\)/g);
for (const [, name, token] of aliases) if (SOLID.has(token)) SOLID.add(name);

const RULE = /\{([^{}]*)\}/g;
const GROUND = /(?:^|[\s;])background(?:-color)?:[^;]*?var\(\s*(--[\w-]+)/;
const WHITE = /(?:^|[\s;])color:\s*(?:white|#fff(?:fff)?)\s*(?:!important\s*)?(?:;|$)/i;
const LITERAL = /(?<!&)#(?:[\da-f]{8}|[\da-f]{6}|[\da-f]{3,4})\b|\b(?:rgb|hsl)a?\(\s*[\d.]/gi; // not the entity &#8226;

const failures = [];
const counts = new Map();
for (const target of targets) {
  for (const file of sources(target)) {
    const code = withoutComments(readFileSync(file, 'utf8'));
    const found = code.match(LITERAL)?.length ?? 0;
    if (found > 0) counts.set(relative(APP, file), found);
    for (const { 1: body, index } of code.matchAll(RULE)) {
      const ground = GROUND.exec(body)?.[1];
      if (!SOLID.has(ground) || !WHITE.test(body)) continue;
      const line = code.slice(0, index).split('\n').length;
      failures.push(
        `${relative(process.cwd(), file)}:${line}  white words on var(${ground}). Use color: var(--el-on-action)`
      );
    }
  }
}

const inTarget = file => targets.some(t => !relative(t, join(APP, file)).startsWith('..'));
const seeded = existsSync(BASELINE);
const baseline = seeded ? JSON.parse(readFileSync(BASELINE, 'utf8')) : { files: {} };
const declared = baseline.files;

if (args.includes('--write-baseline')) {
  const isNew = !seeded || !Object.keys(declared).some(inTarget);
  for (const file of Object.keys(declared)) {
    if (inTarget(file) && !counts.has(file)) delete declared[file];
  }
  for (const [file, n] of counts) {
    if (isNew) declared[file] = n;
    else if (n < declared[file]) declared[file] = n;
  }
  baseline.$comment =
    'Colour literals each file still holds. Debt, not permission: a number here may only go down. See lint-palette.mjs.';
  baseline.files = Object.fromEntries(
    Object.entries(declared).sort(([a], [b]) => (a < b ? -1 : 1))
  );
  writeFileSync(
    BASELINE,
    `${JSON.stringify({ $comment: baseline.$comment, files: baseline.files }, null, 2)}\n`
  );
}

let shrunk = 0;
for (const [file, n] of counts) {
  const allowed = baseline.files[file] ?? 0;
  if (n > allowed) {
    failures.push(
      `${relative(process.cwd(), join(APP, file))}  ${n} colour literal(s), ${allowed} allowed`
    );
  }
}
for (const [file, allowed] of Object.entries(baseline.files)) {
  if (inTarget(file) && (counts.get(file) ?? 0) < allowed) shrunk += 1;
}

if (failures.length > 0) {
  for (const failure of failures) console.error(`palette: ${failure}`);
  console.error(
    `\n${failures.length} fault(s). Pick a token by role at the top of app/elohim-library/projects/graphos/tokens/palette.css.`
  );
  console.error(
    'It follows the theme, and its contrast is already checked. If a file moved, move its baseline line.'
  );
  process.exit(1);
}
const total = [...counts.values()].reduce((a, b) => a + b, 0);
console.log(
  `lint-palette: clean (${total} declared literal(s) in ${counts.size} file(s))` +
    (shrunk > 0 ? `. ${shrunk} file(s) improved: record it with --write-baseline` : '')
);
