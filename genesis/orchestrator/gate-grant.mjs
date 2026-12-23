// The lander's grant check (carrier slice 2b, JavaScript half): before a sibling device's green
// verdict stands in for a gate, ask `epr flow carry admit-verdict` whether that verdict may be
// reused. Rust verifies the grant, carrier record, window and coverage. For carried
// verdicts the lander also compares the recorded execution root against its own Git history. Design: genesis/docs/superpowers/specs/2026-11-27-carrier-acts-under-a-steward-grant-design.md
// ("The record a carry act leaves", "The carrier record", slice 2b).
//
// GATE_CARRY_ADMIT=on-own|on|shadow|off, default `shadow` (carryAdmitMode), read once per gate run
// (gate-runner.mjs runProject). Two paths are asked about: a SIBLING device's green (`--device`)
// and this workspace's OWN green (`--own`; on a device that both carries and lands, a carried run
// signs its attestation with the shared brit agent key, so the landing gate would otherwise reuse
// it as its own green unasked).
//
//   value    sibling green                           own green
//   off      not asked                               not asked
//   shadow   asked, one line printed, no change      asked, one line printed, no change
//   on       ENFORCED: reused only when admitted     asked, one line printed, no change
//   on-own   ENFORCED                                ENFORCED: reused only when admitted
//
// Every print-only ask draws on its OWN budget (shadowAdmission), never the read-shadow budget the
// read-shadow, grade and fence-scope share. The default depends on whose verdict is asked about. An
// OWN ask gets GATE_CARRY_ADMIT_CALL_MS per ask (default 1000) out of GATE_CARRY_ADMIT_BUDGET_MS in
// total (default 2000), per gate process, as the recipe-key shadow's budget is. The FIRST SIBLING ask
// in a gate process gets 12000 ms (ADMIT_SHADOW_BUDGET.siblingCallMs) and stands outside that total:
// it is not bounded by what own asks spent and its time is not charged to them, so own asks keep
// today's 1 s / 2 s. Every later sibling ask in the process draws on the own budget like an own ask,
// so a loop spends at most 12 s plus the 2 s total. An explicit env value wins for both kinds: a set
// GATE_CARRY_ADMIT_CALL_MS is the per-ask bound of every ask, and a set GATE_CARRY_ADMIT_BUDGET_MS
// bounds and is charged by every ask, the first sibling ask included. Measured 2026-12-05 (a real
// two-device carry): a sibling's carried verdict took 5634 and 7783 ms through grantAdmission (5637 ms
// in a one-device replay; the native verb's earliest refusal alone 0.95 to 1.13 s), so at 1 s the
// shadow read `refuse admission-unreadable (timeout after 1 s) [1039 ms]` and could never report on a
// carried verdict. A gate process normally asks once, so the total rarely matters. When it is spent, one
// `admit (shadow): skipped for budget` line and no more asks; when the epr predates the command,
// one `admit (shadow): unavailable (epr predates admit-verdict)` line and no more asks. Both are
// once per gate PROCESS, not per push: the pre-push hook runs one process per project, so a push
// may print either line once per reused project, which is accepted. A process can also gate
// several projects (`just gate orchestrator` runs both halves, and `just gate` with no target
// every changed project), so every later reuse in it still prints one `admit (shadow): not asked
// (<why>)` line and asks nothing: no reuse is silent. Each asked line carries the ask's wall time
// in milliseconds. An enforced ask has its own 20 s bound and no budget, and fails
// closed on every ask. A carried record that passes the native grant checks still requires the
// lander's independently verified execution root and a complete X1 machinery inventory.
//
// Fail closed: anything this module cannot read as a decided answer is `admission-unreadable`,
// which refuses. It never throws.

import { spawnSync } from 'child_process';
import { deviceEpr } from './device-epr.mjs';
import { EXEC_ROOT_MATCH, deviceRoot, execRootRefusal } from './gate-evidence.mjs';

/** The bound on one admission read, as for the other bounded reads beside a gate. */
// 20 s (F3 slice 1): a timeout costs the whole gate (eprfs is 1,300 to 2,600 s on this device) and
// a larger budget costs seconds. Measured: about 3 s against a device's real folded history with one
// cargo build running; over 10 s for the fixture's execution-root check under parallel node load; and
// the lander asks while a push's other work runs. A timeout only loses reuse; it writes no veto.
export const CARRY_ADMIT_TIMEOUT_MS = 20_000;

export const CARRY_ADMIT_MODES = Object.freeze(['on-own', 'on', 'shadow', 'off']);

