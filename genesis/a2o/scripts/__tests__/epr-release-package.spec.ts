/**
 * Release manifest schema + packager — the `happ-lineage` artifactClass
 * (epic Task 3).
 *
 * Part 1 (schema-only tests) validates manifest objects directly against
 * `elohim/rakia/schemas/v1/release-manifest.schema.json` with the same Ajv
 * setup `epr-release-package.ts --validate` uses (dist/2020.js, strict:
 * false, allErrors: true), without importing the packager module.
 *
 * Part 2 (packager tests) drives the real `epr-release-package.ts` CLI as a
 * subprocess (via `tsx`, `--no-put` so nothing touches the network) rather
 * than importing it — the module exports nothing beyond content-addressing
 * helpers, and reaching into its internals would couple this spec to
 * implementation shape rather than the CLI contract these flags are part of.
 */

import { strict as assert } from 'node:assert';
import { execFile, execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { describe, it } from 'node:test';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';

import * as AjvNs from 'ajv/dist/2020.js';

import type { AddressInfo } from 'node:net';

interface AjvOptions {
  strict?: boolean;
  allErrors?: boolean;
}

const AjvCtor: new (opts: AjvOptions) => AjvNs.default =
  (AjvNs as unknown as { default: new (opts: AjvOptions) => AjvNs.default }).default ??
  (AjvNs as unknown as new (opts: AjvOptions) => AjvNs.default);

// `ELOHIM_RAKIA_ROOT` measures a rakia schema branch before its pin moves —
// the same override the packager and the Rust mirror test honour.
const SCHEMA_PATH = process.env['ELOHIM_RAKIA_ROOT']
  ? path.join(process.env['ELOHIM_RAKIA_ROOT'], 'schemas/v1/release-manifest.schema.json')
  : fileURLToPath(
      new URL('../../../../elohim/rakia/schemas/v1/release-manifest.schema.json', import.meta.url)
    );
const REPO_ROOT = fileURLToPath(new URL('../../../../', import.meta.url));
const TSX_BIN = path.join(REPO_ROOT, 'node_modules/.bin/tsx');
const PACKAGER_SCRIPT = path.join(REPO_ROOT, 'genesis/a2o/scripts/epr-release-package.ts');
const MIGRATE_FROM_HASH = 'uhC0kyvKwO2J5u3mf52tjASWe0ryhdpNYalrSeMGJODF3OpUxyeoH';
const PATH_COMMITMENT_CID = 'uhCEk' + 'A'.repeat(48);

// Flags + artifactClass names repeated across many CLI invocations below —
// named once each so `sonarjs/no-duplicate-string` stays quiet as cases are
// added (same reasoning as `NOTARIZED_EMIT_ARGS` further down).
const FLAG_ARTIFACT = '--artifact';
const FLAG_ARTIFACT_CLASS = '--artifact-class';
const FLAG_APPLIES_TO = '--applies-to';
const FLAG_SOAK_SECS = '--soak-secs';
const FLAG_ATTESTATION_THRESHOLD = '--attestation-threshold';
const FLAG_APPLIES_TO_ROLE = '--applies-to-role';
const ARTIFACT_CLASS_HAPP_LINEAGE = 'happ-lineage';
const ARTIFACT_CLASS_COORDINATOR_BUNDLE = 'coordinator-bundle';

type JsonObject = Record<string, unknown>;

/** Kernel vectors (plan section 2.1; re-derived with @noble/hashes blake3): byte CIDs of fixed inputs. */
const KERNEL_HELLO_WORLD_CID = 'bafkr4igxjga67jykbseaxdmmdgc5a5o3zp3htom2l6mrjznk7fvyggu6eq';
const KERNEL_ABC_CID = 'bafkr4ideg6z2yocgkez77nr3outtvdnvjdcvqrs5phnqh7jvtrwnlpm5qu';
const KERNEL_EMPTY_CID = 'bafkr4ifpcne3t5pzugtkaqcn5i3nzskjtpfslsnnyejlpte2spfoihzsmi';

function loadSchema(): JsonObject {
  return JSON.parse(readFileSync(SCHEMA_PATH, 'utf8')) as JsonObject;
}

function validateManifest(manifest: unknown): { ok: boolean; errors: string[] } {
  const ajv = new AjvCtor({ strict: false, allErrors: true });
  const validate = ajv.compile(loadSchema());
  const ok = validate(manifest);
  const errors = (validate.errors ?? []).map(
    error => `${error.instancePath || '/'} ${error.message ?? 'invalid'}`
  );
  return { ok, errors };
}

/** A minimal, otherwise-valid manifest — every required field present. */
function baseManifest(overrides: JsonObject = {}): JsonObject {
  return {
    kind: 'release-manifest',
    manifestVersion: '2.0',
    channelId: 'runtime:happ:elohim:commons',
    artifactClass: ARTIFACT_CLASS_COORDINATOR_BUNDLE,
    artifacts: [
      {
        // Kernel vector: blake3("hello world") as a byte CID.
        blobCid: KERNEL_HELLO_WORLD_CID,
        bytes: 11,
        profile: { epoch: 0 },
        filename: 'artifact.wasm',
      },
    ],
    appliesTo: {
      roles: {
        node_registry: {
          dnaHash: 'uhC0k' + 'A'.repeat(48),
          coordinatorWasmHashes: [],
        },
      },
    },
    envelope: {
      wireEpochs: [1],
      lineageParentCid: null,
      additiveOnly: true,
    },
    provenance: {
      builderAgent: 'did:elohim:test',
      toolchain: 'rustc 1.90.0 (stable)',
      buildInfo: {},
      builtFrom: { gitCommit: 'abc1234' },
    },
    declaredReach: 'commons',
    adoptionDiscipline: {
      soakSecs: 900,
      attestationThreshold: 2,
      canaryOrder: [],
    },
    ...overrides,
  };
}

void describe('release-manifest schema — happ-lineage artifactClass', () => {
  void it('accepts a coordinator-bundle manifest with no migrateFrom/lineage/path', () => {
    const result = validateManifest(baseManifest());
    assert.equal(result.ok, true, result.errors.join('\n'));
  });

  void it('happ-lineage requires migrateFrom, lineage and path', () => {
    const m = baseManifest({ artifactClass: ARTIFACT_CLASS_HAPP_LINEAGE });
    const before = validateManifest(m);
    assert.equal(before.ok, false, 'missing adoptionDiscipline.path must fail validation');
    const roles = (m['appliesTo'] as JsonObject)['roles'] as JsonObject;
    const nodeRegistry = roles['node_registry'] as JsonObject;
    nodeRegistry['migrateFrom'] = 'uhC0kyvKwO2J5u3mf52tjASWe0ryhdpNYalrSeMGJODF3OpUxyeoH';
    nodeRegistry['lineage'] = [nodeRegistry['migrateFrom']];
    (m['adoptionDiscipline'] as JsonObject)['path'] = { commitmentCid: 'uhCEk' + 'A'.repeat(48) };
    const result = validateManifest(m);
    assert.equal(result.ok, true, result.errors.join('\n'));
  });

  void it('rejects an artifactClass the enum does not name', () => {
    const result = validateManifest(baseManifest({ artifactClass: 'not-a-real-class' }));
    assert.equal(result.ok, false);
  });

  void it('accepts roleBinding.migrateFrom and .lineage as additive fields on any class', () => {
    const m = baseManifest();
    const roles = (m['appliesTo'] as JsonObject)['roles'] as JsonObject;
    const nodeRegistry = roles['node_registry'] as JsonObject;
    nodeRegistry['migrateFrom'] = 'uhC0kyvKwO2J5u3mf52tjASWe0ryhdpNYalrSeMGJODF3OpUxyeoH';
    nodeRegistry['lineage'] = [nodeRegistry['migrateFrom']];
    const result = validateManifest(m);
    assert.equal(result.ok, true, result.errors.join('\n'));
  });

  void it('rejects a commitmentCid that does not match the uhCEk pattern', () => {
    const m = baseManifest({ artifactClass: ARTIFACT_CLASS_HAPP_LINEAGE });
    const roles = (m['appliesTo'] as JsonObject)['roles'] as JsonObject;
    const nodeRegistry = roles['node_registry'] as JsonObject;
    nodeRegistry['migrateFrom'] = 'uhC0kyvKwO2J5u3mf52tjASWe0ryhdpNYalrSeMGJODF3OpUxyeoH';
    nodeRegistry['lineage'] = [nodeRegistry['migrateFrom']];
    (m['adoptionDiscipline'] as JsonObject)['path'] = { commitmentCid: 'not-a-valid-cid' };
    const result = validateManifest(m);
    assert.equal(result.ok, false);
  });

  void it('rejects an empty roleBinding.constitutionRoot', () => {
    // `minLength: 1` on purpose: an empty root is not "undeclared", it is a
    // root nothing can equal, which would refuse every crossing under it.
    const m = baseManifest();
    const roles = (m['appliesTo'] as JsonObject)['roles'] as JsonObject;
    (roles['node_registry'] as JsonObject)['constitutionRoot'] = '';
    assert.equal(validateManifest(m).ok, false);
  });

  void it('rejects roleBinding.lineage with zero items', () => {
    const m = baseManifest();
    const roles = (m['appliesTo'] as JsonObject)['roles'] as JsonObject;
    const nodeRegistry = roles['node_registry'] as JsonObject;
    nodeRegistry['migrateFrom'] = 'uhC0kyvKwO2J5u3mf52tjASWe0ryhdpNYalrSeMGJODF3OpUxyeoH';
    nodeRegistry['lineage'] = [];
    const result = validateManifest(m);
    assert.equal(result.ok, false);
  });
});

// ---------------------------------------------------------------------------
// Part 2 — the packager CLI (--migrate-from / --lineage / --path-commitment)
// ---------------------------------------------------------------------------

function tempArtifact(): string {
  const dir = mkdtempSync(path.join(tmpdir(), 'epr-release-package-spec-'));
  const file = path.join(dir, 'artifact.bin');
  writeFileSync(file, 'happ-lineage-fixture-bytes');
  return file;
}

/** Shells out to the real CLI so `parseArgs` + the manifest literal are under test, not a mock. */
function runPackager(args: string[]): string {
  return execFileSync(TSX_BIN, [PACKAGER_SCRIPT, ...args], {
    encoding: 'utf8',
    cwd: REPO_ROOT,
  });
}

const execFileAsync = promisify(execFile);

/**
 * The async twin of `runPackager`, for the ONE case here that needs it:
 * `--applies-to-from` makes the CLI fetch a fixture server hosted in THIS
 * test process. `execFileSync` blocks this process's event loop until the
 * child exits, so the fixture server's request handler — which runs on that
 * same loop — would never fire and the child would hang until its own fetch
 * timeout. Awaiting `execFile` keeps the loop free to answer the child.
 */
async function runPackagerAsync(args: string[]): Promise<string> {
  const { stdout } = await execFileAsync(TSX_BIN, [PACKAGER_SCRIPT, ...args], {
    encoding: 'utf8',
    cwd: REPO_ROOT,
  });
  return stdout;
}

function appliesToLiteral(): string {
  return JSON.stringify({
    roles: {
      node_registry: { dnaHash: 'uhC0k' + 'B'.repeat(48), coordinatorWasmHashes: [] },
    },
  });
}

function happLineageArgs(artifactPath: string, extra: string[] = []): string[] {
  return [
    FLAG_ARTIFACT,
    artifactPath,
    FLAG_ARTIFACT_CLASS,
    ARTIFACT_CLASS_HAPP_LINEAGE,
    FLAG_APPLIES_TO,
    appliesToLiteral(),
    '--migrate-from',
    `node_registry=${MIGRATE_FROM_HASH}`,
    '--lineage',
    MIGRATE_FROM_HASH,
    FLAG_SOAK_SECS,
    '900',
    FLAG_ATTESTATION_THRESHOLD,
    '2',
    '--no-put',
    ...extra,
  ];
}

const CONSTITUTION_ROOT = 'bafyLineageConstitutionRootForThePackagerSpec';

/**
 * The notarized-path + emit flags every packager case here shares. Hoisted so
 * the three call sites name one array rather than repeating the same four
 * literals — which is also what keeps `sonarjs/no-duplicate-string` quiet as
 * cases are added.
 */
const NOTARIZED_EMIT_ARGS = ['--path-commitment', PATH_COMMITMENT_CID, '--compact', '--strict'];

void describe('epr-release-package.ts CLI — happ-lineage flags', () => {
  void it('assembles a manifest with migrateFrom/lineage/path that passes schema + --strict', () => {
    const stdout = runPackager(happLineageArgs(tempArtifact(), NOTARIZED_EMIT_ARGS));
    const manifest = JSON.parse(stdout) as JsonObject;
    const result = validateManifest(manifest);
    assert.equal(result.ok, true, result.errors.join('\n'));

    const roles = (manifest['appliesTo'] as JsonObject)['roles'] as JsonObject;
    const nodeRegistry = roles['node_registry'] as JsonObject;
    assert.equal(nodeRegistry['migrateFrom'], MIGRATE_FROM_HASH);
    assert.deepEqual(nodeRegistry['lineage'], [MIGRATE_FROM_HASH]);
    assert.deepEqual((manifest['adoptionDiscipline'] as JsonObject)['path'], {
      commitmentCid: PATH_COMMITMENT_CID,
    });
  });

  void it('--constitution-root lands on every crossing role and passes schema + --strict', () => {
    const stdout = runPackager(
      happLineageArgs(tempArtifact(), [
        ...NOTARIZED_EMIT_ARGS,
        '--constitution-root',
        CONSTITUTION_ROOT,
      ])
    );
    const manifest = JSON.parse(stdout) as JsonObject;
    const result = validateManifest(manifest);
    assert.equal(result.ok, true, result.errors.join('\n'));

    const roles = (manifest['appliesTo'] as JsonObject)['roles'] as JsonObject;
    assert.equal((roles['node_registry'] as JsonObject)['constitutionRoot'], CONSTITUTION_ROOT);
  });

  void it('omits constitutionRoot entirely when the flag is not given', () => {
    // Undeclared is a real state, not an empty string: with no installed root
    // either, verify_path skips the root check and says `root: undeclared`.
    // An empty-string field would be a root nothing can equal.
    const stdout = runPackager(happLineageArgs(tempArtifact(), NOTARIZED_EMIT_ARGS));
    const manifest = JSON.parse(stdout) as JsonObject;
    const roles = (manifest['appliesTo'] as JsonObject)['roles'] as JsonObject;
    assert.equal('constitutionRoot' in (roles['node_registry'] as JsonObject), false);
  });

  void it('refuses to package a happ-lineage release without --path-commitment', () => {
    assert.throws(
      () => runPackager(happLineageArgs(tempArtifact())),
      (error: unknown) => {
        const status = (error as { status?: number }).status;
        assert.equal(status, 64, `expected a usage-error exit (64), got ${String(status)}`);
        return true;
      }
    );
  });

  void it('refuses --migrate-from for a role --applies-to did not resolve', () => {
    assert.throws(
      () =>
        runPackager([
          FLAG_ARTIFACT,
          tempArtifact(),
          FLAG_ARTIFACT_CLASS,
          ARTIFACT_CLASS_HAPP_LINEAGE,
          FLAG_APPLIES_TO,
          appliesToLiteral(),
          '--migrate-from',
          `mishpat=${MIGRATE_FROM_HASH}`,
          '--path-commitment',
          PATH_COMMITMENT_CID,
          FLAG_SOAK_SECS,
          '900',
          FLAG_ATTESTATION_THRESHOLD,
          '2',
          '--no-put',
        ]),
      (error: unknown) => {
        const status = (error as { status?: number }).status;
        assert.equal(status, 64, `expected a usage-error exit (64), got ${String(status)}`);
        return true;
      }
    );
  });

  void it('refuses a wait longer than any peer watches, and takes the longest one', () => {
    const args = (secs: string): string[] =>
      happLineageArgs(tempArtifact(), NOTARIZED_EMIT_ARGS).map((arg, index, all) =>
        all[index - 1] === FLAG_SOAK_SECS ? secs : arg
      );
    assert.equal(validateManifest(JSON.parse(runPackager(args('86400')))).ok, true);
    assert.throws(
      () => runPackager(args('86401')),
      (error: { status?: number }) => error.status === 64
    );
  });

  void it('a coordinator-bundle manifest never gains a path field', () => {
    const stdout = runPackager([
      FLAG_ARTIFACT,
      tempArtifact(),
      FLAG_ARTIFACT_CLASS,
      ARTIFACT_CLASS_COORDINATOR_BUNDLE,
      FLAG_APPLIES_TO,
      appliesToLiteral(),
      FLAG_SOAK_SECS,
      '900',
      FLAG_ATTESTATION_THRESHOLD,
      '2',
      '--no-put',
      '--compact',
      '--strict',
    ]);
    const manifest = JSON.parse(stdout) as JsonObject;
    const result = validateManifest(manifest);
    assert.equal(result.ok, true, result.errors.join('\n'));
    assert.equal((manifest['adoptionDiscipline'] as JsonObject)['path'], undefined);
  });
});

/** A literal `appliesTo` naming TWO roles — the shape the 2026-09-06 guard refuses
 * for `coordinator-bundle` when neither role is named via --applies-to-role. */
function twoRoleAppliesToLiteral(): string {
  return JSON.stringify({
    roles: {
      lamad: { dnaHash: 'uhC0k' + 'K'.repeat(48), coordinatorWasmHashes: [] },
      mishpat: { dnaHash: 'uhC0k' + 'L'.repeat(48), coordinatorWasmHashes: [] },
    },
  });
}

function assertUsageFailure(fn: () => unknown, expectedStatus: number): void {
  assert.throws(fn, (error: unknown) => {
    const status = (error as { status?: number }).status;
    assert.equal(status, expectedStatus, `expected exit ${expectedStatus}, got ${String(status)}`);
    return true;
  });
}

void describe('epr-release-package.ts CLI — coordinator-bundle scope guard (2026-09-06)', () => {
  void it('refuses a coordinator-bundle release whose appliesTo resolves to >1 role with no --applies-to-role', () => {
    assertUsageFailure(
      () =>
        runPackager([
          FLAG_ARTIFACT,
          tempArtifact(),
          FLAG_ARTIFACT_CLASS,
          ARTIFACT_CLASS_COORDINATOR_BUNDLE,
          FLAG_APPLIES_TO,
          twoRoleAppliesToLiteral(),
          FLAG_SOAK_SECS,
          '900',
          FLAG_ATTESTATION_THRESHOLD,
          '2',
          '--no-put',
        ]),
      2
    );
  });

  void it('packages fine when the two-role appliesTo is scoped with --applies-to-role for each role', () => {
    const stdout = runPackager([
      FLAG_ARTIFACT,
      tempArtifact(),
      FLAG_ARTIFACT_CLASS,
      ARTIFACT_CLASS_COORDINATOR_BUNDLE,
      FLAG_APPLIES_TO,
      twoRoleAppliesToLiteral(),
      FLAG_APPLIES_TO_ROLE,
      'lamad',
      FLAG_APPLIES_TO_ROLE,
      'mishpat',
      FLAG_SOAK_SECS,
      '900',
      FLAG_ATTESTATION_THRESHOLD,
      '2',
      '--no-put',
      '--compact',
    ]);
    const manifest = JSON.parse(stdout) as JsonObject;
    const roles = (manifest['appliesTo'] as JsonObject)['roles'] as JsonObject;
    assert.deepEqual(new Set(Object.keys(roles)), new Set(['lamad', 'mishpat']));
  });

  void it('packages fine for a single-role appliesTo with no --applies-to-role at all', () => {
    const stdout = runPackager([
      FLAG_ARTIFACT,
      tempArtifact(),
      FLAG_ARTIFACT_CLASS,
      ARTIFACT_CLASS_COORDINATOR_BUNDLE,
      FLAG_APPLIES_TO,
      appliesToLiteral(),
      FLAG_SOAK_SECS,
      '900',
      FLAG_ATTESTATION_THRESHOLD,
      '2',
      '--no-put',
      '--compact',
    ]);
    const manifest = JSON.parse(stdout) as JsonObject;
    const roles = (manifest['appliesTo'] as JsonObject)['roles'] as JsonObject;
    assert.deepEqual(Object.keys(roles), ['node_registry']);
  });
});

// ---------------------------------------------------------------------------
// Part 3 — `--applies-to-from` reads the AUTHORING cell of a crossed role
// (rung5-workspace Task 1; mirrors
// `InstalledReality::from_happ_passport` in
// elohim/elohim-storage/src/services/release_adoption/verify.rs)
// ---------------------------------------------------------------------------

const UNCROSSED_DNA_HASH = 'uhC0k' + 'E'.repeat(48);
const UNCROSSED_ZOME_HASH = 'uhCok' + 'F'.repeat(48);
const CROSSED_BASE_DNA_HASH = 'uhC0k' + 'D'.repeat(48);
const CROSSED_BASE_ZOME_HASH = 'uhCok' + 'G'.repeat(48);
const CROSSED_AUTHORING_DNA_HASH = 'uhC0k' + 'C'.repeat(48);
const CROSSED_AUTHORING_ZOME_HASH = 'uhCok' + 'H'.repeat(48);
const SUNSET_AUTHORING_DNA_HASH = 'uhC0k' + 'J'.repeat(48);

/**
 * A `GET /version` passport carrying three roles: `node_registry` never
 * crossed (no `lineage` view at all — the pre-Task-8 shape); `imagodei`
 * crossed with an OPEN window (`authoringAppId !== readingAppId`, `closed:
 * false`); `mishpat` crossed by SUNSET alone (`closed: true` while
 * `authoringAppId === readingAppId`, exercising the `closed` arm of the
 * crossed predicate independent of the app-id compare).
 */
function lineagePassportFixture(): JsonObject {
  return {
    passport: {
      happ: {
        appId: 'elohim',
        roles: [
          {
            role: 'node_registry',
            dnaHash: UNCROSSED_DNA_HASH,
            coordinatorWasmHashes: { node_registry_coordinator: UNCROSSED_ZOME_HASH },
          },
          {
            role: 'imagodei',
            dnaHash: CROSSED_BASE_DNA_HASH,
            coordinatorWasmHashes: { imagodei_coordinator: CROSSED_BASE_ZOME_HASH },
            lineage: {
              readingAppId: 'elohim',
              authoringAppId: 'elohim@lineage-2026-09-05',
              readingDnaHash: CROSSED_BASE_DNA_HASH,
              authoringDnaHash: CROSSED_AUTHORING_DNA_HASH,
              authoringCoordinatorWasmHashes: { imagodei_coordinator: CROSSED_AUTHORING_ZOME_HASH },
              closed: false,
            },
          },
          {
            role: 'mishpat',
            dnaHash: CROSSED_BASE_DNA_HASH,
            coordinatorWasmHashes: {},
            lineage: {
              readingAppId: 'elohim',
              authoringAppId: 'elohim',
              readingDnaHash: CROSSED_BASE_DNA_HASH,
              authoringDnaHash: SUNSET_AUTHORING_DNA_HASH,
              authoringCoordinatorWasmHashes: {},
              closed: true,
            },
          },
        ],
      },
    },
  };
}

/** Serves one fixed JSON body at `GET /version` on an ephemeral local port. */
async function servePassport(
  body: JsonObject
): Promise<{ url: string; close: () => Promise<void> }> {
  return new Promise((resolve, reject) => {
    const server = createServer((req, res) => {
      if (req.url === '/version') {
        res.writeHead(200, { 'content-type': 'application/json' });
        res.end(JSON.stringify(body));
        return;
      }
      res.writeHead(404);
      res.end();
    });
    server.on('error', reject);
    server.listen(0, '127.0.0.1', () => {
      const address = server.address() as AddressInfo | null;
      if (address === null) {
        reject(new Error('fixture passport server did not bind to a port'));
        return;
      }
      resolve({
        url: `http://127.0.0.1:${address.port}`,
        close: async () => new Promise<void>(res2 => server.close(() => res2())),
      });
    });
  });
}

async function packageFromPassport(
  passport: JsonObject,
  onlyRoles: string[] = []
): Promise<JsonObject> {
  const { url, close } = await servePassport(passport);
  try {
    const stdout = await runPackagerAsync([
      FLAG_ARTIFACT,
      tempArtifact(),
      FLAG_ARTIFACT_CLASS,
      ARTIFACT_CLASS_COORDINATOR_BUNDLE,
      '--applies-to-from',
      url,
      // Scope to the role(s) each case actually asserts on — the packager's
      // coordinator-bundle guard (2026-09-06) refuses a resolved appliesTo
      // with more than one role when --applies-to-role is not given.
      ...onlyRoles.flatMap(role => [FLAG_APPLIES_TO_ROLE, role]),
      FLAG_SOAK_SECS,
      '900',
      FLAG_ATTESTATION_THRESHOLD,
      '2',
      '--no-put',
      '--compact',
      '--strict',
    ]);
    return JSON.parse(stdout) as JsonObject;
  } finally {
    await close();
  }
}

/** Serves one fixed JSON body at ANY path on an ephemeral local port (an adoption projection URL carries a query). */
async function serveAnyJson(
  body: JsonObject
): Promise<{ url: string; close: () => Promise<void> }> {
  return new Promise((resolve, reject) => {
    const server = createServer((_req, res) => {
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify(body));
    });
    server.on('error', reject);
    server.listen(0, '127.0.0.1', () => {
      const address = server.address() as AddressInfo | null;
      if (address === null) {
        reject(new Error('fixture adoption server did not bind to a port'));
        return;
      }
      resolve({
        url: `http://127.0.0.1:${address.port}/db/p2p/adoption?peer=james`,
        close: async () => new Promise<void>(res2 => server.close(() => res2())),
      });
    });
  });
}

