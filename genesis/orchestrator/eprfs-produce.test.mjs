// The eprfs gate's producer leg (backlog steward-device-arrival row 1, native-throughput DoD 1):
// after the gate builds and ingests epr and bin-launch, `_eprfs-ingest-around` (eprfs-ingest.sh) offers that release
// to the person's other devices with `epr artifact describe` -> `key` -> `put --release
// --release-bin --cross` of the gate's own bytes. A put never fails the gate. This runs the ACTUAL
// root justfile recipe against a stub `cargo` and a stub `epr` that record their argv, inside a
// scratch repository.
import { test } from "node:test";
import assert from "node:assert/strict";
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { createRecognizer } from "./gate-failure-lines.mjs";
import { classifyFailure } from "./gate-cycle.mjs";

const ROOT = fileURLToPath(new URL("../../", import.meta.url));
const RELEASE = "bafyreistubreleasestubreleasestubreleasestubrelease";
const OUTPUTS = { epr: "bafkrstubeproutput", "bin-launch": "bafkrstublaunchoutput" };
const INPUTS = { epr: "bafkrstubeprinput", "bin-launch": "bafkrstublaunchinput" };
const SOURCES = "elohim/eprfs/bin-build-view.json#bin-build";
// The triple the producer looks its declared target up under: the compiler's, as `rustc -vV`'s
// host line names it (E12 L2a rework, ruling 3). The stub rustc names this one unless
// STUB_RUSTC_HOST says otherwise (empty: no host line at all).
const HOST_TRIPLE = "x86_64-unknown-linux-gnu";
// A declared target whose values are no literal the script could carry, so passing them proves the
// producer read them from the record (pool-policy.json declared_targets, row 29.2).
const FIXTURE_TARGET = { isa: "x86-64-fixture", cflags: "-march=x86-64-fixture" };
const policyWith = (target, triple = HOST_TRIPLE) => ({
  cargo_env_overrides: { "*": { RUSTUP_TOOLCHAIN: "1.100.0" } },
  declared_targets: { _comment: "fixture record", [triple]: { ...target, workspaces: ["elohim/eprfs"] } },
});

// Every stub notes the PATH it was started under (row 328), beside the argv log.
const LOG_PATH = `require('node:fs').appendFileSync(process.env.STUB_LOG + '.path', JSON.stringify([
  require('node:path').basename(process.argv[1]), ...process.argv.slice(2)].concat({ PATH: process.env.PATH })) + '\\n');
`;

// A stub epr, also the bytes the stub cargo "builds" into debug/epr. Logs its argv as one JSON
// line. STUB_DIRTY reads the source closure dirty; STUB_PUT_REFUSE refuses every put;
// STUB_ANNOTATE_REFUSE refuses the in-place annotation; STUB_INGEST_BINS replaces the bins the ingest names.
const STUB_EPR = `#!${process.execPath}
${LOG_PATH}const { appendFileSync, writeFileSync } = require('node:fs');
const args = process.argv.slice(2);
appendFileSync(process.env.STUB_LOG, JSON.stringify(['epr', ...args]) + '\\n');
appendFileSync(process.env.STUB_LOG + '.seen', Object.entries(process.env).filter(([, v]) => v.includes('fixture-credential')).map(([k]) => args.slice(0, 2).join(' ') + ' ' + k + '\\n').join(''));
appendFileSync(process.env.STUB_LOG + '.offline', args.slice(0, 2).join(' ') + '=' + (process.env.CARGO_NET_OFFLINE ?? 'unset') + '\\n');
appendFileSync(process.env.STUB_LOG + '.builddir', args.slice(0, 2).join(' ') + '=' + (process.env.CARGO_BUILD_BUILD_DIR ? 'set' : 'unset') + '\\n');
appendFileSync(process.env.STUB_LOG + '.guard', args.slice(0, 2).join(' ') + '=' + (process.env.RUSTUP_AUTO_INSTALL ?? 'unset') + '\\n');
const value = flag => args[args.indexOf(flag) + 1];
if (args[0] === 'bin' && args[3] === 'source-state') {
  appendFileSync(process.env.STUB_LOG + '.readers', require('node:fs').realpathSync(process.argv[1]) + '\\n');
  console.log(JSON.stringify({ clean: !process.env.STUB_DIRTY }));
} else if (args[0] === 'bin' && args[3] === 'ingest') {
  const bins = process.env.STUB_INGEST_BINS ? JSON.parse(process.env.STUB_INGEST_BINS) : ${JSON.stringify(OUTPUTS)};
  console.log(JSON.stringify({ cid: ${JSON.stringify(RELEASE)}, bins }));
} else if (args[0] === 'bin' && args[3] === 'annotate') {
  if (process.env.STUB_ANNOTATE_REFUSE) {
    console.error('REFUSED source-head-moved: repository HEAD moved');
    process.exit(2);
  }
  console.log(JSON.stringify({ cid: ${JSON.stringify(RELEASE)}, bins: ${JSON.stringify(OUTPUTS)} }));
} else if (args[0] === 'artifact' && args[1] === 'describe') {
  writeFileSync(value('--out'), '{}\\n');
  console.error('build-inputs.build-scripts: pending, not enforced');
  console.log('bafyreistubmethod');
} else if (args[0] === 'artifact' && args[1] === 'key') {
  const method = value('--method');
  console.log(method.includes('bin-launch') ? ${JSON.stringify(INPUTS["bin-launch"])} : ${JSON.stringify(INPUTS.epr)});
} else if (args[0] === 'artifact' && args[1] === 'put') {
  console.error('build-inputs.build-scripts: pending, not enforced');
  if (process.env.STUB_PUT_REFUSE) {
    console.log('unrecorded: missing attribution: this workspace has no device key');
    process.exit(3);
  }
  console.log(JSON.stringify({ output: process.env.STUB_PUT_OUTPUT ?? ${JSON.stringify(OUTPUTS)}[value('--release-bin')], crosses: !process.env.STUB_PUT_PRIVATE }));
}
`;

// A stub rustc: `-vV` names STUB_RUSTC_HOST (default HOST_TRIPLE) as its host, the way the real one
// names the triple it compiles for; an empty STUB_RUSTC_HOST prints no host line.
const STUB_RUSTC = `#!${process.execPath}
${LOG_PATH}const host = process.env.STUB_RUSTC_HOST ?? ${JSON.stringify(HOST_TRIPLE)};
console.log('rustc 1.100.0 (stub)');
if (host) console.log('host: ' + host);
console.log('release: 1.100.0');
`;

// A stub cargo: logs argv; `build` writes each named --bin (the stub epr for epr) and its dep-info.
// STUB_FETCH_FAIL=offline refuses `fetch --offline` alone; any other value refuses every fetch.
const STUB_CARGO = `#!${process.execPath}
${LOG_PATH}const { appendFileSync, copyFileSync, chmodSync, mkdirSync, writeFileSync } = require('node:fs');
const { spawnSync } = require('node:child_process');
const args = process.argv.slice(2);
appendFileSync(process.env.STUB_LOG, JSON.stringify(['cargo', ...args]) + '\\n');
appendFileSync(process.env.STUB_LOG + '.seen', Object.entries(process.env).filter(([, v]) => v.includes('fixture-credential')).map(([k]) => args.slice(0, 2).join(' ') + ' ' + k + '\\n').join(''));
appendFileSync(process.env.STUB_LOG + '.offline', args.slice(0, 2).join(' ') + '=' + (process.env.CARGO_NET_OFFLINE ?? 'unset') + '\\n');
appendFileSync(process.env.STUB_LOG + '.builddir', args.slice(0, 2).join(' ') + '=' + (process.env.CARGO_BUILD_BUILD_DIR ? 'set' : 'unset') + '\\n');
appendFileSync(process.env.STUB_LOG + '.guard', 'cargo ' + args[0] + '=' + (process.env.RUSTUP_AUTO_INSTALL ?? 'unset') + '\\n');
if (process.env.STUB_CARGO_FAIL) process.exit(101);
if (args[0] === 'fetch') {
  const refuse = process.env.STUB_FETCH_FAIL;
  if (refuse && (refuse !== 'offline' || args.includes('--offline'))) { console.error('error: no crate jsonschema'); process.exit(101); }
} else if (args[0] === 'build' && args.includes('--message-format=json')) {
  // The producer's replay: fresh units, one compiler-artifact line per bin, nothing rebuilt.
  if (process.env.STUB_REPLAY_FAIL) { console.error('error: could not compile'); process.exit(101); }
  if (process.env.STUB_MOVE_HEAD_BEFORE_KEYS) {
    const moved = spawnSync('git', ['-C', process.cwd(), '-c', 'user.name=t', '-c', 'user.email=t@t',
      '-c', 'commit.gpgsign=false', 'commit', '--allow-empty', '-qm', 'moved-before-keys', '--no-verify']);
    if (moved.status !== 0) { console.error(moved.stderr?.toString() || 'could not move HEAD'); process.exit(102); }
  }
  const debug = process.env.CARGO_TARGET_DIR + '/debug';
  args.forEach((arg, i) => {
    if (arg !== '--bin') return;
    const name = args[i + 1];
    console.log(JSON.stringify({ reason: 'compiler-artifact', target: { kind: ['bin'], name }, executable: debug + '/' + name, fresh: true }));
  });
  console.log(JSON.stringify({ reason: 'build-finished', success: true }));
} else if (args[0] === 'build') {
  const debug = process.env.CARGO_TARGET_DIR + '/debug';
  mkdirSync(debug, { recursive: true });
  args.forEach((arg, i) => {
    if (arg !== '--bin') return;
    const bin = args[i + 1];
    if (bin === 'epr') copyFileSync(process.env.STUB_EPR, debug + '/epr');
    else writeFileSync(debug + '/' + bin, 'launcher');
    chmodSync(debug + '/' + bin, 0o755);
    writeFileSync(debug + '/' + bin + '.d', debug + '/' + bin + ': src/main.rs\\n');
  });
}
`;

