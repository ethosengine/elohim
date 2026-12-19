// CD-jenkins-shadow. Read only the local harvest. Never dispatch, settle or admit.
import { createHash, verify } from 'node:crypto';
import { deviceRoot } from './gate-evidence.mjs';
import { deviceEprResolution } from './device-epr.mjs';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { ciHardware, noteEpoch, readBuildNote } from './scripts/brit-attest.mjs';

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

// Canonical v3 material already binds the recipe, driver, manifest and tools.
// Independently name the method subset of those same locally computed bytes.
export function jenkinsMethod(material) {
  const { v, project, run, recipeFile, runner, manifest, compilerTools, env, rustc } = JSON.parse(material);
  if (v !== 3 || !project || !run || !recipeFile || !runner || !manifest) return null;
  return createHash('sha256').update(JSON.stringify({
    v, project, run, recipeFile, runner, manifest, compilerTools, env, rustc,
  })).digest('hex');
}

// Decode only the Ed25519 did:key form named in grantsCarry.
function publicKey(did) {
  const alphabet = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz';
  if (!/^did:key:z6Mk[1-9A-HJ-NP-Za-km-z]{44}$/.test(did)) return null;
  let n = 0n;
  for (const digit of did.slice(9)) n = n * 58n + BigInt(alphabet.indexOf(digit));
  const hex = n.toString(16);
  if (!/^ed01[0-9a-f]{64}$/.test(hex)) return null;
  return { format: 'jwk', key: { kty: 'OKP', crv: 'Ed25519', x: Buffer.from(hex.slice(4), 'hex').toString('base64url') } };
}

// A pin names the exact operator-designated service grant. It is never taken
// from the graph. A native verifier restricted to this device's grants must
// refuse a remote service. Never discard that check or use a device note instead.
function signedReading({ root, project, commit, evidence, spawn, env }, node, gate) {
  const grant = env?.GATE_JENKINS_GRANT;
  if (typeof grant !== 'string' || !/^b[a-z2-7]{50,100}$/.test(grant)) return 'service grant not pinned';
  const service = env.GATE_JENKINS_SERVICE;
  const sponsor = env.GATE_JENKINS_SPONSOR;
  if (typeof sponsor !== 'string' || !/^human:[a-zA-Z0-9_.-]+$/.test(sponsor)) return 'service sponsor not pinned';
  const key = publicKey(service);
  if (!key) return 'service signer not pinned';
  if (typeof gate.receipt !== 'string' || gate.receipt.length > 4096
      || !/^[A-Za-z0-9_-]+\.[A-Za-z0-9_-]{86}$/.test(gate.receipt)) return 'invalid execution receipt';
  const [body, signature] = gate.receipt.split('.');
  const bytes = Buffer.from(body, 'base64url');
  const sig = Buffer.from(signature, 'base64url');
  if (sig.toString('base64url') !== signature || bytes.toString('base64url') !== body
      || !verify(null, bytes, key, sig)) return 'service signature unverified';
  const row = JSON.parse(bytes);
  if (row.type !== 'jenkins-gate-execution@1' || row.pipeline !== 'elohim-edge'
      || node.stepName !== 'ci:elohim-edge' || row.grant !== grant || row.runner !== service
      || row.branch !== gate.branch || !row.branch || ['dev', 'main'].includes(row.branch)
      || !Number.isSafeInteger(row.build) || row.build < 1 || row.build !== gate.build
      || row.result !== gate.result || (row.result === 'SUCCESS') !== node.success) return 'execution binding unavailable';
  const expected = { project: project.name, commit, key: evidence.key, method: jenkinsMethod(evidence.material) };
  const unverified = compareJenkins(expected, { ...row, grantVerified: false });
  if (unverified !== 'service grant unverified') return unverified;

  const binary = deviceEprResolution({ env, warn: () => {} });
  if (binary.why) return 'native grant verifier unavailable';
  const store = deviceRoot(root, spawn);
  const result = spawn(binary.command, ['flow', 'carry', 'verify-grant', grant, '--json', '--root', store],
    { cwd: store, encoding: 'utf8', timeout: 5000, maxBuffer: 65536 });
  if (result.error || result.status !== 0) return unverified;
  const audit = JSON.parse(result.stdout);
  const bound = audit.verifiedBound;
  const start = Date.parse(bound?.validFrom), end = Date.parse(bound?.validUntil), exit = Date.parse(row.exitedAt);
  // Require a positive typed service bound from the independent audit. Current
  // device-only verify-grant cannot supply this, so even a real device grant
  // with the same runner and matching projects remains insufficient.
  if (audit.status !== 'verified' || audit.commitment !== grant || bound?.runner !== service
      || !Array.isArray(audit.checks) || !audit.checks.length || !audit.checks.every(c => c.passed === true)
      || bound.kind !== 'service-grant@1' || bound.service !== 'service:jenkins'
      || bound.mode !== 'gate-only' || bound.steward !== sponsor
      || !Array.isArray(bound.projects) || !bound.projects.includes(project.name)
      || !Array.isArray(bound.refs) || !bound.refs.includes(row.branch)
      || !(start <= exit && exit <= Date.now() && Date.now() < end)) return unverified;
  return compareJenkins(expected, { ...row, grantVerified: true });
}

export function jenkinsReading({ root, project, commit, evidence, spawn, verifyExecution, env }) {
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
  const hardware = ciHardware(node);
  if (node.stepName !== step || hardware?.performer !== 'service:jenkins') return 'different pipeline or performer';
  if (noteEpoch(node).commit !== commit) return 'commit binding unavailable';
  // Today's ci:<pipeline> hashes a tree. ci:<pipeline>:<step> hashes an
  // artifact build. Neither establishes gate method, grant or gate-only mode.
  if (hardware.inputsHashKind === 'tree') {
    const gate = hardware.gateExecution;
    if (gate) return signedReading({ root, project, commit, evidence, spawn, env }, node, gate);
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
