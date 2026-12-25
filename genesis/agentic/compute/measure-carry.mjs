#!/usr/bin/env node
// `just measure <feature>` for a feature in carried-features.json, when no `--on` is given.
//
// It asks this person's other devices to run the feature, and runs it here when none does. It takes
// no berth lease and needs no household. The four outcomes, one line each, a second line for the first:
//
//   carried: <device> under grant <cid>   a sibling ran it, and its result passed the checks below
//     view: <digest>                      the view it was confined to, as the carrier's signed result names it:
//                                         the repository's inputs, not the carrier's /usr and /etc
//   NotCarried: <reason>                  nobody claimed it and nobody declined it
//   Declined: <device> <reason>           a sibling answered no
//   Unfinished: <device> (<reason>)       a sibling claimed it and gave no result that counts
//
// After the last three the feature runs here, and the exit code is that run's own. Only a carried
// green is taken instead. A sibling's red is told and then run again here: a red has no signed grant.
// An older result for the same inputs is shown with its age and never decides anything.
//
// What is checked before a green counts. The native reader (`epr peer verdicts`) verifies the
// signature on the result and that the signed grant and claim are the ones its row names; they must
// also be the ones of the claim on this request. `epr flow carry admit-verdict` then needs the
// carrier's own record of the run, judges the grant's coverage, window, revocation and voids as of
// that run, and gate-grant.mjs compares the execution root with this repository's own history. The grant
// itself is audited in full only on a device that holds its Commitment. On any other device its terms
// are read from the carrier's own signed channel, so they are that device's statement. So is the
// number of scenarios: the reader needs it above zero, and the carrier's launcher needs it exact.
//
// Who is "present": a sibling whose head was folded within the freshness bound and which holds a
// live grant, as runner, for this project and ref. Both are records that sibling publishes. They do
// not prove that its watcher is running, because no device publishes that; the wait is therefore
// bounded by MEASURE_WAIT_S (default 900).
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { deviceEpr } from '../../orchestrator/device-epr.mjs';
import { deviceRoot, dirtyPaths, siblingVerdicts } from '../../orchestrator/gate-evidence.mjs';
import { grantAdmission } from '../../orchestrator/gate-grant.mjs';
import { channelFreshness, postMeasureMiss, registryLookup, withdrawMeasureMiss } from '../../orchestrator/handover-record.mjs';
import { loadGateRegistry } from '../../orchestrator/pipeline-registry.mjs';

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, '../../..');
const POLL_MS = 3000;
// The grant check can still be waiting for a record that has not crossed; these answers are final.
const FINAL_REFUSALS = new Set(['outside-window', 'voided', 'grant-not-verified', 'target-refused', 'candidate-machinery',
  'carrier-exit-nonzero', 'carrier-stopped', 'carrier-not-published', 'exec-root-unverified']);

export const carriedFeatures = (file = join(HERE, 'carried-features.json')) => JSON.parse(readFileSync(file, 'utf8'));

export function waitSeconds(env) {
  const text = env.MEASURE_WAIT_S ?? '900';
  if (!/^\d{1,5}$/.test(text)) throw new Error(`MEASURE_WAIT_S must be whole seconds, got '${text}'`);
  return Number(text);
}

const oneLine = value => String(value?.message ?? value).split('\n')[0];

/**
 * Why `epr peer intents --json` does not offer this request to siblings: a cause, '' when the
 * records only say that it is not open, null when it is open or the answer is no reading of them.
 */
export function closedCause(text, miss) {
  let view;
  try { view = JSON.parse(text); } catch { return null; }
  if (view?.error || !Array.isArray(view?.misses) || !Array.isArray(view.settledMisses)) return null;
  if (view.misses.some(row => row.event === miss.event)) return null;
  const by = view.settledMisses.find(row => row.miss?.event === miss.event)?.by;
  return { landing: 'its commit is already on dev or main', waitUntil: 'its wait is over' }[by] ?? '';
}

