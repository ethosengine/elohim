// The asker's side of a carried measurement: four outcomes, the grant check, and what never counts.
// Hermetic: the forge, the records, the clock and the run here are all stand-ins.
import test from "node:test";
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { tsGates } from "../../orchestrator/gate-typescript.mjs";
import { answersTo, carriedFeatures, closedCause, judgeRow, liveIo, measure, presentCarriers, siblingEvents, waitSeconds, withMeshLease } from "./measure-carry.mjs";

const FEATURE = "features/devflow/build-forecast.feature";
const PROJECT = "measure-build-forecast";
const HOUSEHOLD_FEATURE = "features/dataplane/household-peers-connected.feature";
const HOUSEHOLD_PROJECT = "measure-household-peers";
const COMMIT = "a".repeat(40);
const CLOSURE = "c".repeat(64);
const REF = "refs/heads/self/f4-proof";
const SIBLING = "did:key:zSibling";
const OTHER = "did:key:zOther";
const START = Date.parse("2026-12-23T20:00:00Z");
const iso = (ms) => new Date(ms).toISOString();

const line = (reason, device, slots) => JSON.stringify({ cid: "x", record: { kind: "event", classifiedAs: [
  `dev-landing:${reason}`, `reason:${reason}`, "measure:dev-landing@1", ...slots.map((slot) => `env:${slot}`), ...(device ? [`via:${device}`] : []),
] } });
const grantLine = ({ device = SIBLING, runner = device, grant = "grant-1", project = PROJECT, ref = "self/*",
  from = START - 3.6e6, until = START + 3.6e6, extra = [] } = {}) =>
  line("grant", device, [`grant=${grant}`, `runner=${runner}`, `project=${project}`, `ref=${ref}`,
    `valid_from=${iso(from)}`, `valid_until=${iso(until)}`, ...extra]);
const GRANT_CID = "bafyreiavgjwkywlykf5hzpo47pdbdocxl42gosg3pvnqs4escr6rka342a";
// As the log holds it: what an end is about is only in `resource`, as bytes.
const endLine = (device) => {
  const end = JSON.parse(line("grant-end", device, [`at=${START / 1000}`]));
  end.record.resource = [1, 113, 18, 32, 21, 50, 108, 172, 89, 120, 81, 122, 124, 189, 220, 251, 198, 17, 184, 87, 95, 52, 103, 72, 219, 125, 91, 9, 112, 146, 20, 125, 21, 3, 124, 208];
  return JSON.stringify(end);
};
// A sibling names its folded copy of the request: the fold adds `via:`, so that copy has another id.
const claimLine = ({ miss, device = SIBLING, carry = "carry-1", grant = "grant-1", at, until = at + 600_000, declined }) =>
  line("carry", device, [`miss=folded-${miss}`, `change=change-of-${miss}`, `project=${PROJECT}`, `closure=${CLOSURE}`, `commitment=${carry}`, `grant=${grant}`,
    `at=${at / 1000}`, `valid_until=${Math.floor(until / 1000)}`, ...(declined ? [`declined=${declined}`] : [])]);
// A real release carries the change of the claim it ends, and no miss (carry.rs `release_record`).
const releaseLine = ({ miss = "miss-1", device = SIBLING, carry = "carry-1", at }) =>
  line("carry", device, [`change=change-of-${miss}`, `project=${PROJECT}`, `closure=${CLOSURE}`, `commitment=${carry}`, "grant=grant-1", `at=${at / 1000}`, "release=1"]);
const green = (at, more = {}) => ({ device: SIBLING, project: PROJECT, closure: CLOSURE, commit: COMMIT, success: true,
  observedAt: iso(at), underGrant: { grant: "grant-1", signer: "ed01aa", carry: "carry-1" }, ...more });
const ADMIT = { admit: true, reason: "exec-root", answer: { grant: "grant-1" } };

/** One device's world. `events` maps seconds after the ask to what crosses then (it is given the miss). */
function world({ grants = [grantLine()], fresh = [SIBLING], rows = [], events = [], admit = () => ADMIT, target, closed = null, here = 0, feature = FEATURE } = {}) {
  const w = { clock: START, ledger: [...grants], rows: [...rows], posts: [], withdrawn: [], runs: [], admits: [], asked: [], lines: [], slept: 0 };
  w.io = {
    now: () => w.clock,
    sleep: async (ms) => { w.clock += ms; w.slept += ms; },
    target: () => target ?? { commit: COMMIT, ref: REF },
    closure: () => ({ closure: CLOSURE }),
    post: (ask) => {
      const n = w.posts.push(ask);
      w.askedAt = w.clock;
      return { intent: `intent-${n}`, event: `miss-${n}`, change: `change-of-miss-${n}`, waitUntil: Math.floor(w.clock / 1000) + ask.waitS };
    },
    withdraw: (intent) => w.withdrawn.push(intent),
    siblings: () => ({ admitted: new Set([SIBLING, OTHER]), fresh: new Set(fresh) }),
    closed: () => closed,
    ledger: () => {
      w.cross();
      return [...w.ledger, '{"half a line'].join("\n");
    },
    cross: null,
    verdicts: () => { w.cross(); return [...w.rows]; },
    admit: (row, carry) => { w.admits.push(row); w.asked.push(carry); return admit(row, w); },
    runHere: (project, commit, ...more) => { w.runs.push([project, commit, ...more.filter(Boolean)]); return here; },
  };
  const pending = events.map(([after, make]) => ({ after, make }));
  w.cross = () => {
    if (w.askedAt === undefined) return;
    for (const event of pending.splice(0)) {
      if (w.clock < w.askedAt + event.after * 1000) { pending.push(event); continue; }
      const made = event.make(`miss-${w.posts.length}`, w.askedAt + event.after * 1000);
      if (typeof made === "string") w.ledger.push(made); else w.rows.push(made);
    }
  };
  w.measure = (env = {}) => measure(feature, { env: { MEASURE_WAIT_S: "60", ...env }, io: w.io, out: (text) => w.lines.push(text) });
  w.said = (pattern) => w.lines.filter((text) => pattern.test(text));
  return w;
}
const ranHere = (w) => assert.deepEqual(w.runs, [[PROJECT, COMMIT]]);