/** Whether `mode` enforces the answer on the sibling path, and on the own path. */
export const enforcesSibling = mode => mode === 'on' || mode === 'on-own';
export const enforcesOwn = mode => mode === 'on-own';
/** Whether `mode` asks, print-only, on the sibling path, and on the own path. */
export const shadowsSibling = mode => mode === 'shadow';
export const shadowsOwn = mode => mode === 'shadow' || mode === 'on';

/**
 * The reason a refused or unusable answer is reported under: the command's own refusing reason,
 * else `admission-unreadable` (an answer whose `admit` is not the boolean false, or whose reason is
 * not a string, is never quoted, so a malformed `{ admit: 'true', reason: 'granted' }` does not read
 * as a grant).
 */
export function refusalReason(answer) {
  return answer && answer.admit === false && typeof answer.reason === 'string' && answer.reason
    && !ADMIT_REASONS.includes(answer.reason) ? answer.reason : UNREADABLE;
}

/** Historical admission reasons. A legacy native `granted` reply lacks execution-root evidence. */
export const ADMIT_REASONS = Object.freeze(['own-device', 'steward-device', 'granted']);

/** The reason this module gives for any answer it cannot read. Not one of the Rust's reasons. */
export const UNREADABLE = 'admission-unreadable';

/** GATE_CARRY_ADMIT, default `shadow`; an unknown value is `shadow` too, which changes nothing. `on-own` is exact. */
export function carryAdmitMode(env = process.env) {
  const declared = String(env?.GATE_CARRY_ADMIT ?? '').trim();
  return CARRY_ADMIT_MODES.includes(declared) ? declared : 'shadow';
}

function oneLine(value, fallback = '') {
  const line = String(value ?? '').trim().split(/\r?\n/, 1)[0].trim() || fallback;
  return line.length > 200 ? `${line.slice(0, 197)}...` : line;
}

/**
 * Whether a refused call shows an epr older than `admit-verdict`: exit 2 with the usage error an
 * epr that has `carry verify-grant` but no `admit-verdict` prints (its carry usage names no
 * admit-verdict), `unknown flow subcommand \`carry\`` from one older still, or a clap-style
 * `unrecognized subcommand`. A usage error from an epr that has the command names it, so it is not
 * read as missing.
 */
export function predatesAdmitVerdict(r) {
  if (r?.status !== 2) return false;
  const text = `${r.stderr ?? ''}${r.stdout ?? ''}`;
  if (/admit-verdict/.test(text)) return false;
  return /unrecognized subcommand|unknown flow subcommand `carry`|usage: epr flow carry verify-grant/.test(text);
}

function unreadable(detail) {
  return { admit: false, reason: UNREADABLE, detail: oneLine(detail, 'unreadable'), answer: null };
}

/**
 * Ask `epr flow carry admit-verdict` about one verdict: `device` (a sibling's did, exactly the
 * `device` field `epr peer verdicts` printed, which is the verdict's `via:` slot) or `own`, never
 * both. The device's head epr is asked (deviceEpr, the resolver emitGateVerdict and the sibling
 * read use) with `--root` at the device's served checkout (deviceRoot), where folded sibling
 * records live.
 *
 * `carry` (a carry claim's CID) asks about that one run of a measurement; epr refuses it for a gate, and
 * no gate path passes it.
 *
 * Returns `{ admit, reason, detail, answer }`: `answer` is the parsed JSON when the command
 * decided, else null. Exit 0 with `admit: true` admits; exit 1 with `admit: false` is a decided
 * refusal. Every other shape is `admission-unreadable`: exit 2 or any other status, a signal, a
 * spawn error, the 20 s timeout, output that is not one JSON object, an `admit` that is not a
 * boolean, a missing reason, `admit: true` beside a non-zero exit or a reason that is not an
 * admitting one, and `admit: false` beside exit 0.
 */
