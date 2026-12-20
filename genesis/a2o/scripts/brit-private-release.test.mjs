// Run with BRIT_TRIAL_BIN set to the unpacked, independently verified Linux archive.
import assert from 'node:assert/strict';
import { mkdtempSync, rmSync, existsSync, copyFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { base32 } from 'multiformats/bases/base32';
import { manifest, messages, project, publish, retrieve } from './brit-private-release.mjs';

test('project only fulfilled commitments for this release, once and independent of input order', () => {
  const key = [1, 113, 18, 32, ...Array(32).fill(1)];
  const commitment = { cid: base32.encode(Uint8Array.from(key)), record: { kind: 'commitment' } };
  const report = {
    cid: 'event',
    record: {
      kind: 'event',
      action: 'produce',
      quantity: { Count: { unit: 'task-report' } },
      fulfills: [key],
      classifiedAs: [
        'report:DONE',
        'brit/station',
        'commit:8cc1150df3fb1258eb226d420ed386d828ab90a1',
        'evidence:example',
      ],
    },
  };
  assert.deepEqual(project([report]), []);
  const expected = project([commitment, report]);
  assert.equal(expected.length, 1);
  assert.deepEqual(project([report, report, commitment]), expected);
  report.record.classifiedAs[2] = 'commit:another';
  assert.deepEqual(project([commitment, report]), []);
});

test('private announcement, independent import, duplicate and damaged input refusal', t => {
  const dir = process.env.BRIT_TRIAL_BIN;
  assert(dir, 'set BRIT_TRIAL_BIN to the extracted 0.4.3 Linux bin directory');
  const tmp = mkdtempSync(join(tmpdir(), 'brit-channel-'));
  t.after(() => rmSync(tmp, { recursive: true, force: true }));
  const store = join(tmp, 'store');
  const head = publish(store, dir, []);
  assert.equal(
    manifest(dir, []).provenance.builderAgent,
    'github-actions:brit-release.yml@brit-v0.4.3'
  );
  assert.throws(() => publish(store, dir, []), { code: 'EEXIST' });
  const notes = messages(store).map((text, i) => ({
    text,
    cid: String(i),
    from_device: 'did:key:z6MkgHjuD5WZ3JFJFv51NZwN61LYaDowFfm3REjiqSuYxMbu',
    session: '01a28ebe-3897-7d31-a9f5-eef3a9c16770',
    to: 'd07191f5-bd48-47fb-ba46-dd6d038ab4cd',
  }));
  const dest = join(tmp, 'receiver');
  for (const invalid of [
    notes.slice(1),
    notes.concat(notes.at(-1)),
    notes.map(n => ({ ...n, from_device: 'unknown' })),
  ]) {
    assert.throws(() => retrieve(invalid, dir, dest));
    assert(!existsSync(dest));
  }
  for (const name of ['brit', 'brit-build-ref', 'brit-rebase-retained', 'brit-verify'])
    copyFileSync(join(dir, name), join(tmp, name));
  writeFileSync(join(tmp, 'brit'), 'damaged');
  assert.throws(() => retrieve(notes, tmp, dest), /wrong executable closure/);
  assert(!existsSync(dest));
  assert.equal(retrieve(notes.reverse(), dir, dest).cid, head.cid);
  assert.deepEqual(messages(store), messages(dest));
});
