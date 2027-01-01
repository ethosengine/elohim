// Install outside the checkout. Only the operator supplies the isolated executor,
// native verifier environment and signing callback. No candidate-facing signing API.
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { createHash, verify } from 'node:crypto';
import { DEFAULT_PIPELINE, auditJenkins, jenkinsMethod, pipelineName, publicKey } from '../gate-jenkins-shadow.mjs';

export async function superviseGate({ root, env, spawn, execute, sign, request }) {
  const { project, branch, commit, build, material } = request;
  const pipeline = request.pipeline ?? DEFAULT_PIPELINE;
  const method = jenkinsMethod(material);
  const key = createHash('sha256').update(material).digest('hex');
  if (!method || !pipelineName(pipeline) || JSON.parse(material).project !== project || !/^[a-f0-9]{40}(?:[a-f0-9]{24})?$/.test(commit)
      || !Number.isSafeInteger(build) || build < 1 || request.gateOnly !== true
      || request.key !== key || request.method !== method || typeof sign !== 'function') throw Error('invalid gate request');
  const audit = () => auditJenkins({ root, env, spawn, project, branch });
  const bound = audit();
  if (!bound) throw Error('service grant unavailable');
  const startedAt = new Date().toISOString();
  const actual = await execute({ project, branch, commit, build, key, method, gateOnly: true });
  const exitedAt = new Date().toISOString();
  if (actual.project !== project || actual.commit !== commit || actual.branch !== branch || actual.build !== build
      || actual.material !== material || actual.gateOnly !== true || actual.reused !== false
      || ![0, 1].includes(actual.exitCode) || JSON.stringify(audit()) !== JSON.stringify(bound)) {
    throw Error('unverified gate execution');
  }
  const bytes = Buffer.from(JSON.stringify({
    type: 'jenkins-gate-execution@1', pipeline, project, branch, commit, build, key, method,
    runner: bound.runner, grant: env.GATE_JENKINS_GRANT, gateOnly: true, result: actual.exitCode ? 'FAILURE' : 'SUCCESS',
    validFrom: bound.validFrom, validUntil: bound.validUntil, startedAt, exitedAt,
  }));
  const signature = await sign(bytes);
  if (!Buffer.isBuffer(signature) || signature.length !== 64) throw Error('invalid signature');
  const receipt = bytes.toString('base64url') + '.' + signature.toString('base64url');
  if (!verify(null, bytes, publicKey(bound.runner), signature) || receipt.length > 4096) throw Error('invalid receipt');
  return receipt;
}

// The supervisor owns a fresh per-build outbox. Jenkins receives only the
// completed file, never the signing interface or a writable mount of the outbox.
export async function exportExecution(options, outbox) {
  const receipt = await superviseGate(options);
  writeFileSync(join(outbox, 'gate-execution.txt'), receipt, { flag: 'wx', mode: 0o644 });
}