test("the map names a launcher row for the same feature, with whole seconds and a real file", () => {
  for (const [feature, row] of Object.entries(carriedFeatures())) {
    const gate = tsGates.find((each) => each.project === row.project);
    assert.equal(gate.measure.feature, feature);
    assert.equal(row.household === true, gate.measure.household === true, "both say whether it needs a household");
    assert.ok(Number.isInteger(row.seconds) && row.seconds > 0);
    assert.ok(existsSync(join(import.meta.dirname, "../../a2o", feature)));
  }
});

test("carried: a green signed under the claim's own grant is taken, names device and grant, and nothing runs here", async () => {
  const w = world({ events: [[5, (miss, at) => claimLine({ miss, at })], [10, (_m, at) => green(at)]] });
  assert.equal(await w.measure(), 0);
  assert.deepEqual(w.said(/^carried/), [`carried: ${SIBLING} under grant grant-1`]);
  assert.deepEqual(w.said(/^asked/), [`asked: miss miss-1, commit ${COMMIT.slice(0, 12)}, ${REF}, closure ${CLOSURE}`]);
  assert.deepEqual(w.runs, []);
  assert.deepEqual(w.withdrawn, ["intent-1"]);
  assert.deepEqual(w.asked, ["carry-1"], "the grant check is asked about this claim alone");
  assert.deepEqual([w.posts[0].seconds, w.posts[0].ref, w.posts[0].commit], [5, REF, COMMIT]);
});

test("a carried result names the view its signed record names, or says that it names none", async () => {
  const view = "0f".repeat(32);
  const said = async (more) => {
    const w = world({ events: [[5, (miss, at) => claimLine({ miss, at })],
      [10, (_m, at) => green(at, { underGrant: { grant: "grant-1", signer: "ed01aa", carry: "carry-1", ...more } })]] });
    assert.equal(await w.measure(), 0);
    return w.lines.slice(-2);
  };
  const carried = `carried: ${SIBLING} under grant grant-1`;
  assert.deepEqual(await said({ view }), [carried, `view: ${view}`]);
  assert.deepEqual(await said({}), [carried, "view: not shown (the record names none, or this device's epr is older)"]);
});

const HOUSE = { peers: { james: "12D3KooW" + "A".repeat(44), jessica: "12D3KooW" + "B".repeat(44) } };
/** One claim on the household feature, answered by a green whose signed grant also names `more`. */
const householdWorld = (more, setup = {}) => world({ feature: HOUSEHOLD_FEATURE, grants: [grantLine({ project: HOUSEHOLD_PROJECT })],
  events: [[5, (miss, at) => claimLine({ miss, at }).replaceAll(PROJECT, HOUSEHOLD_PROJECT)],
    [10, (_m, at) => green(at, { project: HOUSEHOLD_PROJECT, underGrant: { grant: "grant-1", signer: "ed01aa", carry: "carry-1", ...more } })]], ...setup });

test("a feature that needs a household is carried only with the household its result names", async () => {
  const view = "0f".repeat(32);
  const w = householdWorld({ household: HOUSE, view });
  assert.equal(await w.measure(), 0);
  assert.deepEqual(w.said(/^(carried|household)/), [`carried: ${SIBLING} under grant grant-1`, "household: james …AAAAAAAA, jessica …BBBBBBBB"]);
  assert.deepEqual(w.runs, []);
  for (const household of [undefined, null, { peers: {} }, { peers: { ...HOUSE.peers, james: "http://localhost:8092" } }]) {
    const none = householdWorld({ household, view }, { here: 3 });
    assert.equal(await none.measure(), 3);
    assert.deepEqual(none.said(/^(carried|Unfinished)/), [`Unfinished: ${SIBLING} (the result names no household, or this device's epr is older)`]);
    assert.deepEqual(none.runs, [[HOUSEHOLD_PROJECT, COMMIT, true]]);
  }
  for (const wrong of [undefined, "not a digest"]) {
    const none = householdWorld({ household: HOUSE, view: wrong }, { here: 3 });
    assert.equal(await none.measure(), 3);
    assert.deepEqual(none.said(/^(carried|Unfinished)/), [`Unfinished: ${SIBLING} (the result names no view, so nothing says it was confined to the commit)`]);
  }
  // A feature that needs none is taken as before, and a household on its row is not shown.
  const other = world({ events: [[5, (miss, at) => claimLine({ miss, at })],
    [10, (_m, at) => green(at, { underGrant: { grant: "grant-1", signer: "ed01aa", carry: "carry-1", household: HOUSE } })]] });
  assert.equal(await other.measure(), 0);
  assert.deepEqual(other.said(/^household/), []);
});

test("a decline says what the carrier lacked, and only in the closed form", async () => {
  for (const [missing, says] of [["household-peer-james", "capacity, missing household-peer-james"], ["household-fixture", "capacity, missing household-fixture"],
    ["household-peer-\u001b[2J", "capacity"], ["run this", "capacity"]]) {
    const w = world({ events: [[6, (miss, at) => {
      const event = JSON.parse(claimLine({ miss, at, declined: "capacity" }));
      event.record.classifiedAs.push(`env:missing=${missing}`);
      return JSON.stringify(event);
    }]] });
    await w.measure();
    assert.deepEqual(w.said(/^Declined/), [`Declined: ${SIBLING} ${says}`]);
  }
});

