// The lander's grant check (carrier slice 2b, JavaScript half): before a sibling device's green
// verdict stands in for a gate, ask `epr flow carry admit-verdict` whether that verdict may be
// reused. The Rust decides everything (whether the verdict was carried, its grant, its carrier
// record, the window and coverage, with the one `glob_matches`); this module only asks and reads
// the answer. Design: genesis/docs/superpowers/specs/2026-11-27-carrier-acts-under-a-steward-grant-design.md
// ("The record a carry act leaves", "The carrier record", slice 2b).
//
// GATE_CARRY_ADMIT=on|shadow|off, default `shadow` (carryAdmitMode). `shadow` asks and prints what
// it would have decided and changes nothing; `on` reuses a sibling green only when the command
// admits it; `off` neither asks nor prints. Read once per gate run (gate-runner.mjs runProject).
//
// Fail closed: anything this module cannot read as a decided answer is `admission-unreadable`,
// which refuses. It never throws.

import { spawnSync } from 'child_process';
import { deviceEpr } from './device-epr.mjs';
import { deviceRoot } from './gate-evidence.mjs';

/** The bound on one admission read, as for the other bounded reads beside a gate. */
export const CARRY_ADMIT_TIMEOUT_MS = 10_000;

export const CARRY_ADMIT_MODES = Object.freeze(['on', 'shadow', 'off']);

/** The three answers the Rust's closed `AdmitReason` enum admits on; every other one refuses. */
export const ADMIT_REASONS = Object.freeze(['own-device', 'steward-device', 'granted']);

/** The reason this module gives for any answer it cannot read. Not one of the Rust's reasons. */
export const UNREADABLE = 'admission-unreadable';

/** GATE_CARRY_ADMIT, default `shadow`; an unknown value is `shadow` too, which changes nothing. */
export function carryAdmitMode(env = process.env) {
  const declared = String(env?.GATE_CARRY_ADMIT ?? '').trim();
  return CARRY_ADMIT_MODES.includes(declared) ? declared : 'shadow';
}

function oneLine(value, fallback = '') {
  const line = String(value ?? '').trim().split(/\r?\n/, 1)[0].trim() || fallback;
  return line.length > 200 ? `${line.slice(0, 197)}...` : line;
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
 * Returns `{ admit, reason, detail, answer }`: `answer` is the parsed JSON when the command
 * decided, else null. Exit 0 with `admit: true` admits; exit 1 with `admit: false` is a decided
 * refusal. Every other shape is `admission-unreadable`: exit 2 or any other status, a signal, a
 * spawn error, the 10 s timeout, output that is not one JSON object, an `admit` that is not a
 * boolean, a missing reason, `admit: true` beside a non-zero exit or a reason that is not an
 * admitting one, and `admit: false` beside exit 0.
 */
export function grantAdmission({
  root, project, closure, commit, device = null, own = false,
  env = process.env, epr = null, spawn = spawnSync, timeout = CARRY_ADMIT_TIMEOUT_MS,
} = {}) {
  try {
    for (const [name, value] of [['project', project], ['closure', closure], ['commit', commit]]) {
      if (typeof value !== 'string' || !value.trim()) return unreadable(`no ${name} to ask about`);
    }
    const hasDevice = typeof device === 'string' && device.trim() !== '';
    if (hasDevice === Boolean(own)) return unreadable('exactly one of a device or own');
    const command = epr || deviceEpr({ env });
    const store = deviceRoot(root, spawn);
    const args = [
      'flow', 'carry', 'admit-verdict', '--project', project, '--closure', closure, '--commit', commit,
      ...(own ? ['--own'] : ['--device', device]), '--json', '--root', store,
    ];
    const r = spawn(command, args, { cwd: store, encoding: 'utf8', timeout });
    if (r?.error?.code === 'ETIMEDOUT') return unreadable(`timeout after ${timeout / 1000} s`);
    if (!r || typeof r !== 'object') return unreadable('spawn returned no result');
    if (r.error) return unreadable(`spawn error: ${oneLine(r.error.message ?? r.error.code ?? r.error, 'unknown')}`);
    if (r.status === null || r.status === undefined) return unreadable(r.signal ? `killed by ${r.signal}` : 'no exit status');
    if (r.status !== 0 && r.status !== 1) {
      const stderr = oneLine(r.stderr);
      return unreadable(`exit ${r.status}${stderr ? `: ${stderr}` : ''}`);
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
    const checks = Array.isArray(answer.checks) ? answer.checks.map(check => oneLine(check)).filter(Boolean) : [];
    return { admit: answer.admit, reason: answer.reason, detail: checks.join('; '), answer };
  } catch (error) {
    return unreadable(`admission read failed: ${oneLine(error?.message ?? error, 'unknown')}`);
  }
}

/** The shadow's one line: what `on` would have decided for this sibling green. */
export function admissionShadowLine(project, result) {
  const verdict = result?.admit === true ? 'admit' : 'refuse';
  const reason = result?.reason || UNREADABLE;
  const detail = result?.detail ? ` (${oneLine(result.detail)})` : '';
  return `[gate] ${project} admit (shadow): ${verdict} ${reason}${detail}`;
}
