import { describe, test } from "node:test";
import assert from "node:assert/strict";
import {
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { spawn, spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { MARKERS } from "./gate-landing-markers.mjs";
import { runBounded } from "./test-lanes.mjs";

const ROOT = fileURLToPath(new URL("../../", import.meta.url));
const ZERO = "0".repeat(40),
  BASE = "1".repeat(40),
  HEAD = "2".repeat(40);
const cleanEnv = Object.fromEntries(
  Object.entries(process.env).filter(
    ([k]) => !k.startsWith("GIT_") || k.startsWith("GIT_CONFIG_"),
  ),
);

function sliceHook(a, b) {
  const s = readFileSync(join(ROOT, ".husky/pre-push.bash"), "utf8");
  const x = s.indexOf(a),
    y = s.indexOf(b, x);
  assert.ok(x >= 0 && y > x, `actual hook slice ${a}`);
  return s.slice(x, y);
}
const hookBlock = () =>
  sliceHook("# ── Berth: integration claims", "# ── Berth: claims taken");
const phaseLBlock = () =>
  sliceHook("# ── Phase L: land in the CAS window", "# ── Phase L: end");

const STUB_GIT = `#!/usr/bin/env bash
here="$(cd "$(dirname "$0")" && pwd)"
case "$1" in
 config) echo fixture@example.test;; cat-file) exit 0;; log) cat "$here/message";;
 fetch) [ -z "\${FETCH_SLEEP-}" ] || sleep "$FETCH_SLEEP"; exit 0;;
 merge-base) exit "\${MOVED:-0}";;
 ls-remote) echo x >> "$here/ls-remote.log"; [ -z "\${LS_REMOTE_HANG-}" ] || { trap '' TERM; sleep 30; }; [ -z "\${LS_REMOTE_RC-}" ] || exit "$LS_REMOTE_RC"; if [ -f "$here/remote-sha" ]; then printf '%s\\t%s\\n' "$(cat "$here/remote-sha")" "$3"; else [ -z "\${REMOTE_SHA-}" ] || printf '%s\\t%s%s\\n' "$REMOTE_SHA" "\${REMOTE_UNDER-}" "$3"; fi;;
 rev-parse) case "$*" in *--git-common-dir*) echo "$HOOK_WORK_TREE/common";; *FETCH_HEAD*) echo "\${FETCH_HEAD_SHA:-${BASE}}";; *) echo "\${HEAD_SHA:-${HEAD}}";; esac;;
 diff|rebase) exit 0;; *) echo "unexpected git: $*" >&2; exit 99;;
esac
`;

const STUB_BERTH = `#!/usr/bin/env bash
here="$(cd "$(dirname "$0")" && pwd)"
printf '%s|%s|sid=%s|owner=%s|ppid=%s|self=%s\\n' "$(date +%s.%N)" "$*" "\${ELOHIM_SESSION_ID-}" "\${ELOHIM_SESSION_OWNER_PID-}" "$PPID" "$$" >> "$here/calls.log"
mode(){ node -e 'let j=JSON.parse(process.env.BERTH_MODES||"{}");process.stdout.write(String(j[process.argv[1]]??"0"))' "$1"; }
case "$1" in
 capabilities) echo "\${CAPABILITIES-}"; exit "\${CAP_RC:-0}";;
 session-show) if [ "\${SESSION_HELD-}" = 1 ]; then echo '{"mooring":{"session":"claude-9"},"leases":{"dev-integration":{"claimed_at":1001.125}}}'; else echo '{"mooring":{"session":"claude-9"},"leases":{}}'; fi;;
 moor) exit "\${MOOR_RC:-0}";; unmoor) sleep "\${UNMOOR_S:-0}"; exit 0;;
 owner-check) m=$(mode "owner:$2");
  if [[ "$m" == unread* ]]; then echo x >> "$here/owner-asked"; if [ "$m" = unread ] || [ "$(wc -l < "$here/owner-asked")" -le 2 ]; then echo "$2: REFUSED — the steward lease view did not answer: timed out after 10 seconds" >&2; exit 3; fi; exit 0; fi; [ "$m" = 0 ] && exit 0; echo "$2: REFUSED — held by a watcher" >&2; exit "$m";;
 release) m=$(mode "release:$2"); [ "$m" = 0 ] || { echo "$2: release failed" >&2; exit 1; }; echo "$2: released"; exit 0;;
 claim)
  if [[ " $* " == *" --ready "* ]]; then
   case "$(mode ready)" in
    3) echo "$2: would not be confirmed now — did:key:z6MkSlow is exchanging (its last head was folded 25s ago) but has not acknowledged this device's seq 50 (it acknowledges 44) within the 12s probe"; echo "  cure: restart the peer daemon on did:key:z6MkSlow (\\\`epr peer serve\\\` there), or wait until it acknowledges again"; echo "lane-ready@1 verdict=cannot resource=$2"; exit 3;;
    B) exit 3;;
    G) echo "berth: proxy failed" >&2; exit 3;;
    A) echo "$2: would not be confirmed now — did:key:z6MkSlow"; echo "lane-ready@1 verdict=cannot resource=$2 "; exit 3;;
    R) echo "lane-ready@1 verdict=cannot resource=$2" >&2; exit 3;;
    C) echo "lane-ready@1 verdict=cannot resource=$2"; echo "$2: a line after the verdict"; exit 3;;
    S) echo "$2: did:key:z6MkGone is silent (its last head was folded 200s ago, past freshness_s 90s)"; exit 0;;
    X) echo "$2: lane not judged — the steward lease view did not answer" ; exit 1;;
    T) trap '' TERM; sleep 300;;
   esac
   exit 0
  fi
  [ ! -f "$here/hang" ] || { trap '' TERM; sleep 300; }
  [ ! -f "$here/refuse" ] || { echo "$2: REFUSED — held by did:key:z6MkOther/claude-2" >&2; exit 3; }
  check=0; [[ " $* " != *" --check "* ]] || check=1
  if [ "$check" -eq 0 ]; then echo "$2" >> "$here/claim-records.log"; fi
  n=$(grep -c "^$2$" "$here/claim-records.log" 2>/dev/null || true); m=$(mode "$2"); token=1001.125
  if [ "$check" -eq 1 ]; then
   case "$m" in
    W|D) f="$here/override-at"; at=$(cat "$f"); if [ "$(( $(date +%s%N) / 1000000 ))" -lt "$at" ]; then echo "$2: WAITING — unconfirmed: sibling — override on the record" >&2; exit 1; fi; echo "$2: effective for \${ELOHIM_SESSION_ID:-claude-9}"; exit 0;;
    P|V) echo "$2: effective for \${ELOHIM_SESSION_ID:-claude-9}"; exit 0;;
    Q) echo "$2: WAITING — unconfirmed: sibling — override on the record" >&2; exit 1;;
    X) echo "the steward lease view did not answer" >&2; exit 1;;
    H) echo "$2: REFUSED — held by did:key:z6MkDeviceA/claude-1 since 2026-10-23T15:28:09Z" >&2; exit 3;;
    M) echo x >> "$here/sightings"; k=$(wc -l < "$here/sightings"); at=$(( $(date +%s) + 60 + 30 * k )); echo "$2: WAITING — unconfirmed: did:key:z6MkSlow — override effective at $(date -u -d "@$at" +%Y-%m-%dT%H:%M:%SZ)" >&2; exit 1;;
    Z) at=$(( $(date +%s) + 60 )); echo "$2: WAITING — unconfirmed: did:key:z6MkNew — override effective at $(date -u -d "@$at" +%Y-%m-%dT%H:%M:%SZ)" >&2; echo "  waiting: did:key:z6MkNew to acknowledge our seq 5 (has not acknowledged yet; no head held here)" >&2; exit 1;;
    Y) at=$(( $(date +%s) + 90 )); echo "$2: WAITING — unconfirmed: did:key:z6MkOtherB — override effective at $(date -u -d "@$at" +%Y-%m-%dT%H:%M:%SZ)" >&2; exit 1;;
   esac
  fi
  [ "$m" != O ] || token=1009.500
  [ "$m" != N ] || [ "$n" -lt 2 ] || token=1009.500
  case "$m" in
   3) echo "$2: REFUSED — held by did:key:z6MkDeviceA/claude-1" >&2; exit 3;;
   F) if [ "$n" -le 1 ]; then echo "$2: REFUSED — self-demoted: no head from did:key:z6MkDeviceA within 570s" >&2; exit 3; fi;;
   U) echo "$2: renewed here, but the renew record did not reach this device's channel store" >&2; exit 1;;
   L) if [ "$n" -eq 2 ]; then echo "berth: epr session: REFUSED lock-timeout: store lock remained busy for 5s" >&2; exit 1; fi;;
   K) if [ "$n" -ge 2 ]; then echo "berth: epr session: REFUSED lock-timeout: store lock remained busy for 5s" >&2; exit 1; fi;;
   unread|unread-2|unread-renew|unread-renew-1)
    # The view never answers, answers at the third ask, never answers a renewal, or misses one renewal.
    case "$m" in unread) no=1;; unread-2) no=$((n <= 2));; unread-renew) no=$((n >= 2));; *) no=$((n == 2));; esac
    [ "$no" = 0 ] || { echo "$2: REFUSED — the steward lease view did not answer: timed out after 10 seconds" >&2; exit 3; };;
   unack|unack-2|unack-held|unack-daemon)
    # No acknowledgement ever, or only at the third claim; or another device takes the lane after the first.
    [ "$m" != unack-held ] || [ "$n" -lt 2 ] || { echo "$2: REFUSED — held by did:key:z6MkDeviceA/claude-1" >&2; exit 3; }
    [ "$m" = unack-2 ] && [ "$n" -gt 2 ] || { echo "$2: REFUSED — unconfirmed: did:key:z6MkSlow did not acknowledge within 10s" >&2
     [ "$m" != unack-daemon ] || echo "(this device's peer daemon is not running: start it with epr peer serve)" >&2
     exit 3; };;
   E) echo Traceback >&2; exit 1;;
   M) at=$(( $(date +%s) + 60 )); echo "$2: REFUSED — unconfirmed: did:key:z6MkSlow — override effective at $(date -u -d "@$at" +%Y-%m-%dT%H:%M:%SZ) — override on the record" >&2; echo "  override_at_ms=$((at * 1000)) claimed_at=1001.125" >&2; exit 3;;
   Z) at=$(( $(date +%s) + 60 )); echo "$2: REFUSED — unconfirmed: did:key:z6MkNew — override effective at $(date -u -d "@$at" +%Y-%m-%dT%H:%M:%SZ) — override on the record" >&2; echo "  waiting: did:key:z6MkNew to acknowledge our seq 5 (has not acknowledged yet; no head held here)" >&2; echo "  override_at_ms=$((at * 1000)) claimed_at=1001.125" >&2; exit 3;;
   Y) at=$(( $(date +%s) + 60 )); echo "$2: REFUSED — unconfirmed: did:key:z6MkOtherA — override effective at $(date -u -d "@$at" +%Y-%m-%dT%H:%M:%SZ) — override on the record" >&2; echo "  override_at_ms=$((at * 1000)) claimed_at=1001.125" >&2; exit 3;;
   W|D)
    f="$here/override-at"; [ -f "$f" ] || printf %s "$(( $(( $(date +%s%N) / 1000000 )) + \${STUB_OVERRIDE_IN_MS:-1500} ))" > "$f"; at=$(cat "$f")
    if [ "$(( $(date +%s%N) / 1000000 ))" -lt "$at" ]; then extra=""; [ "$m" != D ] || extra=" (this device's peer daemon is not running: start it with epr peer serve)"; echo "$2: REFUSED — unconfirmed: sibling$extra — override on the record" >&2; echo "  override_at_ms=$at claimed_at=1001.125" >&2; exit 3; fi;;
   V)
    if [ "$n" -eq 1 ]; then at="$(( $(( $(date +%s%N) / 1000000 )) + 60000 ))"; echo "$2: REFUSED — unconfirmed: sibling — override on the record" >&2; echo "  override_at_ms=$at claimed_at=1001.125" >&2; exit 3; fi
    echo "$2: renewed here, but the renew record did not reach this device's channel store" >&2; exit 1;;
   P|Q|X|H)
    if [ "$n" -eq 1 ]; then at="$(( $(( $(date +%s%N) / 1000000 )) + 60000 ))"; echo "$2: REFUSED — unconfirmed: sibling — override on the record" >&2; echo "  override_at_ms=$at claimed_at=1001.125" >&2; exit 3; fi
    [ "$m" != Q ] || { echo "$2: REFUSED — unconfirmed: sibling" >&2; exit 3; }
    [ "$m" != X ] || { echo "the steward lease view did not answer" >&2; exit 1; }
    [ "$m" != H ] || { echo "$2: REFUSED — held by did:key:z6MkDeviceA/claude-1" >&2; exit 3; };;
  esac
  [ "$n" -gt 1 ] || [ "$m" = R ] && verb=renewed || verb=claimed
  echo "$2: $verb by \${ELOHIM_SESSION_ID:-claude-9} claimed_at=$token";;
esac
`;

function fixture(t, message = "feat: land") {
  const dir = mkdtempSync(join(tmpdir(), "prepush-berth-"));
  // A settle agent may still be writing its last line here when a test ends.
  t.after(() => rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 }));
  const bin = join(dir, "genesis/agentic/bin");
  mkdirSync(bin, { recursive: true });
  mkdirSync(join(dir, "common"));
  writeFileSync(join(bin, "message"), message);
  writeFileSync(join(bin, "git"), STUB_GIT);
  writeFileSync(join(bin, "berth"), STUB_BERTH);
  chmodSync(join(bin, "git"), 0o755);
  chmodSync(join(bin, "berth"), 0o755);
  writeFileSync(
    join(dir, "genesis/agentic/pool-policy.json"),
    JSON.stringify({
      berth: {
        channel: { max_skew_s: 0, fence_margin_s: 0, confirm_wait_s: 0 },
      },
    }),
  );
  return { dir, bin, common: join(dir, "common"), base: BASE, head: HEAD };
}
const deadPid = () =>
  spawnSync("sh", ["-c", "echo $$"], { encoding: "utf8" }).stdout.trim();
