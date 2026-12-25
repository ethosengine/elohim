// The one question a carrier, the launcher and the asker put to a household: is it running, and who
// are its peers? The peers here are small servers of this test.
import test from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createServer } from "node:http";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { askHousehold, householdLine, householdOf, householdProblem } from "../../orchestrator/household.mjs";
import { silentPeer } from "../../orchestrator/gate-typescript.mjs";
import { readStat } from "../../orchestrator/gate-stop.mjs";
import { checkHousehold, servingProcesses } from "./household-check.mjs";

const id = (letter) => "12D3KooW" + letter.repeat(44);

/** A directory with a fixture file of peers, each answering as `answers` says; undefined is a peer that is down. */
async function house(t, answers, change = (fixture) => fixture) {
  const dir = mkdtempSync(join(tmpdir(), "household-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const storagePeers = {};
  for (const [name, answer] of Object.entries(answers)) {
    const server = createServer((request, response) => answer?.(request, response));
    await new Promise((done) => server.listen(0, "127.0.0.1", done));
    storagePeers[name] = { url: `http://localhost:${server.address().port}/`, agentPubKey: "uhCAkSecret", logPath: "/a/private/path" };
    const close = () => { server.closeAllConnections(); return new Promise((done) => server.close(done)); };
    if (answer) t.after(close); else await close();
  }
  writeFileSync(join(dir, "household-fixture.json"), JSON.stringify(change({ storagePeers })));
  return dir;
}
const peer = (peerId, health = 200) => (request, response) => {
  if (request.url === "/health") response.writeHead(health).end("ok");
  else if (request.url === "/p2p/status") response.end(JSON.stringify({ peerId, connectedPeers: 1 }));
  else response.writeHead(404).end();
};
const three = { matthew: peer(id("A")), jessica: peer(id("B")), james: peer(id("C")) };
const run = async (...args) => {
  const child = spawn(process.execPath, [join(import.meta.dirname, "household-check.mjs"), ...args], { stdio: ["ignore", "pipe", "pipe"] });
  let out = "";
  child.stdout.on("data", (text) => { out += text; });
  const code = await new Promise((done) => child.on("close", done));
  return { code, out };
};

test("a running household is named by its peers and their ids, with no url, path or key", async (t) => {
  const dir = await house(t, three);
  const named = { peers: { james: id("C"), jessica: id("B"), matthew: id("A") } };
  const { code, out } = await run("--household", dir);
  assert.deepEqual([code, out], [0, JSON.stringify({ ok: true, household: named }) + "\n"]);
  const more = JSON.parse((await run("--household", dir, "--addresses")).out);
  assert.deepEqual([more.household, Object.keys(more.addresses)], [named, ["matthew", "jessica", "james"]]);
  assert.match(more.addresses.james, /^http:\/\/localhost:\d+$/);
  // This test serves all three. The process is told only to the program that compares it.
  const here = `${process.pid}:${readStat(process.pid).start}`;
  assert.deepEqual(more.processes, { matthew: here, jessica: here, james: here });
});

test("a peer that restarted on its address is another process, and an address nobody serves is none", async (t) => {
  const serve = async (port, address = "127.0.0.1") => {
    const child = spawn(process.execPath, ["-e", `const s = require("node:http").createServer().listen(${port}, "${address}", () => console.log(s.address().port))`],
      { stdio: ["ignore", "pipe", "inherit"] });
    t.after(() => child.kill("SIGKILL"));
    return { child, port: Number(await new Promise((done) => child.stdout.once("data", done))) };
  };
  const named = ({ child }) => `${child.pid}:${readStat(child.pid).start}`;
  const end = async ({ child }) => { child.kill("SIGKILL"); await new Promise((done) => child.once("close", done)); };
  const first = await serve(0);
  const url = `http://localhost:${first.port}`;
  assert.equal(servingProcesses(url), named(first));
  await end(first);
  assert.equal(servingProcesses(url), null);
  // An older process on the same port of another address does not hide that the peer restarted.
  const older = await serve(first.port, "127.0.0.2");
  const second = await serve(first.port);
  const before = servingProcesses(url);
  assert.deepEqual(before.split(","), [named(older), named(second)].sort());
  await end(second);
  await serve(first.port);
  assert.notEqual(servingProcesses(url), before);
});

test("a household whose processes cannot be read is not one to run in, and says so", async (t) => {
  const dir = await house(t, three);
  const served = [];
  const serving = (url) => (served.push(url), served.length === 2 ? null : "1:2");
  assert.deepEqual(await checkHousehold(dir, { serving }), { ok: false, missing: ["household-unreadable"] });
  assert.equal(served.length, 3);
  assert.equal((await checkHousehold(dir)).ok, true);
});

test("the fixture file alone proves nothing: each peer that does not answer is named", async (t) => {
  for (const [name, answer] of Object.entries({
    "down": undefined, "unhealthy": peer(id("C"), 503), "no id": peer(undefined), "an id that is no id": peer("../x"),
    "not JSON": (_request, response) => response.end("<html>"), "another peer's id": peer(id("A")),
    "sent elsewhere": (_request, response) => response.writeHead(302, { location: "http://localhost:1/" }).end(),
    "silent": () => {},
  })) {
    const dir = await house(t, { ...three, james: answer });
    assert.deepEqual(await checkHousehold(dir, { timeoutMs: 500 }), { ok: false, missing: ["household-peer-james"] }, name);
  }
  const all = await house(t, { matthew: undefined, jessica: undefined });
  const { code, out } = await run("--household", all);
  assert.deepEqual([code, JSON.parse(out)], [1, { ok: false, missing: ["household-peer-matthew", "household-peer-jessica"] }]);
});

test("a file that lists no household is missing, and a peer off this device is not this household's", async (t) => {
  const fixture = { ok: false, missing: ["household-fixture"] };
  assert.deepEqual(await checkHousehold("/no/such/directory"), fixture);
  for (const change of [() => null, () => ({}), () => ({ storagePeers: {} }), ({ storagePeers: { james } }) => ({ storagePeers: { james } }),
    ({ storagePeers }) => ({ storagePeers: { ...storagePeers, "a b": {} } })]) {
    assert.deepEqual(await checkHousehold(await house(t, three, change)), fixture);
  }
  for (const url of [undefined, "http://192.0.2.1:8090", "http://localhost:1@192.0.2.1:80", "file:///etc/passwd"]) {
    const dir = await house(t, three, ({ storagePeers }) => ({ storagePeers: { ...storagePeers, james: { url } } }));
    assert.deepEqual(await checkHousehold(dir, { timeoutMs: 2000 }), { ok: false, missing: ["household-peer-james"] }, url);
  }
  assert.equal((await run()).code, 2);
  assert.equal((await run("--household", "/x", "--other")).code, 2);
});

test("the step waits longer for a peer than the check that let the run begin", () => {
  const root = join(import.meta.dirname, "../../..");
  const number = (file, pattern) => Number(pattern.exec(readFileSync(join(root, file), "utf8"))[1].replaceAll("_", ""));
  const step = "genesis/a2o/steps/dataplane/household-peers-connected.steps.ts";
  const answer = number(step, /ANSWER_MS = ([\d_]+)/);
  assert.ok(answer > number("genesis/agentic/compute/household-check.mjs", /timeoutMs = (\d+)/));
  assert.ok(number(step, /ASKING = \{ timeout: ([\d_]+) \}/) > 2 * answer, "one step asks twice");
});

test("the launcher reads the words in which the step says that a peer did not answer", (t) => {
  const step = readFileSync(join(import.meta.dirname, "../../a2o/steps/dataplane/household-peers-connected.steps.ts"), "utf8");
  const words = /new Error\(`(\$\{device\.name\} [^`]*)`/.exec(step)[1]
    .replace("${device.name}", "james").replace("${path}", "/p2p/status").replace("${String(error)}", "TypeError: fetch failed");
  const dir = mkdtempSync(join(tmpdir(), "report-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const report = join(dir, "report.json");
  assert.equal(silentPeer(report, { james: "" }), null, "no report");
  writeFileSync(report, JSON.stringify([{ elements: [{ steps: [{}, { result: { status: "failed", error_message: `Error: ${words}\n  at x` } }] }] }]));
  assert.deepEqual(silentPeer(report, { james: "" }), { why: words, name: "james" });
});

test("a caller takes only an answer of the agreed shape", () => {
  const household = { peers: { jessica: id("B"), james: id("A") } };
  const addresses = { jessica: "http://localhost:1", james: "http://localhost:2" };
  const ask = (answer) => askHousehold("/house", { spawn: () => ({ status: 0, stdout: "", stderr: "", ...answer }) });
  const processes = { jessica: "1:2", james: "3:4" };
  const good = ask({ stdout: JSON.stringify({ ok: true, household, addresses, processes }) });
  assert.deepEqual(good, { household, addresses, processes });
  assert.equal(householdProblem(good), null);
  assert.equal(JSON.stringify(good.household), JSON.stringify({ peers: { james: id("A"), jessica: id("B") } }), "peers are in one order");
  assert.equal(householdLine(good.household), "james …AAAAAAAA, jessica …BBBBBBBB");
  const down = ask({ status: 1, stdout: '{"ok":false,"missing":["household-peer-james"]}' });
  assert.equal(householdProblem(down), "not running here, missing household-peer-james");
  const unreadable = ask({ status: 1, stdout: '{"ok":false,"missing":["household-unreadable"]}' });
  assert.equal(householdProblem(unreadable), "not usable here, the processes that serve it cannot be read");
  for (const answer of [{}, { stdout: "{" }, { stdout: JSON.stringify({ ok: true, household }) }, { stdout: JSON.stringify({ ok: true, household, addresses }) }, { status: 1, stdout: '{"ok":false,"missing":["rm -rf"]}' },
    { status: 1, stdout: '{"ok":false,"missing":[]}' }, { status: 1, stdout: JSON.stringify({ ok: true, household, addresses }) },
    { status: null, error: new Error("spawn ETIMEDOUT") }]) {
    assert.match(householdProblem(ask(answer)), /^unknown, its check gave no answer/, JSON.stringify(answer));
  }
  for (const dir of [undefined, "", "relative"]) assert.deepEqual(askHousehold(dir, { spawn: () => assert.fail("not asked") }), { missing: ["household-fixture"] });
  for (const wrong of [null, [], {}, { peers: [] }, { peers: { james: id("A") } }, { peers: household.peers, url: "x" },
    { peers: { ...household.peers, James: id("C") } }, { peers: { jessica: id("A"), james: id("A") } }]) assert.equal(householdOf(wrong), null, JSON.stringify(wrong));
});
