// D2 — measure.sh syntax + dry-run behavior for the two defects found during the live rung
// H run (2026-09-25): the feature-path grammar mismatch with build-stage-task.mjs's --feature
// (which resolves against genesis/a2o, the `just test mesh` grammar) and the honest resource
// bound (the household stand-in's real cgroup ceiling, not the stage builder's understating
// 2000m/2GiB defaults). Kept as a plain node:test spawning bash -n / MEASURE_DRY_RUN=1 runs —
// measure.sh has no other test coverage, and the a2o habit checks the live chain, not the
// script's own argument handling.
import test from "node:test";
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { readFileSync, mkdtempSync, mkdirSync, writeFileSync, chmodSync, rmSync } from "node:fs";
import { dirname, resolve, join } from "node:path";
import { fileURLToPath } from "node:url";
import { tmpdir } from "node:os";

const HERE = dirname(fileURLToPath(import.meta.url));
const MEASURE_SH = resolve(HERE, "measure.sh");
const REPO_ROOT = resolve(HERE, "..", "..", "..");
// A delegable lane (no processControl, no /proc reads). accountable-correction was the baseline
// until round 2 (2026-09-27): its helpers read a household process's /proc/<pid>/environ, which
// the guest UID cannot, and measure.sh now refuses it before submit.
const FEATURE_A2O_RELATIVE = "features/dataplane/doorway-fixture-readiness.feature";
const FEATURE_GENESIS_A2O_PREFIXED = `genesis/a2o/${FEATURE_A2O_RELATIVE}`;
const FEATURE_REPO_ABSOLUTE = resolve(REPO_ROOT, "genesis/a2o", FEATURE_A2O_RELATIVE);

// Mirrors measure.sh's own derive_cpu_millis/derive_memory_bytes so the expectation tracks
// whatever THIS host's cgroup actually declares, rather than hardcoding a value that would
// only hold on the one pod the defect was found on.
function expectedCgroupBounds() {
  const cgroupLine = readFileSync("/proc/self/cgroup", "utf8")
    .split("\n")
    .find((line) => line.startsWith("0:"));
  const cgroupPath = cgroupLine.split(":")[2];
  const cpuMax = readFileSync(`/sys/fs/cgroup${cgroupPath}/cpu.max`, "utf8").trim().split(/\s+/);
  const [quota, period] = cpuMax;
  const cpuMillis =
    quota === "max"
      ? Number(execFileSync("nproc").toString().trim()) * 1000
      : Math.floor((Number(quota) * 1000) / Number(period));
  const memValue = readFileSync(`/sys/fs/cgroup${cgroupPath}/memory.max`, "utf8").trim();
  const memoryBytes =
    memValue === "max"
      ? Number(
          readFileSync("/proc/meminfo", "utf8")
            .split("\n")
            .find((line) => line.startsWith("MemTotal:"))
            .match(/(\d+)/)[1],
        ) * 1024
      : Number(memValue);
  return { cpuMillis, memoryBytes };
}

function runDry(args, extraEnv = {}) {
  return execFileSync("bash", [MEASURE_SH, ...args], {
    cwd: REPO_ROOT,
    env: { ...process.env, MEASURE_DRY_RUN: "1", ...extraEnv },
    encoding: "utf8",
  });
}

test("measure.sh parses cleanly", () => {
  execFileSync("bash", ["-n", MEASURE_SH]);
});

test("dry-run derives the task bound from this pod's real cgroup ceiling, not the builder's own understating defaults", () => {
  const { cpuMillis, memoryBytes } = expectedCgroupBounds();
  const output = runDry([FEATURE_GENESIS_A2O_PREFIXED, "--on", "jessica"]);
  assert.match(output, new RegExp(`--cpu-millis ${cpuMillis} --memory-bytes ${memoryBytes}\\b`));
  assert.match(
    output,
    new RegExp(`task bound: cpu-millis=${cpuMillis} \\(cgroup\\) memory-bytes=${memoryBytes} \\(cgroup\\)`),
  );
});