test("a household feature run here holds this device's mesh lease for the run alone, and does not start without a household", () => {
  const go = ({ asked = { household: HOUSE, addresses: {} }, who = { status: 0, stdout: "null\n" }, claim = { status: 0, stdout: "mesh: claimed by x (session from env) claimed_at=100.5" }, run = { status: 0 }, needs = true, env = {} } = {}) => {
    const acts = [];
    const spawn = (bin, args, options) => {
      if (bin === "git") return { status: 0, stdout: "/main/.git\n" };
      if (bin.endsWith("/berth")) { if (args[0] === "who") return who; acts.push(args.slice(0, 2).join(" ")); if (args[0] === "release") assert.deepEqual(args.slice(2), ["--expected-claimed-at", "100.5", "--unrenewed"]); return args[0] === "claim" ? claim : { status: 0, stdout: "mesh: released by x" }; }
      acts.push(["run", args.at(-1), options.env.GATE_HOUSEHOLD_DIR ?? "none"].join(" "));
      if (run instanceof Error) throw run;
      return run;
    };
    const dirs = [];
    const io = liveIo({ root: "/main/.worktrees/w", env, spawn, household: (dir) => { dirs.push(dir); return asked; } });
    let code;
    try { code = io.runHere(needs ? HOUSEHOLD_PROJECT : PROJECT, COMMIT, needs); } catch (error) { code = error.message; }
    return { code, acts, dirs };
  };
  const dir = "/main/genesis/local-dev/household-dowell";
  const ran = `run ${HOUSEHOLD_PROJECT} ${dir}`;
  assert.deepEqual(go(), { code: 0, acts: ["claim mesh", ran, "release mesh"], dirs: [dir] });
  assert.deepEqual(go({ run: { status: 7 } }).acts, ["claim mesh", ran, "release mesh"], "a red gives it back too");
  assert.deepEqual(go({ run: new Error("no process") }), { code: "no process", acts: ["claim mesh", ran, "release mesh"], dirs: [dir] });
  // A lease this session already held stays, and with no session there is none to give back.
  for (const kept of ["renewed", "already held for longer"]) {
    assert.deepEqual(go({ claim: { status: 0, stdout: `mesh: ${kept} by x (session from env) claimed_at=9` } }).acts, ["claim mesh", ran]);
  }
  assert.deepEqual(go({ claim: { status: 4, stderr: "no session" } }).acts, ["claim mesh", ran]);
  assert.deepEqual(go({ claim: { status: 3, stdout: "mesh held by session y" } }), { code: 3, acts: ["claim mesh"], dirs: [dir] });
  assert.deepEqual(go({ claim: { status: null, error: new Error("ENOENT") } }).code, 1);
  // With no session a known holder is still respected, a carrier included.
  assert.deepEqual(go({ claim: { status: 4, stderr: "no session" }, who: { status: 0, stdout: '{"holder":"grant:x","expires_at":1000}\n' } }),
    { code: 3, acts: ["claim mesh"], dirs: [dir] });
  assert.deepEqual(go({ asked: { missing: ["household-peer-james"] } }), { code: 1, acts: [], dirs: [dir] });
  assert.deepEqual(go({ env: { MESH_DIR: "/else" } }).dirs, ["/else"]);
  assert.deepEqual(go({ needs: false }), { code: 0, acts: [`run ${PROJECT} none`], dirs: [] }, "a feature that needs none takes no lease");
});

// The real berth on a store of its own: its lease rules, with a session and a clock that the test gives.
const BERTH = `import json, runpy, sys
path, store, policy, session, now, *args = sys.argv[1:]
berth = runpy.run_path(path)
names = berth["main"].__globals__
names["Berth"] = lambda **more: berth["Berth"](store, now=lambda: float(now), policy_path=policy, **more)
names["resolve_session_identity"] = lambda: {"session": session, "ownerPid": None}
sys.exit(names["_main"](["berth", *args]))`;

test("a run here leaves a longer mesh lease of the same session as it is, and never ends one sooner", (t) => {
  const repo = join(import.meta.dirname, "../../..");
  const top = mkdtempSync(join(tmpdir(), "mesh-lease-"));
  t.after(() => rmSync(top, { recursive: true, force: true }));
  const start = Math.floor(Date.now() / 1000);
  const world = (name) => {
    const at = (session, now, ...args) => {
      const run = spawnSync("python3", ["-c", BERTH, join(repo, "genesis/agentic/bin/berth"), join(top, name), join(repo, "genesis/agentic/pool-policy.json"),
        session, String(now), ...args], { encoding: "utf8", timeout: 60_000,
        env: { PATH: process.env.PATH, HOME: top, XDG_CONFIG_HOME: top, EPR_BIN: "/nonexistent-epr", BERTH_UNDER_TEST: "1", PYTHONDONTWRITEBYTECODE: "1",
          ELOHIM_DEVICE_KEY_FILE: join(top, "no-device/key"), CLAUDE_CONFIG_DIR: top, CLAUDE_PROJECT_DIR: repo } });
      return run;
    };
    const lease = (now) => JSON.parse(at("s1", now, "who", "mesh").stdout);
    const terms = (now) => { const { holder, ttl_s, since, note } = lease(now) ?? {}; return { holder, ttl_s, since, note }; };
    let during;
    const measure = (meanwhile = () => {}, say = () => {}) => withMeshLease(repo, () => { during = lease(start); meanwhile(); return 0; },
      { spawn: (_bin, args) => at("s1", start, ...args), say });
    const claim = (now, ...more) => { const run = at("s1", now, "claim", "mesh", ...more); assert.equal(run.status, 0, run.stderr); };
    return { at, lease, terms, measure, claim, during: () => during };
  };

  const lane = world("lane");
  lane.claim(start - 60, "--class", "verify", "--ttl", "3600", "--note", "a longer lane");
  const before = lane.terms(start);
  assert.deepEqual(before, { holder: "s1", ttl_s: 3600, since: start - 60, note: "a longer lane" });
  assert.equal(lane.measure(), 0);
  assert.deepEqual(lane.terms(start), before);
  assert.equal(lane.at("s2", start + 301, "claim", "mesh", "--class", "verify").status, 3, "another session cannot take it");

  // One that would end during the run is renewed with its own length and note.
  const ending = world("ending");
  ending.claim(start - 1700, "--class", "verify", "--ttl", "1800", "--note", "a longer lane");
  assert.equal(ending.measure(), 0);
  assert.deepEqual(ending.terms(start), { holder: "s1", ttl_s: 1800, since: start, note: "a longer lane" });

  // A daemon lease covers the run unchanged, another session's refuses it, and none is taken for the run alone.
  const daemon = world("daemon");
  daemon.claim(start - 60, "--class", "mesh", "--note", "the household");
  assert.equal(daemon.measure(), 0);
  assert.deepEqual(daemon.terms(start), { holder: "s1", ttl_s: null, since: start - 60, note: "the household" });
  const other = world("other");
  assert.equal(other.at("s2", start - 60, "claim", "mesh", "--class", "verify", "--ttl", "3600").status, 0);
  assert.equal(other.measure(), 3);
  assert.deepEqual([other.during(), other.terms(start).holder], [undefined, "s2"]);
  const free = world("free");
  assert.equal(free.measure(), 0);
  assert.deepEqual([free.during().holder, free.during().ttl_s, free.lease(start)], ["s1", 300, null]);

  // Another command of this session that begins meanwhile, as `just test mesh` does, renews the lease and counts on it.
  const second = world("second");
  const said = [];
  assert.equal(second.measure(() => second.claim(start + 5, "--class", "verify", "--ttl", "1800", "--note", "test mesh"), (text) => said.push(text)), 0);
  assert.deepEqual(second.terms(start + 5), { holder: "s1", ttl_s: 1800, since: start + 5, note: "test mesh" });
  assert.deepEqual(said, ["the mesh lease stays: another command of this session renewed it, or it was lost. When nothing uses the household: berth release mesh"]);
});

