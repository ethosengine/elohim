import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { loadGateRegistry } from './pipeline-registry.mjs';

const ROOT = resolve(import.meta.dirname, '../..');
const POLICY = JSON.parse(readFileSync(resolve(ROOT, 'genesis/agentic/pool-policy.json'), 'utf8'));

test('every gate project is either reuse-enabled or withheld with one written reason', () => {
  const registry = loadGateRegistry(ROOT);
  const projects = POLICY.gate_reuse?.projects;
  const withheld = POLICY.gate_reuse?.withheld;

  assert.ok(Array.isArray(projects), 'gate_reuse.projects must be an array');
  assert.ok(withheld && typeof withheld === 'object' && !Array.isArray(withheld),
    'gate_reuse.withheld must be an object');
  assert.equal(new Set(projects).size, projects.length, 'gate_reuse.projects must not contain duplicates');

  const enabled = new Set(projects);
  const held = new Set(Object.keys(withheld));
  // An attested project (a submodule pin: brit, rakia, sophia) runs no local recipe and writes no
  // local verdict; its verdict is its pin's upstream CI check (gate-attest.mjs). It is outside
  // gate_reuse, and its manifest is present only when the submodule is checked out, so the
  // accounting below must not depend on that.
  for (const [name, project] of registry) {
    if (project.run?.kind === 'attested') {
      assert.ok(!enabled.has(name) && !held.has(name), `${name} is attested and belongs in neither gate_reuse list`);
      continue;
    }
    assert.notEqual(enabled.has(name), held.has(name),
      `${name} must appear in exactly one of gate_reuse.projects and gate_reuse.withheld`);
  }

  for (const [name, reason] of Object.entries(withheld)) {
    assert.equal(typeof reason, 'string', `${name} withheld reason must be a string`);
    assert.equal(reason, reason.trim(), `${name} withheld reason must not have surrounding whitespace`);
    assert.ok(reason.length > 0, `${name} withheld reason must not be empty`);
    assert.doesNotMatch(reason, /[\r\n]/, `${name} withheld reason must be one line`);
  }

  for (const name of [...enabled, ...held]) {
    assert.ok(registry.has(name), `${name} is named by gate_reuse but is not a registry gate project`);
  }
});

test('a project that declares a device-epr read sits in gate_reuse.projects only when its key carries the device-epr row', async () => {
  // Finding 6 (third ruling, 2026-12-06): a reused verdict of a head-reading gate must have been
  // keyed on the head, or a green from one epr stands in for another. Any project with manifest
  // steps computes closure material, which carries the row whenever it declares; one without steps
  // computes no key, so it must not declare and sit in gate_reuse. Read from these bytes (the suite
  // view has no git), its recipe body and the files under its dir.
  const { DEVICE_EPR_MARKER } = await import('./gate-input-audit.mjs');
  const { recipeBody } = await import('./gate-read-recipe.mjs');
  const { readdirSync, statSync } = await import('node:fs');
  const read = path => { try { return readFileSync(resolve(ROOT, path), 'utf8'); } catch { return ''; } };
  const declaresUnder = dir => {
    let entries;
    try { entries = readdirSync(resolve(ROOT, dir), { withFileTypes: true }); } catch { return false; }
    return entries.some(entry => {
      if (entry.name === 'node_modules' || entry.name.startsWith('.')) return false;
      const path = `${dir}/${entry.name}`;
      if (entry.isDirectory()) return declaresUnder(path);
      return entry.isFile() && statSync(resolve(ROOT, path)).size < 4e6 && read(path).includes(DEVICE_EPR_MARKER);
    });
  };
  const registry = loadGateRegistry(ROOT);
  const unkeyed = [];
  for (const name of POLICY.gate_reuse?.projects || []) {
    const project = registry.get(name);
    if (!project || project.run?.kind === 'attested' || (project.steps || []).length > 0) continue;
    const body = project.run?.recipe ? recipeBody(project, read) : '';
    if (body.includes(DEVICE_EPR_MARKER) || (project.dir !== '.' && declaresUnder(project.dir))) unkeyed.push(name);
  }
  assert.deepEqual(unkeyed, [], 'these declare a device-epr read but compute no key to carry the head');
});
