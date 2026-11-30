// The build-note epochs this repository reads are ONE list: BUILD_NOTE_EPOCHS in
// scripts/brit-attest.mjs, decided through its noteEpoch. A file that reads build notes and keeps
// an epoch list or an epoch comparison of its own would hold a new epoch (brit.build@3) on its own
// schedule; this test finds such a file and fails. It scans JavaScript, TypeScript, Python and
// shell under genesis, .claude, scripts and .husky. Rust under elohim/ (ark's brit_index.rs, the
// epr-cli artifact writers) is outside this scan: it is pinned by a Rust-side test that reads
// scripts/brit-attest.mjs instead. A pattern scan, it can miss a rule on a renamed variable.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { BUILD_NOTE_EPOCHS } from './scripts/brit-attest.mjs';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');

/** Files allowed an epoch comparison of their own, each with why. */
export const ALLOWED = new Map([
  ['genesis/orchestrator/scripts/brit-attest.mjs', 'the one reader: BUILD_NOTE_EPOCHS and noteEpoch live here'],
  ['genesis/a2o/scripts/lib/household-attestation.ts', 'validate notes (brit.validate@2), not build notes: validate, deploy and covenant notes stay at epoch 2 in brit 0.3.16 (ruled 2026-11-30)'],
]);

// A file reads build notes when it names one of these.
const READS_BUILD_NOTES = /brit-build-ref|refs\/notes\/brit\/build|['"]build['"],\s*['"](?:get|find|put)['"]|\bbuild (?:get|find)\b|readBuildNote|findEvidence/;
// An epoch list, or an epoch compared with a literal, in either order; a switch over an epoch; an
// includes() of an epoch on any list but BUILD_NOTE_EPOCHS; Python's `epoch in {1, 2}`.
const PRIVATE_EPOCH = [
  /\bepoch\b[^\n;{}]{0,24}?(?:===|!==|==|!=|<=|>=|<|>)\s*\d/,
  /\b\d+\s*(?:===|!==|==|!=)\s*[\w.?]*\bepoch\b/,
  /\bepochs?\b\s*[:=]\s*(?:Object\.freeze\()?\[\s*\d/i,
  /\bswitch\s*\([^)]*\bepoch\b[^)]*\)/,
  /(?:\]|\b(?!BUILD_NOTE_EPOCHS\b)[A-Za-z_$][\w$]*)\s*\.includes\(\s*[\w.?$]*\bepoch\b/,
  /\bepoch\b['"\])]*\s+(?:not\s+)?in\s*[\[({]\s*\d/,
];

/** Each `{ path, line, text }` in `files` where a build-note reader keeps its own epoch rule. */
export function privateEpochSites(files) {
  const sites = [];
  for (const { path, text } of files) {
    if (ALLOWED.has(path) || !READS_BUILD_NOTES.test(text)) continue;
    text.split('\n').forEach((line, i) => {
      const code = line.replace(/\/\/.*$|#.*$/, '');
      if (PRIVATE_EPOCH.some(re => re.test(code))) sites.push({ path, line: i + 1, text: line.trim() });
    });
  }
  return sites;
}

function trackedSources() {
  const listed = spawnSync('git', ['ls-files', '-z', '--', 'genesis', '.claude', 'scripts', '.husky'], { cwd: ROOT, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });
  assert.equal(listed.status, 0, listed.stderr);
  return listed.stdout.split('\0').filter(path => /\.(?:mjs|cjs|js|ts|py|sh|bash)$/.test(path))
    .filter(path => !/(?:\.test\.|\.spec\.|_test\.py$|\/__tests__\/|\/fixtures\/|node_modules\/)/.test(path))
    .map(path => {
      try { return { path, text: readFileSync(join(ROOT, path), 'utf8') }; } catch { return null; }
    })
    .filter(Boolean);
}

test('no file that reads build notes keeps an epoch list or epoch comparison of its own', () => {
  const sites = privateEpochSites(trackedSources());
  assert.deepEqual(sites, [], `epoch rules outside BUILD_NOTE_EPOCHS (scripts/brit-attest.mjs):\n${sites.map(s => `  ${s.path}:${s.line}: ${s.text}`).join('\n')}`);
});

test('the contract finds a private epoch rule, in each spelling, and spares the allowed files and comments', () => {
  const reader = body => ({ path: 'genesis/x/reader.mjs', text: `spawn('brit-build-ref', ['build', 'get']);\n${body}\n` });
  for (const body of [
    'if (note.epoch === 2) return;', 'if (2 === row.attestation.epoch) x();', 'const epochs = [1, 2];', 'if (n.epoch > 2) held();',
    'if note["epoch"] == 2:', "switch (note.epoch) { case 2: return envelope(); }", 'if (KNOWN.includes(note.epoch)) ok();',
    'if ([1, 2].includes(row.attestation.epoch)) ok();', 'if node.get("epoch") in {1, 2}:', 'if epoch in (1, 2):', 'if note["epoch"] not in [1, 2]:',
  ]) {

    assert.equal(privateEpochSites([reader(body)]).length, 1, body);
  }
  assert.deepEqual(privateEpochSites([reader('// note.epoch === 2 is the envelope')]), [], 'a comment is not a rule');
  assert.deepEqual(privateEpochSites([reader('if (BUILD_NOTE_EPOCHS.includes(note.epoch)) ok();')]), [], 'the one list is the rule');
  assert.deepEqual(privateEpochSites([{ path: 'genesis/x/other.mjs', text: 'if (profile.epoch === 0) ok();' }]), [], 'a file that reads no build note is not in scope');
  for (const path of ALLOWED.keys()) {
    assert.deepEqual(privateEpochSites([{ path, text: "brit-build-ref\nif (note.epoch === 2) x();" }]), [], path);
  }
  assert.deepEqual(BUILD_NOTE_EPOCHS, [1, 2, 3]);
});
