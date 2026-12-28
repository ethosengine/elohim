#!/usr/bin/env node
// One local gate path for humans and pre-push. Detection and execution both
// come from build-manifest.json; no project-name command switch lives here.

import { appendFileSync, closeSync, fstatSync, lstatSync, mkdirSync, mkdtempSync, openSync, readFileSync, realpathSync, rmSync, statSync, writeFileSync, writeSync, constants as fsConstants } from 'fs';
import { tmpdir } from 'os';
import { spawn as spawnProcess, spawnSync } from 'child_process';
import { createHash, randomBytes } from 'crypto';
import { resolve, dirname, basename, join, relative } from 'path';
import { fileURLToPath } from 'url';
import { loadManifests } from './manifest-utils.mjs';
import { askHousehold, HOUSEHOLD_LOST, householdOf, householdProblem, MISSING } from './household.mjs';
import { loadGateRegistry, MEASURE_PROJECTS } from './pipeline-registry.mjs';
import { ciGlobMatch, projectsFromStale, staleSteps, walkGraph } from './graph-walker.mjs';
import {
  LEGACY_ALL, SOURCES, anyProcessFileTouched, endShadow, inShadowBudget, oracleFilesFor, processFileTouched, resolveGateInputs,
  selectionShadowLine,
} from './gate-inputs.mjs';
import { filterChanged } from './ci-ignore.mjs';
import { COST_FIELDS, classifyFailure, recordCycle, subjectFor } from './gate-cycle.mjs';
import { CI_BRANCH_PATTERN, costOf, deferDecision, formatExpectation, readCycleUnion } from './gate-cost.mjs';
import {
  ageOf, answeredReds, attestedOutputParses, buildRefBinOf, changedDuringRun, computedBinding, nativeClosureMoved, ownDerivation, deviceRoot, dirtyPaths, emitGateUse, emitGateVerdict, findEvidence, gateEvidence, gateKeyMaterial, gateKeyMaterials, heldDerivation, isHabitAtom, isSiblingGovernancePath, patternDigest, recordEvidence, resolveBin, reusableHit, typedCandidate,
  governanceChangeAt, governanceRanges, rewrittenHistory, selfAgentId, siblingAnswerRefusal, siblingGovernanceChange, siblingVerdicts, stepFingerprints,
  deviceEprRow,
} from './gate-evidence.mjs';
import { britAffected, resolveBritBin } from './gate-oracle.mjs';
import { landerWait } from './gate-carry-claim.mjs';
import {
  UNREADABLE, carryAdmitMode, enforcesOwn, enforcesSibling, grantAdmission, refusalReason, shadowAdmission,
  shadowsOwn, shadowsSibling,
} from './gate-grant.mjs';
import { deviceEpr } from './device-epr.mjs';
import { recipeKeyShadow, gateMachineryInventoryAt, withPrivateRecipeState } from './gate-recipe-key.mjs';
import { recipeSelectMode, recipeSelectProjects, withPrivateSelectBudget } from './gate-recipe-select.mjs';
import { enrichmentsIn, gradeLine, gradeMode, gradeOf, gradeStep, rawModes } from './gate-grade.mjs';
import { narrowLine, narrowMode, narrowProject, narrowReading } from './gate-read-narrow.mjs';
import {
  fenceScopeLine, fenceScopeMode, pushFenceReading, fenceScopeStep, signedBuildBinding, signedBuildRefusal, unobservedFence, cutAsBudget, withoutPaths, pushedBranch,
} from './gate-fence-scope.mjs';
import { installedRelease, readFenceAnswer, readFenceFile, readRegular } from './gate-fence-answer.mjs';
import {
  appendPushRecord, basisClock, conflictsMode, oldDevices, parsePushRecord, peerView, POOL_POLICY, PUSH_RECORD_ENV, reuseBasis, rosterDigest,
} from './gate-push-record.mjs';
import { landingDir, newsLines, readState, startLateNews } from './gate-late-news.mjs';
import { conflictGuard, conflictLogReader, writeMark, writesWithin } from './gate-conflicts.mjs';
import { sponsoredReceipt, jenkinsLine, jenkinsShadowMode } from './gate-jenkins-shadow.mjs';
import { readCommitNote } from './scripts/brit-attest.mjs';
import { CLAIMED_EXIT_CODE, runAttested, scrubbedGitEnv, withoutFenceHandover } from './gate-attest.mjs';
import { affectedPackages, loadMetadata, metadataToolchain } from './cargo-affected.mjs';
import { declaredReadSelection, DEVICE_EPR_MARKER, isReadPattern, SUITE_READ_LISTS, readCovers, readSet } from './gate-input-audit.mjs';
import { DEVICE_EPR_READS_ENV, storeOf } from './device-epr.mjs';
import { crateAttestations, crateKeys, EPRFS_RECIPE_STEP_COVERAGE, recipeBinaries } from './crate-keys.mjs';
import { appendEvent, closeRun, formatHarvest, harvest, liveStopIds, openRun, outlook, resolveSession, selfOwner, stopRequested } from './gate-live.mjs';
import { checkMeasureView, emitLive, formatRow, oneHopDependents, onRedPolicy, runPreflight } from './gate-preflight.mjs';
import { RUSTUP_GUARD, pinMissing } from './gate-rustup-guard.mjs';
import { prepareTask, readTaskStatus, sourceViewMode, taskAnswer, taskEnabled } from './gate-task.mjs';
import { tsGates, tsInventory } from './gate-typescript.mjs';
import { SUITE_EXPECT_ENV, SUITE_RESULT_ENV, dirtyAfterRun, encodeExpectation, readResult, suiteDecision } from './suite-inventory.mjs';
import { ENVELOPE_LISTS, ENVELOPE_REFUSED_ENV, REFUSAL_PREFIX, TREE_ENV_MARKER, gateEnvelope } from './suite-env.mjs';
import { STYLE_ONCE_ENV, checkerDigest, preparedBatch, sealPreparation, intactPreparation, readStyleResult, styleComparisonKey, writeStyleResult } from './gate-rust-style-once.mjs';

// GATE_ROOT lets a fixture repository drive the CLI (the a2o pin-attestation story).
const ROOT = process.env.GATE_ROOT
  ? resolve(process.env.GATE_ROOT)
  : resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const invocationEnrichSamples = new Set();

/** A sampled re-execution may compute and run a closure, but may not publish gate evidence. */
export function gateRecordingEnabled(env = process.env) {
  return env.GATE_RECORD !== 'off';
}

/**
 * 'rakia' since 2026-09-23: the shadow run over the pin-moving commit 691b28cdf printed
 * `[gate] oracle-diff: +elohim-storage +elohim-app` — exactly the depth-one consumers of the
 * rakia and sophia pins — and over the full push range the two oracles agreed. The habit atom
 * records the line. GATE_ORACLE=shadow|path remain available.
 */
export function oracleMode(env = process.env) {
  const declared = (env.GATE_ORACLE || '').trim();
  return ['shadow', 'rakia', 'path'].includes(declared) ? declared : 'rakia';
}

function nameSet(projects) {
  return new Set(projects.map(p => p.name));
}

function shortDid(did) {
  const text = String(did || 'unknown');
  return text.length > 24 ? `${text.slice(0, 16)}…${text.slice(-4)}` : text;
}

function oracleDiffLine(pathProjects, oracleProjects) {
  const a = nameSet(pathProjects);
  const b = nameSet(oracleProjects);
  const plus = [...b].filter(n => !a.has(n));
  const minus = [...a].filter(n => !b.has(n));
  if (plus.length === 0 && minus.length === 0) return null;
  const parts = [...plus.map(n => `+${n}`), ...minus.map(n => `-${n}`)];
  return `[gate] oracle-diff: ${parts.join(' ')}`;
}