test("an explicit MEASURE_CPU_MILLIS/MEASURE_MEMORY_BYTES/MEASURE_TIMEOUT_SECONDS overrides the cgroup derivation and is labelled env", () => {
  const output = runDry([FEATURE_GENESIS_A2O_PREFIXED, "--on", "jessica"], {
    MEASURE_CPU_MILLIS: "4000",
    MEASURE_MEMORY_BYTES: "1000000",
    MEASURE_TIMEOUT_SECONDS: "900",
  });
  assert.match(output, /--cpu-millis 4000 --memory-bytes 1000000 --timeout-seconds 900\b/);
  assert.match(
    output,
    /task bound: cpu-millis=4000 \(env\) memory-bytes=1000000 \(env\) timeout-seconds=900 \(env\)/,
  );
});

test("genesis/a2o-prefixed, a2o-relative and repo-root-absolute feature paths all resolve to the same --feature line", () => {
  const expected = new RegExp(`--feature ${FEATURE_A2O_RELATIVE.replace(/[.]/g, "\\.")}\\b`);
  for (const form of [FEATURE_GENESIS_A2O_PREFIXED, FEATURE_A2O_RELATIVE, FEATURE_REPO_ABSOLUTE]) {
    const output = runDry([form, "--on", "jessica"]);
    assert.match(output, expected, `feature form '${form}' did not print the expected --feature line`);
  }
});

test("a nonexistent feature path refuses exit 2 before printing anything else", () => {
  assert.throws(
    () => runDry(["genesis/a2o/features/dataplane/does-not-exist-measure-test.feature"]),
    (error) => {
      assert.equal(error.status, 2);
      assert.match(error.stderr.toString(), /feature path does not exist/);
      // Refuses before the env block / chmod capacity lines print anything to stdout.
      assert.equal(error.stdout.toString(), "");
      return true;
    },
  );
});

// The guest capacity grant is more than the reports_dir + three runtime-config.toml
// (D2-follow-up, live rung H runs 2 & 3, 2026-09-25): the household `test mesh` lane's inner
// run REWRITES pre-existing, root-owned files under genesis/a2o/reports/ every pass. A
// world-writable reports_dir does not make an existing file inside it writable — opening an
// existing file for write needs the write bit on the FILE itself. MEASURE_REPORTS_DIR lets
// this test point the check at a disposable temp dir instead of the real repo's reports_dir.
function assertCapacityGrantCoversRewrittenFile(filename) {
  const tempReports = mkdtempSync(join(tmpdir(), "measure-reports-"));
  chmodSync(tempReports, 0o777);
  const blockedPath = join(tempReports, filename);
  writeFileSync(blockedPath, "// stand-in for a root-owned file the lane rewrites\n", {
    mode: 0o644,
  });
  const chmodLine = new RegExp(`chmod o\\+w ${blockedPath.replace(/[.]/g, "\\.")}\\b`);

  try {
    assert.throws(
      () => runDry([FEATURE_GENESIS_A2O_PREFIXED, "--on", "jessica"], { MEASURE_REPORTS_DIR: tempReports }),
      (error) => {
        assert.equal(error.status, 2);
        assert.match(error.stdout.toString(), chmodLine);
        assert.match(error.stderr.toString(), /run the chmod lines above, then retry/);
        return true;
      },
    );

    // Simulate the operator running the printed chmod line.
    chmodSync(blockedPath, 0o646);
    const output = runDry([FEATURE_GENESIS_A2O_PREFIXED, "--on", "jessica"], { MEASURE_REPORTS_DIR: tempReports });
    assert.doesNotMatch(output, chmodLine);
  } finally {
    rmSync(tempReports, { recursive: true, force: true });
  }
}

test("a pre-existing root-owned-shaped 0644 cucumber-mesh-scoped.mjs is named in the capacity grant and refuses until writable", () => {
  assertCapacityGrantCoversRewrittenFile("cucumber-mesh-scoped.mjs");
});

// live rung H run 3: cucumber.mjs's htmlReportPath default (reports/cucumber-report.html) has
// no env override anywhere in the justfile or stage-runner.template.sh, so the html formatter
// rewrites this exact path every run — a root-owned 0644 copy threw EACCES there and the run
// came back with an empty scenario selection.
test("a pre-existing root-owned-shaped 0644 cucumber-report.html is named in the capacity grant and refuses until writable", () => {
  assertCapacityGrantCoversRewrittenFile("cucumber-report.html");
});