test("a refused mesh lease is told with its holder", () => {
  const said = [];
  const spawn = () => ({ status: 3, stdout: "mesh held by session y\n" });
  assert.equal(withMeshLease("/r", () => assert.fail("must not run"), { spawn, say: (line) => said.push(line) }), 3);
  assert.deepEqual(said, ["not run here, the household is not free: mesh held by session y"]);
  const noSession = (_bin, args) => args[0] === "who" ? { status: 0, stdout: '{"holder":"grant:x","expires_at":1000}' } : { status: 4 };
  assert.equal(withMeshLease("/r", () => assert.fail("must not run"), { spawn: noSession, say: (line) => said.push(line) }), 3);
  assert.equal(said[1], "not run here, the household is not free: held by grant:x until 1970-01-01T00:16:40Z");
});

test("nobody present: the miss is posted, the run here starts with no wait, and its exit code is the result", async () => {
  for (const [name, setup] of Object.entries({
    "no grant": { grants: [] },
    "stale head": { fresh: [] },
    "expired grant": { grants: [grantLine({ until: START - 1000 })] },
    "grant not begun": { grants: [grantLine({ from: START + 1000 })] },
    "another project": { grants: [grantLine({ project: "eprfs" })] },
    "another ref": { grants: [grantLine({ ref: "topic/*" })] },
    "granted to another runner": { grants: [grantLine({ runner: OTHER })] },
    "taken back here": { grants: [grantLine({ grant: GRANT_CID }), endLine(null)] },
    "taken back on another device": { grants: [endLine(SIBLING), grantLine({ grant: GRANT_CID })] },
    "revoked": { grants: [grantLine(), grantLine({ extra: [`revoked_at=${iso(START - 5)}`] })] },
    "this device's own grant": { grants: [grantLine({ device: null, runner: SIBLING })] },
    "not an admitted device": { grants: [grantLine({ device: "did:key:zStranger" })], fresh: ["did:key:zStranger"] },
  })) {
    const w = world({ ...setup, here: 7 });
    assert.equal(await w.measure(), 7, name);
    assert.equal(w.said(/^NotCarried: no fresh sibling holds a live grant/).length, 1, name);
    assert.equal(w.slept, 0, name);
    assert.equal(w.posts.length, 1, name);
    assert.deepEqual(w.withdrawn, ["intent-1"], name);
    ranHere(w);
  }
});

test("a grant that is taken back ends the wait, and one that runs out does not", async () => {
  const grants = [grantLine({ grant: GRANT_CID })];
  for (const after of [1, 10]) {
    const w = world({ grants, events: [[after, () => endLine(null)]] });
    assert.equal(await w.measure(), 0);
    ranHere(w);
    assert.ok(w.said(/was taken back/).length === 1 && w.slept < 30_000, `${after}: ${w.slept}`);
  }
  // One of two declined, and then the other's grant is taken back: nobody is left to answer.
  const two = world({ grants: [...grants, grantLine({ device: OTHER, grant: "grant-2" })], fresh: [SIBLING, OTHER], events: [
    [3, (miss, at) => claimLine({ miss, at, until: at, device: OTHER, grant: "grant-2", carry: "carry-no", declined: "capacity" })],
    [10, () => endLine(null)]] });
  assert.equal(await two.measure(), 0);
  ranHere(two);
  assert.deepEqual(two.said(/^Declined/), [`Declined: ${OTHER} capacity`]);
  assert.ok(two.slept < 30_000, `two: ${two.slept}`);
  // At the end of the wait it is said why too.
  const late = world({ grants, events: [[60, () => endLine(null)]] });
  await late.measure();
  assert.equal(late.said(/was taken back/).length, 1);
  // A verdict that is there already is used.
  const done = world({ grants, admit: () => ({ ...ADMIT, answer: { grant: GRANT_CID } }),
    events: [[5, (miss, at) => claimLine({ miss, at, grant: GRANT_CID })], [10, () => endLine(null)],
      [10, (_m, at) => green(at, { underGrant: { grant: GRANT_CID, signer: "ed01aa", carry: "carry-1" } })]] });
  assert.equal(await done.measure(), 0);
  assert.deepEqual(done.runs, []);
  const out = world({ grants: [grantLine({ until: START + 5_000 })],
    events: [[3, (miss, at) => claimLine({ miss, at })], [40, (_m, at) => green(at)]] });
  assert.equal(await out.measure(), 0);
  assert.deepEqual(out.runs, []);
});

test("an end of another grant, or by a device that is not admitted, leaves a carrier present", () => {
  const admitted = new Set([SIBLING]);
  const present = (...lines) => presentCarriers(siblingEvents(lines.join("\n"), admitted), { fresh: admitted, project: PROJECT, ref: REF, now: START });
  assert.deepEqual(present(grantLine(), endLine(SIBLING)), [SIBLING]);
  assert.deepEqual(present(grantLine({ grant: GRANT_CID }), endLine(OTHER)), [SIBLING]);
  assert.deepEqual(present(grantLine({ grant: GRANT_CID }), endLine(SIBLING)), []);
});

test("a busy carrier: present, claims nothing, so NotCarried at the bound and not after it", async () => {
  const w = world();
  assert.equal(await w.measure(), 0);
  assert.match(w.said(/^NotCarried/)[0], new RegExp(`${SIBLING} could carry it and did not claim it in time`));
  assert.equal(w.slept, 60_000);
  ranHere(w);
});

test("declined: every present sibling said no, so the run here starts at once with the device and its reason", async () => {
  const w = world({ events: [[6, (miss, at) => claimLine({ miss, at, declined: "capacity" })]] });
  await w.measure();
  assert.deepEqual(w.said(/^Declined/), [`Declined: ${SIBLING} capacity`]);
  assert.equal(w.said(/NotCarried|Unfinished/).length, 0);
  assert.ok(w.slept < 10_000);
  ranHere(w);
});

