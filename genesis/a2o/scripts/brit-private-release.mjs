// One disposable channel. Never changes the installed tool, published schema or runtime heads.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { linkSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { deflateRawSync, inflateRawSync } from 'node:zlib';

import { encode } from '@ipld/dag-cbor';
import { blake3 } from '@noble/hashes/blake3';
import Ajv from 'ajv/dist/2020.js';
import { base32 } from 'multiformats/bases/base32';

const root = fileURLToPath(new URL('../../../', import.meta.url));
const channel = 'runtime:tool-binary:private:brit-043-trial-2';
const commit = '8cc1150df3fb1258eb226d420ed386d828ab90a1';
const closure = 'bafyreid24duak6clfi3rdkvyfxfeydyq6eugzgvwan7zwwrvcjakvphsim';
const sender = '01a28ebe-3897-7d31-a9f5-eef3a9c16770';
const peer = 'd07191f5-bd48-47fb-ba46-dd6d038ab4cd';
const device = 'did:key:z6MkgHjuD5WZ3JFJFv51NZwN61LYaDowFfm3REjiqSuYxMbu';
const files = ['brit', 'brit-build-ref', 'brit-rebase-retained', 'brit-verify'];
const target = { triple: 'x86_64-unknown-linux-gnu', isa: 'x86-64-v2' };
const sha = bytes => createHash('sha256').update(bytes).digest();
export const recordCid = bytes => base32.encode(Buffer.from([1, 0x71, 0x12, 32, ...sha(bytes)]));
export const blob = bytes => base32.encode(Buffer.from([1, 0x55, 0x1e, 32, ...blake3(bytes)]));
const json = value => Buffer.from(JSON.stringify(value));

// Apply only to the private fixture. Keep the complete shared v2 envelope and
// artifact constraints. A CLI executable has no installed DNA roles to bind.
export function toolValidator(channel, appliesTo) {
  const schema = JSON.parse(
    readFileSync(join(root, 'elohim/rakia/schemas/v1/release-manifest.schema.json'))
  );
  schema.properties.artifactClass = { const: 'tool-binary' };
  schema.properties.channelId = { const: channel };
  schema.properties.declaredReach = { const: 'private' };
  schema.properties.appliesTo = { const: appliesTo };
  const roleCheck = schema.allOf.find(rule =>
    rule.else?.properties.appliesTo.required.includes('roles')
  );
  assert.equal(roleCheck.if.properties.artifactClass.const, 'app-bundle');
  delete roleCheck.else;
  return new Ajv({ strict: false }).compile(schema);
}
const validate = toolValidator(channel, { tool: 'brit', ...target });

export function project(rows, source = commit) {
  const commitments = new Set(rows.filter(r => r.record.kind === 'commitment').map(r => r.cid));
  const changes = new Map();
  for (const { cid, record: r } of rows) {
    if (r.kind !== 'event' || r.action !== 'produce' || r.quantity?.Count?.unit !== 'task-report')
      continue;
    const [status, station, ...tags] = r.classifiedAs;
    if (
      !['report:DONE', 'report:DONE_WITH_CONCERNS'].includes(status) ||
      !tags.includes('commit:' + source) ||
      !station ||
      !tags.some(t => /^evidence:\S+/.test(t))
    )
      continue;
    for (const key of r.fulfills ?? []) {
      const id = base32.encode(Uint8Array.from(key));
      if (commitments.has(id))
        changes.set(id + cid, { station, commitment: id, fulfillment: cid, status });
    }
  }
  return [...changes.keys()].sort().map(key => changes.get(key));
}

