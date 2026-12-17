#!/usr/bin/env node
import { execFile } from 'node:child_process';
import { parseArgs, promisify } from 'node:util';
import { setTimeout as sleep } from 'node:timers/promises';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { snapshot, render } from './sprint-delivery.mjs';
import { opportunities } from './sprint-opportunities.mjs';
import { predict, fresh, completePrediction } from './sprint-forecast.mjs';
import { collaboration } from './sprint-alerts.mjs';
import { invokingThread, notify, wait } from './sprint-wait.mjs';

const root = resolve(import.meta.dirname, '../..');
const epr = process.env.EPR_BIN || 'epr';
const run = promisify(execFile);
const usage = `sprint [status|alerts|opportunities|forecast|watch] [--json]
sprint wait jenkins JOB [NUMBER|latest|next]
sprint wait inbox
sprint wait stations
sprint wait forecast
Wait options: --timeout SECONDS (default 14400), --notify codex, --json
Use a background command in Claude. Codex notifications target only CODEX_THREAD_ID.
Each wait exits on one result. Exit 124 means timeout. A Jenkins failure is a result.
Use EPR_BIN=/absolute/path/to/epr for station reads during the upgrade.`;

async function readStations(signal, json) {
  const args = ['flow', 'stations', '--sprint', '--root', root];
  if (json) args.push('--json');
  const { stdout } = await run(epr, args, { cwd: root, signal, timeout: 60000, killSignal: 'SIGKILL',
    maxBuffer: 32 * 1024 * 1024 });
  if (!json) return stdout.trimEnd();
  const data = JSON.parse(stdout);
  if (data.version !== 'station-sprint@1' || !Array.isArray(data.stations) ||
      !Array.isArray(data.verificationRequests)) throw new Error('Unsupported sprint projection');
  return data;
}

async function observe(signal, previous, mode) {
  let sprint;
  try { sprint = await readStations(signal, true); }
  catch (error) {
    signal.throwIfAborted();
    if (mode !== 'forecast') throw error;
    const delivery = snapshot(undefined, true);
    return { delivery, builds: { items: [] }, unavailable: ['station ledger (check EPR_BIN)', 'peer intents'] };
  }
  const delivery = snapshot(undefined, mode.includes('forecast'));
  const previousPending = new Set(previous?.builds.items.filter(item => !item.historical).map(item => item.id));
  const builds = await opportunities({ sprint, delivery, root, epr, signal, previousPending });
  signal.throwIfAborted();
  const unavailable = [...delivery.unavailable.map(row => row.source ?? row), ...builds.unavailable];
  return { sprint, builds, unavailable, delivery };
}

function show(event, json) {
  if (json) return console.log(JSON.stringify(event));
  if (event.delivery) console.log(render(event.delivery));
  if (event.summary) console.log(event.summary);
  if (event.notice) console.log(event.notice.replace(/[\x00-\x09\x0b-\x1f\x7f-\x9f]/g, ' '));
  if (event.items?.length === 0 && !event.unavailable?.length) console.log('No current alerts');
  for (const item of event.items ?? []) {
    console.log('[' + item.kind + '] ' + item.summary.replace(/[\x00-\x1f\x7f-\x9f]/g, ' '));
  }
  if (event.unavailable?.length) console.log('Unavailable · ' + event.unavailable.join(', '));
}

