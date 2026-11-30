import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import test from 'node:test';
import { start, apply, read, label } from './release-order-model.mjs';
// Used only to inject the existing label-order defect, never by the new model.
import { compareRelease } from './reading-and-summary-model.mjs';

const root = resolve(import.meta.dirname, '../..');
const dir = 'genesis/docs/superpowers/sprints/2026-11-27-feedback-contract/fb2d';
const text = path => readFileSync(resolve(root, path), 'utf8');
const { cites, lives } = JSON.parse(text(`${dir}/lives.json`));
const register = JSON.parse(text(`${dir}/undecided.json`));
const decisions = new Map(register.map(q => [q.id, q]));
const decided = q => q && ['answer', 'position', 'provisional'].some(k => k in q);
const SPEC = 'genesis/docs/superpowers/specs/2026-11-26-feedback-as-a-lifecycle-item-design.md';
function verifyQuote(c) {
  assert.ok(c.quote.length > 0 && c.quote.length <= 140, c.path);
  assert.equal(c.quote, c.quote.trim(), 'quote must be trimmed');
  assert.ok(!/[\r\n]/.test(c.quote), 'quote must be one line');
  const source = text(c.path);
  assert.equal(source.split(c.quote).length - 1, 1, 'quote occurs exactly once in file');
  const lines = source.split(/\r?\n/).map(line => line.trim());
  assert.equal(lines.filter(line => line === c.quote).length, 1,
    `${c.path}: quote must match exactly one complete trimmed line: ${c.quote}`);
}

function run(life, fault = null) {
  let stores = start(life.given?.stores);
  let steps = 0;
  for (const step of life.steps) {
    steps++;
    if (step.by === 'question') {
      assert.ok(decisions.has(step.question), 'question must be registered');
      assert.equal(decided(decisions.get(step.question)), false, 'stopped question must be OPEN');
      return { stopped: step.question, steps };
    }
    if (step.act.type === 'probe') {
      assert.deepEqual((fault?.read ?? read)(stores, step.act.tool, step.act.emitter), step.expect,
        `${life.name} step ${steps}: ${step.act.emitter}`);
    } else {
      const before = structuredClone(stores);
      const result = (fault?.apply ?? apply)(stores, step.act);
      assert.deepEqual(stores, before, 'event must not mutate its input');
      stores = result.stores;
      if (step.expectCurrent) assert.deepEqual(stores[step.act.tool].current, step.expectCurrent);
      if (step.expectGC) assert.deepEqual(result.gc, step.expectGC);
      if (step.expectRecord) {
        const r = stores[step.act.tool].records[step.act.cid];
        for (const [key, value] of Object.entries(step.expectRecord))
          assert.deepEqual(r[key] ?? null, value, `${life.name}: record ${key}`);
      }
    }
  }
  return { stopped: null, steps };
}

// Each deliberate defect changes only the relevant answer (or GC deletion).
// A fault must lose an expected-answer assertion, not throw for unrelated reasons.
const record = (s, t, e) => s[t]?.records[e?.replace(/^release:/, '')];
const alter = fn => ({ read(s, t, e) { return fn(read(s, t, e), s, t, e); } });
const faults = [
  { name: 'the-tools-name-is-stripped-silently', life: 'brits-version-line',
    ...alter((a,s,t,e) => ({...a, label: a.known
      ? label(record(s,t,e).version?.replace(/^\S+\s+/, '')) : null})) },

  { name: 'head by label', life: 'two-addresses-one-label', ...alter((a,s,t,e) => ({...a,
    head: a.known && a.label === s[t]?.records[s[t].current?.cid]?.version })) },
  { name: 'behind by label order', life: 'two-addresses-one-label', ...alter((a,s,t) => ({...a,
    behind: a.known && a.label !== null && label(s[t]?.records[s[t].current?.cid]?.version) !== null
      && compareRelease(a.label, s[t].records[s[t].current.cid].version) < 0 })) },
  { name: 'behind by landing time alone', life: 'landing-stopped-before-publication', ...alter((a,s,t,e) => ({...a,
    behind: a.known && !a.head && record(s,t,e)?.landedAt != null })) },
  { name: 'unrecorded matched by version', life: 'local-build-shares-the-heads-label',
    read(s,t,e) { const r = e?.startsWith('unrecorded:') && Object.values(s[t].records)
      .find(r => r.version === e.slice(11).split('+')[0]); return read(s,t,r ? `release:${r.cid}` : e); } },
  { name: 'bare address accepted', life: 'bare-address', read(s,t,e) { return read(s,t,e && !e.includes(':') ? `release:${e}` : e); } },
  { name: 'other tool accepted', life: 'another-tools-address', read(s,t,e) {
    const a=read(s,t,e); if(a.why !== 'other-tool') return a;
    const other=Object.keys(s).find(tool=>tool!==t && record(s,tool,e)); return read(s,other,e);
  } },
  { name: 'never-landed behind', life: 'never-landed', ...alter(a => ({...a,behind:a.known && !a.head})) },
  { name: 'previous ignored', life: 'landing-stopped-before-the-mark', read(s,t,e) {
    const changed=structuredClone(s); if(changed[t]?.current) changed[t].current.previous=null; return read(changed,t,e);
  } },
  { name: 'removed record still known', life: 'record-removed', apply(s,e) {
    const result=apply(s,e); if(e.type==='gc') for(const cid of result.gc.removed)
      result.stores[e.tool].records[cid]=structuredClone(s[e.tool].records[cid]); return result;
  } },
  { name: 'unparseable label handed on', life: 'label-the-judge-cannot-parse', ...alter((a,s,t,e) => ({...a,
    label:a.known ? record(s,t,e).version : null})) },
];