test("--on adam still refuses (unprovisioned) and now names COMPUTE_SLICE_* as where its bound would come from", () => {
  assert.throws(
    () => runDry([FEATURE_GENESIS_A2O_PREFIXED, "--on", "adam"]),
    (error) => {
      assert.equal(error.status, 2);
      assert.match(error.stderr.toString(), /COMPUTE_SLICE_CPU_MILLIS/);
      assert.match(error.stderr.toString(), /COMPUTE_SLICE_MEMORY_BYTES/);
      return true;
    },
  );
});

// Round 2 (2026-09-27): epr-app-deliverability spent two grant slots to learn in 12 s that its
// Before hook asserts fixture.processControl and pins root's mongod via /proc/<pid>/exe — which
// the guest UID cannot read. It must refuse before the env block, the chmod lines or a submit.
for (const feature of [
  "features/dataplane/epr-app-deliverability.feature",
  "features/dataplane/epr-app-channel-isolation.feature",
]) {
  test(`${feature} refuses before submit: owns processes (processControl), not delegatable`, () => {
    assert.throws(
      () => runDry([feature, "--on", "jessica"]),
      (error) => {
        assert.equal(error.status, 2);
        const stderr = error.stderr.toString();
        assert.ok(
          stderr.includes(
            `measure: ${feature} owns processes (processControl) — not delegatable to a guest; run it locally`,
          ),
          stderr,
        );
        assert.match(stderr, /evidence: genesis\/a2o\/steps\/dataplane\/epr-app-deliverability\.steps\.ts:\d+ requires fixture\.processControl/);
        assert.equal(error.stdout.toString(), "", "nothing (no chmod lines) before the refusal");
        return true;
      },
    );
  });
}