export function grantAdmission({
  root, project, closure, commit, device = null, own = false, carry = null,
  env = process.env, epr = null, spawn = spawnSync, timeout = CARRY_ADMIT_TIMEOUT_MS,
} = {}) {
  try {
    for (const [name, value] of [['project', project], ['closure', closure], ['commit', commit]]) {
      if (typeof value !== 'string' || !value.trim()) return unreadable(`no ${name} to ask about`);
    }
    const hasDevice = typeof device === 'string' && device.trim() !== '';
    if (hasDevice === Boolean(own)) return unreadable('exactly one of a device or own');
    const deadline = performance.now() + timeout;
    const command = epr || deviceEpr({ env });
    const store = deviceRoot(root, spawn);
    const args = [
      'flow', 'carry', 'admit-verdict', '--project', project, '--closure', closure, '--commit', commit,
      ...(own ? ['--own'] : ['--device', device]), ...(carry ? ['--carry', carry] : []), '--json', '--root', store,
    ];
    const r = spawn(command, args, { cwd: store, encoding: 'utf8', timeout });
    if (r?.error?.code === 'ETIMEDOUT') return unreadable(`timeout after ${timeout / 1000} s`);
    if (!r || typeof r !== 'object') return unreadable('spawn returned no result');
    if (r.error) return unreadable(`spawn error: ${oneLine(r.error.message ?? r.error.code ?? r.error, 'unknown')}`);
    if (r.status === null || r.status === undefined) return unreadable(r.signal ? `killed by ${r.signal}` : 'no exit status');
    if (r.status !== 0 && r.status !== 1) {
      const stderr = oneLine(r.stderr);
      const answer = unreadable(`exit ${r.status}${stderr ? `: ${stderr}` : ''}`);
      // Still unreadable (an enforced ask fails closed); flagged so a print-only ask stops asking.
      return predatesAdmitVerdict(r) ? { ...answer, unavailable: true } : answer;
    }
    let answer;
    try {
      answer = JSON.parse(String(r.stdout ?? ''));
    } catch (error) {
      return unreadable(`output is not JSON (${oneLine(error?.message, 'parse error')})`);
    }
    if (!answer || typeof answer !== 'object' || Array.isArray(answer)) return unreadable('output is not one JSON object');
    if (typeof answer.admit !== 'boolean') return unreadable('the answer has no boolean admit');
    if (typeof answer.reason !== 'string' || !answer.reason) return unreadable('the answer has no reason');
    if (answer.admit && r.status !== 0) return unreadable(`admit true beside exit ${r.status}`);
    if (!answer.admit && r.status === 0) return unreadable('admit false beside exit 0');
    if (answer.admit && !ADMIT_REASONS.includes(answer.reason)) return unreadable(`admit true with the refusing reason ${oneLine(answer.reason)}`);
    if (answer.reason === 'granted') return unreadable('legacy granted answer lacks an independent execution-root check');
    // Ordinary verdicts may also carry the observation timestamp as asOf.
    if (answer.admit && [answer.grant, answer.clause, answer.execRoot].some(value => value != null)) {
      return unreadable('ordinary device admission carries unexpected grant evidence');
    }
    if (answer.reason === 'exec-root-unverified') {
      const pending = answer.execRoot;
      const evidenceCid = value => typeof value === 'string' && /^baf[ky]rei[a-z2-7]{51}[aeimquy4]$/.test(value);
      const exitTime = typeof answer.asOf === 'string' && /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d{1,9})?Z$/.test(answer.asOf) &&
        Number.isFinite(Date.parse(answer.asOf));
      if (answer.admit || !pending || pending.project !== project || pending.closure !== closure ||
          pending.commit !== commit || pending.device !== (own ? null : device) ||
          typeof pending.execRootCommit !== 'string' || !evidenceCid(answer.grant) || !evidenceCid(answer.clause) || !exitTime ||
          !Array.isArray(answer.checks) || answer.checks.length !== 0) return unreadable('incomplete or mismatched execution-root record');
      const detail = execRootRefusal({ root, base: pending.execRootCommit, head: commit, project, spawn, deadline });
      // X2b: epr checked the signed grant and the record's shape; the lander's own check of E
      // (dev history, then covered machinery equality) is what turns that into an admission.
      if (detail === EXEC_ROOT_MATCH) return { admit: true, reason: 'exec-root', detail, answer };
      return { admit: false, reason: 'exec-root-unverified', detail, answer };
    }
    const checks = Array.isArray(answer.checks) ? answer.checks.map(check => oneLine(check)).filter(Boolean) : [];
    return { admit: answer.admit, reason: answer.reason, detail: checks.join('; '), answer };
  } catch (error) {
    return unreadable(`admission read failed: ${oneLine(error?.message ?? error, 'unknown')}`);
  }
}

/**
 * The shadow's one line: what enforcing would have decided for this green (`own` labels the own
 * path), and, when `ms` is given, the ask's wall time, so a landing shows what admit-verdict costs.
 */
export function admissionShadowLine(project, result, { own = false, ms = null } = {}) {
  const admitted = result?.admit === true;
  const reason = admitted && typeof result.reason === 'string' && result.reason ? result.reason : refusalReason(result);
  const detail = result?.detail ? ` (${oneLine(result.detail)})` : '';
  const took = Number.isFinite(ms) ? ` [${Math.max(0, Math.round(ms))} ms]` : '';
  return `[gate] ${project} admit (shadow${own ? ', own' : ''}): ${admitted ? 'admit' : 'refuse'} ${reason}${detail}${took}`;
}

