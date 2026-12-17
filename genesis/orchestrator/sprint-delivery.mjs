// Device-local observation only. Signed draw quantities belong to epr flow stations --sprint.
import { execFileSync } from 'node:child_process';
import { readFileSync, readdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { mainCheckout } from './gate-impact.mjs';
import { readRun } from './gate-live.mjs';

const root = resolve(import.meta.dirname, '../..');

function berth(...args) {
  const decode = stdout => JSON.parse(stdout);
  try {
    return decode(execFileSync(join(root, 'genesis/agentic/bin/berth'), [...args, '--json'],
      { cwd: root, timeout: 5500, encoding: 'utf8', stdio: 'pipe' }));
  } catch (error) {
    // room exits 3 with a structured refusal, which is still a capacity answer.
    if (error.status === 3 && args[0] === 'room') {
      try { return decode(error.stdout); } catch { /* unavailable */ }
    }
    return null;
  }
}

export function devices(status, room) {
  const local = { device: status?.device, exchange: 'local', cargo: room?.verdict ?? 'unknown',
    seats: room?.seats ?? null, builds: room?.builds?.length ?? null, reason: room?.reason };
  return [local, ...(status?.devices ?? []).map(({ device, silent, headAgeS }) => ({
    device, headAgeS, exchange: silent === true ? 'silent' : silent === false ? 'exchanging' : 'unknown',
    // A head exchange carries no capacity guarantee. Never lend this device's seats to a peer.
    cargo: 'unknown',
  }))];
}

export function gates(runs) {
  const running = [];
  const reused = [];
  const executions = [];
  for (const { events, outcome } of runs) {
    const open = events.find(e => e.kind === 'run-open');
    if (!open) continue;
    const active = new Set();
    const afterFailure = new Set();
    let red = false;
    for (const e of events) {
      if (e.kind === 'gate-start') {
        active.add(e.project);
        if (red) afterFailure.add(e.project);
      }
      if (e.kind === 'failure') red = true;
      if (e.kind === 'gate-verdict' && Number.isInteger(e.verdict?.exit)) {
        if (e.verdict.exit !== 0) red = true;
        if (!e.verdict.reused && !e.verdict.deferred && Number.isFinite(e.verdict.seconds) && e.verdict.seconds >= 0) {
          executions.push({ project: e.project, commit: open.candidate?.sha, run: open.run,
            seconds: e.verdict.seconds, reason: e.verdict.reuseReason ?? null, exit: e.verdict.exit,
            afterFailure: afterFailure.has(e.project), failureClass: e.verdict.failure_class ?? null });
        }
      }
      if (['gate-verdict', 'gate-stopped', 'not-run'].includes(e.kind)) active.delete(e.project);
      if (e.kind === 'gate-verdict' && e.verdict?.reused === true && e.verdict.exit === 0) {
        reused.push({ project: e.project, at: e.at, run: open.run });
      }
    }
    if (outcome === 'running') {
      for (const project of active) running.push({ project, owner: open.session, run: open.run });
    }
  }
  return { runs: runs.length, running, reused, executions: executions.reverse() };
}

export function settlements(log) {
  return log.split('\n').flatMap(line => {
    const match = /^(\S+) settle ([a-f0-9]{40,64}) landed dev=([a-f0-9]+) tool=(\S+) .*released=ok$/.exec(line);
    if (!match || !match[2].startsWith(match[3])) return [];
    return [{ at: match[1], commit: match[2], tool: match[4] }];
  }).slice(-3);
}

// A captured push log is optional and never used as evidence of a draw.
export function shadow(log) {
  const result = { selections: [], styleMatched: 0, styleDiffered: 0, stableSources: [] };
  for (const line of log.split('\n')) {
    const selection = /^\[gate\] recipe-select \(shadow\): .*; today (\d+), recipe-scoped (\d+);/.exec(line);
    if (selection) result.selections.push({ today: +selection[1], scoped: +selection[2] });
    const style = /^\[rust-style-shadow\] \S+: v1=\d+ prepared-v2=\d+ verdict=(match|different)$/.exec(line);
    if (style) result[style[1] === 'match' ? 'styleMatched' : 'styleDiffered']++;
    const inputs = /^\[gate\] (\S+) inputs \(shadow\): since \w+ the step fingerprints moved under all .* and are unchanged under sources$/.exec(line);
    if (inputs) result.stableSources.push(inputs[1]);
  }
  return result;
}

function observe(read) {
  try { return read(); } catch { return null; }
}

export function snapshot(log, includeMoorings = false) {
  const main = mainCheckout(root) ?? root;
  const status = berth('status');
  const dir = join(main, '.eprfs/status/gate-live/runs');
  const runs = observe(() => readdirSync(dir).filter(name => name.endsWith('.jsonl')).sort().slice(-20)
    .map(name => readRun(join(dir, name))));
  return {
    ...(includeMoorings ? { moorings: status?.moorings } : {}),
    devices: devices(status, berth('room', 'cargo')),
    unavailable: status?.unavailable ?? ['berth status'],
    gates: runs && gates(runs),
    landings: observe(() => settlements(readFileSync(join(main, '.git/landing/settle.log'), 'utf8'))),
    shadow: log ? shadow(readFileSync(log, 'utf8')) : null,
  };
}

export function render({ devices, gates, landings, shadow, unavailable }) {
  const display = values => values?.join(', ') || (values ? 'none' : 'unknown');
  const lines = [
    'Delivery · ' + display(devices.map(d =>
      (d.device?.slice(-10) ?? '?') + ' ' + d.exchange + ' · cargo ' + d.cargo +
      (d.seats != null ? ' (' + (d.builds ?? '?') + '/' + d.seats + ' busy)' : ''))),
    'Running · ' + display(gates?.running.map(g => g.project + ' by ' + (g.owner ?? '?'))),
    'Reuse · ' + (gates ? gates.reused.length + ' in ' + gates.runs + ' recent local runs' : 'unknown'),
    'Settled · ' + display(landings?.map(l => l.commit.slice(0, 10) + ' ' + l.at)),
  ];
  if (unavailable.length) lines.push('Unavailable · ' + unavailable.map(item => typeof item === 'string' ? item : item.source + ' (' + item.reason + ')').join(', '));
  if (shadow) lines.push('Shadow only · selection ' +
    display(shadow.selections.map(s => s.today + ' → ' + s.scoped)) +
    ' · Rust style matched ' + shadow.styleMatched + ', differed ' + shadow.styleDiffered +
    ' · stable source fingerprints ' + display(shadow.stableSources));
  return lines.join('\n');
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const log = process.argv.indexOf('--shadow-log');
  const report = snapshot(log < 0 ? null : process.argv[log + 1]);
  console.log(process.argv.includes('--json') ? JSON.stringify(report) : render(report));
}