test("a /proc-reading lane (name-routing) refuses before submit with its evidence line", () => {
  assert.throws(
    () => runDry(["features/dataplane/name-routing.feature", "--on", "jessica"]),
    (error) => {
      assert.equal(error.status, 2);
      assert.match(error.stderr.toString(), /reads household processes' \/proc .* not delegatable to a guest; run it locally/);
      assert.match(error.stderr.toString(), /name-routing\.steps\.ts:\d+ reads \/proc\/<pid>\/environ/);
      return true;
    },
  );
});

// Round 2: mesh start / prologue enrolls each peer in a release channel, and elohim-storage
// rewrites runtime-config.toml by temp file + rename(2) — a new 0644 inode — so the guest's o+w
// grant lapses silently. The preflight must name that cause, not only "not writable".
test("a runtime-config.toml reset to 0644 by the storage's rename-rewrite is named as the cause", () => {
  const mesh = mkdtempSync(join(tmpdir(), "measure-mesh-"));
  const reports = mkdtempSync(join(tmpdir(), "measure-reports-"));
  try {
    chmodSync(mesh, 0o755);
    chmodSync(reports, 0o777);
    mkdirSync(join(mesh, "compute", "worker-jessica"), { recursive: true });
    writeFileSync(join(mesh, "compute", "grant-jessica.json"), "{}\n");
    writeFileSync(join(mesh, "compute", "grant-jessica.action-hash"), "uhCkkTestGrant");
    writeFileSync(join(mesh, "compute", "worker-jessica", "worker.pid"), String(process.pid));
    for (const peer of ["matthew", "jessica", "james"]) {
      mkdirSync(join(mesh, peer), { mode: 0o755 });
      chmodSync(join(mesh, peer), 0o755);
      writeFileSync(join(mesh, peer, "runtime-config.toml"), 'ELOHIM_RELEASE_CHANNELS = ""\n', { mode: 0o644 });
    }
    const env = { MESH_DIR: mesh, MEASURE_REPORTS_DIR: reports };
    assert.throws(
      () => runDry([FEATURE_A2O_RELATIVE, "--on", "jessica"], env),
      (error) => {
        assert.equal(error.status, 2);
        const stderr = error.stderr.toString();
        assert.match(stderr, /cause: \S+\/matthew\/runtime-config\.toml is mode 644 .*rename\(2\).*drops the o\+w grant/);
        assert.match(error.stdout.toString(), /chmod o\+w \S+\/james\/runtime-config\.toml/);
        return true;
      },
    );
    for (const peer of ["matthew", "jessica", "james"]) chmodSync(join(mesh, peer, "runtime-config.toml"), 0o646);
    assert.doesNotMatch(runDry([FEATURE_A2O_RELATIVE, "--on", "jessica"], env), /chmod o\+w/);
  } finally {
    rmSync(mesh, { recursive: true, force: true });
    rmSync(reports, { recursive: true, force: true });
  }
});

// B5 (2026-10-19) — `grant --recipient`: a provider grants measure-stage capacity to a
// stewarded runner's own agent key (the CI runner's hosted key), not only to this household's
// requester. compute_tasks' launch check is policy.recipient == task.requester, so the recipient
// is who spends the grant. Default unchanged; a foreign recipient gets its OWN stored file so it
// never replaces the requester's grant (which `measure <feature>` reads as COMPUTE_GRANT_ACTION).
const RUNNER_KEY = "uhCAk" + "R".repeat(48);

test("grant --recipient names the runner's agent key and stores it under its own file", () => {
  const out = runDry(["grant", "--on", "jessica", "--recipient", RUNNER_KEY]);
  assert.match(out, new RegExp(`recipient=${RUNNER_KEY} scope=measure-stage`));
  assert.match(out, new RegExp(`grant-jessica-for-${RUNNER_KEY}\\.json`));
});

test("grant without --recipient keeps the requester and the original file (unchanged default)", () => {
  const out = runDry(["grant", "--on", "jessica"]);
  const performer = out.match(/^COMPUTE_PERFORMER=(.*)$/m)[1];
  assert.ok(
    out.includes(`/grant-jessica.json: recipient=${performer} scope=measure-stage`),
    out,
  );
  assert.doesNotMatch(out, /grant-jessica-for-/);
});

test("grant --recipient refuses a value that is not an agent key", () => {
  for (const bad of ["matthew", "uhCAk-short", "uhCEk" + "R".repeat(48)]) {
    assert.throws(
      () => runDry(["grant", "--on", "jessica", "--recipient", bad]),
      (error) => {
        assert.equal(error.status, 2);
        assert.match(error.stderr.toString(), /--recipient must be a Holochain agent key/);
        return true;
      },
    );
  }
});

// Station F4: with no --on, a listed feature goes to measure-carry.mjs and never near a household.
const CARRIED = "features/devflow/build-forecast.feature";

test("a carried feature with no --on takes the carry path in all three path forms and reads no household", () => {
  for (const form of [CARRIED, `genesis/a2o/${CARRIED}`, resolve(REPO_ROOT, "genesis/a2o", CARRIED)]) {
    // -x prints every command measure.sh ran.
    const run = spawnSync("bash", ["-x", MEASURE_SH, form], {
      cwd: REPO_ROOT, env: { ...process.env, MEASURE_DRY_RUN: "1" }, encoding: "utf8",
    });
    assert.equal(run.status, 0, run.stderr);
    assert.match(run.stdout, /would ask siblings to carry measure-build-forecast .*else run it here/);
    assert.doesNotMatch(run.stderr, /hc-mesh|mesh_seed_env|peer_agent_key|berth/);
  }
});

test("a feature that is not listed is refused without --on, naming the same-host form, before any household read", () => {
  const run = spawnSync("bash", ["-x", MEASURE_SH, FEATURE_A2O_RELATIVE], {
    cwd: REPO_ROOT, env: { ...process.env, MEASURE_DRY_RUN: "1" }, encoding: "utf8",
  });
  assert.equal(run.status, 2);
  assert.match(run.stderr, /not in carried-features\.json.*--on jessica.*same host.*moves no load off this device/);
  assert.doesNotMatch(run.stderr, /hc-mesh|mesh_seed_env/);
});

test("--on jessica is labelled a same-host run", () => {
  const run = spawnSync("bash", [MEASURE_SH, FEATURE_A2O_RELATIVE, "--on", "jessica"], {
    cwd: REPO_ROOT, env: { ...process.env, MEASURE_DRY_RUN: "1" }, encoding: "utf8",
  });
  assert.match(run.stderr, /--on jessica is a same-host run/);
});
