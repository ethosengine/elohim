/**
 * A file outside elohim-storage that its sources embed (include_str!, include_bytes!) compiles on
 * a device, where the whole tree is present, and fails in CI, where the Dockerfile's `check` stage
 * holds only what it copies. Edge PR-221 #2 (2026-12-24) lost its storage tests that way.
 *
 * Run:
 *   node --test genesis/orchestrator/storage-embedded-files.test.mjs
 */
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { dirname, join, posix, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { dockerfileStages } from './dockerfile-copies.mjs';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..', '..');
const STORAGE = 'elohim/elohim-storage';
const EMBED = /\binclude_(?:str|bytes)!\s*\(\s*"([^"]+)"\s*,?\s*\)/g;

/** Repository paths outside the crate that one source file embeds. */
function outsideEmbeds(path, text) {
  return [...text.matchAll(EMBED)]
    .map(m => posix.normalize(posix.join(posix.dirname(path), m[1])))
    .filter(p => !p.startsWith(`${STORAGE}/`));
}

function crateEmbeds() {
  const src = join(root, STORAGE, 'src');
  const found = new Set();
  for (const entry of readdirSync(src, { recursive: true, withFileTypes: true })) {
    if (!entry.isFile() || !entry.name.endsWith('.rs')) continue;
    const file = join(entry.parentPath, entry.name);
    for (const p of outsideEmbeds(relative(root, file), readFileSync(file, 'utf8'))) found.add(p);
  }
  return [...found].sort();
}

/** Build-context sources that reach `name`: its own copies and those of every stage it descends from. */
function sourcesReaching(name, text) {
  const stages = new Map(dockerfileStages(text).map(s => [s.name, s]));
  const sources = [];
  for (let stage = stages.get(name); stage; stage = stages.get(stage.parent)) {
    for (const copy of stage.copies) sources.push(...(copy.sources ?? []).map(s => s.replace(/\/$/, '')));
  }
  return sources;
}

const missing = (embeds, sources) => embeds.filter(p => !sources.some(s => p === s || p.startsWith(`${s}/`)));

const dockerfile = readFileSync(join(root, STORAGE, 'Dockerfile'), 'utf8');

test('every file storage embeds from outside its crate is copied into the check stage', () => {
  const embeds = crateEmbeds();
  assert.ok(embeds.length > 5, `the scan found only ${embeds.length} embedded files`);
  assert.deepEqual(missing(embeds, sourcesReaching('check', dockerfile)), [],
    'embedded by elohim-storage but never copied into its check stage: cargo test --lib cannot compile in CI');
});

test('a dropped COPY and an embed split over two lines are both seen', () => {
  const file = 'elohim/eprfs/epr-cli/tests/fixtures/graduation-passing-case.json';
  const without = dockerfile.split('\n').filter(l => !l.startsWith(`COPY ${file} `)).join('\n');
  assert.notEqual(without, dockerfile, 'the COPY was not found');
  assert.deepEqual(missing(crateEmbeds(), sourcesReaching('check', without)), [file]);
  assert.deepEqual(outsideEmbeds(`${STORAGE}/src/a.rs`, 'include_str!(\n  "../../sdk/x.json"\n)'), ['elohim/sdk/x.json']);
});