function scriptFor(fx, o = {}) {
  const ref = o.ref ?? "refs/heads/dev",
    local = o.local ?? fx.head,
    after = o.after ?? "echo GATES-RAN; hook_pass";
  return `set -o pipefail\nexport -n LANDING_LANE\ndevice_epr(){ echo "$EPR_BIN"; }\nexport HOOK_PID=$$\nZERO_SHA=${ZERO}\nexport HOOK_WORK_TREE='${fx.dir}'\nPUSH_LINES=('refs/heads/feature ${local} ${ref} ${fx.base}')\n${hookBlock()}${phaseLBlock()}${after}\n`;
}
function envFor(fx, e = {}) {
  return {
    ...cleanEnv,
    PATH: `${fx.bin}:${cleanEnv.PATH}`,
    ELOHIM_DEVICE_KEY_FILE: join(fx.dir, "none"),
    EPR_BIN: "",
    ELOHIM_SESSION_ID: "",
    ELOHIM_SESSION_OWNER_PID: "",
    BERTH_MODES: "{}",
    PHASE_L_PUSH_PID: deadPid(),
    REMOTE_SHA: fx.head,
    ...e,
  };
}
// The landing's calls. The read-only lane probe before the gates (`claim … --ready`) is left out
// unless `probe` asks for it: the landing tests below count the claims Phase L writes.
function calls(fx, probe = false) {
  return existsSync(join(fx.bin, "calls.log"))
    ? readFileSync(join(fx.bin, "calls.log"), "utf8")
        .trim()
        .split("\n")
        .filter(Boolean)
        .filter((l) => probe || !l.split("|")[1].includes(" --ready"))
    : [];
}
const argv = (l) => l.split("|")[1];
const claimChecks = (c) =>
  c.filter((l) => argv(l).startsWith("claim dev-integration ") && argv(l).includes(" --check "));
const claimWrites = (c) =>
  c.filter((l) => argv(l).startsWith("claim dev-integration ") && !argv(l).includes(" --check "));
const field = (l, k) =>
  l
    .split("|")
    .find((x) => x.startsWith(`${k}=`))
    ?.slice(k.length + 1) ?? "";
async function runBlock(fx, o = {}) {
  const r = await runBounded("bash", ["-c", scriptFor(fx, o)], {
    cwd: fx.dir,
    timeout: o.timeout ?? 12000,
    env: envFor(fx, o.env),
  });
  assert.equal(r.timedOut, false, r.stderr); // a hang is red whatever a case asserts
  return { ...r, out: `${r.stdout}${r.stderr}`, calls: calls(fx), all: calls(fx, true) };
}
function runAsync(fx, o = {}) {
  const child = spawn("bash", ["-c", scriptFor(fx, o)], {
    cwd: fx.dir,
    env: envFor(fx, o.env),
    stdio: ["ignore", "pipe", "pipe"],
  });
  let a = "",
    b = "";
  child.stdout.on("data", (x) => (a += x));
  child.stderr.on("data", (x) => (b += x));
  const done = new Promise((resolve) =>
    child.on("close", (status, signal) =>
      resolve({ status, signal, out: a + b, calls: calls(fx) }),
    ),
  );
  return { child, done };
}
async function pollCalls(fx, p, ms = 5000) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    const c = calls(fx);
    if (p(c)) return c;
    await new Promise((r) => setTimeout(r, 25));
  }
  const c = calls(fx);
  assert.ok(p(c), `poll timeout:\n${c.join("\n")}`);
  return c;
}
async function pollSettle(fx, p, ms = 5000) {
  const path = join(fx.common, "landing/settle.log"),
    end = Date.now() + ms;
  while (Date.now() < end) {
    const s = existsSync(path) ? readFileSync(path, "utf8") : "";
    if (p.test(s)) return s;
    await new Promise((r) => setTimeout(r, 25));
  }
  const s = existsSync(path) ? readFileSync(path, "utf8") : "";
  assert.match(s, p);
  return s;
}
const release = (c) =>
  c.find((l) => argv(l).startsWith("release dev-integration "));
async function stop(child) {
  if (child.exitCode === null) child.kill("SIGTERM");
  await new Promise((r) => child.once("close", r));
}