// A stub C-baseline check (the real one is genesis/orchestrator/c-baseline.mjs, row 29.2): logs its
// argv; STUB_CHECK_FAIL prints two findings after a blank line and exits 1.
const FINDING = "CFLAGS_x86_64_unknown_linux_gnu is not set: cc builds ring's C at the compiler default, not -march=x86-64";
// STUB_CHECK_NOISE: the checker's stderr speaks first (a node warning), ahead of any finding.
const NOISE = "(node:4242) ExperimentalWarning: stderr noise, never a finding";
const STUB_CHECK = `import { appendFileSync } from 'node:fs';
appendFileSync(process.env.STUB_LOG + '.path', JSON.stringify(['c-baseline', { PATH: process.env.PATH }]) + '\\n');
appendFileSync(process.env.STUB_LOG, JSON.stringify(['c-baseline', ...process.argv.slice(2)]) + '\\n');
if (process.env.STUB_CHECK_NOISE) console.error(${JSON.stringify(NOISE)});
if (process.env.STUB_CHECK_FAIL) {
  console.log('');
  console.log(${JSON.stringify(FINDING)});
  console.error('CXXFLAGS_x86_64_unknown_linux_gnu is not set');
  process.exit(1);
}
console.log('c-baseline: x86_64-unknown-linux-gnu builds C at -march=x86-64');
`;