test('sources, decision ownership, and OPEN stops are explicit', () => {
  assert.equal(decisions.size, register.length);
  assert.equal(new Set(lives.map(l => l.name)).size, lives.length);
  assert.equal(lives.find(l => l.name === 'landed-twice').steps.at(-1).provisional, 'head-moved-back');
  for (const q of register) {
    assert.ok(q.question && q.options.length && q.whoDecides);
    assert.ok(['answer','position','provisional'].filter(k => k in q).length <= 1, q.id);
    for (const key of ['position','provisional']) if (q[key])
      assert.ok(q.options.some(o => o.name === q[key].option), q.id);
    if (q.position) {
      assert.equal(q.whoDecides, 'the designer');
      assert.equal(q.position.by, 'designer');
      assert.ok(q.position.delegated.includes('not my call, dispatch agents'));
      for (const key of ['for','against','why']) assert.ok(q.position.weighed[key].trim());
    }
    if (q.provisional) {
      assert.equal(q.whoDecides, 'the steward');
      assert.equal(q.provisional.awaiting, 'the steward');
    }
  }
  for (const life of lives) {
    if (life.given) { assert.equal(life.given.by,'code'); assert.ok(life.given.cite.length); }
    for (const step of life.steps) {
      assert.ok(['code','spec','designer','question'].includes(step.by));
      if (['code','spec'].includes(step.by)) assert.ok(step.cite?.length);
      if (step.by === 'designer') {
        assert.ok(step.positions.length);
        for (const id of step.positions) assert.ok(decisions.get(id)?.position, id);
      }
      if (step.provisional) assert.ok(decisions.get(step.provisional)?.provisional);
      if (step.by === 'question') assert.equal(life.stopsAt, step.question);
      if (step.act.type === 'compare-cure') assert.equal(step.by,'question');
    }
  }
});

const stepCites = lives.flatMap(l => [...(l.given?.cite ?? []), ...l.steps.flatMap(s=>s.cite ?? [])]);
const uniqueCites = Object.values(cites);
test('named cites exist, are used, and preserve landing write order', () => {
  for (const name of stepCites) assert.ok(Object.hasOwn(cites, name), `undefined cite: ${name}`);
  for (const name of Object.keys(cites)) assert.ok(stepCites.includes(name), `unused cite: ${name}`);
  const ordered = ['landed-at', 'publish-current', 'published-mark'].map(name => cites[name]);
  assert.equal(new Set(ordered.map(c => c.path)).size, 1);
  const lines = text(ordered[0].path).split(/\r?\n/).map(line => line.trim());
  const offsets = ordered.map(c => lines.indexOf(c.quote));
  assert.ok(offsets.every((at, i) => at >= 0 && (i === 0 || at > offsets[i - 1])),
    'landedAt precedes current.json publication, which precedes the published mark');
});
test('every code and spec quote occurs exactly once; suite holds every read', () => {
  for (const c of uniqueCites) verifyQuote(c);
  const suite=JSON.parse(text('genesis/orchestrator/suite-reads.json'));
  const entry=suite.groups.flatMap(g=>g.files).find(f=>f.file==='release-order-model.test.mjs');
  assert.ok(entry?.reads);
  for (const path of [`${dir}/lives.json`,`${dir}/undecided.json`,...uniqueCites.map(c=>c.path)])
    assert.ok(entry.reads.some(r=>path===r || path.startsWith(r+'/')), `undeclared read: ${path}`);
});
for (const life of lives) test(`life: ${life.name}`, () => {
  const result=run(life);
  assert.equal(result.stopped,life.stopsAt ?? null);
  assert.equal(result.steps,life.steps.length,'no silently abandoned suffix');
});
for (const fault of faults) test(`fault killed: ${fault.name} / ${fault.life}`, () => {
  const killers=[];
  for(const life of lives) {
    try {run(life,fault);} catch(e) {
      assert.ok(e instanceof assert.AssertionError,`${fault.name}: unrelated error ${e}`);
      killers.push(life.name);
    }
  }
  assert.ok(killers.includes(fault.life),`${fault.name} survived its named life; killed by ${killers}`);
});
test('inventory of lives, steps, faults, and verified citations', t => {
  t.diagnostic(JSON.stringify({lives:lives.length,steps:lives.reduce((n,l)=>n+l.steps.length,0),
    faults:faults.length,namedCites:uniqueCites.length,longestQuote:Math.max(...uniqueCites.map(c=>c.quote.length)),codeCiteUses:stepCites.length,uniqueCodeCites:uniqueCites.filter(c=>c.path!==SPEC).length,
    uniqueSpecCites:uniqueCites.filter(c=>c.path===SPEC).length,
    stopped:lives.filter(l=>l.stopsAt).map(l=>`${l.name}: ${l.stopsAt}`)}));
});