function derivation() {
  const source = join(root, 'elohim/brit');
  const at = path => execFileSync('brit', ['-C', source, 'show', commit + ':' + path]);
  const recipe = at('scripts/ci/build-brit-linux.sh');
  const method = {
    recipe: blob(recipe),
    image: recipe.toString().match(/^image=(.*)$/m)[1],
    compiler: 'rustc 1.100.0',
    profile: 'release-github',
    features: 'brit-cli/max-pure',
    target,
  };
  const inputs = { repository: 'ethosengine/brit', commit, lock: blob(at('Cargo.lock')) };
  const key = { method: blob(json(method)), input: { form: 'raw', cid: blob(json(inputs)) } };
  // Ark derivation_notes::key_cid uses the fixed-order serde JSON of DerivationKey.
  return { method, inputs, key, keyCid: recordCid(json(key)) };
}

export function verifyArchivedBrit(release, outputs) {
  assert.deepEqual(release.derivation, derivation(), 'different archived derivation key');
  assert.equal(release.closure, closure, 'different archived closure');
  assert.equal(
    recordCid(encode({ ...outputs, rakia: outputs.brit })),
    closure,
    'wrong executable closure'
  );
}

export function manifest(dir, changes) {
  const sums = {};
  const artifacts = files.map(filename => {
    const bytes = readFileSync(join(dir, filename));
    const blobCid = blob(bytes);
    sums[filename] = blobCid;
    return { filename, blobCid, bytes: bytes.length, profile: { epoch: 0 } };
  });
  sums.rakia = sums.brit;
  assert.equal(recordCid(encode(sums)), closure, 'wrong executable closure');
  const release = {
    kind: 'release-manifest',
    manifestVersion: '2.0',
    artifactClass: 'tool-binary',
    channelId: channel,
    declaredReach: 'private',
    appliesTo: { tool: 'brit', ...target },
    artifacts,
    closure,
    derivation: derivation(),
    envelope: { wireEpochs: [0], lineageParentCid: null, additiveOnly: true },
    provenance: {
      builderAgent: 'github-actions:brit-release.yml@brit-v0.4.3',
      toolchain: 'rustc 1.100.0',
      buildInfo: { version: '0.4.3' },
      builtFrom: { gitCommit: commit, dirty: false },
    },
    adoptionDiscipline: { soakSecs: 0, attestationThreshold: 1, canaryOrder: [] },
    notes:
      'Closure = SHA-256 CID of canonical DAG-CBOR filename to byte CID map including rakia = brit.',
    changes,
    provenanceGap: changes.length === 0,
    tests: { status: 'passed', mainCI: '50531610642' },
  };
  assert(validate(release), JSON.stringify(validate.errors));
  return release;
}

export function publish(store, dir, changes) {
  return publishRelease(store, dir, manifest(dir, changes));
}

export function publishRelease(store, dir, release) {
  const channel = release.channelId;
  const body = json(release);
  const cid = blob(body);
  const key = release.derivation.keyCid;
  assert.equal(release.declaredReach, 'private');
  assert.match(channel, /^runtime:tool-binary:private:[a-z0-9-]+$/);
  assert.match(key, /^bafyrei[a-z2-7]{52}$/);
  mkdirSync(store, { recursive: true, mode: 0o700 });
  const stage = mkdtempSync(join(store, '.stage-'));
  try {
    for (const { filename, blobCid } of release.artifacts) {
      assert.match(filename, /^[a-z][a-z0-9-]*$/);
      assert.match(blobCid, /^bafkr4i[a-z2-7]{52}$/);
      const path = join(stage, blobCid);
      const bytes = readFileSync(join(dir, filename));
      assert.equal(blob(bytes), blobCid);
      writeFileSync(path, bytes, { flag: 'wx' });
    }
    writeFileSync(join(stage, cid), body, { flag: 'wx' });
    writeFileSync(join(stage, 'head'), json({ key, cid }), { flag: 'wx' });
    for (const name of [...release.artifacts.map(a => a.blobCid), cid, key]) {
      const from = name === key ? 'head' : name;
      const dest = join(store, name);
      try {
        linkSync(join(stage, from), dest);
      } catch (error) {
        if (error.code !== 'EEXIST') throw error;
        assert.deepEqual(readFileSync(dest), readFileSync(join(stage, from)));
      }
    }
    linkSync(join(store, key), join(store, channel));
  } finally {
    rmSync(stage, { recursive: true, force: true });
  }
  return { key, cid };
}

