import assert from 'node:assert/strict';
import { readdirSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

import { loadSuite, plan } from './suite-run.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const scripts = resolve(here, '../../app/elohim-app/scripts');

test('every hc shell test runs in the suite or has a one-line reason for staying outside it', () => {
  const suite = loadSuite();
  const discovered = ['', '__tests__'].flatMap(dir =>
    readdirSync(join(scripts, dir)).filter(name => /^hc-.*\.test\.sh$/.test(name)).map(name => join(dir, name)));
  const gated = plan(suite, 'all').filter(step => step.runner === 'bash')
    .map(step => relative(scripts, resolve(here, step.args[0])))
    .filter(name => /^(?:__tests__\/)?hc-[^/]*\.test\.sh$/.test(name));
  const exemptions = Object.entries(suite.hcNotGated);
  for (const [file, reason] of exemptions) {
    assert.ok(typeof reason === 'string' && reason.trim() && !/[\r\n]/.test(reason),
      file + ' needs a one-line reason for running outside the suite');
  }
  // Comparing sorted lists also rejects duplicates, stale entries and exemptions for gated tests.
  assert.deepEqual([...gated, ...exemptions.map(([file]) => file)].sort(), discovered.sort(),
    'add each hc shell test to a bash group in suite-reads.json or to hcNotGated with its reason');
});