// `policy`: the checkout's genesis/agentic/pool-policy.json (an object is written as JSON, a string
// as it is); omitted, the checkout has none.
function fixture(t, { policy } = {}) {
  const dir = mkdtempSync(join(tmpdir(), "eprfs-produce-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const repo = join(dir, "repo");
  const stubs = join(dir, "stubs");
  const target = join(dir, "slot");
  mkdirSync(join(repo, "elohim/eprfs"), { recursive: true });
  mkdirSync(stubs);
  writeFileSync(join(repo, "elohim/eprfs/bin-build-view.json"), '{"steps":{"bin-build":{}}}\n');
  // The recipe runs the checkout's own scripts from its root (F3 slice 1): the real ones, copied in.
  // device-epr.mjs is not: with no device head here, the source-state reader is the stub epr on PATH.
  mkdirSync(join(repo, "genesis/orchestrator"), { recursive: true });
  for (const script of ["eprfs-ingest.sh", "eprfs-produce.sh", "native-build-path.sh"]) {
    copyFileSync(join(ROOT, "genesis/orchestrator", script), join(repo, "genesis/orchestrator", script));
  }
  if (policy !== undefined) {
    mkdirSync(join(repo, "genesis/agentic"), { recursive: true });
    writeFileSync(join(repo, "genesis/agentic/pool-policy.json"),
      typeof policy === "string" ? policy : `${JSON.stringify(policy, null, 2)}\n`);
  }
  const git = (...args) => spawnSync("git", ["-C", repo, ...args], { encoding: "utf8" });
  git("init", "-q");
  git("-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "add", ".");
  git("-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "commit", "-qm", "fixture", "--no-verify");
  const head = git("rev-parse", "HEAD").stdout.trim();
  assert.match(head, /^[0-9a-f]{40}$/);
  for (const [name, body] of [["epr", STUB_EPR], ["cargo", STUB_CARGO], ["rustc", STUB_RUSTC], ["c-baseline.mjs", STUB_CHECK]]) {
    writeFileSync(join(stubs, name), body);
    chmodSync(join(stubs, name), 0o755);
  }
  // The fixed build PATH starts at CARGO_HOME/bin (native-build-path.sh), so the build's tools are there.
  const cargoHome = join(dir, "cargo-home");
  mkdirSync(join(cargoHome, "bin"), { recursive: true });
  for (const [name, body] of [["cargo", STUB_CARGO], ["rustc", STUB_RUSTC], ["cc", "#!/bin/sh\n"], ["ld", "#!/bin/sh\n"]]) {
    writeFileSync(join(cargoHome, "bin", name), body, { mode: 0o755 });
  }
  return { dir, repo, stubs, target, head, cargoHome, log: join(dir, "calls.log") };
}

// `argv`: run the ingest script itself with gate-eprfs.sh's four arguments (mode, the source state
// read before the checks, the tested head, the reader); omitted, the justfile recipe runs it.
function run(f, mode, extra = {}, argv = null) {
  const env = {};
  // A controlled build environment: nothing of the caller's CARGO_*/RUST* leaks in, and nothing
  // of its C family either: an eprfs-workspace gate exports CFLAGS_/CXXFLAGS_<triple> (row 29.2),
  // so a test run inside that gate would otherwise see "unset" flags set.
  for (const [k, v] of Object.entries(process.env)) {
    if (!/^(CARGO_|RUST|EPRFS_|GATE_|EPR_|C(XX)?FLAGS|CPPFLAGS|ASMFLAGS|CC_|CXX_|TARGET_C|HOST_C|CRATE_CC_)/.test(k)) env[k] = v;
  }
  Object.assign(env, {
    PATH: `${f.stubs}:${process.env.PATH}`,
    CARGO_TARGET_DIR: f.target,
    CARGO_HOME: f.cargoHome,
    CARGO_TARGET_POOL_ROOT: join(f.dir, "pool"),
    RUSTUP_TOOLCHAIN: "1.100.0",
    RUSTFLAGS: "",
    STUB_LOG: f.log,
    STUB_EPR: join(f.stubs, "epr"),
    EPRFS_C_BASELINE_CHECK: join(f.stubs, "c-baseline.mjs"),
    ...extra,
  });
  const r = argv
    ? spawnSync("bash", ["genesis/orchestrator/eprfs-ingest.sh", mode, ...argv], { cwd: f.repo, env, encoding: "utf8", timeout: 60000 })
    : spawnSync("just", ["--justfile", join(ROOT, "justfile"), "--working-directory", f.repo,
      "_eprfs-ingest-around", mode], { env, encoding: "utf8", timeout: 60000 });
  const calls = existsSync(f.log)
    ? readFileSync(f.log, "utf8").trim().split("\n").filter(Boolean).map((l) => JSON.parse(l)) : [];
  const readers = existsSync(f.log + ".readers") ? readFileSync(f.log + ".readers", "utf8").trim().split("\n").filter(Boolean) : [];
  return { status: r.status, stdout: r.stdout, stderr: r.stderr, calls, readers };
}

const verb = (calls, ...prefix) => calls.findIndex((c) => prefix.every((p, i) => c[i] === p));
const flag = (call, name) => call[call.indexOf(name) + 1];
const skipped = (out) => out.split("\n").filter((l) => l.startsWith("[gate] epr producer put"));

// `target`: the declared target describe must receive as --target-isa / --target-cflags, once each;
// null, describe receives no --target-* at all.
function assertOffered(f, r, target = null) {
  assert.equal(r.status, 0, r.stderr);
  const initialIngest = verb(r.calls, "epr", "bin", "--tool", "epr", "ingest");
  const annotate = r.calls.findIndex((c) => c[1] === "bin" && c[4] === "annotate");
  assert.ok(initialIngest >= 0, "the gate establishes the release first");
  assert.ok(annotate > initialIngest, "the producer annotates the held release with its keys");
  const annotation = JSON.parse(flag(r.calls[annotate], "--derivation-keys"));
  assert.deepEqual(annotation, INPUTS, "the producer passes the two keys it computed");
  assert.equal(flag(r.calls[annotate], "--repo"), f.repo, "the annotation keys name this tested checkout");
  assert.equal(flag(r.calls[annotate], "--release"), RELEASE, "the baseline release is annotated in place");
  assert.equal(flag(r.calls[annotate], "--expect-head"), f.head);
  for (const bin of ["epr", "bin-launch"]) {
    const describe = r.calls.findIndex((c) => c[1] === "artifact" && c[2] === "describe" && flag(c, "--bin") === bin);
    const key = r.calls.findIndex((c) => c[1] === "artifact" && c[2] === "key"
      && flag(c, "--method") === join(f.target, `producer/method-${bin}.json`));
    const put = r.calls.findIndex((c) => c[1] === "artifact" && c[2] === "put" && flag(c, "--release-bin") === bin);
    assert.ok(initialIngest < describe && describe < key && key < annotate && annotate < put,
      `${bin}: baseline ingest -> describe -> key -> annotate -> put:\n${r.calls.map((c) => c.join(" ")).join("\n")}`);
    const d = r.calls[describe];
    assert.equal(flag(d, "--sources"), SOURCES);
    assert.equal(flag(d, "--project"), "eprfs");
    // A descriptor states only what is true of its binary: epr is built with blob-store, bin-launch
    // (elohim-device-runtime) declares no such feature, so its describe names none.
    if (bin === "epr") assert.equal(flag(d, "--features"), "blob-store");
    else assert.ok(!d.includes("--features"), d.join(" "));
    assert.equal(flag(d, "--rustflags"), "");
    assert.equal(flag(d, "--crate"), bin === "epr" ? "elohim/eprfs/epr-cli" : "elohim/eprfs/device-runtime");
    // The environment the build ran under is recorded as it is, with no scrub and no second build.
    const recorded = d.filter((_, i) => d[i - 1] === "--env");
    assert.ok(!recorded.some((e) => e.startsWith("CARGO_TARGET_POOL_ROOT=")), recorded.join(" "));
    assert.ok(recorded.includes("RUSTUP_TOOLCHAIN=1.100.0"), recorded.join(" "));
    assert.ok(!recorded.some((e) => /^(CARGO_HOME|CARGO_TARGET_DIR|RUSTFLAGS)=/.test(e)), recorded.join(" "));
    // The declared target, read from the record, is the method's; the C flags the build saw are
    // recorded beside it as --env, so put can check the one against the other (L2a).
    if (target) {
      assert.deepEqual(d.filter((a) => a.startsWith("--target-")), ["--target-isa", "--target-cflags"], d.join(" "));
      assert.equal(flag(d, "--target-isa"), target.isa, d.join(" "));
      assert.equal(flag(d, "--target-cflags"), target.cflags, d.join(" "));
    } else {
      assert.ok(!d.some((a) => a.startsWith("--target-")), d.join(" "));
    }
    const check = verb(r.calls, "c-baseline", "--triple", "x86_64-unknown-linux-gnu");
    assert.ok(check >= 0 && check < describe, "the C baseline is checked before any describe");
    const p = r.calls[put];
    assert.equal(flag(p, "--release"), RELEASE);
    assert.ok(p.includes("--cross"), "the Produce crosses to siblings");
    assert.equal(flag(p, "--bytes"), join(f.target, `debug/${bin}`), "the gate's own bytes");
    assert.equal(flag(p, "--commit"), f.head);
    assert.equal(flag(p, "--input"), INPUTS[bin]);
    assert.equal(flag(p, "--expect-output"), OUTPUTS[bin], "put may record only the ingested bytes");
  }
  assert.deepEqual(skipped(r.stdout), [
    `[gate] epr producer put: release ${RELEASE} at ${f.head.slice(0, 12)}, epr ${OUTPUTS.epr}, bin-launch ${OUTPUTS["bin-launch"]} (crosses)`,
  ]);
  const replay = (c) => c.includes("--message-format=json");
  const builds = r.calls.filter((c) => c[0] === "cargo" && c[1] === "build");
  assert.equal(builds.filter((c) => !replay(c)).length, 1, "one build; the producer adds none");
  for (const build of builds) {
    assert.equal(flag(build, "--features"), "elohim-epr-cli/blob-store");
  }
  // Under a declared target the build is replayed once, with the build's own package arguments and
  // --message-format=json, after the ingest and before any put, and every put is handed those
  // messages (E12 L2a rework, ruling 1); with none declared there is no replay and no messages.
  const replays = builds.filter(replay);
  const puts = r.calls.filter((c) => c[1] === "artifact" && c[2] === "put");
  if (target) {
    assert.equal(replays.length, 1, builds.map((c) => c.join(" ")).join("\n"));
    const [build] = builds.filter((c) => !replay(c));
    assert.deepEqual(replays[0].filter((a) => a !== "--message-format=json"), build, "the replay is the ingest build");
    const at = r.calls.indexOf(replays[0]);
    assert.ok(at > initialIngest && at < annotate && puts.every((p) => r.calls.indexOf(p) > at));
    for (const p of puts) assert.equal(flag(p, "--build-messages"), join(f.target, "producer/build-messages.json"));
    const lines = readFileSync(join(f.target, "producer/build-messages.json"), "utf8").trim().split("\n").map((l) => JSON.parse(l));
    assert.deepEqual(lines.filter((m) => m.reason === "compiler-artifact").map((m) => m.target.name), ["epr", "bin-launch"]);
  } else {
    assert.deepEqual(replays, []);
    for (const p of puts) assert.ok(!p.includes("--build-messages"), p.join(" "));
  }
}

test("build_mode_offers_the_gate_bytes_of_both_bins_with_release_and_cross", (t) => {
  const f = fixture(t);
  assertOffered(f, run(f, "build"));
});

// Row 133: nothing here downloads a toolchain. `artifact key` and `put` refuse a RUST* variable the
// method does not record, and recording it would move every sibling's derivation key.
test("the_toolchain_guard_reaches_cargo_and_describe_and_never_the_method_key_or_put", (t) => {
  const f = fixture(t);
  const r = run(f, "build", { RUSTUP_AUTO_INSTALL: "0" });
  assertOffered(f, r);
  assert.ok(!r.calls.flat().some((a) => a.startsWith("RUSTUP_AUTO_INSTALL")), "the method does not record it");
  const seen = readFileSync(f.log + ".guard", "utf8").trim().split("\n");
  const of = (name) => [...new Set(seen.filter((l) => l.startsWith(name + "=")))];
  assert.deepEqual(of("cargo build"), ["cargo build=0"]);
  assert.deepEqual(of("artifact describe"), ["artifact describe=0"]);
  assert.deepEqual(of("artifact key"), ["artifact key=unset"]);
  assert.deepEqual(of("artifact put"), ["artifact put=unset"]);
});

// `describe` resolves the whole locked workspace offline, and a device that only ever built the two
// bins lacks its other crates.
test("the_locked_crates_are_present_before_describe_and_the_network_is_asked_only_when_needed", (t) => {
  const fetches = (r) => r.calls.filter((c) => c[0] === "cargo" && c[1] === "fetch").map((c) => c.slice(2).join(" "));
  const locked = `--locked --target ${HOST_TRIPLE}`;
  const warm = fixture(t);
  const held = run(warm, "build");
  assertOffered(warm, held);
  assert.deepEqual(fetches(held), [`${locked} --offline`]);
  assert.ok(verb(held.calls, "cargo", "fetch") < verb(held.calls, "epr", "artifact", "describe"));

  const cold = fixture(t);
  const online = run(cold, "build", { STUB_FETCH_FAIL: "offline" });
  assertOffered(cold, online);
  assert.deepEqual(fetches(online), [`${locked} --offline`, locked]);

  const none = run(fixture(t), "build", { STUB_FETCH_FAIL: "all" });
  assert.equal(none.status, 0, none.stderr);
  assert.deepEqual(skipped(none.stdout), [
    "[gate] epr producer put skipped (cargo fetch failed: error: no crate jsonschema; gate remains green)",
  ]);
  assert.ok(!none.calls.some((c) => c[1] === "artifact"), "nothing is described, keyed or put");
});

test("an_offline_device_stays_offline_and_the_setting_is_no_part_of_the_method", (t) => {
  const f = fixture(t);
  const r = run(f, "build", { CARGO_NET_OFFLINE: "true", CARGO_BUILD_BUILD_DIR: join(f.dir, "build-dir") });
  assertOffered(f, r);
  const seen = readFileSync(f.log + ".offline", "utf8").trim().split("\n");
  const of = (name) => [...new Set(seen.filter((l) => l.startsWith(name)).map((l) => l.split("=")[1]))];
  assert.deepEqual(of("fetch"), ["true"]);
  assert.deepEqual([of("artifact key"), of("artifact put")], [["unset"], ["unset"]], "both refuse an unrecorded variable");
  const dirs = readFileSync(f.log + ".builddir", "utf8").trim().split("\n").filter((l) => /^artifact (key|put)=/.test(l));
  assert.deepEqual([...new Set(dirs)].sort(), ["artifact key=unset", "artifact put=unset"]);
  assert.ok(!r.calls.flat().some((a) => /^CARGO_(NET_OFFLINE|BUILD_BUILD_DIR)=/.test(a)));
  assert.ok(!r.stdout.includes("build variables unset"));
});

// An epr from before `put --expect-output` takes the option without checking it.
// offer.rs looks for this line; it knows no other protocol.
test("the_producer_says_its_protocol_in_a_line_of_its_own", () => {
  assert.match(readFileSync(join(ROOT, "genesis/orchestrator/eprfs-produce.sh"), "utf8"), /^PRODUCER_PROTOCOL=2$/m);
});

test("a_build_path_without_its_tools_offers_nothing", (t) => {
  const f = fixture(t);
  rmSync(join(f.cargoHome, "bin/rustc"));
  const r = spawnSync("bash", ["genesis/orchestrator/eprfs-produce.sh", f.head, "true", "{}"], {
    cwd: f.repo, encoding: "utf8", env: { PATH: process.env.PATH, HOME: f.dir, CARGO_HOME: f.cargoHome, CARGO_TARGET_DIR: f.target } });
  assert.equal(r.status, 0, r.stderr);
  if (!["/usr/local/bin/rustc", "/usr/bin/rustc", "/bin/rustc"].some((file) => existsSync(file))) {
    assert.match(skipped(r.stdout).join("\n"), /skipped \(build PATH: rustc not found/);
  }
});

test("a_put_that_recorded_other_bytes_is_not_reported_as_an_offer", (t) => {
  const r = run(fixture(t), "build", { STUB_PUT_OUTPUT: "bafkrother" });
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(skipped(r.stdout), [
    `[gate] epr producer put skipped (put epr recorded bafkrother, not the ingested ${OUTPUTS.epr}; gate remains green)`,
  ]);
});

test("a_put_that_stays_private_is_not_reported_as_an_offer", (t) => {
  const r = run(fixture(t), "build", { STUB_PUT_PRIVATE: "1" });
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(skipped(r.stdout), [
    "[gate] epr producer put skipped (put epr was recorded but does not cross; gate remains green)",
  ]);
});

// A device whose registry still lists one bin ingests a release that a sibling refuses as a pair.
test("a_bin_the_ingest_answer_does_not_name_skips_the_put_of_both", (t) => {
  for (const [named, missing] of [["epr", "bin-launch"], ["bin-launch", "epr"]]) {
    const r = run(fixture(t), "build", { STUB_INGEST_BINS: JSON.stringify({ [named]: OUTPUTS[named] }) });
    assert.equal(r.status, 0, r.stderr);
    assert.deepEqual(skipped(r.stdout), [
      `[gate] epr producer put skipped (the ingested release names no ${missing}; gate remains green)`,
    ]);
    assert.ok(!r.calls.some((c) => c[1] === "artifact"), "nothing is described, keyed or put");
  }
});

// Row 327: the method records CARGO_* and RUST* values, and this person's other devices can read it.
test("a_registry_credential_reaches_neither_the_method_nor_any_command_and_the_release_is_offered", (t) => {
  const f = fixture(t);
  const r = run(f, "build", {
    CARGO_REGISTRY_TOKEN: "fixture-credential-a",
    CARGO_REGISTRIES_ELOHIM_TOKEN: "fixture-credential-b",
    CARGO_REGISTRIES_ELOHIM_SECRET_KEY: "fixture-credential-c",
    CARGO_REGISTRIES_ELOHIM_CREDENTIAL_PROVIDER: "fixture-credential-d",
    CARGO_REGISTRIES_ELOHIM_PASSWORD: "fixture-credential-e",
    CARGO_HTTP_PROXY: "http://user:fixture-credential-f@proxy.invalid:8080",
    RUST_UPLOAD_TOKEN: "fixture-credential-g",
    RUSTUP_DIST_SERVER: "https://fixture-credential-h@dist.invalid/",
    CARGO_REGISTRIES_X_KEY: "fixture-credential-i",
  });
  assertOffered(f, r);
  assert.ok(!JSON.stringify(r.calls).includes("fixture-credential"), "a credential value reached a command");
  // The build and the ingest come before the producer, in the gate's own environment.
  const seen = readFileSync(f.log + ".seen", "utf8").split("\n").filter((l) => /^(artifact|fetch) /.test(l));
  assert.deepEqual(seen, [], "a credential reached a producer command's environment");
  assert.ok(!r.calls.flat().some((a) => /^(CARGO_|RUST)\w*(TOKEN|SECRET|CREDENTIAL|PASSWORD|PROXY|DIST_SERVER)/.test(a)));
  const describe = r.calls[verb(r.calls, "epr", "artifact", "describe")];
  assert.deepEqual(describe.filter((a) => /^(CARGO_|RUST)/.test(a)), ["RUSTUP_TOOLCHAIN=1.100.0"]);
  const said = r.stdout.split("\n").filter((l) => l.includes("build variables unset"));
  assert.equal(said.length, 1, r.stdout);
  assert.match(said[0], /^\[gate\] epr producer: build variables unset and not recorded: .*CARGO_REGISTRIES_X_KEY/);
  assert.ok(!(r.stdout + r.stderr).includes("fixture-credential"), "the line names a variable, never its value");
});

// The same build under another session's settings keeps its key; what can change bytes is recorded.
test("only_the_variables_that_can_change_the_bytes_are_recorded", (t) => {
  const f = fixture(t);
  const counts = {
    CARGO_BUILD_RUSTFLAGS: "-Cx", CARGO_ENCODED_RUSTFLAGS: "-Cy", CARGO_INCREMENTAL: "0", CARGO_PROFILE_DEV_DEBUG: "0",
    CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER: "cc", RUSTC_BOOTSTRAP: "1", RUSTC_WRAPPER: "",
  };
  const r = run(f, "build", { ...counts, RUST_STYLE_TRIAL: "1", RUST_STYLE_SHADOW_V2: "x", CARGO_TARGET_POOL_FAMILY: "dev" });
  assertOffered(f, r);
  const describe = r.calls[verb(r.calls, "epr", "artifact", "describe")];
  assert.deepEqual(describe.filter((a) => /^(CARGO_|RUST)/.test(a)).sort(),
    [...Object.entries(counts).map(([k, v]) => `${k}=${v}`), "RUSTUP_TOOLCHAIN=1.100.0"].sort());
  assert.ok(!r.stdout.includes("build variables unset"), "a known harmless name is not worth a line");
});

test("test_mode_builds_both_bins_after_the_tests_and_offers_them", (t) => {
  const f = fixture(t);
  const r = run(f, "test");
  const testCall = r.calls[verb(r.calls, "cargo", "test")];
  assert.ok(testCall && r.calls.indexOf(testCall) < verb(r.calls, "cargo", "build"));
  assert.equal(flag(testCall, "--features"), "elohim-epr-cli/blob-store");
  assertOffered(f, r);
});

test("a_dirty_source_closure_skips_the_put_with_one_line_and_stays_green", (t) => {
  const f = fixture(t);
  const r = run(f, "build", { STUB_DIRTY: "1" });
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(skipped(r.stdout), [
    "[gate] epr producer put skipped (epr's source closure was not clean across the build; gate remains green)",
  ]);
  assert.ok(!r.calls.some((c) => c[1] === "artifact"), "nothing is described, keyed or put");
});

test("a_put_refusal_skips_with_its_reason_and_stays_green", (t) => {
  const f = fixture(t);
  const r = run(f, "build", { STUB_PUT_REFUSE: "1" });
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(skipped(r.stdout), [
    "[gate] epr producer put skipped (put epr refused: unrecorded: missing attribution: this workspace has no device key; gate remains green)",
  ]);
});

test("a_refused_annotation_records_no_keys_and_the_put_still_runs", (t) => {
  const f = fixture(t);
  const r = run(f, "build", { STUB_ANNOTATE_REFUSE: "1" });
  assert.equal(r.status, 0, r.stderr);
  assert.match(r.stdout, /\[gate\] epr producer: derivation keys not recorded \(annotate refused/);
  assert.deepEqual(skipped(r.stdout).filter((l) => l.includes("skipped")), [], "the put is not skipped");
  assert.match(r.stdout, /\[gate\] epr producer put: release /, "the put reports its release");
  for (const bin of ["epr", "bin-launch"]) {
    assert.ok(r.calls.some((c) => c[1] === "artifact" && c[2] === "put" && flag(c, "--release-bin") === bin),
      `${bin} is still put`);
  }
});

test("a_head_move_before_key_computation_records_no_annotation_and_still_puts_both_bins", (t) => {
  const f = fixture(t, { policy: policyWith(FIXTURE_TARGET) });
  const r = run(f, "build", { ...C_LEVEL, STUB_MOVE_HEAD_BEFORE_KEYS: "1" });
  assert.equal(r.status, 0, r.stderr);
  const notices = r.stdout.split("\n").filter((line) => line.includes("derivation keys not recorded"));
  assert.equal(notices.length, 1, r.stdout);
  assert.match(notices[0], /is not the tested head .* before key computation/);
  assert.ok(!r.calls.some((c) => c[1] === "bin" && c[4] === "annotate"), "no annotation is attempted");
  for (const bin of ["epr", "bin-launch"]) {
    assert.ok(r.calls.some((c) => c[1] === "artifact" && c[2] === "put" && flag(c, "--release-bin") === bin),
      `${bin} is still put`);
  }
});

test("a_head_other_than_the_tested_one_is_not_offered", (t) => {
  const f = fixture(t);
  // gate-eprfs.sh hands over the head it read before its checks; this one is not HEAD.
  const r = run(f, "build", {}, ['{"clean":true}', "0".repeat(40), join(f.stubs, "epr")]);
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(skipped(r.stdout), [
    `[gate] epr producer put skipped (HEAD ${f.head.slice(0, 12)} is not the tested head 000000000000; gate remains green)`,
  ]);
  assert.ok(!r.calls.some((c) => c[1] === "artifact"));
});

// F3 ruling H2: one reader, resolved once to a real path, reads the source state before and after;
// never the just-built debug/epr after and another epr before.
test("one_reader_resolved_once_reads_the_source_state_at_both_ends", (t) => {
  const f = fixture(t);
  const r = run(f, "build");
  assertOffered(f, r);
  assert.deepEqual(r.readers, [realpathSync(join(f.stubs, "epr")), realpathSync(join(f.stubs, "epr"))]);
  const handed = fixture(t);
  const other = join(handed.dir, "reader-epr");
  copyFileSync(join(handed.stubs, "epr"), other);
  chmodSync(other, 0o755);
  const g = run(handed, "build", {}, ['{"clean":true}', handed.head, other]);
  assertOffered(handed, g);
  assert.deepEqual(g.readers, [realpathSync(other)], "the after-read uses the reader gate-eprfs.sh resolved");
});

// F3 ruling H1: a carried run builds (the build is part of its verdict) and then neither ingests
// nor produces, keyed on GATE_RUN_KIND=carried, with GATE_RECORD left as it is.
test("a_carried_run_builds_and_neither_ingests_nor_produces", (t) => {
  const f = fixture(t);
  const r = run(f, "build", { GATE_RUN_KIND: "carried" });
  assert.equal(r.status, 0, r.stderr);
  assert.ok(r.calls.some((c) => c[0] === "cargo" && c[1] === "build"), "the bins are built");
  assert.ok(!r.calls.some((c) => c[0] === "epr"), r.calls.map((c) => c.join(" ")).join("\n"));
  assert.deepEqual(r.readers, [], "a carried run resolves no source-state reader");
  assert.match(r.stdout, /^\[gate\] epr dev-context ingest and producer put skipped \(GATE_RUN_KIND=carried: /m);
  const failed = run(fixture(t), "build", { GATE_RUN_KIND: "carried", STUB_CARGO_FAIL: "1" });
  assert.equal(failed.status, 101, "a carried build failure is still the gate's verdict");
});

test("negative_control_a_failed_build_fails_the_gate_and_offers_nothing", (t) => {
  const f = fixture(t);
  const r = run(f, "build", { STUB_CARGO_FAIL: "1" });
  assert.equal(r.status, 101, "the build's failure is the gate's verdict");
  assert.ok(!r.calls.some((c) => c[0] === "epr" && (c[1] === "artifact" || c[3] === "ingest")));
  assert.deepEqual(skipped(r.stdout), []);
});

// Row 29.2: the C a gate builds is held at the Rust target's baseline (-march=x86-64), because a
// v3-default gcc put AVX2 into ring's C and a v2 sibling died with SIGILL running a drawn epr.
const C_LEVEL = {
  CFLAGS_x86_64_unknown_linux_gnu: "-march=x86-64",
  CXXFLAGS_x86_64_unknown_linux_gnu: "-march=x86-64",
};

// The withheld line reaches the agent as a live event, but its class names no failure of the gate.
function recognize(stdout, exitCode) {
  const events = [];
  const rec = createRecognizer({ project: "eprfs", emit: (e) => events.push(e) });
  for (const line of stdout.split("\n")) rec.push(line);
  rec.end(exitCode);
  return {
    failures: events.filter((e) => e.kind === "failure"),
    notices: events.filter((e) => e.kind === "notice"),
    summary: rec.summary(),
    signals: rec.signals(),
  };
}

test("a_failing_c_baseline_check_withholds_the_offer_with_its_first_finding_and_never_describes", (t) => {
  // A declared target in the record changes nothing here: the check speaks first.
  const f = fixture(t, { policy: policyWith(FIXTURE_TARGET) });
  const r = run(f, "build", { ...C_LEVEL, STUB_CHECK_FAIL: "1" });
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(skipped(r.stdout), [`[gate] epr producer put withheld (${FINDING}; gate remains green)`]);
  assert.ok(verb(r.calls, "c-baseline", "--triple", "x86_64-unknown-linux-gnu") >= 0, "the check ran");
  assert.ok(!r.calls.some((c) => c[1] === "artifact"), "nothing is described, keyed or put");
  const heard = recognize(r.stdout, r.status);
  assert.deepEqual(heard.notices.map((e) => e.notice), [
    { class: "offer-withheld", text: `epr producer put withheld (${FINDING}; gate remains green)` },
  ], "the agent hears the withheld offer as a notice");
  assert.deepEqual(heard.failures, [], "never as a red");
  assert.equal(heard.summary.failures, 0);
  assert.equal(heard.summary.firstRedSeconds, null);
  assert.equal(classifyFailure(r.status, heard.signals), undefined, "and the gate stays green");
  assert.equal(heard.signals.assertionFailed || heard.signals.compilerError, false);
});

test("the_withheld_reason_is_the_checkers_stdout_and_its_stderr_goes_to_the_log", (t) => {
  const f = fixture(t);
  const r = run(f, "build", { ...C_LEVEL, STUB_CHECK_FAIL: "1", STUB_CHECK_NOISE: "1" });
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(skipped(r.stdout), [`[gate] epr producer put withheld (${FINDING}; gate remains green)`]);
  assert.ok(!r.stdout.includes(NOISE), "the checker's stderr is no part of the reason");
  assert.ok(r.stderr.includes(NOISE), `the checker's stderr reaches the gate log:\n${r.stderr}`);
});

test("a_failing_check_with_nothing_on_stdout_names_its_exit_status", (t) => {
  const f = fixture(t);
  const quiet = join(f.stubs, "quiet-check.mjs");
  writeFileSync(quiet, "console.error('only stderr'); process.exit(3);\n");
  const r = run(f, "build", { ...C_LEVEL, EPRFS_C_BASELINE_CHECK: quiet });
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(skipped(r.stdout), ["[gate] epr producer put withheld (the C baseline check exited 3; gate remains green)"]);
  assert.ok(r.stderr.includes("only stderr"), r.stderr);
});

const overridden = (out) => out.split("\n").filter((l) => l.includes("EPRFS_C_BASELINE_CHECK"));

test("an_overridden_c_baseline_check_is_named_once_in_the_gate_log", (t) => {
  const f = fixture(t);
  const stub = join(f.stubs, "c-baseline.mjs");
  const r = run(f, "build", C_LEVEL);
  assertOffered(f, r);
  assert.deepEqual(overridden(r.stdout), [
    `[gate] epr producer C baseline check overridden: EPRFS_C_BASELINE_CHECK=${stub} (not ${join(f.repo, "genesis/orchestrator/c-baseline.mjs")})`,
  ]);
  // Said before the check runs, so a withheld or missing check is read beside it too.
  const absent = join(f.dir, "no-such-c-baseline.mjs");
  const missing = run(f, "build", { ...C_LEVEL, EPRFS_C_BASELINE_CHECK: absent });
  assert.equal(overridden(missing.stdout).length, 1, missing.stdout);
  assert.ok(missing.stdout.indexOf("overridden") < missing.stdout.indexOf("put withheld"), missing.stdout);
});

test("the_default_c_baseline_check_prints_no_override_line", (t) => {
  const f = fixture(t);
  // Empty is unset (${VAR:-default}): the real checker beside the script runs, whatever it finds.
  const r = run(f, "build", { ...C_LEVEL, EPRFS_C_BASELINE_CHECK: "" });
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(overridden(r.stdout), []);
});

test("a_missing_c_baseline_check_withholds_the_offer", (t) => {
  const f = fixture(t);
  const absent = join(f.dir, "no-such-c-baseline.mjs");
  const r = run(f, "build", { ...C_LEVEL, EPRFS_C_BASELINE_CHECK: absent });
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(skipped(r.stdout), [
    `[gate] epr producer put withheld (the C baseline check ${absent} is not there; gate remains green)`,
  ]);
  assert.ok(!r.calls.some((c) => c[1] === "artifact"));
});

test("a_passing_c_baseline_check_describes_with_the_declared_c_flags_only", (t) => {
  const f = fixture(t);
  // The rest of the C family is the checker's to refuse; the producer never records it.
  const r = run(f, "build", { ...C_LEVEL, CFLAGS: "-O2", CXXFLAGS: "-O2", CC: "gcc", TARGET_CFLAGS: "-mavx2" });
  assertOffered(f, r);
  for (const d of r.calls.filter((c) => c[1] === "artifact" && c[2] === "describe")) {
    const recorded = d.filter((_, i) => d[i - 1] === "--env");
    for (const [k, v] of Object.entries(C_LEVEL)) assert.ok(recorded.includes(`${k}=${v}`), recorded.join(" "));
    const cFamily = recorded.filter((e) => !/^(CARGO_|RUST)/.test(e));
    assert.deepEqual(cFamily.sort(), Object.entries(C_LEVEL).map(([k, v]) => `${k}=${v}`).sort());
  }
  const heard = recognize(r.stdout, r.status);
  assert.deepEqual([...heard.failures, ...heard.notices], [], "an offer that crosses raises nothing");
});

test("unset_c_flags_are_not_recorded", (t) => {
  const f = fixture(t);
  const r = run(f, "build");
  assertOffered(f, r);
  const d = r.calls.find((c) => c[1] === "artifact" && c[2] === "describe");
  assert.ok(!d.some((a) => /^C(XX)?FLAGS/.test(a)), d.join(" "));
});

test("the_declared_target_for_this_host_is_passed_to_describe_from_the_record", (t) => {
  const policy = policyWith(FIXTURE_TARGET);
  policy.declared_targets["riscv64gc-unknown-linux-gnu"] = { isa: "rv64gc", cflags: "-march=rv64gc", workspaces: ["elohim/eprfs"] };
  const f = fixture(t, { policy });
  const r = run(f, "build", C_LEVEL);
  assertOffered(f, r, FIXTURE_TARGET);
  // The C flags the build saw stay recorded beside the declared target.
  for (const d of r.calls.filter((c) => c[1] === "artifact" && c[2] === "describe")) {
    const recorded = d.filter((_, i) => d[i - 1] === "--env");
    for (const [k, v] of Object.entries(C_LEVEL)) assert.ok(recorded.includes(`${k}=${v}`), recorded.join(" "));
  }
});

test("a_failed_message_replay_withholds_the_offer_before_any_describe", (t) => {
  const f = fixture(t, { policy: policyWith(FIXTURE_TARGET) });
  const r = run(f, "build", { ...C_LEVEL, STUB_REPLAY_FAIL: "1" });
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(skipped(r.stdout), [
    "[gate] epr producer put withheld (the build's --message-format=json replay failed: error: could not compile; gate remains green)",
  ]);
  assert.ok(!r.calls.some((c) => c[1] === "artifact"), "nothing is described, keyed or put");
});

test("a_record_with_no_declared_target_for_this_host_and_workspace_passes_none", (t) => {
  const other = "aarch64-unknown-linux-gnu";
  const cases = [
    ["no pool-policy.json", undefined],
    ["no declared_targets", { cargo_env_overrides: {} }],
    ["only a _comment", { declared_targets: { _comment: "nothing declared" } }],
    ["another triple only", policyWith(FIXTURE_TARGET, other)],
  ];
  const elsewhere = policyWith(FIXTURE_TARGET);
  elsewhere.declared_targets[HOST_TRIPLE].workspaces = ["elohim/elohim-storage"];
  cases.push(["this triple, another workspace", elsewhere]);
  for (const [why, policy] of cases) {
    const f = fixture(t, { policy });
    const r = run(f, "build", C_LEVEL);
    try {
      assertOffered(f, r);
    } catch (e) {
      e.message = `${why}: ${e.message}`;
      throw e;
    }
  }
});

test("an_unreadable_or_partial_declared_target_withholds_the_offer_and_never_describes", (t) => {
  const partial = policyWith(FIXTURE_TARGET);
  delete partial.declared_targets[HOST_TRIPLE].cflags;
  const blank = policyWith({ isa: "", cflags: "-march=x86-64" });
  for (const [policy, reason] of [
    [partial, `declared target ${HOST_TRIPLE} in genesis/agentic/pool-policy.json has no cflags`],
    [blank, `declared target ${HOST_TRIPLE} in genesis/agentic/pool-policy.json has no isa`],
    ["{ not json", "genesis/agentic/pool-policy.json cannot be read, so its declared target is unknown"],
  ]) {
    const f = fixture(t, { policy });
    const r = run(f, "build", C_LEVEL);
    assert.equal(r.status, 0, r.stderr);
    assert.deepEqual(skipped(r.stdout), [`[gate] epr producer put withheld (${reason}; gate remains green)`]);
    assert.ok(!r.calls.some((c) => c[1] === "artifact"), "nothing is described, keyed or put");
  }
});

// Ruling 3 (E12 L2a rework): one triple source, the compiler's. An x86_64 build for another libc
// or ABI is not the gnu record's, even on the same machine: it declares nothing, and the C
// baseline check is asked about that triple, not the machine's.
test("the_triple_is_the_compilers_and_an_undeclared_same_architecture_triple_declares_nothing", (t) => {
  for (const host of ["x86_64-unknown-linux-musl", "x86_64-unknown-linux-gnux32"]) {
    const f = fixture(t, { policy: policyWith(FIXTURE_TARGET) });
    const r = run(f, "build", { ...C_LEVEL, STUB_RUSTC_HOST: host });
    try {
      assert.equal(r.status, 0, r.stderr);
      assert.ok(verb(r.calls, "c-baseline", "--triple", host) >= 0, r.calls.map((c) => c.join(" ")).join("\n"));
      assert.equal(verb(r.calls, "c-baseline", "--triple", HOST_TRIPLE), -1, "never the machine's triple");
      const describes = r.calls.filter((c) => c[1] === "artifact" && c[2] === "describe");
      assert.equal(describes.length, 2, r.stdout);
      for (const d of describes) assert.ok(!d.some((a) => a.startsWith("--target-")), d.join(" "));
      assert.equal(r.calls.filter((c) => c[1] === "artifact" && c[2] === "put").length, 2, r.stdout);
    } catch (e) {
      e.message = `${host}: ${e.message}`;
      throw e;
    }
  }
});

test("a_rustc_that_names_no_host_triple_withholds_the_offer", (t) => {
  const f = fixture(t, { policy: policyWith(FIXTURE_TARGET) });
  const r = run(f, "build", { ...C_LEVEL, STUB_RUSTC_HOST: "" });
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(skipped(r.stdout), [
    "[gate] epr producer put withheld (rustc -vV names no host triple, so the build's target is unknown; gate remains green)",
  ]);
  assert.ok(!r.calls.some((c) => c[1] === "artifact"), "nothing is described, keyed or put");
});

test("the_producer_is_off_when_asked", (t) => {
  const f = fixture(t);
  const r = run(f, "build", { EPRFS_PRODUCER: "off" });
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(skipped(r.stdout), ["[gate] epr producer put skipped (EPRFS_PRODUCER=off; gate remains green)"]);
  assert.ok(!r.calls.some((c) => c[1] === "artifact"));
});

// F3 slice 1, behaviour table D: the eprfs gate script runs every step after a red one, ends with
// the first red step's code, and ingests nothing. The real gate-eprfs.sh and gate-steps.sh run
// against the stub cargo and epr, a lint that fails with 101 and a precheck that passes.
test("a_red_lint_runs_every_step_exits_with_its_code_and_ingests_nothing", (t) => {
  const f = fixture(t);
  for (const script of ["gate-eprfs.sh", "gate-steps.sh"]) {
    copyFileSync(join(ROOT, "genesis/orchestrator", script), join(f.repo, "genesis/orchestrator", script));
  }
  writeFileSync(join(f.repo, "genesis/orchestrator/cargo-lint.mjs"),
    "import { appendFileSync } from 'node:fs';\n"
    + "appendFileSync(process.env.STUB_LOG, JSON.stringify(['cargo-lint', ...process.argv.slice(2)]) + '\\n');\n"
    + "process.exit(101);\n");
  mkdirSync(join(f.repo, "scripts/ci"), { recursive: true });
  writeFileSync(join(f.repo, "scripts/ci/publish_eprfs.py"),
    "import json, os, sys\n"
    + "with open(os.environ['STUB_LOG'], 'a') as log: log.write(json.dumps(['precheck', *sys.argv[1:], sys.flags.isolated, sys.flags.no_site]) + '\\n')\n");
  const env = {};
  for (const [k, v] of Object.entries(process.env)) {
    if (!/^(CARGO_|RUST|EPRFS_|GATE_|EPR_|C(XX)?FLAGS)/.test(k)) env[k] = v;
  }
  Object.assign(env, { PATH: `${f.stubs}:${process.env.PATH}`, CARGO_HOME: f.cargoHome, CARGO_TARGET_DIR: f.target, STUB_LOG: f.log,
    STUB_EPR: join(f.stubs, "epr") });
  const r = spawnSync("just", ["--justfile", join(ROOT, "justfile"), "--working-directory", f.repo, "_gate-eprfs"],
    { env, encoding: "utf8", timeout: 60000 });
  assert.equal(r.status, 101, r.stdout + r.stderr);
  assert.deepEqual(r.stdout.split("\n").filter((l) => l.startsWith("gate-steps: running ")),
    ["fmt", "precheck", "lint", "bins", "ark", "test", "nofeature"].map((name) => `gate-steps: running ${name}`));
  assert.deepEqual(r.stderr.split("\n").filter((l) => l.startsWith("gate-steps: ")),
    ["gate-steps: lint failed with exit code 101"]);
  const calls = readFileSync(f.log, "utf8").trim().split("\n").map((l) => JSON.parse(l));
  assert.deepEqual(calls.find((c) => c[0] === "precheck"), ["precheck", "--precheck", 1, 1], "python3 -I -S");
  assert.deepEqual(calls.filter((c) => c[0] === "cargo").map((c) => c.slice(1, 3)),
    [["fmt", "--check"], ["build", "-p"], ["build", "--manifest-path"], ["test", "--no-fail-fast"], ["test", "--no-fail-fast"]]);
  assert.ok(!calls.some((c) => c[0] === "epr" && c[3] === "ingest"), "no ingest after a red step");
  assert.ok(!r.stdout.includes("[gate] epr"), r.stdout);
  // The source state was read once, before the checks, by the one reader (the stub epr on PATH).
  assert.deepEqual(readFileSync(f.log + ".readers", "utf8").trim().split("\n"), [realpathSync(join(f.stubs, "epr"))]);
  // A carried run resolves no reader at all: nothing through the device head, nothing to ingest.
  rmSync(f.log + ".readers");
  const carried = spawnSync("just", ["--justfile", join(ROOT, "justfile"), "--working-directory", f.repo, "_gate-eprfs"],
    { env: { ...env, GATE_RUN_KIND: "carried" }, encoding: "utf8", timeout: 60000 });
  assert.equal(carried.status, 101, carried.stdout + carried.stderr);
  assert.ok(!existsSync(f.log + ".readers"), "a carried gate reads no source state");
});

// F3 item-3 review finding 2: the fallback reader is a bin-store launcher symlink (as
// ~/.local/bin/epr is). Its real path is `bin-launch`, which refuses to run under that name
// (launch.rs launcher-name-invalid); both scripts ask the launcher which release it selects, once,
// and read with that release at both ends.
const STUB_LAUNCHER = `#!/usr/bin/env node
const { appendFileSync } = require('node:fs');
const args = process.argv.slice(2);
appendFileSync(process.env.STUB_LOG, JSON.stringify(['launcher', require('node:path').basename(process.argv[1]), ...args]) + '\\n');
if (require('node:path').basename(process.argv[1]) === 'bin-launch') {
  console.error('REFUSED launcher-name-invalid: bin-launch is the launcher; run a tool through its own name');
  process.exit(2);
}
if (args.join(' ') === 'bin resolve --tool epr --json') {
  console.log(JSON.stringify({ cid: 'bafyreistublaunched', path: process.env.STUB_RELEASE, source: 'session-pin' }));
  process.exit(Number(process.env.STUB_RESOLVE_EXIT || 0));
}
process.exit(3);
`;

function launched(t) {
  const f = fixture(t);
  const release = join(f.dir, "store/epr/bafyreistublaunched/epr");
  mkdirSync(join(f.dir, "store/epr/bafyreistublaunched"), { recursive: true });
  copyFileSync(join(f.stubs, "epr"), release);
  chmodSync(release, 0o755);
  mkdirSync(join(f.dir, "store/bin"), { recursive: true });
  writeFileSync(join(f.dir, "store/bin/bin-launch"), STUB_LAUNCHER);
  chmodSync(join(f.dir, "store/bin/bin-launch"), 0o755);
  rmSync(join(f.stubs, "epr"));
  symlinkSync(join(f.dir, "store/bin/bin-launch"), join(f.stubs, "epr"));
  return { f, release: realpathSync(release) };
}

test("a_launcher_symlink_reader_reads_with_the_release_it_selects_at_both_ends", (t) => {
  const { f, release } = launched(t);
  const r = run(f, "build", { STUB_RELEASE: release, STUB_EPR: release });
  assertOffered(f, r);
  assert.deepEqual(r.readers, [release, release], "both source reads use the launcher's selected release");
  const asked = r.calls.filter((c) => c[0] === "launcher");
  assert.deepEqual(asked.map((c) => c.slice(1)), [["epr", "bin", "resolve", "--tool", "epr", "--json"]],
    "the launcher is asked once, through the name it was found by, never run as bin-launch");
});

test("gate_eprfs_resolves_a_launcher_symlink_reader_to_its_selected_release", (t) => {
  const { f, release } = launched(t);
  for (const script of ["gate-eprfs.sh", "gate-steps.sh"]) {
    copyFileSync(join(ROOT, "genesis/orchestrator", script), join(f.repo, "genesis/orchestrator", script));
  }
  writeFileSync(join(f.repo, "genesis/orchestrator/cargo-lint.mjs"), "process.exit(101);\n");
  mkdirSync(join(f.repo, "scripts/ci"), { recursive: true });
  writeFileSync(join(f.repo, "scripts/ci/publish_eprfs.py"), "\n");
  const env = {};
  for (const [k, v] of Object.entries(process.env)) {
    if (!/^(CARGO_|RUST|EPRFS_|GATE_|EPR_|C(XX)?FLAGS)/.test(k)) env[k] = v;
  }
  Object.assign(env, { PATH: `${f.stubs}:${process.env.PATH}`, CARGO_HOME: f.cargoHome, CARGO_TARGET_DIR: f.target, STUB_LOG: f.log,
    STUB_EPR: release, STUB_RELEASE: release });
  const r = spawnSync("just", ["--justfile", join(ROOT, "justfile"), "--working-directory", f.repo, "_gate-eprfs"],
    { env, encoding: "utf8", timeout: 60000 });
  assert.equal(r.status, 101, r.stdout + r.stderr);
  assert.deepEqual(readFileSync(f.log + ".readers", "utf8").trim().split("\n"), [release],
    "the before-read is the launcher's selected release, not none");
});

// F3 late-commits review, small 2: the resolver's own exit decides. A launcher that prints a valid
// path but exits non-zero selects no reader in either script (a pipe into the JSON parser used to
// lose that exit).
test("a_failing_resolver_selects_no_reader_even_when_it_prints_a_path", (t) => {
  const { f, release } = launched(t);
  const r = run(f, "build", { STUB_RELEASE: release, STUB_EPR: release, STUB_RESOLVE_EXIT: "1" });
  assert.deepEqual(r.readers, [], "eprfs-ingest.sh reads no source state through a failing resolver");
  for (const script of ["gate-eprfs.sh", "gate-steps.sh"]) {
    copyFileSync(join(ROOT, "genesis/orchestrator", script), join(f.repo, "genesis/orchestrator", script));
  }
  writeFileSync(join(f.repo, "genesis/orchestrator/cargo-lint.mjs"), "process.exit(101);\n");
  mkdirSync(join(f.repo, "scripts/ci"), { recursive: true });
  writeFileSync(join(f.repo, "scripts/ci/publish_eprfs.py"), "\n");
  rmSync(f.log + ".readers", { force: true });
  const env = {};
  for (const [k, v] of Object.entries(process.env)) {
    if (!/^(CARGO_|RUST|EPRFS_|GATE_|EPR_|C(XX)?FLAGS)/.test(k)) env[k] = v;
  }
  Object.assign(env, { PATH: `${f.stubs}:${process.env.PATH}`, CARGO_HOME: f.cargoHome, CARGO_TARGET_DIR: f.target, STUB_LOG: f.log,
    STUB_EPR: release, STUB_RELEASE: release, STUB_RESOLVE_EXIT: "1" });
  const g = spawnSync("just", ["--justfile", join(ROOT, "justfile"), "--working-directory", f.repo, "_gate-eprfs"],
    { env, encoding: "utf8", timeout: 60000 });
  assert.equal(g.status, 101, g.stdout + g.stderr);
  assert.ok(!existsSync(f.log + ".readers"), "gate-eprfs.sh reads no source state through a failing resolver");
});

// Row 328: the gate's build runs cargo under one fixed PATH, the mesh's own (native-build-path.sh), so
// the method that records PATH is the same in every session. The tests keep the session's PATH.
const fixedPath = (f) => `${f.cargoHome}/bin:/usr/local/bin:/usr/bin:/bin`;
const started = (f) => readFileSync(f.log + ".path", "utf8").trim().split("\n").map((l) => {
  const row = JSON.parse(l);
  return { args: row.slice(0, -1), path: row.at(-1).PATH };
});
const pathsOf = (f, ...prefix) => started(f).filter((c) => prefix.every((p, i) => c.args[i] === p)).map((c) => c.path);

function wholeGate(f, extra = {}) {
  for (const script of ["gate-eprfs.sh", "gate-steps.sh"]) {
    copyFileSync(join(ROOT, "genesis/orchestrator", script), join(f.repo, "genesis/orchestrator", script));
  }
  writeFileSync(join(f.repo, "genesis/orchestrator/cargo-lint.mjs"), "");
  mkdirSync(join(f.repo, "scripts/ci"), { recursive: true });
  writeFileSync(join(f.repo, "scripts/ci/publish_eprfs.py"), "\n");
  const env = {};
  for (const [k, v] of Object.entries(process.env)) {
    if (!/^(CARGO_|RUST|EPRFS_|GATE_|EPR_|C(XX)?FLAGS)/.test(k)) env[k] = v;
  }
  Object.assign(env, { PATH: `${f.stubs}:${process.env.PATH}`, CARGO_HOME: f.cargoHome, CARGO_TARGET_DIR: f.target,
    STUB_LOG: f.log, STUB_EPR: join(f.stubs, "epr"), GATE_RECORD: "off", ...extra });
  const r = spawnSync("bash", ["genesis/orchestrator/gate-eprfs.sh"], { cwd: f.repo, env, encoding: "utf8", timeout: 60000 });
  return { ...r, session: env.PATH };
}

test("the_gate_builds_under_the_fixed_path_and_tests_under_the_sessions", (t) => {
  const f = fixture(t);
  const r = wholeGate(f);
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.deepEqual(pathsOf(f, "cargo", "build"), Array(3).fill(fixedPath(f)), "bins, ark and the ingest's build");
  assert.deepEqual(pathsOf(f, "cargo", "test"), Array(2).fill(r.session), "test and nofeature");
});

test("two_sessions_with_different_paths_build_and_describe_under_one", (t) => {
  const seen = ["session-a", "session-b"].map((session) => {
    const f = fixture(t, { policy: policyWith(FIXTURE_TARGET) });
    const r = run(f, "build", { PATH: `/${session}:${f.stubs}:${process.env.PATH}` });
    assertOffered(f, r, FIXTURE_TARGET);
    const named = (...prefix) => [...new Set(pathsOf(f, ...prefix))].map((p) => p.replaceAll(f.dir, "<dir>"));
    return { build: named("cargo", "build"), rustc: named("rustc"), check: named("c-baseline"), describe: named("epr", "artifact", "describe"),
      key: named("epr", "artifact", "key") };
  });
  const only = ["<dir>/cargo-home/bin:/usr/local/bin:/usr/bin:/bin"];
  assert.deepEqual(seen[0], { build: only, rustc: only, check: only, describe: only, key: only });
  assert.deepEqual(seen[1], seen[0]);
});

test("put_keeps_the_sessions_path_where_brit_build_ref_is", (t) => {
  const f = fixture(t);
  run(f, "build");
  assert.deepEqual([...new Set(pathsOf(f, "epr", "artifact", "put"))], [`${f.stubs}:${process.env.PATH}`]);
});

// cc and ld come from the device's own /usr/bin where it has them, so only the two proxies can be
// taken away through the scripts; the helper itself is asked about all four below.
for (const tool of ["cargo", "rustc"]) {
  test(`a_build_path_without_${tool}_is_refused_and_never_built_with_the_sessions`, (t) => {
    const f = fixture(t);
    rmSync(join(f.cargoHome, "bin", tool));
    const r = wholeGate(f);
    assert.equal(r.status, 1, r.stdout + r.stderr);
    assert.match(r.stderr, new RegExp(`${tool} not found on the fixed build PATH ${f.cargoHome}/bin:`));
    assert.ok(!existsSync(f.log + ".path") || !pathsOf(f, "cargo").length, "no cargo ran, under any PATH");
    const ingest = run(f, "build");
    assert.equal(ingest.status, 1, ingest.stdout + ingest.stderr);
    assert.match(ingest.stderr, new RegExp(`${tool} not found on the fixed build PATH`));
    assert.equal(verb(ingest.calls, "cargo", "build"), -1);
  });
}

test("each_of_the_four_build_tools_is_required_by_name", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "native-build-path-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const tools = ["cargo", "rustc", "cc", "ld"];
  for (const name of tools) writeFileSync(join(dir, name), "#!/bin/sh\n", { mode: 0o755 });
  const ask = () => spawnSync("/bin/bash", ["-uc", `. "$1"; dir="$2"; native_build_path() { echo "$dir"; }; native_build_tools`, "ask",
    join(ROOT, "genesis/orchestrator/native-build-path.sh"), dir], { env: { PATH: process.env.PATH, HOME: dir }, encoding: "utf8" });
  assert.equal(ask().status, 0, ask().stderr);
  for (const name of tools) {
    chmodSync(join(dir, name), 0o644);
    const r = ask();
    assert.equal(r.status, 1, name);
    assert.match(r.stderr, new RegExp(`^build PATH: ${name} not found on the fixed build PATH ${dir};`), "the session's own does not stand in");
    chmodSync(join(dir, name), 0o755);
  }
});

test("the_mesh_and_the_gate_read_the_build_path_from_one_home", (t) => {
  const home = mkdtempSync(join(tmpdir(), "native-build-path-home-"));
  t.after(() => rmSync(home, { recursive: true, force: true }));
  const env = { PATH: process.env.PATH, HOME: home, MESH_DIR: join(home, "mesh") };
  const ask = (script, extra = {}) => {
    const r = spawnSync("bash", ["-c", script, "ask", ROOT], { env: { ...env, ...extra }, encoding: "utf8" });
    assert.equal(r.status, 0, r.stderr);
    return r.stdout.trim().split("\n").at(-1);
  };
  const homeOf = '. "$1/genesis/orchestrator/native-build-path.sh"; native_build_path';
  const mesh = 'source "$1/app/elohim-app/scripts/hc-mesh.sh" >/dev/null; mesh_build_record_env elohim-storage ""; echo "$MESH_BUILD_PATH"';
  assert.equal(ask(homeOf), `${home}/.cargo/bin:/usr/local/bin:/usr/bin:/bin`);
  for (const extra of [{}, { CARGO_HOME: "/opt/x/cargo" }]) assert.equal(ask(mesh, extra), ask(homeOf, extra));
  const literal = "/usr/local/bin:/usr/bin:/bin";
  for (const path of ["app/elohim-app/scripts/hc-mesh.sh", ...["gate-eprfs.sh", "eprfs-ingest.sh", "eprfs-produce.sh", "ark-deliver.sh"]
    .map((name) => `genesis/orchestrator/${name}`)]) {
    assert.ok(!readFileSync(join(ROOT, path), "utf8").includes(literal), `${path} holds a copy of the build PATH`);
  }
});
