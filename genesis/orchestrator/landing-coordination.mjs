// A projection of the existing landing intents. A suggestion is never a lease or a verdict.
import { execFileSync, spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { resolve } from "node:path";
import { ownQueue } from "./landing-intent.mjs";
import {
  attemptExpired,
  gitOracle,
  UNKNOWN_OWNER_WINDOW_MS,
  validRow,
} from "./gate-landing-base.mjs";

const compare = (a, b) => (a < b ? -1 : a > b ? 1 : 0);
const byAge = (a, b) => a.raisedAt - b.raisedAt || compare(a.intent, b.intent);

export function coordinate(queue, dev, policy, git) {
  if (
    queue.error ||
    !Number.isSafeInteger(queue.now) ||
    !Array.isArray(queue.intents) ||
    ![policy.max_skew_s, policy.freshness_s].every(
      (v) => Number.isSafeInteger(v) && v >= 0,
    )
  )
    throw new Error("missing queue clock, policy or intents");
  const issues = [];
  if (!queue.siblingsRead)
    issues.push(queue.siblingsWhy || "peer evidence unavailable");
  const skipped = new Map(
    (queue.advisory ?? []).map((a) => [
      a.intent,
      a.kind || a.why || "advisory",
    ]),
  );
  const rows = [];
  const seen = new Set();
  for (const r of queue.intents) {
    if (r.state !== "live") continue;
    if (!validRow(r, queue) || !Number.isSafeInteger(r.raisedAt)) {
      issues.push("invalid live intent");
      continue;
    }
    if (seen.has(r.intent) || r.tree === dev.tree) continue;
    seen.add(r.intent);
    const age = queue.now - r.deviceFoldedAt;
    const stale =
      r.own === true
        ? queue.now - r.raisedAt > UNKNOWN_OWNER_WINDOW_MS && !r.verified
        : !queue.siblingsRead ||
          !Number.isSafeInteger(r.deviceFoldedAt) ||
          age > policy.freshness_s * 1000 ||
          age < -policy.max_skew_s * 1000;
    const reason =
      skipped.get(r.intent) ||
      (stale ||
      attemptExpired(r, queue.now, policy.max_skew_s) ||
      r.raisedAt > queue.now + policy.max_skew_s * 1000
        ? "refresh evidence"
        : null);
    rows.push({ ...r, reason, shared: [] });
  }
  const active = rows.filter((r) => !r.reason);
  const trees = git.baseTrees(active.map((r) => r.base));
  const gates = new Map();
  for (const r of active) {
    const landing = git.landingCommit(r.change);
    if (landing && git.isAncestor(landing.commit, dev.commit)) {
      r.reason = "already integrated";
      continue;
    }
    for (const [project, closure] of Object.entries(r.closures ?? {})) {
      if (!/^[a-f0-9]{64}$/.test(closure)) continue;
      const key = JSON.stringify([project, closure]);
      if (!gates.has(key)) gates.set(key, []);
      gates.get(key).push(r);
    }
  }
  for (const [key, group] of gates) {
    if (group.length < 2) continue;
    const [project, closure] = JSON.parse(key);
    for (const r of group) r.shared.push({ project, closure });
  }
  const order = [];
  let base = dev.tree;
  const remaining = new Set(active.filter((r) => !r.reason));
  while (remaining.size) {
    const ready = [...remaining].filter((r) => trees.get(r.base) === base);
    if (!ready.length) break;
    ready.sort(
      (a, b) =>
        Number(b.verified) - Number(a.verified) ||
        b.shared.length - a.shared.length ||
        byAge(a, b),
    );
    const next = ready[0];
    next.reason = order.length
      ? "check after predecessor"
      : "check against dev";
    order.push(next);
    remaining.delete(next);
    base = next.tree;
  }
  for (const r of remaining)
    r.reason = trees.has(r.base)
      ? "reconcile base with author"
      : "fetch missing base";
  const item = (r) => ({
    change: r.change,
    intent: r.intent,
    device: r.device,
    session: r.session,
    base: r.base,
    reason: r.reason,
    verified: r.verified === true,
    shared: r.shared.sort((a, b) => compare(a.project, b.project)),
    misses: (queue.misses ?? [])
      .filter(
        (m) => m.intent === r.intent && m.closure === r.closures?.[m.project],
      )
      .map(({ project, closure, event, carriedBy }) => ({
        project,
        closure,
        event,
        carriedBy,
      })),
  });
  const selected = new Set(order);
  return {
    advisory: true,
    dev,
    issues,
    proposed: order.map(item),
    other: rows
      .filter((r) => !selected.has(r))
      .sort(byAge)
      .map(item),
  };
}

// A quiet lane still requires the ordinary authenticated lease at settlement.
// Do not use this recommendation to authorize a landing.
export function suggestIntegrators(lane, rows, freshness) {
  const roles = lane?.lanePresence;
  if (
    !/^[a-f0-9]{64}$/.test(roles?.revision ?? "") ||
    !Number.isSafeInteger(roles?.active_from_ms) ||
    !Number.isSafeInteger(lane.now) ||
    roles.active_from_ms > lane.now ||
    !Array.isArray(roles.always_on) ||
    !Array.isArray(lane.laneIncomplete) ||
    lane.laneIncomplete.length
  )
    return [];
  const roster = [...new Set(roles.always_on)].sort();
  if (
    !roster.length ||
    roster.some((did) => {
      const seen =
        did === lane.device ? lane.now : lane.others?.[did]?.last_seen;
      return (
        !Number.isSafeInteger(seen) ||
        seen > lane.now ||
        lane.now - seen > freshness * 1000
      );
    })
  )
    return [];
  const load = new Map(roster.map((did) => [did, 0]));
  return rows.map((row) => {
    const [first] = roster.sort(
      (a, b) =>
        load.get(a) - load.get(b) ||
        Number(b === row.device) - Number(a === row.device) ||
        compare(a, b),
    );
    load.set(first, load.get(first) + 1);
    return first;
  });
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = resolve(fileURLToPath(new URL("../..", import.meta.url)));
  const brit = (...args) =>
    execFileSync(process.env.BRIT_BIN || "brit", args, {
      cwd: root,
      encoding: "utf8",
    }).trim();
  const commit = brit("rev-parse", "origin/dev");
  const dev = { commit, tree: brit("rev-parse", commit + "^{tree}") };
  const policy = JSON.parse(
    brit("show", commit + ":genesis/agentic/pool-policy.json"),
  ).berth.channel;
  const { queue, epr, store } = ownQueue(root, process.env, spawnSync);
  const result = coordinate(queue, dev, policy, gitOracle(root));
  const reading = spawnSync(
    epr,
    ["peer", "leases", "--json", "--root", store],
    { cwd: root, encoding: "utf8", timeout: 15000 },
  );
  let lane;
  try {
    if (reading.status === 0) lane = JSON.parse(reading.stdout);
  } catch {
    /* report unavailable below */
  }
  const picks =
    lane?.device === queue.device && !result.issues.length
      ? suggestIntegrators(lane, result.proposed, policy.freshness_s)
      : [];
  result.lane = !lane
    ? "unavailable"
    : !lane.lanePresence
      ? "legacy"
      : !result.proposed.length
        ? "no candidate"
        : picks.length
          ? "suggested"
          : "check lane readiness";
  result.proposed.forEach((row, i) => {
    row.suggestedIntegrator = picks[i] ?? null;
  });
  if (process.argv[2] === "json") console.log(JSON.stringify(result));
  else {
    console.log(
      "Advisory queue against local origin/dev",
      commit,
      "— fetch again before landing",
    );
    console.log("Integrator selection", result.lane);
    for (const issue of result.issues) console.log(JSON.stringify(issue));
    for (const [n, r] of result.proposed.entries())
      console.log(n + 1, JSON.stringify(r));
    for (const r of result.other) console.log("-", JSON.stringify(r));
  }
}
