// GATE_READ_SELECT at the hook's two early returns (.husky/pre-push.bash read_select_empty), driven
// through the WHOLE real hook in a throwaway repository whose gate runner, preflight, compose check and
// berth are stubs. Shadow decides nothing. Add takes the selector's names only whole: exit 0, a last
// line `read-select-end N` counting them, every name in `gate-runner.mjs --list`. Any failure (a
// non-zero exit, a signal, punctuated or name-shaped garbage, a truncated or miscounted list, one
// unknown name among valid ones, a failed or garbled listing) adds nothing, prints one stderr line,
// and keeps off's exit and gates. Additions taken at an early return run their gates and nothing else:
// the preflight and the compose check off skipped stay skipped, so only an added gate's red can red.
import { test } from "node:test";
import assert from "node:assert/strict";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const ROOT = fileURLToPath(new URL("../../", import.meta.url));
const ZERO = "0".repeat(40);
const IGNORED = ".github/read-select.txt";
const FOCUSED = "elohim/sdk/domains/elohim-agent/read-select.txt";

const cleanEnv = Object.fromEntries(
  Object.entries(process.env).filter(([k]) =>
    (!k.startsWith("GIT_") || k.startsWith("GIT_CONFIG_")) &&
    !["HUSKY", "GATE_LANDING_INTENT", "GATE_ON_RED", "GATE_LIVE_RUN", "GATE_READ_SELECT", "LANDING_INTENT",
      "PUSH_IS_HANDOVER", "RUST_STYLE_SHADOW_V2", "RUN_SWEETTEST", "SKIP_SWEETTEST", "PNPM_HOME"].includes(k)),
);
Object.assign(cleanEnv, { GIT_CONFIG_NOSYSTEM: "1", GIT_CONFIG_GLOBAL: "/dev/null" });

const exe = (path, text) => {
  mkdirSync(join(path, ".."), { recursive: true });
  writeFileSync(path, text);
  chmodSync(path, 0o755);
};

function fixture(t) {
  const dir = mkdtempSync(join(tmpdir(), "read-select-hook-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const git = (...a) => {
    const r = spawnSync("git", a, { cwd: dir, env: cleanEnv, encoding: "utf8" });
    assert.equal(r.status, 0, r.stderr);
    return r.stdout.trim();
  };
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
  // .github/ is ignored; everything else is visible.
  exe(join(dir, "genesis/orchestrator/ci-ignore.mjs"),
    'import {readFileSync} from "node:fs"; process.stdout.write(readFileSync(0,"utf8").split("\\n").filter(p => !p.startsWith(".github/")).join("\\n"));');
  exe(join(dir, "genesis/orchestrator/attested-list.mjs"), 'process.stdout.write("a.txt\\n");\n');
  // The selector does what STUB_SELECT says, the listing what STUB_LIST says; any other
  // invocation is a gate run, logged, exiting STUB_GATE_RC.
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
  out(["alpha", "read-select-end 1"]);
}
if (a.includes("--list")) {
  appendFileSync("stub.log", "LIST\\n");
  const how = process.env.STUB_LIST || "ok";
  if (how === "exit") process.exit(2);
  if (how === "garbage") out(["registry unavailable"]);
  out(["alpha\\t.\\tjust:gate", "beta\\t.\\tjust:gate"]);
}
if (a.includes("--changed-file-list") || a.includes("--on-red")) process.exit(0);
appendFileSync("stub.log", "GATE " + a.join(" ") + "\\n");
process.exit(Number(process.env.STUB_GATE_RC || 0));
`);
  exe(join(dir, "genesis/orchestrator/gate-preflight.mjs"), `import {appendFileSync} from "node:fs";
const a = process.argv.slice(2);
if (a.includes("--on-red")) { console.log("continue"); process.exit(0); }
// The seconds checks every push runs (fleet roll, doc cut, ...) pass; the selection's preflight is logged.
if (a[0] !== "--projects") process.exit(0);
appendFileSync("stub.log", "PREFLIGHT " + a.join(" ") + "\\n");
process.exit(Number(process.env.STUB_PREFLIGHT_RC || 0));
`);
  exe(join(dir, "genesis/orchestrator/gate-live.mjs"), "process.exit(1);\n");
  exe(join(dir, "genesis/orchestrator/landing-intent.mjs"), "process.exit(0);\n");
  exe(join(dir, "genesis/orchestrator/scripts/t2-receipt.sh"), `#!/usr/bin/env bash\nexit 0\n`);
  exe(join(dir, "genesis/orchestrator/rust-style.sh"), `#!/usr/bin/env bash\nexit 0\n`);
  exe(join(dir, "genesis/agentic/bin/berth"), `#!/usr/bin/env bash\nexit 1\n`);
  exe(join(dir, ".claude/scripts/dependabot-paydown.py"), "");
  exe(join(dir, ".claude/scripts/epr-meta-git-gate.py"),
    'import os, sys\nopen("stub.log", "a").write("COMPOSE\\n")\nsys.exit(int(os.environ.get("STUB_COMPOSE_RC", "0")))\n');
  exe(join(dir, "genesis/orchestrator/handover-record.mjs"), "process.exit(0);\n");
  // The hook prepends PNPM_HOME to PATH; the push sets it here so no device pnpm shadows this stub.
  exe(join(dir, "bin/pnpm"), `#!/usr/bin/env bash\n${log.replace('"$*"', '"PNPM $*"')}\n`);
  exe(join(dir, "bin/cargo"), "#!/usr/bin/env bash\nexit 0\n");
  exe(join(dir, "bin/pgrep"), "#!/usr/bin/env bash\nexit 1\n");
  return { dir, git };
}

