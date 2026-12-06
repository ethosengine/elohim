// GATE_READ_SELECT at the hook's two early returns (.husky/pre-push.bash read_select_empty): a
// selector that fails adds nothing and never turns a push red. Driven through the WHOLE real hook in
// a throwaway repository whose gate runner, preflight and berth are stubs. For each failure (a
// non-zero exit, a death by signal, output that is not project names) under shadow and under add, the
// push's exit and the gates it runs are exactly what off gives, and one stderr line names the failure.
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
  // The selector does what STUB_SELECT says; any other invocation is a gate run, logged.
  exe(join(dir, "genesis/orchestrator/gate-runner.mjs"), `import {appendFileSync, readFileSync} from "node:fs";
const a = process.argv.slice(2);
if (a.includes("--read-select-only")) {
  appendFileSync("stub.log", "SELECT " + process.env.GATE_READ_SELECT + "\\n");
  readFileSync(0, "utf8");
  const how = process.env.STUB_SELECT || "ok";
  if (how === "exit") process.exit(3);
  if (how === "signal") process.kill(process.pid, "SIGKILL");
  if (how === "garbage") { console.log("alpha"); console.log("[gate] not a project name"); process.exit(0); }
  if (process.env.GATE_READ_SELECT === "add") console.log("alpha");
  process.exit(0);
}
if (a.includes("--changed-file-list") || a.includes("--on-red")) process.exit(0);
appendFileSync("stub.log", "GATE " + a.join(" ") + "\\n");
`);
  exe(join(dir, "genesis/orchestrator/gate-preflight.mjs"), `const a = process.argv.slice(2);
if (a.includes("--on-red")) console.log("continue");
process.exit(0);
`);
  exe(join(dir, "genesis/orchestrator/gate-live.mjs"), "process.exit(1);\n");
  exe(join(dir, "genesis/orchestrator/landing-intent.mjs"), "process.exit(0);\n");
  exe(join(dir, "genesis/orchestrator/scripts/t2-receipt.sh"), `#!/usr/bin/env bash\nexit 0\n`);
  exe(join(dir, "genesis/orchestrator/rust-style.sh"), `#!/usr/bin/env bash\nexit 0\n`);
  exe(join(dir, "genesis/agentic/bin/berth"), `#!/usr/bin/env bash\nexit 1\n`);
  exe(join(dir, ".claude/scripts/dependabot-paydown.py"), "");
  exe(join(dir, ".claude/scripts/epr-meta-git-gate.py"), "");
  // The hook prepends PNPM_HOME to PATH; the push sets it here so no device pnpm shadows this stub.
  exe(join(dir, "bin/pnpm"), `#!/usr/bin/env bash\n${log.replace('"$*"', '"PNPM $*"')}\n`);
  exe(join(dir, "bin/cargo"), "#!/usr/bin/env bash\nexit 0\n");
  exe(join(dir, "bin/pgrep"), "#!/usr/bin/env bash\nexit 1\n");
  return { dir, git };
}

function push(fx, from, env) {
  const head = fx.git("rev-parse", "HEAD");
  const r = spawnSync("bash", [join(fx.dir, ".husky/pre-push.bash"), "origin", "https://example.invalid/r.git"], {
    cwd: fx.dir,
    input: `refs/heads/topic ${head} refs/heads/topic ${from}\n`,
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

for (const [scenario, paths, focused] of [
  ["every change is .ci-ignore'd", [IGNORED], false],
  ["only the elohim-agent focused check is owed", [IGNORED, FOCUSED], true],
]) {
  test(`${scenario}: a failed selector adds nothing and keeps off's exit`, t => {
    const fx = fixture(t);
    const from = fx.git("rev-parse", "HEAD");
    for (const path of paths) exe(join(fx.dir, path), "observed\n");
    fx.git("add", ...paths);
    fx.git("commit", "-qm", "change");

    const off = push(fx, from, { GATE_READ_SELECT: "off" });
    assert.equal(off.status, 0, off.out);
    assert.doesNotMatch(off.log, /^SELECT/m, off.log);
    assert.deepEqual(off.gates, [], off.log);
    assert.equal(off.log.includes("PNPM run elohim-agent:test"), focused, off.log);

    // The healthy selector: shadow adds nothing, add runs what it names (so the cases below are not vacuous).
    const healthy = push(fx, from, { GATE_READ_SELECT: "add" });
    assert.equal(healthy.status, 0, healthy.out);
    assert.deepEqual(healthy.gates, ["alpha"], healthy.log);

    for (const mode of ["shadow", "add"]) {
      for (const [how, code] of [["exit", "3"], ["signal", "137"], ["garbage", "0"]]) {
        const r = push(fx, from, { GATE_READ_SELECT: mode, STUB_SELECT: how });
        const what = `${mode}/${how}`;
        assert.match(r.log, new RegExp(`^SELECT ${mode}$`, "m"), `${what}: the selector was asked\n${r.log}`);
        assert.equal(r.status, off.status, `${what}: exit\n${r.out}`);
        assert.deepEqual(r.gates, off.gates, `${what}: gates\n${r.log}`);
        assert.equal(r.log.includes("PNPM run elohim-agent:test"), focused, `${what}: focused check\n${r.log}`);
        const lines = [...r.stderr.matchAll(LINE)];
        assert.equal(lines.length, 1, `${what}: one line on stderr\n${r.stderr}`);
        assert.equal(lines[0][1], code, `${what}: the line names the exit\n${r.stderr}`);
      }
    }
  });
}
