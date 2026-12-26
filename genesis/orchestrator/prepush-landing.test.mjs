import { test } from "node:test";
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
import { basename, join } from "node:path";
import { spawn, spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { landings } from "./gate-fence-count.mjs";
import { settlements } from "./sprint-delivery.mjs";
import { MARKERS } from "./gate-landing-markers.mjs";

const ROOT = fileURLToPath(new URL("../../", import.meta.url));
const HOOK = readFileSync(join(ROOT, ".husky/pre-push.bash"), "utf8");
const cleanEnv = Object.fromEntries(
  Object.entries(process.env).filter(
    ([k]) => !k.startsWith("GIT_") || k.startsWith("GIT_CONFIG_"),
  ),
);
function slice(a, b) {
  const x = HOOK.indexOf(a),
    y = HOOK.indexOf(b, x);
  assert.ok(x >= 0 && y > x);
  return HOOK.slice(x, y);
}
const BERTH = slice(
  "# ── Berth: integration claims",
  "# ── Berth: claims taken",
);
const PHASE = slice(
  "# ── Phase L: land in the CAS window",
  "# ── Phase L: end",
);
const STUB = `#!/usr/bin/env bash
root=$(git rev-parse --show-toplevel)
printf '%s|%s|sid=%s|owner=%s|ppid=%s\\n' "$(date +%s.%N)" "$*" "\${ELOHIM_SESSION_ID-}" "\${ELOHIM_SESSION_OWNER_PID-}" "$PPID" >> "$root/calls.log"
case "$1" in
 session-show) echo '{"mooring":{"session":"claude-9"},"leases":{}}';;
 claim) echo "dev-integration: claimed by $ELOHIM_SESSION_ID claimed_at=1001.125";;
 owner-check|moor|unmoor) exit 0;; release) echo released;;
esac
`;
const RUNNER = `import {appendFileSync} from "node:fs";import {join} from "node:path";
const root=process.cwd();const rec=process.env.GATE_EVIDENCE_RECORD??"unset";
appendFileSync(join(root,"events.log"),Date.now()+" gate-runner "+process.argv.slice(2).join(" ")+" GATE_COMMIT="+(process.env.GATE_COMMIT??"")+" GATE_EVIDENCE="+(process.env.GATE_EVIDENCE??"")+" RECORD="+rec+"\\n");
const project = process.argv.at(-1);
if (process.env.REUSE === "1") console.log("[gate] "+project+" reused: green");
else console.log("[gate] "+project+" evidence: not reused: no attestation for this closure yet");
`;
function cmd(c, args, o = {}) {
  const r = spawnSync(c, args, {
    cwd: o.cwd,
    env: { ...cleanEnv, ...o.env },
    encoding: "utf8",
    timeout: o.timeout ?? 10000,
  });
  assert.equal(r.error, undefined, `${c}: ${r.stderr}`);
  if (!o.allow)
    assert.equal(r.status, 0, `${c} ${args.join(" ")}\n${r.stdout}${r.stderr}`);
  return r;
}
function git(cwd, ...args) {
  return cmd("git", args, { cwd });
}
function sha(cwd, ref = "HEAD") {
  return git(cwd, "rev-parse", ref).stdout.trim();
}
function commit(repo, file, text, msg) {
  writeFileSync(join(repo, file), text);
  git(repo, "add", file);
  git(repo, "commit", "-m", msg);
  return sha(repo);
}
function fixture(t) {
  const dir = mkdtempSync(join(tmpdir(), "prepush-landing-")),
    origin = join(dir, "origin.git"),
    repo = join(dir, "repo"),
    hooks = join(repo, "hooks");
  // A test can end while a detached settle process still writes here; a removal that lists the
  // directory before that write lands fails with ENOTEMPTY (seen 2026-12-01 under load), so retry.
  t.after(() =>
    rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 }),
  );
  git(dir, "init", "--bare", origin);
  git(dir, "init", repo);
  git(repo, "config", "user.email", "fixture@example.test");
  git(repo, "config", "user.name", "Fixture");
  git(repo, "checkout", "-b", "dev");
  commit(repo, "base.txt", "base\n", "base");
  git(repo, "remote", "add", "origin", origin);
  git(repo, "push", "-u", "origin", "dev");
  const base = sha(repo);
  commit(repo, "candidate.txt", "candidate\n", "candidate");
  mkdirSync(join(repo, "genesis/agentic/bin"), { recursive: true });
  writeFileSync(join(repo, "genesis/agentic/bin/berth"), STUB);
  chmodSync(join(repo, "genesis/agentic/bin/berth"), 0o755);
  writeFileSync(
    join(repo, "genesis/agentic/pool-policy.json"),
    JSON.stringify({
      berth: {
        channel: { max_skew_s: 0, fence_margin_s: 0, confirm_wait_s: 0 },
      },
    }),
  );
  mkdirSync(join(repo, "genesis/orchestrator"), { recursive: true });
  writeFileSync(join(repo, "genesis/orchestrator/gate-runner.mjs"), RUNNER);
  mkdirSync(hooks);
  writeFileSync(
    join(hooks, "pre-push"),
    `#!/usr/bin/env bash\nset -o pipefail\nGATE_READING_RUN_ID=pre-push-fixture\nexport HOOK_WORK_TREE=$(git rev-parse --show-toplevel)\nZERO_SHA=${"0".repeat(40)}\nPUSH_LINES=(); while read -r l; do PUSH_LINES+=("$l"); done\ndevice_epr() { echo "$EPR_BIN"; }\n${BERTH}${PHASE}echo GATES-RAN\nexport GATE_EVIDENCE=\${GATE_EVIDENCE:-reuse}\nhook_pass\n`,
  );
  chmodSync(join(hooks, "pre-push"), 0o755);
  git(repo, "config", "core.hooksPath", hooks);
  return { dir, origin, repo, hooks, base };
}
function push(fx, args = ["origin", "HEAD:dev"], env = {}) {
  const started = Date.now();
  const r = cmd("git", ["push", ...args], {
    cwd: fx.repo,
    env: { ELOHIM_DEVICE_KEY_FILE: join(fx.dir, "none"), EPR_BIN: "", ...env },
    allow: true,
    timeout: 20000,
  });
  return { ...r, out: r.stdout + r.stderr, started, ended: Date.now() };
}
function calls(fx) {
  const p = join(fx.repo, "calls.log");
  return existsSync(p)
    ? readFileSync(p, "utf8").trim().split("\n").filter(Boolean)
    : [];
}
const av = (l) => l.split("|")[1],
  ts = (l) => Number(l.split("|")[0]);