test("one of two carriers declines: the other still has the rest of the wait", async () => {
  const w = world({ grants: [grantLine(), grantLine({ device: OTHER, grant: "grant-2" })], fresh: [SIBLING, OTHER], events: [
    [3, (miss, at) => claimLine({ miss, at, device: OTHER, grant: "grant-2", carry: "carry-2", declined: "unanswered" })],
    [9, (miss, at) => claimLine({ miss, at })], [15, (_m, at) => green(at)]] });
  await w.measure();
  assert.equal(w.said(/^carried/).length, 1);
});

test("a carrier that claims and then declines is Declined at once, not waited for", async () => {
  // The watcher's decline ends its own claim first, in the same batch.
  for (const withRelease of [true, false]) {
    const w = world({ events: [[5, (miss, at) => claimLine({ miss, at })],
      ...(withRelease ? [[35, (_m, at) => releaseLine({ at })]] : []),
      [35, (miss, at) => claimLine({ miss, at, until: at, carry: "carry-no", declined: "exec-root" })]] });
    await w.measure({ MEASURE_WAIT_S: "900" });
    assert.deepEqual(w.said(/^Declined/), [`Declined: ${SIBLING} exec-root`]);
    assert.equal(w.said(/Unfinished|NotCarried/).length, 0);
    assert.ok(w.slept < 40_000, `waited ${w.slept} ms`);
    ranHere(w);
  }
});

test("the first of two carriers claims and then declines: the second still carries", async () => {
  const w = world({ grants: [grantLine({ device: OTHER, grant: "grant-2" }), grantLine()], fresh: [SIBLING, OTHER], events: [
    [3, (miss, at) => claimLine({ miss, at, device: OTHER, grant: "grant-2", carry: "carry-2" })],
    [9, (miss, at) => claimLine({ miss, at, until: at, device: OTHER, grant: "grant-2", carry: "carry-no", declined: "key" })],
    [20, (miss, at) => claimLine({ miss, at })], [30, (_m, at) => green(at)]] });
  assert.equal(await w.measure(), 0);
  assert.deepEqual(w.said(/^carried/), [`carried: ${SIBLING} under grant grant-1`]);
  assert.deepEqual(w.runs, []);
});

test("a decline does not end a claim the same device made after it", async () => {
  const w = world({ events: [[3, (miss, at) => claimLine({ miss, at, until: at, carry: "carry-no", grant: "grant-0", declined: "expired" })],
    [3, (miss, at) => claimLine({ miss, at: at + 1000 })], [20, (_m, at) => green(at)]] });
  await w.measure();
  assert.equal(w.said(/^carried/).length, 1);
});

test("a claim given back is not waited on as a run: another claim may come, else it says who gave it back", async () => {
  const alone = world({ events: [[5, (miss, at) => claimLine({ miss, at })], [15, (_m, at) => releaseLine({ at })]] });
  await alone.measure();
  assert.deepEqual(alone.said(/^Unfinished/), [`Unfinished: ${SIBLING} (it gave the run back)`]);
  assert.equal(alone.slept, 60_000);
  ranHere(alone);
  const again = world({ events: [[5, (miss, at) => claimLine({ miss, at, until: at + 20_000 })], [15, (_m, at) => releaseLine({ at })],
    [40, (miss, at) => claimLine({ miss, at, carry: "carry-2" })],
    [50, (_m, at) => green(at, { underGrant: { grant: "grant-1", signer: "ed01aa", carry: "carry-2" } })]] });
  await again.measure();
  assert.equal(again.said(/^carried/).length, 1);
  assert.deepEqual(again.asked, ["carry-2"]);
  // Another device's release, or one that names another claim, ends nothing.
  for (const release of [{ device: OTHER }, { carry: "carry-9" }]) {
    const w = world({ events: [[5, (miss, at) => claimLine({ miss, at })], [15, (_m, at) => releaseLine({ at, ...release })]] });
    await w.measure();
    assert.match(w.said(/^Unfinished/)[0], /claimed the run and returned no result in time/);
  }
});

test("unfinished: a claim with no result ends at the bound, or when the claim lapses", async () => {
  const bound = world({ events: [[5, (miss, at) => claimLine({ miss, at })]] });
  await bound.measure();
  assert.match(bound.said(/^Unfinished/)[0], new RegExp(`${SIBLING} \\(it claimed the run and returned no result in time\\)`));
  assert.equal(bound.slept, 60_000);
  ranHere(bound);
  const lapsed = world({ events: [[5, (miss, at) => claimLine({ miss, at, until: at + 10_000 })]] });
  await lapsed.measure();
  assert.equal(lapsed.said(/^Unfinished/).length, 1);
  assert.ok(lapsed.slept < 25_000);
});

/** Two carriers under two grants, both claiming the one miss. `order` is the order their claims cross in. */
const twoClaims = (order, rows, more = {}) => world({ grants: [grantLine(), grantLine({ device: OTHER, grant: "grant-2" })], fresh: [SIBLING, OTHER],
  admit: (row) => ({ ...ADMIT, answer: { grant: row.underGrant.grant } }), ...more,
  events: [...order.map((device, i) => [3 + i, (miss, at) => claimLine({ miss, at, device, ...(device === OTHER && { grant: "grant-2", carry: "carry-2" }) })]), ...rows] });
const otherGreen = (at, more = {}) => green(at, { device: OTHER, underGrant: { grant: "grant-2", signer: "ed01bb", carry: "carry-2" }, ...more });

test("two claims on one miss: a red from either is told and measured here, whatever the order", async () => {
  const red = (at) => green(at, { success: false, underGrant: undefined });
  for (const claims of [[SIBLING, OTHER], [OTHER, SIBLING]]) for (const rows of [[red, otherGreen], [otherGreen, red]]) {
    const w = twoClaims(claims, rows.map((make) => [8, (_m, at) => make(at)]), { here: 1 });
    assert.equal(await w.measure(), 1);
    assert.deepEqual(w.said(/^(carried|Unfinished)/), [`Unfinished: ${SIBLING} (it reported a red)`]);
    ranHere(w);
  }
});

