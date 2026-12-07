// Hermetic tests for scripts/ci/rollout-watch.sh: a fake kubectl on PATH plays
// a scripted rollout and a scripted sequence of pod reads. No cluster is read.
import test from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { mkdtemp, mkdir, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const script = fileURLToPath(new URL("./rollout-watch.sh", import.meta.url));
const repoRoot = fileURLToPath(new URL("../../", import.meta.url));
const jenkinsfile = readFileSync(join(repoRoot, "elohim/holochain/Jenkinsfile"), "utf8");
const US = "\x1f";
const RS = "\x1e";

const FAKE_KUBECTL = `#!${process.execPath}
const fs = require('node:fs');
const args = process.argv.slice(2);
const dir = process.env.FIXTURE;
const scenario = JSON.parse(fs.readFileSync(dir + '/scenario.json', 'utf8'));
fs.appendFileSync(dir + '/calls', JSON.stringify(args) + '\\n');
if (args[0] === 'rollout' && args[1] === 'status') {
  fs.writeFileSync(dir + '/rollout.pid', String(process.pid));
  console.log('Waiting for ' + args[2] + ' rollout to finish');
  const r = scenario.rollout;
  if (r.hang) { setTimeout(() => process.exit(0), 60000); return; }
  setTimeout(() => { console.log(r.code === 0 ? 'rollout complete' : 'error: timed out'); process.exit(r.code); }, r.afterMs);
  return;
}
const template = args.find((a) => a.startsWith('go-template=')) || '';
if (args[0] === 'get' && (template.includes('availableReplicas') || template.includes('currentRevision'))) {
  // The verifier's plain state read (no watch), one scripted state per read.
  const counter = dir + '/state-reads';
  const n = existsSync(counter) ? Number(fs.readFileSync(counter, 'utf8')) : 0;
  fs.writeFileSync(counter, String(n + 1));
  const states = scenario.states;
  if (!states) { console.error('Error from server (NotFound): not scripted'); process.exit(1); }
  const st = states[Math.min(n, states.length - 1)];
  if (st.fail) { console.error(st.fail); process.exit(1); }
  const v = (x) => (x === undefined ? '<no value>' : String(x));
  const fields = template.includes('currentRevision')
    ? [st.generation, st.observed, st.specReplicas, st.strategy, st.replicas, st.ready, st.updated, st.current, st.update]
    : [st.generation, st.observed, st.specReplicas, st.replicas, st.updated, st.available, st.progressing ?? ''];
  process.stdout.write(fields.map(v).join('\x1f'));
  process.exit(0);
}
if (args[0] === 'get' && args[1].startsWith('statefulset/')) {
  if (scenario.stsFails) { console.error('Error from server (Forbidden): statefulsets.apps "peer" is forbidden'); process.exit(1); }
  const out = () => {
    process.stdout.write((scenario.generation ?? 1) + '\\x1f' + (scenario.observed ?? 1) + '\\x1f' + scenario.revision + '\\x1f' + 'app=peer,');
    process.exit(0);
  };
  if (scenario.stsDelayMs) setTimeout(out, scenario.stsDelayMs); else out();
  return;
}
if (args[0] === 'get' && args[1] === 'pods') {
  if (scenario.podsFail) { console.error('Forbidden'); process.exit(1); }
  const counter = dir + '/pod-reads';
  if (scenario.podsDelayMs) { setTimeout(() => process.exit(1), scenario.podsDelayMs); return; }
  const n = existsSync(counter) ? Number(fs.readFileSync(counter, 'utf8')) : 0;
  fs.writeFileSync(counter, String(n + 1));
  const polls = scenario.polls;
  process.stdout.write(polls[Math.min(n, polls.length - 1)]);
  process.exit(0);
}
console.error('unexpected kubectl invocation: ' + args.join(' '));
process.exit(97);
function existsSync(p) { return fs.existsSync(p); }
`;

// One container-status record exactly as the script's go-template emits it.
function rec({ pod = "peer-0", rev = "rev-new", deleted = "<no value>", grace = "<no value>", node = "node-a",
  disruption = "", container = "elohim-node", restarts = 0, waiting = "", lastReason = "", lastExit = "",
  lastMessage = "" } = {}) {
  return [pod, rev, deleted, grace, node, disruption, container, String(restarts), waiting, lastReason, lastExit,
    lastMessage].join(US) + RS;
}

// An RFC 3339 timestamp `secs` seconds ago, as the API server writes deletionTimestamp.
const ago = (secs) => new Date(Date.now() - secs * 1000).toISOString().replace(/\.\d+Z$/, "Z");

async function run(t, scenario, { kind = "statefulset", env = {}, timeout = "2s" } = {}) {
  const dir = await mkdtemp(join(tmpdir(), "rollout-watch-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  await mkdir(join(dir, "bin"));
  await writeFile(join(dir, "bin/kubectl"), FAKE_KUBECTL, { mode: 0o755 });
  await writeFile(join(dir, "scenario.json"), JSON.stringify({ revision: "rev-new", polls: [""], ...scenario }));
  const out = join(dir, "evidence");
  const started = Date.now();
  const child = spawn("bash", [script, kind, "peer", "elohim-alpha", timeout, out], {
    env: { ...process.env, PATH: `${dir}/bin:${process.env.PATH}`, FIXTURE: dir,
      ROLLOUT_FASTFAIL_POLL_SECS: "1", ROLLOUT_VERIFY_POLL_SECS: "1", ROLLOUT_VERIFY_GRACE_SECS: "0", ...env },
  });
  let stdout = "", stderr = "";
  child.stdout.on("data", (d) => { stdout += d; });
  child.stderr.on("data", (d) => { stderr += d; });
  const code = await new Promise((resolve) => child.on("close", resolve));
  const calls = existsSync(join(dir, "calls"))
    ? readFileSync(join(dir, "calls"), "utf8").trim().split("\n").map((l) => JSON.parse(l)) : [];
  const artifact = join(out, `elohim-alpha--${kind}--peer`);
  const read = (f) => (existsSync(join(artifact, f)) ? readFileSync(join(artifact, f), "utf8") : null);
  const rolloutPid = existsSync(join(dir, "rollout.pid")) ? Number(readFileSync(join(dir, "rollout.pid"), "utf8")) : null;
  return { code, stdout, stderr, calls, elapsed: Date.now() - started, reason: read("fast-fail.reason"),
    detail: read("fast-fail.txt"), rolloutPid };
}

const alive = (pid) => { try { process.kill(pid, 0); return true; } catch { return false; } };
const podReads = (calls) => calls.filter((c) => c[0] === "get" && c[1] === "pods").length;
const stateReads = (calls) => calls.filter((c) => c[0] === "get" && c.some((a) => /availableReplicas|currentRevision/.test(a))).length;

test("healthy rollout returns the moment kubectl does — no poll, no added latency", async (t) => {
  const r = await run(t, { rollout: { code: 0, afterMs: 200 } }, { env: { ROLLOUT_FASTFAIL_POLL_SECS: "5" } });
  assert.equal(r.code, 0, r.stderr);
  assert.ok(r.elapsed < 3000, `healthy rollout took ${r.elapsed}ms with a 5s poll`);
  assert.equal(podReads(r.calls), 0);
  assert.equal(r.reason, null);
  assert.match(r.stdout, /rollout complete/);
  assert.deepEqual(r.calls[0], ["rollout", "status", "statefulset/peer", "-n", "elohim-alpha", "--timeout=2s"]);
});

test("healthy pods on the update revision never fast-fail; the rollout's own exit stands", async (t) => {
  const r = await run(t, {
    rollout: { code: 0, afterMs: 2500 },
    polls: [rec({ restarts: 0 }), rec({ restarts: 0 }) + rec({ container: "elohim-conductor", restarts: 1 })],
  });
  assert.equal(r.code, 0, r.stdout + r.stderr);
  assert.ok(podReads(r.calls) >= 1, "pods were never read while the rollout ran");
  assert.equal(r.reason, null);
});

test("CrashLoopBackOff on the update revision fast-fails with waiting and last-terminated reasons", async (t) => {
  const r = await run(t, {
    rollout: { hang: true },
    polls: [rec({ restarts: 3, waiting: "CrashLoopBackOff", lastReason: "Error", lastExit: "1",
      lastMessage: "open /data/blobs: Disk quota exceeded\n(os error 122)" })],
  });
  assert.equal(r.code, 4, r.stdout + r.stderr);
  assert.ok(r.elapsed < 10000, `fast-fail took ${r.elapsed}ms`);
  const expected = "pod peer-0 container elohim-node: CrashLoopBackOff after 3 restarts; last terminated Error (exit 1): open /data/blobs: Disk quota exceeded (os error 122)";
  assert.equal(r.reason, `${expected}\n`);
  assert.match(r.stdout, /FAST-FAIL statefulset\/peer in elohim-alpha after \d+s \(not waiting out 2s\)/);
  assert.equal(stateReads(r.calls), 0, "a fast-fail was second-guessed by the state verifier");
  assert.match(r.detail, /workload=statefulset\/peer/);
  assert.match(r.detail, /restarts=3 waiting=CrashLoopBackOff lastTerminated=Error\/1/);
  assert.ok(r.rolloutPid && !alive(r.rolloutPid), "the rollout wait was left running");
});

test("CrashLoopBackOff below the restart floor keeps waiting; the rollout timeout stands", async (t) => {
  const r = await run(t, {
    rollout: { code: 1, afterMs: 2500 },
    polls: [rec({ restarts: 1, waiting: "CrashLoopBackOff", lastReason: "Error", lastExit: "1" })],
  });
  assert.equal(r.code, 1);
  assert.equal(r.reason, null);
});

test("restartCount rising on consecutive polls fast-fails without CrashLoopBackOff", async (t) => {
  const r = await run(t, {
    rollout: { hang: true },
    polls: [0, 1, 2, 3].map((n) => rec({ restarts: n, lastReason: "OOMKilled", lastExit: "137" })),
  });
  assert.equal(r.code, 4, r.stdout + r.stderr);
  assert.match(r.reason, /restartCount rose on 3 consecutive polls \(now 3\); last terminated OOMKilled \(exit 137\)/);
});

test("a single restart between polls is not a crashloop", async (t) => {
  const r = await run(t, {
    rollout: { code: 0, afterMs: 3500 },
    polls: [rec({ restarts: 0 }), rec({ restarts: 1 }), rec({ restarts: 1 }), rec({ restarts: 1 })],
  });
  assert.equal(r.code, 0, r.stdout + r.stderr);
  assert.equal(r.reason, null);
});

test("a crashlooping pod of an OLDER revision or a terminating pod is never judged", async (t) => {
  const crash = { restarts: 9, waiting: "CrashLoopBackOff", lastReason: "Error", lastExit: "1" };
  const r = await run(t, {
    rollout: { code: 0, afterMs: 2500 },
    polls: [rec({ ...crash, rev: "rev-old" }) + rec({ ...crash, pod: "peer-1", deleted: ago(5), grace: "30" })],
  });
  assert.equal(r.code, 0, r.stdout + r.stderr);
  assert.equal(r.reason, null);
});

test("an init container crashloop fast-fails too", async (t) => {
  const r = await run(t, {
    rollout: { hang: true },
    polls: [rec({ container: "init-data", restarts: 4, waiting: "CrashLoopBackOff", lastReason: "Error", lastExit: "2" })],
  });
  assert.equal(r.code, 4);
  assert.match(r.reason, /container init-data: CrashLoopBackOff after 4 restarts/);
});

test("an unreadable pod list never fails the rollout", async (t) => {
  const r = await run(t, { rollout: { code: 0, afterMs: 2500 }, podsFail: true });
  assert.equal(r.code, 0);
  assert.match(r.stderr, /pod read for statefulset\/peer failed \(pods get\): Forbidden — /);
  assert.equal(r.stderr.match(/pod read for/g).length, 1, "read failure warned more than once");
});

test("an unreadable statefulset names kubectl's reason and never fails the rollout", async (t) => {
  const r = await run(t, { rollout: { code: 0, afterMs: 2500 }, stsFails: true });
  assert.equal(r.code, 0);
  assert.match(r.stderr, /failed \(statefulset get\): Error from server \(Forbidden\): statefulsets\.apps "peer" is forbidden — /);
  assert.equal(r.stderr.match(/pod read for/g).length, 1, "read failure warned more than once");
});

test("an unresolved update revision skips the poll", async (t) => {
  const r = await run(t, {
    revision: "<no value>",
    rollout: { code: 0, afterMs: 2500 },
    polls: [rec({ rev: "<no value>", restarts: 5, waiting: "CrashLoopBackOff" })],
  });
  assert.equal(r.code, 0);
  assert.equal(podReads(r.calls), 0);
});

test("a deployment, ROLLOUT_FASTFAIL=0 or a malformed knob runs the plain wait", async (t) => {
  const crash = { rollout: { code: 1, afterMs: 1500 },
    polls: [rec({ restarts: 9, waiting: "CrashLoopBackOff" })] };
  for (const [kind, env] of [["deployment", {}], ["statefulset", { ROLLOUT_FASTFAIL: "0" }],
    ["statefulset", { ROLLOUT_FASTFAIL_MIN_RESTARTS: "three" }]]) {
    const r = await run(t, crash, { kind, env });
    assert.equal(r.code, 1, `${kind} ${JSON.stringify(env)}`);
    assert.equal(podReads(r.calls), 0, `${kind} ${JSON.stringify(env)} read pods`);
    assert.deepEqual(r.calls[0].slice(0, 3), ["rollout", "status", `${kind}/peer`]);
    assert.equal(r.reason, null);
  }
});

test("the watcher is read-only, and its go-templates never read a field under an absent parent", () => {
  const body = readFileSync(script, "utf8");
  // kubectl go-template: `.a.b` errors "nil pointer evaluating interface {}.b"
  // when `.a` is absent; every nested read must sit under a `with`.
  const templates = body.split("\n").filter((l) => /^[A-Z_]+_TEMPLATE=|^CONTAINER_FIELDS=/.test(l)).join("\n");
  assert.ok(templates.includes("PODS_TEMPLATE="), "templates not found");
  assert.doesNotMatch(templates, /\.lastState\.terminated|\.state\.waiting|index \.metadata\.labels|\.spec\.selector\.matchLabels|\.status\.updateRevision|\.status\.observedGeneration/);
  assert.doesNotMatch(body, /kubectl (apply|delete|patch|replace|scale|annotate|label|exec|rollout (restart|undo|pause|resume))/);
  // In-cluster, any client-config override (kubectl's own --request-timeout,
  // --server, --token…) turns off the service-account fallback and kubectl dials
  // localhost:8080; reads are bounded by coreutils timeout instead.
  const code = body.split("\n").filter((l) => !/^\s*#/.test(l)).join("\n");
  assert.doesNotMatch(code, /--request-timeout|--server|--token|--kubeconfig/);
  assert.match(code, /timeout --signal=KILL \d+ kubectl get "statefulset\//);
  assert.match(code, /timeout --signal=KILL \d+ kubectl get pods /);
});

test("edge Jenkinsfile waits through the watcher and records the fast-fail", () => {
  const def = jenkinsfile.slice(jenkinsfile.indexOf("def waitForRolloutWithEvidence("),
    jenkinsfile.indexOf("def rolloutFastFailFor("));
  assert.match(def, /bash '\$\{env\.WORKSPACE\}\/scripts\/ci\/rollout-watch\.sh' '\$\{resourceType\}' '\$\{resourceName\}' '\$\{namespace\}' '\$\{timeout\}'/);
  assert.doesNotMatch(def, /kubectl rollout status/);
  assert.match(def, /rolloutStatus == 4/);
  assert.match(def, /ROLLOUT_FAST_FAILS\[resourceName\.toString\(\)\] = fastFail/);
  // Evidence capture still runs on every failure, fast-fail included.
  assert.match(def, /capture-rollout-evidence\.sh/);
  assert.match(jenkinsfile, /@groovy\.transform\.Field\s+def ROLLOUT_FAST_FAILS = java\.util\.Collections\.synchronizedMap/);
  const live = jenkinsfile.split("\n").filter((l) => /kubectl rollout status/.test(l) && !/^\s*(\*|\/\/)/.test(l));
  assert.deepEqual(live, [], "a rollout wait bypasses the watcher");
});

test("edge Jenkinsfile skips the roll gate for a fast-failed peer and names it in junit", () => {
  const gate = jenkinsfile.slice(jenkinsfile.indexOf("if (step.gate) {"), jenkinsfile.indexOf("if (!runPeerRollGate("));
  assert.match(gate, /else if \(rolloutFastFailFor\(byName\[rollState\.lastRolled\]\)\)/);
  assert.match(gate, /SKIPPED — .*rollout fast-failed/);
  assert.match(jenkinsfile, /fastFail: rolloutFastFailFor\(hc\)/);
  assert.match(jenkinsfile, /rollout FAST-FAILED on a crashlooping pod/);
  // CPS 64KB method-size ratchet (sequenced-roll.test.sh owns the baseline).
  assert.ok((jenkinsfile.match(/sh """/g) ?? []).length <= 10, "an inline sh heredoc was added");
});

test("a rollout that completes while a pod read is slow returns at once with its own exit 0", async (t) => {
  const r = await run(t, { rollout: { code: 0, afterMs: 1500 }, stsDelayMs: 4000 });
  assert.equal(r.code, 0, r.stdout + r.stderr);
  assert.ok(r.elapsed < 3500, `success was delayed behind a probe: ${r.elapsed}ms`);
  assert.equal(r.reason, null);
});

test("a crashlooping read that lands after the rollout succeeded never turns it into exit 4", async (t) => {
  const crash = rec({ restarts: 9, waiting: "CrashLoopBackOff", lastReason: "Error", lastExit: "1" });
  const r = await run(t, { rollout: { code: 0, afterMs: 1500 }, stsDelayMs: 2500, polls: [crash] });
  assert.equal(r.code, 0, r.stdout + r.stderr);
  assert.equal(r.reason, null);
});

test("a stale status (generation not yet observed) judges no pod against the old updateRevision", async (t) => {
  const crash = rec({ rev: "rev-old", restarts: 9, waiting: "CrashLoopBackOff", lastReason: "Error", lastExit: "1" });
  for (const sc of [{ generation: 2, observed: 1 }, { generation: 1, observed: 0 }]) {
    const r = await run(t, { ...sc, revision: "rev-old", rollout: { code: 0, afterMs: 3000 }, polls: [crash] });
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.equal(r.reason, null);
    assert.equal(podReads(r.calls), 0, "pods were read against a stale status");
  }
});

test("once the generation is observed the crashloop is judged as before", async (t) => {
  const r = await run(t, { generation: 2, observed: 2, rollout: { hang: true },
    polls: [rec({ restarts: 3, waiting: "CrashLoopBackOff" })] });
  assert.equal(r.code, 4, r.stdout + r.stderr);
});

test("a pod stuck Terminating past its grace period fast-fails naming the node and the eviction", async (t) => {
  const r = await run(t, {
    rollout: { hang: true },
    polls: [rec({ rev: "rev-old", deleted: ago(27 * 3600), grace: "30", node: "thinkc-p0t",
      disruption: "Taint manager: deleting due to NoExecute taint" })],
  });
  assert.equal(r.code, 4, r.stdout + r.stderr);
  assert.ok(r.elapsed < 10000, `fast-fail took ${r.elapsed}ms`);
  assert.match(r.reason, /^pod peer-0 stuck Terminating for 2[67]h\d+m \(deleted \S+Z, grace 30s\) on node thinkc-p0t \(Taint manager: deleting due to NoExecute taint\) — not a crashloop: .*operator: recover node thinkc-p0t or force-delete the pod\n$/);
  assert.ok(r.rolloutPid && !alive(r.rolloutPid), "the rollout wait was left running");
});

test("a terminating pod inside its grace period plus slack, or with an unreadable timestamp, is not judged", async (t) => {
  for (const deleted of [ago(60), "not-a-time"]) {
    const r = await run(t, { rollout: { code: 0, afterMs: 2500 },
      polls: [rec({ rev: "rev-old", deleted, grace: "30" })] });
    assert.equal(r.code, 0, `${deleted}: ${r.stdout}${r.stderr}`);
    assert.equal(r.reason, null, deleted);
  }
});

test("the stuck-terminating slack is a knob", async (t) => {
  const r = await run(t, { rollout: { hang: true }, polls: [rec({ deleted: ago(120), grace: "30" })] },
    { env: { ROLLOUT_FASTFAIL_STUCK_SECS: "60" } });
  assert.equal(r.code, 4, r.stdout + r.stderr);
  assert.match(r.reason, /stuck Terminating for 0h2m .* on node node-a — not a crashloop/);
});

// ── A rollout is judged by the workload's state, not by the watch surviving ──
// Edge #1973: doorway-alpha-b's pod was Ready 56 s after its restart, but the
// client watch died ("Failed to watch … context deadline exceeded", then
// "timed out waiting for the condition") and the deploy stage went UNSTABLE.
const rolled = { generation: 1106, observed: 1106, specReplicas: 1, replicas: 1, updated: 1, available: 1,
  progressing: "NewReplicaSetAvailable" };
const watchDies = { rollout: { code: 1, afterMs: 100 } };

test("deployment: a watch that succeeds returns its own exit 0 and reads no state", async (t) => {
  const r = await run(t, { rollout: { code: 0, afterMs: 100 }, states: [rolled] }, { kind: "deployment" });
  assert.equal(r.code, 0, r.stdout + r.stderr);
  assert.equal(stateReads(r.calls), 0);
  assert.doesNotMatch(r.stdout, /rolled out by state/);
});

test("deployment: the watch fails but the state is rolled out — exit 0 with one plain line", async (t) => {
  const r = await run(t, { ...watchDies, states: [rolled] }, { kind: "deployment", timeout: "300s" });
  assert.equal(r.code, 0, r.stdout + r.stderr);
  assert.equal(stateReads(r.calls), 1, "a rolled-out state was read more than once");
  assert.ok(r.elapsed < 3000, `a verified rollout waited ${r.elapsed}ms`);
  const lines = r.stdout.split("\n").filter((l) => /rolled out by state/.test(l));
  assert.deepEqual(lines, ["rollout-watch: kubectl rollout status for deployment/peer exited 1 (its watch failed or timed out), but the deployment is rolled out by state: generation=1106 observedGeneration=1106 spec.replicas=1 replicas=1 updated=1 available=1 progressing=NewReplicaSetAvailable"]);
  const read = r.calls.find((c) => c[0] === "get");
  assert.deepEqual(read.slice(0, 4), ["get", "deployment/peer", "-n", "elohim-alpha"]);
  assert.ok(!read.includes("-w") && !read.includes("--watch"), "the verifier must not watch");
});

for (const [why, state] of [
  ["old replicas still present", { ...rolled, replicas: 2 }],
  ["new replicas not all updated", { ...rolled, updated: 0, replicas: 1 }],
  ["new replica unavailable", { ...rolled, available: undefined }],
  ["observedGeneration behind generation", { ...rolled, observed: 1105 }],
  ["progress deadline exceeded", { ...rolled, progressing: "ProgressDeadlineExceeded" }],
]) {
  test(`deployment: the watch fails and the state shows ${why} — the watch's own exit stands`, async (t) => {
    for (const code of [1, 7]) {
      const r = await run(t, { rollout: { code, afterMs: 100 }, states: [state] }, { kind: "deployment", timeout: "1s" });
      assert.equal(r.code, code, r.stdout + r.stderr);
      assert.match(r.stdout, new RegExp(`deployment/peer in elohim-alpha NOT rolled out by state after kubectl rollout status exited ${code} \\(read until \\d+s\\): generation=`));
      assert.doesNotMatch(r.stdout, /rolled out by state:/);
    }
  });
}

test("deployment: the watch fails and the state read fails — never a pass", async (t) => {
  const r = await run(t, { ...watchDies, states: [{ fail: 'Error from server (Forbidden): deployments.apps "peer" is forbidden' }] },
    { kind: "deployment", timeout: "1s" });
  assert.equal(r.code, 1, r.stdout + r.stderr);
  assert.match(r.stdout, /NOT rolled out by state .*: read failed \(exit 1\): Error from server \(Forbidden\): deployments\.apps "peer" is forbidden/);
});

test("deployment: an unparseable state is never a pass", async (t) => {
  const r = await run(t, { ...watchDies, states: [{ ...rolled, generation: undefined }] }, { kind: "deployment", timeout: "1s" });
  assert.equal(r.code, 1, r.stdout + r.stderr);
  assert.match(r.stdout, /NOT rolled out by state .*: unparseable state/);
});

test("deployment: a watch that dies early keeps the time it was given, read by plain gets", async (t) => {
  const behind = { ...rolled, updated: 0, available: 0 };
  const r = await run(t, { ...watchDies, states: [behind, behind, rolled] }, { kind: "deployment", timeout: "10s" });
  assert.equal(r.code, 0, r.stdout + r.stderr);
  assert.equal(stateReads(r.calls), 3);
  assert.match(r.stdout, /rolled out by state/);
});

test("deployment: a rollout that never completes is read only for its timeout plus the grace", async (t) => {
  const stuck = { ...rolled, replicas: 2, available: 0 };
  const r = await run(t, { ...watchDies, states: [stuck] },
    { kind: "deployment", timeout: "3s", env: { ROLLOUT_VERIFY_GRACE_SECS: "2" } });
  assert.equal(r.code, 1, r.stdout + r.stderr);
  assert.ok(r.elapsed >= 3500 && r.elapsed < 8000, `read for ${r.elapsed}ms, want ~5s (3s timeout + 2s grace; bash SECONDS ticks on whole seconds)`);
  assert.ok(stateReads(r.calls) >= 4, `only ${stateReads(r.calls)} reads in the window`);
});

const stsRolled = { generation: 4, observed: 4, specReplicas: 3, strategy: "RollingUpdate", replicas: 3, ready: 3,
  updated: 3, current: "peer-7d9", update: "peer-7d9" };

test("statefulset: the watch fails but the state is rolled out — exit 0 with the line", async (t) => {
  const r = await run(t, { ...watchDies, states: [stsRolled] }, { timeout: "300s" });
  assert.equal(r.code, 0, r.stdout + r.stderr);
  assert.match(r.stdout, /^rollout-watch: kubectl rollout status for statefulset\/peer exited 1 \(its watch failed or timed out\), but the statefulset is rolled out by state: generation=4 observedGeneration=4 spec\.replicas=3 strategy=RollingUpdate replicas=3 ready=3 updated=3 currentRevision=peer-7d9 updateRevision=peer-7d9$/m);
});

for (const [why, state] of [
  ["revisions differ", { ...stsRolled, current: "peer-6c1" }],
  ["a replica not ready", { ...stsRolled, ready: 2 }],
  ["observedGeneration behind generation", { ...stsRolled, observed: 3 }],
  ["an OnDelete strategy", { ...stsRolled, strategy: "OnDelete" }],
  ["no update revision", { ...stsRolled, current: undefined, update: undefined }],
]) {
  test(`statefulset: the watch fails and the state shows ${why} — the watch's own exit stands`, async (t) => {
    const r = await run(t, { ...watchDies, states: [state] }, { timeout: "1s" });
    assert.equal(r.code, 1, r.stdout + r.stderr);
    assert.match(r.stdout, /statefulset\/peer in elohim-alpha NOT rolled out by state/);
  });
}