/** The landing events admitted siblings published, each with its device and its named fields. */
export function siblingEvents(text, admitted) {
  const events = [];
  for (const line of text.split('\n')) {
    if (!line.includes('"measure:dev-landing@1"') || !line.includes('"via:')) continue;
    if (!line.includes('"reason:carry"') && !line.includes('"reason:grant"')) continue;
    let slots;
    try { slots = JSON.parse(line).record.classifiedAs; } catch { continue; } // the last line may be half written
    const all = prefix => slots.filter(slot => slot.startsWith(prefix)).map(slot => slot.slice(prefix.length));
    const [device, extra] = all('via:');
    if (extra || !admitted.has(device)) continue;
    events.push({ device, kind: all('reason:')[0], all: name => all(`env:${name}=`), one: name => all(`env:${name}=`)[0] });
  }
  return events;
}

const covers = (pattern, name) => pattern === name || (pattern.endsWith('/*') && name.startsWith(pattern.slice(0, -1)));

/** The fresh siblings that hold a live grant, as runner, for `project` on `ref`. */
export function presentCarriers(events, { fresh, project, ref, now }) {
  const grants = events.filter(event => event.kind === 'grant');
  const ended = new Set(grants.filter(event => event.all('revoked_at').length || event.all('void').length)
    .flatMap(event => [...event.all('grant'), ...event.all('void')]));
  const name = ref.replace(/^refs\/heads\//, '');
  return [...new Set(grants.filter(event => fresh.has(event.device)
    && event.one('runner') === event.device
    && !ended.has(event.one('grant'))
    && event.all('project').includes(project)
    && event.all('ref').some(pattern => covers(pattern, name))
    && Date.parse(event.one('valid_from')) <= now && now < Date.parse(event.one('valid_until')))
    .map(event => event.device))];
}

/**
 * The claims and declines on one request, in the order they were folded. The request's change joins
 * them: a sibling's `miss` is the id of its folded copy, never the id posted here, while each ask has
 * its own change and a claim carries it unaltered. `ended` marks a claim its own device declined or
 * released since; a release names the claim it ends.
 */
export function answersTo(events, miss) {
  if (!miss.change) throw new Error('the request names no change');
  const at = event => Number(event.one('at')) * 1000;
  const carries = events.filter(event => event.kind === 'carry'
    && event.one('project') === miss.project && event.one('closure') === miss.closure);
  // A release carries the change too. It ends a claim and is never an answer itself.
  const answers = carries.filter(event => event.one('release') !== '1' && event.one('change') === miss.change);
  const ends = (end, claim) => end.device === claim.device && at(end) >= at(claim)
    && (end.one('release') === '1' ? end.one('commitment') === claim.one('commitment') : Boolean(end.one('declined')));
  const enders = [...answers, ...carries.filter(event => event.one('release') === '1')];
  return answers.map(event => ({ device: event.device, carry: event.one('commitment'), grant: event.one('grant'),
    declined: event.one('declined'), until: Number(event.one('valid_until')) * 1000, at: at(event),
    ended: enders.some(end => end !== event && ends(end, event)) }));
}

/**
 * What one verdict row says about one claim on this run's miss.
 * `{ carried }`, `{ refused, final, red }`, or null when the row is about something else.
 */
export function judgeRow(row, claim, miss, admit) {
  if (row.device !== claim.device || row.project !== miss.project || row.closure !== miss.closure || row.commit !== miss.commit) return null;
  const signed = row.underGrant;
  if (signed) {
    // An earlier carry of the same commit names another claim.
    if (signed.carry !== claim.carry || row.success !== true) return null;
    if (signed.grant !== claim.grant || !signed.signer) return { refused: 'its signed grant is not the one it claimed under', final: true };
    const answer = admit(row, claim.carry);
    if (answer.admit === true && answer.reason === 'exec-root' && answer.answer?.grant === claim.grant) return { carried: claim };
    const why = answer.admit === true ? `admitted as ${answer.reason}, not under the grant` : answer.reason;
    return { refused: `the grant check answered ${why}${answer.detail ? `: ${oneLine(answer.detail)}` : ''}`, final: answer.admit === true || FINAL_REFUSALS.has(answer.reason) };
  }
  // No signed grant, so only the time ties the row to this claim. Such a row never counts as a green.
  // A red with no usable time (a red that kept an earlier green has none) is taken as this claim's:
  // if it was an older one, the cost is one run here.
  const timeless = !Number.isFinite(Date.parse(row.observedAt));
  if (row.success !== true && timeless) return { refused: 'it reported a red', final: true, red: true };
  if (!(Date.parse(row.observedAt) >= Math.floor(claim.at / 1000) * 1000)) return null;
  if (row.success !== true) return { refused: 'it reported a red', final: true, red: true };
  return { refused: `its green has no verified grant signature${row.underGrantRefused ? `: ${oneLine(row.underGrantRefused)}` : ''}`, final: true };
}

/**
 * One reading of the records: an outcome, or null to keep waiting. `present` is who could answer.
 * All claims on the request are judged before any decides, so the order of the records does not
 * matter: a red from any of them comes first, then an admitted green. A claim with a final refusal
 * is over, and the wait goes on while another claim can still deliver.
 * `last` keeps, by claim, the reason of a refusal that may still change.
 */
export function readOutcome({ events, rows, miss, present, now, admit, last }) {
  const answers = answersTo(events, miss);
  const claims = answers.filter(answer => !answer.declined);
  const judged = claims.flatMap(claim => rows.map(row => ({ claim, view: row.underGrant?.view, ...judgeRow(row, claim, miss, admit) })));
  const unfinished = ({ claim, refused }) => ({ kind: 'unfinished', device: claim.device, reason: refused });
  const red = judged.find(each => each.red);
  if (red) return unfinished(red);
  const carried = judged.find(each => each.carried);
  if (carried) return { kind: 'carried', device: carried.claim.device, grant: carried.claim.grant, view: carried.view };
  const final = judged.filter(each => each.final);
  for (const { claim, refused } of judged) if (refused) last[claim.carry] = refused;
  const over = now >= miss.waitUntil * 1000;
  const held = claims.filter(claim => !claim.ended && !final.some(each => each.claim === claim));
  if (!over && held.some(claim => now < claim.until)) return null;
  if (final.length) return unfinished(final[0]);
  if (held.length) {
    const claim = held.findLast(each => last[each.carry]) ?? held.at(-1);
    return unfinished({ claim, refused: last[claim.carry] ?? 'it claimed the run and returned no result in time' });
  }
  const declines = answers.filter(answer => answer.declined);
  // Given back with no decline: that device, or another, may still claim it inside the wait.
  const givenBack = claims.filter(claim => !declines.some(answer => answer.device === claim.device));
  if (over && givenBack.length) return { kind: 'unfinished', device: givenBack.at(-1).device, reason: 'it gave the run back' };
  if (declines.length && (over || present.every(device => declines.some(answer => answer.device === device)))) {
    return { kind: 'declined', device: declines.at(-1).device, reason: declines.at(-1).declined };
  }
  if (over) return { kind: 'not-carried', reason: `${present.join(', ')} could carry it and did not claim it in time` };
  return null;
}

export function outcomeLine(outcome) {
  switch (outcome.kind) {
    case 'carried': return `carried: ${outcome.device} under grant ${outcome.grant}`;
    case 'declined': return `Declined: ${outcome.device} ${outcome.reason}`;
    case 'unfinished': return `Unfinished: ${outcome.device} (${outcome.reason})`;
    default: return `NotCarried: ${outcome.reason}`;
  }
}

export function olderLine(row, now) {
  const at = Date.parse(row.observedAt ?? row.at);
  const age = Number.isFinite(at) ? `${Math.max(0, Math.round((now - at) / 60000))} min old` : 'of unknown age';
  return `older result, not used: ${row.success ? 'green' : 'red'}, ${age}, commit ${String(row.commit).slice(0, 12)}, `
    + `device ${row.device}, grant ${row.underGrant?.grant ?? 'none'}`;
}

/** The commit's `self/*` ref on the forge, or the reason there is none to ask about. */
function target(root, project, spawn) {
  const git = args => {
    const r = spawn('git', args, { cwd: root, encoding: 'utf8', timeout: 30_000 });
    if (r.status !== 0) throw new Error(`git ${args[0]} failed`);
    return r.stdout;
  };
  const commit = git(['rev-parse', '--verify', 'HEAD^{commit}']).trim();
  const dirty = dirtyPaths(project, { root, spawn, commit, reads: { scope: 'paths', oids: [] } });
  if (!dirty) return { why: 'the working tree could not be read' };
  if (dirty.length) return { why: `uncommitted changes under its inputs (${dirty[0]})` };
  const ref = git(['ls-remote', 'origin', 'refs/heads/self/*']).split('\n').map(line => line.split('\t'))
    .find(([oid]) => oid === commit)?.[1];
  return ref ? { commit, ref } : { commit, why: `commit ${commit.slice(0, 12)} is on no self/* branch of origin` };
}

/** The real reads and writes. Tests give their own. */
export function liveIo({ root = ROOT, env = process.env, spawn = spawnSync } = {}) {
  let epr;
  let store;
  const device = () => { epr ??= deviceEpr({ env }); store ??= deviceRoot(root, spawn); return { root, epr, store, spawn }; };
  return {
    now: Date.now,
    sleep,
    target: name => target(root, loadGateRegistry(root).get(name), spawn),
    closure: (project, commit) => registryLookup({ root, env, spawn })(project, commit),
    post: ask => postMeasureMiss({ ...device(), ...ask }),
    withdraw: (intent, why) => withdrawMeasureMiss({ ...device(), intent, why }),
    siblings: () => {
      const { epr: bin, store: at } = device();
      const r = spawn(bin, ['peer', 'status', '--root', at, '--json'], { cwd: at, encoding: 'utf8', timeout: 20_000, maxBuffer: 16 << 20 });
      if (r.status !== 0) throw new Error('epr peer status could not be read');
      const status = JSON.parse(r.stdout);
      const bound = channelFreshness(status, at);
      return { admitted: new Set(status.devices.map(row => row.device)),
        fresh: new Set(status.devices.filter(row => Number.isFinite(row.ageS) && row.ageS <= bound).map(row => row.device)) };
    },
    // The native fold decides whether a request is offered to siblings.
    closed: miss => {
      const { epr: bin, store: at } = device();
      const r = spawn(bin, ['peer', 'intents', '--root', at, '--json'], { cwd: at, encoding: 'utf8', timeout: 20_000, maxBuffer: 64 << 20 });
      return closedCause(r.stdout, miss);
    },
    ledger: () => readFileSync(join(device().store, '.eprfs/status/flows.jsonl'), 'utf8'),
    verdicts: (project, closure) => siblingVerdicts({ name: project }, closure, { root, env, spawn }).candidates,
    admit: (row, carry) => grantAdmission({
      root, project: row.project, closure: row.closure, commit: row.commit, device: row.device, carry, env, spawn }),
    // `commit` null: the working tree is measured as it is. Nothing is recorded either way.
    runHere: (project, commit) => {
      const child = { ...env };
      for (const name of ['GATE_RUN_KIND', 'GATE_CORPUS_RESULT', 'GATE_TS_COMMIT']) delete child[name];
      if (commit) child.GATE_TS_COMMIT = commit;
      const r = spawn(process.execPath, [join(root, 'genesis/orchestrator/gate-typescript.mjs'), project], { cwd: root, env: child, stdio: 'inherit' });
      return r.status ?? 1;
    },
  };
}

/** Ask, wait inside the bound, and return the outcome with the commit that a run here should use. */
async function ask({ project, seconds, waitS, io, say, own }) {
  const found = io.target(project);
  const notPosted = why => ({ kind: 'not-carried', reason: `the request could not be posted: ${why}` });
  if (found.why) return { commit: found.commit ?? null, outcome: notPosted(found.why) };
  const { commit, ref } = found;
  own.commit = commit;
  const { closure, error } = io.closure(project, commit);
  if (!closure) return { commit, outcome: notPosted(error || 'no closure key') };
  const older = io.verdicts(project, closure);
  for (const row of older) say(olderLine(row, io.now()));
  const posted = io.post({ commit, ref, project, closure, seconds, waitS });
  own.intent = posted.intent;
  const miss = { ...posted, project, closure, commit };
  say(`asked: miss ${miss.event}, commit ${commit.slice(0, 12)}, ${ref}, closure ${closure}`);

  const { admitted, fresh } = io.siblings();
  const closed = io.closed(miss);
  if (closed !== null) {
    return { commit, outcome: { kind: 'not-carried', reason: `the request is not open to siblings${closed && `: ${closed}`}` } };
  }
  const read = () => siblingEvents(io.ledger(), admitted);
  const present = presentCarriers(read(), { fresh, project, ref, now: io.now() });
  if (!present.length) {
    return { commit, outcome: { kind: 'not-carried', reason: `no fresh sibling holds a live grant for ${project} (${fresh.size} of ${admitted.size} siblings fresh)` } };
  }
  say(`waiting at most ${waitS} s for ${present.join(', ')}`);
  const last = {};
  for (;;) {
    const outcome = readOutcome({ events: read(), rows: io.verdicts(project, closure), miss, present, now: io.now(), admit: io.admit, last });
    if (outcome) return { commit, outcome };
    await io.sleep(Math.max(1, Math.min(POLL_MS, miss.waitUntil * 1000 - io.now())));
  }
}

export async function measure(feature, { env = process.env, io = liveIo({ env }), features = carriedFeatures(),
  out = line => process.stdout.write(`measure: ${line}\n`), own = {} } = {}) {
  const row = features[feature];
  if (!row) throw new Error(`no carried feature ${feature}`);
  const waitS = waitSeconds(env);
  if (env.MEASURE_DRY_RUN === '1') {
    out(`[dry-run] would ask siblings to carry ${row.project} (wait at most ${waitS} s), else run it here`);
    return 0;
  }
  let result;
  try {
    result = await ask({ ...row, waitS, io, say: out, own });
  } catch (error) {
    // HEAD may have moved while this waited: the run here is of the commit that was asked about.
    result = { commit: own.commit ?? null, outcome: { kind: 'not-carried', reason: `asking failed: ${oneLine(error)}` } };
    if (!own.commit) try { result.commit = io.target(row.project).commit ?? null; } catch { /* the working tree is measured */ }
  }
  if (own.intent) {
    try { io.withdraw(own.intent, 'the measurement is over'); } catch (error) { out(`the request was not withdrawn: ${oneLine(error)}`); }
    own.intent = null;
  }
  // A Ctrl-C that arrived during a synchronous read is handled only when the event loop polls: end
  // there, do not run. A timer can fire before the first poll; the second immediate always follows one.
  for (let turn = 0; turn < 2; turn += 1) await new Promise(done => setImmediate(done));
  out(outcomeLine(result.outcome));
  if (result.outcome.kind === 'carried') {
    out(`view: ${result.outcome.view ?? "not shown (the record names none, or this device's epr is older)"}`);
    return 0;
  }
  out(`running ${row.project} here${result.commit ? ` at ${result.commit.slice(0, 12)}` : ' on the working tree'}`);
  return io.runHere(row.project, result.commit);
}

/** Ctrl-C, a kill or a closed terminal withdraws the open request, so no sibling starts it later. */
export function endOnSignal(io, own) {
  for (const signal of ['SIGINT', 'SIGTERM', 'SIGHUP']) {
    process.once(signal, () => {
      try { if (own.intent) io.withdraw(own.intent, 'the measurement was interrupted'); } catch { /* the miss ends at its own waitUntil */ }
      process.exit(130);
    });
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [first, second] = process.argv.slice(2);
  if (first === '--mapped') {
    process.exitCode = Object.hasOwn(carriedFeatures(), second ?? '') ? 0 : 1;
  } else {
    const io = liveIo();
    const own = {};
    endOnSignal(io, own);
    measure(first, { io, own }).then(code => { process.exitCode = code; }, error => {
      process.stderr.write(`measure: ${oneLine(error)}\n`);
      process.exitCode = 2;
    });
  }
}