const FLEET_MISHPAT_WASM = 'uhCokfb6qTP0X6PdgjxfzwsTo5lJNQaMP-rigSQLJ96ozDJhum4ck';

function adoptionReportFixture(answer: string): JsonObject {
  return {
    controller: { running: true },
    channels: [],
    installedReality: {
      answer,
      appId: 'elohim',
      readAtUnixSecs: 1788704000,
      roles:
        answer === 'present'
          ? {
              mishpat: {
                dnaHash: UNCROSSED_DNA_HASH,
                coordinatorZomes: { mishpat: FLEET_MISHPAT_WASM },
              },
              node_registry: {
                dnaHash: UNCROSSED_DNA_HASH,
                coordinatorZomes: { node_registry_coordinator: UNCROSSED_ZOME_HASH },
              },
            }
          : null,
    },
  };
}

async function packageFromAdoption(report: JsonObject, extra: string[] = []): Promise<string> {
  const { url, close } = await serveAnyJson(report);
  try {
    return await runPackagerAsync([
      FLAG_ARTIFACT,
      tempArtifact(),
      FLAG_ARTIFACT_CLASS,
      ARTIFACT_CLASS_COORDINATOR_BUNDLE,
      '--applies-to-from-adoption',
      url,
      FLAG_SOAK_SECS,
      '900',
      FLAG_ATTESTATION_THRESHOLD,
      '2',
      '--no-put',
      '--compact',
      '--strict',
      ...extra,
    ]);
  } finally {
    await close();
  }
}

