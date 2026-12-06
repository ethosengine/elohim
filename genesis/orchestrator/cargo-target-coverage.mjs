#!/usr/bin/env node
// Cargo target coverage check.
//
// For every Cargo.toml whose path is itself covered by at least one
// build-manifest source glob, verify that each declared `[[bin]]`,
// `[[bench]]`, and `[[example]]` target's source file is ALSO covered
// by some manifest glob. The CLI also discovers integration test targets with
// Cargo and verifies that each selects its own gate (cargo-test-coverage.mjs).
//
// Why this exists:
//   Adding a new `[[bench]]` to a Cargo.toml is a one-line change that
//   silently changes the build surface — a new file under `benches/`
//   becomes part of the crate, but if `benches/**` isn't in any
//   manifest source list, the orchestrator's quality gate won't trip
//   on changes to that file. The dep-cache placeholder layer in the
//   crate's Dockerfile will also blow up at manifest-parse time in CI.
//   Local pre-push gates use real files on disk and don't catch
//   either failure mode. We hit this twice in one shift on the
//   2026-05-17 graph-native landing.
//
// Library usage: import { findUncoveredTargets } from './cargo-target-coverage.mjs'
// CLI usage:     node cargo-target-coverage.mjs

import { readFileSync } from 'node:fs';
import { basename, dirname, resolve, relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import picomatch from 'picomatch';
import { findUnselectedTests } from './cargo-test-coverage.mjs';
import { auditDeadline, checkSource, remainingMs, trackedFiles } from './cargo-test-inventory.mjs';

const TARGET_KINDS = ['bin', 'bench', 'example'];

/**
 * Extract `[[bin]]`, `[[bench]]`, and `[[example]]` targets from a Cargo.toml.
 * Returns [{ kind, name, path }] where `path` may be null if not explicit.
 *
 * Hand-rolled extractor — Cargo array-of-table sections are well-formed
 * enough for a regex-based pass; we deliberately avoid pulling in a TOML
 * dep for one narrow use.
 */
export function extractCargoTargets(cargoTomlText) {
  const targets = [];
  // Match array-of-table headers: [[bin]] / [[bench]] / [[example]]
  // Allow trailing comments after `]]`.
  const headerRe = /^\s*\[\[(bin|bench|example)\]\]\s*(?:#.*)?$/gm;
  let match;
  while ((match = headerRe.exec(cargoTomlText)) !== null) {
    const kind = match[1];
    const bodyStart = match.index + match[0].length;
    // Body ends at the next section header (any `[...]` at line start).
    const nextSection = /^\s*\[/gm;
    nextSection.lastIndex = bodyStart;
    const next = nextSection.exec(cargoTomlText);
    const bodyEnd = next ? next.index : cargoTomlText.length;
    const body = cargoTomlText.slice(bodyStart, bodyEnd);
    const nameMatch = /^\s*name\s*=\s*"([^"]+)"/m.exec(body);
    const pathMatch = /^\s*path\s*=\s*"([^"]+)"/m.exec(body);
    if (!nameMatch) continue; // malformed — cargo would reject; skip
    targets.push({
      kind,
      name: nameMatch[1],
      path: pathMatch ? pathMatch[1] : null,
    });
  }
  return targets;
}

/**
 * Candidate source paths for a target, relative to repo root.
 * Returns every conventional location cargo would accept, so a manifest
 * covering ANY of them counts as coverage.
 */
export function candidateTargetPaths(target, crateDir) {
  if (target.path) {
    return [posixJoin(crateDir, target.path)];
  }
  switch (target.kind) {
    case 'bin':
      return [
        posixJoin(crateDir, `src/bin/${target.name}.rs`),
        posixJoin(crateDir, `src/bin/${target.name}/main.rs`),
        // sole-bin convention (cargo allows `[[bin]] name = "<pkg>"` to bind to src/main.rs)
        posixJoin(crateDir, 'src/main.rs'),
      ];
    case 'bench':
      return [
        posixJoin(crateDir, `benches/${target.name}.rs`),
        posixJoin(crateDir, `benches/${target.name}/main.rs`),
      ];
    case 'example':
      return [
        posixJoin(crateDir, `examples/${target.name}.rs`),
        posixJoin(crateDir, `examples/${target.name}/main.rs`),
      ];
    default:
      return [];
  }
}