// A wait ignores the initial backlog. Keep the last complete snapshot through a failed read.
export async function monitor(mode, signal, emit, read = observe, pause = sleep, project = predict) {
  let previous;
  let lastComplete;
  let warning = '';
  for (;;) {
    signal.throwIfAborted();
    const started = Date.now();
    let view;
    try { view = await read(signal, previous, mode); }
    catch {
      signal.throwIfAborted();
      if (!previous) throw new Error('Station read failed. Check EPR_BIN and the device ledger.');
    }
    const unavailable = view?.unavailable ?? ['station ledger'];
    let next = unavailable.join(', ');
    // Keep known requests through a partial read. An unrelated missing source (for
    // example a historical verdict lookup) must never suppress a fresh request.
    if (view && previous && unavailable.length) {
      const old = new Map(previous.builds.items.filter(b => !b.historical).map(b => [b.id, b]));
      const uncertain = unavailable.some(name => ['peer intents', 'local commit availability'].includes(name));
      const rows = view.builds.items.map(row => {
        const prior = old.get(row.id);
        old.delete(row.id);
        return uncertain && prior && row.kind === 'blocked' ? prior : row;
      });
      view.builds = { ...view.builds, items: [...rows, ...old.values()] };
    }
    if (view && mode.includes('forecast')) {
      view.forecast = project(root, view);
      if (mode === 'forecast') return view.forecast;
      next = view.forecast.unavailable.join(', ');
      if (previous) {
        const added = fresh(previous.forecast, view.forecast, lastComplete ?? null);
        if (added.length) return { kind: 'forecast', items: added, unavailable: view.forecast.unavailable };
      }
      if (completePrediction(view.forecast)) lastComplete = view.forecast;
    }
    const { items, changes } = view ? collaboration(view.sprint, view.builds, previous) : { items: [], changes: [] };
    if (mode === 'alerts' || mode === 'opportunities') {
      return { kind: mode, items: mode === 'alerts' ? items : view.builds.items, unavailable };
    }
    const deliveryChanged = view?.delivery && (!previous || render(previous.delivery) !== render(view.delivery));
    if (mode === 'watch' && (!previous || changes.length || next !== warning || deliveryChanged)) {
      emit({ kind: 'stations', items: previous ? changes : items, unavailable,
        delivery: deliveryChanged ? view.delivery : undefined,
        summary: next ? 'Partial visibility' : warning ? 'Visibility restored' : previous ? 'Changes' : 'Current alerts' });
    }
    if (mode.startsWith('wait') && next !== warning) console.error(next ? 'Partial visibility · ' + next : 'Visibility restored');
    if (mode === 'wait' && changes.length) return { kind: 'stations', items: changes, unavailable };
    if (view) previous = view;
    warning = next;
    await pause(Math.max(1000, 30000 - (Date.now() - started)), undefined, { signal });
  }
}

async function main() {
  const { positionals: [mode = 'status', ...args], values } = parseArgs({
    allowPositionals: true, options: { json: { type: 'boolean' }, help: { type: 'boolean' },
      timeout: { type: 'string' }, notify: { type: 'string' } },
  });
  if (values.help) return console.log(usage);
  if (mode !== 'wait' && (args.length || values.timeout !== undefined || values.notify !== undefined)) throw new Error(usage);
  const emit = event => show(event, values.json);
  if (mode === 'status') {
    if (!values.json) console.log(render(snapshot()));
    try {
      const data = await readStations(undefined, values.json);
      return console.log(values.json ? JSON.stringify(data) : data);
    } catch { throw new Error('Station read unavailable. Select a sprint-capable EPR_BIN.'); }
  }
  if (['alerts', 'opportunities', 'forecast', 'watch'].includes(mode)) {
    const event = await monitor(mode, new AbortController().signal, emit);
    return emit(event);
  }
  if (mode !== 'wait' || (values.notify !== undefined && values.notify !== 'codex')) throw new Error(usage);
  const thread = values.notify && invokingThread(process.env);
  const seconds = Number(values.timeout ?? 14400);
  if (!Number.isInteger(seconds) || seconds < 1 || seconds > 86400) throw new Error('Timeout must be 1–86400 seconds');
  const controller = new AbortController();
  const cancel = () => controller.abort();
  process.once('SIGTERM', cancel);
  process.once('SIGINT', cancel);
  const timeout = setTimeout(() => controller.abort(new Error('timeout')), seconds * 1000);
  const signal = controller.signal;
  try {
    const event = await wait(args, { root, epr, signal }, source => monitor(source === 'forecast' ? 'wait-forecast' : 'wait', signal, emit));
    signal.throwIfAborted();
    clearTimeout(timeout);
    emit(event);
    if (thread) {
      try { console.error('Codex · ' + await notify(thread, event)); }
      catch { throw new Error('Codex queue delivery unconfirmed. Inspect the result above before retrying.'); }
    }
  } catch (error) {
    if (!signal.aborted) throw error;
    process.exitCode = signal.reason.message === 'timeout' ? 124 : 130;
    console.error(process.exitCode === 124 ? 'Wait timed out' : 'Wait cancelled');
  } finally {
    clearTimeout(timeout);
    process.off('SIGTERM', cancel);
    process.off('SIGINT', cancel);
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) main().catch(error => {
  console.error(error.cmd ? 'Sprint subprocess failed. Check the native session and tool availability.' : error.message);
  process.exitCode = 1;
});