void describe('epr-release-package.ts CLI — --applies-to-from-adoption cuts the release FOR the target peer', () => {
  void it("binds each role to the TARGET's installed reality, not the builder's passport", async () => {
    const manifest = JSON.parse(
      // Both roles named explicitly — the packager's coordinator-bundle guard
      // (2026-09-06) refuses inferring "every role the target reports" when
      // more than one resolves and --applies-to-role is not given.
      await packageFromAdoption(adoptionReportFixture('present'), [
        FLAG_APPLIES_TO_ROLE,
        'mishpat',
        FLAG_APPLIES_TO_ROLE,
        'node_registry',
      ])
    ) as JsonObject;
    const result = validateManifest(manifest);
    assert.equal(result.ok, true, result.errors.join('\n'));
    const roles = (manifest['appliesTo'] as JsonObject)['roles'] as JsonObject;
    assert.deepEqual((roles['mishpat'] as JsonObject)['coordinatorWasmHashes'], [
      FLEET_MISHPAT_WASM,
    ]);
    assert.deepEqual((roles['node_registry'] as JsonObject)['coordinatorWasmHashes'], [
      UNCROSSED_ZOME_HASH,
    ]);
  });

  void it('--applies-to-role narrows to the named roles', async () => {
    const manifest = JSON.parse(
      await packageFromAdoption(adoptionReportFixture('present'), [FLAG_APPLIES_TO_ROLE, 'mishpat'])
    ) as JsonObject;
    const roles = (manifest['appliesTo'] as JsonObject)['roles'] as JsonObject;
    assert.deepEqual(Object.keys(roles), ['mishpat']);
  });

  void it('refuses to cut for a peer whose installed reality is unreachable', async () => {
    await assert.rejects(
      packageFromAdoption(adoptionReportFixture('unreachable')),
      (error: Error) => String(error).includes('installed reality is unreachable')
    );
  });
});

