// CD-jenkins-shadow. Read only the local harvest. Never dispatch, settle or admit.
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { noteEpoch, readBuildNote } from './scripts/brit-attest.mjs';

export function jenkinsShadowMode(env) {
  return env.GATE_JENKINS_SHADOW === 'off' ? 'off' : 'shadow';
}

// Only a separate verification of the service grant and execution can supply
// this comparison. A value asserted inside the harvested note cannot supply it.
export function compareJenkins(expected, observed) {
  if (!observed) return 'no gate-only observation';
  if (observed.project !== expected.project || observed.commit !== expected.commit) return 'different project or commit';
  if (!expected.key || observed.key !== expected.key) return 'different closure';
  if (!expected.method || observed.method !== expected.method) return 'different or unknown method';
  if (observed.gateOnly !== true) return 'no gate-only execution';
  if (observed.grantVerified !== true) return 'service grant unverified';
  switch (observed.result) {
    case 'SUCCESS': return 'Jenkins holds a green for this closure';
    case 'FAILURE': return 'Jenkins holds a red for this closure';
    case 'ABORTED': case 'NOT_BUILT': case 'REFUSED': return 'interrupted or refused, no verdict';
    default: return 'no completed verdict';
  }
}

export function jenkinsReading({ root, project, commit, evidence, spawn, verifyExecution }) {
  if (!evidence.key) return 'local closure unavailable';
  if (evidence.dirty !== false) return 'local source dirty or unknown';
  if (!evidence.buildRefBin) return 'Brit note reader unavailable';
  const { pipeline } = JSON.parse(readFileSync(resolve(root, project.manifestPath), 'utf8'));
  if (typeof pipeline !== 'string' || !pipeline) return 'no pipeline declared';
  const step = `ci:${pipeline}`;
  const note = readBuildNote(step, commit, { buildRefBin: evidence.buildRefBin, root, spawn });
  if (note.state === 'absent') return 'no harvested Jenkins note';
  if (note.state !== 'verified') return `Jenkins note ${note.state}`;
  const { node } = note;
  if (node.stepName !== step || node.hardwareProfile?.performer !== 'service:jenkins') return 'different pipeline or performer';
  if (noteEpoch(node).commit !== commit) return 'commit binding unavailable';
  // Today's ci:<pipeline> hashes a tree. ci:<pipeline>:<step> hashes an
  // artifact build. Neither establishes gate method, grant or gate-only mode.
  if (node.hardwareProfile.inputsHashKind === 'tree') {
    const result = node.success === true ? 'passed' : node.success === false ? 'failed' : 'unknown';
    return `pipeline ${result} (tree only), no gate closure`;
  }
  if (node.inputsHash !== evidence.key) return 'different closure';
  if (!verifyExecution) return 'gate method and service grant unverified';
  const { method, observation } = verifyExecution(node, { project: project.name, commit, key: evidence.key, spawn });
  if (observation?.result === 'SUCCESS' && node.success !== true) return 'pipeline success unverified';
  return compareJenkins({ project: project.name, commit, key: evidence.key, method }, observation);
}

export function jenkinsLine(context, budget) {
  let before, began = false, message;
  try {
    budget.check('jenkins');
    before = budget.spentMs();
    budget.begin();
    began = true;
    message = jenkinsReading({ ...context, spawn: (...args) => budget.spawn(context.spawn, 'jenkins', ...args) });
    budget.check('jenkins');
  } catch {
    message = 'observation unavailable (read failed or budget exhausted)';
  } finally {
    if (began) {
      try {
        budget.end();
        budget.recordSpent(budget.spentMs() - before);
      } catch { /* observational only */ }
    }
  }
  return `[gate] ${context.project.name} Jenkins: ${message} (shadow; not admitted for reuse)\n`;
}