// The print-only asks' own budget, apart from the read-shadow budget, per gate process, in the
// shape of the recipe-key shadow's (gate-recipe-key.mjs DEFAULT_BUDGET): a total and a per-call bound
// for own asks, and the per-call bound of the one sibling ask a process may make outside that total
// (a carried sibling verdict measured 5634 to 7783 ms on 2026-12-05).
export const ADMIT_SHADOW_BUDGET = Object.freeze({ totalMs: 2000, callMs: 1000, siblingCallMs: 12_000 });

function budgetMs(value, fallback) {
  const declared = String(value ?? '').trim();
  const n = declared ? Number(declared) : Number.NaN;
  return Number.isFinite(n) && n >= 0 ? Math.floor(n) : fallback;
}

// What this gate process has spent and said, and whether its one long sibling ask is used.
let processState = { spentMs: 0, skipped: false, unavailable: false, siblingAsked: false };

/** Forget this process's admit-shadow budget (tests; a gate process runs once). */
export function clearAdmitShadowBudget() {
  processState = { spentMs: 0, skipped: false, unavailable: false, siblingAsked: false };
}

/**
 * One print-only ask, inside the admit shadow's own per-process budget: `ask(timeoutMs)` runs
 * grantAdmission with that bound. Prints one line (ending in the ask's wall time) and returns the
 * answer, or prints one stop line (`skipped for budget`, `unavailable (epr predates admit-verdict)`)
 * the first time in a process and one `not asked (<why>)` line for every later call, and returns
 * null. Never throws. Own asks: GATE_CARRY_ADMIT_CALL_MS per ask (default 1000) out of
 * GATE_CARRY_ADMIT_BUDGET_MS in total (default 2000). The first sibling ask (`own` false) in a
 * process: 12000 ms by default, outside the own total and not charged to it; later sibling asks draw
 * on the own budget. A set env value wins for both kinds (a set total also bounds and is charged by
 * the first sibling ask). Why 12 s: on 2026-12-05 a carried sibling verdict took 5634 and 7783 ms
 * (5637 ms replayed), and at 1 s the shadow read `admission-unreadable (timeout after 1 s)`.
 */
export function shadowAdmission({
  project, own = false, ask, env = process.env, write = line => process.stdout.write(line), now = Date.now,
}) {
  const label = `[gate] ${project} admit (shadow${own ? ', own' : ''})`;
  try {
    const declaredTotal = budgetMs(env.GATE_CARRY_ADMIT_BUDGET_MS, null);
    const declaredCall = budgetMs(env.GATE_CARRY_ADMIT_CALL_MS, null);
    const totalMs = declaredTotal ?? ADMIT_SHADOW_BUDGET.totalMs;
    // The process's first sibling ask gets the long bound; with no declared total it stands outside
    // the own total (neither bounded by it nor charged to it).
    const long = !own && !processState.siblingAsked;
    const outside = long && declaredTotal === null;
    const callMs = declaredCall ?? (long ? ADMIT_SHADOW_BUDGET.siblingCallMs : ADMIT_SHADOW_BUDGET.callMs);
    // A stop already said in this process: this reuse is not asked, and says so, so it is not
    // read as a reuse the shadow never saw.
    if (processState.unavailable) {
      write(`${label}: not asked (epr predates admit-verdict, found earlier in this gate process)\n`);
      return null;
    }
    if (!outside && processState.spentMs >= totalMs) {
      if (!processState.skipped) {
        processState.skipped = true;
        write(`${label}: skipped for budget (${totalMs} ms admit budget spent); no further admit asks\n`);
      } else {
        write(`${label}: not asked (admit budget spent earlier in this gate process)\n`);
      }
      return null;
    }
    if (long) processState.siblingAsked = true;
    const left = outside ? Infinity : totalMs - processState.spentMs;
    const started = now();
    const answer = ask(Math.max(1, Math.min(CARRY_ADMIT_TIMEOUT_MS, callMs, left)));
    const ms = Math.max(0, Math.round(now() - started));
    if (!outside) processState.spentMs += ms;
    if (answer?.unavailable) {
      processState.unavailable = true;
      write(`${label}: unavailable (epr predates admit-verdict) [${ms} ms]; no further admit asks\n`);
      return answer;
    }
    write(`${admissionShadowLine(project, answer, { own, ms })}\n`);
    return answer;
  } catch (error) {
    try { write(`${label}: dropped (${oneLine(error?.message ?? error, 'unknown')})\n`); } catch { /* never a red */ }
    return null;
  }
}