void describe('epr-release-package.ts CLI — --applies-to-from lineage-aware derivation', () => {
  void it('an un-crossed role reads base values, byte-identical to the pre-lineage shape', async () => {
    const manifest = await packageFromPassport(lineagePassportFixture(), ['node_registry']);
    const result = validateManifest(manifest);
    assert.equal(result.ok, true, result.errors.join('\n'));
    const roles = (manifest['appliesTo'] as JsonObject)['roles'] as JsonObject;
    assert.equal(
      JSON.stringify(roles['node_registry']),
      JSON.stringify({
        dnaHash: UNCROSSED_DNA_HASH,
        coordinatorWasmHashes: [UNCROSSED_ZOME_HASH],
        coordinatorZomes: { node_registry_coordinator: UNCROSSED_ZOME_HASH },
      })
    );
  });

  void it('an OPEN-window crossed role reads the authoring cell, not the base cell', async () => {
    const manifest = await packageFromPassport(lineagePassportFixture(), ['imagodei']);
    const roles = (manifest['appliesTo'] as JsonObject)['roles'] as JsonObject;
    const imagodei = roles['imagodei'] as JsonObject;
    assert.equal(imagodei['dnaHash'], CROSSED_AUTHORING_DNA_HASH);
    assert.notEqual(imagodei['dnaHash'], CROSSED_BASE_DNA_HASH);
    assert.deepEqual(imagodei['coordinatorWasmHashes'], [CROSSED_AUTHORING_ZOME_HASH]);
  });

  void it('a CLOSED-after-sunset role reads the authoring cell even with a matching app id', async () => {
    return packageFromPassport(lineagePassportFixture(), ['mishpat']).then(manifest => {
      const roles = (manifest['appliesTo'] as JsonObject)['roles'] as JsonObject;
      const mishpat = roles['mishpat'] as JsonObject;
      assert.equal(mishpat['dnaHash'], SUNSET_AUTHORING_DNA_HASH);
      assert.notEqual(mishpat['dnaHash'], CROSSED_BASE_DNA_HASH);
    });
  });

  void it('demotes a crossed role whose authoring cell could not be read ("unknown")', async () => {
    const passport = lineagePassportFixture();
    const happRoles = ((passport['passport'] as JsonObject)['happ'] as JsonObject)[
      'roles'
    ] as JsonObject[];
    const imagodei = happRoles.find(r => r['role'] === 'imagodei') as JsonObject;
    (imagodei['lineage'] as JsonObject)['authoringDnaHash'] = 'unknown';
    // `imagodei` deliberately excluded: it demotes (returns no binding) before
    // an --applies-to-role filter would even apply, so naming it here would
    // make rolesFromPassport refuse with "passport has no role(s): imagodei".
    const manifest = await packageFromPassport(passport, ['node_registry']);
    const roles = (manifest['appliesTo'] as JsonObject)['roles'] as JsonObject;
    assert.equal(
      'imagodei' in roles,
      false,
      'a role whose authoring cell is unreadable is demoted'
    );
    // The peer's other roles still package — one unreadable role does not
    // refuse the whole derivation.
    assert.equal('node_registry' in roles, true);
  });
});

