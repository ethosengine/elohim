import assert from 'node:assert/strict';
import test from 'node:test';
import { compareJenkins, jenkinsShadowMode, jenkinsLine } from './gate-jenkins-shadow.mjs';

const local = { project: 'doorway', commit: 'a'.repeat(40), key: 'b'.repeat(64), method: 'local method' };
const green = { ...local, gateOnly: true, grantVerified: true, result: 'SUCCESS' };

test('only a matching gate-only service observation can print green', () => {
  assert.equal(jenkinsShadowMode({}), 'shadow');
  assert.equal(jenkinsShadowMode({ GATE_JENKINS_SHADOW: 'on' }), 'shadow');
  assert.equal(jenkinsShadowMode({ GATE_JENKINS_SHADOW: 'off' }), 'off');
  assert.match(compareJenkins(local, green), /holds a green/);
  assert.match(compareJenkins(local, null), /no gate-only/);
  for (const [change, reason] of [
    [{ key: 'other' }, /different closure/], [{ method: 'other' }, /method/],
    [{ project: 'storage' }, /project/], [{ commit: 'another' }, /commit/],
    [{ gateOnly: false }, /gate-only/], [{ grantVerified: 'true' }, /grant/],
    [{ result: 'FAILURE' }, /holds a red/], [{ result: 'UNSTABLE' }, /no completed/],
    ...['ABORTED', 'REFUSED', 'NOT_BUILT'].map(result => [{ result }, /no verdict/]),
  ]) assert.match(compareJenkins(local, { ...green, ...change }), reason);
});

test('exhaustion and unavailable reads stay advisory and end accounting', () => {
  for (const exhausted of [true, false]) {
    const events = [];
    const budget = {
      check() { if (exhausted) throw new Error('budget'); },
      spentMs: () => 0, begin: () => events.push('begin'), end: () => events.push('end'),
      recordSpent: () => events.push('record'),
    };
    const line = jenkinsLine({ project: { name: 'fixture' }, evidence: { key: 'k', dirty: false, buildRefBin: 'reader' } }, budget);
    assert.match(line, /observation unavailable .*shadow; not admitted for reuse/);
    assert.deepEqual(events, exhausted ? [] : ['begin', 'end', 'record']);
  }
});
