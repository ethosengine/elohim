import { test } from "node:test";
import assert from "node:assert/strict";
import { coordinate } from "./landing-coordination.mjs";
const oid = (c) => c.repeat(40);
const dev = { tree: oid("a"), commit: oid("e") };
const now = 9_000_000;
const closure = "f".repeat(64);
function candidate(c, base = dev.tree) {
  return {
    intent: "bafy" + c,
    session: "session-" + c,
    change: "I" + oid(c),
    device: "did:key:z" + c,
    tree: oid(c),
    base,
    state: "live",
    raisedAt: now - 1000,
    verified: false,
    own: false,
    deviceFoldedAt: now,
  };
}
function plan(intents, overrides = {}, tip = dev) {
  return coordinate(
    { now, intents, siblingsRead: true, ...overrides },
    tip,
    { freshness_s: 90, max_skew_s: 30 },
    {
      baseTrees: (xs) => new Map(xs.map((x) => [x, x])),
      landingCommit: () => null,
    },
  );
}
test("identical evidence gives identical advice and moves incompatible forks out of order", () => {
  const b = candidate("b"),
    c = candidate("c"),
    d = candidate("d", b.tree);
  const a = plan([d, c, b]);
  assert.deepEqual(a, plan([b, c, d]));
  assert.deepEqual(
    a.proposed.map((r) => r.intent),
    [b.intent, d.intent],
  );
  assert.equal(a.other[0].reason, "reconcile base with author");
  assert.deepEqual(
    plan([d, c, b], {}, { ...dev, tree: b.tree }).proposed.map((r) => r.intent),
    [d.intent],
  );
});
test("match by project and closure, expose outstanding carries without granting reuse", () => {
  const b = candidate("b"),
    c = candidate("c"),
    d = candidate("d");
  b.closures = { other: closure };
  c.closures = d.closures = { app: closure };
  const result = plan([b, c, d], {
    misses: [{ intent: c.intent, project: "app", closure, event: "e" }],
  });
  assert.equal(result.proposed[0].intent, c.intent);
  assert.equal(result.proposed[0].shared.length, 1);
  assert.equal(result.proposed[0].misses[0].event, "e");
  assert.equal(result.advisory, true);
});
test("silence, stale attempts, and settlement do not reserve the lane", () => {
  const b = candidate("b"),
    c = candidate("c"),
    d = candidate("d");
  b.deviceFoldedAt = now - 91000;
  c.verified = true;
  c.verifiedAt = 0;
  d.state = "landed";
  assert.equal(plan([b, c, d]).proposed.length, 0);
  b.own = true;
  assert.equal(
    plan([b, c], { siblingsRead: false }).proposed[0].intent,
    b.intent,
  );
});

import { suggestIntegrators } from "./landing-coordination.mjs";
test("only current always-on peers can be proposed, paused or incomplete transitions give no recommendation", () => {
  const a = "did:key:za",
    b = "did:key:zb",
    c = "did:key:zc";
  const lane = {
    now,
    device: c,
    others: { [a]: { last_seen: now }, [b]: { last_seen: now } },
    laneIncomplete: [],
    lanePresence: { active_from_ms: now, always_on: [b, a], revision: closure },
  };
  const rows = [{ device: c }, { device: b }, { device: b }, { device: b }];
  assert.deepEqual(suggestIntegrators(lane, rows, 90), [a, b, b, a]);
  assert.deepEqual(
    suggestIntegrators({ ...lane, laneIncomplete: [a] }, rows, 90),
    [],
  );
  assert.deepEqual(suggestIntegrators({ ...lane, now: now - 1 }, rows, 90), []);
  assert.deepEqual(
    suggestIntegrators({ ...lane, now: now + 91000 }, rows, 90),
    [],
  );
  assert.deepEqual(suggestIntegrators({}, rows, 90), []);
  delete lane.lanePresence.revision;
  assert.deepEqual(suggestIntegrators(lane, rows, 90), []);
});

test("@landing-coordination inspection agrees across devices and reserves no turn", () => {
  const a = candidate("b");
  const b = candidate("c", a.tree);
  b.tree = a.tree; // Empty commit with a distinct Change-Id and the same whole-tree check.
  a.closures = b.closures = { app: closure };
  const before = structuredClone([a, b]);
  const fromA = plan([{ ...a, own: true }, b]);
  const fromB = plan([{ ...b, own: true }, a]);
  assert.deepEqual(fromA, fromB);
  assert.deepEqual(
    fromA.proposed.map((row) => [row.device, row.session, row.shared]),
    [a, b].map((row) => [
      row.device,
      row.session,
      [{ project: "app", closure }],
    ]),
  );
  assert.deepEqual([a, b], before);
  const moved = plan([a, b], {}, { ...dev, tree: oid("f") });
  assert.deepEqual(moved.proposed, []);
  assert.deepEqual(
    moved.other.map((row) => row.reason),
    Array(2).fill("reconcile base with author"),
  );
  const stale = plan(
    [
      { ...b, own: true },
      { ...a, deviceFoldedAt: now - 91000 },
    ],
    {},
    moved.dev,
  );
  assert.deepEqual(stale.proposed, []);
  assert.equal(
    stale.other.find((row) => row.intent === a.intent).reason,
    "refresh evidence",
  );
});