// ---------------------------------------------------------------------------
// Part 4 — the app-bundle class (slice 2 of the elected-content spec, §12.8)
// ---------------------------------------------------------------------------

const APP_CHANNEL_ID = 'runtime:app-bundle:alpha:dev';
const APP_BUNDLE = 'app-bundle';
const LANDING = 'elohim-host-landing';
const ZIP_MIME = 'application/zip';
const BROWSER_ZIP = 'browser.zip';
const FLAG_APP_ARTIFACT = '--app-artifact';

/** Whether the schema under test already carries the app-bundle class (the rakia pin bump). */
function schemaKnowsAppBundle(): boolean {
  const schema = loadSchema() as {
    properties?: { artifactClass?: { enum?: string[] } };
  };
  return schema.properties?.artifactClass?.enum?.includes(APP_BUNDLE) ?? false;
}

function tempZip(name: string, body: string): string {
  const dir = mkdtempSync(path.join(tmpdir(), 'epr-release-package-app-'));
  const file = path.join(dir, name);
  writeFileSync(file, body);
  return file;
}

function appBundleArgs(extra: string[] = []): string[] {
  return [
    FLAG_ARTIFACT_CLASS,
    APP_BUNDLE,
    '--channel-id',
    APP_CHANNEL_ID,
    FLAG_APP_ARTIFACT,
    `${LANDING}:browser:${tempZip(BROWSER_ZIP, 'landing browser')}`,
    FLAG_APP_ARTIFACT,
    `${LANDING}:server:${tempZip('server.zip', 'landing server')}`,
    FLAG_APP_ARTIFACT,
    `lamad-spa:browser:${tempZip(BROWSER_ZIP, 'lamad browser')}`,
    FLAG_APP_ARTIFACT,
    `lamad-spa:server:${tempZip('server.zip', 'lamad server')}`,
    '--app-mount',
    'lamad-spa=/lamad/',
    FLAG_SOAK_SECS,
    '60',
    FLAG_ATTESTATION_THRESHOLD,
    '1',
    '--first-release',
    '--no-put',
    '--compact',
    ...extra,
  ];
}