function posixJoin(...parts) {
  return parts
    .map((p, i) => (i === 0 ? p.replace(/\/+$/, '') : p.replace(/^\/+|\/+$/g, '')))
    .filter(Boolean)
    .join('/')
    // Cargo accepts `path = "./benches/x.rs"` (every gitoxide crate declares benches so);
    // a literal `./` segment never matches a `<dir>/**` glob, so drop it.
    .split('/')
    .filter(segment => segment !== '.')
    .join('/');
}

/** Discover tracked Cargo manifests, including those in checked-out submodules. */
export function findCargoTomls(rootDir) {
  return [...trackedFiles(rootDir, { deadline: auditDeadline() }, true).keys()].filter(path => basename(path) === 'Cargo.toml');
}

/**
 * Returns an array of glob matchers built from every manifest's
 * `inputs.sources` list (across all steps).
 */
export function buildManifestMatchers(manifests) {
  const matchers = [];
  for (const { content } of manifests) {
    for (const step of Object.values(content.steps || {})) {
      for (const glob of step.inputs?.sources || []) {
        matchers.push({ glob, matcher: picomatch(glob) });
      }
    }
  }
  return matchers;
}

function isCovered(path, matchers) {
  return matchers.some(({ matcher }) => matcher(path));
}

/**
 * Core check. Returns:
 *   {
 *     checked:  [{ cargoFile, targets: [{kind,name,path,candidates}] }],  // tracked crates examined
 *     skipped:  [{ cargoFile, reason }],                                  // not tracked by any manifest
 *     gaps:     [{ cargoFile, target, candidates }],                      // FAILS — declared but uncovered
 *   }
 *
 * A Cargo.toml is "tracked" iff its own path is matched by at least one
 * manifest source glob. Vendored / forked / out-of-tree crates that
 * nobody covers are skipped silently.
 */
export function findUncoveredTargets(rootDir, manifests, cargoFiles = findCargoTomls(rootDir), deadline = Infinity, files = new Map()) {
  const matchers = buildManifestMatchers(manifests);
  const checked = [];
  const skipped = [];
  const gaps = [];
  const diagnostics = [];

  for (const cargoFile of cargoFiles) {
    remainingMs(deadline, cargoFile);
    if (!isCovered(cargoFile, matchers)) {
      skipped.push({ cargoFile, reason: 'no manifest covers Cargo.toml itself' });
      continue;
    }
    let text;
    try {
      checkSource(rootDir, cargoFile, files.get(cargoFile));
      text = readFileSync(resolve(rootDir, cargoFile), 'utf8');
    } catch (err) {
      diagnostics.push(err.message);
      continue;
    }
    const targets = extractCargoTargets(text);
    if (targets.length === 0) continue;

    const crateDir = dirname(cargoFile);
    const targetsRecord = [];
    for (const target of targets) {
      const candidates = candidateTargetPaths(target, crateDir);
      const covered = candidates.some(p => isCovered(p, matchers));
      targetsRecord.push({ ...target, candidates, covered });
      if (!covered) {
        gaps.push({ cargoFile, target, candidates });
      }
    }
    checked.push({ cargoFile, targets: targetsRecord });
  }

  return { checked, skipped, gaps, diagnostics };
}

// ── CLI ──────────────────────────────────────────────────────────

const entry = process.argv[1];
const isMain = entry !== undefined && fileURLToPath(import.meta.url) === resolve(entry);