test("two claims on one miss: a red with no usable time still comes before the other's green", async () => {
  for (const observedAt of [undefined, "not a time"]) {
    const w = twoClaims([SIBLING, OTHER], [[8, (_m, at) => green(at, { success: false, underGrant: undefined, observedAt })], [8, (_m, at) => otherGreen(at)]], { here: 1 });
    assert.equal(await w.measure(), 1);
    assert.deepEqual(w.said(/^(carried|Unfinished)/), [`Unfinished: ${SIBLING} (it reported a red)`]);
    ranHere(w);
  }
});

test("two claims on one miss: one device's final refusal does not end the wait for the other", async () => {
  const unsigned = (at) => green(at, { underGrant: undefined });
  for (const claims of [[SIBLING, OTHER], [OTHER, SIBLING]]) for (const [first, second] of [[8, 20], [20, 8], [8, 8]]) {
    const w = twoClaims(claims, [[first, (_m, at) => unsigned(at)], [second, (_m, at) => otherGreen(at)]]);
    assert.equal(await w.measure(), 0);
    assert.deepEqual(w.said(/^(carried|Unfinished)/), [`carried: ${OTHER} under grant grant-2`]);
    assert.deepEqual(w.runs, []);
  }
  // When the other claim lapses with no result, the refusal is what is told, before the bound.
  const lapsing = world({ grants: [grantLine(), grantLine({ device: OTHER, grant: "grant-2" })], fresh: [SIBLING, OTHER], events: [
    [3, (miss, at) => claimLine({ miss, at })], [4, (miss, at) => claimLine({ miss, at, until: at + 16_000, device: OTHER, grant: "grant-2", carry: "carry-2" })],
    [8, (_m, at) => unsigned(at)]] });
  await lapsing.measure();
  assert.match(lapsing.said(/^Unfinished/)[0], new RegExp(`${SIBLING} \\(its green has no verified grant signature`));
  assert.ok(lapsing.slept >= 20_000 && lapsing.slept < 30_000, `waited ${lapsing.slept} ms`);
  ranHere(lapsing);
});

test("an unfinished wait names the device whose own check was refused, with that reason", async () => {
  for (const claims of [[SIBLING, OTHER], [OTHER, SIBLING]]) {
    const w = twoClaims(claims, [[8, (_m, at) => green(at)]], { admit: () => ({ admit: false, reason: "no-carrier-record" }) });
    await w.measure();
    assert.deepEqual(w.said(/^Unfinished/), [`Unfinished: ${SIBLING} (the grant check answered no-carrier-record)`]);
  }
});

test("a refused grant check says what it found, on one line", async () => {
  const detail = "execution-root coverage incomplete: just not on PATH\nmore";
  const w = world({ admit: () => ({ admit: false, reason: "exec-root-unverified", detail }),
    events: [[5, (miss, at) => claimLine({ miss, at })], [8, (_m, at) => green(at)]] });
  await w.measure();
  assert.deepEqual(w.said(/^Unfinished/),
    [`Unfinished: ${SIBLING} (the grant check answered exec-root-unverified: execution-root coverage incomplete: just not on PATH)`]);
});

test("a carried red is told and then measured here: the exit code is this device's own", async () => {
  for (const here of [0, 1]) {
    const w = world({ here, events: [[5, (miss, at) => claimLine({ miss, at })],
      [8, (_m, at) => green(at, { success: false, underGrant: undefined })]] });
    assert.equal(await w.measure(), here);
    assert.match(w.said(/^Unfinished/)[0], /it reported a red/);
    ranHere(w);
  }
});

test("the grant is checked here: a refused, missing or unsigned grant never counts as carried", async () => {
  const claim = [5, (miss, at) => claimLine({ miss, at })];
  const cases = {
    "expired for the run": { admit: () => ({ admit: false, reason: "outside-window" }), says: /outside-window/ },
    "taken back": { admit: () => ({ admit: false, reason: "grant-revoked" }), says: /grant-revoked/ },
    "execution root differs": { admit: () => ({ admit: false, reason: "exec-root-unverified" }), says: /exec-root-unverified/ },
    "admitted without a grant": { admit: () => ({ admit: true, reason: "steward-device", answer: {} }), says: /not under the grant/ },
    "admitted under another grant": { admit: () => ({ ...ADMIT, answer: { grant: "grant-9" } }), says: /not under the grant/ },
    "signature refused": { row: { underGrant: undefined, underGrantRefused: "signature does not verify" }, says: /no verified grant signature: signature does not verify/ },
    "no signature": { row: { underGrant: undefined }, says: /no verified grant signature/ },
    "signed grant is another": { row: { underGrant: { grant: "grant-9", signer: "ed01aa", carry: "carry-1" } }, says: /not the one it claimed under/ },
  };
  for (const [name, { admit, row, says }] of Object.entries(cases)) {
    const w = world({ admit, events: [claim, [8, (_m, at) => green(at, row)]] });
    await w.measure();
    assert.equal(w.said(/^carried/).length, 0, name);
    assert.match(w.said(/^Unfinished/)[0], says, name);
    if (admit) assert.ok(w.slept < 30_000, `${name}: a final answer ends the wait (${w.slept} ms)`);
    ranHere(w);
  }
});

test("the carrier's record may cross after the verdict: the check is asked again inside the wait", async () => {
  const w = world({ admit: (_row, { clock }) => (clock < START + 20_000 ? { admit: false, reason: "no-carrier-record" } : ADMIT),
    events: [[5, (miss, at) => claimLine({ miss, at })], [8, (_m, at) => green(at)]] });
  await w.measure();
  assert.equal(w.said(/^carried/).length, 1);
  const never = world({ admit: () => ({ admit: false, reason: "no-carrier-record" }),
    events: [[5, (miss, at) => claimLine({ miss, at })], [8, (_m, at) => green(at)]] });
  await never.measure();
  assert.match(never.said(/^Unfinished/)[0], /no-carrier-record/);
});