export function selectGateProjects(registry, target) {
  if (registry.has(target)) return [registry.get(target)];

  const normalized = target.replace(/^\.\//, '').replace(/\/$/, '');
  const matches = [...registry.values()]
    .filter(project => !project.measure) // a measurement runs only when it is named
    .filter(project => normalized === project.dir || normalized.startsWith(`${project.dir}/`))
    .sort((a, b) => b.dir.length - a.dir.length);
  if (matches.length === 0) throw new Error(`Unknown gate project or path: ${target}`);
  const longest = matches[0].dir.length;
  return matches.filter(project => project.dir.length === longest);
}

/**
 * A target a person names runs every gate project with the same dir, steps and inputs as it: the
 * orchestrator suite's two halves (E11), so `just gate orchestrator` runs the whole suite. Pre-push
 * selects each half by name. A carrier's claim names one project, and `--recipe` takes one too.
 */
export function withHalves(registry, projects, { env = process.env } = {}) {
  if (projects.length !== 1 || ['pre-push', 'carried'].includes(env.GATE_RUN_KIND)) return projects;
  const [one] = projects;
  const shape = p => JSON.stringify([p.dir, p.steps ?? null, p.inputs ?? null]);
  return [one, ...[...registry.values()].filter(p => p.name !== one.name && shape(p) === shape(one))];
}

/**
 * The gate projects a change set selects. The input class of every borrowed step comes from the
 * run's one policy (gate-inputs.mjs): `opts.inputs` pins a class (reuseSelector does), `opts.policy`
 * hands one in, and otherwise it is resolved here. In shadow, with a capable brit, one line says
 * which borrowed steps the legacy class selects and sources would not, asked only when a changed
 * path is some step's own buildProcess file and bounded by shadow's budget; it changes nothing
 * chosen (`announce: false` keeps a reuse selector quiet). The policy's own lines go to stderr,
 * apart from `log`, the oracle's diagnostics.
 */
export function projectsForChanges(root, changedFiles, opts = {}) {
  const env = opts.env || process.env;
  const mode = opts.oracle || oracleMode(env);
  // Diagnostics go to STDERR: the pre-push hook parses this command's stdout as
  // project names (`--names`), so a line on stdout becomes a bogus gate target.
  const log = opts.log || (line => process.stderr.write(`${line}\n`));
  const inputsLog = opts.inputsLog || (line => process.stderr.write(`${line}\n`));
  const spawn = opts.spawn || spawnSync;
  const manifests = loadManifests(root);
  const registry = loadGateRegistry(root);
  const files = filterChanged(changedFiles);
  const oracleFiles = oracleFilesFor(manifests, files);
  const policy = opts.inputs ? null
    : (opts.policy || resolveGateInputs({ env, britBin: resolveBritBin(env), spawn, log: inputsLog }));

  const select = (cls, run = spawn) => {
    const byPath = walkGraph(manifests, files, { gateInputs: cls }).projects;
    if (mode === 'path') return { cls, byPath, stale: null, reason: null, refused: false };
    let reason = 'no reason reported';
    let refused = false;
    const ask = opts.ask
      ? () => opts.ask(cls, oracleFiles)
      : () => britAffected(root, oracleFiles, {
        britBin: resolveBritBin(env), spawn: run, inputs: cls,
        onUnavailable: (r, info) => { reason = r; refused = Boolean(info?.refusedFlag); },
      });
    return { cls, byPath, stale: ask(), reason, refused };
  };
  const selected = select(opts.inputs || policy.cls);

  let chosen = selected.byPath;
  const oracleAvailable = mode !== 'path' && selected.stale !== null;
  const reason = selected.reason || 'no reason reported';
  if (mode !== 'path') {
    if (selected.stale === null) {
      // Said in both modes: in shadow mode an absent binary would otherwise mean the
      // flip evidence silently never arrives.
      log(`[gate] brit build affected unavailable (${reason}) — path-only selection`);
      // The path walk does not follow dependencies. Name the projects one hop downstream that it
      // therefore lacks, so whoever carries or lands this change knows; nothing is added to the
      // selection, and a walk that cannot be made says nothing more.
      try {
        const lacking = (opts.dependents || oneHopDependents)(root, files).map(project => project.name)
          .filter(name => !chosen.some(project => project.name === name));
        if (lacking.length) log(`[gate] path-only selection may be missing ${lacking.join(' ')}: one hop downstream of the change, selected only by the graph oracle — not selected here`);
      } catch { /* the fallback line above stands alone */ }
    } else {
      const byOracle = projectsFromStale(manifests, selected.stale, files);
      if (mode === 'rakia') {
        chosen = byOracle;
      } else {
        const diff = oracleDiffLine(selected.byPath, byOracle);
        if (diff) log(diff);
      }
    }
  }
  // Keep the array contract; reuse callers also need to know whether selection fell back.
  opts.onOracle?.(oracleAvailable, oracleAvailable ? null : reason);

  // Shadow: the same question under SOURCES, inside its budget; it changes nothing chosen above.
  // The classes differ by exactly the files a step lists as its own buildProcess. When no changed path
  // is one, no step is directly stale under one class and not the other, and so no step's one-hop
  // upstream reason can differ either (an upstream reason needs a directly stale step, under the
  // same class). That holds for every step, not only borrowed ones, because a step a gate does not
  // borrow can still select a borrowed dependent by upstream; so the check spans every manifest's
  // steps, and when it finds nothing the second `brit build affected` is not asked.
  if (policy?.shadow && opts.announce !== false && anyProcessFileTouched(manifests, files)) {
    inShadowBudget(inputsLog, bound => {
      const shadow = select(policy.shadow, bound(spawn));
      if (shadow.refused) {
        endShadow(shadow.reason, inputsLog);
        return;
      }
      const byOracle = mode === 'rakia' && selected.stale !== null && shadow.stale !== null;
      const legacyStale = byOracle ? selected.stale : staleSteps(manifests, files, LEGACY_ALL);
      const sourcesStale = byOracle ? shadow.stale : staleSteps(manifests, files, policy.shadow);
      const sourcesProjects = byOracle ? projectsFromStale(manifests, shadow.stale, files) : shadow.byPath;
      const line = selectionShadowLine(manifests, legacyStale, sourcesStale, chosen, sourcesProjects);
      if (line) inputsLog(line);
    });
  }

  const today = chosen.map(project => {
    const registered = registry.get(project.name);
    if (!registered) throw new Error(`Detected unregistered gate project: ${project.name}`);
    return { ...registered, reasons: project.reasons };
  });
  const recipeLog = opts.recipeLog || (opts.announce === false ? () => {} : inputsLog);
  try {
    const picked = recipeSelectProjects({
      root, changedFiles: files, today, registry, env, spawn, log: recipeLog,
      ...(opts.recipeRanges ? { ranges: opts.recipeRanges } : {}),
      ...(opts.recipeBase ? { base: opts.recipeBase } : {}),
      ...(opts.recipeHead ? { head: opts.recipeHead } : {}),
      ...(opts.recipeSelect || {}),
    });
    return picked.filter(project => !project.measure); // the justfile holds a measurement's recipe too
  } catch (error) {
    // Recipe-scoped selection must never fail the selection it shadows: one unexpected throw
    // would refuse every push that touches the justfile. Shadow keeps today's set; a mode that
    // enforces anything fails safe to today plus every root-just gate.
    const mode = recipeSelectMode(env);
    const why = String(error?.message || error).split('\n')[0];
    const names = new Set(today.map(project => project.name));
    const extra = mode === 'add' || mode === 'on'
      ? [...registry.values()].filter(project => project.run?.kind === 'root-just' && !project.measure && !names.has(project.name))
        .map(project => ({ ...project, reasons: ['recipe-select failed: every root-just gate'] }))
      : [];
    recipeLog(`[gate] recipe-select (${mode}): failed (${why}); selection is today's${extra.length ? ` plus every root-just gate (${extra.length})` : ''}`);
    return [...today, ...extra];
  }
}

/**
 * What a miss may owe to the Node version (arrival backlog row 299): a key that names Node never
 * matches one computed under another version, and `.nvmrc` at the root declares the one every
 * device should run. Null when the key names no Node, when the versions agree, or when either
 * cannot be read. It only words a line; no key and no decision reads it.
 */
export function nodeVersionNote(material, root = ROOT) {
  try {
    const key = JSON.parse(material);
    const keyed = (key.suite?.node ?? key.envelope?.node)?.replace(/^v/, '');
    const declared = /^v?(\d+\.\d+\.\d+)$/.exec(readFileSync(resolve(root, '.nvmrc'), 'utf8').trim())?.[1];
    if (!keyed || !declared || keyed === declared) return null;
    return `the key names Node ${keyed} and .nvmrc declares ${declared}; no result from a device on ${declared} can match it`;
  } catch {
    return null;
  }
}

/**
 * The one reuse decision, for the Task path and the direct path alike. The sibling channel is
 * asked first, so a red from either device for the same closure runs the gate before this
 * workspace's own green is accepted; a sibling green stands in only when the push leaves the
 * sibling-reuse governance paths alone. A sibling answer that came back and could not be read refuses
 * the own green too (siblingAnswerRefusal).
 *
 * The lander's grant check (GATE_CARRY_ADMIT, gate-grant.mjs) is asked last on each path: for a
 * sibling green that every check above has already accepted, and for this workspace's own green
 * after its fresh read. `carryAdmit` is the mode the caller read once (default: read here);
 * `admitSibling(row)` and `admitOwn(row)` ask it and return `{ admit, reason, detail }` (runProject
 * passes askers that print the shadow line inside the admit shadow's own budget when the path is
 * print-only). Which value enforces which path is the table in gate-grant.mjs: `on` and `on-own`
 * enforce the sibling path, only `on-own` the own path. An enforced path reuses only when the
 * answer admits; anything else, a throw included, runs the gate. A print-only path is asked only
 * when its asker is given, and returns the decision it would have returned without it. `off` asks
 * nothing.
 *
 * `observeView`, when given, gets this device's view of its siblings, read just before their rows are asked for.
 *
 * `conflicts` (conflictsFor) is null when GATE_CONFLICTS is off. With `on` a green stands in only when
 * every record that speaks against this closure has been answered by a green run of this closure on this
 * device; `shadow` only says so. With `on`, too, a sibling's red that was answered so no longer vetoes this
 * workspace's own green. It still vetoes the green of every other device.
 *
 * `fence` is null unless the live rule is armed for this push. `fence.failed(why)` is told of a read that the
 * rule needs and that failed. Where today's fence alone keeps the siblings' greens out, `fence.row(candidates)`
 * gives the one row that the rule lets in, or null, and every check of today is made again with that row.
 * `fence.wide()` is a change that keeps every sibling's green out although today's fence does not see it, or null.
 */
export function decideReuse(project, evidence, reuseContext, {
  root = ROOT, env = process.env, spawn = spawnSync, observe = null, observeRows = null,
  carryAdmit = carryAdmitMode(env), admitSibling = null, admitOwn = null, expectDerivation = null,
  observeView = null, conflicts = null, fence = null,
} = {}) {
  let candidates = [];
  let unread = null;
  let readFailed = null;
  let governance = { changed: false };
  if (reuseContext.mode === 'reuse' && reuseContext.enabled && reuseContext.selfId && evidence.key) {
    if (observeView) {
      const view = peerView({ env });
      observeView({ view, rowsAskedAt: basisClock() });
    }
    const read = siblingVerdicts(project, evidence.key, { root, env, spawn });
    candidates = read.candidates;
    unread = siblingAnswerRefusal(read);
    if (read.error) readFailed = `sibling verdicts could not be read (${read.error.detail}), so a red could be hidden`;
    // GATE_GRADE's shadow reads the same answer instead of asking the flow store a second time.
    // The observer is handed a copy after the read and can change nothing decided below.
    if (observe) {
      try { observe({ candidates: [...candidates], error: read.error || null }); } catch { /* a shadow is never a red */ }
    }
    if (read.error) fence?.failed(`sibling read (${read.error.detail})`);
    if (candidates.some(candidate => candidate.success === true)) {
      governance = siblingGovernanceChange({ root, spawn, project, pushRefs: env.GATE_PUSH_REFS ?? '' });
      // A change that names no path is a fence that could not read.
      if (governance.changed && !governance.paths?.length) fence?.failed(governance.why);
      // Today's list does not name all the code that checks signatures and grants. The live rule's table does.
      if (!governance.changed) governance = fence?.wide() ?? governance;
    }
  }
  const judged = (rows, letIn = null) => reusableHit(evidence, {
    ...reuseContext,
    candidates: rows,
    // Admission is established by `epr peer verdicts`; a sibling red always counts, a sibling green
    // only when governance did not change.
    admitCandidate: candidate => candidate.source === 'sibling' && (candidate.success !== true || !governance.changed || candidate === letIn),
    governanceWhy: governance.changed && !letIn ? governance.why : null,
    // A typed sibling row is bound to this gate's own derivation key, asked for at most once and
    // only when such a row is a candidate (F1r consumer; computedBinding in gate-evidence.mjs).
    bindDerivation: candidate => computedBinding(candidate, expectDerivation ? expectDerivation() : null),
  });
  let decision = judged(candidates);
  const reds = candidates.filter(candidate => candidate.success !== true);
  if (!decision.reuse && reds.length && conflicts?.mode === 'on' && !conflicts.against(candidates, { own: true })) {
    const own = judged([]);
    if (own.reuse) {
      decision = own;
      conflicts.say(`${reds.length} sibling red(s) for this closure, last ${reds.at(-1).device} at ${String(reds.at(-1).commit).slice(0, 9)}: this device has run the closure since and it was green, so its own green may stand in`);
    }
  }
  // Asked last, right before a green is accepted.
  const settled = decided => {
    const why = conflicts && decided.reuse ? readFailed ?? conflicts.against(candidates, { own: decided.independence !== 'sibling' }) : null;
    if (!why) return decided;
    if (conflicts.mode === 'on') return { reuse: false, why };
    conflicts.say(`GATE_CONFLICTS=shadow: the gate would run: ${why}`);
    return decided;
  };
  if (fence && decision.closedBy === 'governance' && governance.paths?.length) {
    const why = conflicts?.against(candidates, { own: false });
    if (why) return { reuse: false, why };
    const row = fence.row(candidates);
    const hit = row && judged(candidates, row);
    // The reading asked for the row's admission itself, so admitGreen is not asked again.
    if (hit?.reuse && hit.row === row) return settled({ ...hit, via: 'fence' });
  }
  if (decision.reuse && decision.independence === 'sibling') {
    return settled(admitGreen(project, evidence, decision, {
      root, env, spawn, own: false, enforce: enforcesSibling(carryAdmit),
      shadow: shadowsSibling(carryAdmit), ask: admitSibling,
    }));
  }
  if (!decision.reuse) return decision;
  if (unread) return { reuse: false, why: unread };
  // Just before this workspace's green is accepted: its attested output parses as a CID, as ark
  // required, and a fresh read of this closure's rows holds no newer local red.
  if (!attestedOutputParses(decision.row)) return { reuse: false, why: 'the attested output is not a CID' };
  const fresh = findEvidence(project, evidence.key, { buildRefBin: evidence.buildRefBin, root, spawn, warn: () => {} });
  if (fresh.error) return { reuse: false, why: `rows unreadable just before reuse (${fresh.error})` };
  if (fresh.unverifiable.length > 0) return { reuse: false, why: 'an unverifiable note arrived under this step' };
  // The fence shadow judges the sibling's row against these rows, the last ones read here. A copy, as above.
  if (observeRows) {
    try { observeRows([...fresh.rows]); } catch { /* a shadow is never a red */ }
  }
  const at = Date.parse(decision.row.attestation?.builtAt || 0);
  if (fresh.rows.some(row => row.attestation?.success === false && Date.parse(row.attestation?.builtAt || 0) > at)) {
    return { reuse: false, why: 'a newer local red for this closure arrived' };
  }
  // This workspace's OWN green is asked too (`--own`), with the commit its evidence row names (the
  // commit the attestation note sits on, the one reusableHit hands the selector). On a device that
  // both carries and lands, a carried run in a carry worktree signs its attestation with the shared
  // brit agent key, so it reaches here as an own green; `--own` makes the Rust take the granted
  // path whenever a carry claim or carrier record names this commit and closure. Print-only under
  // `shadow` and `on`; enforced only under `on-own`.
  return settled(admitGreen(project, evidence, decision, {
    root, env, spawn, own: true, enforce: enforcesOwn(carryAdmit),
    shadow: shadowsOwn(carryAdmit), ask: admitOwn,
  }));
}

/**
 * The last step of a reuse: GATE_CARRY_ADMIT asks `epr flow carry admit-verdict` about the accepted
 * green (a sibling's device, or `--own`; the project, this closure key and the commit the green's
 * row names). When `enforce`, the reuse stands only when the answer admits; otherwise `decision` is
 * returned unchanged, after a print-only ask when `shadow` and an asker is given.
 */
const admitTook = decision => (Number.isFinite(decision?.admitMs) ? ` [admission ${decision.admitMs} ms]` : '');

function admitGreen(project, evidence, decision, { root, env, spawn, own, enforce, shadow, ask }) {
  if (!enforce && !shadow) return decision;
  const row = decision.row;
  const asker = ask || (enforce
    ? candidate => grantAdmission({
      root, project: project.name, closure: evidence.key, commit: candidate.commit,
      ...(own ? { own: true } : { device: candidate.device }), env, spawn,
    })
    : null);
  if (!asker) return decision;
  let answer;
  const asked = performance.now();
  try {
    answer = asker(row);
  } catch (error) {
    answer = { admit: false, reason: UNREADABLE, detail: String(error?.message || error) };
  }
  if (!enforce) return decision;
  if (answer?.admit === true) return decision;
  const refused = { reuse: false, why: `${own ? 'own' : 'sibling'} green not admitted (${refusalReason(answer)})` };
  // The enforced ask's wall time rides beside the decision (not enumerable, so the decision's shape
  // is unchanged) and is printed on the existing `not reused` line, so the admission budget
  // (gate-grant.mjs CARRY_ADMIT_TIMEOUT_MS) is read from logs, not guessed.
  Object.defineProperty(refused, 'admitMs', { value: Math.round(performance.now() - asked), enumerable: false });
  return refused;
}

/** What GATE_CONFLICTS adds to the decision about the key `closure` (gate-conflicts.mjs), or null when it is off. */
function conflictsFor(closure, { root, env, spawn, say = () => {} }) {
  const mode = conflictsMode(env);
  if (mode === 'off' || !closure) return null;
  const noted = () => { try { return readState(landingDir(root, spawn)); } catch { return null; } };
  let reader = null;
  const readLog = () => {
    try { return (reader ??= conflictLogReader(join(deviceRoot(root, spawn), '.eprfs/status/flows.jsonl')))(); }
    catch (error) { return { marks: [], bases: [], verdicts: [], unread: [{ line: 0, why: oneLine(error?.message || error) }] }; }
  };
  return conflictGuard({ mode, closure, readState: noted, readLog, say });
}

/**
 * What the reuse decision says of the gate `name` at `commit`, which the checkout `root` stands at:
 * `{ key, reuse }`. Null when there is no such gate or no key here.
 * It runs no gate and records nothing. A signed derivation is not compared, so it never stands in here.
 */
export function decisionAt(name, commit, { root, env = process.env, spawn = spawnSync }) {
  const project = loadGateRegistry(root).get(name);
  if (!project || project.run.kind === 'attested') return null;
  const childEnv = gateChildEnv(project, env, root);
  if (childEnv[ENVELOPE_REFUSED_ENV]) return null;
  const quiet = () => {};
  const inputs = resolveGateInputs({ env: childEnv, britBin: resolveBin('brit', ['BRIT_BIN'], childEnv), spawn, log: quiet });
  const evidence = gateEvidence(project, { env: childEnv, root, commit, cargoEnv: cargoEnvOf(childEnv), spawn, warn: quiet, inputs });
  if (!evidence.key) return null;
  const decision = decideReuse(project, evidence, {
    mode: 'reuse',
    enabled: Boolean(loadPoolPolicy(root).gate_reuse?.projects?.includes(name)),
    selfId: selfAgentId(root, spawn, { env: childEnv, buildRefBin: evidence.buildRefBin }),
    selectorCheck: reuseSelector(project, commit, { root, env: childEnv, spawn, inputs: inputs?.cls ?? LEGACY_ALL, log: quiet }),
  }, { root, env, spawn, conflicts: conflictsFor(evidence.key, { root, env, spawn }) });
  return { key: evidence.key, reuse: decision.reuse };
}

const FULL_COMMIT_ID = /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/;

/**
 * Reuse needs the dependency oracle for changes outside the attested closure too. `inputs` is the
 * input class the key being reused was computed under (gate-inputs.mjs), so selection and key agree;
 * omitted, the run's policy decides.
 */
export function reuseSelector(project, gateCommit, { root = ROOT, env = process.env, spawn = spawnSync, inputs = null, log } = {}) {
  return commit => {
    let diff;
    try {
      if (!commit) return { ok: false, message: 'attested commit unreadable' };
      // Never resolve a sibling's ref name in this checkout.
      if (typeof commit !== 'string' || !FULL_COMMIT_ID.test(commit)) return { ok: false, message: 'attested commit is not a full commit ID' };
      diff = spawn('git', ['diff', '--name-only', '--end-of-options', commit, gateCommit], { cwd: root, encoding: 'utf8' });
      if (diff.status !== 0) return { ok: false, message: 'attested commit unreadable' };
    } catch {
      return { ok: false, message: 'attested commit unreadable' };
    }
    // A habit atom is a ledger no recipe reads (gate-evidence.mjs isHabitAtom). Only a suite list's
    // named half provably keys without them (its inventory drops them and it has no step
    // fingerprint), so only there is a DELTA line no change since the attested commit.
    const exempt = Boolean(SUITE_READ_LISTS[project.name]);
    const files = diff.stdout.split('\n').filter(Boolean).filter(file => !(exempt && isHabitAtom(file)));
    if (files.length === 0) return { ok: true };
    try {
      let oracleAvailable = false;
      let why = '';
      const projects = projectsForChanges(root, files, {
        env, spawn, oracle: 'rakia', announce: false, log, inputsLog: log, ...(inputs ? { inputs } : {}),
        recipeRanges: [{ base: commit, head: gateCommit }],
        onOracle: (available, reason) => { oracleAvailable = available; why = reason || ''; },
      });
      if (!oracleAvailable) return { ok: false, message: `graph oracle unavailable${why ? ` (${why})` : ''}; reuse needs it` };
      if (projects.some(p => p.name === project.name)) {
        return { ok: false, message: `changed since attested commit and selects this gate: ${files[0]}` };
      }
      return { ok: true };
    } catch {
      return { ok: false, message: 'graph oracle unavailable; reuse needs it' };
    }
  };
}

// One integration base and one changed-path list per gated commit, per process.
const shadowRanges = new Map();

/**
 * The borrowed steps of `project` whose OWN buildProcess file changed between the integration base
 * and `gateCommit` ({ base, steps }), read with git alone and no brit spawn. Only these steps can
 * have a fingerprint that moved under the legacy class and not under sources. `gateCommit` is the
 * full sha runProject resolved; `spawn` is shadow's bounded spawn, so these reads are inside its
 * budget and killed at their timeout. Per gated commit and process: `git merge-base <commit>
 * origin/dev` (then `dev` only if that fails), and, only when the base is not the gated commit, one
 * `git diff --name-only --no-renames -z`, NUL-split, so a renamed or deleted file shows under its old
 * name and no path is quoted. No base, or a base that is the gated commit, is no step. A read the
 * budget refused is not remembered.
 */
export function pushRange({ root, gateCommit, spawn = spawnSync }) {
  const key = `${resolve(root)}\0${gateCommit}`;
  if (!shadowRanges.has(key)) {
    let range = { base: null, files: [] };
    let refused = false;
    for (const ref of ['origin/dev', 'dev']) {
      const r = spawn('git', ['merge-base', gateCommit, ref], { cwd: root, encoding: 'utf8' });
      if (r?.error?.code === 'EBUDGET') { refused = true; break; }
      const base = r?.status === 0 ? String(r.stdout || '').trim() : '';
      if (!base) continue;
      if (base === gateCommit) { range = { base, files: [] }; break; }
      const diff = spawn('git', ['diff', '--name-only', '--no-renames', '-z', base, gateCommit], { cwd: root, encoding: 'utf8' });
      if (diff?.error?.code === 'EBUDGET') { refused = true; break; }
      // A diff that failed is not an empty diff: `unavailable` says so for a reader that must fail
      // closed (the fence-scope shadow); the other shadows keep reading an empty list as before.
      range = diff?.status === 0
        ? { base, files: String(diff.stdout || '').split('\0').filter(Boolean) }
        : { base, files: [], unavailable: true };
      break;
    }
    if (refused) return null;
    shadowRanges.set(key, range);
  }
  return shadowRanges.get(key);
}

export function touchedProcessSteps(project, { root, gateCommit, spawn = spawnSync }) {
  const range = pushRange({ root, gateCommit, spawn });
  if (!range) return { base: null, steps: [] };
  const { base, files } = range;
  if (!base || files.length === 0 || !project.steps?.length) return { base, steps: [] };
  let manifest;
  try { manifest = JSON.parse(readFileSync(resolve(root, project.manifestPath), 'utf8')); } catch { return { base, steps: [] }; }
  return { base, steps: project.steps.filter(step => processFileTouched(manifest.steps?.[step]?.inputs, files) !== null) };
}

/**
 * GATE_INPUTS=shadow's per-gate line: since the integration base, the step fingerprints of the
 * touched steps (touchedProcessSteps) moved under the legacy class and are unchanged under sources.
 * It says nothing about the rest of the key (manifest, recipe, project tree, audited reads). Every
 * subprocess goes through `run`, shadow's bounded spawn. `{ lines }`, or `{ refused }` when brit
 * refused the flag after all. Changes nothing the decision, the key or the record reads.
 */
function inputsShadow(project, evidence, { root, gateCommit, base, steps, run }) {
  const touched = { ...project, steps };
  const fingerprints = (cls, commit) => stepFingerprints(touched, commit, { britBin: evidence.britBin, root, spawn: run, inputs: cls });
  const sourcesNow = fingerprints(SOURCES, gateCommit);
  if (sourcesNow.refusedFlag) return { refused: sourcesNow.error };
  if (sourcesNow.error) return { lines: [] };
  const allBase = fingerprints(LEGACY_ALL, base);
  const sourcesBase = fingerprints(SOURCES, base);
  if (sourcesBase.refusedFlag) return { refused: sourcesBase.error };
  if (allBase.error || sourcesBase.error) return { lines: [] };
  const moved = (before, after) => after.filter(row => before.find(b => b.step === row.step)?.fingerprint !== row.fingerprint).map(row => row.step);
  const allMoved = moved(allBase.fingerprints, evidence.fingerprints.filter(row => steps.includes(row.step)));
  const sourcesMoved = moved(sourcesBase.fingerprints, sourcesNow.fingerprints);
  return allMoved.length > 0 && sourcesMoved.length === 0
    ? { lines: [`[gate] ${project.name} inputs (shadow): since ${base.slice(0, 9)} the step fingerprints moved under all (${allMoved.join(' ')}) and are unchanged under sources`] }
    : { lines: [] };
}

const READ_SHADOW_VARIANTS = Object.freeze([
  { name: 'real', label: 'real', variant: {} },
  { name: 'fix1', label: 'fix 1', variant: { excludeDependencyTests: true } },
  { name: 'fix2', label: 'fix 2', variant: { resolveFormatJoin: true } },
  { name: 'both', label: 'both', variant: { excludeDependencyTests: true, resolveFormatJoin: true } },
]);

/**
 * Compare closure movement under the two proposed read-set fixes. This returns telemetry only.
 * Neither fix may decide a gate until the proof covers: dependency tests/** support reached through
 * #[path], format! joins with variable suffixes, absent resolved paths, and eprfs actually running
 * and blocking on the same push whose closure the shadow compares.
 */
export function readShadowComparison(project, evidence, {
  root, base, commit, env, cargoEnv, spawn, inputs = null,
  clock = () => process.hrtime.bigint(), reportTimings = false, check = null,
} = {}) {
  try {
    const material = JSON.parse(evidence.material);
    if (material.reads?.scope === 'tree' && Object.hasOwn(material, 'native')) {
      return {
        line: `[gate] ${project.name} read-shadow: no reading (tree-keyed gate: its closure is the checkout, not a commit)`,
        rows: [],
      };
    }
  } catch { /* canonical material validation below names malformed evidence */ }
  const shared = {};
  const options = {
    root, env, cargoEnv, spawn, inputs, britBin: evidence.britBin,
    boundedSuite: true, variants: READ_SHADOW_VARIANTS, clock, shared, suiteCheck: check,
  };
  const beforeBatch = gateKeyMaterials(project, { ...options, commit: base });
  const afterBatch = gateKeyMaterials(project, { ...options, commit });
  const results = READ_SHADOW_VARIANTS.map((entry, index) => {
    const before = beforeBatch.results[index].closure;
    const after = afterBatch.results[index].closure;
    if (!before.key || !after.key) {
      throw new Error(oneLine(after.line || before.line || `${entry.label} key unavailable`));
    }
    return { ...entry, key: after.key, moved: before.key !== after.key };
  });
  const real = results[0];
  if (real.key !== evidence.key) throw new Error('real variant differs from the gate evidence key');
  const differs = results.slice(1).some(result => result.moved !== real.moved);
  if (!differs && !reportTimings) return null;
  const movement = differs ? results.map(result => {
    if (result.moved) return `${result.label} moved`;
    if (result.name === 'real') return 'real held';
    const proof = result.name === 'both' ? 'fixes 1 and 2 were sound' : `${result.label} were sound`;
    return `${result.label} would have held IF ${proof}`;
  }).join('; ') : `real and all variants ${real.moved ? 'moved' : 'held'} alike`;
  const sum = (field, name = null) => beforeBatch.timing[field][name] + afterBatch.timing[field][name];
  const timing = {
    totalMs: beforeBatch.timing.totalMs + afterBatch.timing.totalMs,
    readSetAuditSharedMs: beforeBatch.timing.readSetAuditSharedMs + afterBatch.timing.readSetAuditSharedMs,
    readSetAuditMs: Object.fromEntries(READ_SHADOW_VARIANTS.map(({ name }) => [name, sum('readSetAuditMs', name)])),
    fingerprintingMs: beforeBatch.timing.fingerprintingMs + afterBatch.timing.fingerprintingMs,
    suiteInventoryMs: beforeBatch.timing.suiteInventoryMs + afterBatch.timing.suiteInventoryMs,
    keyCompositionMs: Object.fromEntries(READ_SHADOW_VARIANTS.map(({ name }) => [name, sum('keyCompositionMs', name)])),
  };
  const ms = value => Math.max(0, Math.round(value));
  const audits = READ_SHADOW_VARIANTS.map(({ name, label }) => `${label} ${ms(timing.readSetAuditMs[name])}`).join(', ');
  const compositions = Object.values(timing.keyCompositionMs).reduce((a, b) => a + b, 0);
  const timingLine = `timing ${ms(timing.totalMs)} ms (read-set audit ${audits}, shared ${ms(timing.readSetAuditSharedMs)}; fingerprinting ${ms(timing.fingerprintingMs)}; suite inventory ${ms(timing.suiteInventoryMs)}; key composition ${ms(compositions)})`;
  return {
    line: `[gate] ${project.name} read-shadow: ${movement}; ${timingLine} — decides nothing; enablement requires proof for #[path]-included tests/** support, format! joins with variable suffixes, absent paths, and eprfs running and blocking on this same push`,
    rows: results.slice(1).map(result => ({
      name: result.name,
      key: result.key,
      keyChanged: result.moved
        ? 'moved'
        : `would have held IF ${result.name === 'both' ? 'fixes 1 and 2 were sound' : `${result.label} were sound`}`,
      timing: {
        totalMs: timing.totalMs,
        readSetAuditMs: timing.readSetAuditMs[result.name],
        readSetAuditSharedMs: timing.readSetAuditSharedMs,
        fingerprintingMs: timing.fingerprintingMs,
        suiteInventoryMs: timing.suiteInventoryMs,
        keyCompositionMs: timing.keyCompositionMs[result.name],
      },
    })),
  };
}

// The rakia-validated manifest schema accepts `run.cargo.env` since rakia 2b2cedb
// (2026-09-23); a project's cap declares on its own manifest (elohim-storage does).
// genesis/agentic/pool-policy.json's `cargo_env_overrides` remains for projects that
// have not moved theirs yet. Read once per call; a missing/malformed file is not
// fatal to the gate.
function loadPoolPolicy(root) {
  try {
    return JSON.parse(readFileSync(resolve(root, 'genesis/agentic/pool-policy.json'), 'utf8')) || {};
  } catch {
    return {};
  }
}

// `run.cargo.env` travels to run-local-gate.sh as ONE serialized variable, never
// through argv: the positional contract is exactly four cargo args (workspace,
// targetDir, profile, rustflags) and every caller of run-local-gate.sh depends on
// that arity. The script parses this and exports each pair before `just`.
//
// Merge rule: the manifest's own `run.cargo.env` is the project's contract and
// always wins; `pool-policy.cargo_env_overrides[project.name]` only fills keys the
// manifest left undeclared, and `cargo_env_overrides["*"]` fills what both left.
// run-local-gate.sh exports declared values over the caller's environment. This lets pool-policy carry today's cap (schema-pinned
// out of the manifest) without silently overriding a project that later declares
// its own value once the rakia schema is widened.
//
// Declared targets (row 29.2, backlog steward-device-arrival-open-items.md row 29):
// pool-policy's top-level `declared_targets` names, per Rust target triple, the C
// baseline a cargo workspace's cc-built C/C++ is compiled at. A project whose
// run.cargo.workspace is listed receives CFLAGS_<triple> and CXXFLAGS_<triple> (dashes
// as underscores, the spelling cc reads) set to the target's `cflags`, and each variable of
// the target's `env` map (CC_ENABLE_DEBUG_OUTPUT=1: cc's command log, the evidence `epr
// artifact put` reads before it marks a release env:isa-c; turning it on costs each device one
// cold C rebuild and the gate one derivation-key change, by cc's rerun-if-env-changed). The flag keys are
// triple-suffixed, so a host building another target never reads them. Precedence: the
// record's value is KEPT over a manifest run.cargo.env or a cargo_env_overrides entry
// that sets the same key, and the disagreement is printed (once per project and key),
// never dropped silently: the baseline is a property of a binary every sibling runs, not
// a per-project tuning knob. The gate's outcome is not changed by the conflict.
const warnedTargetConflicts = new Set();

function declaredTargetEnv(project, policy) {
  const workspace = (project.run.cargo || {}).workspace;
  const env = {};
  if (!workspace) return env;
  for (const [triple, target] of Object.entries(policy.declared_targets || {})) {
    if (triple.startsWith('_') || !target || typeof target.cflags !== 'string') continue;
    if (!Array.isArray(target.workspaces) || !target.workspaces.includes(workspace)) continue;
    const suffix = triple.replace(/-/g, '_');
    env[`CFLAGS_${suffix}`] = target.cflags;
    env[`CXXFLAGS_${suffix}`] = target.cflags;
    // The target's declared `env` (E12 L2a rework, ruling 1): CC_ENABLE_DEBUG_OUTPUT=1, so cc logs
    // each compile command into its build script's output, the evidence put reads before it
    // stamps env:isa-c. Only string values are exported; the same precedence as the flags.
    // Expected once: cc emits cargo:rerun-if-env-changed=CC_ENABLE_DEBUG_OUTPUT, so the export
    // reruns every cc build script once on each device (one cold C rebuild per device) and changes
    // the gate's derivation-key inputs once; neither is a regression.
    const declaredEnv = target.env && typeof target.env === 'object' && !Array.isArray(target.env) ? target.env : {};
    for (const [key, value] of Object.entries(declaredEnv)) {
      if (typeof value === 'string') env[key] = value;
    }
  }
  return env;
}

function defaultTargetWarn(line) {
  if (warnedTargetConflicts.has(line)) return;
  warnedTargetConflicts.add(line);
  console.error(line);
}

export function gateChildEnv(project, baseEnv, root = ROOT, { warn = defaultTargetWarn } = {}) {
  const policy = loadPoolPolicy(root);
  const overrides = policy.cargo_env_overrides || {};
  // "*" is the all-cargo-projects default (the local gate's RUSTUP_TOOLCHAIN pin); a project that
  // goes through the cargo path (declares run.cargo) receives all of it. Every other project
  // receives the toolchain pin alone (F3 slice 1 item 6): its key reads `rustc -vV` in this
  // environment (gate-evidence.mjs rustcHash), so without the pin the key named the device's
  // rustup default and two devices with different defaults could not share a verdict, and with it
  // any rustc or cargo such a recipe runs is the pinned one the key names.
  const star = overrides['*'] || {};
  const shared = project.run.cargo ? star
    : Object.hasOwn(star, 'RUSTUP_TOOLCHAIN') ? { RUSTUP_TOOLCHAIN: star.RUSTUP_TOOLCHAIN } : {};
  const own = overrides[project.name] || {};
  const cargoDeclared = (project.run.cargo || {}).env || {};
  const merged = { ...shared, ...own, ...cargoDeclared };
  // A per-project null removes that variable from the gate's environment: the recipe does not see
  // it and, because every key computation reads the environment returned here (gate-runner's
  // gateEvidence calls, held-tool-watch's recomputation, carryExecutionEnv), neither does the key.
  // dna-extern-lints declares RUSTUP_TOOLCHAIN null: its WASM clippy resolves the device's rustup
  // default, as on dev before item 6, because the pin is not known to carry wasm32 std on every
  // device (pool-policy _cargo_env_overrides_dna_extern_lints). A gate that declares run.cargo may
  // not opt out of a variable this way: the null is refused and the value it would have removed stands.
  const removed = [];
  for (const [key, value] of Object.entries(merged)) {
    if (value !== null) continue;
    if (project.run.cargo) {
      warn(`gate ${project.name}: cargo_env_overrides ${key}=null refused: a gate that declares run.cargo `
        + `may not remove ${key} this way`);
      if (Object.hasOwn(cargoDeclared, key) && cargoDeclared[key] !== null) merged[key] = cargoDeclared[key];
      else if (Object.hasOwn(shared, key) && shared[key] !== null) merged[key] = shared[key];
      else delete merged[key];
      continue;
    }
    removed.push(key);
    delete merged[key];
  }
  const targetEnv = declaredTargetEnv(project, policy);
  for (const [key, value] of Object.entries(targetEnv)) {
    if (Object.hasOwn(merged, key) && String(merged[key]) !== value) {
      warn(`gate ${project.name}: ${key}=${merged[key]} (manifest run.cargo.env or pool-policy cargo_env_overrides) `
        + `conflicts with pool-policy declared_targets; keeping the declared ${key}=${value}`);
    }
  }
  const declared = { ...merged, ...targetEnv };
  // A project whose suite list declares an envelope (orchestrator-tree, suite-env.mjs) starts from that
  // envelope, built from the caller's environment, instead of the caller's environment itself: every
  // key computation and the run read what is returned here. One that cannot be built carries its
  // refusal line in ENVELOPE_REFUSED_ENV, and runProject runs nothing for it. Other projects: unchanged.
  const envelope = gateEnvelope(project, baseEnv, root, { cargoEnv: Object.keys(declared).length ? declared : null });
  const childEnv = withoutFenceHandover(envelope
    ? { ...envelope.env, ...(envelope.refused ? { [ENVELOPE_REFUSED_ENV]: envelope.refused } : {}) }
    : baseEnv);
  for (const key of removed) if (!Object.hasOwn(targetEnv, key)) delete childEnv[key];
  // A git hook exports GIT_DIR (the pre-push pins it absolute so gate cwds resolve the repo);
  // a gate that spawns `git` in a TEMP repo then operates on the main repo instead
  // (eprfs flow_acceptance: "pathspec 'scope.md' did not match", 11 tests, 2026-09-11).
  // Gates run inside the checkout, so git discovers it from cwd — drop the hook's pins.
  for (const k of ['GIT_DIR', 'GIT_WORK_TREE', 'GIT_INDEX_FILE', 'GIT_PREFIX']) delete childEnv[k];
  // `git -c key=value push` reaches every child git through GIT_CONFIG_PARAMETERS (and
  // GIT_CONFIG_COUNT/KEY_n/VALUE_n): 2026-11-01, a push with `-c core.hooksPath=…` ran the pre-push
  // hook inside build-compute-worker's fixture repo, whose own `git push` then failed. Config scoped
  // to the push never applies to the temp repositories a gate creates.
  for (const k of Object.keys(childEnv)) {
    if (k === 'GIT_CONFIG_PARAMETERS' || k === 'GIT_CONFIG_COUNT' || /^GIT_CONFIG_(KEY|VALUE)_\d+$/.test(k)) delete childEnv[k];
  }
  // A caller's JUST_NO_DEPS or JUST_DRY_RUN (any JUST_* setting) would turn a gate recipe into a
  // no-op that exits 0; the recipe is the manifest's, never the caller's.
  for (const k of Object.keys(childEnv)) if (k.startsWith('JUST_')) delete childEnv[k];
  // GATE_ADMIT is ark's admission setting, handed to the `ark task run` spawn alone (prepareTask
  // returns that env); no gate child inherits it, so neither the recipe, the direct run nor the
  // exit-75 direct fallback sees it, and it enters no key.
  delete childEnv.GATE_ADMIT;
  // Only the outer runner reports to the sampler. Recipes can run nested gates.
  delete childEnv.GATE_SAMPLE_RESULT;
  // No gate child acquires a toolchain, whatever the caller or an envelope set.
  Object.assign(childEnv, RUSTUP_GUARD);
  if (declared && Object.keys(declared).length > 0) {
    childEnv.GATE_CARGO_ENV = JSON.stringify(declared);
  } else {
    delete childEnv.GATE_CARGO_ENV;
  }
  return childEnv;
}

// A manifest's fixed `cargo.targetDir` (e.g. eprfs's /tmp/eprfs-gate-target) is the main
// checkout's: hooks read the `epr` it builds by that exact path. Linked worktrees get their OWN
// suffixed dir, so concurrent gates in two worktrees never rebuild the same binary under each
// other (a sponsorship gate once tested a sibling worktree's `epr` mid-run, 2026-09-25).
export function worktreeTargetDir(targetDir, root = ROOT, git = gitDirs) {
  if (!targetDir) return targetDir;
  const dirs = git(root);
  if (!dirs || dirs.gitDir === dirs.commonDir) return targetDir;
  return `${targetDir}-wt-${basename(root)}`;
}

function gitDirs(root) {
  const read = arg => {
    const r = spawnSync('git', ['rev-parse', '--path-format=absolute', arg], { cwd: root, encoding: 'utf8' });
    return r.status === 0 ? r.stdout.trim() : null;
  };
  const gitDir = read('--git-dir');
  const commonDir = read('--git-common-dir');
  return gitDir && commonDir ? { gitDir, commonDir } : null;
}

/** The stable lock sits beside the slot, so deleting the slot cannot replace the locked inode. */
export function slotGateLockPath(slot) {
  if (!slot) return '';
  let backing;
  try {
    backing = realpathSync(slot);
  } catch {
    const result = spawnSync('readlink', ['-m', '--', slot], { encoding: 'utf8' });
    backing = result.status === 0 && String(result.stdout || '').trim()
      ? String(result.stdout).trim()
      : resolve(slot);
  }
  return `${backing}.gate.lock`;
}

function cargoSlotPath(cargo, targetDir, root, env) {
  if (targetDir) return targetDir;
  if (!cargo.workspace) return '';
  const result = spawnSync('bash', [
    '-c',
    'source "$1/genesis/agentic/bin/pool-lib.sh" && slot_path "$(detect_family "$1")" "$2" "$3"',
    '_', root, cargo.workspace, cargo.profile || 'dev',
  ], { cwd: root, encoding: 'utf8', env });
  return result.status === 0 ? String(result.stdout || '').trim() : '';
}

// Findings belong to this device's shared ledger, while recipes and measures
// still come from the checkout being gated. Non-git fixtures remain local.
export function architectureLedgerPath(root, git = gitDirs) {
  const dirs = git(root);
  const main = dirs && dirs.gitDir !== dirs.commonDir ? dirname(dirs.commonDir) : root;
  return resolve(main, '.claude/data/architecture-findings.jsonl');
}

// One snapshot per repository per process, including unreadable sidecars.
const cycleRowsByRoot = new Map();

export function costLineAndDefer(project, { rows, subjectFallback = null, env = {} }) {
  const cost = costOf(rows, { project, subjectFallback });
  const decision = env.GATE_RUN_KIND !== 'pre-push'
    ? { defer: false, why: 'only pre-push runs defer' }
    : !(project.steps?.length > 0)
      ? { defer: false, why: 'project has no CI pipeline steps' }
      : deferDecision({
        cost,
        targets: (env.GATE_PUSH_TARGETS || '').split(/\s+/).filter(Boolean),
        branches: (env.GATE_PUSH_BRANCHES || '').split(/\s+/).filter(Boolean),
        ciBranchPattern: CI_BRANCH_PATTERN,
        env,
      });
  return { line: formatExpectation(project.name, cost), ...decision };
}

// `recipe` runs another recipe of the project in the gate's exact cargo slot and env, with no
// evidence or cycle record: evidence carries a test verdict across commits, never the bytes, so
// pre-push uses this to build what it lands (eprfs's `_eprfs-deliver`).
const TAP = resolve(dirname(fileURLToPath(import.meta.url)), 'gate-tap.mjs');
/** A gate stopped on request exits non-zero, so whatever runs it (the hook, `just gate`) refuses. */
export const GATE_STOPPED_EXIT = 1;
/** A gate that could not acquire its shared Cargo slot, or that its environment stopped before the recipe, did not run and has no verdict. */
// Not 75: gate-task.mjs EXIT_NOT_CARRIED=75 means ark did not carry the Task and the gate runs direct; a
// slot-busy recipe under ark must not read as that and be re-run.
export const GATE_SLOT_BUSY_EXIT = 73;

/**
 * Run a gate command through gate-tap.mjs, which forwards its bytes unchanged, keeps its
 * exit status, appends failure lines to the live run (GATE_LIVE_RUN) as they print, and
 * returns the classifyFailure signals on fd 3. `tap: false` (or GATE_TAP=off) runs the
 * command directly, as an injected spawn in a fixture does.
 */
function gateSpawn(project, command, argv, options, { spawn, env, tap, capture = false }) {
  // `capture` holds the command's stdout and stderr (still through the tap) for the caller to print
  // and keep: the shared Rust style comparison (gate-rust-style-once.mjs) is shown again to later gates.
  const outputs = capture ? ['pipe', 'pipe'] : ['inherit', 'inherit'];
  if (capture) options = { ...options, stdio: ['inherit', ...outputs], maxBuffer: 64 * 1024 * 1024 };
  // A cargo-slot holder is owned by the tap even when live failure tapping is disabled. Bypassing
  // it would run the recipe without the lock. Injected-spawn fixtures (`tap: false`) remain direct.
  // The same for a run in this device's household: only the tap sees that its carrier died.
  const carrier = env.GATE_HOUSEHOLD_CARRIER;
  if (!tap || (env.GATE_TAP === 'off' && !options.env?.GATE_SLOT_LOCK_PATH && !carrier)) {
    return { result: spawn(command, argv, options), tapped: null };
  }
  const live = env.GATE_LIVE_RUN ? ['--run', env.GATE_LIVE_RUN] : [];
  const result = spawn(process.execPath, [TAP, '--project', project.name, '--dir', project.dir, ...live,
    ...(carrier ? ['--carrier', carrier] : []), '--', command, ...argv],
    { ...options, stdio: ['inherit', ...outputs, 'pipe'] });
  let tapped = null;
  try { tapped = JSON.parse(String(result.output?.[3] || '').trim().split('\n').pop()); } catch { /* no summary */ }
  return { result, tapped };
}

/** Lifecycle events for the live run; fail-open, and absent when no run is open. */
function liveEvent(env, event) {
  if (!gateRecordingEnabled(env)) return;
  if (env.GATE_LIVE_RUN) appendEvent(env.GATE_LIVE_RUN, event);
}

export const GATE_READING_MEASURE = 'gate-step-reading@1';
const invocationGateReadings = [];

function finiteSeconds(value) {
  const number = Number(value);
  return Number.isFinite(number) && number > 0 ? number : 0;
}

function oneLine(value) {
  return String(value ?? '').replace(/[\r\n]+/g, ' ').trim();
}

// A gate with no cargo slot has nothing to hold and no slot-wait file to carry a reason, so its exit
// GATE_SLOT_BUSY_EXIT is run-local-gate.sh's block(). The one block such a gate meets on its own is a
// toolchain pin this device has not installed (F3 slice 1 item 6); name it, else point at the
// BLOCKED line run-local-gate.sh printed (F3 late-commits review, small 2).
export function slotlessBlockReason(childEnv, spawn = spawnSync) {
  // The declared pin travels in GATE_CARGO_ENV (run-local-gate.sh exports it); an inherited one is read as is.
  let declared = {};
  try { declared = JSON.parse(childEnv?.GATE_CARGO_ENV || '{}') || {}; } catch { declared = {}; }
  const pin = declared.RUSTUP_TOOLCHAIN ?? childEnv?.RUSTUP_TOOLCHAIN;
  if (pinMissing(pin, childEnv, spawn)) return `toolchain pin ${pin} not installed`;
  return 'see the BLOCKED line above';
}

export function slotWaitResult(path) {
  const unmeasured = { measured: false, seconds: 0, holder: 'holder details unavailable' };
  if (!path) return unmeasured;
  let lines;
  try { lines = readFileSync(path, 'utf8').split('\n'); } catch { return unmeasured; }
  // run-local-gate.sh appends `blocked\t<why>` when the environment stopped it before its recipe
  // (exit GATE_SLOT_BUSY_EXIT, the same not-run convention): the gate holds the slot but has no verdict.
  const blockedAt = lines.findIndex(line => line.startsWith('blocked\t'));
  const blocked = blockedAt >= 0 ? (oneLine(lines[blockedAt].slice('blocked\t'.length)) || 'reason unavailable') : undefined;
  // F3: run-local-gate.sh appends `started\t<time>` immediately before it starts the recipe, from a
  // path the recipe's environment does not hold. A `blocked` line before it (or with none) is the
  // runner's own, and only that one makes a carried run's not-run; one after it is not.
  const startedAt = lines.findIndex(line => line.startsWith('started\t'));
  const facts = {
    ...(blocked ? { blocked } : {}),
    ...(blocked && (startedAt < 0 || blockedAt < startedAt) ? { blockedBeforeStart: true } : {}),
    ...(startedAt >= 0 ? { recipeStarted: true } : {}),
  };
  // Otherwise read exactly as before: the first line of what the tap wrote (an empty file reads as 0 s).
  // A file the tap never wrote (an uncontended admission) that holds run-local-gate.sh's `started`
  // fact is no measurement, as the absent file it would otherwise have been.
  const measuredLines = lines.filter(candidate => !candidate.startsWith('blocked\t') && !candidate.startsWith('started\t'));
  if (facts.recipeStarted && !measuredLines.some(Boolean)) return { ...unmeasured, ...facts };
  const line = measuredLines[0] ?? '';
  const at = line.indexOf('\t');
  const seconds = Number(at < 0 ? line : line.slice(0, at));
  if (!Number.isFinite(seconds) || seconds < 0) return { ...unmeasured, ...facts };
  return {
    measured: true,
    seconds,
    holder: oneLine(at < 0 ? '' : line.slice(at + 1)) || 'holder details unavailable',
    ...facts,
  };
}

/**
 * F3 (finding 1 of the item-1 review, and the not-run outcome): a carried run publishes nothing
 * itself. gate-runner writes what it would have recorded, once, to the stage file its carrier
 * named in GATE_CARRY_STAGE (taken out of every child's environment at start-up), and the carrier
 * publishes it with E's own gate-runner (`--publish-carried`) only after its end check. A carrier
 * killed before then leaves no reusable green anywhere. A held slot or a blocked environment
 * stages an explicit not-run, so the carrier declines without a veto; only the runner's own facts
 * make one (the tap's fd-3 slotBusy, a `blocked` line before the recipe's `started`).
 * Declared residual, unchanged: candidate code runs as the same user and could write the stage
 * directory if it set out to; the carry does not claim to contain hostile same-user code.
 */
export const CARRY_STAGE_ENV = 'GATE_CARRY_STAGE';

/**
 * Runs the preflight, prints each row, and says whether it makes this run red. In a carried run a
 * refused confinement row does not: runProject asks the same check again just before the recipe, and a
 * refusal there is a staged not-run. Without this a probe that failed only here would leave a green
 * stage beside an exit 1, which the carrier reads as a veto.
 */
export function preflightRefuses({ carryStage, run, live, write = line => process.stdout.write(line) }) {
  const decidedLater = row => Boolean(carryStage) && row.check === 'measure-view' && row.level === 'REFUSED';
  const rows = run(row => {
    write(`${formatRow(row)}\n`);
    if (decidedLater(row)) write('[gate] this check is asked again just before the recipe, and that answer decides\n');
    else live(row);
  });
  return rows.some(row => row.level === 'REFUSED' && !decidedLater(row));
}

/**
 * F3: why an exit 73 is a not-run, from the machinery's own facts only, or null. The tap's fd-3
 * `slotBusy` (the tap exits before it starts anything, and its fd 3 is never a child's), or a
 * `blocked` line run-local-gate.sh wrote before its `started` line (the recipe is never handed the
 * file's path). A recipe that exits 73, whatever it writes, gets null: no not-run, so the veto stands.
 */
export function carriedNotRunFact(tapped, slotWait) {
  if (tapped?.slotBusy === true) return 'slot-held';
  if (slotWait?.blockedBeforeStart) return `environment: ${slotWait.blocked}`;
  return null;
}
const CORPUS = 'eprfs-live-corpus';
// The projects whose granted carried green crosses as a typed receipt: the program that writes the
// counts, and the names it writes; `view` where it must also name the view its own opens were held to. A view
// names the repository's inputs, not all of them (the limits: confinedArgv in gate-typescript.mjs). `household`
// where it must name the household it asked (household.mjs). epr's gate_produce.rs holds the same rows.
const RECEIPTS = {
  [CORPUS]: { driver: 'genesis/orchestrator/gate-eprfs-live-corpus.sh',
    targets: ['flow_cites', 'flow_scope', 'live_manifest_integrity', 'feedback_judge', 'feedback_readings'] },
  'measure-build-forecast': { driver: 'genesis/orchestrator/gate-typescript.mjs', targets: ['scenarios'], view: true },
  'measure-household-peers': { driver: 'genesis/orchestrator/gate-typescript.mjs', targets: ['scenarios'], view: true, household: true },
};
const receiptDriver = (root, name) => createHash('sha256').update(readFileSync(join(root, RECEIPTS[name].driver))).digest('hex');

function receiptText(dir, name, limit) {
  const file = join(dir, name);
  const stat = lstatSync(file);
  if (!stat.isFile() || stat.size > limit) throw new Error('invalid corpus result for ' + name);
  return readFileSync(file, 'utf8');
}

// Only the pinned driver writes these counts, after the corresponding Cargo pipeline succeeds.
export function corpusCounts(dir, name = CORPUS) {
  const targets = {};
  for (const target of RECEIPTS[name].targets) {
    const count = receiptText(dir, target, 16);
    if (!/^[1-9][0-9]*\n$/.test(count)) throw new Error('invalid corpus count for ' + target);
    targets[target] = Number(count);
  }
  return targets;
}

/** What a carried run's receipt says: the counts, for a measurement the digest of the view it was confined to, and the household it asked. */
export function corpusReceipt(dir, name = CORPUS) {
  const targets = corpusCounts(dir, name);
  if (!RECEIPTS[name].view) return { targets };
  const view = receiptText(dir, 'view', 65);
  if (!/^[0-9a-f]{64}\n$/.test(view)) throw new Error('invalid view for ' + name);
  if (!RECEIPTS[name].household) return { targets, view: view.trimEnd() };
  const household = householdOf(JSON.parse(receiptText(dir, 'household', 4096)));
  if (!household) throw new Error('invalid household for ' + name);
  return { targets, view: view.trimEnd(), household };
}

const CARRY_STAGE_MAX_BYTES = 64 * 1024;

export function writeCarryStage(path, entry) {
  if (typeof path !== 'string' || !path.startsWith('/')) return 'the stage path is not absolute';
  let fd;
  try {
    fd = openSync(path, fsConstants.O_WRONLY | fsConstants.O_CREAT | fsConstants.O_EXCL | fsConstants.O_NOFOLLOW, 0o600);
    writeSync(fd, `${JSON.stringify({ v: 1, ...entry })}\n`);
    return null;
  } catch (error) {
    return oneLine(error?.message || error);
  } finally {
    if (fd !== undefined) try { closeSync(fd); } catch { /* the write above decided */ }
  }
}

/**
 * Read a carrier's stage file: a regular file owned by this user, never through a symlink, in a
 * directory owned by this user that nobody else may enter, written once. Returns { entry } or { why }.
 */
export function readCarryStage(path, { uid = process.getuid?.() } = {}) {
  try {
    const dir = lstatSync(dirname(path));
    if (!dir.isDirectory() || dir.uid !== uid || (dir.mode & 0o077) !== 0) return { why: 'the stage directory is not private to this user' };
    const before = lstatSync(path);
    if (before.isSymbolicLink() || !before.isFile()) return { why: 'the stage is not a regular file' };
    if (before.uid !== uid || before.nlink !== 1 || before.size > CARRY_STAGE_MAX_BYTES) return { why: 'the stage is not this user\'s single small file' };
    const fd = openSync(path, fsConstants.O_RDONLY | fsConstants.O_NOFOLLOW);
    let text;
    try {
      const opened = fstatSync(fd);
      if (opened.ino !== before.ino || opened.dev !== before.dev) return { why: 'the stage changed while it was opened' };
      text = readFileSync(fd, 'utf8');
    } finally {
      closeSync(fd);
    }
    const entry = JSON.parse(text);
    if (!entry || entry.v !== 1 || !['verdict', 'not-run'].includes(entry.outcome)) return { why: 'the stage is not a version-1 verdict or not-run' };
    return { entry };
  } catch (error) {
    return { why: error?.code === 'ENOENT' ? 'absent' : `unreadable (${oneLine(error?.message || error)})` };
  }
}

/** Take the signed build note off a recorded verdict before it crosses, naming why; null keeps it. */
function withholdBuildNote(project, put, why, write) {
  if (why === null) return;
  delete put.buildNote;
  write(`[gate] ${project.name} signed build note not attached to the crossing row: ${oneLine(why)}\n`);
}

/** The digest of a commit's view for a measurement, as its closure key holds it (gateEvidence), read again from `root`. */
const viewDigest = (root, commit, project) => tsInventory(root, commit, tsGates.find(gate => gate.project === project.name)).digest;

/** Why a new measurement's receipt does not name the view its closure was keyed on, or null. Records already published are not read here. */
function viewProblem(named, keyed) {
  if (!named) return 'the receipt names no view';
  try {
    return named === keyed() ? null : "the receipt names another view than the commit's";
  } catch (error) { return `the commit's view cannot be read here: ${String(error?.message || error).split('\n')[0]}`; }
}

/**
 * The carrier's publication (`--publish-carried`): E's gate-runner records a staged verdict with
 * exactly the fields an uncarried run records, after checking that the stage names the project,
 * commit and closure the carrier computed itself and agrees with the exit the carrier saw. A staged
 * field never supplies an identity. Returns the exit status: 0 recorded, 1 not recorded, 2 refused.
 */
const CARRIED_CID = /^baf[a-z2-7]{20,}$/;

export function publishCarried({ stage, root, candidate = root, project, commit, closure, exit, carry = null, grant = null,
  env = process.env, spawn = spawnSync, viewOf = viewDigest,
  write = text => process.stdout.write(text), warn = text => process.stderr.write(text) }) {
  const refuse = why => { write(`[gate] ${project?.name || 'carried'} evidence: carried stage refused (${why})\n`); return 2; };
  if (!project) return refuse('no such gate project');
  // The carry claim and its grant, as the carrier names them (content identifiers), go on the verdict.
  if ([carry, grant].some(cid => cid != null && !CARRIED_CID.test(cid)) || (grant && !carry)) {
    return refuse('the carry claim or grant is not a content identifier');
  }
  const carried = carry ? { carry, ...(grant ? { grant } : {}) } : null;
  const read = readCarryStage(stage);
  if (!read.entry) return refuse(read.why);
  const entry = read.entry;
  if (entry.outcome !== 'verdict') return refuse(`the stage holds ${entry.outcome}, not a verdict`);
  if (entry.runId !== undefined && (typeof entry.runId !== 'string' || !/^[a-f0-9]{32}$/.test(entry.runId))) {
    return refuse('invalid gate run id');
  }
  if (entry.project !== project.name || entry.commit !== commit || entry.closure !== closure) {
    return refuse('the stage names another project, commit or closure than the carrier computed');
  }
  if (entry.success !== (exit === 0)) return refuse(`the stage says ${entry.success ? 'green' : 'red'} and the gate exited ${exit}`);
  const corpus = RECEIPTS[project.name] && entry.success && grant;
  if (corpus && (entry.dirty !== false || entry.corpus?.driver !== receiptDriver(root, project.name) || !entry.corpus.targets)) {
    return refuse('missing clean corpus execution or projected inputs');
  }
  const unkeyed = corpus && RECEIPTS[project.name].view ? viewProblem(entry.corpus.view, () => viewOf(candidate, commit, project)) : null;
  if (unkeyed) return refuse(unkeyed);
  if (corpus && RECEIPTS[project.name].household && !householdOf(entry.corpus.household)) return refuse('the receipt names no household');
  const buildRefBin = buildRefBinOf(env);
  if (!buildRefBin) return refuse('brit-build-ref is not on BRIT_BUILD_REF_BIN or PATH');
  // The program, its imports and the evidence store are E's (`root`); the tested source the native
  // recheck reads is the candidate checkout's (`candidate`), whose HEAD is the carried commit.
  const put = recordEvidence(project, closure, {
    success: entry.success, seconds: entry.seconds, cost: entry.cost, commit, buildRefBin, root, sourceRoot: candidate,
    corpus: corpus ? { ...entry.corpus, carry, grant, commit, closure } : null,
    jobs: entry.jobs, dirty: entry.dirty, nativeKey: entry.nativeKey, env, cargoEnv: entry.cargoEnv || {}, spawn, warn,
  });
  const line = `[gate] ${project.name} evidence (carried, published after the end check)`;
  if (put.keptGreen) {
    // The store keeps this device's earlier green for the closure (the ordinary rule, unchanged).
    // A carried red is never netted out: it still crosses as a red gate-verdict@1, which the
    // lander's reuse decision and `epr peer verdicts` read, and a red that cannot cross is no success.
    const crossed = emitGateVerdict(project, closure, {
      runId: entry.runId, success: false, seconds: entry.seconds, commit, put, root, env, spawn, warn, required: true, carried,
    });
    write(`${line}: the store kept an earlier green for closure ${closure.slice(0, 12)} at this commit; `
      + `${crossed ? 'this carried red crossed as a red verdict' : 'the carried red did not cross; it is unpublished'}\n`);
    return crossed ? 0 : 1;
  }
  const note = put.status === 0
    ? `recorded ${String(put.stdout || '').trim().slice(0, 16)}…`
    : `not recorded (${String(put.stderr || '').trim().split('\n').pop() || `exit ${put.status}`})`;
  write(`${line}: ${note}\n`);
  // The carried run made the check after itself and staged its answer; no answer is no note. A kept
  // green returned above and has no note either; a granted green with a receipt (RECEIPTS) crosses typed.
  if (put.buildNote) {
    withholdBuildNote(project, put, entry.changed === undefined ? 'the stage holds no check after the run' : entry.changed, write);
  }
  if (put.status === 0) {
    const crossed = emitGateVerdict(project, closure, { runId: entry.runId, success: entry.success, seconds: entry.seconds, commit, put, root, env, spawn, warn, carried,
      // `notice` is stdout, which the carrier prints; it drops the stderr of a publication that succeeded.
      required: Boolean(grant), native: corpus ? put.verdict : null, notice: write });
    if (grant && !crossed) return 1;
  }
  return put.status === 0 ? 0 : 1;
}

// Bind the two session inputs in private sampler scratch only. An absent
// variable differs from an explicitly empty one. Neither affects admission.
function sampleSession(env) {
  return createHash('sha256').update(JSON.stringify([
    env.ELOHIM_SESSION_ID ?? null, env.ELOHIM_SESSION_OWNER_PID ?? null,
  ])).digest('hex');
}

/** Non-authoritative scratch returned only to the detached sampler that requested it. */
function writeSampleResult(env, row) {
  const path = oneLine(env.GATE_SAMPLE_RESULT);
  if (!path) return;
  mkdirSync(dirname(path), { recursive: true });
  appendFileSync(path, `${JSON.stringify({ v: 1, ...row })}\n`, { mode: 0o600 });
}

class ShadowBudgetExhausted extends Error {
  constructor(budgetMs, phase) {
    super(`budget ${budgetMs} ms exhausted in ${phase}`);
    this.name = 'ShadowBudgetExhausted';
    this.code = 'EBUDGET';
  }
}

function shadowBudgetMs(value, fallback = 15_000) {
  const declared = String(value ?? '').trim();
  const configured = declared ? Number(declared) : Number.NaN;
  return Number.isFinite(configured) && configured >= 0 ? Math.floor(configured) : fallback;
}

/**
 * GATE_GRADE's own bound: one per graded gate, GATE_GRADE_BUDGET_MS (default 5000; a grade has cost
 * 0.8 s at the median and 1.9 s at most). It is per gate and keeps no push ledger on purpose: a push
 * of many reuses must not spend at its first gates what its last ones need, or a reuse prints no
 * grade again. The cost of that is a bound per push of this figure times the gates graded.
 */
const GRADE_BUDGET_MS = 5_000;
function gradeBudget(env, clock) {
  return crateShadowBudget({ GATE_CRATE_SHADOW_BUDGET_MS: shadowBudgetMs(env.GATE_GRADE_BUDGET_MS, GRADE_BUDGET_MS) }, clock);
}

/** GATE_READ_NARROW's own bound per gate, GATE_READ_NARROW_BUDGET_MS (default 12000; a reading has cost 2.6 to 7.2 s). */
const NARROW_BUDGET_MS = 12_000;
function narrowBudget(env, clock) {
  return crateShadowBudget({ GATE_CRATE_SHADOW_BUDGET_MS: shadowBudgetMs(env.GATE_READ_NARROW_BUDGET_MS, NARROW_BUDGET_MS) }, clock);
}

function crateShadowBudget(env, clock, initialSpent = 0) {
  const declared = String(env.GATE_CRATE_SHADOW_BUDGET_MS ?? '').trim();
  const budgetMs = shadowBudgetMs(declared);
  // The budget is spent only inside the shadow's own spans (`span`): discovery before the recipe
  // and the crate keys after it. The recipe between them never counts, so a long gate keeps its
  // crate rows; only shadow work beyond the budget drops them.
  let spent = initialSpent;
  let spanStart = null;
  let depth = 0;
  let exhausted = null;
  const now = () => Number(clock()) / 1e6;
  const used = () => spent + (spanStart === null ? 0 : now() - spanStart);
  const remaining = phase => {
    if (exhausted) throw exhausted;
    const left = budgetMs - used();
    if (left <= 0) {
      exhausted = new ShadowBudgetExhausted(budgetMs, phase);
      throw exhausted;
    }
    return left;
  };
  return {
    budgetMs,
    check: remaining,
    begin() {
      if (depth++ === 0) spanStart = now();
    },
    end() {
      if (depth === 0) return;
      if (--depth === 0) {
        spent += now() - spanStart;
        spanStart = null;
      }
    },
    spentMs: used,
    exhaust(phase) {
      spent = Math.max(spent, budgetMs);
      exhausted ||= new ShadowBudgetExhausted(budgetMs, phase);
    },
    spawn(run, phase, command, args, options = {}) {
      const left = remaining(phase);
      // spawnSync rejects a fractional timeout; a whole millisecond, at least 1, is always valid.
      const limit = options.timeout ?? Infinity;
      const timeout = Math.max(1, Math.floor(Math.min(limit, left)));
      // A program that ignores a polite stop would hold spawnSync, and the push, past the budget.
      // Ended that way, git leaves the index.lock it holds, so here it takes none that it can do without.
      const env = { ...(options.env ?? process.env), GIT_OPTIONAL_LOCKS: '0' };
      const result = run(command, args, { ...options, env, timeout, killSignal: 'SIGKILL' });
      // The whole millisecond above can end the program just before the budget itself runs out.
      if (result?.error?.code === 'ETIMEDOUT' && limit >= left) exhausted ||= new ShadowBudgetExhausted(budgetMs, phase);
      remaining(phase);
      return result;
    },
  };
}

function readShadowLedgerSpent(path, budgetMs, readFile = readFileSync) {
  try {
    const text = readFile(path, 'utf8');
    if (text === '') return 0;
    const body = text.endsWith('\n') ? text.slice(0, -1) : text;
    const rows = body.split('\n');
    if (rows.some(row => !/^(0|[1-9][0-9]*)$/.test(row))) return budgetMs;
    const spent = rows.reduce((sum, row) => sum + Number(row), 0);
    return Number.isSafeInteger(spent) ? spent : budgetMs;
  } catch {
    return budgetMs;
  }
}

/**
 * One budget for the observational shadows beside or after a gate (read-shadow and Jenkins; the
 * fence-scope passes its own settings and ledger), shared by this process and by a hook push when its
 * ledger is set. With those three knobs off there is no budget and no ledger I/O. GATE_GRADE does not
 * draw on it (gradeBudget): a read-shadow that spent it all left reuses with no grade.
 */
export function readShadowPushBudget(env, clock, {
  readFile = readFileSync, appendFile = appendFileSync, removeFile = rmSync,
} = {}) {
  if (env.GATE_READ_SHADOW === 'off' && fenceScopeMode(env) === 'off'
      && jenkinsShadowMode(env) === 'off') return null;
  const budgetMs = shadowBudgetMs(env.GATE_READ_SHADOW_BUDGET_MS);
  const hasLedger = Object.hasOwn(env, 'GATE_READ_SHADOW_LEDGER');
  const ledger = hasLedger ? String(env.GATE_READ_SHADOW_LEDGER) : null;
  const now = () => Number(clock()) / 1e6;
  let budget = null;
  let accountingStarted = null;
  const startAccounting = () => { accountingStarted ??= now(); };
  const current = () => {
    if (budget) return budget;
    startAccounting();
    const prior = hasLedger ? readShadowLedgerSpent(ledger, budgetMs, readFile) : 0;
    const ledgerReadMs = hasLedger ? Math.max(0, now() - accountingStarted) : 0;
    budget = crateShadowBudget(
      { GATE_CRATE_SHADOW_BUDGET_MS: budgetMs }, clock, prior + ledgerReadMs,
    );
    return budget;
  };
  return {
    budgetMs,
    check(phase) {
      startAccounting();
      return current().check(phase);
    },
    begin() {
      startAccounting();
      current().begin();
    },
    end() { current().end(); },
    spentMs() { return current().spentMs(); },
    spawn(run, phase, command, args, options = {}) {
      return current().spawn(run, phase, command, args, options);
    },
    recordSpent(spentMs) {
      if (!hasLedger) {
        accountingStarted = null;
        return;
      }
      const wholeSpan = accountingStarted === null ? spentMs : now() - accountingStarted;
      const row = Math.max(0, Math.ceil(Math.max(spentMs, wholeSpan)));
      try {
        // Node's `a` flag opens with O_APPEND: concurrent runner rows cannot overwrite each other.
        appendFile(ledger, `${row}\n`, { encoding: 'utf8', flag: 'a' });
      } catch {
        // Absence is a fail-closed ledger state for the next runner. Exhaust this process too.
        current().exhaust('read-shadow ledger append');
        try { removeFile(ledger, { force: true }); } catch { /* an unreadable ledger still fails closed */ }
      } finally {
        accountingStarted = null;
      }
    },
  };
}

/** The live rule's bounds: one reading, all readings of a push that let nothing in, and the shortest run worth asking about. */
const FENCE_LIVE_MS = 30_000;
const FENCE_ASKED_MS = 60_000;
const FENCE_WORTH_S = 60;

/**
 * The record of this push, when the hook says in it that it armed the live rule for a push of dev alone, else null.
 * A record that cannot be read could say so: it has `why`, and counts as armed.
 */
function armedRecord(env) {
  if (env.GATE_FENCE_SCOPE !== 'on' || conflictsMode(env) !== 'on' || !env[PUSH_RECORD_ENV]) return null;
  const branch = pushedBranch(env.GATE_FENCE_REFS);
  if (branch?.ref !== 'refs/heads/dev') return null;
  const at = { commit: branch.head, tip: branch.tip };
  let record;
  try { record = parsePushRecord(readRegular(env[PUSH_RECORD_ENV]).toString('utf8')); } catch (error) { return { ...at, lines: [], damaged: 1, why: oneLine(error.message) }; }
  const { word, value } = record.lines[0] ?? {};
  if (word !== 'push') return { ...at, ...record, why: 'its first line' };
  return value.fence === true && value.commit === at.commit && value.tip === at.tip ? { ...at, ...record } : null;
}

/**
 * The live rule for a gate of this push: null when it is not armed, else `{ mode, closed, askedMs }`. It takes the
 * pusher's GATE_FENCE_SCOPE=on with GATE_CONFLICTS=on, a push record of this very push in which the hook says that
 * it armed the rule, and `fence_scope.mode` prove or on in the pool policy at the destination, never the
 * candidate's. `mode` is null where that policy or the record could not be read, and `why` names it. `closed` says that a read of this push failed,
 * and `askedMs` what its readings that let nothing in have cost.
 */
export function fenceLive({ env, head, root, spawn }) {
  const record = armedRecord(env);
  if (record?.commit !== head) return null;
  let mode = null;
  if (!record.why) try {
    const said = spawn('git', ['show', `${record.tip}:${POOL_POLICY}`], { cwd: root, encoding: 'utf8', timeout: 10_000, killSignal: 'SIGKILL',
      env: { ...env, GIT_NO_REPLACE_OBJECTS: '1' } });
    if (said.status === 0) mode = JSON.parse(said.stdout).fence_scope?.mode;
  } catch { /* not read */ }
  return {
    mode: ['prove', 'on'].includes(mode) ? mode : null, tip: record.tip,
    why: record.why ? `the push record: ${record.why}` : 'fence_scope.mode at the destination',
    closed: record.damaged > 0 || record.lines.some(line => line.word === 'unread'),
    askedMs: record.lines.reduce((sum, line) => sum + (line.word === 'asked' ? finiteSeconds(line.value.ms) : 0), 0),
  };
}

/**
 * One reading of the per-gate fence (pushFenceReading) for one gate: `{ result, row, unread, seconds, endedAt }`.
 * `row` is the candidate that a `proposed-admit` is about, else null. It never throws: a reading that was cut or
 * failed is `unobserved`. `unread` says that a read failed or that answers contradict each other, and not only that
 * the time ran out. `takeBudget()` gives the caller's own bound, and nothing is read outside it.
 *
 * `ownStands` says that the live decision reused a green of this workspace, and `freshRows` are the rows it read last.
 * `pair` is the derivation pair that decision found, and `nativeTask` whether this gate runs as a native source-view
 * Task here. `liveBases` holds what it was told of each merge base, and `peerReader` is the epr that read the rows.
 */
function readFence(project, evidence, {
  root, env, childEnv, spawn, wallClock, takeBudget, head, candidates, reuseContext, inputsClass, selfId, fenceInventoryAt,
  peerReader, liveBases, pair, nativeTask, ownStands = false, freshRows = [], live = false,
}) {
  let budget, result;
  let began = false, before = 0, row = null, cut = false, broken = false;
  const ended = () => ({ result, row: result.answer === 'proposed-admit' ? row : null, endedAt: wallClock(),
    unread: (result.answer === 'unobserved' || result.step === 'read') && (broken || !cut),
    seconds: began ? Math.max(0, (budget.spentMs() - before) / 1000) : 0 });
  try {
    budget = takeBudget();
    budget.check('fence-scope');
    before = budget.spentMs();
    budget.begin();
    began = true;
    const bounded = cutAsBudget((command, args, options) => {
      let said = null;
      try { return budget.spawn((...asked) => (said = spawn(...asked)), 'fence-scope', command, args, options); } catch (error) {
        // A program that ended with a failure of its own has failed, also where the time ran out with it.
        if (live && said && said.status !== 0 && said.error?.code !== 'ETIMEDOUT') return said;
        throw error;
      }
    });
    // What this reading reads is not the gate's: it never lands in the record an enclosing runner keeps.
    const quiet = ({ [DEVICE_EPR_READS_ENV]: _record, ...rest }) => rest;
    let reader = null;
    try {
      const release = installedRelease(quiet(env));
      if (release?.path === peerReader) reader = { cid: release.cid, commit: release.commit };
    } catch (error) {
      // For the shadow no reader is known then, and that ends its reading.
      if (live) throw error;
    }
    // A reading prepares no Task: that writes into the live runs' folder, prunes it and starts programs
    // nobody here watches. The pair is the one the live decision found, or the corpus driver's, which is
    // one file read. With neither, whether a typed row is bound was not observed, and is not guessed.
    const bind = row => {
      if (project.name === CORPUS) pair ??= { driver: receiptDriver(root, CORPUS), closure: evidence.key };
      else if (!nativeTask) pair ??= { why: 'this gate does not run as a native source-view Task here' };
      else if (!pair || pair.why) throw new Error('typed row: its native Task was not prepared for a reading');
      return computedBinding(row, pair);
    };
    // The question is about the sibling's row. An own green the live decision reused says nothing of that
    // row, so the greens here are left out; a local red stays and refuses. An own green live did not
    // reuse stays too: where live refused it last, live runs the gate whatever the sibling holds.
    // A red that only the read just before the reuse found counts as well: both reads are asked.
    const aboutSibling = ownStands
      ? { ...evidence, rows: [...evidence.rows, ...freshRows].filter(own => own.attestation?.success !== true) } : evidence;
    // One private recipe state and one private selection budget around every read the rule makes: a
    // cut or filtered answer in here is then never one a later gate's live decision finds.
    result = withPrivateRecipeState(versionLost => withPrivateSelectBudget(() => pushFenceReading({
      project: project.name, key: evidence.key, reader, live,
      failed: byTime => { if (byTime) cut = true; else broken = true; },
      // The hook's one ask of the landed epr, for this commit, destination and reader or not at all.
      native: facts => readFenceAnswer({ env, head, reader, ...facts }),
      // The key's own text says which gate programs it was made without: those it does not bind.
      inputs: evidence.fenceInputs && { ...evidence.fenceInputs,
        unnamed: (JSON.parse(evidence.material).compilerTools ?? []).filter(row => !row.oid).map(row => row.path) },
      head, candidates, root, env, spawn: bounded,
      recipe: project.run.kind === 'root-just' ? project.run.recipe : null,
      inventory: (id, run) => fenceInventoryAt(root, id, project.run.recipe, {
        file: project.run.kind === 'just' ? join(project.dir, 'justfile') : 'justfile',
        project, env: quiet(childEnv), spawn: run, inventorySpawn: run, fresh: true,
      }),
      // Today's per-gate check on the rest of the push: the same function the live fence runs, shown
      // the diff without the governance paths the per-gate rule has already answered for.
      // It compares against the inventories the rule has already found complete, never a second read of them.
      ordinary: (base, run, governed, inventoryAt) => governanceChangeAt({
        root, base, head, env: quiet(env), project, inventoryAt,
        spawn: (command, args, options) => {
          const answer = run(command, args, options);
          return command === 'git' && args[0] === 'diff' && args[1] === '--raw' && typeof answer?.stdout === 'string'
            ? { ...answer, stdout: withoutPaths(answer.stdout, governed) } : answer;
        },
      }),
      // The ranges the live decision really compared: its own answers again, never a second read of a ref
      // that may have moved. A question it did not ask, as for another HEAD, has no answer here.
      ranges: told => governanceRanges(root, head, env.GATE_PUSH_REFS, (command, args) =>
        told(command, args, liveBases.get(args.join(' ')) ?? { error: new Error('today\'s fence did not ask it') })),
      rewritten: run => rewrittenHistory(root, run), versionLost,
      // A typed row is bound by its derivation, an untyped one by the signed build note beside it.
      binding: row => bind(row).ok,
      noted: row => signedBuildBinding(row, selfId).ok,
      held: row => heldDerivation(row) != null,
      // Any no of the selector refuses, one about an own green that live did not reuse included: it does
      // not say whether it could read, and reusableHit would go on to the sibling.
      eligible: (row, run) => {
        const select = reuseSelector(project, head, { root, env: quiet(childEnv), spawn: run, inputs: inputsClass, log: () => {} });
        let refused = false;
        const hit = reusableHit(aboutSibling, {
          ...reuseContext, candidates: [row], admitCandidate: () => true, bindDerivation: bind,
          selectorCheck: commit => {
            const answer = select(commit);
            refused ||= !answer.ok;
            return answer;
          },
        });
        return !refused && hit.row === row;
      },
      // Admission is the last question about a row, so an admission is about the row that it was asked for last.
      admit: (candidate, run) => {
        row = candidate;
        return grantAdmission({ root, project: project.name, closure: evidence.key,
          commit: candidate.commit, device: candidate.device, env: quiet(env), spawn: run, epr: peerReader });
      },
    })));
    budget.check('fence-scope');
    return ended();
  } catch (error) {
    const byTime = error?.code === 'EBUDGET';
    cut ||= byTime;
    broken ||= !byTime;
    result = { ...unobservedFence({ env, head, why: `${byTime ? 'budget' : 'error'} (${oneLine(error?.message || error)})` }), ...(live ? { mode: 'live' } : {}) };
    return ended();
  } finally {
    if (began) {
      try {
        budget.end();
        budget.recordSpent?.(budget.spentMs() - before);
      } catch { /* a reading is never a red */ }
    }
  }
}

function dropCrateShadow(project, error, state, write) {
  if (state.dropped) return;
  state.dropped = true;
  write(`[gate] ${project} crate-shadow: dropped (${oneLine(error?.message || error)}); no crate rows\n`);
}

function dropGrade(project, error, state, write) {
  if (state.dropped) return;
  state.dropped = true;
  if (error instanceof ShadowBudgetExhausted) {
    write(`[gate] ${project} grade (shadow): skipped for budget (${oneLine(error.message)})\n`);
  } else {
    write(`[gate] ${project} grade (shadow): dropped (${oneLine(error?.message || error)})\n`);
  }
}

function dropFenceScope(project, error, state, write) {
  if (state.dropped) return;
  state.dropped = true;
  write(`[gate] ${project} fence-scope (shadow): reading not recorded (${oneLine(error?.message || error)})\n`);
}

// The flow log's enrichment rows, read once per log state per process. A plain read: no `epr`
// process, and no flow-store lock is taken or held. A log over the cap is not read.
const GRADE_FLOW_LOG_CAP_BYTES = 64 * 1024 * 1024;
const gradeEnrichmentCache = new Map();
function gradeEnrichments(device, { readFile = readFileSync, statFile = statSync } = {}) {
  const log = resolve(device, '.eprfs/status/flows.jsonl');
  let stat;
  try { stat = statFile(log); } catch { return { rows: [], unread: null }; }
  if (stat.size > GRADE_FLOW_LOG_CAP_BYTES) return { rows: [], unread: 'enrichments (flow log over the read cap)' };
  const stamp = `${stat.size}:${stat.mtimeMs}`;
  const held = gradeEnrichmentCache.get(log);
  if (held?.stamp === stamp) return { rows: held.rows, unread: null };
  const rows = enrichmentsIn(readFile(log, 'utf8'));
  gradeEnrichmentCache.set(log, { stamp, rows });
  return { rows, unread: null };
}

function dropReadShadow(project, error, state, write) {
  if (state.dropped) return;
  state.dropped = true;
  if (error instanceof ShadowBudgetExhausted) {
    write(`[gate] ${project} read-shadow: skipped for budget (${oneLine(error.message)})\n`);
  } else {
    write(`[gate] ${project} read-shadow: dropped (${oneLine(error?.message || error)})\n`);
  }
}

function rfc3339(value) {
  try {
    const date = new Date(value);
    if (!Number.isNaN(date.getTime())) return date.toISOString();
  } catch { /* telemetry never changes a gate verdict */ }
  return new Date().toISOString();
}

/** The gate-live run is already one id per standalone invocation or pre-push. */
export function gateReadingRunId(env = process.env) {
  const explicit = oneLine(env.GATE_READING_RUN_ID);
  if (explicit) return explicit;
  const live = oneLine(env.GATE_LIVE_RUN);
  return live ? basename(live).replace(/\.jsonl$/, '') : invocationReadingRunId;
}

/**
 * The candidate row a reused project offers for re-execution after its landing (CD-key-moves):
 * the project, the commit this run gated (the one that lands), the closure the reuse was keyed
 * on, the commit the reused verdict was executed at, and the device whose verdict stood in when it
 * was a sibling's. Pure.
 */
export function reexecCandidate({ project, gateCommit, closure, decision, childEnv = {} }) {
  const sibling = decision?.independence === 'sibling';
  return {
    v: 1,
    project: oneLine(project?.name),
    commit: oneLine(gateCommit),
    closure: oneLine(closure),
    verdictCommit: oneLine(decision?.row?.commit),
    session: sampleSession(childEnv),
    fromDevice: sibling ? oneLine(decision.row.device) || null : null,
  };
}

/**
 * Under a push to dev the hook names GATE_REEXEC_CANDIDATES, and each reused project appends its
 * candidate there instead of starting anything. The landing agent picks one after the settle
 * (landing-reexec.mjs). One short line per call: concurrent appends do not interleave. A failure
 * prints one line and changes nothing else.
 */
export function offerReexecCandidate({ project, gateCommit, closure, decision, childEnv, path, write }, {
  append = appendFileSync,
} = {}) {
  try {
    append(path, `${JSON.stringify(reexecCandidate({ project, gateCommit, closure, decision, childEnv }))}\n`, { mode: 0o600 });
    return true;
  } catch (error) {
    write(`[gate] ${project.name} reexec: candidate not offered (${oneLine(error?.message || error)})\n`);
    return false;
  }
}

/**
 * Start at most one detached enrichment sample for a gate-runner invocation. Under a push that
 * names GATE_REEXEC_CANDIDATES the reused project is only offered as a candidate and nothing
 * starts here: the sample runs after the landing settles, never inside the hook.
 */
export function startEnrichSample({ project, gateCommit, closure, decision, root, env, childEnv = env, write }, {
  spawn = spawnProcess, markers = invocationEnrichSamples, resolveRoot = value => value, append = appendFileSync,
} = {}) {
  const candidates = oneLine(env.GATE_REEXEC_CANDIDATES);
  if (candidates) {
    offerReexecCandidate({ project, gateCommit, closure, decision, childEnv, path: candidates, write }, { append });
    return false;
  }
  if (env.GATE_ENRICH_SAMPLE !== 'on') return false;
  const runId = gateReadingRunId(env) || invocationReadingRunId || `gate-runner-process-${process.pid}`;
  if (markers.has(runId)) return false;
  markers.add(runId);
  try {
    const mainRoot = resolveRoot(root);
    const args = [
      resolve(mainRoot, 'genesis/orchestrator/enrich-sample.mjs'),
      '--project', project.name,
      '--commit', gateCommit,
      '--closure', closure,
    ];
    if (decision.independence === 'sibling') args.push('--from-device', decision.row.device);
    args.push('--root', mainRoot);
    const child = spawn(process.execPath, args, { detached: true, stdio: 'ignore' });
    if (typeof child.once === 'function') {
      child.once('error', error => {
        write(`[gate] ${project.name} enrich-sample: not started (${oneLine(error?.message || error)})\n`);
      });
      child.once('spawn', () => {
        write(`[gate] ${project.name} enrich-sample: started (pid ${child.pid})\n`);
      });
    } else {
      write(`[gate] ${project.name} enrich-sample: started (pid ${child.pid})\n`);
    }
    child.unref();
    return true;
  } catch (error) {
    write(`[gate] ${project.name} enrich-sample: not started (${oneLine(error?.message || error)})\n`);
    return false;
  }
}

export function gateReadingRow(row) {
  return {
    measure: GATE_READING_MEASURE,
    value: finiteSeconds(row.seconds),
    unit: 'seconds',
    run_id: oneLine(row.runId),
    step: oneLine(row.step),
    ...(row.parent ? { parent: oneLine(row.parent) } : {}),
    key: oneLine(row.key),
    key_changed: oneLine(row.keyChanged),
    status: oneLine(row.status),
    outcome: oneLine(row.outcome),
    waited_seconds: finiteSeconds(row.waitedSeconds),
    lease_waited_seconds: finiteSeconds(row.leaseWaitedSeconds),
    synthesized: row.synthesized === true,
    started_at: rfc3339(row.startedAt),
    ended_at: rfc3339(row.endedAt),
    at: rfc3339(row.at || new Date()),
  };
}

/** Collect only. The native writer is called once when this runner process exits. `dropped` hears of a
 * row the scratch file did not take, which is otherwise silent. */
export function emitGateReading(row, {
  env = process.env, collector = invocationGateReadings,
  append = appendFileSync, dropped = null,
} = {}) {
  if (!gateRecordingEnabled(env) || env.GATE_READING === 'off' || !row.runId) return;
  const reading = gateReadingRow(row);
  if (env.GATE_READING_ROWS) {
    try { append(env.GATE_READING_ROWS, `${JSON.stringify(reading)}\n`, { mode: 0o600 }); }
    catch (error) { dropped?.(error); /* shadow telemetry never changes a gate verdict */ }
    return;
  }
  // Under a push without a scratch file the hook reports the drop once; this runner keeps nothing.
  if (env.GATE_READING_PUSH) return;
  collector.push(reading);
}

/**
 * The per-step lines gate-steps.sh appends to GATE_STEP_TIMES (name, exit, start, end in epoch
 * seconds, tab-separated) as step readings. A line of any other shape is skipped: telemetry never
 * changes a verdict and never invents a step.
 */
export function parseStepTimes(text) {
  const steps = [];
  for (const line of String(text || '').split('\n')) {
    const fields = line.split('\t');
    if (fields.length !== 4 || !/^[A-Za-z0-9_-]+$/.test(fields[0]) || !/^\d{1,3}$/.test(fields[1])) continue;
    const started = Number(fields[2]);
    const ended = Number(fields[3]);
    if (!Number.isFinite(started) || !Number.isFinite(ended) || started <= 0 || ended < started) continue;
    steps.push({ name: fields[0], exit: Number(fields[1]), started, ended });
  }
  return steps;
}

/** One gate-step reading per recorded step, plus all-or-nothing per-crate shadow rows when present. */
export function emitStepReadings(project, reading, text, {
  env = process.env, collector, crateContext = null,
  crateShadowState = { dropped: false }, write = line => process.stdout.write(line),
} = {}) {
  const steps = parseStepTimes(text);
  for (const step of steps) {
    const parent = `${project}:${step.name}`;
    const seconds = step.ended - step.started;
    emitGateReading({
      ...reading,
      step: parent,
      parent: project,
      outcome: 'ran',
      status: step.exit === 0 ? 'green' : 'red',
      synthesized: false,
      waitedSeconds: 0,
      leaseWaitedSeconds: 0,
      seconds,
      startedAt: new Date(step.started * 1000),
      endedAt: new Date(step.ended * 1000),
    }, { env, collector });
  }
  if (!crateContext || crateShadowState.dropped) return;

  const crateRows = [];
  try {
    for (const step of steps) {
      if (project !== 'eprfs' || EPRFS_RECIPE_STEP_COVERAGE[step.name] !== 'workspace') continue;
      const parent = `${project}:${step.name}`;
      crateContext.budget?.check('crate keys');
      const keys = crateKeys({ ...crateContext, step: parent });
      crateContext.budget?.check('crate keys');
      const crates = Object.entries(keys);
      if (crates.length === 0) continue;
      for (const [crate, key] of crates) {
        crateRows.push({
          ...reading,
          step: `${parent}:${crate}`,
          parent,
          key,
          keyChanged: 'unknown',
          outcome: 'ran',
          status: step.exit === 0 ? 'green' : 'red',
          synthesized: false,
          waitedSeconds: 0,
          leaseWaitedSeconds: 0,
          seconds: 0,
          startedAt: new Date(step.started * 1000),
          endedAt: new Date(step.ended * 1000),
        });
      }
    }
  } catch (error) {
    dropCrateShadow(project, error, crateShadowState, write);
    return;
  }
  for (const row of crateRows) {
    emitGateReading(row, { env, collector });
  }
  return crateRows;
}

/** Best-effort by contract: one bounded native call, one warning, no changed gate status. */
export function appendGateReadings(rows, {
  root = ROOT, env = process.env, spawn = spawnSync,
  warn = text => process.stderr.write(text),
  write = text => process.stdout.write(text),
  makeScratch = prefix => mkdtempSync(prefix),
  writeRows = (path, bytes) => writeFileSync(path, bytes, { mode: 0o600 }),
  removeScratch = path => rmSync(path, { recursive: true, force: true }),
} = {}) {
  if (!gateRecordingEnabled(env) || env.GATE_READING === 'off' || env.GATE_READING_ROWS || env.GATE_READING_PUSH || rows.length === 0) return;
  let scratch = null;
  try {
    scratch = makeScratch(join(tmpdir(), 'gate-reading-'));
    const from = join(scratch, 'rows.jsonl');
    writeRows(from, `${rows.map(row => JSON.stringify(row)).join('\n')}\n`);
    const result = spawn(env.TIMEOUT_BIN || 'timeout',
      ['-k', '1', '5', env.EPR_BIN || 'epr', 'flow', 'reading', 'append', '--from', from, '--root', root], {
        cwd: root, stdio: ['ignore', 'ignore', 'pipe'], encoding: 'utf8',
      });
    if (result?.status !== 0 || result?.error) {
      const reason = oneLine(String(result?.stderr || '').split('\n')[0] || '');
      const why = result?.error?.message || `exit ${result?.status ?? 'unknown'}${reason ? `: ${reason}` : ''}`;
      warn(`[gate-reading] run readings dropped (${oneLine(why)})\n`);
    } else {
      const runId = oneLine(rows.at(-1)?.run_id);
      if (runId) {
        const report = spawn(env.TIMEOUT_BIN || 'timeout',
          ['-k', '1', '5', env.EPR_BIN || 'epr', 'flow', 'report', 'reading', '--crate-shadow', '--run', runId, '--root', root], {
            cwd: root, stdio: ['ignore', 'pipe', 'ignore'], encoding: 'utf8',
          });
        if (report?.status === 0 && report.stdout) write(String(report.stdout));
      }
    }
  } catch (error) {
    warn(`[gate-reading] run readings dropped (${oneLine(error?.message || error)})\n`);
  } finally {
    if (scratch) {
      try { removeScratch(scratch); }
      catch { /* cleanup is telemetry too and cannot change the runner verdict */ }
    }
  }
}

/**
 * The repo path of the workspace manifest the package at `dir` inherits from, or null when it takes nothing
 * from one (`key.workspace = true`): the root `package.workspace` names, else the nearest ancestor with a
 * `[workspace]` table, its own manifest included. Throws when it inherits and none is found.
 */
function inheritedManifestOf(dir, textAt) {
  const text = textAt(`${dir}/Cargo.toml`);
  if (text === null || !/["']?\bworkspace["']?\s*=\s*true\b/.test(text)) return null;
  const named = /^\s*workspace\s*=\s*["']([^"']+)["']/m.exec(text)?.[1];
  if (named) return join(dir, named, 'Cargo.toml');
  for (let at = dir; ; at = dirname(at)) {
    const path = join(at, 'Cargo.toml');
    if (/^\s*\[\s*workspace\s*[\].]/m.test(textAt(path) ?? '')) return path;
    if (at === '.') throw new Error(`no workspace manifest above ${dir}, which inherits from one`);
  }
}

/**
 * The repo directories of every path package `cargo build -p <package> --bin <bin>` can compile: the package
 * and its normal and build path dependencies, optional ones included. `--no-deps` metadata is read, which
 * needs no registry; `metadata` answers for the packages it already holds.
 */
function binaryPackages({ manifest, binary, metadata, repoPath, loadPackages }) {
  const held = new Map();
  const hold = packages => {
    for (const pkg of packages) if (pkg.source == null) held.set(repoPath(dirname(pkg.manifest_path)), pkg);
  };
  hold(metadata.packages);
  const own = loadPackages(manifest);
  hold(own);
  const start = own.find(pkg => pkg.name === binary.package
    && pkg.targets?.some(target => target.kind.includes('bin') && target.name === binary.bin));
  if (!start) throw new Error(`the recipe builds ${binary.package} (${binary.bin}), which ${manifest} does not hold`);
  const dirs = new Set();
  const visit = dir => {
    if (dirs.has(dir)) return;
    dirs.add(dir);
    if (!held.has(dir)) hold(loadPackages(join(dir, 'Cargo.toml')));
    const pkg = held.get(dir);
    if (!pkg) throw new Error(`no package at ${dir}, which ${binary.package} depends on`);
    for (const dep of pkg.dependencies || []) if (dep.path && dep.kind !== 'dev') visit(repoPath(dep.path));
  };
  visit(repoPath(dirname(start.manifest_path)));
  return [...dirs].sort();
}

/** Every tracked file at `commit` that a step of the gate declares as a source, with its mode and object. */
function declaredFiles({ project, textAt, commit, run, root }) {
  if (!project.manifestPath) return [];
  const manifest = JSON.parse(textAt(relative(root, resolve(root, project.manifestPath)).split('\\').join('/')));
  const globs = (project.steps || []).flatMap(step => manifest.steps[step].inputs?.sources || [])
    .filter(glob => !glob.startsWith('!'));
  if (!globs.length) return [];
  // The literal head of each glob bounds the listing; the glob itself decides.
  const heads = [...new Set(globs.map(glob => {
    const parts = glob.split('/');
    const wild = parts.findIndex(part => /[*?[{]/.test(part));
    return (wild < 0 ? parts : parts.slice(0, wild)).join('/') || '.';
  }))];
  const listing = run('crate context', 'git', ['ls-tree', '-r', '-z', commit, '--', ...heads],
    { cwd: root, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });
  if (listing?.status !== 0) throw new Error('the declared inputs could not be listed');
  return String(listing.stdout || '').split('\0').filter(Boolean).flatMap(entry => {
    const tab = entry.indexOf('\t');
    const path = entry.slice(tab + 1);
    return globs.some(glob => ciGlobMatch(path, glob)) ? [{ path, entry: entry.slice(0, tab) }] : [];
  });
}

function crateKeyContext({ root, project, cargo, metadata, commit, childEnv, readsOf, spawn, budget }) {
  if (!metadata || !metadataToolchain(metadata)) return null;
  budget.check('crate context');
  const run = (phase, command, args, options) => budget.spawn(spawn, phase, command, args, options);
  // The keys read the gated commit's trees; the recipe ran on this checkout. They describe what ran
  // only when the checkout is that commit and the crates' trees are clean: otherwise a green would
  // be recorded under a key for code that never ran, so no crate row is written at all.
  const head = run('crate context', 'git', ['rev-parse', '--verify', '--quiet', 'HEAD^{commit}'], { cwd: root, encoding: 'utf8' });
  if (head?.status !== 0 || String(head.stdout || '').trim() !== commit) return null;
  const repoPath = path => relative(root, resolve(root, path)).split('\\').join('/') || '.';
  const memberIds = new Set(metadata.workspace_members || []);
  const members = (metadata.packages || [])
    .filter(pkg => memberIds.has(pkg.id))
    .map(pkg => repoPath(dirname(pkg.manifest_path)));
  if (members.length !== memberIds.size) return null;
  const workspaceDir = (cargo.workspace || project.dir).replace(/\/$/, '');
  // Every path package a key binds must be clean too, not the members alone.
  const clean = dirs => {
    const status = run('crate context', 'git', ['status', '--porcelain', '--untracked-files=all', '--', ...dirs], {
      cwd: root, encoding: 'utf8',
    });
    return status?.status === 0 && !String(status.stdout || '').trim();
  };
  const pathPackages = (metadata.packages || []).filter(pkg => pkg.source == null)
    .map(pkg => repoPath(dirname(pkg.manifest_path)));
  if (!clean([...new Set([workspaceDir, ...members, ...pathPackages])])) return null;
  // The commit is fixed, so one answer per path serves every phase and crate.
  const once = read => {
    const held = new Map();
    return (path, ...rest) => {
      if (!held.has(path)) held.set(path, read(path, ...rest));
      return held.get(path);
    };
  };
  const objectAt = once((path, phase = 'crate context') => {
    const result = run(phase, 'git', ['rev-parse', '--verify', '--quiet', `${commit}:${path}`], {
      cwd: root, encoding: 'utf8',
    });
    if (result?.status === 1) return null;
    if (result?.status !== 0) throw new Error(`git object read failed for ${path}`);
    const oid = String(result.stdout || '').trim();
    if (!oid) throw new Error(`git object read returned no oid for ${path}`);
    return oid;
  });
  const textAt = once(path => {
    if (objectAt(path) === null) return null;
    const result = run('crate context', 'git', ['show', `${commit}:${path}`], { cwd: root, encoding: 'utf8' });
    if (result?.status !== 0) throw new Error(`git show failed for ${path}`);
    return String(result.stdout || '');
  });
  const workspace = cargo.workspace || project.dir;
  const workspaceRepoDir = repoPath(workspace.replace(/\/$/, ''));
  const repoFile = (dir, path) => dir === '.' ? path : `${dir}/${path}`;
  const lockPath = repoFile(workspaceRepoDir, 'Cargo.lock');
  const lock = run('crate context', 'git', ['show', `${commit}:${lockPath}`], { cwd: root, encoding: 'utf8' });
  if (lock?.status !== 0) return null;
  const lockDigest = createHash('sha256').update(String(lock.stdout || '')).digest('hex');
  const configNames = [
    '.cargo/config.toml', '.cargo/config', 'clippy.toml', '.clippy.toml',
    'rustfmt.toml', '.rustfmt.toml', 'rust-toolchain', 'rust-toolchain.toml',
  ];
  // Cargo and rustup look upward from the workspace; rustfmt and clippy upward from each member's own files.
  const configDirs = [...new Set([workspaceRepoDir, ...members].flatMap(start => {
    const above = [];
    for (let dir = start; ; dir = dirname(dir)) {
      if (dir.startsWith('..')) throw new Error(`workspace is outside the repository: ${workspace}`);
      above.push(dir);
      if (dir === '.') return above;
    }
  }))];
  const digestObjects = paths => createHash('sha256').update(JSON.stringify(paths.map(path => ({
    path,
    oid: objectAt(path),
  })))).digest('hex');
  const workspaceConfigDigest = digestObjects([
    repoFile(workspaceRepoDir, 'Cargo.toml'),
    ...configDirs.flatMap(dir => configNames.map(path => repoFile(dir, path))),
  ]);
  // Deliberately coarse: the project key already treats any root justfile edit as recipe identity,
  // so every crate step does too rather than attempting to parse one recipe's command body.
  const recipeDigest = digestObjects([
    project.manifestPath || 'elohim/eprfs/build-manifest.json',
    'genesis/orchestrator/gate-eprfs.sh',
    'genesis/orchestrator/crate-keys.mjs',
    'genesis/orchestrator/gate-runner.mjs',
    'justfile',
    'genesis/orchestrator/gate-steps.sh',
    'genesis/orchestrator/cargo-lint.mjs',
    'genesis/orchestrator/run-local-gate.sh',
  ]);
  const inside = (dir, path) => path === dir || path.startsWith(`${dir}/`);
  const readPaths = new Set();
  const memberReads = new Map();
  for (const member of members) {
    budget.check('read set');
    const reads = readsOf
      ? readsOf(member)
      : readSet({ root, project, sources: [`${member}/**`] }).paths;
    const normalized = [...new Set((reads || []).map(path => String(path).replace(/^\.\//, '').replace(/\\/g, '/')))].sort();
    memberReads.set(member, normalized);
    for (const path of normalized) if (!members.some(dir => inside(dir, path))) readPaths.add(path);
  }
  // A package's own inputs beyond its tree: the workspace manifest it inherits from (a member's is in
  // workspaceConfigDigest), and what a member reads in another member's tree.
  const inheritedManifest = once(dir => inheritedManifestOf(dir, textAt));
  const treeOf = once(dir => {
    const tree = objectAt(dir, 'crate keys');
    if (!tree) return null;
    const manifest = members.includes(dir) ? null : inheritedManifest(dir);
    const across = (memberReads.get(dir) || [])
      .filter(path => !inside(dir, path) && members.some(member => inside(member, path)))
      .map(path => ({ path, oid: objectAt(path) }));
    return JSON.stringify({ tree, manifest: manifest && { path: manifest, oid: objectAt(manifest) }, across });
  });
  const testBinaries = recipeBinaries(textAt('genesis/orchestrator/gate-eprfs.sh')).map(binary => {
    const manifest = join(workspaceRepoDir, binary.manifest);
    const dirs = binaryPackages({ manifest, binary, metadata, repoPath,
      loadPackages: path => {
        const env = { ...childEnv, ...cargoEnvOf(childEnv), RUSTC_WRAPPER: '' };
        delete env.CARGO_TARGET_DIR;
        const result = run('metadata', 'cargo',
          ['metadata', '--no-deps', '--format-version', '1', '--manifest-path', resolve(root, path)],
          { cwd: root, encoding: 'utf8', env, maxBuffer: 32 * 1024 * 1024 });
        if (result?.status !== 0) throw new Error(`cargo metadata failed for ${path}`);
        return JSON.parse(result.stdout).packages;
      } });
    const lock = join(dirname(manifest), 'Cargo.lock');
    if (!clean([...dirs, manifest, lock])) throw new Error(`the sources of ${binary.bin} are not clean`);
    // Which crates can run it: those whose committed files, or a file they are audited to read, name it.
    // A program that finds it under another name is not seen here; a binary with no exported name keys all.
    let runBy = () => true;
    if (binary.names.length) {
      const found = run('crate context', 'git', ['grep', '-l', '-z', '-F', ...binary.names.flatMap(name => ['-e', name]), commit, '--',
        ...new Set([...members, ...pathPackages]), ...[...readPaths].map(path => isReadPattern(path) ? `:(glob)${path}` : `:(literal)${path}`)],
      { cwd: root, encoding: 'utf8', maxBuffer: 16 * 1024 * 1024 });
      if (![0, 1].includes(found?.status)) throw new Error(`the crates that name ${binary.bin} could not be read`);
      const naming = String(found.stdout || '').split('\0').filter(Boolean).map(line => line.slice(commit.length + 1));
      runBy = at => {
        const dir = repoPath(at);
        return naming.some(path => inside(dir, path) || (memberReads.get(dir) || []).some(read => readCovers(read, path)));
      };
    }
    return { runBy, dirs, digest: digestObjects([manifest, lock]) + createHash('sha256')
      .update(JSON.stringify(dirs.map(dir => [dir, treeOf(dir)]))).digest('hex') };
  });
  const outside = [...readPaths].sort().map(path => ({
    path,
    oid: isReadPattern(path)
      ? patternDigest(root, commit, path,
        (command, args, options) => run('crate context', command, args, options))
      : objectAt(path),
  }));
  // What the gate's step declares outside the workspace directory and every package (a hook a test script
  // installs) is read by a crate no audit names, so every crate is keyed on it. packageDirs includes the
  // workspace directory, so a declared file under it that belongs to no member (elohim/eprfs/README.md)
  // keys no crate here: a crate that reads one is keyed on it only where the audit names the read.
  const packageDirs = [...new Set([workspaceRepoDir, ...members, ...pathPackages, ...testBinaries.flatMap(row => row.dirs)])];
  const boundManifests = new Set(packageDirs.map(dir => members.includes(dir) || dir === workspaceRepoDir ? null : inheritedManifest(dir)));
  const declared = declaredFiles({ project, textAt, commit, run, root })
    .filter(({ path }) => !boundManifests.has(path) && !packageDirs.some(dir => inside(dir, path)));
  const outsideReadsDigest = createHash('sha256').update(JSON.stringify([outside, declared])).digest('hex');
  budget.check('crate context');
  const rustflags = Object.hasOwn(cargo, 'rustflags') ? cargo.rustflags : (childEnv.RUSTFLAGS ?? null);
  return {
    metadata,
    treeOf: dir => treeOf(repoPath(dir)),
    testBinaries,
    toolchain: metadataToolchain(metadata),
    lockDigest,
    outsideReadsDigest,
    workspaceConfigDigest,
    recipeDigest,
    cargoEnv: { ...cargoEnvOf(childEnv), RUSTFLAGS: rustflags },
    budget,
  };
}

function keyReading(evidence) {
  if (!evidence?.key) {
    return {
      key: `none: ${oneLine(evidence?.line) || 'closure evidence returned no key'}`,
      keyChanged: 'unknown',
    };
  }
  return { key: evidence.key, keyChanged: 'unknown' };
}

/**
 * Finding 6 (rulings of 2026-12-06): every recipe spawn is observed for reads of this device's head
 * epr. The runner creates the record empty before the spawn and hands its path in the child env
 * (DEVICE_EPR_READS_ENV); `collect` reads it once and removes it. A record that is missing,
 * unreadable or holds any malformed line is `unreadable`, never no read.
 */
export function eprObservation({ env = {} } = {}) {
  const dir = mkdtempSync(join(tmpdir(), 'gate-epr-reads-'));
  const path = join(dir, 'reads.jsonl');
  writeFileSync(path, '');
  // The store the recipe's reads are compared against, resolved once before the recipe, from the env
  // the recipe is handed (its own overrides included); null when it cannot be resolved.
  let own = null;
  try {
    const { [DEVICE_EPR_READS_ENV]: _record, ...plain } = env;
    own = realpathSync(storeOf(plain));
  } catch { /* every read counts */ }
  let collected = null;
  return {
    path,
    own,
    collect(record = path) {
      if (collected) return collected;
      let text;
      try {
        text = readFileSync(record, 'utf8');
      } catch (error) {
        collected = { unreadable: `the record could not be read (${error?.code || error?.message || error})` };
      }
      rmSync(dir, { recursive: true, force: true });
      if (collected) return collected;
      const reads = [];
      for (const line of text.split('\n').filter(Boolean)) {
        let read;
        try { read = JSON.parse(line); } catch { read = null; }
        const text = value => typeof value === 'string' && value.length > 0;
        if (!read || typeof read !== 'object' || !text(read.store) || !text(read.argv1) || typeof read.cwd !== 'string') {
          collected = { unreadable: 'the record holds a malformed line' };
          return collected;
        }
        reads.push(read);
      }
      collected = { reads, own };
      return collected;
    },
  };
}

/**
 * The red line for an observation, or null. Unreadable is red. Only reads of this device's own store
 * count (a fixture store a test named is ignored; a read whose store is unknown counts); a gate that
 * declares the read (its key's device-epr row, else its commit's declaration) is not red.
 */
export function eprObservationRed(project, observed, { material, root, commit, spawn, env }) {
  if (observed.unreadable) {
    return `device-epr observation unreadable (${observed.unreadable}): this gate cannot tell whether it read the head, so it is red`;
  }
  // `own` was resolved once, before the recipe ran (eprObservation).
  const own = observed.own ?? null;
  const counted = observed.reads.filter(read => own === null || read.store === own || read.store.startsWith('unresolved:'));
  if (counted.length === 0) return null;
  let declared = null;
  try { declared = Boolean(JSON.parse(material).deviceEpr); } catch { /* read from the commit below */ }
  if (declared === null) {
    try { declared = deviceEprRow(project, { root, commit, spawn, env }) !== null; } catch { declared = false; }
  }
  if (declared) return null;
  const readers = [...new Set(counted.map(read => read.argv1 || `(cwd ${read.cwd})`))];
  return `read this device's head epr (${readers.slice(0, 3).join(', ')}${readers.length > 3 ? ', …' : ''}) `
    + `without declaring it: add "${DEVICE_EPR_MARKER}" to the reading test file or to the recipe, so the gate keys the head`;
}

// A reading label may span many executions. Mint once where the execution ends,
// before a carrier takes the result. Publishing that stage again keeps the same id.
const verdictRunId = () => randomBytes(16).toString('hex');

export function runProject(project, printOnly, namesOnly, {
  root = ROOT, env = process.env, spawn = spawnSync,
  detachedSpawn = spawnProcess, enrichSampleMarkers = invocationEnrichSamples,
  write = text => process.stdout.write(text), warn = text => process.stderr.write(text),
  readsOf, recipe = null, tap = spawn === spawnSync, clock = () => process.hrtime.bigint(),
  wallClock = () => new Date(), inputsPolicy = null, readingCollector = invocationGateReadings,
  readShadowOf = readShadowComparison, readShadowBudget = null, gradeDeps = {}, verifyJenkinsExecution, carryStage = null,
  preparedStyle = null, fenceInventoryAt = gateMachineryInventoryAt, measureView = checkMeasureView, household = askHousehold,
} = {}) {
  const recording = gateRecordingEnabled(env);
  const carried = env.GATE_RUN_KIND === 'carried';
  // F3: never handed on to a child, whoever called.
  if (env[CARRY_STAGE_ENV] !== undefined) { env = { ...env }; delete env[CARRY_STAGE_ENV]; }
  const stageCarried = entry => {
    const why = carryStage ? writeCarryStage(carryStage, entry) : 'no stage was named';
    write(why
      ? `[gate] ${project.name} evidence: not staged (${why}); a carried run records nothing itself\n`
      : `[gate] ${project.name} evidence: staged for the carrier, published only after its end check\n`);
  };
  // The names are set before the run and never handed on: what the run executes must not depend on them.
  const answers = answeredReds(env.GATE_ANSWERS);
  if (!answers) {
    write(`[gate] ${project.name} refused: GATE_ANSWERS holds something that is no <device>/<CID> of a red; nothing was run\n`);
    return 2;
  }
  if (env.GATE_ANSWERS !== undefined) {
    env = { ...env };
    delete env.GATE_ANSWERS;
    if (answers.length) delete env.GATE_EVIDENCE;
  }
  const recordCycleTime = recording && !carried;
  // A peer needs the verdict and its live log. Telemetry in the temporary carry
  // checkout disappears, and the cycle recorder would update the main checkout's findings.
  if (carried) env = { ...env, GATE_READING: 'off', GATE_ENRICH_SAMPLE: 'off', GATE_REEXEC_CANDIDATES: '' };
  if (!recording) {
    env = { ...env };
    delete env.GATE_LIVE_RUN;
    delete env.GATE_READING_PUSH;
    delete env.GATE_READING_ROWS;
  }
  const cargo = project.run.cargo || {};
  const targetDir = worktreeTargetDir(cargo.targetDir || '', root);
  const slotDir = cargoSlotPath(cargo, targetDir, root, env);
  const slotLock = slotGateLockPath(slotDir);
  const gateRunEnv = (slotWaitPath = null) => {
    const child = gateChildEnv(project, env, root);
    if (slotLock) {
      child.GATE_SLOT_LOCK_PATH = slotLock;
      child.GATE_SLOT_HOLDER_PATH = resolve(slotDir, '.gate.holder');
    } else {
      delete child.GATE_SLOT_LOCK_PATH;
      delete child.GATE_SLOT_HOLDER_PATH;
    }
    if (slotWaitPath) child.GATE_SLOT_WAIT_RESULT = slotWaitPath;
    else delete child.GATE_SLOT_WAIT_RESULT;
    return child;
  };
  const args = [
    root,
    project.name,
    project.dir,
    project.run.kind,
    recipe || project.run.recipe,
    cargo.workspace || '',
    targetDir,
    cargo.profile || 'dev',
    Object.hasOwn(cargo, 'rustflags') ? cargo.rustflags : '__inherit__',
  ];

  const newSlotWaitAttempt = () => {
    if (!cargo.workspace && !targetDir) return { argv: args, dir: null, path: null };
    try {
      const dir = mkdtempSync(join(realpathSync(tmpdir()), 'gate-slot-wait-'));
      const path = join(dir, 'result.tsv');
      return { argv: [...args, path, slotLock], dir, path };
    } catch {
      return { argv: [...args, '', slotLock], dir: null, path: null };
    }
  };
  const collectSlotWait = attempt => {
    const result = slotWaitResult(attempt.path);
    if (attempt.dir) {
      try { rmSync(attempt.dir, { recursive: true, force: true }); } catch { /* telemetry */ }
    }
    return result;
  };
  const clearSlotWait = attempt => {
    if (!attempt.path) return;
    try { writeFileSync(attempt.path, ''); } catch { /* telemetry */ }
  };

  if (namesOnly) {
    write(`${project.name}\n`);
    return 0;
  }
  if (printOnly) {
    // resolvedCargoEnv is the same manifest∪pool-policy merge gateChildEnv would send
    // to run-local-gate.sh — a dry-run rail so `--print` proves the cap without
    // claiming the cargo berth (no spawnSync).
    const resolvedEnv = gateChildEnv(project, {}, root).GATE_CARGO_ENV;
    const resolvedCargoEnv = resolvedEnv ? JSON.parse(resolvedEnv) : {};
    write(`${JSON.stringify({ name: project.name, dir: project.dir, run: project.run, resolvedCargoEnv, resolvedTargetDir: targetDir || null, reasons: project.reasons || [] })}\n`);
    return 0;
  }

  const readingStarted = clock();
  const reading = {
    runId: gateReadingRunId(env),
    step: project.name,
    key: 'none: closure evidence not reached',
    keyChanged: 'unknown',
    waitedSeconds: 0,
    leaseWaitedSeconds: 0,
    startedAt: rfc3339(wallClock()),
  };
  let readShadow = null;
  let sharedReadShadowBudget = readShadowBudget;
  let runReadShadow = () => {};
  let readShadowRowsEmitted = false;
  const emitReadShadowRows = (outcome, status) => {
    if (!readShadow || readShadowRowsEmitted) return;
    readShadowRowsEmitted = true;
    const at = wallClock();
    for (const row of readShadow.rows) {
      const seconds = Number.isFinite(row.timing?.totalMs) ? row.timing.totalMs / 1000 : 0;
      emitGateReading({
        ...reading,
        step: `${project.name}:read-shadow:${row.name}`,
        parent: project.name,
        key: row.key,
        keyChanged: row.keyChanged,
        outcome,
        status,
        synthesized: false,
        waitedSeconds: 0,
        leaseWaitedSeconds: 0,
        seconds,
        startedAt: new Date(new Date(at).getTime() - seconds * 1000),
        endedAt: at,
      }, { env, collector: readingCollector });
    }
  };
  let readingComplete = false;
  // What this gate has written in the push record, for its closing line.
  const inRecord = { lines: 0, unread: false, closure: null };
  const recordLine = (word, value) => { appendPushRecord(env[PUSH_RECORD_ENV], word, project.name, value); inRecord.lines += 1; };
  // A gate stopped on request (`gate-live.mjs stop --now`; its tap ended the gate's process group)
  // has no verdict, so this records nothing for it: no closure evidence, no gate-verdict@1, no
  // cycle observation, no step or gate reading (the reading vocabulary is ran|reused|skipped, and
  // none of those is true of it), and no live gate-verdict. Its one live event is gate-stopped,
  // which closes the run interrupted. The exit status is non-zero, so the push is refused.
  const stoppedGate = (stopped, step = null) => {
    readingComplete = true;
    if (stopped.outside) {
      // This begins only once gate-tap is running. A signal during the runner's synchronous setup
      // remains uncovered; a supervisor at the CLI boundary could cover that window, as a possible
      // follow-up for the integrator to rule on.
      const number = { SIGHUP: 1, SIGINT: 2, SIGTERM: 15 }[stopped.signal];
      write(`[gate] ${project.name}${step ? ` (${step})` : ''}: stopped from outside `
        + `(${number ? `signal ${number}` : stopped.signal || 'signal unknown'}); no verdict recorded\n`);
    } else {
      const by = stopped.by || 'a caller with no session';
      // "No verdict" is the claim, and no more: scratch the gate already wrote (step times, a slot's
      // build products) and a producer put it already made (eprfs-produce.sh) are not undone.
      write(`[gate] ${project.name}${step ? ` (${step})` : ''} stopped on request by ${by}: its process group was ended `
        + `(${stopped.signal || 'nothing left to signal'}); no verdict recorded (what it already wrote or put is not undone)\n`);
    }
    if (stopped.escaped) {
      write(`[gate] ${project.name}: a process outside the gate's tree may still be running: `
        + `${stopped.escaped.length ? stopped.escaped.map(h => `pid ${h.pid}${h.cmd ? ` (${h.cmd})` : ''}`).join(', ') : 'none found carrying its environment'}\n`);
    }
    liveEvent(env, {
      kind: 'gate-stopped', project: project.name, ...(step ? { step } : {}), by: stopped.by || null,
      // The request this stop answers, so `gate-live.mjs stop` confirms only its own.
      requests: stopped.request ? [stopped.request] : [],
      signal: stopped.signal || null, ...(stopped.survivors?.length ? { survivors: stopped.survivors } : {}),
      ...(stopped.escaped ? { escaped: stopped.escaped.map(h => ({ pid: h.pid, ...(h.cmd ? { cmd: h.cmd.slice(0, 120) } : {}) })) } : {}),
      evidence: 'none',
    });
    return GATE_STOPPED_EXIT;
  };
  const emitSlotWaitReading = (slotWait, outcome) => {
    reading.waitedSeconds = slotWait.seconds;
    if (!slotWait.measured) return;
    emitGateReading({
      ...reading,
      step: `${project.name}:slot-wait`,
      parent: project.name,
      key: 'none: cargo slot admission is not closure evidence',
      keyChanged: 'unknown',
      outcome,
      status: 'none',
      synthesized: false,
      seconds: slotWait.seconds,
      endedAt: rfc3339(wallClock()),
    }, { env, collector: readingCollector });
  };
  const slotBusyGate = (slotWait = { measured: false, seconds: 0, holder: 'holder details unavailable' }) => {
    readingComplete = true;
    emitSlotWaitReading(slotWait, 'skipped');
    write(`[gate] ${project.name} NOT RUN: slot held by ${slotWait.holder}; no evidence, verdict, or cycle recorded\n`);
    liveEvent(env, {
      kind: 'not-run', project: project.name, reason: 'slot-held', resource: 'cargo-slot',
      holder: slotWait.holder, waited_seconds: slotWait.seconds,
    });
    return GATE_SLOT_BUSY_EXIT;
  };
  // The environment stopped the recipe before it ran (run-local-gate.sh's slot preflight could not
  // start python3 or run `cargo metadata`). Like a held slot it has no verdict: no closure evidence,
  // no gate-verdict, no cycle observation; one not-run live event, and the push is refused.
  const blockedGate = (slotWait) => {
    readingComplete = true;
    emitSlotWaitReading(slotWait, 'skipped');
    write(`[gate] ${project.name} NOT RUN: blocked by the environment (${slotWait.blocked}); no evidence, verdict, or cycle recorded\n`);
    liveEvent(env, {
      kind: 'not-run', project: project.name, reason: 'environment', resource: 'cargo-slot',
      holder: `blocked: ${slotWait.blocked}`, waited_seconds: slotWait.seconds,
    });
    return GATE_SLOT_BUSY_EXIT;
  };
  // The declared envelope could not be built (suite-env.mjs: a declared tool or the epr to run is
  // missing). Nothing ran and nothing falls back to the caller's environment. It ends as an environment
  // block does: exit 73, which pre-push reads as NOT RUN (refuses the push, records no evidence; its
  // holder line is ours), never the Task path's 75 (`ran direct`) nor a deferral (exit 0, skipped).
  // `missing` is the closed word of household.mjs for what the household lacked: the decline carries it on.
  const envelopeRefusedGate = (refused, missing = null) => {
    readingComplete = true;
    reading.key = `none: ${refused}`;
    write(`[gate] ${project.name} NOT RUN: ${refused}; no evidence, verdict, or cycle recorded\n`);
    // A carried run stages the not-run, which its carrier reads as a decline with this reason (never a
    // veto and never a verdict: held-tool-watch settle_carried_stage). The commit is the carrier's own.
    if (carried) {
      const named = (env.GATE_COMMIT || '').trim() || 'HEAD';
      const resolved = spawn('git', ['rev-parse', '--verify', '--quiet', `${named}^{commit}`], { cwd: root, encoding: 'utf8' });
      const commit = (resolved?.status === 0 && String(resolved.stdout || '').trim()) || named;
      stageCarried({ outcome: 'not-run', reason: `environment: ${refused}`, project: project.name, commit, closure: null,
        ...(missing && MISSING.test(missing) ? { missing } : {}) });
    }
    liveEvent(env, {
      kind: 'not-run', project: project.name, reason: 'environment', resource: 'envelope',
      holder: `blocked: ${refused}`, waited_seconds: 0,
    });
    return GATE_SLOT_BUSY_EXIT;
  };
  // A declared envelope is checked first, before any recipe, cost line, deferral, key, reuse or carry:
  // one that cannot be built is NOT RUN, and nothing else is decided for it.
  if (ENVELOPE_LISTS[project.name]) {
    const envelopeEnv = gateChildEnv(project, env, root);
    if (envelopeEnv[ENVELOPE_REFUSED_ENV]) return envelopeRefusedGate(envelopeEnv[ENVELOPE_REFUSED_ENV]);
  }
  const notRunGate = (slotWait, childEnv) => {
    if (slotWait.blocked) return blockedGate(slotWait);
    if (!cargo.workspace && !targetDir) return blockedGate({ ...slotWait, blocked: slotlessBlockReason(childEnv, spawn) });
    return slotBusyGate(slotWait);
  };
  const complete = (status, outcome, seconds = null) => {
    if (!readingComplete) {
      readingComplete = true;
      // In an armed push this is the last line of each gate. It counts the lines before it and repeats what the hook
      // must not miss, so that the hook sees when one of them is lost.
      if (armedRecord(env)) {
        try { appendPushRecord(env[PUSH_RECORD_ENV], 'done', project.name, { outcome, ...inRecord }); } catch { /* then the hook runs every gate in full */ }
      }
      const elapsed = Number(clock() - readingStarted) / 1e9;
      const executing = seconds === null
        ? Math.max(0, elapsed - finiteSeconds(reading.leaseWaitedSeconds) - finiteSeconds(reading.waitedSeconds))
        : seconds;
      emitGateReading({
        ...reading,
        outcome,
        status: outcome === 'skipped' ? 'none' : (status === 0 ? 'green' : 'red'),
        synthesized: false,
        seconds: executing,
        endedAt: rfc3339(wallClock()),
      }, { env, collector: readingCollector });
    }
    return status;
  };

  if (recipe) {
    if (project.run.kind === 'attested') {
      process.stderr.write(`gate ${project.name}: an attested project has no local recipe to run\n`);
      reading.key = 'none: an attested project has no alternate local recipe';
      return complete(2, 'skipped');
    }
    reading.key = `none: alternate recipe ${recipe} has no gate closure key`;
    write(`\n[gate] ${project.name} (${project.dir}) — recipe ${recipe}\n`);
    const slotAttempt = newSlotWaitAttempt();
    const recipeEnv = gateRunEnv(slotAttempt.path);
    if (recipeEnv[ENVELOPE_REFUSED_ENV]) {
      collectSlotWait(slotAttempt);
      return envelopeRefusedGate(recipeEnv[ENVELOPE_REFUSED_ENV]);
    }
    const observed = eprObservation({ env: recipeEnv });
    recipeEnv[DEVICE_EPR_READS_ENV] = observed.path;
    const ran = gateSpawn(project, 'bash', [resolve(root, 'genesis/orchestrator/run-local-gate.sh'), ...slotAttempt.argv], {
      cwd: root,
      stdio: 'inherit',
      env: recipeEnv,
    }, { spawn, env, tap });
    delete recipeEnv[DEVICE_EPR_READS_ENV];
    let status = ran.result.status ?? 1;
    const red = eprObservationRed(project, observed.collect(), { material: null, root, commit: env.GATE_COMMIT || 'HEAD', spawn, env });
    if (red) { write(`[gate] ${project.name} RED: ${red}\n`); status = status || 1; }
    const slotWait = collectSlotWait(slotAttempt);
    if (status === GATE_SLOT_BUSY_EXIT) return notRunGate(slotWait, recipeEnv);
    emitSlotWaitReading(slotWait, 'ran');
    return complete(status, 'ran');
  }

  if (project.run.kind === 'attested') {
    // No local recipe: the pinned commit's own upstream attestation is the gate.
    // Never reaches run-local-gate.sh (which keeps refusing unknown kinds).
    write(`\n[gate] ${project.name} (${project.dir}) — attested, no local recipe\n`);
    reading.key = 'none: attested project has no local closure key';
    liveEvent(env, { kind: 'gate-start', project: project.name, attested: true });
    // A run that is asked for its result names the commit whose pin it read, so it reads the pin of that commit by its id.
    const headNow = () => {
      const head = spawn('git', ['-C', root, 'rev-parse', '--verify', '--quiet', 'HEAD'], { encoding: 'utf8', timeout: 10_000, env: scrubbedGitEnv(env) });
      return (head?.status === 0 && head.stdout.trim()) || null;
    };
    const pinCommit = env.GATE_SAMPLE_RESULT ? headNow() : null;
    const attestedStatus = runAttested(project, {
      root,
      env,
      spawn,
      ...(pinCommit && { commit: pinCommit }),
      log: line => write(`${line}\n`),
    });
    if (env.GATE_SAMPLE_RESULT) {
      const head = headNow();
      writeSampleResult(env, { project: project.name, commit: pinCommit, closure: null, executed: false,
        status: attestedStatus === CLAIMED_EXIT_CODE ? 0 : attestedStatus,
        moved: head === pinCommit ? null : `HEAD is ${head ? head.slice(0, 9) : 'unreadable'}, not the commit whose pin was read`,
        recordable: false, reason: pinCommit ? 'an attested gate runs no recipe here' : 'HEAD could not be read before the pin' });
    }
    if (attestedStatus === CLAIMED_EXIT_CODE) {
      // Claimed is admitted for landing until the debt-aware landing plane exists, but it is
      // not a pass. In particular, do not emit an exit-0 gate verdict: live-run harvest treats
      // those as green, and ordinary closure evidence must never become reusable from a claim.
      write(`[gate] ${project.name}: claimed (admitted with debt; no green evidence)\n`);
      return complete(0, 'ran');
    }
    liveEvent(env, { kind: 'gate-verdict', project: project.name, verdict: { exit: attestedStatus, seconds: 0 } });
    return complete(attestedStatus, 'ran');
  }

  write(`\n[gate] ${project.name} (${project.dir})\n`);
  if (!cycleRowsByRoot.has(root)) {
    // Main and sibling sidecars may share copied rows. Keep their append order and
    // deduplicate through the union, while distinguishing unknown from empty history.
    const union = readCycleUnion(root);
    cycleRowsByRoot.set(root, union.readableLedgers ? union.rows : null);
  }
  const rows = cycleRowsByRoot.get(root);
  let costDecision = null;
  if (rows !== null) {
    let subjectFallback = null;
    try {
      const subject = subjectFor(project, root);
      const shared = [...loadGateRegistry(root).values()].some(other =>
        other.name !== project.name && subjectFor(other, root) === subject);
      if (!shared) subjectFallback = subject;
    } catch { /* Without the registry, only explicitly named project rows are safe. */ }
    costDecision = costLineAndDefer(project, { rows, subjectFallback, env });
    write(`${costDecision.line}\n`);
  }
  const childEnv = gateRunEnv();
  delete childEnv.GATE_ARK_INPUT; // Only the native Task supplies a restored input.
  let started = clock();
  const cycleEnv = { ...env, ...cargoEnvOf(childEnv) };
  const cycleDeps = {
    root,
    measuresPath: resolve(root, '.claude/epr-meta/measures.yaml'),
    ledgerPath: architectureLedgerPath(root),
    runEpr: eprArgs => spawn(env.EPR_BIN || 'epr', eprArgs, { cwd: root, stdio: 'ignore', timeout: 30000 }).status,
    print: line => write(`${line}\n`),
    now: () => new Date().toISOString().replace(/\.\d+Z$/, 'Z'),
  };
  if (costDecision?.defer) {
    write(`[gate] ${project.name} deferred to CI: ${costDecision.why}\n`);
    reading.key = `none: deferred before closure evidence — ${oneLine(costDecision.why)}`;
    const seconds = Number(clock() - started) / 1e9;
    writeSampleResult(env, { project: project.name, commit: null, closure: null,
      executed: false, status: 0, reason: `deferred: ${oneLine(costDecision.why)}` });
    if (recordCycleTime) recordCycle(project, seconds, 0, { ...cycleEnv, GATE_RUN_KIND: 'deferred' }, cycleDeps);
    liveEvent(env, { kind: 'gate-verdict', project: project.name, verdict: { exit: 0, seconds: 0, deferred: true } });
    return complete(0, 'skipped');
  }
  if (childEnv[ENVELOPE_REFUSED_ENV]) return envelopeRefusedGate(childEnv[ENVELOPE_REFUSED_ENV]);

  // Explicit crate gates carry the same style floor as changed-project selection.
  liveEvent(env, { kind: 'gate-start', project: project.name });
  if (project.run.cargo && project.name !== 'rust-style') {
    const styleArgs = [resolve(root, 'genesis/orchestrator/rust-style.sh'), '--scope', project.dir];
    if (env.GATE_COMMIT) styleArgs.push('--head', env.GATE_COMMIT);
    const styleEnv = gateChildEnv(project, env, root);
    const styleObserved = eprObservation({ env: styleEnv });
    // CD-rust-style-once: within one run (STYLE_ONCE_ENV, one directory per push or `just gate`) the
    // comparison for one baseline, tree, scope and checker is computed once and read by later gates.
    // A result that is missing or does not match its key is computed here, never passed.
    const onceDir = env[STYLE_ONCE_ENV] || null;
    const once = onceDir
      ? styleComparisonKey({ root, env, childEnv: styleEnv, scope: project.dir, args: styleArgs.slice(1), spawn })
      : null;
    const onceName = once?.key
      ? `${once.id.slice(0, 12)} (baseline ${once.key.base.slice(0, 12)}, tree ${once.key.tree.slice(0, 12)}, scope ${once.key.scope})`
      : '';
    const shared = once?.key ? readStyleResult(onceDir, once) : null;
    let styleRun, styleTapped = null, observed;
    if (shared) {
      write(`[gate] ${project.name} rust-style: read comparison ${onceName} computed by ${shared.computedBy} in this run; not rescanned\n`);
      write(shared.stdout);
      warn(shared.stderr);
      // The reads were the comparison's; which of them count is this gate's own store and declaration.
      styleObserved.collect(); // removes its unused record; its `own` was resolved from this gate's env
      observed = { reads: shared.observation.reads, own: styleObserved.own ?? null };
      styleRun = { status: shared.status };
    } else {
      const capture = Boolean(once?.key);
      ({ result: styleRun, tapped: styleTapped } = gateSpawn(project, 'bash', styleArgs, {
        cwd: root, stdio: 'inherit', env: { ...styleEnv, [DEVICE_EPR_READS_ENV]: styleObserved.path },
      }, { spawn, env, tap, capture }));
      if (capture) {
        write(String(styleRun.stdout ?? ''));
        warn(String(styleRun.stderr ?? ''));
      }
      observed = styleObserved.collect();
      if (once && !styleTapped?.stopped) {
        let why = once.why;
        if (capture) {
          // The key is read again after the scan, so a baseline or tree that moved during it is not
          // written under the name it had before.
          const after = styleComparisonKey({ root, env, childEnv: styleEnv, scope: project.dir, args: styleArgs.slice(1), spawn });
          if (after.id !== once.id) why = after.key ? 'its baseline or tree moved during the scan' : after.why;
          else if (styleRun.signal || !writeStyleResult(onceDir, once, {
            status: styleRun.status, observation: observed, stdout: String(styleRun.stdout ?? ''),
            stderr: String(styleRun.stderr ?? ''), computedBy: project.name,
          })) why = 'only a measured green or red with a readable observation is shared';
          else why = null;
        }
        write(why
          ? `[gate] ${project.name} rust-style: comparison not shared (${why})\n`
          : `[gate] ${project.name} rust-style: computed comparison ${onceName}; later cargo gates of this run with this scope read it\n`);
      }
    }
    const styleRed = eprObservationRed(project, observed, { material: null, root, commit: env.GATE_COMMIT || 'HEAD', spawn, env });
    if (styleRed) write(`[gate] ${project.name} rust-style RED: ${styleRed}\n`);
    const style = styleRed ? { ...styleRun, status: styleRun.status || 1 } : styleRun;
    if (styleTapped?.stopped) return stoppedGate(styleTapped.stopped, 'rust-style');
    if (env.GATE_COMMIT && (preparedStyle || env.GATE_RUST_STYLE_SHADOW_REPORT)) {
      reportPreparedRustStyle(project, style.status, { root, env, preparedStyle, write });
    }
    if (style.status !== 0) {
      liveEvent(env, { kind: 'gate-verdict', project: project.name, step: 'rust-style', verdict: { exit: style.status || 2, seconds: 0 } });
      reading.key = 'none: rust-style preflight failed before closure evidence';
      writeSampleResult(env, { project: project.name, commit: null, closure: null,
        executed: false, status: style.status || 2, reason: 'rust-style preflight failed' });
      return complete(style.status || 2, 'ran');
    }
  }

  // A selection belongs to this project and this push, never to the caller's environment.
  delete childEnv.GATE_CARGO_PACKAGES;
  const narrowProjects = loadPoolPolicy(root).gate_narrow?.projects;
  const crateShadowEligible = Array.isArray(narrowProjects) && narrowProjects.includes(project.name);
  const shadowBudget = crateShadowBudget(env, clock);
  const crateShadowState = { dropped: false };
  const readsCache = new Map();
  // The repository listing every member scan reads is taken once, through the budget (its git
  // subprocess gets the remaining time as its timeout), instead of once per member, unbounded.
  let repositoryListing = null;
  const listRepository = listRoot => {
    if (repositoryListing) return repositoryListing;
    const result = shadowBudget.spawn(spawn, 'read set', 'git',
      ['ls-files', '-z', '--cached', '--others', '--exclude-standard', '--', '*.rs'],
      { cwd: listRoot, encoding: 'utf8', maxBuffer: 16 * 1024 * 1024 });
    if (result?.status !== 0) {
      throw new Error(result?.error?.message || String(result?.stderr || '') || 'git ls-files failed');
    }
    repositoryListing = [...new Set(String(result.stdout || '').split('\0').filter(Boolean))];
    return repositoryListing;
  };
  let unresolvedCrateReads = false;
  const memberReads = dir => {
    shadowBudget.check('read set');
    if (!readsCache.has(dir)) {
      const audit = readsOf ? null : readSet({ root, project, sources: [`${dir}/**`], listFiles: listRepository });
      if (audit?.unresolved.length) unresolvedCrateReads = true;
      const reads = readsOf ? readsOf(dir) : audit.paths;
      shadowBudget.check('read set');
      readsCache.set(dir, reads);
    }
    return readsCache.get(dir);
  };
  let narrowMetadata = null;
  const crateShadowDiscoveryStarted = clock();
  shadowBudget.begin();
  if (crateShadowEligible) {
    const mode = ['off', 'shadow', 'on'].includes(env.GATE_NARROW) ? env.GATE_NARROW : 'shadow';
    // `on` is refused until gate evidence keys a per-package verdict: the evidence store keys the
    // whole project closure, so a narrowed run's green would be recorded as the verdict of every
    // member it never ran (table 2, 2026-11-24). Refused before any evidence lookup, recipe or
    // record, so nothing narrowed can be reused or recorded.
    if (mode === 'on') {
      write(`[gate] ${project.name} REFUSED GATE_NARROW=on: gate evidence has no per-package verdict key yet, so a narrowed green would stand for the whole workspace; run with GATE_NARROW=shadow (the default) or off\n`);
      return 2;
    }
    let selection = { packages: null, why: 'no push base' };
    let files = null;
    if (env.GATE_NARROW_BASE === 'ok' && env.GATE_CHANGED_FILES) {
      try { files = readFileSync(env.GATE_CHANGED_FILES, 'utf8').split('\n').filter(Boolean); }
      catch { /* An unreadable push range must keep the full workspace. */ }
    }
    const workspaceDir = cargo.workspace || project.dir;
    if ((files && mode !== 'off') || env.GATE_READING !== 'off') {
      try {
        const metadataEnv = { ...childEnv, ...cargoEnvOf(childEnv), RUSTC_WRAPPER: '' };
        delete metadataEnv.CARGO_TARGET_DIR;
        if (Object.hasOwn(cargo, 'rustflags')) metadataEnv.RUSTFLAGS = cargo.rustflags;
        narrowMetadata = loadMetadata({ root, workspaceDir,
          spawn: (command, argv, options) => shadowBudget.spawn(
            spawn, 'metadata', command, argv, { ...options, env: metadataEnv },
          ),
        });
        shadowBudget.check('metadata');
      } catch (error) {
        if (error instanceof ShadowBudgetExhausted) {
          dropCrateShadow(project.name, error, crateShadowState, write);
        }
        // A telemetry discovery miss keeps the full workspace and emits no crate rows.
      }
    }
    if (files && mode === 'off') selection.why = 'narrowing disabled';
    else if (files) {
      try {
        if (narrowMetadata) shadowBudget.check('affected packages');
        selection = affectedPackages({ root, workspaceDir, files, metadata: narrowMetadata,
          readsOf: memberReads,
        });
        if (narrowMetadata) shadowBudget.check('affected packages');
      } catch (error) {
        if (error instanceof ShadowBudgetExhausted) {
          dropCrateShadow(project.name, error, crateShadowState, write);
        }
        selection = { packages: null, why: `narrowing unavailable (${String(error?.message || error).split('\n')[0]})` };
      }
    }
    const { packages, why } = selection;
    write(`[gate] ${project.name} narrow (${mode}): ${packages === null
      ? `full workspace — ${why}`
      : `${packages.join(' ')} (${packages.length} of ${narrowMetadata.workspace_members.length} members)`}\n`);
  }
  shadowBudget.end();
  started += clock() - crateShadowDiscoveryStarted;
  // Evidence by input closure (gate-evidence.mjs): has THIS closure — the step's declared
  // input bytes at the pushed commit, the recipe, the resolved cargo env — already been
  // gated, by whom, and when? Reuse requires an audited project and either this workspace's
  // signer or an admitted sibling verdict under D5's stricter fences.
  // The gated commit is resolved once to a full sha, and evidence, reuse, recording and
  // publication all name it: GATE_COMMIT is the commit being pushed (pre-push exports it), and
  // `just gate` asks about HEAD. Fail-open: an exception in the evidence lookup is one line.
  const revParse = rev => {
    const r = spawn('git', ['rev-parse', '--verify', '--quiet', `${rev}^{commit}`], { cwd: root, encoding: 'utf8' });
    const sha = r?.status === 0 ? String(r.stdout || '').trim() : '';
    return /^[0-9a-f]{40,64}$/.test(sha) ? sha : null;
  };
  const marksWithin = () => writesWithin({ root, env, spawn }, { clock: () => Number(clock()) / 1e6 });
  const headSha = revParse('HEAD');
  const pushed = (env.GATE_COMMIT || '').trim();
  const gateCommit = pushed ? (revParse(pushed) || pushed) : (headSha || 'HEAD');
  delete childEnv.GATE_TS_COMMIT;
  delete childEnv.GATE_TREE_COMMIT;
  delete childEnv.GATE_TREE_CARRIED;
  if (carried && project.name === 'orchestrator-tree') {
    childEnv.GATE_TREE_CARRIED = '1';
    childEnv.GATE_TREE_COMMIT = gateCommit;
  }
  // The run's input class (gate-inputs.mjs), read by this key and its reuse selector.
  // Resolving it (a probe at most once per push) is taken out of the gate's timed span.
  const policyStarted = clock();
  const inputsLine = line => write(`${line}\n`);
  let inputs = inputsPolicy;
  try {
    inputs ||= resolveGateInputs({ env: childEnv, britBin: resolveBin('brit', ['BRIT_BIN'], childEnv), spawn, log: inputsLine });
  } catch {
    inputs = null;
  }
  started += clock() - policyStarted;
  let evidence = { line: 'unavailable (evidence lookup threw)' };
  try {
    evidence = gateEvidence(project, { env: childEnv, root, commit: gateCommit, cargoEnv: cargoEnvOf(childEnv), spawn, warn, inputs });
  } catch (error) {
    evidence = { line: `unavailable (${String(error?.message || error).split('\n')[0]})` };
  }
  Object.assign(reading, keyReading(evidence));
  const inputsClass = inputs?.cls ?? LEGACY_ALL;
  write(`[gate] ${project.name} evidence: ${evidence.line}\n`);
  // GATE_READ_SHADOW (default on): after this gate's seconds, evidence and cycle are recorded,
  // compare its canonical closure at the integration base and gated commit under two proposed
  // audit fixes. One GATE_READ_SHADOW_BUDGET_MS budget (default 15000) belongs to the hook push
  // when its ledger is set, otherwise to this runner invocation; every subprocess, including suite
  // inventory recomputation, receives the remaining bound. The comparison decides nothing. Neither
  // fix may decide until proof covers
  // #[path]-included dependency tests/** support, format! joins with variable suffixes, absent
  // paths, and eprfs running and blocking on this same push.
  if (env.GATE_READ_SHADOW !== 'off' && evidence.key && evidence.material) {
    let scopeKnown = false;
    try { scopeKnown = ['paths', 'tree'].includes(JSON.parse(evidence.material).reads?.scope); } catch { /* no shadow */ }
    if (scopeKnown) {
      runReadShadow = (outcome, status) => {
        const readShadowState = { dropped: false };
        sharedReadShadowBudget ||= readShadowPushBudget(env, clock);
        let shadowStarted = false;
        let spentBefore = 0;
        try {
          sharedReadShadowBudget.check('read-shadow');
          spentBefore = sharedReadShadowBudget.spentMs();
          sharedReadShadowBudget.begin();
          shadowStarted = true;
          const bounded = (command, args, options) => sharedReadShadowBudget.spawn(
            spawn, 'read-shadow', command, args, options,
          );
          const { base } = touchedProcessSteps(project, { root, gateCommit, spawn: bounded });
          if (base) {
            sharedReadShadowBudget.check('read-shadow');
            readShadow = readShadowOf(project, evidence, {
              root, base, commit: gateCommit, env: childEnv, cargoEnv: cargoEnvOf(childEnv),
              spawn: bounded, inputs, clock, reportTimings: true,
              check: phase => sharedReadShadowBudget.check(phase || 'read-shadow traversal'),
            });
            sharedReadShadowBudget.check('read-shadow');
            if (readShadow) {
              write(`${readShadow.line}\n`);
              emitReadShadowRows(outcome, status);
            }
          }
        } catch (error) {
          dropReadShadow(project.name, error, readShadowState, write);
          readShadow = null;
        } finally {
          if (shadowStarted) {
            sharedReadShadowBudget.end();
            sharedReadShadowBudget.recordSpent(sharedReadShadowBudget.spentMs() - spentBefore);
          }
        }
      };
    }
  }
  // Shadow only (gate-recipe-key.mjs): whether a justfile edit since the integration base left this
  // root-just gate's recipe closure unchanged. It reads `evidence.material` and changes nothing the
  // reuse decision, the key or the record below reads; GATE_RECIPE_KEY=off silences it.
  // Its own span is taken out of the gate's timed span, so the durations recorded below (verdict
  // JSON, --duration-ms, the cycle row) are what they are with the shadow off.
  const shadowStarted = clock();
  try {
    const shadow = recipeKeyShadow(project, { root, commit: gateCommit, material: evidence.material,
      dirty: pushed && gateCommit !== headSha ? true : evidence.dirty, env, spawn });
    if (shadow) write(`[gate] ${project.name} recipe-key (shadow): ${shadow}\n`);
  } catch { /* a shadow is never a red */ }
  started += clock() - shadowStarted;
  // The recipe tests this checkout; a gated commit that is not its HEAD is neither reusable nor
  // recorded, on every entry path (pre-push also says so with GATE_EVIDENCE_RECORD=0).
  if (pushed && gateCommit !== headSha) {
    write(`[gate] ${project.name}: the gated commit ${String(gateCommit).slice(0, 9)} is not this checkout's HEAD ${String(headSha).slice(0, 9)}; not reusable, and nothing is recorded\n`);
    evidence = { ...evidence, dirty: true };
  }
  const enabled = loadPoolPolicy(root).gate_reuse?.projects;
  // The signer is asked of the binary gateEvidence resolved from childEnv, never one from process.env.
  const signerOptions = { env: childEnv, buildRefBin: evidence.buildRefBin };
  const taskOn = recording && taskEnabled(project, env);
  const selfId = (taskOn || env.GATE_EVIDENCE === 'reuse') ? selfAgentId(root, spawn, signerOptions) : null;
  const reuseContext = {
    mode: env.GATE_EVIDENCE,
    enabled: Array.isArray(enabled) && enabled.includes(project.name),
    selfId: env.GATE_EVIDENCE === 'reuse' ? selfId : null,
    selectorCheck: reuseSelector(project, gateCommit, { root, env: childEnv, spawn, inputs: inputsClass }),
  };
  // Sibling carries and the local signing identity are device reads. Session
  // observations above continue to use the session's epr.
  const readDevice = (args, options, cwd = root) => spawn(deviceEpr({ env }), args, { ...options, cwd, env });
  const carry = recording
    ? landerWait({ intent: env.GATE_LANDING_INTENT, project: project.name, closure: evidence.key,
      mode: env.GATE_CARRY_WAIT || 'shadow', ownStopAt: env.GATE_LANDING_STOP_AT, deps: {
        exec: (args, options) => readDevice(args, options),
        now: () => Date.now() / 1000, monotonic: () => Number(clock()) / 1e9,
        sleep: seconds => Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, seconds * 1000),
        log: line => write(`[gate] ${project.name} carry: ${line}\n`),
        verdict: () => siblingVerdicts(project, evidence.key, { root, env, spawn }).candidates,
      } })
    : { waitedS: 0 };
  reading.leaseWaitedSeconds = carry.waitedS;
  // One admission decision for both run modes (decideReuse); ark is then asked only to run.
  const gradeOn = gradeMode(env) !== 'off' && Boolean(evidence.key);
  const fenceScopeOn = fenceScopeMode(env) !== 'off' && Boolean(evidence.key);
  let observedSiblings = null;
  // GATE_CARRY_ADMIT=on-own|on|shadow|off (default shadow; read once here, per gate): the lander's
  // grant check (gate-grant.mjs, whose header holds the table of which value does what on which
  // path). It is asked only after every other check has accepted a green: a SIBLING green
  // (`--device`, the did `epr peer verdicts` named) or this workspace's OWN green (`--own`, after the
  // fresh read). A print-only ask (`shadow` on both paths; `on` on the own path) prints
  // `[gate] <project> admit (shadow[, own]): admit|refuse <reason> [<ms> ms]` inside the admit
  // shadow's OWN budget (own asks 1 s each, 2 s per gate process; the first sibling ask 12 s outside
  // that total; gate-grant.mjs ADMIT_SHADOW_BUDGET), never the budget the
  // read-shadow and Jenkins shadow share (a spent budget, or an epr that predates the command, is
  // one stop line per process and no more asks); its span is taken out of the gate's timed span, and the
  // decision is unchanged. An enforced ask (`on` and `on-own` on the sibling path, `on-own` on the own
  // path) has its own 20 s bound (CARRY_ADMIT_TIMEOUT_MS) and no budget: the green stands in only when the
  // command admits, and a refusal or an unreadable answer runs the gate with `evidence: not reused:
  // <sibling|own> green not admitted (<reason>)`. `off` asks nothing. `on-own` is not the default: it
  // waits for the carrier's record writer on every lander and a second-device run.
  const carryAdmit = carryAdmitMode(env);
  const askAdmission = (row, run, own) => grantAdmission({
    root, project: project.name, closure: evidence.key, commit: row.commit,
    ...(own ? { own: true } : { device: row.device }), env, spawn: run,
  });
  const shadowAsk = own => row => {
    // Print-only: the admit shadow's OWN budget (gate-grant.mjs shadowAdmission), never the shared
    // read-shadow budget; its span is taken out of the gate's timed span.
    const spanStart = clock();
    try {
      return shadowAdmission({
        // The runner's clock (hrtime in ns, injected by tests), read as milliseconds.
        project: project.name, own, env, write, now: () => Number(clock()) / 1e6,
        ask: timeout => grantAdmission({
          root, project: project.name, closure: evidence.key, commit: row.commit,
          ...(own ? { own: true } : { device: row.device }), env, spawn, timeout,
        }),
      });
    } finally {
      started += clock() - spanStart;
    }
  };
  const asker = own => {
    if (own ? enforcesOwn(carryAdmit) : enforcesSibling(carryAdmit)) return row => askAdmission(row, spawn, own);
    if (own ? shadowsOwn(carryAdmit) : shadowsSibling(carryAdmit)) return shadowAsk(own);
    return null;
  };
  const admitSibling = asker(false);
  const admitOwn = asker(true);
  // What this device's own native Task for this gate would be keyed on: the pair a sibling's signed
  // derivation must name before it stands in as Computed. Asked only when a typed row is a
  // candidate, once; it prepares a Task spec (a source view and `ark task spec`) and runs nothing.
  let expectedDerivation;
  const expectDerivation = () => {
    if (expectedDerivation !== undefined) return expectedDerivation;
    if (project.name === CORPUS) {
      try { return expectedDerivation = { driver: receiptDriver(root, CORPUS), closure: evidence.key }; }
      catch (error) { return expectedDerivation = { why: error.message }; }
    }
    if (!taskOn || sourceViewMode(env) !== 'on') {
      expectedDerivation = { why: 'this gate does not run as a native source-view Task here' };
      return expectedDerivation;
    }
    try {
      const prepared = prepareTask(project, {
        root, env, childEnv: {}, args, evidence, spawn, device: selfId, write: () => {},
        reuse: { mode: null, enabled: false, selfId: null, dirty: evidence.dirty ?? null, commit: gateCommit },
      });
      const pair = prepared?.derivation;
      expectedDerivation = prepared?.why ? { why: prepared.why }
        : prepared?.nativeRun && typeof pair?.method === 'string' && typeof pair?.input === 'string'
          ? { method: pair.method, input: pair.input }
          : { why: 'the prepared Task is not a native source-view Task' };
    } catch (error) {
      expectedDerivation = { why: String(error?.message || error) };
    }
    return expectedDerivation;
  };
  let peerReader;
  let siblingRows = [];
  let freshRows = null;
  // What the live fence was told of each merge base, for the shadow. The first answer is the one: the fence
  // names its ranges before anything else in decideReuse asks Git.
  const liveBases = new Map();
  const observeReader = (command, args, options) => {
    if (args[0] === 'peer' && args[1] === 'verdicts') peerReader = command;
    const answer = spawn(command, args, options);
    if (command === 'git' && args[0] === 'merge-base' && !liveBases.has(args.join(' '))) liveBases.set(args.join(' '), answer);
    return answer;
  };
  const conflicts = conflictsMode(env);
  if (conflicts !== 'off') {
    try { for (const line of newsLines(readState(landingDir(root, spawn)), { mode: conflicts, project: project.name })) write(`[late-news] ${line}\n`); }
    catch { /* no shared Git folder, no late news */ }
  }
  // The hook's record of this push (gate-push-record.mjs): what a sibling's green was reused on.
  const pushRecord = conflicts === 'off' ? null : env[PUSH_RECORD_ENV] || null;
  let known = null;
  const guard = conflictsFor(evidence.key, { root, env, spawn, say: line => write(`[gate] ${project.name} evidence: ${line}\n`) });
  // GATE_FENCE_SCOPE=on (off without the hook's word and the key at the destination): a green that today's fence
  // keeps out for a governance change may stand in after a reading of its own.
  const live = evidence.key ? fenceLive({ env, head: gateCommit, root, spawn }) : null;
  inRecord.closure = evidence.key || null;
  // One failed read ends the rule for the push: the hook then runs in full what it let in before. Without the
  // line it would not, and a record that is gone makes it run every gate.
  const failed = why => {
    live.closed = true;
    inRecord.unread = true;
    try { recordLine('unread', { why: oneLine(why) }); } catch {
      try { rmSync(pushRecord, { force: true }); } catch { /* it is no file, and the hook sees that too */ }
    }
    write(`[gate] ${project.name} fence-scope (live): a read failed (${oneLine(why)}); no gate of this push stands in by the live rule\n`);
  };
  if (live && !live.mode) failed(live.why);
  // The native answer names the changed paths of the shared judge and of the code that checks signatures and grants.
  // It is the hook's, about this push; without one nothing says that no such code was changed.
  const wide = () => {
    const { answer, why } = readFenceFile(env);
    const cause = why ?? ([answer.candidate, answer.destination, answer.ref].join() === [gateCommit, live.tip, 'refs/heads/dev'].join() ? null : 'it is about another push');
    if (cause) { failed(`native answer: ${cause}`); return { changed: true, why: `native answer: ${cause}` }; }
    if (['destination', 'table'].includes(answer.step)) return { changed: true, why: answer.why };
    const [path] = [answer.judge, answer.verifier, answer.grant].flat();
    return path ? { changed: true, why: `the push changes what every gate's reuse rests on: ${path}` } : null;
  };
  const worth = row => row.success === true && Number(row.seconds) >= FENCE_WORTH_S;
  let liveReading = null;
  const letIn = candidates => {
    // A typed row has its own binding, which needs a prepared Task. A short run costs less than a reading.
    if (live.closed || live.askedMs >= FENCE_ASKED_MS || candidates.some(typedCandidate) || !candidates.some(worth)) return null;
    const asked = clock();
    liveReading = readFence(project, evidence, {
      root, env, childEnv, spawn, wallClock, head: gateCommit, candidates, live: true,
      reuseContext, inputsClass, selfId, fenceInventoryAt, peerReader, liveBases, nativeTask: false,
      takeBudget: () => crateShadowBudget({ GATE_CRATE_SHADOW_BUDGET_MS: FENCE_LIVE_MS }, clock),
    });
    const { result, row, unread } = liveReading;
    write(fenceScopeLine(project.name, result));
    if (unread) failed(result.reason);
    const admitted = row && worth(row) ? row : null;
    if (!unread && !admitted) {
      try { recordLine('asked', { ms: Math.round(Number(clock() - asked) / 1e6) }); } catch { /* the next gate may ask once more */ }
    }
    started += clock() - asked;
    return admitted;
  };
  const basisOf = ({ row, independence, via }) => {
    const policy = spawn('git', ['-C', root, 'rev-parse', '--verify', '--quiet', `${gateCommit}:${POOL_POLICY}`], { encoding: 'utf8', timeout: 10_000 });
    const { reader, note, signer, rosterRow } = liveReading?.result ?? {};
    // The signer's answer was read under the roster of before the rows. It says nothing about another one.
    if (via === 'fence' && known.roster !== rosterDigest(deviceRoot(root, spawn))) throw new Error('the roster changed after the records were read');
    return reuseBasis({
      project: project.name, closure: evidence.key, commit: gateCommit, ...known,
      row: independence === 'sibling' ? row : { device: null, project: project.name, closure: evidence.key, commit: row.commit,
        observedAt: row.attestation.builtAt, seconds: finiteSeconds(row.attestation.buildDurationMs) / 1000, success: true },
      policy: policy?.status === 0 ? policy.stdout.trim() : null,
      ...(via === 'fence' ? { rule: 'fence', fence: { nativeSha256: env.GATE_FENCE_ANSWER_SHA256, reader, note, signer, rosterRow } } : {}),
    });
  };
  let decision = decideReuse(project, evidence, reuseContext, {
    root, env, spawn: fenceScopeOn ? observeReader : spawn, carryAdmit, admitSibling, admitOwn, expectDerivation,
    observe: read => {
      siblingRows = read.candidates;
      if (gradeOn || fenceScopeOn) observedSiblings = read;
    },
    observeRows: fenceScopeOn ? rows => { freshRows = rows; } : null,
    observeView: pushRecord ? seen => { known = { ...seen, roster: rosterDigest(deviceRoot(root, spawn)) }; } : null,
    conflicts: guard, fence: live && { failed, row: letIn, wide },
  });
  // A green that the live rule lets in, and every green of a proving push, is written down before it stands in:
  // the hook runs in full what is written there, and what is not written there it could not take back. Where the
  // mode could not be read the push may be a proving one.
  const written = decision.reuse && live && (decision.via === 'fence' || live.mode !== 'on');
  if (written) {
    try {
      recordLine(live.mode === 'on' ? 'admitted' : 'prove', basisOf(decision));
    } catch (error) {
      decision = { reuse: false, why: `its basis is not in the push record (${oneLine(error?.message || error)})` };
    }
  }
  // A green row whose signed note says red. Anyone who relays the row can sign such a note, so this
  // is a warning that names the signing key, not proof. Only GATE_CONFLICTS=on lets it change the
  // decision above, until this device has run the closure. The cause quotes the note, so it prints as
  // one quoted string.
  for (const row of siblingRows) {
    if (row.success === true && signedBuildRefusal(row)?.startsWith('signed-red')) {
      write(`[gate] ${project.name} evidence: WARNING: a sibling's green row carries a signed build note that says red (device ${row.device}, commit ${row.commit}): ${JSON.stringify(oneLine(row.signedBuildRefused))}. A signature shows which key signed, not whose key it is. ${conflicts === 'on'
        ? 'It does not stand in; after a green run of this closure here only this device\'s own green does' : 'The reuse decision does not read this; treat this green as unproven'}\n`);
    }
  }
  // What a run of this gate answers: the conflicts that are known now, before it.
  const answerable = guard?.mode === 'on' && !decision.reuse ? guard.open(siblingRows) : [];
  // A signed red that nothing but this gate has verified: its first mark is written before the run, or a run that is
  // killed would take the knowledge along. The decision stands whether it can be written or not.
  const unmarked = answerable.length && !carried ? guard.unmarked(siblingRows) : [];
  if (unmarked.length) {
    const writing = clock(), within = marksWithin();
    let failed = recording ? null : 'recording is off: GATE_RECORD=off';
    for (const key of failed ? [] : unmarked) {
      const mark = writeMark({ key, outcome: 'unknown', commit: gateCommit, runId: verdictRunId() }, within());
      if (!mark.ok) { failed = mark.why; break; }
    }
    if (failed) write(`[gate] ${project.name} evidence: a signed note that says red is verified and could not be marked before this run (${failed}); if the run leaves no answer either, a later push may not know of it\n`);
    started += clock() - writing;
  }
  // The reason a reuse was declined, said the moment it is decided and under the evidence line's
  // own name, so a reader of `evidence: miss` finds the why beside it (arrival backlog row 101).
  // The decision above is untouched, and the `not reused:` line where the gate starts is kept.
  if (env.GATE_EVIDENCE === 'reuse' && !decision.reuse) {
    write(`[gate] ${project.name} evidence: not reused: ${oneLine(decision.why)}${admitTook(decision)}\n`);
    // No device holds a verdict for this key: the one miss another Node version can explain.
    const nodeNote = reuseContext.enabled && !evidence.rows?.length && !siblingRows.length ? nodeVersionNote(evidence.material, root) : null;
    if (nodeNote) write(`[gate] ${project.name} evidence: ${nodeNote}\n`);
  }
  // The decision is final. Exclude the observation from recorded gate time.
  if (jenkinsShadowMode(env) === 'shadow' && evidence.key) {
    const observedAt = clock();
    sharedReadShadowBudget ||= readShadowPushBudget(env, clock);
    write(jenkinsLine({ root, project, commit: gateCommit, evidence, spawn, env, verifyExecution: verifyJenkinsExecution }, sharedReadShadowBudget));
    started += clock() - observedAt;
  }
  // GATE_FENCE_SCOPE=shadow (default; `off` adds no read, spawn or write; `on` reads it too where the live rule
  // made no reading):
  // beside the already-made reuse decision, apply the proposed per-gate fence and say what it would
  // have done. A cut or failed reading is written and recorded as `unobserved`. It receives only the observer copy decideReuse already exposes. The
  // paid verdict is added to its child gate-reading row only after this gate finishes.
  let fenceScopeReading = liveReading;
  // Grade retains its integration-base diff and budget.
  let modes;
  const withModes = (range, bounded) => {
    if (!range?.base || !range.files.length) return range;
    if (modes === undefined) {
      const raw = bounded('git', ['diff', '--raw', '--no-abbrev', '--no-renames', '-z', range.base, gateCommit], { cwd: root, encoding: 'utf8' });
      modes = raw?.status === 0 ? rawModes(raw.stdout) : null;
    }
    return { ...range, modes };
  };
  const fenceScopeStarted = clock();
  if (liveReading) {
    // The live rule has made this gate's reading.
  } else if (fenceScopeOn && observedSiblings?.error && !observedSiblings.candidates.length) {
    // No row to ask the rule about, and no knowledge that there is none: ledger only.
    fenceScopeReading = { endedAt: wallClock(), seconds: 0,
      result: unobservedFence({ env, head: gateCommit, why: `sibling read (${oneLine(observedSiblings.error.detail)})` }) };
  } else if (fenceScopeOn && observedSiblings?.candidates?.length) {
    try {
      const { result, seconds, endedAt } = readFence(project, evidence, {
        root, env, childEnv, spawn, wallClock, head: gateCommit, candidates: observedSiblings.candidates,
        reuseContext, inputsClass, selfId, fenceInventoryAt, peerReader, liveBases,
        pair: expectedDerivation, nativeTask: taskOn && sourceViewMode(env) === 'on',
        ownStands: decision.reuse && decision.independence !== 'sibling', freshRows: freshRows ?? [],
        takeBudget: () => {
          const settings = { ...env, GATE_READ_SHADOW_BUDGET_MS: env.GATE_FENCE_SCOPE_BUDGET_MS };
          delete settings.GATE_READ_SHADOW_LEDGER;
          if (env.GATE_FENCE_SCOPE_LEDGER) settings.GATE_READ_SHADOW_LEDGER = env.GATE_FENCE_SCOPE_LEDGER;
          return readShadowPushBudget(settings, clock);
        },
      });
      write(fenceScopeLine(project.name, result));
      fenceScopeReading = { result, endedAt, seconds };
    } catch { /* a shadow is never a red */ }
  }
  started += clock() - fenceScopeStarted;
  const fenceScopeRecordState = { dropped: false };
  const recordFenceScope = (outcome, status) => {
    if (!fenceScopeReading) return;
    const { result, endedAt, seconds } = fenceScopeReading;
    if (result.answer === 'proposed-admit') {
      const comparison = outcome !== 'ran' ? 'unpaid' : status === 'green' ? 'match' : 'different';
      write(`[gate] ${project.name} fence comparison: ${comparison}\n`);
    }
    const dropped = error => dropFenceScope(project.name, error, fenceScopeRecordState, write);
    try {
      const row = {
        ...reading, parent: project.name,
        key: evidence.key, keyChanged: 'unknown', outcome, status, synthesized: false,
        waitedSeconds: 0, leaseWaitedSeconds: 0, seconds,
        startedAt: new Date(new Date(endedAt).getTime() - seconds * 1000), endedAt, at: new Date(),
      };
      const step = fenceScopeStep(project.name, result, text => JSON.stringify(gateReadingRow({ ...row, step: text })));
      emitGateReading({ ...row, step }, { env, collector: readingCollector, dropped });
    } catch (error) {
      dropped(error);
    }
  };
  // The gate ended with no verdict to compare (stopped, interrupted, envelope refused, no slot): its own readings
  // stay unwritten as before, and the fence reading already made is kept as a skipped row.
  const withoutVerdict = exit => {
    recordFenceScope('skipped', 'none');
    return exit;
  };
  // GATE_READ_NARROW=shadow (default; `off` adds no read, spawn or write; there is no `on`): beside the
  // real key of a gate that declares elohim/eprfs/device-runtime whole, what its key would be with that
  // crate read as src/** and Cargo.toml, and which files of it the recipe reads that such a key omits
  // (gate-read-narrow.mjs). Called only after `complete`, on its own budget per gate; it writes one line.
  const runNarrow = narrowMode(env) !== 'off' && evidence.key && narrowProject(project, { root }) ? () => {
    const budget = narrowBudget(env, clock);
    let started = false;
    try {
      budget.check('read-narrow');
      budget.begin();
      started = true;
      const reading = narrowReading(project, {
        root, commit: gateCommit, env: childEnv, cargoEnv: cargoEnvOf(childEnv), inputs, expect: evidence.key,
        spawn: (command, args, options) => budget.spawn(spawn, 'read-narrow', command, args, options),
      });
      budget.check('read-narrow');
      write(`${narrowLine(project.name, reading)}\n`);
    } catch (error) {
      write(`${narrowLine(project.name, { why: error?.message || 'unavailable' })}\n`);
    } finally {
      if (started) budget.end();
    }
  } : () => {};
  // GATE_GRADE=shadow (default; `off` adds no read, spawn or write; there is no `on`): after this
  // gate's seconds, evidence and cycle are recorded, say what evidence this device holds for the
  // closure and how it would read under the PROPOSED graded table (gate-grade.mjs). It has its own
  // budget per gate (gradeBudget), so a spent read-shadow budget never leaves a reuse ungraded; every
  // subprocess it starts receives the remaining bound, and an overrun or any failure is one line and no row. It is called only after
  // `complete`, so nothing it does reaches a decision, a record or the exit status.
  const runGrade = gradeOn ? (outcome, status, today) => {
    const gradeState = { dropped: false };
    let gradeStarted = false;
    const budget = gradeBudget(env, clock);
    try {
      budget.check('grade');
      budget.begin();
      gradeStarted = true;
      const bounded = (command, args, options) => budget.spawn(spawn, 'grade', command, args, options);
      const check = () => budget.check('grade');
      const unread = [];
      const range = withModes(pushRange({ root, gateCommit, spawn: bounded }), bounded);
      check();
      // This workspace's key: the one the reuse decision read, else one bounded brit-build-ref call.
      const gradeSelf = selfId ?? selfAgentId(root, bounded, signerOptions);
      check();
      // Sibling verdicts: what the reuse decision read, else one bounded `epr peer verdicts`.
      const siblingRead = observedSiblings
        ?? siblingVerdicts(project, evidence.key, { root, env, spawn: bounded });
      check();
      if (siblingRead.error) unread.push(`sibling verdicts (${oneLine(siblingRead.error.detail)})`);
      const device = deviceRoot(root, bounded);
      check();
      const enriched = gradeEnrichments(device, gradeDeps);
      check();
      if (enriched.unread) unread.push(enriched.unread);
      // A sponsored runner's result: the harvested `ci:<pipeline>` note at the gated commit.
      const carriers = [];
      let pipeline = null;
      try { pipeline = JSON.parse(readFileSync(resolve(root, project.manifestPath), 'utf8')).pipeline || null; } catch { pipeline = null; }
      if (pipeline && evidence.buildRefBin) {
        const note = readCommitNote(`ci:${pipeline}`, gateCommit, { buildRefBin: evidence.buildRefBin, root, spawn: bounded });
        check();
        carriers.push({
          name: 'jenkins', state: note.state, reason: note.reason,
          success: note.node?.success, closure: note.node?.inputsHash,
        });
      }
      // After a run, the rows read before it no longer say what this device holds: one bounded,
      // brit-verified re-read of this closure's rows, so the verdict just recorded is counted from
      // its record and never from this process's own word. A reuse already read them fresh.
      let localRows = evidence.rows || [];
      let localUnverifiable = evidence.unverifiable || [];
      let localMisplaced = evidence.misplaced || [];
      if (outcome === 'ran' && evidence.buildRefBin) {
        const fresh = findEvidence(project, evidence.key, { buildRefBin: evidence.buildRefBin, root, spawn: bounded, warn: () => {} });
        check();
        if (fresh.error) unread.push(`this closure's rows after the run (${fresh.error})`);
        else { localRows = fresh.rows; localUnverifiable = fresh.unverifiable; localMisplaced = fresh.misplaced || []; }
      }
      const grade = gradeOf({
        range, isGovernance: isSiblingGovernancePath, project: project.name, key: evidence.key,
        // A misplaced note (an @3 note signed for another commit) is read and not counted.
        selfId: gradeSelf, local: localRows, unverifiable: localUnverifiable, misplaced: localMisplaced,
        // Reuse the native signature check and already prepared key. Never prepare
        // a Task or decide admission to improve a shadow reading.
        checkedSibling: row => row.derivation?.signerBinding === 'device-key'
          && !ownDerivation(row, gradeSelf) && computedBinding(row, expectedDerivation).ok,
        siblings: siblingRead.candidates || [], enrichments: enriched.rows, carriers, unread,
      });
      write(`${gradeLine(project.name, grade, today)}\n`);
      const at = wallClock();
      const seconds = Math.max(0, budget.spentMs() / 1000);
      // gate-step-reading@1 refuses unknown fields, so the grade is a sibling row kind, as the
      // crate and read shadows are: its class, count and reading ride in the step name.
      emitGateReading({
        ...reading, step: gradeStep(project.name, grade), parent: project.name, key: evidence.key,
        keyChanged: 'unknown', outcome, status, synthesized: false, waitedSeconds: 0,
        leaseWaitedSeconds: 0, seconds, startedAt: new Date(new Date(at).getTime() - seconds * 1000),
        endedAt: at,
      }, { env, collector: readingCollector });
    } catch (error) {
      dropGrade(project.name, error, gradeState, write);
    } finally {
      if (gradeStarted) {
        try {
          budget.end();
        } catch { /* a shadow is never a red */ }
      }
    }
  } : () => {};
  // GATE_INPUTS=shadow: whether the step fingerprints are unchanged under sources. Read only, inside
  // shadow's budget, and its span is taken out of the gate's timed span.
  // No brit spawn unless a borrowed step's own buildProcess file changed: that is decided from git
  // first, and only then are the touched steps fingerprinted. Every read, git and brit, is inside the
  // budget and killed at its timeout.
  if (inputs?.shadow && evidence?.key && evidence.britBin && evidence.fingerprints?.length && !SUITE_READ_LISTS[project.name]) {
    const shadowSpan = clock();
    inShadowBudget(inputsLine, bound => {
      const run = bound(spawn);
      const { base, steps } = touchedProcessSteps(project, { root, gateCommit, spawn: run });
      if (steps.length === 0) return;
      const shadow = inputsShadow(project, evidence, { root, gateCommit, base, steps, run });
      if (shadow.refused) endShadow(shadow.refused, inputsLine);
      for (const line of shadow.lines || []) write(`${line}\n`);
    });
    started += clock() - shadowSpan;
  }
  if (decision.reuse) {
    const row = decision.row;
    const sibling = decision.independence === 'sibling';
    const computed = sibling && decision.basis === 'computed';
    const signer = sibling
      ? `signer sibling ${shortDid(row.device)}, independence: sibling${computed
        ? `, basis: Computed (${row.derivation.signerBinding}, output ${String(row.derivation.output).slice(0, 16)}…)` : ''}`
      : 'signer this workspace';
    // A sibling row's `at` is the author time of the HEAD of the checkout `epr flow note` wrote
    // from (the device's main checkout), not a clock reading, so no age is derived from it; the
    // sibling's own run time is what is known.
    const when = sibling
      ? `in ${Math.round(Number(row.seconds) || 0)} s on the sibling`
      : ageOf(row.attestation.builtAt);
    if (pushRecord && sibling) {
      try {
        if (!written) recordLine('reused', basisOf(decision));
      } catch (error) {
        write(`[gate] ${project.name} push record: what this reuse knew is not recorded, so late news will not reach it (${oneLine(error?.message || error)})\n`);
      }
      const old = oldDevices(known.view, { root });
      if (old.length) write(`[gate] ${project.name} push record: nothing new folded from ${old.map(([did, age]) => `${shortDid(did)} for ${age} s`).join(', ')}; a record of it that comes later can speak against this reuse\n`);
    }
    write(`[gate] ${project.name} reused: green ${when} at ${String(row.commit).slice(0, 9)} (${signer})${sibling ? " " + reuseClasses(row) : ""}${decision.via === 'fence' ? ', let in by the live fence rule' : ''}\n`);
    // The draw is recorded once the reuse is decided and said; it is never a gate.
    if (computed && recording) emitGateUse(project, evidence.key, { row, commit: gateCommit, root, env, spawn, warn: write });
    const seconds = Number(clock() - started) / 1e9;
    if (recordCycleTime) recordCycle(project, seconds, 0, {
      ...cycleEnv, GATE_RUN_KIND: sibling ? 'sibling-reused' : 'reused',
    }, cycleDeps);
    liveEvent(env, { kind: 'gate-verdict', project: project.name, verdict: { exit: 0, seconds: 0, reused: true } });
    const completed = complete(0, 'reused', Math.max(0, seconds - finiteSeconds(reading.leaseWaitedSeconds)));
    runReadShadow('reused', 'green');
    recordFenceScope('reused', 'green');
    runGrade('reused', 'green', sibling ? 'reuse sibling' : 'reuse own');
    runNarrow();
    // Sampling begins only after the reuse verdict, cycle observation and reading are complete.
    // In particular, detached process creation is outside every recorded gate timer.
    startEnrichSample({ project, gateCommit, closure: evidence.key, decision, root, env, childEnv, write }, {
      spawn: detachedSpawn, markers: enrichSampleMarkers,
      resolveRoot: value => deviceRoot(value, spawn),
    });
    return completed;
  }
  if (env.GATE_EVIDENCE === 'reuse') write(`[gate] ${project.name} not reused: ${oneLine(decision.why)}${admitTook(decision)}\n`);
  if (['genesis', 'epr-ts', ...MEASURE_PROJECTS].includes(project.name) && (carried || (evidence.key && evidence.dirty === false))) {
    childEnv.GATE_TS_COMMIT = gateCommit;
  }
  // A suite's named half is handed what its key expects (the gated sha and the inventory, package
  // and node digests); the builder reports in its result whether its view held those bytes.
  if (SUITE_READ_LISTS[project.name]) {
    if (evidence.suite) childEnv[SUITE_EXPECT_ENV] = encodeExpectation(evidence.suite);
    else delete childEnv[SUITE_EXPECT_ENV];
  }
  // A suite's named half writes one result per attempt into a fresh directory outside every
  // checkout (the OS temporary directory, which a Task child writes to as well), removed after.
  const suiteNamed = Boolean(SUITE_READ_LISTS[project.name]);
  // A carried measurement's confinement is tried once more here, whatever the preflight answered: a
  // device that cannot confine it now has no verdict, and its carrier declines. The launcher's own
  // refusal (runMeasure) comes after the recipe has started and could only be a red.
  const unconfined = carried ? measureView({ projects: [project], env }) : null;
  if (unconfined?.level === 'REFUSED') return withoutVerdict(envelopeRefusedGate(unconfined.why));
  // So is the household a carried measurement needs: one that stopped since the carrier asked is no red.
  // One that stops or changes later is found by the launcher, which says so in HOUSEHOLD_LOST (`lost` below).
  const asked = carried && RECEIPTS[project.name]?.household ? household(env.GATE_HOUSEHOLD_DIR) : null;
  const absent = asked && householdProblem(asked);
  if (absent) return withoutVerdict(envelopeRefusedGate(`the household is ${absent}`, asked.missing?.[0]));
  const corpusRun = Boolean(carried && RECEIPTS[project.name]);
  let corpus = null;
  let lost = null;

  delete childEnv.GATE_CORPUS_RESULT;
  let suiteResult = null;
  const newResultDir = () => {
    if (corpusRun) {
      const dir = mkdtempSync(join(realpathSync(tmpdir()), 'corpus-result-'));
      childEnv.GATE_CORPUS_RESULT = dir;
      return dir;
    }
    if (!suiteNamed) return null;
    const dir = mkdtempSync(join(realpathSync(tmpdir()), 'orchestrator-result-'));
    childEnv[SUITE_RESULT_ENV] = dir;
    return dir;
  };
  const collect = dir => {
    if (!dir) return;
    if (corpusRun) {
      if (ran.result.status === 0 && !ran.tapped?.stopped) {
        try { corpus = { driver: receiptDriver(root, project.name), ...corpusReceipt(dir, project.name) }; }
        catch (error) { write('corpus receipt unavailable: ' + error.message + '\n'); }
      } else if (RECEIPTS[project.name].household) {
        try { lost = JSON.parse(receiptText(dir, HOUSEHOLD_LOST, 4096)); } catch { /* it ended for another reason */ }
      }
      return;
    }
    suiteResult = readResult(dir);
    rmSync(dir, { recursive: true, force: true });
  };
  // gate-steps.sh appends each step's seconds here (the OS temporary directory, which a Task child
  // writes to as well); read after the run into one reading row per step, then removed.
  let stepTimesDir = null;
  if (env.GATE_READING !== 'off') {
    try {
      stepTimesDir = mkdtempSync(join(realpathSync(tmpdir()), 'gate-step-times-'));
      childEnv.GATE_STEP_TIMES = join(stepTimesDir, 'steps.tsv');
    } catch { stepTimesDir = null; delete childEnv.GATE_STEP_TIMES; }
  } else delete childEnv.GATE_STEP_TIMES;
  const readStepTimes = () => {
    if (!stepTimesDir) return '';
    try { return readFileSync(childEnv.GATE_STEP_TIMES, 'utf8'); } catch { return ''; }
  };
  const clearStepTimes = () => {
    if (!stepTimesDir) return;
    try { writeFileSync(childEnv.GATE_STEP_TIMES, ''); } catch { /* telemetry */ }
  };
  const slotAttempt = newSlotWaitAttempt();
  if (slotAttempt.path) childEnv.GATE_SLOT_WAIT_RESULT = slotAttempt.path;
  else delete childEnv.GATE_SLOT_WAIT_RESULT;
  // Finding 6: the recipe's reads of the device head epr are observed, set before the Task is built.
  const eprObserved = eprObservation({ env: childEnv });
  childEnv[DEVICE_EPR_READS_ENV] = eprObserved.path;
  const direct = () => gateSpawn(project, 'bash', [resolve(root, 'genesis/orchestrator/run-local-gate.sh'), ...slotAttempt.argv], {
    cwd: root,
    stdio: 'inherit',
    env: childEnv,
  }, { spawn, env, tap });
  let resultDir = null;
  let task = null;
  let ran;
  let answer = null;
  try {
    // Made inside the try: whatever fails from here on, the directory is removed.
    resultDir = newResultDir();
    if (taskOn && childEnv[TREE_ENV_MARKER]) {
      // A declared envelope is the run's whole environment; a Task child declares only TASK_ENV (gate-task.mjs)
      // and would lose its TMPDIR, TZ, tool directory and slot token, so it never runs as a Task.
      write(`gate-task: ${project.name} runs in its declared envelope (suite-env.mjs), which a Task child would not receive whole (TMPDIR, TZ, its tool directory, the slot token) — ran direct\n`);
    // An Ark task does not forward the carry marker. Keep the full-view
    // pre-dispatch check active in the named runner, as for the corpus.
    } else if (taskOn && !corpusRun && !(carried && suiteNamed)) {
      let recordFor;
      if (recording && !carried && evidence.key && evidence.buildRefBin && selfId && suiteNamed && sourceViewMode(env) === 'on') {
        const main = deviceRoot(root, spawn);
        try {
          const current = readDevice(['actor', 'current', '--device', '--json', '--root', main],
            { encoding: 'utf8', timeout: 5000 }, main);
          const did = current.status === 0 && JSON.parse(current.stdout)?.standing?.device;
          if (typeof did === 'string' && did.startsWith('did:key:')) recordFor = did;
        } catch { /* missing device standing leaves the gate unsigned */ }
        if (!recordFor) write('gate-task: no device standing for a signed derivation\n');
      }
      task = prepareTask(project, {
        root, env, childEnv, args: slotAttempt.argv, evidence, spawn, device: selfId, recordFor,
        // gate-runner made the reuse decision; the Task is asked to run, never to reuse.
        reuse: { mode: null, enabled: false, selfId: null, dirty: evidence.dirty ?? null, commit: gateCommit },
      });
      if (task.why) {
        write(`gate-task: ark unavailable (${task.why}) — ran direct\n`);
        task = null;
      } else if (suiteNamed && task.dropped.some(key => key === SUITE_RESULT_ENV || key === SUITE_EXPECT_ENV)) {
        // A Task whose child would not receive the result path or the expectation could never be read.
        write(`gate-task: ${task.dropped.filter(key => key === SUITE_RESULT_ENV || key === SUITE_EXPECT_ENV).join(' ')} would not reach the Task child (braces are ark template syntax) — ran direct\n`);
        task = null;
      } else if (task.dropped.some(key => [DEVICE_EPR_READS_ENV, 'EPR_STORE', 'BIN_STORE'].includes(key))) {
        // Finding 6: a Task whose child would not receive the observation record, or the store the
        // runner compares its reads against, would go unobserved or be compared with the wrong store.
        write(`gate-task: ${task.dropped.filter(key => [DEVICE_EPR_READS_ENV, 'EPR_STORE', 'BIN_STORE'].includes(key)).join(' ')} would not reach the Task child (braces are ark template syntax) — ran direct\n`);
        task = null;
      } else if (task.dropped.length > 0) {
        write(`gate-task: not passed to the Task child (braces are ark template syntax): ${task.dropped.join(' ')}\n`);
      }
    }
    if (task) {
      ran = gateSpawn(project, task.bin, task.argv, { cwd: root, stdio: 'inherit', env: task.env }, { spawn, env, tap });
      // A stopped Task never falls back to the direct path: the stop ends the gate, not one attempt
      // (it is reported below, once the step-times scratch is cleared).
      answer = ran.tapped?.stopped ? {} : taskAnswer(readTaskStatus(task.status), ran.result.status);
      if (task.nativeRun) {
        suiteResult = readResult(join(task.nativeRun, 'output'));
        if (resultDir) rmSync(resultDir, { recursive: true, force: true });
      } else {
        collect(resultDir);
      }
      resultDir = null;
      // A Task whose builder reported is decided from that result; the direct path runs only when
      // the Task produced no result at all (it never ran the builder).
      if (answer.fallback && suiteResult && ['pass', 'fail'].includes(suiteResult.verdict)) {
        write(`gate-task: ${answer.fallback}, but the named half reported (${suiteResult.verdict}): its result stands, no second attempt\n`);
        answer = { answered: { hit: false } };
      }
      // ark is never asked to reuse (prepareTask above hands it reuse { mode: null, enabled: false }),
      // so a hit is a broken contract, not a reuse: it would stand in for a green that decideReuse,
      // the governance checks and GATE_CARRY_ADMIT never saw. The gate runs direct, as for any other
      // fallback, and records as a direct run.
      if (answer.answered?.hit === true) answer = { fallback: 'ark answered a hit it was not asked for' };
      if (answer.fallback) {
        write(`gate-task: ${answer.fallback} — ran direct\n`);
        task = null;
        answer = null;
        // A fresh directory for the second attempt: the first attempt's result never stands in.
        suiteResult = null;
        resultDir = newResultDir();
        clearStepTimes(); // the second attempt's steps alone are the run's steps
        clearSlotWait(slotAttempt);
        ran = direct();
      }
    } else {
      ran = direct();
    }
    collect(resultDir);
  } finally {
    if (resultDir) rmSync(resultDir, { recursive: true, force: true });
  }
  const slotWait = collectSlotWait(slotAttempt);
  const stepTimes = readStepTimes();
  if (stepTimesDir) {
    try { rmSync(stepTimesDir, { recursive: true, force: true }); } catch { /* telemetry */ }
  }
  delete childEnv[DEVICE_EPR_READS_ENV];
  const reads = task?.nativeRun ? join(task.nativeRun, 'reads.jsonl') : eprObserved.path;
  const eprRed = eprObservationRed(project, eprObserved.collect(reads), {
    material: evidence.material, root, commit: gateCommit, spawn, env,
  });
  const { result, tapped } = ran;
  if (tapped?.stopped) return withoutVerdict(stoppedGate(tapped.stopped));
  if (lost) return withoutVerdict(envelopeRefusedGate(oneLine(lost.why ?? 'the household was lost'), lost.missing));
  if (result.status === GATE_SLOT_BUSY_EXIT && ENVELOPE_LISTS[project.name] && !carriedNotRunFact(tapped, slotWait)) {
    // A declared envelope refused after the early check passed (the tests stage's own check in
    // suite-run.mjs, when a tool went away between them): NOT RUN, never a verdict, and for a carrier
    // a staged decline, never a veto. The runner builds the envelope again itself, so the reason is
    // its own, not the recipe's text.
    const again = gateEnvelope(project, env, root, { cargoEnv: (() => { try { return JSON.parse(childEnv.GATE_CARGO_ENV || 'null'); } catch { return null; } })() });
    return withoutVerdict(envelopeRefusedGate(again?.refused
      || `${REFUSAL_PREFIX}: the recipe's tests stage refused its envelope after the gate's check passed, and it builds again now (rerun: just gate ${project.name})`));
  }
  if (result.status === GATE_SLOT_BUSY_EXIT) {
    const fact = carriedNotRunFact(tapped, slotWait);
    if (carried && fact) {
      stageCarried({ outcome: 'not-run', reason: fact, project: project.name, commit: gateCommit, closure: evidence.key || null });
    }
    return withoutVerdict(notRunGate(slotWait, childEnv));
  }
  emitSlotWaitReading(slotWait, 'ran');
  const cost = tapped ? Object.fromEntries(COST_FIELDS.map(k => [k, tapped[k] ?? null])) : undefined;
  const derivation = task ? { ...task.derivation, hit: answer.answered?.hit === true } : undefined;
  if (answer?.answered?.hit) {
    write(`[gate] ${project.name} reused: derivation hit (method ${derivation.method}, input ${derivation.input})\n`);
    const seconds = Number(clock() - started) / 1e9;
    const executionSeconds = Math.max(0, seconds
      - finiteSeconds(reading.leaseWaitedSeconds)
      - finiteSeconds(reading.waitedSeconds));
    if (recordCycleTime) recordCycle(project, executionSeconds, 0, { ...cycleEnv, GATE_RUN_KIND: 'reused' }, cycleDeps);
    liveEvent(env, { kind: 'gate-verdict', project: project.name, verdict: { exit: 0, seconds: 0, reused: true }, derivation, status: 'Answered' });
    const completed = complete(0, 'reused', executionSeconds);
    runReadShadow('reused', 'green');
    recordFenceScope('reused', 'green');
    runGrade('reused', 'green', 'reuse derivation');
    runNarrow();
    return completed;
  }
  const crateShadowStarted = clock();
  shadowBudget.begin();
  let crateContext = null;
  if (crateShadowEligible && !crateShadowState.dropped && env.GATE_READING !== 'off' && stepTimes.trim()) {
    try {
      crateContext = crateKeyContext({
        root, project, cargo, metadata: narrowMetadata, commit: gateCommit, childEnv,
        readsOf: memberReads, spawn, budget: shadowBudget,
      });
    } catch (error) {
      dropCrateShadow(project.name, error, crateShadowState, write);
    }
  }
  const crateRows = emitStepReadings(project.name, reading, stepTimes, {
    env, collector: readingCollector, crateContext, crateShadowState, write,
  });
  shadowBudget.end();
  started += clock() - crateShadowStarted;
  // The exit status is the verdict; what the tap recognized only classifies it. For a suite's named
  // half the verdict comes from the attempt's written result, never the status alone (suiteDecision).
  let outcome = suiteNamed
    ? suiteDecision({ exit: result.status ?? 1, signal: result.signal ?? null, result: suiteResult, expected: evidence.suite,
      gateSha: gateCommit, headAfter: revParse('HEAD'), dirtyAfter: dirtyAfterRun(root, gateCommit) })
    : { status: result.status ?? 1, record: true };
  // A device-epr red records and crosses no evidence, green or red: the closure's key is wrong.
  if (eprRed) {
    write(`[gate] ${project.name} RED: ${eprRed}\n`);
    outcome = { ...outcome, status: outcome.status || 1, record: false, why: `device-epr: ${eprRed}` };
  }
  const status = outcome.status;
  const seconds = Number(clock() - started) / 1e9;
  const executionSeconds = Math.max(0, seconds
    - finiteSeconds(reading.leaseWaitedSeconds)
    - finiteSeconds(reading.waitedSeconds));
  // A suite's named half is recordable only on its own bytes, with HEAD and view unchanged.
  const suiteCheck = outcome;
  if (env.JENKINS_GATE_OBSERVATION === 'doorway' && !recording && suiteCheck.record &&
      !answer?.unanswered && !result.signal && !result.error && [0, 1].includes(result.status)) {
    try {
      const receipt = sponsoredReceipt({ project: project.name, commit: gateCommit, evidence, status, env });
      if (receipt) writeFileSync(join(root, 'sponsored-gate.json'), JSON.stringify(receipt), { flag: 'wx' });
    } catch { write('[gate] sponsored observation unavailable\n'); }
  }
  // Why a run was not one of the commit's own bytes, or null. A gate without a key names no inputs, so there the whole
  // tree counts. `unclean` says that files have to be committed or removed before another run can do better.
  let unclean = false;
  const strayed = () => {
    if (headSha !== gateCommit) return `HEAD was ${headSha ? headSha.slice(0, 9) : 'unreadable'} before the run, not the gated commit`;
    const head = revParse('HEAD');
    unclean = evidence.dirty === true;
    if (evidence.dirty !== undefined) {
      return changedDuringRun(project, evidence, { root, commit: gateCommit, head, spawn })
        ?? nativeClosureMoved(project, evidence.nativeKey, { root, env, commit: gateCommit, cargoEnv: cargoEnvOf(childEnv), spawn })
        // A red without a report names no other bytes; it is a red of these.
        ?? (suiteCheck.record || !evidence.suite || (status !== 0 && !suiteResult) ? null : suiteCheck.why);
    }
    if (head !== gateCommit) return `HEAD is ${head ? head.slice(0, 9) : 'unreadable'}, not the gated commit`;
    let dirt = null;
    try { dirt = dirtyPaths(project, { root, spawn, commit: gateCommit, sources: project.inputs?.sources ?? [] }); } catch { /* null */ }
    if (dirt === null) return 'the working tree could not be read after the run';
    unclean = dirt.length > 0;
    return unclean ? `${dirt.length} path(s) are not as in the commit, first ${dirt[0]}` : null;
  };
  const moved = env.GATE_SAMPLE_RESULT ? strayed() : null;
  writeSampleResult(env, {
    session: sampleSession(childEnv),
    project: project.name,
    commit: gateCommit,
    closure: evidence.key || null,
    executed: true,
    status,
    signal: result.signal || null,
    moved,
    unclean,
    recordable: suiteCheck.record && evidence.dirty === false && !answer?.unanswered && !moved,
    reason: suiteCheck.record
      ? (evidence.dirty === false ? moved : 'working tree was dirty or unreadable before execution')
      : suiteCheck.why,
  });
  let evidenceCid = null;
  // The verdict is recorded against the closure — red too; a known-red closure is information.
  // An interrupted Task has no verdict, so nothing is recorded for it. A suite's named half is
  // recorded only on its own bytes, with HEAD and the view's paths unchanged since the start.
  if (!suiteCheck.record) write(`[gate] ${project.name} evidence: not recorded (${suiteCheck.why})\n`);
  // Whether a gate was stopped is the tap's call alone (its `stopped`, read from the leader's own exit
  // against the signals the stop sent it; returned above). Any other end, a signal death included
  // (an OOM kill, the RAM guard's shed), records what it reached, as it always did.
  if (tapped?.outputTruncated) {
    write(`[gate] ${project.name}: its output was cut after the recipe exited (a process outside its tree held it open); `
      + 'the verdict is the recipe\'s own exit\n');
  }
  if (recording && carried && evidence.key && evidence.buildRefBin && !answer?.unanswered && suiteCheck.record) {
    // F3: what an uncarried run records below, staged for the carrier instead.
    stageCarried({
      outcome: 'verdict', runId: verdictRunId(), project: project.name, commit: gateCommit, closure: evidence.key,
      ...(corpus ? { corpus } : {}),
      success: status === 0, seconds: executionSeconds, cost: cost ?? null,
      jobs: cargoEnvOf(childEnv).CARGO_BUILD_JOBS ?? null, dirty: evidence.dirty,
      nativeKey: evidence.nativeKey ?? null, cargoEnv: cargoEnvOf(childEnv), endedAt: rfc3339(wallClock()),
      // The check after the run, made here where the run's own inputs are known (publishCarried).
      changed: changedDuringRun(project, evidence, { root, commit: gateCommit, head: revParse('HEAD'), spawn }),
    });
  } else if (recording && !carried && project.measure) {
    write(`[gate] ${project.name} is a measurement: a run here records no gate verdict\n`);
  } else if (recording && !carried && evidence.key && evidence.buildRefBin && !answer?.unanswered && suiteCheck.record) {
    const runId = verdictRunId();
    const put = recordEvidence(project, evidence.key, {
      success: status === 0,
      seconds: executionSeconds,
      cost,
      commit: gateCommit,
      buildRefBin: evidence.buildRefBin,
      root,
      jobs: cargoEnvOf(childEnv).CARGO_BUILD_JOBS,
      dirty: evidence.dirty,
      nativeKey: evidence.nativeKey,
      // An enveloped gate re-reads its source closure in the envelope it was keyed in, so a mode
      // switch in the caller's environment cannot make the after-read differ from the key.
      env: childEnv[TREE_ENV_MARKER] ? childEnv : env,
      cargoEnv: cargoEnvOf(childEnv),
      spawn,
      warn,
    });
    const note = put.status === 0
      ? `recorded ${String(put.stdout || '').trim().slice(0, 16)}…`
      : `not recorded (${String(put.stderr || '').trim().split('\n').pop() || `exit ${put.status}`})`;
    if (!put.keptGreen) write(`[gate] ${project.name} evidence: ${note}\n`);
    if (put.buildNote) {
      // `dirty` was read before the run. The signed note crosses only when the same check still
      // finds the gated commit's own bytes; the plain row crosses either way.
      withholdBuildNote(project, put, changedDuringRun(project, evidence, { root, commit: gateCommit, head: revParse('HEAD'), spawn }), write);
    }
    if (put.keptGreen) {
      // The store keeps the earlier green. Were this red not said, that green would go on standing in for
      // this commit on every device, with nobody knowing of the red after it.
      const crossed = emitGateVerdict(project, evidence.key, {
        runId, success: false, seconds: executionSeconds, commit: gateCommit, put, root, env, spawn, warn, required: true,
      });
      write(`[gate] ${project.name}: this red ${answers.length ? 'answer ' : ''}${crossed ? 'crossed as a red of its own' : 'did NOT cross; nobody else knows of it'}\n`);
    }
    if (put.status === 0 && !put.keptGreen) {
      evidenceCid = String(put.stdout || '').trim().split('\n').pop() || null;
      if (project.name === 'eprfs' && env.GATE_CRATE_ATTEST === 'shadow' && status === 0 && put.builtAt) {
        try {
          const candidates = crateAttestations(crateRows, narrowMetadata);
          if (!candidates.length || unresolvedCrateReads || childEnv.GATE_CARGO_PACKAGES || evidence.dirty !== false ||
              revParse('HEAD') !== gateCommit || dirtyPaths(project, { root, spawn, commit: gateCommit })?.length !== 0) {
            throw new Error('incomplete workspace coverage, unresolved reads or dirty inputs');
          }
          for (const { name, key } of candidates) {
            const receipt = recordEvidence({ ...project, name }, key, {
              root, spawn, env, warn, commit: gateCommit, buildRefBin: evidence.buildRefBin,
              nativeKey: evidence.nativeKey, cargoEnv: cargoEnvOf(childEnv), dirty: false, success: true, seconds: 0,
            });
            write(`[gate] ${name} ${key} ${receipt.builtAt ? 'verified' : 'unconfirmed'}\n`);
          }
        } catch (error) {
          write(`[gate] eprfs crate attestations unavailable (${oneLine(error.message)})\n`);
        }
      }
      const computed = answer?.answered;
      const record = computed?.record;
      const native = status === 0 && suiteNamed && task?.nativeRun && computed?.hit === false
        && computed.completion?.by === 'local' && computed.completion.device === record?.computedBy
        && record?.output === computed.output && record?.key?.method === task.derivation.method
        && record?.key?.input?.cid === task.derivation.input
        ? { run: task.nativeRun, record } : null;
      emitGateVerdict(project, evidence.key, {
        native, runId,
        success: status === 0, seconds: executionSeconds, commit: gateCommit, put, root, env, spawn, warn, answers,
      });
    }
    if (answerable.length) {
      const outcome = status === 0 ? 'green' : 'red';
      let failed = changedDuringRun(project, evidence, { root, commit: gateCommit, head: revParse('HEAD'), spawn })
        ?? (status === 0 && put.refused === 'closure changed' ? put.stderr : null);
      const within = marksWithin();
      for (const key of answerable) {
        // Each write may wait for the log, so the first that fails is the last.
        if (failed) break;
        const mark = writeMark({ key, outcome, closure: evidence.key, commit: gateCommit, runId }, within());
        if (!mark.ok) failed = mark.why;
      }
      write(`[gate] ${project.name} evidence: ${failed ? `this run does not answer the ${answerable.length} conflict(s) with this closure: ${failed}`
        : `this ${outcome} run answers ${answerable.length} conflict(s) with this closure`}\n`);
    }
  }
  // Cycle time is observed here because this is the one place every gate runs.
  // The ceiling, the reviewer and its charter are declared in measures.yaml.
  // Untapped output is unavailable, not evidence that no tests ran.
  const signals = { ...(tapped?.signals || {}), signal: result.signal, firstRedSeconds: tapped?.firstRedSeconds ?? undefined, cost };
  if (recordCycleTime) recordCycle(project, executionSeconds, status, cycleEnv, cycleDeps, signals);
  liveEvent(env, { kind: 'gate-verdict', project: project.name, verdict: {
    reuseReason: env.GATE_EVIDENCE === 'reuse' ? oneLine(decision.why) : 'reuse disabled',
    exit: status, seconds: Math.round(executionSeconds), failure_class: classifyFailure(status, signals) ?? null,
    failures: tapped?.failures ?? null, overflow: tapped?.overflow || undefined, evidence: evidenceCid || undefined,
  }, ...(task ? {
    derivation,
    status: answer.unanswered ? 'Unanswered' : 'Answered',
    ...(answer.unanswered ? { unanswered: answer.unanswered } : {}),
  } : {}) });
  const completed = complete(status, 'ran', executionSeconds);
  runReadShadow('ran', status === 0 ? 'green' : 'red');
  // A green on other bytes than the key names is no match for an admission. A suite says so in its result; an
  // edit during any gate's run is found as for its signed note. A red is said whatever its bytes.
  const unlike = status === 0 && fenceScopeReading?.result.answer === 'proposed-admit' && (!suiteCheck.record
    || changedDuringRun(project, evidence, { root, commit: gateCommit, head: revParse('HEAD'), spawn }));
  if (answer?.unanswered || unlike) withoutVerdict();
  else recordFenceScope('ran', status === 0 ? 'green' : 'red');
  runGrade('ran', status === 0 ? 'green' : 'red', `ran ${status === 0 ? 'green' : 'red'}`);
  runNarrow();
  return completed;
}

// The per-project cargo cap travels as one serialized variable; the jobs count
// is part of what a duration means, so it rides on the observation.
function cargoEnvOf(childEnv) {
  try {
    return JSON.parse(childEnv.GATE_CARGO_ENV || '{}');
  } catch {
    return {};
  }
}

/**
 * Cheapest first, so a red that takes seconds to find is not queued behind an hour of compile.
 * Key: an attested gate is 0 s (a forge read); otherwise this workspace's recorded p90; a gate
 * with no recorded run sorts as two minutes. Stable for equal keys: the walker's order stands.
 */
export function orderByCost(projects, { root = ROOT, rows } = {}) {
  if (projects.length < 2) return projects;
  let ledger = rows;
  if (ledger === undefined) {
    try {
      const union = readCycleUnion(root);
      ledger = union.readableLedgers ? union.rows : [];
    } catch { ledger = []; }
  }
  const key = project => project.run?.kind === 'attested'
    ? 0 : (costOf(ledger, { project, subjectFallback: null }).p90 ?? 120);
  return projects.map((project, index) => ({ project, index, cost: key(project) }))
    .sort((a, b) => a.cost - b.cost || a.index - b.index)
    .map(entry => entry.project);
}

// The hook's early returns have an empty general gate selection. Both those returns and
// ordinary selection compare against the unfiltered changed paths; stdout belongs to the hook.
function reportDeclaredReadSelection(root, changed, selected, registry, rawFile) {
  const mode = process.env.GATE_READ_SELECT;
  if (mode !== 'shadow' && mode !== 'add') return selected;
  try {
    const paths = rawFile === undefined ? changed : readFileSync(rawFile, 'utf8').split('\n').filter(Boolean);
    registry ||= loadGateRegistry(root);
    const { candidates, verified, reviews, unverified, unavailable, unexamined } = declaredReadSelection({
      root, changed: paths, selected, registry, manifests: loadManifests(root),
    });
    const matches = [...candidates].map(([name, path]) => `${name} (${path})`).join(', ');
    const annotations = unverified.map(({ file, line, path, projects }) =>
      `${file}:${line} (${path}; ${projects.join(', ')})`);
    const uncertain = annotations.length ? `; unverified annotations: ${annotations.join(', ')}` : '';
    const empty = annotations.length ? 'no bound match' : 'no named match';
    const missing = unavailable.length ? `; incomplete: ${unavailable[0]} (${unavailable.length} unavailable)` : '';
    const other = unexamined.length ? `; projects outside this scan: ${unexamined.join(', ')}` : '';
    console.error(`[gate] read-select (${mode}): selected ${selected.length}, declared-read candidates before recipe verification: ${matches || empty}${uncertain}${missing}` +
      `${other}; inferred reads, undeclared reads and submodule contents unexamined`);
    for (const { name, path, reader, reason } of verified.values()) {
      console.error(`[gate] read-select (${mode}): verified addition ${name}: ${path} -> ${reader} -> ${reason}`);
    }
    if (process.env.GATE_READ_SELECT_DETAIL === '1') console.error('[gate] read-select evidence: ' + JSON.stringify({ reviews, unverified, unavailable }));
    if (mode === 'add') return [...selected, ...Array.from(verified.keys(), name => registry.get(name))];
  } catch (error) {
    console.error(`[gate] read-select (${mode}): incomplete: ${error.message}`);
  }
  return selected;
}

function usage() {
  console.error('usage: gate-runner.mjs (--target <project-or-path> | --changed-file-list | --list) [--print] [--names [--order cost]] [--recipe <name>]');
  console.error('  env: GATE_ON_RED=continue|stop (default from pool-policy.json gate_on_red) · GATE_PREFLIGHT=off · GATE_PREFLIGHT_DONE=1 (pre-push ran it)');
  console.error('  env: GATE_ORACLE=rakia|shadow|path (default rakia; without a brit binary every mode is path-only) · BRIT_BIN · GATE_ROOT (fixture repository root)');
  console.error('  env: GATE_RECIPE_KEY=shadow|off (default shadow): a root-just gate prints whether a justfile edit since the integration base left its recipe closure unchanged; it changes no key, reuse decision or record');
  console.error('  env: GATE_INPUTS=shadow|off (default shadow; no on yet): prints, once per push, the borrowed steps whose own buildProcess alone selects them, and per gate when, since the integration base, its step fingerprints moved under all and are unchanged under sources; it changes no selection, key, reuse decision or record');
  console.error('  env: GATE_READ_SELECT=off|shadow|add (default off): report recipe-verified declared reads on stderr; under add a push runs as off would with the verified projects in its selection (union), so a docs-only push can become gated and an added gate that cannot run refuses it; --target never runs it; what it cannot see: genesis/orchestrator/.epr-meta/manifest.md');
  console.error('  env: GATE_RECIPE_SELECT=shadow|add|on|off (default shadow): recipe-scopes a root justfile change; add enforces additions only, on also drops recipe-unchanged gates and awaits the steward ruling');
  console.error('  env: GATE_READ_SHADOW=off (default on) · GATE_READ_SHADOW_BUDGET_MS (default 15000 once per push with GATE_READ_SHADOW_LEDGER, otherwise per invocation): after recorded timing, compares closure movement under two read-audit fixes; it decides nothing, and enablement requires proof for #[path]-included tests/** support, format! joins with variable suffixes, absent paths, and eprfs running and blocking on the same push');
  console.error('  env: GATE_JENKINS_SHADOW=off|shadow (default shadow): compare harvested Jenkins evidence without admitting it for reuse');
  console.error('  env: GATE_READ_NARROW=off|shadow (default shadow; there is no on): for a cargo gate that declares elohim/eprfs/device-runtime whole, one line after the gate is recorded gives its real key, the key it would have with that crate read as src/**, Cargo.toml and the files the recipe\'s own cargo fmt --all formats, and any file the recipe reads that the narrowed key omits; it has its own budget, GATE_READ_NARROW_BUDGET_MS per gate (default 12000), and decides nothing');
  console.error('  env: GATE_GRADE=off|shadow (default shadow; there is no on): after a gate is recorded, one line says what evidence this device holds for its closure (its own execution apart, signature-checked independent executions, sibling claims with the signature unchecked, a carrier\'s result apart, what was not counted, any disagreement) and what the PROPOSED graded table would say for the class of the change (yes, no, or unexamined: <what>); it has its own budget, GATE_GRADE_BUDGET_MS per gate (default 5000), and decides nothing');
  console.error('  env: GATE_READING=off (default on): suppress collection and the one bounded `epr flow reading append` call; the shadow reading never changes selection, reuse, keys or exit status');
  console.error('  env: GATE_RUN_KIND=carried: retain the live log, build note and verdict crossing; omit cycle findings, readings and enrichment');
  console.error('  env: GATE_RECORD=off (default on): execute without build notes, verdict/cycle/readings, carry/handover, live-run or ark derivation records');
  console.error('  env: GATE_CARRY=off|shadow|on (default shadow, read by gate-carry.mjs under pre-push): carry one long one-build-job cargo gate on this device\'s second cargo seat beside the loop when `berth room cargo` admits it; shadow prints what would be carried and why and changes nothing');
}

function shadowRustStyle(projects, { base, head, full = false, root = ROOT } = {}) {
  const scopes = new Set(projects.filter(project => project.run.cargo && project.name !== 'rust-style')
    .map(project => project.dir));
  if (full) scopes.add('.');
  if (!scopes.size) return null;
  const trial = process.env.RUST_STYLE_TRIAL === '1';
  const args = [resolve(root, 'genesis/orchestrator/rust-style.sh'), '--prepare-v2',
    ...(trial ? ['--paired'] : []), '--companions'];
  let checker;
  try { checker = checkerDigest(root); } catch { return null; }
  if (base) args.push('--base', base);
  if (head) args.push('--head', head);
  for (const scope of scopes) args.push('--scope', scope);
  const result = spawnSync('bash', args, {
    cwd: root, stdio: ['ignore', 'pipe', 'inherit'], encoding: 'utf8', maxBuffer: 32 * 1024 * 1024,
    timeout: trial ? 900000 : 120000, killSignal: 'SIGKILL',
  });
  if (result.error?.code === 'ETIMEDOUT') {
    console.error(`[rust-style-shadow] timed out after ${trial ? 900 : 120}s; v1 remains authoritative`);
    return null;
  }
  if (result.status === 124) return null; // The wrapper already reported its timeout.
  if (![0, 1, 2].includes(result.status)) {
    console.error('[rust-style-shadow] parity unconfirmed; v1 remains authoritative');
    return null;
  }
  try {
    const prepared = JSON.parse(result.stdout);
    if (checker !== checkerDigest(root) || !preparedBatch(prepared, scopes, base, head, result.status)) {
      throw Error('inconsistent preparation');
    }
    if (trial) console.error(`[rust-style-shadow] paired reports and exits match base=${base} head=${head} uid=${process.getuid?.()} checker=${checker} scopes=${JSON.stringify([...scopes])}`);
    console.error(`[rust-style-shadow] method=${prepared.method} preparations=${prepared.preparations} parsed_sources=${prepared.parsed_sources} companion_parses=${prepared.companion_parses} prepared_ms=${prepared.prepared_ms} scopes=${prepared.scopes.length}`);
    return sealPreparation({ ...prepared, checker });
  } catch {
    console.error('[rust-style-shadow] invalid prepared report; v1 remains authoritative');
    return null;
  }
}

function reportPreparedRustStyle(project, verdict, { root, env, preparedStyle, write }) {
  try {
    const prepared = preparedStyle ?? JSON.parse(readFileSync(env.GATE_RUST_STYLE_SHADOW_REPORT, 'utf8'));
    const head = env.GATE_COMMIT;
    const merged = spawnSync('git', ['merge-base', 'origin/dev', head], { cwd: root, encoding: 'utf8' });
    const scoped = prepared.scopes.find(entry => entry.scope === project.dir);
    if (intactPreparation(prepared) && prepared.checker === checkerDigest(root) && merged.status === 0 && scoped?.report?.base === merged.stdout.trim() && scoped?.report?.head === head) {
      write(`[rust-style-shadow] ${project.name}: v1=${verdict} prepared-v2=${scoped.status} verdict=${verdict === scoped.status ? 'match' : 'different'}\n`);
      return;
    }
  } catch { /* Missing shadow data carries no verdict. */ }
  write(`[rust-style-shadow] ${project.name}: prepared report unavailable for this baseline and source\n`);
}

const isMain = import.meta.url === `file://${process.argv[1]}` ||
  import.meta.url === `file://${resolve(process.argv[1])}`;
// Normal gates reuse the gate-live id (one per standalone run or push). Focused --recipe runs
// deliberately do not open gate-live, so they get one stable id for this runner invocation.
const invocationReadingRunId = isMain
  ? `gate-runner-${new Date().toISOString().replace(/[-:.]/g, '')}-${process.pid}`
  : null;

if (isMain) {
  // F3: the carrier's stage path is this process's alone; no child, recipe or tool inherits it.
  const carryStage = process.env[CARRY_STAGE_ENV] || null;
  delete process.env[CARRY_STAGE_ENV];
  process.once('exit', () => appendGateReadings(invocationGateReadings));
  if (!gateRecordingEnabled(process.env)) {
    delete process.env.GATE_LIVE_RUN;
    delete process.env.GATE_READING_PUSH;
    delete process.env.GATE_READING_ROWS;
  }
  const args = process.argv.slice(2);
  const publishIndex = args.indexOf('--publish-carried');
  if (publishIndex >= 0) {
    // `--publish-carried <stage> --root <E> --candidate <C> --project <name> --commit <sha> --closure <key> --exit <n>
    //  [--carry <claim CID> [--grant <grant CID>]]`
    const value = flag => { const at = args.indexOf(flag); return at >= 0 ? args[at + 1] : undefined; };
    const projectName = value('--project');
    const exit = Number(value('--exit'));
    const checkout = value('--root');
    const candidateCheckout = value('--candidate');
    if (!value('--publish-carried') || !checkout || !candidateCheckout || !projectName || !/^[0-9a-f]{40,64}$/.test(value('--commit') || '')
        || !/^[0-9a-f]{64}$/.test(value('--closure') || '') || !Number.isInteger(exit)) {
      console.error('gate-runner: --publish-carried <stage> --root <checkout> --candidate <checkout> --project <name> --commit <sha> --closure <key> --exit <n>');
      process.exit(2);
    }
    process.exit(publishCarried({
      stage: value('--publish-carried'), root: resolve(checkout), candidate: resolve(candidateCheckout),
      project: loadGateRegistry(ROOT).get(projectName),
      commit: value('--commit'), closure: value('--closure'), exit,
      carry: value('--carry') ?? null, grant: value('--grant') ?? null,
    }));
  }
  if (args.includes('--read-select-only')) {
    // The last line says the list is complete: the hook takes no addition without it.
    const added = orderByCost(reportDeclaredReadSelection(ROOT, [], [], null, 0));
    for (const project of added) console.log(project.name);
    console.log(`read-select-end ${added.length}`);
    process.exit(0);
  }
  const printOnly = args.includes('--print');
  const namesOnly = args.includes('--names');
  const registry = loadGateRegistry(ROOT);
  if (args[0] === '--shadow-rust-style') {
    const [base, head, includeFull, output, ...names] = args.slice(1);
    const selected = names.map(name => registry.get(name));
    if (!base || !head || !['full', 'scoped'].includes(includeFull) || !output || selected.some(project => !project)) {
      console.error('gate-runner: --shadow-rust-style <base> <head> full|scoped <output|-> [project…]');
      process.exit(2);
    }
    const prepared = shadowRustStyle(selected, { base, head, full: includeFull === 'full' });
    if (includeFull === 'full') {
      const paid = process.env.GATE_RUST_STYLE_FULL_STATUS;
      const row = prepared?.scopes.find(entry => entry.scope === '.');
      if (row && row.report?.base === base && row.report?.head === head && /^[01]$/.test(paid)) {
        console.error(`[rust-style-shadow] full: v1=${paid} prepared-v2=${row.status} verdict=${Number(paid) === row.status ? 'match' : 'different'}`);
      } else {
        console.error('[rust-style-shadow] full: comparison unavailable for this baseline and source');
      }
    }
    if (prepared && output !== '-') writeFileSync(output, JSON.stringify(prepared), { mode: 0o600 });
    process.exit(0);
  }
  let projects;
  let changedFiles = null;

  if (args.includes('--list')) {
    for (const project of registry.values()) {
      const how = project.run.kind === 'attested'
        ? `attested:${project.run.attestation.repo}#${project.run.attestation.check}`
        : `${project.run.kind}:${project.run.recipe}`;
      process.stdout.write(`${project.name}\t${project.dir}\t${how}\n`);
    }
    process.exit(0);
  } else if (args.includes('--changed-file-list')) {
    changedFiles = readFileSync(0, 'utf8').split('\n').map(value => value.trim()).filter(Boolean);
    projects = projectsForChanges(ROOT, changedFiles);
    const rawFile = args.includes('--read-select-unfiltered') ? process.env.GATE_CHANGED_FILES || '' : undefined;
    projects = reportDeclaredReadSelection(ROOT, changedFiles, projects, registry, rawFile);
  } else {
    const index = args.indexOf('--target');
    if (index < 0 || !args[index + 1]) {
      usage();
      process.exit(2);
    }
    projects = selectGateProjects(registry, args[index + 1]);
    if (!args.includes('--recipe')) projects = withHalves(registry, projects);
  }

  if (projects.length === 0) {
    if (!namesOnly) process.stdout.write('[gate] no manifest-declared projects selected\n');
    process.exit(0);
  }

  const recipeIndex = args.indexOf('--recipe');
  const recipe = recipeIndex >= 0 ? args[recipeIndex + 1] : null;
  if (recipeIndex >= 0 && (!recipe || !/^[A-Za-z0-9_-]+$/.test(recipe) || projects.length !== 1)) {
    console.error('gate-runner: --recipe takes one recipe name and exactly one --target project');
    process.exit(2);
  }
  const orderIndex = args.indexOf('--order');
  if (orderIndex >= 0 && args[orderIndex + 1] === 'cost') projects = orderByCost(projects);
  if (namesOnly || printOnly || recipe) {
    let failed = 0;
    let refused = false;
    for (const project of projects) {
      const status = runProject(project, printOnly, namesOnly, { recipe });
      if (status === GATE_SLOT_BUSY_EXIT) refused = true;
      failed |= status;
    }
    process.exit(refused ? GATE_SLOT_BUSY_EXIT : (failed ? 1 : 0));
  }

  // A standalone `just gate` opens its own live run so its reds reach the session the way a
  // push's do; under pre-push the hook's run is inherited.
  let ownRun = null;
  if (gateRecordingEnabled(process.env) && !process.env.GATE_LIVE_RUN) {
    try {
      const head = spawnSync('git', ['-C', ROOT, 'rev-parse', 'HEAD'], { encoding: 'utf8' }).stdout.trim() || null;
      ownRun = openRun({ root: ROOT, sha: head, target: 'just gate', session: resolveSession(), owner: selfOwner() }).path;
      process.env.GATE_LIVE_RUN = ownRun;
      // A signal or an uncaught error still closes the run this process opened, never leaving it open.
      const interrupted = code => () => { closeRun(ownRun, 'interrupted'); process.exit(code); };
      process.once('SIGINT', interrupted(130));
      process.once('SIGTERM', interrupted(143));
      process.once('SIGHUP', interrupted(129));
      process.once('uncaughtException', error => { console.error(error); closeRun(ownRun, 'failed'); process.exit(1); });
      process.stdout.write(`[gate] live failures: node genesis/orchestrator/gate-live.mjs follow --run ${ownRun}\n`);
    } catch { ownRun = null; }
  }
  // CD-rust-style-once: the gates of this run share their scoped Rust style comparisons through one
  // directory (gate-rust-style-once.mjs). A pre-push hands its own to every runner it starts; otherwise
  // this process makes one, removed when it exits. Without one, every gate computes, as before.
  if (!process.env[STYLE_ONCE_ENV]) {
    try {
      const styleDir = mkdtempSync(join(realpathSync(tmpdir()), 'gate-style-once-'));
      process.env[STYLE_ONCE_ENV] = styleDir;
      process.once('exit', () => { try { rmSync(styleDir, { recursive: true, force: true }); } catch { /* scratch */ } });
    } catch { /* no sharing */ }
  }
  const policy = onRedPolicy({ root: ROOT });
  let failed = 0;
  let stopping = null;
  let refused = false;
  if (process.env.GATE_PREFLIGHT !== 'off' && process.env.GATE_PREFLIGHT_DONE !== '1') {
    if (preflightRefuses({ carryStage,
      run: onRow => runPreflight({ root: ROOT, projects, registry, changed: changedFiles, onRow }),
      live: row => { if (gateRecordingEnabled(process.env)) emitLive([row]); } })) {
      failed = 1;
      if (policy.mode === 'stop') stopping = `preflight red under GATE_ON_RED=stop (${policy.from})`;
    }
  }
  const notRun = [];
  const ordered = orderByCost(projects);
  const shadowStyleBatch = !stopping && process.env.RUST_STYLE_SHADOW_V2 === '1' && !process.env.GATE_RUN_KIND;
  const preparedStyle = shadowStyleBatch ? shadowRustStyle(ordered, { head: process.env.GATE_COMMIT }) : null;
  // Every gate in this process draws from one telemetry budget; a spent budget starts no later
  // shadow subprocess and yields one skip line per remaining eligible gate.
  const readShadowBudget = readShadowPushBudget(process.env, () => process.hrtime.bigint());
  if (failed && process.env.GATE_LIVE_RUN) await outlook(process.env.GATE_LIVE_RUN, ordered.map(p => p.name), { root: ROOT });
  for (const [index, project] of ordered.entries()) {
    if (!stopping && process.env.GATE_LIVE_RUN && stopRequested(process.env.GATE_LIVE_RUN)) {
      stopping = 'stop requested on the live run';
      // The run's own record that it took the stop, which `gate-live.mjs stop` waits for.
      if (ownRun) appendEvent(ownRun, { kind: 'stop-honoured', where: 'between-gates', requests: liveStopIds(ownRun) });
    }
    if (stopping) { notRun.push(project.name); continue; }
    // Unless pre-push already set it, the gates after this one, for the tap's mid-gate outlook.
    if (ownRun || process.env.GATE_PREFLIGHT_DONE !== '1') {
      process.env.GATE_REMAINING = ordered.slice(index + 1).map(p => p.name).join(' ');
    }
    // Process state such as GATE_REMAINING still follows the current project.
    const env = shadowStyleBatch ? { ...process.env, RUST_STYLE_SHADOW_V2: '0' } : process.env;
    const status = runProject(project, false, false, { readShadowBudget, carryStage, env, preparedStyle });
    if (status === GATE_SLOT_BUSY_EXIT) {
      failed = 1;
      refused = true;
      stopping = `${project.name} did not run (slot busy or blocked by the environment; no verdict)`;
      continue;
    }
    failed |= status;
    if (status !== 0 && process.env.GATE_LIVE_RUN) {
      await outlook(process.env.GATE_LIVE_RUN, ordered.slice(index + 1).map(p => p.name), { root: ROOT });
    }
    if (status !== 0 && policy.mode === 'stop') stopping = `${project.name} red under GATE_ON_RED=stop (${policy.from})`;
  }
  // A gate that did not run is not a pass: a stopped run never exits 0.
  if (notRun.length) {
    process.stdout.write(`[gate] stopped: ${stopping}; not run: ${notRun.join(' ')}\n`);
    failed = 1;
  } else if (process.env.GATE_LIVE_RUN && stopRequested(process.env.GATE_LIVE_RUN)) {
    // A stop that came after the last gate started still refuses: every verdict reached stands.
    if (ownRun) appendEvent(ownRun, { kind: 'stop-honoured', where: 'after-gates', requests: liveStopIds(ownRun) });
    process.stdout.write('[gate] stopped: a stop was requested on the live run after the last gate started; the run is refused\n');
    failed = 1;
  }
  if (ownRun) {
    closeRun(ownRun, refused ? 'interrupted' : (failed ? 'failed' : 'passed'));
    for (const line of formatHarvest(harvest({ root: ROOT, last: 10 }))) process.stdout.write(`${line}\n`);
    startLateNews({ root: ROOT });
  }
  // Let Node drain stdout/stderr before ending. The recipe's inherited stdout is unbuffered, while
  // the runner's own NOT RUN / gate heading can otherwise be lost when capture uses a pipe.
  process.exit(refused ? GATE_SLOT_BUSY_EXIT : (failed ? 1 : 0));
}

// Never print arbitrary peer metadata. This runs only after the reuse decision.
export function reuseClasses({ hostClass, consumerClass }) {
  const label = value => ['x86-64-v2', 'x86-64-v2,x86-64-v3'].includes(value) ? value : 'unmeasured';
  return `producer class ${label(hostClass)}, consumer class ${label(consumerClass)}`;
}