void describe('release-manifest schema — app-bundle artifactClass', () => {
  void it('the committed app-bundle fixture validates exactly when the schema carries the class', () => {
    const fixture = JSON.parse(
      readFileSync(
        fileURLToPath(new URL('./fixtures/release-manifest-app-bundle.json', import.meta.url)),
        'utf8'
      )
    ) as JsonObject;
    const result = validateManifest(fixture);
    assert.equal(
      result.ok,
      schemaKnowsAppBundle(),
      `schema at ${SCHEMA_PATH}: ${result.errors.join('; ')}`
    );
  });

  void it('an app-bundle manifest without appliesTo.apps is invalid once the class exists', () => {
    if (!schemaKnowsAppBundle()) return;
    const m = baseManifest({ artifactClass: APP_BUNDLE, appliesTo: { roles: {} } });
    assert.equal(validateManifest(m).ok, false);
  });
});

void describe('epr-release-package.ts CLI — app-bundle', () => {
  void it('derives appliesTo.apps from the halves and names each blob for its pair', () => {
    if (!schemaKnowsAppBundle()) {
      // The pinned schema predates the class: the packager must refuse to
      // emit what the schema cannot validate (exit 2), never emit it anyway.
      assertUsageFailure(() => runPackager(appBundleArgs()), 2);
      return;
    }
    const manifest = JSON.parse(runPackager(appBundleArgs(['--strict']))) as JsonObject;
    assert.equal(manifest['artifactClass'], APP_BUNDLE);
    assert.equal(manifest['channelId'], APP_CHANNEL_ID);
    assert.deepEqual((manifest['appliesTo'] as JsonObject)['apps'], {
      [LANDING]: { kinds: ['browser', 'server'] },
      'lamad-spa': { kinds: ['browser', 'server'], mount: '/lamad/' },
    });
    assert.equal((manifest['appliesTo'] as JsonObject)['roles'], undefined);
    const artifacts = manifest['artifacts'] as JsonObject[];
    assert.deepEqual(
      artifacts.map(a => [a['app'], a['kind'], a['filename'], a['mimeType']]),
      [
        [LANDING, 'browser', `${LANDING}-browser.zip`, ZIP_MIME],
        [LANDING, 'server', `${LANDING}-server.zip`, ZIP_MIME],
        ['lamad-spa', 'browser', 'lamad-spa-browser.zip', ZIP_MIME],
        ['lamad-spa', 'server', 'lamad-spa-server.zip', ZIP_MIME],
      ]
    );
    assert.deepEqual(manifest['adoptionDiscipline'], {
      soakSecs: 60,
      attestationThreshold: 1,
      canaryOrder: [],
    });
  });

  void it('refuses an app bundle fed through --artifact', () => {
    assertUsageFailure(() => runPackager([...appBundleArgs(), FLAG_ARTIFACT, tempArtifact()]), 64);
  });

  void it('refuses the same (app, kind) twice', () => {
    assertUsageFailure(
      () =>
        runPackager([
          ...appBundleArgs(),
          FLAG_APP_ARTIFACT,
          `lamad-spa:browser:${tempZip(BROWSER_ZIP, 'again')}`,
        ]),
      64
    );
  });

  void it('refuses a kind that is neither browser nor server', () => {
    assertUsageFailure(
      () =>
        runPackager([
          ...appBundleArgs(),
          FLAG_APP_ARTIFACT,
          `lamad-spa:wasm:${tempZip('x.zip', 'x')}`,
        ]),
      64
    );
  });

  void it('refuses --app-artifact on any other class, and --applies-to on an app bundle', () => {
    assertUsageFailure(
      () =>
        runPackager([
          FLAG_ARTIFACT,
          tempArtifact(),
          FLAG_ARTIFACT_CLASS,
          ARTIFACT_CLASS_COORDINATOR_BUNDLE,
          FLAG_APPLIES_TO,
          appliesToLiteral(),
          FLAG_APP_ARTIFACT,
          `lamad-spa:browser:${tempZip(BROWSER_ZIP, 'x')}`,
          '--no-put',
        ]),
      64
    );
    assertUsageFailure(
      () => runPackager([...appBundleArgs(), FLAG_APPLIES_TO, appliesToLiteral()]),
      64
    );
  });
});