test("a verdict for another commit, closure, project, device or claim is not this run's", () => {
  const miss = { event: "miss-1", project: PROJECT, closure: CLOSURE, commit: COMMIT };
  const claim = { device: SIBLING, carry: "carry-1", grant: "grant-1", at: START };
  const admit = () => ADMIT;
  assert.ok(judgeRow(green(START), claim, miss, admit).carried);
  for (const change of [{ commit: "b".repeat(40) }, { closure: "d".repeat(64) }, { project: "eprfs" }, { device: OTHER },
    { underGrant: { grant: "grant-1", signer: "ed01aa", carry: "carry-0" } },
    { underGrant: undefined, observedAt: iso(START - 60_000) }]) {
    assert.equal(judgeRow(green(START, change), claim, miss, admit), null, JSON.stringify(change));
  }
});

test("the rows the native reader prints are judged as they are: this grant and claim, or nothing", () => {
  // epr-cli's tests/flow_gate_produce.rs signs a green, reads it with `epr peer verdicts --json` and
  // holds what is printed to this file, so the two halves cannot drift apart unseen.
  const printed = JSON.parse(readFileSync(join(import.meta.dirname, "../../../elohim/eprfs/epr-cli/tests/fixtures/measure-verdict-rows.json"), "utf8"));
  const { green: row } = printed;
  const miss = { event: "miss-1", project: PROJECT, closure: row.closure, commit: row.commit };
  const claim = { device: row.device, carry: row.underGrant.carry, grant: row.underGrant.grant, at: Date.parse(row.observedAt) - 5000 };
  const spawn = (bin, args) => ({ status: 0, stderr: "", stdout: args.includes("verdicts") ? JSON.stringify(Object.values(printed)) : "" });
  const rows = liveIo({ root: "/r", env: { EPR_BIN: "/epr" }, spawn }).verdicts(PROJECT, row.closure);
  assert.equal(rows.length, 3);
  const { green, otherGrant, otherCarry } = Object.fromEntries(Object.keys(printed).map((name, i) => [name, rows[i]]));
  const asked = [];
  const admit = (_row, carry) => { asked.push(carry); return { admit: true, reason: "exec-root", answer: { grant: claim.grant } }; };
  assert.deepEqual(judgeRow(green, claim, miss, admit), { carried: claim });
  assert.deepEqual(asked, [claim.carry]);
  assert.equal(row.underGrant.signerBinding, "device-key");
  // The claim on this ask is under another grant, or is another claim.
  assert.match(judgeRow(green, { ...claim, grant: "grant-9" }, miss, admit).refused, /not the one it claimed under/);
  assert.equal(judgeRow(green, { ...claim, carry: "carry-9" }, miss, admit), null);
  // The row itself names a grant or claim that was not signed.
  for (const [bad, cause] of [[otherGrant, /grant-mismatch/], [otherCarry, /carry differs from verdict/]]) {
    const { refused, final } = judgeRow(bad, claim, miss, admit);
    assert.match(refused, /no verified grant signature/);
    assert.match(refused, cause);
    assert.equal(final, true);
  }
  assert.equal(asked.length, 1, "nothing but the good row reaches the grant check");
});

test("wrong commit end to end: the claim's result for another commit is ignored to the bound", async () => {
  const w = world({ events: [[5, (miss, at) => claimLine({ miss, at })], [8, (_m, at) => green(at, { commit: "b".repeat(40) })]] });
  await w.measure();
  assert.equal(w.said(/^Unfinished/).length, 1);
  assert.equal(w.admits.length, 0);
  ranHere(w);
});

test("an older green is shown with age, commit and grant, and never decides", async () => {
  const old = green(START - 7_200_000, { underGrant: { grant: "grant-0", signer: "ed01aa", carry: "carry-0" } });
  const w = world({ grants: [], rows: [old], here: 1 });
  assert.equal(await w.measure(), 1);
  assert.deepEqual(w.said(/^older/), [`older result, not used: green, 120 min old, commit ${COMMIT.slice(0, 12)}, device ${SIBLING}, grant grant-0`]);
  assert.equal(w.admits.length, 0);
  ranHere(w);
});

test("the same commit is asked again: a new miss, a whole new wait, and the first ask's answers do not carry over", async () => {
  const w = world({ events: [[5, (miss, at) => claimLine({ miss, at, declined: "capacity" })]] });
  await w.measure();
  assert.equal(w.said(/^Declined/).length, 1);
  w.clock += 1000;
  const before = w.slept;
  await w.measure();
  assert.deepEqual(w.posts.map((post) => post.commit), [COMMIT, COMMIT]);
  assert.deepEqual(w.withdrawn, ["intent-1", "intent-2"]);
  assert.equal(w.said(/^NotCarried/).length, 1, "the old decline answers the old miss only");
  assert.equal(w.slept - before, 60_000);
});

test("a second ask is carried beside the first ask's result, on its own claim", async () => {
  const second = { underGrant: { grant: "grant-1", signer: "ed01aa", carry: "carry-2" } };
  const w = world({ events: [[5, (miss, at) => claimLine({ miss, at })], [10, (_m, at) => green(at)]] });
  await w.measure();
  w.clock += 1000;
  w.ledger.push(claimLine({ miss: "miss-2", at: w.clock + 1000, carry: "carry-2" }));
  w.rows.push(green(w.clock + 5000, second));
  await w.measure();
  assert.equal(w.said(/^carried/).length, 2);
  assert.equal(w.said(/^older result/).length, 2);
  assert.deepEqual(w.asked, ["carry-1", "carry-2"]);
});

test("a request that is not open to siblings is said with its cause, and the feature runs here with no wait", async () => {
  const miss = { event: "miss-1" };
  const read = (view) => closedCause(JSON.stringify({ misses: [], settledMisses: [], error: null, ...view }), miss);
  const settled = (by, event = "miss-1") => ({ settledMisses: [{ miss: { event }, by }] });
  assert.equal(read({ misses: [miss] }), null);
  assert.equal(read(settled("landing")), "its commit is already on dev or main");
  assert.equal(read(settled("waitUntil")), "its wait is over");
  // Withdrawn, superseded or answered: the records say that it is closed and not why.
  for (const view of [{}, settled("landing", "miss-0"), settled("another cause")]) assert.equal(read(view), "");
  // An answer that is no reading of the records does not close the request.
  assert.equal(read({ error: "this device has no flow store" }), null);
  for (const text of ["", "{", "[]", "{}"]) assert.equal(closedCause(text, miss), null, text);
  for (const [closed, says] of [["its wait is over", /^NotCarried: the request is not open to siblings: its wait is over$/],
    ["", /^NotCarried: the request is not open to siblings$/]]) {
    const w = world({ closed });
    await w.measure();
    assert.match(w.said(/^NotCarried/)[0], says);
    assert.equal(w.slept, 0);
    ranHere(w);
  }
});

