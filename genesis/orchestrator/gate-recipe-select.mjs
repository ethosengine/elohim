// Recipe-scoped selection for a root-justfile change. This changes selection only; the gate key,
// evidence lookup and reuse decision remain owned by gate-recipe-key.mjs / gate-evidence.mjs.
// Default shadow reports the counterfactual and returns today's project array unchanged. `add`
// enforces additions only. `on` also drops gates selected solely by `buildProcess: justfile`; that
// key-narrowing mode is implemented for review but awaits the steward's ruling.

import { spawnSync } from 'node:child_process';
import { parseRefs } from './doc-cut-guard.mjs';
import {
  SUITE_READ_LISTS, UNAUDITED_RECIPE_PROJECTS, suiteReadSet,
} from './gate-input-audit.mjs';
import {
  recipeClosureAt, recipeIntegrationBase, recipeOtherHolder,
} from './gate-recipe-key.mjs';

const ZERO = /^0+$/;

// Selection's own subprocess budget, per process, apart from the recipe-key shadow's: selection
// runs before any gate, and sharing one budget made every later gate's recipe-key line read
// "budget spent" (and, under add, a spent shared budget would select every root-just gate).
export const SELECT_BUDGET = Object.freeze({ totalMs: 5000, callMs: 2000 });
let selectBudget = { ...SELECT_BUDGET, spentMs: 0, exhausted: false };

/** Reset selection's budget (tests). */
export function resetRecipeSelectBudget({ totalMs = SELECT_BUDGET.totalMs, callMs = SELECT_BUDGET.callMs } = {}) {
  selectBudget = { totalMs, callMs, spentMs: 0, exhausted: false };
}

/** Run `fn` (synchronous) with a selection budget of its own, and put the live one back, also when it throws. */
export function withPrivateSelectBudget(fn) {
  const live = selectBudget;
  resetRecipeSelectBudget();
  try { return fn(); } finally { selectBudget = live; }
}

/** Whether selection's own budget is spent. */
export function recipeSelectBudgetExhausted() {
  return selectBudget.exhausted;
}

/** A spawn bounded by what is left of selection's budget, SIGKILL at it, its time counted. */
export function recipeSelectSpawn(spawn = spawnSync) {
  return (bin, args, opts = {}) => {
    const left = selectBudget.totalMs - selectBudget.spentMs;
    if (left <= 0) {
      selectBudget.exhausted = true;
      return { status: null, stdout: '', stderr: '', error: { code: 'EBUDGET' } };
    }
    const started = Date.now();
    try {
      return spawn(bin, args, {
        ...opts, timeout: Math.max(1, Math.floor(Math.min(selectBudget.callMs, left))), killSignal: 'SIGKILL',
      });
    } finally {
      selectBudget.spentMs += Date.now() - started;
      if (selectBudget.spentMs >= selectBudget.totalMs) selectBudget.exhausted = true;
    }
  };
}
const short = value => String(value || 'unknown').slice(0, 9);

export function recipeSelectMode(env = process.env) {
  const value = String(env.GATE_RECIPE_SELECT || '').trim();
  if (value === 'off') return 'off';
  return ['shadow', 'add', 'on'].includes(value) ? value : 'shadow';
}

function resolves(root, commit, run) {
  if (!commit || ZERO.test(commit)) return false;
  const result = run('git', ['rev-parse', '--verify', '--quiet', `${commit}^{commit}`], {
    cwd: root, encoding: 'utf8',
  });
  return result?.status === 0;
}

/**
 * Comparison ranges for selection. A push compares each pushed sha with that ref's destination
 * tip. A new or locally absent destination falls back to the same integration-base resolver as
 * recipe-key shadow. Outside a push the integration base is compared with HEAD.
 */
export function recipeSelectionRanges({
  root, env = process.env, run, head = 'HEAD', base = null,
  integrationBase = recipeIntegrationBase, refs = parseRefs,
}) {
  if (env.GATE_PUSH_REFS !== undefined) {
    return refs(env.GATE_PUSH_REFS).map(ref => {
      let comparison = ref.remote;
      let fallback = null;
      if (ZERO.test(ref.remote || '') || !resolves(root, ref.remote, run)) {
        const why = ZERO.test(ref.remote || '') ? 'new ref' : `destination ${short(ref.remote)} is unavailable`;
        comparison = integrationBase(root, ref.local, run);
        fallback = comparison
          ? `${ref.ref} uses integration base ${short(comparison)} (${why})`
          : `${ref.ref} has no integration base (${why})`;
      }
      return comparison
        ? { base: comparison, head: ref.local, ref: ref.ref, fallback }
        : { base: null, head: ref.local, ref: ref.ref, fallback, why: 'no integration base resolves' };
    });
  }
  const comparison = base || integrationBase(root, head, run);
  return comparison
    ? [{ base: comparison, head }]
    : [{ base: null, head, why: 'neither origin/dev nor dev resolves' }];
}

function selectionMaterial(project, { root, commit, run }) {
  if (UNAUDITED_RECIPE_PROJECTS.includes(project.name)) return { reads: { scope: 'tree' } };
  const list = SUITE_READ_LISTS[project.name];
  if (!list) return { reads: { scope: 'paths', oids: [] } };
  const result = run('git', ['show', `${commit}:${list}`], { cwd: root, encoding: 'utf8' });
  if (result?.status !== 0) return null;
  const reads = suiteReadSet(result.stdout, list);
  if (!reads || reads.unresolved.length) return null;
  return { reads: { scope: 'paths', oids: reads.paths.map(path => ({ path, oid: null })) } };
}