function push(fx, from, env, dest = "refs/heads/topic") {
  const head = fx.git("rev-parse", "HEAD");
  const r = spawnSync("bash", [join(fx.dir, ".husky/pre-push.bash"), "origin", "https://example.invalid/r.git"], {
    cwd: fx.dir,
    input: `refs/heads/topic ${head} ${dest} ${from}\n`,
    encoding: "utf8",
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
  const logPath = join(fx.dir, "stub.log");
  const log = existsSync(logPath) ? readFileSync(logPath, "utf8") : "";
  rmSync(logPath, { force: true });
  const gates = (log.match(/^GATE --target (\S+)/gm) || []).map(l => l.split(" ").at(-1));
  return { status: r.status, signal: r.signal, out: r.stdout + r.stderr, stderr: r.stderr, log, gates };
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
];

for (const [scenario, paths, focused] of [
  ["every change is .ci-ignore'd", [IGNORED], false],
  ["only the elohim-agent focused check is owed", [IGNORED, FOCUSED], true],
]) {
  test(`${scenario}: a failed or untrusted selector adds nothing and keeps off's exit`, t => {
    const fx = fixture(t);
    const from = commit(fx, paths);

    const off = push(fx, from, { GATE_READ_SELECT: "off" });
    assert.equal(off.status, 0, off.out);
    assert.doesNotMatch(off.log, /^(SELECT|LIST|PREFLIGHT|COMPOSE)/m, off.log);
    assert.deepEqual(off.gates, [], off.log);
    assert.equal(off.log.includes("PNPM run elohim-agent:test"), focused, off.log);

    // The healthy selector names alpha in both modes: shadow discards it, add runs it.
    const shadow = push(fx, from, { GATE_READ_SELECT: "shadow" });
    assert.equal(shadow.status, 0, shadow.out);
    assert.deepEqual(shadow.gates, [], shadow.log);
    assert.equal([...shadow.stderr.matchAll(LINE)].length, 0, shadow.stderr);
    const healthy = push(fx, from, { GATE_READ_SELECT: "add" });
    assert.equal(healthy.status, 0, healthy.out);
    assert.deepEqual(healthy.gates, ["alpha"], healthy.log);

    for (const mode of ["shadow", "add"]) {
      for (const [how, env, code] of FAILURES) {
        const r = push(fx, from, { GATE_READ_SELECT: mode, STUB_SELECT: how, ...env });
        const what = `${mode}/${how}${env.STUB_LIST ? `/list-${env.STUB_LIST}` : ""}`;
        assert.match(r.log, new RegExp(`^SELECT ${mode}$`, "m"), `${what}: the selector was asked\n${r.log}`);
        assert.equal(r.status, off.status, `${what}: exit\n${r.out}`);
        assert.deepEqual(r.gates, off.gates, `${what}: gates\n${r.log}`);
        assert.equal(r.log.includes("PNPM run elohim-agent:test"), focused, `${what}: focused check\n${r.log}`);
        assert.doesNotMatch(r.log, /^(PREFLIGHT|COMPOSE)/m, `${what}: off's skipped checks stay skipped\n${r.log}`);
        const lines = [...r.stderr.matchAll(LINE)];
        assert.equal(lines.length, 1, `${what}: one line on stderr\n${r.stderr}`);
        assert.equal(lines[0][1], code, `${what}: the line names the exit\n${r.stderr}`);
      }
    }
  });
}

test("additions at an early return run their gates and none of the checks off skipped", t => {
  const fx = fixture(t);
  const from = commit(fx, [IGNORED]);
  // Preflight and the compose check would both refuse, had they run.
  const refusing = { STUB_PREFLIGHT_RC: "1", STUB_COMPOSE_RC: "1" };
  const off = push(fx, from, { GATE_READ_SELECT: "off", ...refusing });
  assert.equal(off.status, 0, off.out);
  const green = push(fx, from, { GATE_READ_SELECT: "add", ...refusing });
  assert.equal(green.status, 0, green.out);
  assert.deepEqual(green.gates, ["alpha"], green.log);
  assert.doesNotMatch(green.log, /^(PREFLIGHT|COMPOSE)/m, green.log);
  const red = push(fx, from, { GATE_READ_SELECT: "add", ...refusing, STUB_GATE_RC: "1" });
  assert.notEqual(red.status, 0, "only the added gate's red reds the push");
  assert.deepEqual(red.gates, ["alpha"], red.log);
  assert.doesNotMatch(red.log, /^(PREFLIGHT|COMPOSE)/m, red.log);
  assert.match(red.out, /Failed: alpha/, red.out);

  // Where off does not return early, nothing about the non-project checks changes.
  const visible = commit(fx, ["src/visible.txt"]);
  for (const mode of ["off", "add"]) {
    const r = push(fx, visible, { GATE_READ_SELECT: mode, STUB_COMPOSE_RC: "1" });
    assert.notEqual(r.status, 0, `${mode}: the compose check refuses an ordinary push\n${r.out}`);
    assert.match(r.log, /^COMPOSE$/m, r.log);
    assert.doesNotMatch(r.log, /^SELECT/m, `${mode}: no early return, no early selector\n${r.log}`);
  }
});

test("a hand-over takes no additions: it runs no project gate", t => {
  const fx = fixture(t);
  const from = commit(fx, [IGNORED]);
  const dest = "refs/heads/self/topic";
  const off = push(fx, from, { GATE_READ_SELECT: "off" }, dest);
  assert.equal(off.status, 0, off.out);
  for (const env of [{ STUB_PREFLIGHT_RC: "0" }, { STUB_PREFLIGHT_RC: "1", STUB_COMPOSE_RC: "1" }]) {
    const r = push(fx, from, { GATE_READ_SELECT: "add", ...env }, dest);
    assert.equal(r.status, off.status, r.out);
    assert.deepEqual(r.gates, [], r.log);
    assert.doesNotMatch(r.log, /^(PREFLIGHT|COMPOSE)/m, r.log);
    assert.match(r.stderr, /read-select: a hand-over runs no project gate; not added: alpha/, r.stderr);
  }
});
