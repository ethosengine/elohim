import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { generate, loadLives, output, readOutput, releaseOutput,
  generateReadTable, generateReleaseOrder } from './reading-and-summary-stock.mjs';

for (const [path, generateTable] of [[readOutput, generateReadTable], [releaseOutput, generateReleaseOrder]]) {
  test(`${path.pathname.split('/').at(-1)} is fresh`, () => {
    let actual;
    try { actual = readFileSync(path, 'utf8'); }
    catch (error) { if (error.code !== 'ENOENT') throw error; }
    assert.ok(actual === generateTable(),
      `${path.pathname.split('/').at(-1)} is stale or missing: run node genesis/orchestrator/reading-and-summary-stock.mjs write`);
  });
}

test('generated stock is fresh and includes every life and both-posture step', t => {
  const lives = loadLives();
  const livesSteps = lives.reduce((n, life) => n + life.steps.length, 0);
  let extraSteps = 2 * lives.find(l => l.name === 'f-only-kept').steps.length;
  for (const life of lives.filter(l => l.name.startsWith('a-commitment-'))) for (const posture of [true, false]) {
    const counterpart = lives.find(l => l.name === life.name.replace(/-if-decision-10-lets-the-machine-close$/, '') +
      (posture ? '' : '-if-decision-10-lets-the-machine-close')) ?? life;
    extraSteps += counterpart.steps.length;
  }
  const repair = 'run node genesis/orchestrator/reading-and-summary-stock.mjs write';
  let actual;
  try { actual = readFileSync(output, 'utf8'); }
  catch (error) { if (error.code !== 'ENOENT') throw error; }
  assert.ok(actual === generate(lives), `generated stock is stale or missing: ${repair}`);
  const [header, ...steps] = actual.trimEnd().split('\n').map(line => JSON.parse(line));
  t.diagnostic(`steps: lives=${livesSteps}, extra=${extraSteps}, total=${steps.length}`);
  assert.equal(header.livesSteps, livesSteps);
  assert.equal(header.extraSteps, extraSteps);
  assert.equal(header.steps, livesSteps + extraSteps);
  assert.equal(steps.length, livesSteps + extraSteps);
  assert.ok(steps.length > 0);
  assert.ok(Buffer.byteLength(actual) < 350_000, 'stock must stay below 350 kB');
});

test('what the model compares and the release grammar refuses is refused by the declaration schema too', () => {
  const table = JSON.parse(readFileSync(releaseOutput, 'utf8'));
  const schema = JSON.parse(readFileSync(new URL(
    '../../elohim/sdk/schemas/v1/manifest/producer-declaration.schema.json', import.meta.url), 'utf8'));
  const patterns = [];
  const walk = (node, key) => {
    if (!node || typeof node !== 'object') return;
    if (key === 'release' && typeof node.pattern === 'string') patterns.push(new RegExp(node.pattern));
    for (const [k, v] of Object.entries(node)) walk(v, k);
  };
  walk(schema, null);
  assert.equal(patterns.length, 1, 'the declaration schema has one pattern for a release');
  assert.ok(table.modelOnly.length > 0);
  for (const value of table.modelOnly) {
    // A declaration's release is a string; the lives' whole numbers are this model's short form.
    if (typeof value === 'string') assert.ok(!patterns[0].test(value), `the schema accepts ${JSON.stringify(value)}`);
    else assert.ok(typeof value === 'number' && !Number.isInteger(value), `${JSON.stringify(value)} is not a fraction`);
  }
  // And nothing the two sides both compare is something the schema's grammar would be surprised by
  // being ordered: every compared string is at least MAJOR.MINOR.PATCH.
  for (const value of table.values) if (typeof value === 'string') assert.match(value, /^\d+\.\d+\.\d+/);
});