test("a commit no sibling can fetch, or a changed tree, posts nothing and runs here", async () => {
  const unpushed = world({ target: { commit: COMMIT, why: "commit is on no self/* branch of origin" } });
  await unpushed.measure();
  assert.match(unpushed.said(/^NotCarried/)[0], /could not be posted: commit is on no self/);
  assert.equal(unpushed.posts.length, 0);
  ranHere(unpushed);
  const dirty = world({ target: { why: "uncommitted changes under its inputs" } });
  await dirty.measure();
  assert.deepEqual(dirty.runs, [[PROJECT, null]], "the working tree is what is measured");
});

test("a failure while asking is told, the request is withdrawn and the feature still runs here", async () => {
  const w = world({ here: 3 });
  w.io.siblings = () => { throw new Error("epr peer status could not be read"); };
  assert.equal(await w.measure(), 3);
  assert.match(w.said(/^NotCarried/)[0], /asking failed: epr peer status could not be read/);
  assert.deepEqual(w.withdrawn, ["intent-1"]);
  ranHere(w);
});

test("HEAD moves while a read fails: the run here is of the commit that was asked about", async () => {
  let head = COMMIT;
  const w = world();
  w.io.target = () => ({ commit: head, ref: REF });
  w.io.siblings = () => { head = "b".repeat(40); throw new Error("epr peer status could not be read"); };
  await w.measure();
  ranHere(w);
});

/** A real process, signalled when it prints READY from inside `stage`. */
async function signalled(signal, stage) {
  const child = spawn(process.execPath, ["--input-type=module", "-e", `
    import { endOnSignal, measure } from ${JSON.stringify(new URL("./measure-carry.mjs", import.meta.url).href)};
    const own = {};
    const block = () => { process.stdout.write("READY\\n"); Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 1000); throw new Error("the read was interrupted"); };
    const io = {
      now: () => Date.now(),
      sleep: () => { process.stdout.write("READY\\n"); return new Promise((done) => setTimeout(done, 60_000)); },
      target: () => ({ commit: "${COMMIT}", ref: "${REF}" }), closure: () => ({ closure: "${CLOSURE}" }),
      post: () => ({ intent: "intent-1", event: "miss-1", change: "change-of-miss-1", waitUntil: Math.floor(Date.now() / 1000) + 60 }),
      withdraw: (intent) => process.stdout.write("WITHDRAWN " + intent + "\\n"),
      siblings: ${stage === "read"} ? block : () => ({ admitted: new Set(["${SIBLING}"]), fresh: new Set(["${SIBLING}"]) }),
      closed: () => null, verdicts: () => [], admit: () => ({ admit: false }),
      ledger: () => process.env.GRANT, runHere: () => { process.stdout.write("RAN HERE\\n"); return 0; },
    };
    endOnSignal(io, own);
    process.exitCode = await measure("${FEATURE}", { env: { MEASURE_WAIT_S: "60" }, io, own });
  `, "signalled"], { env: { ...process.env, GRANT: grantLine({ from: Date.now() - 3.6e6, until: Date.now() + 3.6e6 }) }, stdio: ["ignore", "pipe", "inherit"] });
  let text = "", sent = false;
  child.stdout.on("data", (chunk) => {
    text += chunk;
    if (!sent && text.includes("READY")) { sent = true; child.kill(signal); }
  });
  const [code] = await once(child, "close");
  return { code, text };
}

test("Ctrl-C during a read ends the command: it does not go on to run the feature here", async () => {
  const { code, text } = await signalled("SIGINT", "read");
  assert.equal(code, 130, text);
  assert.doesNotMatch(text, /RAN HERE/);
});

test("a closed terminal withdraws the request, so no sibling starts it later", async () => {
  const { code, text } = await signalled("SIGHUP", "wait");
  assert.equal(code, 130, text);
  assert.match(text, /WITHDRAWN intent-1/);
  assert.doesNotMatch(text, /RAN HERE/);
});

test("the wait is whole seconds or refused, and a dry run asks nobody", async () => {
  assert.equal(waitSeconds({}), 900);
  assert.equal(waitSeconds({ MEASURE_WAIT_S: "0" }), 0);
  for (const bad of ["", "-1", "1.5", "soon"]) assert.throws(() => waitSeconds({ MEASURE_WAIT_S: bad }), /whole seconds/);
  const w = world();
  assert.equal(await w.measure({ MEASURE_DRY_RUN: "1" }), 0);
  assert.deepEqual([w.posts.length, w.runs.length], [0, 0]);
});

test("records are read by device: an unsigned line, two devices on one line or a torn line name nobody", () => {
  const admitted = new Set([SIBLING]);
  const twice = JSON.parse(grantLine());
  twice.record.classifiedAs.push(`via:${OTHER}`);
  const events = siblingEvents([grantLine({ device: null }), JSON.stringify(twice), '{"measure:dev-landing@1""via:"reason:grant"', grantLine()].join("\n"), admitted);
  assert.equal(events.length, 1);
  assert.deepEqual(presentCarriers(events, { fresh: admitted, project: PROJECT, ref: REF, now: START }), [SIBLING]);
  assert.deepEqual(answersTo(events, { event: "miss-1", change: "change-of-miss-1", project: PROJECT, closure: CLOSURE }), []);
});

test("an answer is found by the request's change: the sibling's id for the request is never this device's", () => {
  const miss = { event: "miss-1", change: "change-of-miss-1", project: PROJECT, closure: CLOSURE };
  const read = (...lines) => siblingEvents(lines.join("\n"), new Set([SIBLING]));
  const declined = claimLine({ miss: "miss-1", at: START, declined: "capacity" });
  assert.equal(declined.includes('"env:miss=miss-1"'), false);
  assert.deepEqual(answersTo(read(declined), miss).map((answer) => answer.declined), ["capacity"]);
  assert.deepEqual(answersTo(read(claimLine({ miss: "miss-2", at: START })), miss), [], "another ask's answer");
  assert.throws(() => answersTo(read(line("carry", SIBLING, [`project=${PROJECT}`, `closure=${CLOSURE}`])), { ...miss, change: undefined }), /names no change/);
});
