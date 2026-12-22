// GATE_READ_SELECT in the pre-push hook (.husky/pre-push.bash read_select), driven through the WHOLE
// real hook in a throwaway repository whose gate runner, preflight, compose check and hand-over record
// are stubs shared by every arm. The rule is union (orchestrator, 2026-12-06): under add a push behaves
// exactly as an off push whose ordinary selection had included the added names. So each case compares
// an add push whose read selector names X with an off push arranged so the ORDINARY selector names X:
// same exit, same gates in the same order, same checks invoked. Shadow decides nothing. Add takes the
// selector's names only whole (exit 0, a last line `read-select-end N` counting them, every name in
// `gate-runner.mjs --list`); any failure adds nothing, prints one stderr line, and is exactly off.
import { test } from "node:test";
import assert from "node:assert/strict";
import { chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { once } from "node:events";
import { spawn, spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { inLanes } from "./test-lanes.mjs";

const ROOT = fileURLToPath(new URL("../../", import.meta.url));
const ZERO = "0".repeat(40);
const IGNORED = ".github/read-select.txt";
const FOCUSED = "elohim/sdk/domains/elohim-agent/read-select.txt";

const cleanEnv = Object.fromEntries(
  Object.entries(process.env).filter(([k]) =>
    !k.startsWith("GIT_") && k !== "FOCUSED_ONLY" && !k.startsWith("GATE_READ_SELECT") &&
    !["HUSKY", "GATE_LANDING_INTENT", "GATE_ON_RED", "GATE_LIVE_RUN", "GATE_READ_SELECT", "LANDING_INTENT",
      "PUSH_IS_HANDOVER", "RUST_STYLE_SHADOW_V2", "RUN_SWEETTEST", "SKIP_SWEETTEST", "PNPM_HOME"].includes(k)),
);
Object.assign(cleanEnv, { GIT_CONFIG_NOSYSTEM: "1", GIT_CONFIG_GLOBAL: "/dev/null" });

const exe = (path, text) => {
  mkdirSync(join(path, ".."), { recursive: true });
  writeFileSync(path, text);
  chmodSync(path, 0o755);
};

const newDir = t => {
  const dir = mkdtempSync(join(tmpdir(), "read-select-hook-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
};
const gitIn = dir => (...a) => {
  const r = spawnSync("git", a, { cwd: dir, env: cleanEnv, encoding: "utf8" });
  assert.equal(r.status, 0, r.stderr);
  return r.stdout.trim();
};

// The pushes of one case are independent, so they run in lanes. A push leaves its log in its
// repository, so each lane owns one: a byte copy of the committed fixture, with the same commits.
const LANES = 6;
const lanes = (t, fx) => [fx, ...Array.from({ length: LANES - 1 }, () => {
  const dir = newDir(t);
  cpSync(fx.dir, dir, { recursive: true, preserveTimestamps: true });
  return { dir, git: gitIn(dir) };
})];

function fixture(t) {
  const dir = newDir(t);
  const git = gitIn(dir);
  git("init", "-q", "-b", "main");
  git("config", "user.email", "t@example.invalid");
  git("config", "user.name", "t");
  writeFileSync(join(dir, "a.txt"), "a\n");
  git("add", "a.txt");
  git("commit", "-q", "-m", "base");
  git("update-ref", "refs/remotes/origin/dev", git("rev-parse", "HEAD"));

  mkdirSync(join(dir, ".husky"), { recursive: true });
  writeFileSync(join(dir, ".husky/pre-push.bash"), readFileSync(join(ROOT, ".husky/pre-push.bash"), "utf8"));
  mkdirSync(join(dir, "genesis/orchestrator"), { recursive: true });
  // The hook reads each pushed ref's range through this script: the real one.
  writeFileSync(join(dir, "genesis/orchestrator/push-changed-files.sh"),
    readFileSync(join(ROOT, "genesis/orchestrator/push-changed-files.sh"), "utf8"));
  const log = `echo "$*" >> "$(git rev-parse --show-toplevel)/stub.log"`;
  // .github/ is ignored (unless STUB_CI_IGNORE=none); everything else is visible.
  exe(join(dir, "genesis/orchestrator/ci-ignore.mjs"),
    'import {readFileSync} from "node:fs"; const keep = process.env.STUB_CI_IGNORE === "none"; process.stdout.write(readFileSync(0,"utf8").split("\\n").filter(p => keep || !p.startsWith(".github/")).join("\\n"));');
  exe(join(dir, "genesis/orchestrator/attested-list.mjs"), 'process.stdout.write("a.txt\\n");\n');
  // Selection lines (SELECT, LIST, ORDINARY) are the machinery under test; every other line is an act
  // the push performed, compared between arms. The read selector does what STUB_SELECT says, the listing
  // what STUB_LIST says, the ordinary selector prints STUB_ORDINARY (and, as the real runner would under
  // add, its own addition "gamma": the hook must take additions once, so it must ask with add off).
  // A gate run is logged and exits STUB_GATE_RC, after the runner's own preflight, which it runs unless
  // the hook already did (GATE_PREFLIGHT_DONE=1), as gate-runner.mjs does.
  exe(join(dir, "genesis/orchestrator/gate-runner.mjs"), `import {appendFileSync, readFileSync} from "node:fs";
const a = process.argv.slice(2);
const out = lines => { for (const line of lines) console.log(line); process.exit(0); };
if (a.includes("--read-select-only")) {
  appendFileSync("stub.log", "SELECT " + process.env.GATE_READ_SELECT + "\\n");
  readFileSync(0, "utf8");
  const how = process.env.STUB_SELECT || "ok";
  if (how === "exit") process.exit(3);
  if (how === "signal") process.kill(process.pid, "SIGKILL");
  if (how === "garbage") out(["alpha", "[gate] not a project name", "read-select-end 2"]);
  if (how === "unknown") out(["zeta", "read-select-end 1"]);
  if (how === "one-unknown") out(["alpha", "zeta", "read-select-end 2"]);
  if (how === "truncated") { process.stdout.write("alph"); process.exit(0); }
  if (how === "unterminated") out(["alpha"]);
  if (how === "miscounted") out(["alpha", "read-select-end 2"]);
  if (how === "duplicates") out(["alpha", "alpha", "read-select-end 2"]);
  // A hang never returns: a timer keeps the process alive past any deadline the hook sets.
  if (how === "hang") await new Promise(() => setTimeout(() => {}, 600000));
  if (how === "flood") out([...Array(9999).fill("longname-padding-x"), "read-select-end 9999"]);
  if (how === "count-30") out(["alpha", "read-select-end " + "9".repeat(30)]);
  if (how === "count-negative") out(["alpha", "read-select-end -1"]);
  if (how === "count-octal") out([...Array(8).fill("alpha"), "read-select-end 08"]);
  if (how === "count-empty") out(["alpha", "read-select-end "]);
  out(["alpha", "read-select-end 1"]);
}
if (a.includes("--list")) {
  appendFileSync("stub.log", "LIST\\n");
  const how = process.env.STUB_LIST || "ok";
  if (how === "exit") process.exit(2);
  if (how === "garbage") out(["registry unavailable"]);
  if (how === "hang") await new Promise(() => setTimeout(() => {}, 600000));
  out(["longname-padding-x\\t.\\tjust:gate", "alpha\\t.\\tjust:gate", "beta\\t.\\tjust:gate", "gamma\\t.\\tjust:gate"]);
}
if (a.includes("--changed-file-list")) {
  appendFileSync("stub.log", "ORDINARY " + process.env.GATE_READ_SELECT + "\\n");
  readFileSync(0, "utf8");
  const names = (process.env.STUB_ORDINARY || "").split(" ").filter(Boolean);
  if (process.env.GATE_READ_SELECT === "add") names.push("gamma");
  out(names);
}
if (a.includes("--on-red")) process.exit(0);
if (process.env.GATE_PREFLIGHT_DONE !== "1") {
  appendFileSync("stub.log", "RUNNER-PREFLIGHT " + a.join(" ") + "\\n");
  if (process.env.STUB_PREFLIGHT_RC && process.env.STUB_PREFLIGHT_RC !== "0") process.exit(1);
}
appendFileSync("stub.log", "GATE " + a.join(" ") + "\\n");
process.exit(Number(process.env.STUB_GATE_RC || 0));
`);
  exe(join(dir, "genesis/orchestrator/gate-preflight.mjs"), `import {appendFileSync} from "node:fs";
const a = process.argv.slice(2);
if (a.includes("--on-red")) { console.log("continue"); process.exit(0); }
appendFileSync("stub.log", "PREFLIGHT " + a.join(" ") + "\\n");
// The seconds checks every push runs (fleet roll, doc cut, ...) pass; the selection's preflight obeys STUB_PREFLIGHT_RC.
process.exit(a[0] === "--projects" ? Number(process.env.STUB_PREFLIGHT_RC || 0) : 0);
`);
  exe(join(dir, "genesis/orchestrator/gate-live.mjs"), "process.exit(1);\n");
  exe(join(dir, "genesis/orchestrator/landing-intent.mjs"), "process.exit(0);\n");
  exe(join(dir, "genesis/orchestrator/scripts/t2-receipt.sh"), `#!/usr/bin/env bash\nexit 0\n`);
  exe(join(dir, "genesis/orchestrator/rust-style.sh"), `#!/usr/bin/env bash\nexit 0\n`);
  exe(join(dir, "genesis/agentic/bin/berth"), `#!/usr/bin/env bash\nexit 1\n`);
  exe(join(dir, ".claude/scripts/dependabot-paydown.py"), "");
  exe(join(dir, ".claude/scripts/epr-meta-git-gate.py"),
    'import os, sys\nopen("stub.log", "a").write("COMPOSE\\n")\nsys.exit(int(os.environ.get("STUB_COMPOSE_RC", "0")))\n');
  exe(join(dir, "genesis/orchestrator/handover-record.mjs"),
    'import {appendFileSync} from "node:fs"; appendFileSync("stub.log", "HANDOVER " + process.argv.slice(2).join(" ") + "\\n");\n');
  // The hook prepends PNPM_HOME to PATH; the push sets it here so no device pnpm shadows this stub.
  exe(join(dir, "bin/pnpm"), `#!/usr/bin/env bash\n${log.replace('"$*"', '"PNPM $*"')}\n`);
  exe(join(dir, "bin/cargo"), "#!/usr/bin/env bash\nexit 0\n");
  exe(join(dir, "bin/pgrep"), "#!/usr/bin/env bash\nexit 1\n");
  return { dir, git };
}

async function push(fx, from, env, dest = "refs/heads/topic") {
  const head = fx.git("rev-parse", "HEAD");
  const child = spawn("bash", [join(fx.dir, ".husky/pre-push.bash"), "origin", "https://example.invalid/r.git"], {
    cwd: fx.dir,
    timeout: 90000,
    env: {
      ...cleanEnv,
      PATH: `${join(fx.dir, "bin")}:${cleanEnv.PATH}`,
      PNPM_HOME: join(fx.dir, "bin"),
      BRIT_BUILD_REF_BIN: "/nonexistent/brit-build-ref",
      ELOHIM_DEVICE_KEY_FILE: join(fx.dir, "no-device-key"),
      EPR_BIN: "/nonexistent/epr",
      GATE_READING: "off",
      BERTH_PREPUSH_TTL_S: "30",
      ...env,
    },
  });
  const r = { stdout: "", stderr: "" };
  for (const stream of ["stdout", "stderr"]) child[stream].setEncoding("utf8").on("data", text => { r[stream] += text; });
  child.stdin.on("error", () => {}); // a hook that refuses before reading its refs closes this pipe
  child.stdin.end(`refs/heads/topic ${head} ${dest} ${from}\n`);
  [r.status, r.signal] = await once(child, "close");
  const logPath = join(fx.dir, "stub.log");
  const log = existsSync(logPath) ? readFileSync(logPath, "utf8") : "";
  rmSync(logPath, { force: true });
  const gates = (log.match(/^GATE --target (\S+)/gm) || []).map(l => l.split(" ").at(-1));
  // What the push did, without the selection machinery itself.
  const acts = log.split("\n").filter(l => l && !/^(SELECT|LIST|ORDINARY) /.test(l) && l !== "LIST");
  return { status: r.status, signal: r.signal, out: r.stdout + r.stderr, stderr: r.stderr, log, gates, acts };
}

const LINE = /\[pre-push\] read-select: selector exited (\d+)[^\n]*; no additions/g;

function commit(fx, paths) {
  const from = fx.git("rev-parse", "HEAD");
  for (const path of paths) exe(join(fx.dir, path), `observed ${from}\n`);
  fx.git("add", ...paths);
  fx.git("commit", "-qm", "change");
  return from;
}

const FAILURES = [
  ["exit", {}, "3"], ["signal", {}, "137"], ["garbage", {}, "0"], ["unknown", {}, "0"],
  ["one-unknown", {}, "0"], ["truncated", {}, "0"], ["unterminated", {}, "0"], ["miscounted", {}, "0"],
  ["ok", { STUB_LIST: "exit" }, "0"], ["ok", { STUB_LIST: "garbage" }, "0"],
  // Bounded: a selector past the deadline, one past the 64 KiB cap, a listing past the deadline.
  ["hang", { GATE_READ_SELECT_DEADLINE_S: "2" }, "124"], ["flood", {}, null],
  ["ok", { STUB_LIST: "hang", GATE_READ_SELECT_DEADLINE_S: "2" }, "0"],
  // The count fails closed: an overflowing, negative, octal-looking or empty count adds nothing.
  ["count-30", {}, "0"], ["count-negative", {}, "0"], ["count-octal", {}, "0"], ["count-empty", {}, "0"],
];

// Each arm's verdict, compared: exit, the gates in order, and every check the push invoked.
function same(a, b, what) {
  assert.equal(a.status, b.status, `${what}: exit\n--- add\n${a.out}\n--- off\n${b.out}`);
  assert.deepEqual(a.gates, b.gates, `${what}: gates\n${a.log}\n---\n${b.log}`);
  assert.deepEqual(a.acts, b.acts, `${what}: checks invoked\n${a.log}\n---\n${b.log}`);
}

const VERDICTS = [
  ["green", {}],
  ["the gate red", { STUB_GATE_RC: "1" }],
  ["preflight refusing", { STUB_PREFLIGHT_RC: "1" }],
  ["compose refusing", { STUB_COMPOSE_RC: "1" }],
];

for (const [scenario, paths, dest, ordinary] of [
  ["an all-ignored range", [IGNORED], "refs/heads/topic", ""],
  ["a range with an ordinary selection", ["src/visible.txt"], "refs/heads/topic", "beta"],
  ["a hand-over", [IGNORED], "refs/heads/self/topic", ""],
]) {
  test(`union: ${scenario} under add equals off with the addition ordinarily selected`, async t => {
    const fx = fixture(t);
    const from = commit(fx, paths);
    const fxs = lanes(t, fx);
    // Off, arranged so the ORDINARY selector names alpha (a visible path where the range is all-ignored).
    const asOrdinary = { GATE_READ_SELECT: "off", STUB_CI_IGNORE: "none", STUB_ORDINARY: `${ordinary} alpha`.trim() };
    await inLanes(VERDICTS, LANES, async ([verdict, env], lane) => {
      const fx = fxs[lane];
      const add = await push(fx, from, { GATE_READ_SELECT: "add", STUB_ORDINARY: ordinary, ...env }, dest);
      const off = await push(fx, from, { ...asOrdinary, ...env }, dest);
      same(add, off, `${scenario}, ${verdict}`);
      assert.match(add.log, /^SELECT add$/m, add.log);
      assert.doesNotMatch(add.log, /^ORDINARY add$/m, `the ordinary selector is asked with add off\n${add.log}`);
      assert.equal([...add.stderr.matchAll(LINE)].length, 0, add.stderr);
      if (dest.includes("/self/")) {
        assert.deepEqual(add.gates, [], add.log);
        // A refused hand-over writes no record; an unrefused one posts the addition as a miss.
        const refused = env.STUB_PREFLIGHT_RC || env.STUB_COMPOSE_RC;
        if (refused) assert.notEqual(add.status, 0, add.out);
        else assert.match(add.log, /^HANDOVER .*--projects alpha ?$/m, `a hand-over posts the addition as a miss\n${add.log}`);
      } else if (verdict === "green") {
        assert.deepEqual(add.gates, ordinary ? [ordinary, "alpha"] : ["alpha"], add.log);
        assert.equal(add.status, 0, add.out);
      }
      // Off with nothing ordinarily selected is what add would be without the addition.
      if (verdict === "green" && !ordinary && !dest.includes("/self/")) {
        const bare = await push(fx, from, { GATE_READ_SELECT: "off", ...env }, dest);
        assert.deepEqual(bare.gates, [], bare.log);
        assert.equal(bare.status, 0, bare.out);
      }
    });
  });
}

test("union: duplicates collapse, and an addition already selected changes nothing", async t => {
  const fx = fixture(t);
  const from = commit(fx, ["src/visible.txt"]);
  const dup = await push(fx, from, { GATE_READ_SELECT: "add", STUB_SELECT: "duplicates" });
  same(dup, await push(fx, from, { GATE_READ_SELECT: "off", STUB_ORDINARY: "alpha" }), "duplicates");
  assert.deepEqual(dup.gates, ["alpha"], dup.log);
  const already = await push(fx, from, { GATE_READ_SELECT: "add", STUB_ORDINARY: "alpha beta" });
  same(already, await push(fx, from, { GATE_READ_SELECT: "off", STUB_ORDINARY: "alpha beta" }), "already selected");
  assert.deepEqual(already.gates, ["alpha", "beta"], already.log);
});

for (const [scenario, paths, focused] of [
  ["an all-ignored range", [IGNORED], false],
  ["a focused-only range", [IGNORED, FOCUSED], true],
  ["a range with an ordinary selection", ["src/visible.txt"], false],
]) {
  test(`${scenario}: shadow, and a failed or untrusted selector, are exactly off`, async t => {
    const fx = fixture(t);
    const from = commit(fx, paths);
    const fxs = lanes(t, fx);
    // beta is the ordinary selection wherever off consults it; a focused-only push never does.
    const base = { STUB_ORDINARY: "beta" };
    const off = await push(fx, from, { GATE_READ_SELECT: "off", ...base });
    assert.equal(off.status, 0, off.out);
    assert.doesNotMatch(off.log, /^(SELECT|LIST) /m, off.log);
    assert.equal(off.log.includes("PNPM run elohim-agent:test"), focused, off.log);
    assert.deepEqual(off.gates, paths.includes("src/visible.txt") ? ["beta"] : [], off.log);
    // A caller's exported FOCUSED_ONLY is not the hook's: off selects as before.
    same(await push(fx, from, { GATE_READ_SELECT: "off", FOCUSED_ONLY: "1", ...base }), off, "off with FOCUSED_ONLY exported");

    const shadow = await push(fx, from, { GATE_READ_SELECT: "shadow", ...base });
    same(shadow, off, "shadow");
    assert.match(shadow.log, /^SELECT shadow$/m, shadow.log);
    assert.equal([...shadow.stderr.matchAll(LINE)].length, 0, shadow.stderr);

    if (focused) {
      // A focused-only push's ordinary selection is the focused check; the addition joins it.
      const add = await push(fx, from, { GATE_READ_SELECT: "add", ...base });
      assert.equal(add.status, 0, add.out);
      assert.deepEqual(add.gates, ["alpha"], add.log);
      assert.ok(add.log.includes("PNPM run elohim-agent:test"), add.log);
    }

    const failures = ["shadow", "add"].flatMap(mode => FAILURES.map(failure => [mode, ...failure]));
    await inLanes(failures, LANES, async ([mode, how, env, code], lane) => {
      const r = await push(fxs[lane], from, { GATE_READ_SELECT: mode, STUB_SELECT: how, ...base, ...env });
      const what = `${mode}/${how}${env.STUB_LIST ? `/list-${env.STUB_LIST}` : ""}`;
      assert.match(r.log, new RegExp(`^SELECT ${mode}$`, "m"), `${what}: the selector was asked\n${r.log}`);
      same(r, off, what);
      const lines = [...r.stderr.matchAll(LINE)];
      assert.equal(lines.length, 1, `${what}: one line on stderr\n${r.stderr}`);
      if (code !== null) assert.equal(lines[0][1], code, `${what}: the line names the exit\n${r.stderr}`);
    });
  });
}