async function poll(f, ms = 5000) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    const v = f();
    if (v) return v;
    await new Promise((r) => setTimeout(r, 25));
  }
  assert.fail("poll timeout");
}
function clear(fx) {
  writeFileSync(join(fx.repo, "calls.log"), "");
  writeFileSync(join(fx.repo, "events.log"), "");
}
function other(fx, name = "other") {
  const p = join(fx.dir, name);
  git(fx.dir, "clone", fx.origin, p);
  git(p, "config", "user.email", "other@example.test");
  git(p, "config", "user.name", "Other");
  git(p, "checkout", "dev");
  return p;
}
function advance(fx, file = "other.txt", text = "other\n") {
  const p = other(fx, `other-${Math.random()}`);
  const s = commit(p, file, text, "other");
  git(p, "push", "origin", "dev");
  return s;
}

test("phase_l_ff_lands_with_zero_gate_calls_inside_the_window", async (t) => {
  const fx = fixture(t),
    r = push(fx);
  assert.equal(r.status, 0, r.out);
  assert.equal(
    existsSync(join(fx.repo, "events.log"))
      ? readFileSync(join(fx.repo, "events.log"), "utf8")
      : "",
    "",
  );
  await poll(() => calls(fx).find((l) => av(l).startsWith("release ")));
});
test("landing closes only its own mounted session after release", async (t) => {
  const fx = fixture(t);
  const result = push(fx, undefined, {
    EPR_BIN: join(fx.repo, "genesis/agentic/bin/berth"),
    ELOHIM_SESSION_ID: "caller",
    ELOHIM_SESSION_OWNER_PID: String(process.pid),
  });
  assert.equal(result.status, 0, result.out);
  const closed = await poll(() =>
    calls(fx).find((line) => av(line).startsWith("session close ")),
  );
  const released = calls(fx).find((line) => av(line).startsWith("release "));
  assert.ok(released && ts(released) <= ts(closed));
  const session = released.split("|")[2].slice(4);
  assert.match(session, /^pre-push-/);
  assert.equal(av(closed), `session close --expect-session ${session}`);
  assert.equal(closed.split("|")[2], `sid=${session}`);
});
test("settle_arm_releases_after_the_real_git_push_exits", async (t) => {
  const fx = fixture(t),
    r = push(fx);
  assert.equal(r.status, 0, r.out);
  const rel = await poll(() =>
    calls(fx).find((l) => av(l).startsWith("release ")),
  );
  assert.ok(
    ts(rel) * 1000 >= r.ended,
    `release ${ts(rel) * 1000} >= push exit ${r.ended}`,
  );
  const line = await poll(() => {
    const p = join(fx.repo, ".git/landing/settle.log");
    return (
      existsSync(p) &&
      readFileSync(p, "utf8").match(/settle .* landed dev=/)?.[0]
    );
  });
  assert.match(line, /landed/);
  // The count credits the landing to this push, and every reader of the settle line finds it as before: the count,
  // sprint-delivery.mjs, and the step of genesis/a2o devices-share-one-berth, whose pattern is copied here.
  const log = readFileSync(join(fx.repo, ".git/landing/settle.log"), "utf8"),
    head = sha(fx.repo);
  assert.deepEqual(
    landings(log).map(({ commit, branch, run }) => [commit, branch, run]),
    [[head, "dev", "pre-push-fixture"]],
  );
  assert.deepEqual(settlements(log).map((l) => l.commit), [head]);
  assert.match(
    log,
    new RegExp(
      `settle ${head} landed dev=${head.slice(0, 12)} tool=git held=\\d+s released=ok$`,
      "m",
    ),
  );
});
test("a_landing_on_another_remote_is_no_landing_of_this_push", async (t) => {
  const fx = fixture(t),
    fork = join(fx.dir, "fork.git");
  // Its dev is where the integration dev is, so nothing but the remote tells the two landings apart.
  git(fx.dir, "clone", "--bare", fx.origin, fork);
  git(fx.repo, "remote", "add", "fork", fork);
  const r = push(fx, ["fork", "HEAD:dev"]);
  assert.equal(r.status, 0, r.out);
  const read = () => readFileSync(join(fx.repo, ".git/landing/settle.log"), "utf8"),
    head = sha(fx.repo);
  await poll(() => / landed dev=.* released=ok$/m.test(read()));
  assert.equal(sha(fx.origin, "dev"), fx.base);
  const [landing, ...more] = landings(read());
  assert.deepEqual(
    [landing.commit, landing.branch, more.length],
    [head, "dev of a remote not named origin", 0],
  );
  assert.match(landing.run, /^pre-push-/);
  assert.deepEqual(settlements(read()).map((l) => l.commit), [head]);
});
test("settle_records_did_not_land_when_origin_rejects", async (t) => {
  const fx = fixture(t),
    p = join(fx.origin, "hooks/pre-receive");
  writeFileSync(p, "#!/bin/sh\nexit 1\n");
  chmodSync(p, 0o755);
  const r = push(fx);
  assert.notEqual(r.status, 0, r.out);
  const line = await poll(() => {
    const q = join(fx.repo, ".git/landing/settle.log");
    return (
      existsSync(q) &&
      readFileSync(q, "utf8").match(/settle .* did-not-land dev=/)?.[0]
    );
  });
  assert.match(line, /did-not-land/);
  assert.doesNotMatch(
    readFileSync(join(fx.repo, ".git/landing/settle.log"), "utf8"),
    /^push /m,
  );
});
// CD-key-moves: the re-execution of one reused verdict starts only after the settle line of a
// landing on dev, detached, and writes to reexec.log, never to settle.log.
function reexecFixture(t) {
  const fx = fixture(t);
  writeFileSync(
    join(fx.repo, "genesis/orchestrator/landing-reexec.mjs"),
    `import {appendFileSync, existsSync, readFileSync} from "node:fs";
const at = process.argv.indexOf("--candidates") + 1;
const text = existsSync(process.argv[at]) ? readFileSync(process.argv[at], "utf8") : "missing";
appendFileSync(${JSON.stringify(join(fx.dir, "reexec-args.log"))}, Date.now() + " " + process.env.ELOHIM_SESSION_ID + "/" + process.env.ELOHIM_SESSION_OWNER_PID + " " + process.argv.slice(2).join(" ") + " CANDIDATES=" + text.trim() + "\\n");
console.log("[reexec] stub");
`,
  );
  // Where the hook puts it: <git-common-dir>/landing/reexec/<run id>.jsonl.
  const candidates = join(fx.repo, ".git/landing/reexec/pre-push-fixture.jsonl");
  mkdirSync(join(fx.repo, ".git/landing/reexec"), { recursive: true });
  writeFileSync(candidates, '{"v":1}\n');
  return { ...fx, candidates, args: join(fx.dir, "reexec-args.log") };
}
test("reexec_starts_after_the_landed_settle_line_and_never_writes_settle_log", async (t) => {
  const fx = reexecFixture(t),
    r = push(fx, undefined, { GATE_REEXEC_CANDIDATES: fx.candidates, GATE_REEXEC: "on", ELOHIM_SESSION_ID: "ordinary", ELOHIM_SESSION_OWNER_PID: "789" });
  assert.equal(r.status, 0, r.out);
  const settle = join(fx.repo, ".git/landing/settle.log");
  const called = await poll(
    () => existsSync(fx.args) && readFileSync(fx.args, "utf8").trim(),
  );
  const landed = sha(fx.repo);
  assert.ok(called.includes(" ordinary/789 "), called);
  assert.match(
    called,
    new RegExp(
      `--candidates ${fx.candidates} --landed ${landed} --root .* --result landed --target dev CANDIDATES=\\{"v":1\\}$`,
    ),
  );
  const log = readFileSync(settle, "utf8").trim().split("\n");
  assert.match(log.at(-1), /settle .* landed dev=/, "the settle line stays last");
  assert.ok(!log.some((l) => l.includes("[reexec]")));
  assert.ok(
    Number(called.split(" ")[0]) >= r.ended,
    "the re-execution starts only after the push has returned",
  );
  await poll(
    () =>
      existsSync(join(fx.repo, ".git/landing/reexec.log")) &&
      readFileSync(join(fx.repo, ".git/landing/reexec.log"), "utf8").includes(
        "[reexec] stub",
      ),
  );
});
for (const [name, env] of [
  ["a_rejected_push", { GATE_REEXEC: "on" }],
  ["GATE_REEXEC_off", { GATE_REEXEC: "off" }],
  ["GATE_REEXEC_unset", {}],
]) {
  test(`reexec_after_${name}_drops_the_candidates_and_starts_nothing`, async (t) => {
    const fx = reexecFixture(t);
    if (name === "a_rejected_push") {
      const p = join(fx.origin, "hooks/pre-receive");
      writeFileSync(p, "#!/bin/sh\nexit 1\n");
      chmodSync(p, 0o755);
    }
    push(fx, undefined, { GATE_REEXEC_CANDIDATES: fx.candidates, ...env });
    await poll(() => {
      const q = join(fx.repo, ".git/landing/settle.log");
      return existsSync(q) && /settle /.test(readFileSync(q, "utf8"));
    });
    await poll(() => !existsSync(fx.candidates));
    assert.equal(existsSync(fx.args), false, "no re-execution was started");
  });
}
// The push record: the landing agent says `landed` after its own read of the forge, for `brit push`
// leaves the local origin/dev where it was.
for (const [name, { args, rejects, made = true }, written] of [
  ["a_landing_on_dev", {}, true],
  ["a_rejected_push", { rejects: true }, false],
  ["a_push_of_main", { args: ["origin", "HEAD:main"] }, false],
  ["a_record_already_taken_in", { made: false }, false],
]) {
  test(`push_record_after_${name}`, async (t) => {
    const fx = fixture(t), record = join(fx.dir, "push-record");
    if (made) writeFileSync(record, "push - {}\n");
    if (rejects) {
      const p = join(fx.origin, "hooks/pre-receive");
      writeFileSync(p, "#!/bin/sh\nexit 1\n");
      chmodSync(p, 0o755);
    }
    push(fx, args, { GATE_PUSH_RECORD: record });
    if (written) await poll(() => readFileSync(record, "utf8").includes("landed"));
    else {
      await poll(() => {
        const q = join(fx.repo, ".git/landing/settle.log");
        return existsSync(q) && /settle /.test(readFileSync(q, "utf8"));
      });
      await new Promise((r) => setTimeout(r, 300));
    }
    assert.equal(
      existsSync(record) ? readFileSync(record, "utf8") : null,
      made ? `push - {}\n${written ? `\nlanded - {"commit":"${sha(fx.repo)}"}\n` : ""}` : null,
    );
  });
}
for (const mode of ["shadow", "off", undefined]) {
  test(`late_news_after_a_landing_with_GATE_CONFLICTS_${mode}`, async (t) => {
    const fx = fixture(t), record = join(fx.dir, "push-record"), said = join(fx.dir, "late-news");
    writeFileSync(record, "push - {}\n");
    writeFileSync(
      join(fx.repo, "genesis/orchestrator/gate-late-news.mjs"),
      `import {appendFileSync, readFileSync} from "node:fs";
appendFileSync(${JSON.stringify(said)}, process.env.ELOHIM_SESSION_ID + " " + process.argv.slice(2).join(" ") + "\\n" + readFileSync(process.env.GATE_PUSH_RECORD, "utf8"));
`,
    );
    push(fx, undefined, { GATE_PUSH_RECORD: record, ELOHIM_SESSION_ID: "ordinary", ...(mode ? { GATE_CONFLICTS: mode } : {}) });
    const landed = `\nlanded - {"commit":"${sha(fx.repo)}"}\n`;
    await poll(() => readFileSync(record, "utf8").includes(landed));
    if (mode === "shadow") {
      await poll(() => existsSync(said) && readFileSync(said, "utf8").includes("landed"));
      assert.equal(readFileSync(said, "utf8"), `ordinary start --root ${fx.repo}\npush - {}\n${landed}`);
    } else {
      await new Promise((r) => setTimeout(r, 500));
      assert.equal(existsSync(said), false);
    }
  });
}
test("reexec_candidates_are_named_only_for_a_push_to_dev_before_any_gate_runs", (t) => {
  const OFFER = slice(
    "# CD-key-moves: on a push to dev, each gate",
    "export GATE_REEXEC_CANDIDATES",
  );
  assert.ok(
    HOOK.indexOf(OFFER) < HOOK.indexOf("GATE_RUN_KIND=pre-push RUST_STYLE_SHADOW_V2=0 node genesis/orchestrator/gate-runner.mjs"),
    "the file is named before the project gates run",
  );
  const fx = fixture(t);
  const run = (env) =>
    cmd(
      "bash",
      ["-c", `${OFFER}export GATE_REEXEC_CANDIDATES\nprintf '%s' "$GATE_REEXEC_CANDIDATES"`],
      { cwd: fx.repo, env: { GATE_READING_RUN_ID: "pre-push-run", ...env } },
    ).stdout;
  const named = run({ LIVE_DEV_SHA: "a".repeat(40), GATE_REEXEC: "on" });
  assert.equal(named, join(fx.repo, ".git/landing/reexec/pre-push-run.jsonl"));
  assert.ok(existsSync(join(fx.repo, ".git/landing/reexec")));
  assert.equal(run({ LIVE_DEV_SHA: "", GATE_REEXEC: "on" }), "", "a push not to dev offers nothing");
  assert.equal(run({ LIVE_DEV_SHA: "a".repeat(40), GATE_REEXEC: "off" }), "");
  assert.equal(run({ LIVE_DEV_SHA: "a".repeat(40) }), "", "unset is off: nothing is offered");
});
test("moved_base_rebases_in_place_regates_and_refuses", async (t) => {
  const fx = fixture(t),
    newTip = advance(fx),
    r = push(fx, undefined, { PROJECTS: "orchestrator", REUSE: "1" });
  assert.equal(r.status, 1, r.out);
  assert.ok(
    r.out.split("\n").some((l) => MARKERS.moved.re.test(l)),
    r.out,
  );
  assert.match(r.out, /1 reused, 0 ran/);
  const head = sha(fx.repo),
    parent = sha(fx.repo, "HEAD^");
  assert.equal(parent, newTip);
  const ev = readFileSync(join(fx.repo, "events.log"), "utf8").trim();
  assert.match(
    ev,
    new RegExp(
      `gate-runner --target orchestrator GATE_COMMIT=${head} GATE_EVIDENCE=reuse RECORD=unset`,
    ),
  );
  const rel = calls(fx).find((l) => av(l).startsWith("release "));
  assert.ok(
    ts(rel) * 1000 <= Number(ev.split(" ")[0]),
    "release precedes regate",
  );
  clear(fx);
  const again = push(fx);
  assert.equal(again.status, 0, again.out);
  assert.equal(readFileSync(join(fx.repo, "events.log"), "utf8"), "");
  await poll(() => calls(fx).find((l) => av(l).startsWith("release ")));
});
test("a closure miss on a moved base counts the repeated gate", t => {
  const fx = fixture(t);
  advance(fx);
  const r = push(fx, undefined, { PROJECTS: "orchestrator" });
  assert.equal(r.status, 1, r.out);
  assert.match(r.out, /0 reused, 1 ran/);
});
test("moved_base_conflict_aborts_and_refuses", (t) => {
  const fx = fixture(t),
    before = sha(fx.repo);
  writeFileSync(join(fx.repo, "base.txt"), "candidate conflict\n");
  git(fx.repo, "add", "base.txt");
  git(fx.repo, "commit", "--amend", "--no-edit");
  const candidate = sha(fx.repo);
  advance(fx, "base.txt", "other conflict\n");
  const r = push(fx, undefined, { PROJECTS: "" });
  assert.equal(r.status, 1, r.out);
  assert.equal(sha(fx.repo), candidate);
  assert.match(r.out, /base\.txt/);
  assert.notEqual(candidate, before);
});
test("moved_base_never_rebases_a_ref_that_is_not_checked_out", (t) => {
  const fx = fixture(t),
    candidate = sha(fx.repo);
  git(fx.repo, "checkout", "-b", "workspace", fx.base);
  advance(fx);
  const r = push(fx, ["origin", `${candidate}:dev`]);
  assert.equal(r.status, 1, r.out);
  assert.match(r.out, /is not checked out here/);
  assert.equal(sha(fx.repo), fx.base);
});
test("origin_unreadable_for_fetch_lands_on_gits_base_and_says_so", async (t) => {
  const fx = fixture(t);
  git(fx.repo, "config", "remote.origin.pushurl", fx.origin);
  git(fx.repo, "config", "remote.origin.url", join(fx.dir, "missing.git"));
  const r = push(fx);
  assert.equal(r.status, 0, r.out);
  assert.match(r.out, /origin unreadable .*landing on the base git sent/);
  // The agent waits 2 s between its reads of an origin that never answers, so 5 s is too near.
  await poll(
    () => calls(fx).find((l) => av(l).startsWith("release ")),
    20000,
  );
});
test("every_exit_0_after_the_phase_l_markers_is_hook_pass", () => {
  const tail = HOOK.slice(
    HOOK.indexOf("# ── Phase L: end") + "# ── Phase L: end".length,
  );
  let depth = 0;
  const bad = [];
  for (const [i, line] of tail.split("\n").entries()) {
    if (depth === 0 && /^\s*exit 0\s*(?:#.*)?$/.test(line)) bad.push(i);
    for (const c of line.replace(/#.*$/, "")) {
      if (c === "{") depth++;
      if (c === "}") depth = Math.max(0, depth - 1);
    }
  }
  assert.deepEqual(bad, []);
});
test("household_head_runs_before_the_final_hook_pass", () => {
  const end = HOOK.indexOf("# ── Household head: end"),
    last = HOOK.lastIndexOf("hook_pass");
  assert.ok(end >= 0 && end < last);
  assert.match(HOOK.slice(end, last), /brit_advisory/);
});