export function messages(store) {
  const { key, cid } = JSON.parse(readFileSync(join(store, channel)));
  assert(/^bafkr4i[a-z2-7]{52}$/.test(cid));
  const body = readFileSync(join(store, cid));
  assert.equal(blob(body), cid);
  const release = JSON.parse(body);
  assert.equal(release.derivation.keyCid, key);
  assert(validate(release));
  for (const { blobCid } of release.artifacts)
    assert.equal(blob(readFileSync(join(store, blobCid))), blobCid);
  const chunks = deflateRawSync(body)
    .toString('base64')
    .match(/.{1,480}/g);
  return [
    ...chunks.map((part, i) => ['F5-part@1', cid, i, part].join(' ')),
    ['F5-head@1', channel, key, cid, chunks.length].join(' '),
  ];
}

export function retrieve(notes, dir, store) {
  const trusted = notes.filter(
    n => n.from_device === device && n.session === sender && n.to === peer && n.cid
  );
  const heads = trusted.filter(n => n.text.startsWith('F5-head@1 ' + channel + ' '));
  assert.equal(heads.length, 1, 'missing or conflicting private head');
  const [, , key, cid, count] = heads[0].text.split(' ');
  const parts = trusted.filter(n => n.text.startsWith('F5-part@1 ' + cid + ' '));
  assert(parts.length > 0 && parts.length === Number(count) && parts.length <= 16);
  const chunks = new Map();
  for (const part of parts) {
    const [, , index, text] = part.text.split(' ');
    assert(text.length <= 480 && !chunks.has(index));
    chunks.set(index, text);
  }
  const encoded = parts
    .map((_, i) => {
      assert(chunks.has(String(i)));
      return chunks.get(String(i));
    })
    .join('');
  const body = inflateRawSync(Buffer.from(encoded, 'base64'), { maxOutputLength: 16384 });
  assert.equal(blob(body), cid);
  const release = JSON.parse(body);
  assert(Array.isArray(release.changes));
  for (const change of release.changes) {
    assert.deepEqual(Object.keys(change).sort(), [
      'commitment',
      'fulfillment',
      'station',
      'status',
    ]);
    assert(['report:DONE', 'report:DONE_WITH_CONCERNS'].includes(change.status));
  }
  assert.deepEqual(release, manifest(dir, release.changes));
  assert.equal(release.derivation.keyCid, key);
  assert.deepEqual(publish(store, dir, release.changes), { key, cid });
  return { key, cid, closure, receipt: heads[0].cid };
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [mode, store, dir, ledger] = process.argv.slice(2);
  const berth = (...args) => execFileSync('berth', args, { encoding: 'utf8', maxBuffer: 16777216 });
  if (mode === 'publish') {
    const changes = project(
      readFileSync(ledger, 'utf8')
        .trim()
        .split('\n')
        .map(line => JSON.parse(line))
    );
    const release = manifest(dir, changes);
    console.log(
      JSON.stringify({ tests: release.tests, changes, provenanceGap: release.provenanceGap })
    );
    try {
      console.log(JSON.stringify({ publication: 'private', ...publish(store, dir, changes) }));
    } catch (error) {
      console.log(JSON.stringify({ publication: 'refused' }));
      throw error;
    }
  } else if (mode === 'announce') {
    for (const body of messages(store)) berth('say', '--session', sender, '--to', peer, body);
  } else if (mode === 'retrieve') {
    const notes = JSON.parse(berth('inbox', '--session', peer, '--all', '--peek', '--json'));
    console.log(JSON.stringify(retrieve(notes, dir, store)));
  } else throw Error('use publish STORE BIN_DIR LEDGER, announce STORE or retrieve STORE BIN_DIR');
}