function defaultHolder(project, { root, commit, run }) {
  const material = selectionMaterial(project, { root, commit, run });
  return recipeOtherHolder(project, material, {
    root, commit, run,
    // Selection is about independent reads and declarations. The root-just recipe file itself is
    // not an independent holder, and the existing whole-tree key remains unchanged and shadowed.
    includeProjectTree: false,
    directInputs: project.inputs,
    recipePath: project.run?.kind === 'root-just' ? 'justfile' : null,
  });
}

function onlyRecipeProcessReason(project) {
  return project.run?.kind === 'root-just' && project.reasons?.length > 0 &&
    project.reasons.every(reason => reason === 'buildProcess: justfile');
}

const format = (projects, reasons, empty = 'none') => projects.length
  ? projects.map(project => `${project.name} (${reasons.get(project.name)})`).join(', ')
  : empty;

/**
 * Apply the recipe-scoped counterfactual to today's selected projects. Closure and holder readers
 * are injectable so tests never need a real repository. Every default subprocess uses
 * selection's own budget and deadline (SELECT_BUDGET), apart from the recipe-key shadow's.
 */
export function recipeSelectProjects({
  root, changedFiles, today, registry, env = process.env, spawn = spawnSync,
  log = line => process.stderr.write(`${line}\n`), ranges = null, head = 'HEAD', base = null,
  closureAt = recipeClosureAt, holder = defaultHolder, integrationBase = recipeIntegrationBase,
  refs = parseRefs, run = null, budgetExhausted = recipeSelectBudgetExhausted,
}) {
  const mode = recipeSelectMode(env);
  if (mode === 'off' || !changedFiles.includes('justfile')) return today;

  const bounded = run || recipeSelectSpawn(spawn);
  const comparisons = ranges || recipeSelectionRanges({
    root, env, run: bounded, head, base, integrationBase, refs,
  });
  const selected = new Map();
  const projects = [...registry.values()];

  for (const project of projects) {
    let held = {};
    const commits = [...new Set(comparisons.map(range => range.head).filter(Boolean))];
    for (const commit of commits) {
      try {
        held = holder(project, { root, commit, run: bounded, env });
      } catch (error) {
        held = { unknown: String(error?.message || error).split('\n')[0] };
      }
      if (held.holder || held.unknown) break;
    }
    if (held.holder) {
      selected.set(project.name, 'reads the justfile');
      continue;
    }
    // Non-root recipes are never compared with the root justfile. A known independent read above
    // may add them (orchestrator's two halves); otherwise today's rule is untouched.
    if (project.run?.kind !== 'root-just') continue;
    if (held.unknown) {
      selected.set(project.name, `unknown: ${held.unknown}`);
      continue;
    }

    let moved = false;
    let unknown = null;
    for (const range of comparisons) {
      if (!range.base || !range.head) {
        unknown = range.why || 'comparison range unavailable';
        break;
      }
      if (budgetExhausted()) {
        unknown = 'the selection budget is spent';
        break;
      }
      const before = closureAt(root, range.base, project.run.recipe, { env, run: bounded, spawn });
      const after = closureAt(root, range.head, project.run.recipe, { env, run: bounded, spawn });
      if (budgetExhausted()) {
        unknown = 'the selection budget is spent';
        break;
      }
      if (before?.why || after?.why || !before?.digest || !after?.digest) {
        unknown = before?.why || after?.why || 'recipe closure has no digest';
        break;
      }
      if (before.digest !== after.digest) moved = true;
    }
    if (unknown) selected.set(project.name, `unknown: ${unknown}`);
    else if (moved) selected.set(project.name, 'recipe moved');
  }

  const todayNames = new Set(today.map(project => project.name));
  const added = projects.filter(project => selected.has(project.name) && !todayNames.has(project.name));
  const dropped = today.filter(project => onlyRecipeProcessReason(project) && !selected.has(project.name));
  const droppedNames = new Set(dropped.map(project => project.name));
  const scoped = [
    ...today.filter(project => !droppedNames.has(project.name)),
    ...added,
  ];
  const kept = today.filter(project => selected.has(project.name));
  const droppedReasons = new Map(dropped.map(project => [project.name, 'recipe unchanged']));
  const bases = [...new Set(comparisons.map(range => range.base && short(range.base)).filter(Boolean))];
  const since = bases.length ? bases.join(', ') : 'an unknown base';
  const fallbacks = comparisons.map(range => range.fallback).filter(Boolean);
  log(`[gate] recipe-select (${mode}): justfile changed since ${since}; today ${today.length}, recipe-scoped ${scoped.length}; ` +
    `added: ${format(added, selected)}; dropped: ${format(dropped, droppedReasons)}; kept: ${format(kept, selected)}` +
    `${fallbacks.length ? `; fallback: ${fallbacks.join(', ')}` : ''}`);

  if (mode === 'on') return scoped;
  if (mode === 'add') return [...today, ...added];
  return today;
}