export function checkCargoCoverage(ROOT, exceptions, { verbose = false, ...inventoryOptions } = {}) {
  const started = performance.now();
  const deadline = auditDeadline(inventoryOptions);
  let manifests, legacy;
  try {
    // Preserve the original bin/bench/example check of checked-out submodules.
    // Both manifest sets come from Git, so build output cannot add a crate or a gate.
    const files = trackedFiles(ROOT, { ...inventoryOptions, deadline }, true);
    const paths = [...files.keys()];
    manifests = paths.filter(path => basename(path) === 'build-manifest.json').map(path => {
      remainingMs(deadline, path);
      checkSource(ROOT, path, files.get(path));
      return { path: './' + path, content: JSON.parse(readFileSync(resolve(ROOT, path), 'utf8')) };
    });
    legacy = findUncoveredTargets(ROOT, manifests, paths.filter(path => basename(path) === 'Cargo.toml'), deadline, files);
  } catch (error) {
    console.error(error.message);
    return 1;
  }
  const { checked, skipped, gaps } = legacy;

  console.log(`Checked ${checked.length} tracked crate(s); skipped ${skipped.length} (no manifest covers Cargo.toml).\n`);

  if (verbose) {
    for (const { cargoFile, targets } of checked) {
      console.log(`  ${cargoFile}`);
      for (const t of targets) {
        const mark = t.covered ? '✓' : '✗';
        console.log(`    ${mark} [[${t.kind}]] ${t.name}${t.path ? ` (path = "${t.path}")` : ''}`);
      }
    }
    console.log();
  }

  const integration = findUnselectedTests(ROOT, manifests, exceptions, { ...inventoryOptions, deadline });
  const seconds = ((performance.now() - started) / 1000).toFixed(2);
  const diagnostics = new Set([...legacy.diagnostics, ...integration.diagnostics]);
  for (const diagnostic of diagnostics) console.error(diagnostic);
  console.log(`Examined ${integration.manifestCount} Cargo manifests; checked ${integration.checked} test source/gate pairs. Cargo coverage wall clock: ${seconds} s.`);
  for (const { owner, input, ref } of integration.stale) {
    console.error(`  ✗ stale exception for ${ref}: ${owner} ← ${input}; remove it from cargo-test-pending-roll.json.`);
  }
  for (const { owner, input, ref, count } of integration.pending) {
    console.log(`  pending ${ref}: ${owner} ← ${input} (${count} ${count === 1 ? 'pair' : 'pairs'})`);
  }
  const unowned = inventoryOptions.unowned || [];
  if (unowned.length) console.log(`${unowned.length} packages declare ${unowned.reduce((sum, e) => sum + e.testCount, 0)} test targets without a gate owner (cargo-test-unowned.json).`);
  const pendingPairs = integration.pending.reduce((total, declaration) => total + declaration.count, 0);
  console.log(`${integration.pending.length} pending declarations cover ${pendingPairs} source/gate pairs.`);
  for (const { owner, path } of integration.gaps) {
    console.error(`  ✗ ${path} does not select its Cargo gate '${owner}'. Add a gate input to cover it.`);
  }
  if (gaps.length === 0) {
    console.log('  ✓ All declared cargo targets are covered by at least one build-manifest source glob.');
    return diagnostics.size || integration.gaps.length || integration.stale.length ? 1 : 0;
  }

  console.error(`  ✗ ${gaps.length} cargo target(s) declared in a tracked crate but not covered by any manifest source glob:\n`);
  for (const gap of gaps) {
    console.error(`    ${gap.cargoFile}: [[${gap.target.kind}]] '${gap.target.name}'`);
    console.error(`      looked for: ${gap.candidates.join(', ')}`);
    console.error(`      fix: add a glob covering one of those paths to a step in the manifest that already covers ${gap.cargoFile}`);
    console.error('');
  }
  return 1;
}

if (isMain) {
  const root = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
  const exceptions = JSON.parse(readFileSync(new URL('./cargo-test-pending-roll.json', import.meta.url), 'utf8'));
  const unowned = JSON.parse(readFileSync(new URL('./cargo-test-unowned.json', import.meta.url), 'utf8'));
  process.exitCode = checkCargoCoverage(root, exceptions, { unowned, verbose: process.argv.includes('--verbose') || process.argv.includes('-v') });
}
