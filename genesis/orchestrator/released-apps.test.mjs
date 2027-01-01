// appBundles() in the root Jenkinsfile and RELEASED_APPS in the doorway must match.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

const app = readFileSync(new URL('../../Jenkinsfile', import.meta.url), 'utf8');
const doorway = readFileSync(
  new URL('../../doorway/doorway-service/src/auth/release_rows.rs', import.meta.url),
  'utf8'
);

const names = (source, block, name) => {
  const body = source.match(block)?.[1];
  assert.ok(body, `no match for ${block}`);
  return [...new Set([...body.matchAll(name)].map(([, slug]) => slug))].sort();
};

test('the doorway lists exactly the apps the pipeline delivers', () => {
  const delivered = names(app, /def appBundles\(\) \{([\s\S]*?)\n\}/, /slug: "([^"]+)"/g);
  const listed = names(doorway, /const RELEASED_APPS: &\[&str\] = &\[([^\]]*)\]/, /"([^"]+)"/g);
  assert.ok(delivered.length > 0);
  assert.deepEqual(listed, delivered);
});
