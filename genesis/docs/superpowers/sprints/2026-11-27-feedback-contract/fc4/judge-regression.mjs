// Replays the judge's lives as they stood at a base revision through two models: the judge's model
// at that revision and the judge's model in this checkout. It prints how many steps read or send
// something different, and exits 1 if any does. A change to the judge's model that claims to leave
// every existing life as it was is checked by running this, not by its author's word.
// It compares READINGS and summary STATES on every base step, and figures when the base
// computes them. Figure changes are permitted only beside a note and a later held aggregate.
//
//   node genesis/docs/superpowers/sprints/2026-11-27-feedback-contract/fc4/judge-regression.mjs <base-rev>
//
// <base-rev> is a commit in which the judge's model had not yet been changed: for station FC-13 it is
// the parent of the commit that taught the judge a closed report and a released tie. The base's files
// are read from the object store (`brit show`, or `git show` where brit is not installed) and copied
// to a temporary directory that keeps their paths, because the model finds its mapping by a relative
// path. Nothing in the repository is written.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const base = process.argv[2];
if (!base) {
  console.error('usage: node judge-regression.mjs <base-rev>');
  process.exit(2);
}
const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../../../../../..');
const model = 'genesis/orchestrator/reading-and-summary-model.mjs';
const sprint = 'genesis/docs/superpowers/sprints/2026-11-27-feedback-contract/fc4/';
const show = path => {
  for (const tool of ['brit', 'git']) {
    try {
      return execFileSync(tool, ['-C', root, 'show', `${base}:${path}`], { maxBuffer: 1 << 28, stdio: ['ignore', 'pipe', 'ignore'] });
    } catch { /* try the next tool */ }
  }
  throw new Error(`cannot read ${path} at ${base}`);
};
const scratch = mkdtempSync(join(tmpdir(), 'judge-regression-'));
try {
  for (const path of [model, `${sprint}reading-to-state.json`, `${sprint}lives.json`]) {
    mkdirSync(dirname(join(scratch, path)), { recursive: true });
    writeFileSync(join(scratch, path), show(path));
  }
  const before = await import(pathToFileURL(join(scratch, model)).href);
  const after = await import(pathToFileURL(join(root, model)).href);
  const lives = JSON.parse(show(`${sprint}lives.json`).toString());
  let steps = 0, readingDifferences = 0, summaryStateDifferences = 0;
  const differing = [], figureDifferences = [];
  const figureLives = new Set();
  for (const life of lives) {
    const posture = life.decision10 === 'machine-may-close' ? false : undefined;
    let a = before.start(posture, life.closedPrecedence), b = after.start(posture, life.closedPrecedence);
    for (const [index, step] of life.steps.entries()) {
      a = before.apply(a, step.event);
      b = after.apply(b, step.event);
      const af = before.facts(a), bf = after.facts(b);
      const ar = before.read(af, a.closedPrecedence), br = after.read(bf, b.closedPrecedence);
      const as = before.summaryState(ar, af), bs = after.summaryState(br, bf);
      // The base's own lives must hold under the base's own model, or the comparison means nothing.
      assert.equal(ar, step.reading, `${life.name} step ${index + 1}: the base model does not give the base life's reading`);
      assert.equal(as, step.state, `${life.name} step ${index + 1}: the base model does not give the base life's state`);
      if (ar !== br) readingDifferences++;
      if (as !== bs) summaryStateDifferences++;
      if (ar !== br || as !== bs) differing.push(`${life.name} step ${index + 1}: ${ar}/${as} -> ${br}/${bs}`);
      if (before.summaryFigures) {
        const oldFigures = before.summaryFigures(a), newFigures = after.summaryFigures(b);
        if (step.figures !== undefined) assert.deepEqual(oldFigures, step.figures, life.name + ': base figures');
        if (JSON.stringify(oldFigures) !== JSON.stringify(newFigures)) {
          assert.ok(b.notes.length && b.aggregates.some(g => g.at > b.notes.at(-1).at), life.name + ': unrelated figures changed');
          figureLives.add(life.name);
          figureDifferences.push({ life: life.name, step: index + 1, before: oldFigures, after: newFigures });
        }
      }
      steps++;
    }
  }
  console.log(JSON.stringify({ base, lives: lives.length, steps, readingDifferences, summaryStateDifferences, figureLives: [...figureLives], figureDifferences }));
  for (const line of differing) console.log(line);
  process.exitCode = readingDifferences + summaryStateDifferences ? 1 : 0;
} finally {
  rmSync(scratch, { recursive: true, force: true });
}