// Almost all of this file's wall is the hook's own waits (polls, deadlines, renewals), so the cases run
// side by side. Each owns its fixture directory, stub bin, fake /proc and pushing process, and no case
// changes this process. runBlock is therefore asynchronous: a spawnSync would stop every other case.
describe("prepush berth", { concurrency: 8 }, () => {
test("prepush_refuses_at_the_landing_while_a_peer_holds_dev_integration", async (t) => {
  const fx = fixture(t),
    r = await runBlock(fx, { env: { BERTH_MODES: '{"dev-integration":"3"}' } });
  assert.equal(r.status, 1, r.out);
  assert.ok(r.out.indexOf("GATES-RAN") < r.out.indexOf("REFUSED"), r.out);
  assert.match(r.out, /Your gates are recorded/);
  assert.equal(
    r.calls.some((l) => argv(l).startsWith("release ")),
    false,
  );
  await pollCalls(fx, (c) =>
    c.some((l) => argv(l).startsWith("unmoor --session pre-push-")),
  );
});
test("prepush_gate_failure_makes_no_berth_call", async (t) => {
  const fx = fixture(t),
    r = await runBlock(fx, { after: "echo GATE-FAILED; exit 1" });
  assert.equal(r.status, 1, r.out);
  // Only the read-only lane probe, before the gates: no claim, moor or release.
  assert.deepEqual(r.all.map(argv), ["claim dev-integration --ready --ttl 600"]);
});
// The lane probe (backlog row 224): `berth claim dev-integration --ready`, read-only, before any gate.
const laneRefusal =
  /\[pre-push\] REFUSED before any gate \(\d+s\): dev-integration would not be confirmed now \(above\)\. Nothing was run\./;
test("lane_probe_refuses_before_any_gate_when_a_sibling_exchanges_but_does_not_acknowledge", async (t) => {
  const r = await runBlock(fixture(t), {
    env: { BERTH_MODES: '{"ready":"3"}', BERTH_PREPUSH_LANE_PROBE: "refuse" },
  });
  assert.equal(r.status, 1, r.out);
  assert.match(r.out, laneRefusal);
  assert.match(r.out, /\[pre-push\] lane probe: dev-integration: would not be confirmed now — did:key:z6MkSlow is exchanging \(its last head was folded 25s ago\)/);
  assert.match(r.out, /\[pre-push\] lane probe:   cure: restart the peer daemon on did:key:z6MkSlow/);
  assert.doesNotMatch(r.out, /GATES-RAN/);
  assert.doesNotMatch(r.out, /lane-ready@1/, "the verdict line is read, not printed");
  assert.deepEqual(r.all.map(argv), ["claim dev-integration --ready --ttl 600"], "no lease written");
});
// Review of 901af069a3: a 15 s observation does not decide a claim made after the gates, so the
// default is warn: the line names the device and its head age, and the push continues.
test("lane_probe_warns_by_default_and_runs_the_gates", async (t) => {
  for (const env of [{ BERTH_MODES: '{"ready":"3"}' }, { BERTH_MODES: '{"ready":"3"}', BERTH_PREPUSH_LANE_PROBE: "warn" }]) {
    const r = await runBlock(fixture(t), { env });
    assert.equal(r.status, 0, r.out);
    assert.match(r.out, /\[pre-push\] lane probe: dev-integration: would not be confirmed now — did:key:z6MkSlow is exchanging \(its last head was folded 25s ago\)/);
    assert.match(r.out, /\[pre-push\] lane probe: dev-integration would not be confirmed now \(above\); continuing \(BERTH_PREPUSH_LANE_PROBE=warn\)/);
    assert.doesNotMatch(r.out, laneRefusal);
    assert.ok(r.out.indexOf("continuing") < r.out.indexOf("GATES-RAN"), r.out);
  }
});
// Exit 3 alone is no verdict: berth exits 3 elsewhere (a proxy failure). Only exit 3 whose LAST stdout
// line is exactly `lane-ready@1 verdict=cannot resource=dev-integration` refuses, byte for byte: not an
// empty exit 3 (B), a stderr-only one (G), the line with a trailing space (A), on stderr (R), or present
// but not last (C).
test("lane_probe_refuses_only_on_exit_3_with_its_exact_verdict_line", async (t) => {
  for (const mode of ["B", "G", "A", "R", "C"]) {
    const r = await runBlock(fixture(t), {
      env: { BERTH_MODES: `{"ready":"${mode}"}`, BERTH_PREPUSH_LANE_PROBE: "refuse" },
    });
    assert.equal(r.status, 0, `${mode}: ${r.out}`);
    assert.match(r.out, /\[pre-push\] lane probe: probe gave no verdict \(berth exit 3 without its verdict line\); the push continues/, mode);
    assert.doesNotMatch(r.out, laneRefusal, mode);
    assert.match(r.out, /GATES-RAN/, mode);
  }
});
test("lane_probe_off_asks_nothing", async (t) => {
  const r = await runBlock(fixture(t), {
    env: { BERTH_MODES: '{"ready":"3"}', BERTH_PREPUSH_LANE_PROBE: "off" },
  });
  assert.equal(r.status, 0, r.out);
  assert.equal(r.all.some((l) => argv(l).includes("--ready")), false, r.all.join("\n"));
});
test("lane_probe_lines_for_a_silent_sibling_or_an_unreadable_view_continue", async (t) => {
  for (const [mode, line] of [
    ["S", /\[pre-push\] lane probe: dev-integration: did:key:z6MkGone is silent/],
    ["X", /\[pre-push\] lane probe: not judged \(berth exit 1\); the push continues/],
  ]) {
    const r = await runBlock(fixture(t), { env: { BERTH_MODES: `{"ready":"${mode}"}` } });
    assert.equal(r.status, 0, `${mode}: ${r.out}`);
    assert.match(r.out, line);
    assert.match(r.out, /GATES-RAN/);
  }
});
test("lane_probe_is_cut_at_twenty_seconds", { timeout: 40000 }, async (t) => {
  const started = Date.now(),
    r = await runBlock(fixture(t), {
      env: { BERTH_MODES: '{"ready":"T"}' },
      timeout: 35000,
    });
  assert.equal(r.status, 0, r.out);
  // The fake probe sleeps 300 s, so this bound proves the cut and leaves a busy device ten seconds.
  assert.ok(Date.now() - started < 30000, `${Date.now() - started} ms`);
  assert.match(r.out, /lane probe: not judged \(berth exit 1(24|37)\)/);
  assert.match(r.out, /GATES-RAN/);
});
test("a_hand_over_push_never_runs_the_lane_probe", async (t) => {
  const r = await runBlock(fixture(t), {
    ref: "refs/heads/self/roll",
    env: { BERTH_MODES: '{"ready":"3"}' },
  });
  assert.equal(r.status, 0, r.out);
  assert.deepEqual(r.all, []);
});
test("prepush_passing_push_releases_only_after_the_push_exits", async (t) => {
  const fx = fixture(t),
    s = spawn("sleep", ["30"]);
  t.after(() => s.kill("SIGKILL"));
  const r = await runBlock(fx, { env: { PHASE_L_PUSH_PID: String(s.pid) } });
  assert.equal(r.status, 0, r.out);
  await new Promise((x) => setTimeout(x, 1100));
  assert.equal(release(calls(fx)), undefined);
  await stop(s);
  const c = await pollCalls(fx, (x) => !!release(x));
  assert.match(argv(release(c)), /--expected-claimed-at 1001\.125$/);
  await pollSettle(
    fx,
    /settle \S+ (landed|did-not-land) dev=\S* tool=git held=\d+s released=ok/,
  );
});
test("prepush_agent_owns_its_session", async (t) => {
  const fx = fixture(t),
    s = spawn("sleep", ["30"]);
  t.after(() => s.kill("SIGKILL"));
  const h = runAsync(fx, { env: { PHASE_L_PUSH_PID: String(s.pid) } }),
    r = await h.done;
  assert.equal(r.status, 0, r.out);
  await stop(s);
  const c = await pollCalls(fx, (x) => !!release(x)),
    m = c.find((l) => argv(l).startsWith("moor --session pre-push-")),
    pid = argv(m).match(/ --pid (\d+) /)[1],
    sid = field(m, "sid"),
    ac = c.filter((l) => field(l, "sid") === sid);
  assert.ok(
    ac.every((l) => field(l, "owner") === pid),
    `phase_l_agent owner must equal moor --pid ${pid}:\n${ac.join("\n")}`,
  );
});
test("build_edge_owner_checks_alpha_fleet_and_jenkins_dispatch", async (t) => {
  let fx = fixture(t, "deploy [build:edge]"),
    r = await runBlock(fx, { env: { BERTH_MODES: '{"owner:alpha-fleet":"3"}' } });
  assert.equal(r.status, 1, r.out);
  assert.equal(r.calls.filter((l) => argv(l).startsWith("claim ")).length, 1);
  assert.deepEqual(
    r.calls.filter((l) => argv(l).startsWith("owner-check ")).map(argv),
    ["owner-check alpha-fleet --action push to dev"],
  );
  assert.match(r.out, /is held by a watcher/);
  await pollCalls(fx, (c) => !!release(c));
  fx = fixture(t, "deploy [build:edge]");
  r = await runBlock(fx);
  assert.deepEqual(
    r.calls.filter((l) => argv(l).startsWith("owner-check ")).map(argv),
    [
      "owner-check alpha-fleet --action push to dev",
      "owner-check jenkins-dispatch --action push to dev",
    ],
  );
});
test("build_app_owner_checks_only_jenkins_dispatch", async (t) => {
  const r = await runBlock(fixture(t, "x [build:app]"));
  assert.deepEqual(
    r.calls.filter((l) => argv(l).startsWith("owner-check ")).map(argv),
    ["owner-check jenkins-dispatch --action push to dev"],
  );
});
test("no_build_tag_owner_checks_nothing", async (t) => {
  const r = await runBlock(fixture(t));
  assert.equal(
    r.calls.some((l) => argv(l).startsWith("owner-check ")),
    false,
  );
});
test("a_feature_branch_push_makes_no_berth_call", async (t) => {
  const r = await runBlock(fixture(t, "[build:edge]"), { ref: "refs/heads/x" });
  assert.equal(r.status, 0, r.out);
  assert.deepEqual(r.calls, []);
});
test("a_session_that_already_holds_dev_integration_keeps_it", async (t) => {
  const r = await runBlock(fixture(t), { env: { SESSION_HELD: "1" } });
  assert.equal(r.status, 0, r.out);
  // landing-dev.mjs writes the settle line itself when it reads these words.
  assert.match(r.out, /claimed by this session already .*it stays held after the push/);
  // It knows its lease again by the note, so the renewal names none.
  assert.deepEqual(r.calls.map(argv).filter((l) => /^claim (?!.*--ready)/.test(l)), ["claim dev-integration --class verify --ttl 600 --offline-ok"]);
  assert.equal(
    r.calls.some((l) => /^(moor|release) /.test(argv(l))),
    false,
  );
});
test("a_hand_held_lease_refused_as_fenced_is_released_and_claimed_afresh", async (t) => {
  const r = await runBlock(fixture(t), {
    env: { SESSION_HELD: "1", BERTH_MODES: '{"dev-integration":"F"}' },
  });
  assert.equal(r.status, 0, r.out);
  assert.match(r.out, /hand-held dev-integration lease could not be renewed/);
  assert.match(r.out, /self-demoted: no head from did:key:z6MkDeviceA within 570s/);
  assert.match(r.out, /will not hold the lease after the push/);
  assert.doesNotMatch(r.out, /stays held after the push/);
  const v = r.calls
    .map(argv)
    .filter((a) => /^(claim|release) dev-integration/.test(a))
    .map((a) => a.split(" ")[0]);
  assert.deepEqual(v.slice(0, 3), ["claim", "release", "claim"], r.calls.join("\n"));
});
test("a_landing_goes_out_under_the_claim_it_began_with_or_not_at_all", async (t) => {
  const push = async (env) => {
    const r = await runBlock(fixture(t), { env: { LANDING_LANE: "1001.125", ...env } });
    return { ...r, named: r.calls.map(argv).filter((a) => a.includes("--expect 1001.125")).length, verbs: r.calls.map(argv).filter((a) => /^(claim (?!.*--ready)|release )/.test(a)).map((a) => a.split(" ")[0]) };
  };
  const good = await push({ SESSION_HELD: "1" });
  assert.deepEqual([good.status, good.verbs, good.named], [0, ["claim"], 1], good.out);
  // Any other push names no claim, as before.
  const plain = await push({ SESSION_HELD: "1", LANDING_LANE: "" });
  assert.deepEqual([plain.status, plain.calls.filter((l) => l.includes("--expect"))], [0, []], plain.out);
  const fenced = await push({ SESSION_HELD: "1", BERTH_MODES: '{"dev-integration":"F"}' });
  assert.deepEqual([fenced.status, fenced.verbs], [1, ["claim"]], fenced.out);
  // This answer names no claim.
  const unannounced = await push({ SESSION_HELD: "1", BERTH_MODES: '{"dev-integration":"U"}' });
  assert.deepEqual([unannounced.status, unannounced.verbs], [0, ["claim"]], unannounced.out);
  // Berth claims it anew when it went between the look and the renewal.
  const anew = await push({ SESSION_HELD: "1", BERTH_MODES: '{"dev-integration":"O"}' });
  assert.deepEqual([anew.status, anew.verbs], [1, ["claim"]], anew.out);
  assert.match(anew.out, /was lost and claimed anew just now/);
  for (const env of [{}, { SESSION_HELD: "1", LANDING_LANE: "5" }]) {
    const other = await push(env);
    assert.deepEqual([other.status, other.verbs], [1, []], other.out);
    assert.match(other.out, /does not hold dev-integration by the claim that this landing began with/);
  }
});
test("the_claim_of_a_landing_is_not_handed_to_what_the_hook_starts", async () => {
  const top = sliceHook("# Honor HUSKY=0", "# Treat pipe failures");
  const r = await runBounded("bash", ["-c", `${top}\necho "own:$LANDING_LANE"; bash -c 'echo "gate:\${LANDING_LANE-none}"'`], {
    cwd: ROOT, timeout: 12000, env: { ...cleanEnv, HUSKY: "", LANDING_LANE: "1001.125" },
  });
  assert.equal(r.stdout, "own:1001.125\ngate:none\n", r.stderr);
});
test("a_fenced_hand_held_lease_whose_release_fails_refuses_with_the_reason", async (t) => {
  const r = await runBlock(fixture(t), {
    env: {
      SESSION_HELD: "1",
      BERTH_MODES: '{"dev-integration":"F","release:dev-integration":"1"}',
    },
  });
  assert.equal(r.status, 1, r.out);
  assert.match(r.out, /REFUSED: this session's dev-integration lease is fenced \(self-demoted: no head from did:key:z6MkDeviceA within 570s\) and releasing it to claim afresh failed/);
  assert.equal(r.calls.filter((l) => argv(l).startsWith("claim ")).length, 1);
});
test("a_hand_held_lease_refused_because_another_device_holds_it_is_refused_as_before", async (t) => {
  const r = await runBlock(fixture(t), {
    env: { SESSION_HELD: "1", BERTH_MODES: '{"dev-integration":"3"}' },
  });
  assert.equal(r.status, 1, r.out);
  assert.match(r.out, /\[pre-push\] REFUSED: this push needs dev-integration \(reason above\)\. Your gates are recorded; push again when it is free\./);
  assert.equal(r.calls.some((l) => argv(l).startsWith("release ")), false);
});
// The override wait polls every BERTH_OVERRIDE_POLL_S (the hook's default is 10 s, which alone made
// these two tests take ~11 s of their 12 s bound: backlog row 151). With a 1 s poll and the override
// effective 0.5 s after the first claim, the first poll that reads it comes 1-2 s in (the hook counts
// whole seconds); the wait itself is still entered, its line printed, and a second claim made.
test("prepush_waits_for_the_override_then_lands", async (t) => {
  const fx = fixture(t),
    r = await runBlock(fx, {
      env: {
        BERTH_MODES: '{"dev-integration":"W"}',
        STUB_OVERRIDE_IN_MS: "500",
        BERTH_OVERRIDE_POLL_S: "1",
      },
    });
  assert.equal(r.status, 0, r.out);
  assert.ok(
    r.out.split("\n").some((l) => MARKERS.overrideWait.re.test(l)),
    r.out,
  );
  assert.ok(r.calls.filter((l) => argv(l).startsWith("claim ")).length >= 2);
  assert.doesNotMatch(r.out, /proceeding \(override not needed\)/);
  await pollCalls(fx, (c) => !!release(c));
});
test("an_effective_claim_ends_the_override_wait_on_the_short_poll", async (t) => {
  const fx = fixture(t),
    started = Date.now(),
    r = await runBlock(fx, {
      timeout: 35000,
      env: {
        BERTH_MODES: '{"dev-integration":"P"}',
        BERTH_OVERRIDE_POLL_S: "1",
        BERTH_PREPUSH_OVERRIDE_MAX_S: "40",
      },
    });
  assert.equal(r.status, 0, r.out);
  // The whole override wait is 40 s. The early way out took 5 s alone and 8 s on a busy device (row 359).
  assert.ok(Date.now() - started < 30000, r.out);
  assert.match(
    r.out,
    /Phase L: the claim became effective \d+s into the override wait; proceeding \(override not needed\)/,
  );
  await pollCalls(fx, (c) => !!release(c));
});
test("a_confirming_claim_renewed_with_a_late_fold_proceeds_as_the_renew_path_does", async (t) => {
  const r = await runBlock(fixture(t), {
    env: {
      BERTH_MODES: '{"dev-integration":"V"}',
      BERTH_OVERRIDE_POLL_S: "1",
      BERTH_PREPUSH_OVERRIDE_MAX_S: "8",
    },
  });
  assert.equal(r.status, 0, r.out);
  assert.match(r.out, /Phase L: the claim is effective and its confirming renew was written; proceeding/);
  assert.match(r.out, /renewed here, but the renew record did not reach/);
});
// A wait that never becomes effective ends at the hook's deadline: BERTH_PREPUSH_OVERRIDE_MAX_S plus
// a fixed 2 * (confirm_wait_s + 1) + 2 s (the fixture's confirm_wait_s is 0), so 1 s is a 5 s run, of
// which 4 s is the hook's own constant (backlog row 151).
test("override_polls_are_read_only_while_unconfirmed_or_unreadable", async (t) => {
  for (const mode of ["Q", "X"]) {
    const r = await runBlock(fixture(t), {
      env: {
        BERTH_MODES: `{"dev-integration":"${mode}"}`,
        BERTH_OVERRIDE_POLL_S: "1",
        BERTH_PREPUSH_OVERRIDE_MAX_S: "1",
      },
    });
    assert.equal(r.status, 1, `${mode}: ${r.out}`);
    assert.doesNotMatch(r.out, /proceeding \(override not needed\)/);
    assert.ok(claimChecks(r.calls).length >= 2, r.out);
    assert.equal(claimWrites(r.calls).length, 1, r.calls.join("\n"));
  }
});
test("a_terminal_refusal_from_an_override_poll_stops_with_berths_reason", async (t) => {
  const r = await runBlock(fixture(t), {
    env: {
      BERTH_MODES: '{"dev-integration":"H"}',
      BERTH_OVERRIDE_POLL_S: "1",
      BERTH_PREPUSH_OVERRIDE_MAX_S: "8",
    },
  });
  assert.equal(r.status, 1, r.out);
  assert.match(r.out, /dev-integration: REFUSED — held by did:key:z6MkDeviceA\/claude-1 since /);
  assert.equal(claimChecks(r.calls).length, 1, r.calls.join("\n"));
  assert.equal(claimWrites(r.calls).length, 1, r.calls.join("\n"));
});
test("the_override_wait_is_bounded", async (t) => {
  const fx = fixture(t),
    r = await runBlock(fx, {
      env: {
        BERTH_MODES: '{"dev-integration":"W"}',
        STUB_OVERRIDE_IN_MS: "60000",
        BERTH_OVERRIDE_POLL_S: "1",
        BERTH_PREPUSH_OVERRIDE_MAX_S: "1",
      },
    });
  assert.equal(r.status, 1, r.out);
  // No device named: no age is put on it, and the delay is the override's own (ttl 600 s plus this fixture's zero skew and margin), not the 1 s bound.
  assert.match(r.out, /REFUSED: the override did not take effect within \d+s: it waited on a sibling berth did not name; an offline override takes effect 600s \(ttl \+ max_skew_s \+ fence_margin_s\) after the sibling was last seen, and each sighting moves it out\./);
  assert.doesNotMatch(r.out, /last seen \d+s ago/);
  assert.doesNotMatch(r.out, /two are not/);
  assert.doesNotMatch(r.out, /proceeding \(override not needed\)/);
  const c = await pollCalls(fx, (x) => !!release(x));
  assert.match(argv(release(c)), /1001\.125$/);
});
// Join 8 (2026-12-06): one sibling, alive and slow; each sighting moved the override, and the refusal
// said "one silent sibling is covered; two are not". It names the device, its age and the moves.
test("the_override_deadline_names_the_device_its_last_sighting_and_the_moves", async (t) => {
  const r = await runBlock(fixture(t), {
    env: {
      BERTH_MODES: '{"dev-integration":"M"}',
      BERTH_OVERRIDE_POLL_S: "1",
      BERTH_PREPUSH_OVERRIDE_MAX_S: "1",
    },
  });
  assert.equal(r.status, 1, r.out);
  assert.match(
    r.out,
    /\[pre-push\] REFUSED: the override did not take effect within \d+s: it waited on did:key:z6MkSlow, last seen \d+s ago; each sighting of it moved the override out \([1-9]\d* times; last effective at \d{4}-\d\d-\d\dT[\d:]+Z\)\. The override covers a sibling that stays silent, not one still exchanging: restart that device's peer daemon, or wait\. Nothing was pushed\./,
  );
  assert.doesNotMatch(r.out, /two are not/);
});
test("the_override_deadline_never_says_last_seen_of_a_sibling_never_seen", async (t) => {
  const r = await runBlock(fixture(t), {
    env: { BERTH_MODES: '{"dev-integration":"Z"}', BERTH_OVERRIDE_POLL_S: "1", BERTH_PREPUSH_OVERRIDE_MAX_S: "1" },
  });
  assert.equal(r.status, 1, r.out);
  const line = r.out.split("\n").find((l) => l.startsWith("[pre-push] REFUSED: the override did not take effect"));
  assert.ok(line, r.out);
  assert.equal(
    line.replace(/within \d+s:/, "within Ns:"),
    "[pre-push] REFUSED: the override did not take effect within Ns: it waited on did:key:z6MkNew, never seen by this device; no head of it was ever seen, so an offline override takes effect 600s (ttl + max_skew_s + fence_margin_s) after the claim, and a first sighting would move it out. The override covers a sibling that stays silent, not one still exchanging: restart that device's peer daemon, or wait. Nothing was pushed.",
  );
  assert.doesNotMatch(line, /last seen/);
  assert.doesNotMatch(r.out, /REFUSED: the override did not take effect[^\n]*last seen \d+s ago/);
});
test("the_override_deadline_puts_no_time_on_one_of_two_siblings", async (t) => {
  const r = await runBlock(fixture(t), {
    env: { BERTH_MODES: '{"dev-integration":"Y"}', BERTH_OVERRIDE_POLL_S: "1", BERTH_PREPUSH_OVERRIDE_MAX_S: "1" },
  });
  assert.equal(r.status, 1, r.out);
  assert.match(r.out, /REFUSED: the override did not take effect within \d+s: it waited on 2 siblings \(did:key:z6MkOtherA, did:key:z6MkOtherB\); an override covers one silent sibling; an offline override takes effect 600s/);
  assert.doesNotMatch(r.out, /REFUSED: the override did not take effect[^\n]*(last seen \d+s ago|times; last effective)/);
});
test("a_local_daemon_outage_refuses_and_releases_the_pending_override", async (t) => {
  const fx = fixture(t);
  const r = await runBlock(fx, {
    env: {
      BERTH_MODES: '{"dev-integration":"D"}',
      STUB_OVERRIDE_IN_MS: "500",
      BERTH_OVERRIDE_POLL_S: "1",
    },
  });
  assert.equal(r.status, 1, r.out);
  assert.doesNotMatch(r.out, /Phase L: override on the record|Phase L: dev-integration claimed/);
  const c = await pollCalls(fx, (rows) => !!release(rows));
  assert.match(argv(release(c)), /--expected-claimed-at 1001\.125$/);
  assert.equal(claimWrites(c).length, 1);
  assert.ok(
    r.out.split("\n").some((l) => MARKERS.daemonDown.re.test(l)),
    r.out,
  );
});
test("an_interrupt_during_the_override_wait_releases_and_prints_the_resume", async (t) => {
  const fx = fixture(t),
    h = runAsync(fx, {
      env: {
        BERTH_MODES: '{"dev-integration":"W"}',
        STUB_OVERRIDE_IN_MS: "60000",
        BERTH_PREPUSH_OVERRIDE_MAX_S: "30",
      },
    });
  await pollCalls(fx, (c) => c.some((l) => argv(l).startsWith("claim ")));
  h.child.kill("SIGINT");
  const r = await h.done;
  assert.equal(r.status, 130, r.out);
  assert.match(r.out, /interrupted at the landing \(INT\)/);
  await pollCalls(fx, (c) => !!release(c));
});
test("a_deliberate_refusal_prints_no_resume_line", async (t) => {
  const r = await runBlock(fixture(t), {
    env: { BERTH_MODES: '{"dev-integration":"3"}' },
  });
  assert.equal(r.status, 1, r.out);
  assert.doesNotMatch(r.out, /interrupted at the landing/);
});
test("the_renewer_records_a_new_generation", async (t) => {
  const fx = fixture(t),
    s = spawn("sleep", ["30"]);
  t.after(() => s.kill("SIGKILL"));
  const r = await runBlock(fx, {
    env: {
      PHASE_L_PUSH_PID: String(s.pid),
      BERTH_PREPUSH_TTL_S: "3",
      BERTH_MODES: '{"dev-integration":"N"}',
    },
  });
  assert.equal(r.status, 0, r.out);
  await new Promise((x) => setTimeout(x, 3200));
  await stop(s);
  const c = await pollCalls(fx, (x) => !!release(x));
  assert.match(argv(release(c)), /1009\.500$/);
});
// The landing waits (3 s) before it hands over, so the agent renews at least once first.
const slowHandoff = `eval "$(declare -f phase_l_handoff | sed '1s/.*/phase_l_handoff_orig ()/')"
phase_l_handoff() { sleep 3.5; sed 's/^/STATUS: /' "$PHASE_L_DIR/status"; phase_l_handoff_orig; }
echo GATES-RAN; hook_pass`;
const lockEnv = (mode) => ({
  BERTH_PREPUSH_TTL_S: "3",
  BERTH_PREPUSH_RENEW_RETRY_S: "0.05",
  BERTH_MODES: `{"dev-integration":"${mode}"}`,
});
test("a_busy_store_lock_on_renew_is_retried_not_a_refusal", async (t) => {
  const fx = fixture(t),
    s = spawn("sleep", ["30"]);
  t.after(() => s.kill("SIGKILL"));
  const r = await runBlock(fx, {
    after: slowHandoff,
    env: { PHASE_L_PUSH_PID: String(s.pid), ...lockEnv("L") },
  });
  assert.equal(r.status, 0, r.out);
  assert.match(r.out, /STATUS: say .*store lock was busy; retrying \(1 of 3\)/);
  assert.doesNotMatch(r.out, /REFUSED|lost renew refused/);
  await stop(s);
});
test("a_store_lock_that_stays_busy_on_renew_still_stops_the_push", async (t) => {
  const fx = fixture(t),
    r = await runBlock(fx, { after: slowHandoff, env: lockEnv("K") });
  assert.equal(r.status, 1, r.out);
  assert.match(r.out, /retrying \(3 of 3\)/);
  assert.doesNotMatch(r.out, /retrying \(4 of 3\)/);
  assert.match(
    r.out,
    /REFUSED: renewing dev-integration while it waited to land was refused \(above\)\. The push stops\./,
  );
});
const viewEnv = (mode, more = {}) => ({
  BERTH_PREPUSH_VIEW_RETRY_S: "0.05",
  BERTH_MODES: `{"dev-integration":"${mode}"}`,
  ...more,
});
test("a_lease_view_that_does_not_answer_the_claim_is_asked_again", async (t) => {
  const fx = fixture(t),
    r = await runBlock(fx, { env: viewEnv("unread-2") });
  assert.equal(r.status, 0, r.out);
  assert.match(r.out, /lease view did not answer in time; asking again \(2 of 5\)/);
  assert.doesNotMatch(r.out, /asking again \(3 of 5\)|REFUSED: this push/);
  assert.equal(claimWrites(r.calls).length, 3, r.calls.join("\n"));
});
test("a_lease_view_that_never_answers_refuses_the_push_after_its_bound", async (t) => {
  const fx = fixture(t),
    r = await runBlock(fx, { env: viewEnv("unread") });
  assert.equal(r.status, 1, r.out);
  assert.match(r.out, /asking again \(5 of 5\)/);
  assert.match(r.out, /REFUSED: this push needs dev-integration/);
  assert.equal(claimWrites(r.calls).length, 6, r.calls.join("\n"));
});
test("a_lane_that_is_held_is_not_asked_again", async (t) => {
  const fx = fixture(t),
    r = await runBlock(fx, { env: viewEnv("3") });
  assert.equal(r.status, 1, r.out);
  assert.doesNotMatch(r.out, /asking again/);
  assert.equal(claimWrites(r.calls).length, 1, r.calls.join("\n"));
});
const confirmEnv = (mode, more = {}) => ({
  BERTH_PREPUSH_CONFIRM_RETRY_S: "0",
  BERTH_MODES: `{"dev-integration":"${mode}"}`,
  ...more,
});
test("an_unconfirmed_lane_is_claimed_again_and_lands_in_the_same_hook_run", async (t) => {
  const fx = fixture(t),
    r = await runBlock(fx, { env: confirmEnv("unack-2") });
  assert.equal(r.status, 0, r.out);
  assert.match(r.out, /has not confirmed the lane yet; claiming it again in 0s \(2 of 5\)/);
  assert.doesNotMatch(r.out, /\(3 of 5\)|REFUSED/);
  assert.equal(r.out.match(/GATES-RAN/g).length, 1, r.out);
  assert.equal(claimWrites(r.calls).length, 3, r.calls.join("\n"));
  await pollSettle(fx, /settle 2{40} landed/);
});
test("a_lane_that_is_never_confirmed_refuses_the_push_after_its_bound", async (t) => {
  for (const [more, claims] of [
    [{}, 6],
    [{ BERTH_PREPUSH_CONFIRM_TRIES: "2" }, 3],
    [{ PHASE_L_CONFIRM_S: "-1" }, 1], // no try starts after the time for them
  ]) {
    const fx = fixture(t),
      r = await runBlock(fx, { env: confirmEnv("unack", more) });
    assert.equal(r.status, 1, r.out);
    assert.match(r.out, /REFUSED — unconfirmed: did:key:z6MkSlow did not acknowledge within 10s/);
    assert.match(r.out, /REFUSED: this push needs dev-integration/);
    assert.doesNotMatch(r.out, /dev-integration claimed in|landing 2{12}/);
    assert.equal(claimWrites(r.calls).length, claims, r.calls.join("\n"));
  }
});
test("a_lane_another_device_takes_or_an_own_daemon_that_is_down_is_not_claimed_again", async (t) => {
  for (const [mode, claims, why] of [
    ["3", 1, /held by did:key:z6MkDeviceA/],
    ["unack-held", 2, /held by did:key:z6MkDeviceA/],
    ["unack-daemon", 1, /peer daemon is not running/],
  ]) {
    const fx = fixture(t),
      r = await runBlock(fx, { env: confirmEnv(mode) });
    assert.equal(r.status, 1, `${mode}: ${r.out}`);
    assert.match(r.out, why);
    assert.equal(claimWrites(r.calls).length, claims, `${mode}: ${r.calls.join("\n")}`);
  }
});
test("a_push_interrupted_between_two_claims_makes_no_further_claim", async (t) => {
  const fx = fixture(t),
    { child, done } = runAsync(fx, { env: confirmEnv("unack", { BERTH_PREPUSH_CONFIRM_RETRY_S: "30" }) });
  await pollCalls(fx, (c) => claimWrites(c).length === 1);
  await new Promise((x) => setTimeout(x, 300));
  child.kill("SIGTERM");
  const r = await done;
  assert.notEqual(r.status, 0, r.out);
  await pollSettle(fx, /release TERM \(before the lane was confirmed\)/);
  assert.equal(claimWrites(calls(fx)).length, 1);
});
test("a_renewal_whose_lease_view_does_not_answer_once_keeps_the_landing", async (t) => {
  const fx = fixture(t),
    s = spawn("sleep", ["30"]);
  t.after(() => s.kill("SIGKILL"));
  const r = await runBlock(fx, {
    after: slowHandoff,
    env: viewEnv("unread-renew-1", { PHASE_L_PUSH_PID: String(s.pid), BERTH_PREPUSH_TTL_S: "3" }),
  });
  assert.equal(r.status, 0, r.out);
  assert.match(r.out, /STATUS: say .*asking again \(1 of 5\)/);
  assert.doesNotMatch(r.out, /REFUSED|lost renew refused/);
  await stop(s);
});
test("a_renewal_whose_lease_view_never_answers_stops_the_push_and_gives_its_lease_back", async (t) => {
  const fx = fixture(t),
    r = await runBlock(fx, { after: slowHandoff, env: viewEnv("unread-renew", { BERTH_PREPUSH_TTL_S: "3" }) });
  assert.equal(r.status, 1, r.out);
  assert.match(r.out, /asking again \(5 of 5\)/);
  assert.match(r.out, /REFUSED: renewing dev-integration while it waited to land was refused/);
  // Berth said nothing about the lease, so it may still be this session's: it is released by its claim.
  assert.match(argv(release(await pollCalls(fx, (c) => !!release(c)))), /--expected-claimed-at 1001\.125$/);
});
test("a_hand_held_lease_whose_view_does_not_answer_is_asked_again", async (t) => {
  const fx = fixture(t),
    r = await runBlock(fx, { env: viewEnv("unread-2", { SESSION_HELD: "1" }) });
  assert.equal(r.status, 0, r.out);
  assert.match(r.out, /asking again \(2 of 5\)/);
  assert.match(r.out, /claimed by this session already \(renewed\)/);
});
test("a_watched_resource_whose_view_does_not_answer_is_asked_again_and_never_read_as_free", async (t) => {
  for (const [mode, status, said] of [
    ["unread-2", 0, /asking again \(2 of 5\)/],
    ["unread", 1, /REFUSED: whether a watcher holds jenkins-dispatch could not be read/],
  ]) {
    const fx = fixture(t, "feat: land [build:app]"),
      r = await runBlock(fx, { env: viewEnv("0", { BERTH_MODES: `{"owner:jenkins-dispatch":"${mode}"}` }) });
    assert.equal(r.status, status, r.out);
    assert.match(r.out, said);
    assert.doesNotMatch(r.out, /is held by a watcher/);
  }
});
test("a device needs a successful lane-aware Berth capability check before landing", async (t) => {
  for (const [capabilities, code, ok] of [
    ['{"verbs":[]}', 0, false],
    ["malformed", 0, false],
    ['{"lane_presence":1}', 1, false],
    ['{"lane_presence":1}', 0, true],
  ]) {
    const fx = fixture(t);
    const key = join(fx.dir, "key");
    writeFileSync(key, "x");
    const r = await runBlock(fx, {
      env: {
        ELOHIM_DEVICE_KEY_FILE: key,
        EPR_BIN: "/bin/true",
        CAPABILITIES: capabilities,
        CAP_RC: String(code),
      },
    });
    assert.equal(r.status, ok ? 0 : 1, r.out);
    if (!ok) {
      assert.match(r.out, /REFUSED: update Berth/);
      assert.deepEqual(r.all.map(argv), ["capabilities --json"]);
    }
  }
});
test("a_device_without_epr_refuses_before_any_gate", async (t) => {
  const fx = fixture(t),
    key = join(fx.dir, "key");
  writeFileSync(key, "x");
  const r = await runBlock(fx, {
    env: {
      PATH: `${fx.bin}:/usr/bin:/bin`,
      ELOHIM_DEVICE_KEY_FILE: key,
      EPR_BIN: "",
    },
  });
  assert.equal(r.status, 1, r.out);
  assert.ok(
    r.out.split("\n").some((l) => MARKERS.eprRefused.re.test(l)),
    r.out,
  );
  assert.doesNotMatch(r.out, /GATES-RAN/);
  assert.deepEqual(r.calls, []);
});
test("integration_push_requires_berth", async (t) => {
  const fx = fixture(t);
  rmSync(join(fx.bin, "berth"));
  const r = await runBlock(fx);
  assert.equal(r.status, 1, r.out);
  assert.doesNotMatch(r.out, /GATES-RAN/);
  assert.match(r.out, /restore executable/);
});
test("a_deletion_push_to_dev_claims_and_settles", async (t) => {
  const fx = fixture(t),
    r = await runBlock(fx, { local: ZERO, env: { REMOTE_SHA: "" } });
  assert.equal(r.status, 0, r.out);
  assert.ok(r.calls.some((l) => argv(l).startsWith("claim ")));
  await pollCalls(fx, (c) => !!release(c));
  await pollSettle(fx, /settle none landed dev=/);
});

test("after_a_landing_on_dev_epr_keeps_the_tip_of_the_forge_and_only_then", async (t) => {
  const tips = (fx) => (existsSync(join(fx.dir, "epr.log")) ? readFileSync(join(fx.dir, "epr.log"), "utf8") : "").split("\n").filter((l) => l.includes("forge-tip"));
  const run = async (o, settled) => {
    const fx = fixture(t),
      epr = join(fx.dir, "epr");
    // It writes down whether the lane had been given back by then.
    writeFileSync(epr, `#!/bin/bash\necho "$* released=$(grep -c '|release dev-integration ' '${fx.bin}/calls.log')" >> '${fx.dir}/epr.log'\n`, { mode: 0o755 });
    // The push has ended already here, so a hook that hears in time that it did not land refuses.
    await runBlock(fx, { ...o, env: { ...o.env, EPR_BIN: epr } });
    await pollSettle(fx, settled);
    return fx;
  };
  const landed = await run({}, / landed dev=/),
    end = Date.now() + 5000;
  while (!tips(landed).length && Date.now() < end) await new Promise((x) => setTimeout(x, 25));
  assert.deepEqual(tips(landed), [`flow landing forge-tip --root ${landed.dir} --ref refs/heads/dev released=1`]);
  const others = [
    await run({ env: { REMOTE_SHA: "1".repeat(40) } }, / did-not-land dev=/),
    await run({ ref: "refs/heads/main" }, / landed main=/),
    await run({ local: ZERO, env: { REMOTE_SHA: "" } }, / none landed dev=/),
    // Another branch whose name ends like it has the commit, and dev does not.
    await run({ env: { REMOTE_UNDER: "refs/heads/self/" } }, / did-not-land dev=/),
  ];
  await new Promise((x) => setTimeout(x, 1000));
  assert.deepEqual(others.map(tips), [[], [], [], []]);
});

// ── Which process the landing agent waits on (git push or brit push) ──
// A fake /proc (PHASE_L_PROC) stands in for the hook's ancestry. Its root entry is this test
// runner's own pid, because the hook's $PPID is the node process that spawned `bash -c`. The shapes
// mirror what a probe hook printed on this device (ps -o pid,ppid,comm,args, 2026-11-25): git push
// and brit push are each the hook's nearest pushing ancestor and run the transfer after the hook.
function fakeProc(fx, chain) {
  const root = join(fx.dir, "proc"),
    all = [{ pid: process.pid, comm: "sh", argv: ["sh", ".husky/_/pre-push"] }, ...chain];
  all.forEach((p, i) => {
    const d = join(root, String(p.pid)),
      ppid = all[i + 1]?.pid ?? 1;
    mkdirSync(d, { recursive: true });
    writeFileSync(join(d, "comm"), `${p.comm}\n`);
    writeFileSync(join(d, "cmdline"), `${p.argv.join("\0")}\0`);
    writeProcStat(fx, p.pid, p.comm, ppid, p.start ?? 1000 + i);
    if (p.exe) spawnSync("ln", ["-s", p.exe, join(d, "exe")]);
  });
  return root;
}
function writeProcStat(fx, pid, comm, ppid, start) {
  writeFileSync(
    join(fx.dir, "proc", String(pid), "stat"),
    `${pid} (${comm}) S ${ppid} 0 0 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 ${start} 1 1\n`,
  );
}
const exitProc = (fx, pid) =>
  rmSync(join(fx.dir, "proc", String(pid)), { recursive: true, force: true });
const chainEnv = (fx, chain, e = {}) => ({
  PHASE_L_PUSH_PID: "",
  BRIT_GUARD_HELD_BY: "",
  PHASE_L_PROC: fakeProc(fx, chain),
  ...e,
});
const settleLine = (s) => s.split("\n").find((l) => / settle /.test(l));
async function waitsWhileAliveThenSettles(t, fx, r, pid, tool) {
  assert.equal(r.status, 0, r.out);
  await new Promise((x) => setTimeout(x, 1100));
  assert.equal(release(calls(fx)), undefined, "released while the push was alive");
  exitProc(fx, pid);
  const s = await pollSettle(fx, new RegExp(`settle ${HEAD} landed dev=\\S+ tool=${tool} held=\\d+s released=ok`));
  return settleLine(s);
}
const BRIT_EXE =
  "/projects/.claude-config/tools/bin-store/brit/bafyreiee75hqw3d3dcdelaxetz6c7cydw4cm3l4bw4nherbcyeldopikmu/brit";

test("a_git_push_ancestor_is_waited_on_and_recorded_as_git", async (t) => {
  const fx = fixture(t),
    chain = [
      { pid: 90011, comm: "sh", argv: ["sh", "-e", ".husky/pre-push"] },
      { pid: 90012, comm: "git", exe: "/usr/bin/git", argv: ["git", "-c", "core.hooksPath=/w/.husky/_", "push", "origin", "HEAD:dev"] },
      { pid: 90013, comm: "bash", exe: "/usr/bin/bash", argv: ["bash"] },
    ],
    r = await runBlock(fx, { env: chainEnv(fx, chain) });
  // Unchanged for git: no new line on the hook's output.
  assert.doesNotMatch(r.out, /the push is|no git or brit push/);
  await waitsWhileAliveThenSettles(t, fx, r, 90012, "git");
});
test("a_brit_push_with_global_options_before_the_verb_is_waited_on", async (t) => {
  const fx = fixture(t),
    chain = [
      { pid: 90021, comm: "sh", argv: ["sh", "-e", ".husky/pre-push"] },
      {
        pid: 90022,
        comm: "brit",
        exe: BRIT_EXE,
        argv: ["brit", "-c", "core.hooksPath=/w/.husky/_", "-C", "/w", "-r", ".", "--threads", "2", "-v", "--config=x=push", "push", "origin", "HEAD:dev"],
      },
      { pid: 90023, comm: "bash", exe: "/usr/bin/bash", argv: ["bash"] },
    ],
    r = await runBlock(fx, { env: chainEnv(fx, chain) });
  assert.match(r.out, /Phase L: the push is brit pid 90022; the landing agent waits for it to exit/);
  await waitsWhileAliveThenSettles(t, fx, r, 90022, "brit");
});
test("a_brit_push_reached_through_the_bin_store_launcher_is_waited_on", async (t) => {
  // On this device ~/.local/bin/brit -> bin-store's bin-launch, which execs the real brit: one
  // process, comm brit, exe inside the bin-store. A forking launcher or a wrapper script named brit
  // leaves a parent too; the nearest pushing ancestor is still the one waited on.
  let fx = fixture(t),
    r = await runBlock(fx, {
      env: chainEnv(fx, [
        { pid: 90031, comm: "sh", argv: ["sh", "-e", ".husky/pre-push"] },
        { pid: 90032, comm: "brit", exe: BRIT_EXE, argv: ["/home/user/.local/bin/brit", "-c", "a=b", "push", "origin", "HEAD:dev"] },
        { pid: 90033, comm: "brit", exe: "/projects/.claude-config/tools/bin-store/bin/bin-launch", argv: ["brit", "-c", "a=b", "push", "origin", "HEAD:dev"] },
      ]),
    });
  assert.match(r.out, /the push is brit pid 90032;/);
  await waitsWhileAliveThenSettles(t, fx, r, 90032, "brit");
  fx = fixture(t);
  r = await runBlock(fx, {
    env: chainEnv(fx, [
      { pid: 90036, comm: "sh", argv: ["sh", "-e", ".husky/pre-push"] },
      { pid: 90037, comm: "brit-0.3.4", exe: "/opt/brit/brit-0.3.4", argv: ["brit-0.3.4", "-c", "a=b", "push", "origin"] },
      { pid: 90038, comm: "brit", exe: "/usr/bin/bash", argv: ["/bin/sh", "/opt/bin/brit", "-c", "a=b", "push", "origin"] },
    ]),
  });
  assert.match(r.out, /the push is brit pid 90038;/);
  await waitsWhileAliveThenSettles(t, fx, r, 90038, "brit");
});
test("brit_guard_held_by_is_reported_only_when_it_names_the_brit_push_already_chosen", async (t) => {
  // brit 0.3.4 exports BRIT_GUARD_HELD_BY="v1 <its pid> <its start time> n:…" to every hook it runs.
  const fx = fixture(t),
    r = await runBlock(fx, {
      env: chainEnv(
        fx,
        [
          { pid: 90041, comm: "sh", argv: ["sh", "-e", ".husky/pre-push"] },
          { pid: 90042, comm: "brit", exe: BRIT_EXE, argv: ["brit", "push", "origin"], start: 555 },
        ],
        { BRIT_GUARD_HELD_BY: "v1 90042 555 n:2f:2f" },
      ),
    });
  assert.match(r.out, /the push is brit pid 90042, as BRIT_GUARD_HELD_BY names it;/);
  await waitsWhileAliveThenSettles(t, fx, r, 90042, "brit");
});
test("a_marker_naming_the_hooks_own_shell_is_ignored_and_git_still_found", async (t) => {
  const fx = fixture(t),
    r = await runBlock(fx, {
      env: chainEnv(
        fx,
        [
          { pid: 90044, comm: "sh", argv: ["sh", "-e", ".husky/pre-push"], start: 444 },
          { pid: 90045, comm: "git", exe: "/usr/bin/git", argv: ["git", "push", "origin", "HEAD:dev"] },
        ],
        { BRIT_GUARD_HELD_BY: "v1 90044 444 n:2f:2f" },
      ),
    });
  assert.doesNotMatch(r.out, /the push is brit/);
  await waitsWhileAliveThenSettles(t, fx, r, 90045, "git");
});
test("a_request_that_arrives_in_two_steps_is_heard_whole", async (t) => {
  // A timed read can end inside a line, and in bash 5.2 after its newline, which no test can aim at.
  assert.doesNotMatch(phaseLBlock().replace(/^\s*#.*$/gm, ""), /\bread\b[^\n]* -t (?!0 )/, "a read with a time limit can lose a request");
  const whole = ["abc", "90045", "dev", "git", "1001", ""];
  for (const [first, rest, heard] of [
    ["land ", "abc 90045 dev git 1001\\n", whole],
    ["land abc 900", "45 dev git 1001\\n", whole],
    ["land abc 900", "45 dev", ["", "", "", "", "", "hook gone"]], // the hook died inside its request
  ]) {
    const fx = fixture(t),
      r = await runBounded("bash", ["-c", `${phaseLBlock()}
mkfifo "$PWD/f"
{ printf '${first}'; sleep 1.6; printf '${rest}'; } > "$PWD/f" &
exec {PHASE_L_IN}<"$PWD/f"
PHASE_L_WHY=""
for step in 1 2 3 4; do phase_l_agent_listen 1; [ $? -ne 2 ] || break; done
echo "heard=$PHASE_L_SHA|$PHASE_L_PUSH|$PHASE_L_TARGET|$PHASE_L_TOOL|$PHASE_L_PUSH_AT|$PHASE_L_WHY|"`], { cwd: fx.dir, timeout: 12000, env: envFor(fx) });
    const got = r.stdout.match(/heard=(.*)\|/)?.[1].split("|") ?? assert.fail(r.stdout + r.stderr);
    assert.deepEqual(got, heard, `cut after '${first}'`);
  }
});
test("a_push_does_not_go_while_no_agent_has_taken_it_over", async (t) => {
  const fx = fixture(t),
    r = await runBlock(fx, {
      after: `eval "$(declare -f phase_l_handoff | sed '1s/.*/phase_l_handoff_orig ()/')"
phase_l_handoff() { kill -9 "$PHASE_L_AGENT"; sleep 0.5; phase_l_handoff_orig; }
echo GATES-RAN; hook_pass`,
    });
  assert.equal(r.status, 1, r.out);
  assert.match(r.out, /REFUSED: the landing agent did not take the push over \(refused agent-exited\)/);
  assert.doesNotMatch(r.out, /the landing agent releases dev-integration after the transfer/);
});
/** Runs `lines` in place of the wait for the agent's word at the hand-over, the second wait of the hook. `phase_l_await_orig` is that wait. */
const atHandoff = (lines) => `eval "$(declare -f phase_l_await | sed '1s/.*/phase_l_await_orig ()/')"
phase_l_await() { [[ "$PHASE_L_FINAL" == held* ]] || { phase_l_await_orig; return; }; ${lines}; }
echo GATES-RAN; hook_pass`;
const AGENT_GONE = `for i in {1..100}; do kill -0 "$PHASE_L_AGENT" 2>/dev/null || break; sleep 0.1; done`;
const nobodyPushes = (fx, pid, more) => chainEnv(fx, [{ pid, comm: "bash", argv: ["bash"] }], more);
test("an_agent_that_has_settled_before_the_hook_reads_is_still_heard", async (t) => {
  // The remote is at the commit already, so the agent settles at once and removes its directory.
  const fx = fixture(t),
    r = await runBlock(fx, { env: nobodyPushes(fx, 90101, {}), after: atHandoff(`${AGENT_GONE}; phase_l_await_orig`) });
  assert.equal(r.status, 0, r.out);
  assert.doesNotMatch(r.out, /REFUSED|No such file/);
  assert.match(settleLine(await pollSettle(fx, / settle /, 6000)), / landed dev=/);
});
test("a_push_does_not_go_when_the_agent_dies_after_its_word", async (t) => {
  const fx = fixture(t),
    r = await runBlock(fx, {
      env: nobodyPushes(fx, 90102, { REMOTE_SHA: BASE }),
      after: atHandoff(`phase_l_await_orig; echo "word=$PHASE_L_FINAL"; kill -9 "$PHASE_L_AGENT"; ${AGENT_GONE}`),
    });
  assert.match(r.out, new RegExp(`^word=landing ${HEAD}$`, "m"));
  assert.equal(r.status, 1, r.out);
  assert.match(r.out, /REFUSED: the landing agent took the push over and has ended/);
});
test("a_push_does_not_go_while_its_agent_is_giving_the_lane_back", async (t) => {
  // The agent still lives, in its unmoor, when the hook acts on its word.
  const fx = fixture(t),
    log = join(fx.bin, "calls.log"),
    r = await runBlock(fx, {
      env: nobodyPushes(fx, 90104, { REMOTE_SHA: BASE, UNMOOR_S: "3" }),
      after: atHandoff(`phase_l_await_orig; echo "word=$PHASE_L_FINAL"; kill -TERM "$PHASE_L_AGENT"
for i in {1..100}; do grep -q '|unmoor' '${log}' && break; sleep 0.05; done; kill -0 "$PHASE_L_AGENT" && echo still-alive`),
    });
  assert.match(r.out, new RegExp(`^word=landing ${HEAD}\nstill-alive$`, "m"));
  assert.equal(r.status, 1, r.out);
  assert.match(r.out, /REFUSED: the landing agent took the push over and has ended/);
});
test("a_push_does_not_go_when_its_agent_loses_the_lane_at_the_hand_over", async (t) => {
  // The agent writes it right after the hook has asked whether it lives, and it still lives.
  for (const word of ["lost renew refused", "settled no"]) {
    const fx = fixture(t),
      r = await runBlock(fx, {
        env: nobodyPushes(fx, 90109, { REMOTE_SHA: BASE }),
        after: `kill() { builtin kill "$@"; local rc=$?; [ -z "\${LATE:-}" ] || [ "$1" != -0 ] || { LATE=; echo '${word}' >>"$PHASE_L_DIR/status"; echo wrote; }; return $rc; }
${atHandoff("phase_l_await_orig; LATE=1")}`,
      });
    assert.match(r.out, /^wrote$/m, word);
    assert.equal(r.status, 1, r.out);
    assert.match(r.out, /REFUSED: the landing agent took the push over and has ended or lost dev-integration/, word);
  }
});
test("a_push_that_landed_while_the_hook_looked_is_not_refused", async (t) => {
  // The agent lands, says so and is gone right after the hook has read its words.
  const fx = fixture(t),
    r = await runBlock(fx, {
      env: nobodyPushes(fx, 90110, { REMOTE_SHA: BASE }),
      after: `eval "$(declare -f phase_l_heard | sed '1s/.*/phase_l_heard_orig ()/')"
phase_l_heard() { phase_l_heard_orig; [ -z "\${LATE:-}" ] || { echo 'settled landed' >>"$PHASE_L_DIR/status"; kill -9 "$PHASE_L_AGENT"; ${AGENT_GONE}; echo left >&2; }; }
${atHandoff("phase_l_await_orig; LATE=1")}`,
    });
  assert.match(r.out, /^left$/m);
  assert.equal(r.status, 0, r.out);
  assert.doesNotMatch(r.out, /REFUSED/);
});
test("a_lease_that_ran_out_while_the_device_slept_is_not_handed_over", async (t) => {
  // The agent sleeps past its renewal, another device has the lane by then, and the request waits for it.
  const fx = fixture(t),
    r = await runBlock(fx, {
      env: nobodyPushes(fx, 90105, { REMOTE_SHA: BASE, BERTH_PREPUSH_TTL_S: "3" }),
      after: `eval "$(declare -f phase_l_pusher | sed '1s/.*/phase_l_pusher_orig ()/')"
phase_l_pusher() { kill -STOP "$PHASE_L_AGENT"; sleep 2.2; touch '${join(fx.bin, "refuse")}'; { sleep 0.5; kill -CONT "$PHASE_L_AGENT"; } & phase_l_pusher_orig; }
echo GATES-RAN; hook_pass`,
    });
  assert.equal(r.status, 1, r.out);
  assert.match(r.out, /REFUSED: the landing agent did not take the push over \(lost renew refused\)/);
});
test("a_hook_that_is_stopped_after_the_hand_over_frees_the_lane", async (t) => {
  const fx = fixture(t),
    r = await runBlock(fx, {
      env: nobodyPushes(fx, 90106, { REMOTE_SHA: BASE }),
      after: `eval "$(declare -f phase_l_handoff | sed '1s/.*/phase_l_handoff_orig ()/')"
phase_l_handoff() { phase_l_handoff_orig; kill -TERM $$; sleep 1; }
later() { echo "done=$PHASE_L_DONE"; } # as withdraw_interrupted_landing, which leaves a handed push alone
HOOK_ON_EXIT="$HOOK_ON_EXIT later"
echo GATES-RAN; hook_pass`,
    });
  assert.match(r.out, /^done=handed$/m);
  assert.match(r.out, /the landing agent releases dev-integration after the transfer/);
  assert.equal(r.status, 143, r.out);
  assert.match(settleLine(await pollSettle(fx, / settle /, 3000)), /unconfirmed dev=111111111111 tool=unknown wait=stopped reason=TERM held=\d+s released=ok/);
});
test("a_push_that_the_hook_takes_back_after_the_hand_over_frees_the_lane", async (t) => {
  const fx = fixture(t),
    r = await runBlock(fx, {
      env: nobodyPushes(fx, 90103, { REMOTE_SHA: BASE, BERTH_PREPUSH_OBSERVE_S: "0.2" }),
      after: atHandoff(`phase_l_await_orig; PHASE_L_FINAL="refused no-verdict"`),
    });
  assert.equal(r.status, 1, r.out);
  assert.doesNotMatch(r.out, /did not finish releasing/);
  assert.match(settleLine(await pollSettle(fx, / settle /, 1000)), /unconfirmed dev=111111111111 tool=unknown wait=stopped reason=refused held=\d+s released=ok/);
  assert.ok(release(calls(fx)), "the lane was given back");
});
test("a_push_that_is_taken_back_while_its_brit_still_runs_frees_the_lane", async (t) => {
  const fx = fixture(t),
    r = await runBlock(fx, {
      env: chainEnv(fx, liveBrit(fx, 90108), { REMOTE_SHA: BASE }),
      after: atHandoff(`phase_l_await_orig; PHASE_L_FINAL="refused no-verdict"`),
    });
  assert.equal(r.status, 1, r.out);
  assert.doesNotMatch(r.out, /did not finish releasing/);
  assert.match(settleLine(await pollSettle(fx, / settle /, 1000)), /unconfirmed dev=111111111111 tool=brit reason=push-still-running:refused held=\d+s released=ok/);
});
test("only_a_release_takes_a_push_back_and_the_hooks_end_does_not", async (t) => {
  const fx = fixture(t),
    r = await runBounded("bash", ["-c", `${phaseLBlock()}
hear() { # a writer: what the agent makes of it, asked twice
  exec {PHASE_L_IN}< <("$@"); sleep 0.3
  PHASE_L_WHY="" PHASE_L_DEAF=""
  phase_l_agent_taken_back; local first=$?
  phase_l_agent_taken_back; echo "$first $? why=$PHASE_L_WHY"
  exec {PHASE_L_IN}<&-
}
hear printf 'release gate red\n'
hear printf 'land abc 1 dev git 2\n'
hear printf 'releases\n'
hear true
hear sleep 1`], { cwd: fx.dir, timeout: 12000, env: envFor(fx) });
  assert.equal(r.stdout, "0 1 why=gate red\n1 1 why=\n1 1 why=\n1 1 why=\n1 1 why=\n", r.stderr);
});
test("the_watchdog_ends_no_other_process_with_the_agents_pid", async (t) => {
  const fx = fixture(t),
    r = await runBounded("bash", ["-c", `${phaseLBlock()}
exec {PHASE_L_IN}</dev/null
for start in 1 same; do
  sleep 20 & other=$!
  [ "$start" != same ] || start=$(phase_l_proc_start "$other")
  PHASE_L_GRACE_S=1 phase_l_agent_watchdog "$other" 1 "$start" &
  sleep 1.5
  if kill -0 "$other" 2>/dev/null; then echo lives; kill "$other"; else echo ended; fi
done`], { cwd: fx.dir, timeout: 12000, env: envFor(fx) });
  assert.equal(r.stdout, "lives\nended\n", r.stderr);
});
test("a_status_line_counts_once_it_is_whole", async (t) => {
  const fx = fixture(t),
    r = await runBounded("bash", ["-c", `${phaseLBlock()}
PHASE_L_DIR=$PWD PHASE_L_CONSUMED=0 PHASE_L_CW=1 BERTH_TTL_S=5
sleep 5 & PHASE_L_AGENT=$!
printf 'say one\\nheld 10' > "$PWD/status"
{ sleep 1; printf '09.500 3\\n' >> "$PWD/status"; } &
phase_l_await
echo "final=$PHASE_L_FINAL|"`], { cwd: fx.dir, timeout: 12000, env: envFor(fx) });
  assert.match(r.stdout, /^one\nfinal=held 1009\.500 3\|$/m, r.stdout + r.stderr);
});
test("a_marker_naming_a_brit_that_is_not_pushing_is_ignored", async (t) => {
  const fx = fixture(t),
    r = await runBlock(fx, {
      env: chainEnv(
        fx,
        [
          { pid: 90046, comm: "sh", argv: ["sh", "-e", ".husky/pre-push"] },
          { pid: 90047, comm: "brit", exe: BRIT_EXE, argv: ["brit", "-c", "a=push", "status"], start: 777 },
        ],
        { BRIT_GUARD_HELD_BY: "v1 90047 777 n:2f:2f", PHASE_L_LIMIT_S: "1" },
      ),
    });
  assert.equal(r.status, 0, r.out);
  assert.match(r.out, /no git or brit push found among this hook's ancestors/);
});
test("an_outer_brit_running_a_script_that_runs_git_push_records_git", async (t) => {
  const fx = fixture(t),
    r = await runBlock(fx, {
      env: chainEnv(
        fx,
        [
          { pid: 90048, comm: "sh", argv: ["sh", "-e", ".husky/pre-push"] },
          { pid: 90049, comm: "git", exe: "/usr/bin/git", argv: ["git", "push", "origin", "HEAD:dev"] },
          { pid: 90050, comm: "land.sh", exe: "/usr/bin/bash", argv: ["bash", "land.sh"] },
          { pid: 90051, comm: "brit", exe: BRIT_EXE, argv: ["brit", "push", "origin", "HEAD:dev"], start: 888 },
        ],
        { BRIT_GUARD_HELD_BY: "v1 90051 888 n:2f:2f" },
      ),
    });
  assert.doesNotMatch(r.out, /the push is brit/);
  await waitsWhileAliveThenSettles(t, fx, r, 90049, "git");
});
test("an_unknown_pusher_renews_while_it_observes_and_stops_at_the_limit_unconfirmed", async (t) => {
  // brit with a verb other than push, a value that reads "push", and nothing else that pushes.
  const fx = fixture(t),
    chain = [
      { pid: 90052, comm: "sh", argv: ["sh", "-e", ".husky/pre-push"] },
      { pid: 90053, comm: "brit", exe: BRIT_EXE, argv: ["brit", "-c", "push", "rebase", "--exec", "x"] },
      { pid: 90054, comm: "bash", exe: "/usr/bin/bash", argv: ["bash"] },
    ],
    started = Date.now(),
    r = await runBlock(fx, {
      env: chainEnv(fx, chain, {
        REMOTE_SHA: BASE,
        BERTH_PREPUSH_TTL_S: "3",
        PHASE_L_LIMIT_S: "4",
        BERTH_PREPUSH_OBSERVE_S: "0.2",
      }),
    });
  assert.equal(r.status, 0, r.out);
  assert.match(r.out, /no git or brit push found among this hook's ancestors/);
  const claimsAtHandoff = calls(fx).filter((l) => argv(l).startsWith("claim ")).length;
  await new Promise((x) => setTimeout(x, 2000));
  assert.equal(release(calls(fx)), undefined, "settled before the limit");
  const s = await pollSettle(fx, / settle /, 12000),
    ended = Date.now();
  assert.match(
    settleLine(s),
    new RegExp(`settle ${HEAD} unconfirmed dev=111111111111 tool=unknown wait=limit reason=no-pusher-identified held=\\d+s released=ok`),
  );
  assert.doesNotMatch(s, /did-not-land/);
  assert.ok(
    calls(fx).filter((l) => argv(l).startsWith("claim ")).length > claimsAtHandoff,
    "the lease was renewed while observing",
  );
  assert.ok(ended - started < 4000 + 10000, `settled ${ended - started} ms after the push began`);
});
test("an_unknown_pusher_settles_landed_once_the_remote_reads_the_landing_sha", async (t) => {
  const fx = fixture(t),
    r = await runBlock(fx, {
      env: chainEnv(fx, [{ pid: 90061, comm: "bash", argv: ["bash"] }], {
        REMOTE_SHA: BASE,
        BERTH_PREPUSH_TTL_S: "30",
        BERTH_PREPUSH_OBSERVE_S: "0.2",
      }),
    });
  assert.equal(r.status, 0, r.out);
  await new Promise((x) => setTimeout(x, 600));
  assert.equal(release(calls(fx)), undefined);
  writeFileSync(join(fx.bin, "remote-sha"), HEAD);
  const s = await pollSettle(fx, / settle /, 4000);
  assert.match(settleLine(s), new RegExp(`settle ${HEAD} landed dev=222222222222 tool=unknown wait=observed held=\\d+s released=ok`));
});
test("a_reused_push_pid_is_not_waited_on", async (t) => {
  const fx = fixture(t),
    r = await runBlock(fx, {
      env: chainEnv(fx, [
        { pid: 90071, comm: "sh", argv: ["sh", "-e", ".husky/pre-push"] },
        { pid: 90072, comm: "brit", exe: BRIT_EXE, argv: ["brit", "push", "origin", "HEAD:dev"], start: 7000 },
      ]),
    });
  assert.equal(r.status, 0, r.out);
  assert.match(r.out, /the push is brit pid 90072;/);
  await new Promise((x) => setTimeout(x, 700));
  assert.equal(release(calls(fx)), undefined);
  // The brit exits and an unrelated process takes its pid: same pid, another start time.
  writeProcStat(fx, 90072, "sleep", 1, 7999);
  const s = await pollSettle(fx, / settle /, 3000);
  assert.match(settleLine(s), new RegExp(`settle ${HEAD} landed dev=\\S+ tool=brit held=`));
  assert.ok(existsSync(join(fx.dir, "proc/90072/stat")));
});

test("a_remote_that_cannot_be_read_is_unconfirmed_never_did_not_land", async (t) => {
  const fx = fixture(t),
    r = await runBlock(fx, {
      env: {
        LS_REMOTE_RC: "128",
        PHASE_L_READ_TRIES: "3",
        PHASE_L_READ_RETRY_S: "0.1",
      },
    });
  assert.equal(r.status, 0, r.out);
  const s = await pollSettle(fx, / settle /, 4000);
  assert.match(settleLine(s), new RegExp(`settle ${HEAD} unconfirmed dev= tool=git reason=remote-unreadable held=`));
  assert.equal(readFileSync(join(fx.bin, "ls-remote.log"), "utf8").trim().split("\n").length, 3);
});
test("a_deletion_whose_remote_read_fails_is_not_landed", async (t) => {
  const fx = fixture(t),
    r = await runBlock(fx, { local: ZERO, env: { REMOTE_SHA: "", LS_REMOTE_RC: "2", PHASE_L_READ_RETRY_S: "0.1" } });
  assert.equal(r.status, 0, r.out);
  const s = await pollSettle(fx, / settle /, 4000);
  assert.match(settleLine(s), /settle none unconfirmed dev= tool=git reason=remote-unreadable/);
});
test("a_remote_read_that_ignores_term_is_killed_within_its_bound", async (t) => {
  const fx = fixture(t),
    started = Date.now(),
    r = await runBlock(fx, {
      env: { LS_REMOTE_HANG: "1", PHASE_L_READ_S: "1", PHASE_L_KILL_S: "1", PHASE_L_READ_TRIES: "1" },
    });
  assert.equal(r.status, 0, r.out);
  const s = await pollSettle(fx, / settle /, 14000);
  assert.match(settleLine(s), /unconfirmed dev= tool=git reason=remote-unreadable/);
  assert.ok(Date.now() - started < 14000, `settled ${Date.now() - started} ms after the push began`);
});
test("a_known_pusher_alive_at_the_limit_is_released_unconfirmed", async (t) => {
  const fx = fixture(t),
    r = await runBlock(fx, {
      env: chainEnv(
        fx,
        [
          { pid: 90081, comm: "sh", argv: ["sh", "-e", ".husky/pre-push"] },
          { pid: 90082, comm: "brit", exe: BRIT_EXE, argv: ["brit", "push", "origin", "HEAD:dev"] },
        ],
        { REMOTE_SHA: BASE, PHASE_L_LIMIT_S: "2" },
      ),
    });
  assert.equal(r.status, 0, r.out);
  const s = await pollSettle(fx, / settle /, 6000);
  assert.match(
    settleLine(s),
    new RegExp(`settle ${HEAD} unconfirmed dev=111111111111 tool=brit wait=limit reason=push-still-running held=`),
  );
  assert.ok(existsSync(join(fx.dir, "proc/90082/stat")));
});

const agentPid = (fx) =>
  Number(argv(calls(fx).find((l) => argv(l).startsWith("moor --session pre-push-"))).match(/ --pid (\d+) /)[1]);
const alive = (pid) => {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
};
const releases = (fx) => calls(fx).filter((l) => argv(l).startsWith("release dev-integration ")).length;
const liveBrit = (fx, pid) => [
  { pid: pid - 1, comm: "sh", argv: ["sh", "-e", ".husky/pre-push"] },
  { pid, comm: "brit", exe: BRIT_EXE, argv: ["brit", "push", "origin", "HEAD:dev"] },
];
test("a_renewal_that_hangs_forever_still_ends_the_agent_by_its_deadline_releasing_once", async (t) => {
  const fx = fixture(t),
    r = await runBlock(fx, {
      env: chainEnv(fx, liveBrit(fx, 90092), {
        REMOTE_SHA: BASE,
        BERTH_PREPUSH_TTL_S: "3",
        PHASE_L_LIMIT_S: "3",
        PHASE_L_SETTLE_S: "3",
        PHASE_L_KILL_S: "1",
        PHASE_L_GRACE_S: "5",
      }),
    }),
    handed = Date.now();
  assert.equal(r.status, 0, r.out);
  writeFileSync(join(fx.bin, "hang"), "");
  // Deadline: the hand-over + 3 + 3 s; the hung renewal is cut to end by it, then the release runs.
  const s = await pollSettle(fx, / settle /, 20000),
    pid = agentPid(fx);
  assert.match(settleLine(s), new RegExp(`settle ${HEAD} unconfirmed dev= tool=brit reason=`));
  assert.ok(Date.now() - handed < 6000 + 8000, `settled ${Date.now() - handed} ms after the hand-over`);
  await pollCalls(fx, () => !alive(pid), 10000);
  assert.equal(releases(fx), 1, calls(fx).join("\n"));
});
test("a_refused_renewal_records_renewal_refused_and_releases_nothing_it_does_not_hold", async (t) => {
  const fx = fixture(t),
    r = await runBlock(fx, {
      env: chainEnv(fx, liveBrit(fx, 90094), { REMOTE_SHA: BASE, BERTH_PREPUSH_TTL_S: "3" }),
    });
  assert.equal(r.status, 0, r.out);
  writeFileSync(join(fx.bin, "refuse"), "");
  const s = await pollSettle(fx, / settle /, 6000);
  assert.match(
    settleLine(s),
    new RegExp(`settle ${HEAD} unconfirmed dev=111111111111 tool=brit reason=renewal-refused held=\\d+s released=not-held`),
  );
  assert.equal(releases(fx), 0, calls(fx).join("\n"));
});
test("an_agent_stuck_outside_its_bounded_calls_is_ended_by_the_watchdog", async (t) => {
  // Every call of the agent has a limit of its own; this stands for a wait that has none.
  const fx = fixture(t),
    r = await runBlock(fx, {
      after: "phase_l_alive() { while :; do sleep 0.2; done; }\nexport TMOUT=1\necho GATES-RAN; hook_pass",
      env: chainEnv(fx, liveBrit(fx, 90098), { REMOTE_SHA: BASE, PHASE_L_LIMIT_S: "1", PHASE_L_SETTLE_S: "1", PHASE_L_GRACE_S: "5" }),
    });
  assert.equal(r.status, 0, r.out);
  const pid = agentPid(fx),
    s = await pollSettle(fx, / settle /, 8000);
  assert.match(settleLine(s), new RegExp(`settle ${HEAD} unconfirmed dev= tool=brit reason=terminated:TERM held=\\d+s released=ok`));
  await pollCalls(fx, () => !alive(pid), 4000);
  assert.equal(releases(fx), 1, calls(fx).join("\n"));
});
test("a_terminated_agent_releases_once_and_records_why", async (t) => {
  const fx = fixture(t),
    r = await runBlock(fx, { env: chainEnv(fx, liveBrit(fx, 90096), { REMOTE_SHA: BASE }) });
  assert.equal(r.status, 0, r.out);
  const pid = agentPid(fx);
  await new Promise((x) => setTimeout(x, 600));
  process.kill(pid, "SIGTERM");
  const s = await pollSettle(fx, / settle /, 4000);
  assert.match(settleLine(s), new RegExp(`settle ${HEAD} unconfirmed dev= tool=brit reason=terminated:TERM held=\\d+s released=ok`));
  await pollCalls(fx, () => !alive(pid), 4000);
  assert.equal(releases(fx), 1, calls(fx).join("\n"));
});
});