void describe('epr-release-package.ts — byte-profile addressing (re-genesis 1)', () => {
  /** Package `content` as a coordinator-bundle through the real CLI (--no-put, first release). */
  function packageBytes(content: string): JsonObject {
    const file = tempArtifact();
    writeFileSync(file, content);
    const stdout = runPackager([
      FLAG_ARTIFACT,
      file,
      FLAG_ARTIFACT_CLASS,
      ARTIFACT_CLASS_COORDINATOR_BUNDLE,
      FLAG_APPLIES_TO,
      appliesToLiteral(),
      FLAG_SOAK_SECS,
      '900',
      FLAG_ATTESTATION_THRESHOLD,
      '2',
      '--no-put',
      '--first-release',
      '--compact',
      '--strict',
    ]);
    return JSON.parse(stdout) as JsonObject;
  }

  void it('mints the kernel byte CIDs (raw 0x55 + blake3-256 0x1e, bafkr4i, 59 chars) with no sha256', () => {
    for (const [input, expected] of [
      ['hello world', KERNEL_HELLO_WORLD_CID],
      ['abc', KERNEL_ABC_CID],
      ['', KERNEL_EMPTY_CID],
    ] as const) {
      const manifest = packageBytes(input);
      assert.equal(manifest['manifestVersion'], '2.0');
      const artifact = (manifest['artifacts'] as JsonObject[])[0];
      assert.equal(artifact['blobCid'], expected, `blobCid for ${JSON.stringify(input)}`);
      assert.equal((artifact['blobCid'] as string).length, 59);
      assert.equal(artifact['bytes'], input.length);
      assert.deepEqual(artifact['profile'], { epoch: 0 });
      assert.equal('sha256' in artifact, false, 'the manifest carries no sha256');
      assert.equal(validateManifest(manifest).ok, true);
    }
  });

  void it('schema refuses a 1.0 manifest and an artifact without a profile', () => {
    const legacy = baseManifest({ manifestVersion: '1.0' });
    assert.equal(validateManifest(legacy).ok, false);
    const noProfile = baseManifest();
    delete (noProfile['artifacts'] as JsonObject[])[0]['profile'];
    assert.equal(validateManifest(noProfile).ok, false);
  });
});
