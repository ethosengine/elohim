// Generated model stock: replace changed top-level values, never merge array elements.
// Checking imports this module; only the explicit `write` command writes a fixture.
import { readFileSync, writeFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { start, apply, facts, read, compareRelease, KEPT_REPORT_HOLDS_A_CLAIM_OPEN } from './reading-and-summary-model.mjs';

export const directory = new URL('../docs/superpowers/sprints/2026-11-27-feedback-contract/fc4/', import.meta.url);
export const output = new URL('stock.generated.jsonl', directory);
export const readOutput = new URL('read-table.generated.json', directory);
export const releaseOutput = new URL('release-order.generated.json', directory);
export const loadLives = () => JSON.parse(readFileSync(new URL('lives.json', directory), 'utf8'));

export function generateReadTable() {
  const names = Object.keys(JSON.parse(readFileSync(new URL('facts.json', directory), 'utf8')).facts);
  if (names.length !== 17) throw new Error('expected seventeen facts');
  const readings = [null, 'reopened', 'stale-emitter', 'cure-available', 'on-watch',
    'retired', 'closed', 'superseded', 'review-due', 'unrecorded', 'open'];
  let codes = '';
  for (let i = 0; i < 2 ** names.length; i++) {
    const f = Object.fromEntries(names.map((name, bit) => [name, Boolean(i & (1 << bit))]));
    const code = readings.indexOf(read(f));
    if (code < 0) throw new Error(`unknown reading at ${i}`);
    codes += code.toString(36); // one character per combination, including the eleventh reading code
  }
  return JSON.stringify({ facts: names, readings, noReading: '0', codes }) + '\n';
}

// Deliberately include spellings that are not releases: the table says what the model does with each.
const releaseCandidates = [
  0, 1, 2, 10, '9007199254740993', '9007199254740993.0.0',
  '0.0.0', '1.0.0', '1.2.3', '1.2.4', '1.10.0', '2.0.0',
  '1.2.3-0', '1.2.3-00', '1.2.3-01', '1.2.3-2', '1.2.3-10',
  '1.2.3-9999999999999999999999999999999999999999',
  '1.2.3-alpha', '1.2.3-alpha.1', '1.2.3-alpha.2', '1.2.3-alpha.10',
  '1.2.3-alpha.beta', '1.2.3-beta', '1.2.3-rc.1', '1.2.3-a',
  '1.2.3-aa', '1.2.3-a-b', '1.2.3-1a', '1.2.3-A',
  '1.2.3+build.1', '1.2.3+build.2', '1.2.3-alpha+build', '01.002.0003',
  // The model compares these; the release grammar refuses them (`modelOnly`).
  1.5, '1.2.3.4', '.0.0', ' 1.2.3', '0x10.0.0',
  '1.2.3-', '1.2.3-a..b', '1.2.3-a_b',
  '', '1', '1.2', 'v1.2.3', '1.x.3', -1, 1e21, null, true, {}, [],
];

// What the Rust port admits as a release: a whole number below 1e21 (the lives' short form of
// MAJOR.0.0), or MAJOR.MINOR.PATCH with optional pre-release identifiers and build metadata.
// The model's comparison does not check what it is given, so it compares some values this
// grammar refuses. Those are listed apart (`modelOnly`): the Rust refuses them on purpose, and
// the test of this file shows the declaration schema refuses each of them as a release too.
export const admitted = value => typeof value === 'number'
  ? Number.isInteger(value) && value >= 0 && value < 1e21
  : typeof value === 'string' && /^\d+\.\d+\.\d+(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?(?:\+[\s\S]*)?$/.test(value);

export function generateReleaseOrder() {
  const values = [], modelOnly = [], refused = [];
  // Refusal is contextual: compareRelease may return before a malformed later
  // field is visited. Self-comparison forces it to visit all three core fields.
  for (const value of releaseCandidates) {
    try { compareRelease(value, value); (admitted(value) ? values : modelOnly).push(value); }
    catch (error) {
      if (admitted(value)) throw new Error(`the grammar admits ${JSON.stringify(value)} and the model refuses it`);
      refused.push({ value, throws: { name: error.name, message: error.message } });
    }
  }
  const signs = values.map(a => values.map(b => Math.sign(compareRelease(a, b))));
  return JSON.stringify({ refusalProbe: 'compareRelease(value, value)', values, signs, modelOnly, refused }) + '\n';
}

// Match the schema test's two extra loops, including its counterpart-life selection.
export function runsFor(lives) {
  const runs = lives.map(life => ({ name: `life:${life.name}`, life,
    posture: life.decision10 === 'machine-may-close' ? false : KEPT_REPORT_HOLDS_A_CLAIM_OPEN }));
  const kept = lives.find(life => life.name === 'f-only-kept');
  if (!kept) throw new Error('missing f-only-kept');
  for (const posture of [true, false]) runs.push({ name: `both:${kept.name}:${posture}`, life: kept, posture });
  for (const life of lives.filter(l => l.name.startsWith('a-commitment-'))) for (const posture of [true, false]) {
    const counterpart = life.name.replace(/-if-decision-10-lets-the-machine-close$/, '') +
      (posture ? '' : '-if-decision-10-lets-the-machine-close');
    runs.push({ name: `both:${life.name}:${posture}`, life: lives.find(l => l.name === counterpart) ?? life, posture });
  }
  return runs;
}

export function generate(lives = loadLives()) {
  const runs = runsFor(lives);
  const livesSteps = lives.reduce((n, life) => n + life.steps.length, 0);
  const steps = runs.reduce((n, run) => n + run.life.steps.length, 0);
  const lines = [{ format: 'feedback-stock-v1', columns: ['run', 'step', 'stock', 'facts', 'reading'], steps, livesSteps, extraSteps: steps - livesSteps,
    starts: { true: start(true), false: start(false) },
    runs: runs.map(({ name, life, posture }) => ({ name, life: life.name, posture, closedPrecedence: life.closedPrecedence ?? "counter-evidence-first", provisional: [...new Set(life.steps.flatMap(s => (s.provisional ?? []).map(p => p.source)))], steps: life.steps.length })) }];
  for (const [run, { name, life, posture }] of runs.entries()) {
    let unit = start(posture, life.closedPrecedence);
    for (const [index, step] of life.steps.entries()) {
      let next;
      try { next = apply(unit, step.event); }
      catch (error) { throw new Error(`${name} step ${index + 1}: cannot replay`, { cause: error }); }
      const stock = Object.fromEntries(Object.entries(next).filter(([key, value]) =>
        JSON.stringify(value) !== JSON.stringify(unit[key])));
      const f = facts(next);
      lines.push([run, index + 1, stock, Object.keys(f).filter(key => f[key]), read(f, next.closedPrecedence)]);
      unit = next;
    }
  }
  return lines.map(line => JSON.stringify(line)).join('\n') + '\n';
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  if (process.argv.length !== 3 || process.argv[2] !== 'write') throw new Error('usage: node genesis/orchestrator/reading-and-summary-stock.mjs write');
  const bytes = generate();
  writeFileSync(output, bytes);
  console.log(`wrote ${JSON.parse(bytes.split('\n')[0]).steps} steps; ${Buffer.byteLength(bytes)} bytes`);
  for (const [path, generateTable] of [[readOutput, generateReadTable], [releaseOutput, generateReleaseOrder]]) {
    const table = generateTable();
    writeFileSync(path, table);
    console.log(`wrote ${path.pathname.split('/').at(-1)}; ${Buffer.byteLength(table)} bytes`);
  }
}
