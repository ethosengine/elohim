import { catBlobs } from './fleet-roll-guard.mjs';
import { gitEnv, moduleStore, treeEntries } from './suite-inventory.mjs';

// Shared compiler runners are execution inputs, never CI dispatch sources. pool-lib.sh is sourced
// by run-local-gate.sh for every cargo gate and resolves the slot it builds in (row 28).
export const COMPILER_GATE_INPUTS = [
  'genesis/orchestrator/cargo-lint.mjs',
  'genesis/orchestrator/gate-steps.sh',
  'genesis/agentic/bin/pool-lib.sh',
];

// _gate-eprfs runs these repository programs: its script, the ingest it calls, and the programs
// those run. Key the recipe that runs them, and use the same paths when checking the working tree
// and sibling governance.
export const EPRFS_PROGRAMS = [
  'scripts/ci/publish_eprfs.py',
  'genesis/orchestrator/eprfs-produce.sh',
  'genesis/orchestrator/gate-eprfs.sh',
  'genesis/orchestrator/eprfs-ingest.sh',
  'genesis/orchestrator/native-build-path.sh',
];

// Every root-just recipe whose body is a repository script (F3 slice 1, ruling H5): the recipe's
// key covers the programs it runs, whatever else the justfile holds.
export const RECIPE_PROGRAMS = Object.freeze({
  '_gate-doorway': Object.freeze(['genesis/orchestrator/gate-doorway.sh']),
  '_gate-eprfs': Object.freeze([...EPRFS_PROGRAMS]),
  '_gate-eprfs-live-corpus': Object.freeze(['genesis/orchestrator/gate-eprfs-live-corpus.sh']),
  '_gate-elohim-storage': Object.freeze(['genesis/orchestrator/gate-elohim-storage.sh', 'scripts/ci/check-image-include-targets.py']),
  '_gate-memory-ceremony': Object.freeze(['genesis/orchestrator/gate-memory-ceremony.sh']),
  '_gate-steward-node': Object.freeze(['genesis/orchestrator/gate-steward-node.sh']),
});

// D5: "the space never rides what it upgrades". A sibling verdict cannot judge candidate
// bytes that change the gate, its crossing substrate, admission, or measure vocabulary.
export const SIBLING_REUSE_GOVERNANCE_PATHS = Object.freeze([
  ...COMPILER_GATE_INPUTS,
  ...new Set(Object.values(RECIPE_PROGRAMS).flat()),
  'genesis/orchestrator/attested-list.mjs',
  'genesis/orchestrator/file-lock.mjs',
  'genesis/orchestrator/enrich-sample.mjs',
  'genesis/orchestrator/submodule-source.mjs',
  '.epr-meta/rust-style-policy.json',
  '.epr-meta/rust-style/**',
  'genesis/docs/rust-style-guide.md',
  'genesis/orchestrator/run-local-gate.sh',
  'genesis/orchestrator/rust-style.sh',
  'genesis/orchestrator/rust-style-build-env.sh',
  'genesis/orchestrator/rust-style/**',
  // The hook decides which gates a push runs, the range script names the files it changed, and the
  // table says which paths the per-gate fence may tell apart.
  '.husky/**',
  'genesis/orchestrator/push-changed-files.sh',
  'genesis/orchestrator/gate-fence-scope.json',
  'genesis/orchestrator/gate-bootstrap-inventory.json',
  'genesis/orchestrator/gate-evidence.mjs',
  'genesis/orchestrator/gate-runner.mjs',
  'genesis/orchestrator/gate-*.mjs',
  'genesis/orchestrator/ci-ignore.mjs',
  'genesis/orchestrator/cargo-affected.mjs',
  'genesis/orchestrator/crate-keys.mjs',
  'genesis/orchestrator/device-epr.mjs',
  'genesis/orchestrator/graph-walker.mjs',
  'genesis/orchestrator/manifest-utils.mjs',
  'genesis/orchestrator/pipeline-registry.mjs',
  'genesis/orchestrator/scripts/brit-attest.mjs',
  'genesis/orchestrator/fleet-roll-guard.mjs',
  'genesis/orchestrator/restart-forecast.mjs',
  'genesis/orchestrator/doc-cut-guard.mjs',
  'genesis/orchestrator/station-tick-guard.mjs',
  'genesis/orchestrator/station-check-guard.mjs',
  'genesis/orchestrator/c-baseline.mjs',
  'genesis/orchestrator/suite-run.mjs',
  'genesis/orchestrator/hc-shell-fixture.mjs',
  'genesis/orchestrator/household.mjs',
  'genesis/agentic/compute/household-check.mjs',
  'genesis/orchestrator/suite-env.mjs',
  'genesis/orchestrator/suite-reads.json',
  'genesis/orchestrator/suite-inventory.mjs',
  'genesis/orchestrator/suite-skips.mjs',
  'genesis/agentic/bin/held-tool-watch',
  '.epr-meta/elohim/packages/hooks/held-tool-ensure.json',
  '.claude/hooks/held-tool-ensure.py',
  '.codex/hooks/held-tool-ensure.py',
  'genesis/agentic/pool-policy.json',
  'elohim/eprfs/eprfs-peer/**',
  'elohim/eprfs/epr-cli/src/peer.rs',
  '.claude/epr-meta/measures.yaml',
  '.ci-ignore',
]);

// The rules split by kind once: a whole tree is classed for every gate.
const EXACT_RULES = new Set(SIBLING_REUSE_GOVERNANCE_PATHS.filter(rule => !rule.includes('*')));
const TREE_RULES = SIBLING_REUSE_GOVERNANCE_PATHS.filter(rule => rule.endsWith('/**')).map(rule => rule.slice(0, -2));
const GLOB_RULES = SIBLING_REUSE_GOVERNANCE_PATHS.filter(rule => rule.includes('*') && !rule.endsWith('/**'))
  .map(rule => rule.split('*'));

export function isSiblingGovernancePath(path) {
  return EXACT_RULES.has(path) || TREE_RULES.some(dir => path.startsWith(dir))
    || GLOB_RULES.some(([before, after]) => path.startsWith(before) && path.endsWith(after));
}

export const isManifestPath = path => path === 'build-manifest.json' || path.endsWith('/build-manifest.json');

// moduleStore asks these of the same folder for every pin. One traversal asks once and keeps only an
// answer that succeeded: the store found is still asked for the commit, so an old one can only refuse.
const FOLDER_QUESTIONS = new Set(['rev-parse --path-format=absolute --git-common-dir', 'worktree list --porcelain -z']);

/** Read the registry at its immutable superproject and module pins, including unchanged
 * consumers of a changed step. No checkout or fetch. A missing store withholds equality.
 * A nested pin (e.g. rakia's brit) may already be held under its path in the outer checkout.
 * Only a store that actually contains the requested commit can supply its bytes.
 */
export function manifestsAt(root, rev, spawn, cache = new Map(), options = {}) {
  const { outer = root, visiting = new Set(), entries, blobs, observeTree, prefix = '', folders = new Map() } = options;
  const key = `${root}\0${rev}`;
  // An observer needs the entries at each mounted path, even when two paths
  // resolve to the same object store and commit.
  if (!observeTree && cache.has(key)) return cache.get(key);
  if (visiting.has(rev)) throw new Error(`recursive module pin at ${rev}`);
  const ancestors = new Set(visiting).add(rev);
  const env = { ...gitEnv(), GIT_NO_REPLACE_OBJECTS: '1', GIT_GRAFT_FILE: '/dev/null',
    GIT_NO_LAZY_FETCH: '1', GIT_ALLOW_PROTOCOL: '' };
  const read = (bin, args, opts) => {
    const question = args.join(' ');
    const kept = FOLDER_QUESTIONS.has(question) ? `${opts?.cwd}\0${question}` : null;
    if (kept && folders.has(kept)) return folders.get(kept);
    const answer = spawn(bin, args, { ...opts, env });
    if (kept && answer?.status === 0 && !answer.error) folders.set(kept, answer);
    return answer;
  };
  const tree = entries ?? treeEntries(root, rev, env, read);
  observeTree?.(tree, prefix);
  const local = tree.filter(entry => isManifestPath(entry.path));
  for (const { path, mode, type } of local) {
    if (type !== 'blob' || !['100644', '100755'].includes(mode)) throw new Error(`non-regular manifest: ${path}`);
  }
  const bytes = blobs ?? catBlobs(read, root, local.map(({ oid }) => oid));
  const manifests = local.map(({ path, oid }) => {
    const text = bytes.get(oid);
    if (typeof text !== 'string') throw new Error(`unreadable manifest: ${path}`);
    try { return { path, content: JSON.parse(text) }; }
    catch { throw new Error(`${path} is not JSON at ${rev.slice(0, 9)}`); }
  });
  for (const { type, path, oid } of tree) {
    if (type !== 'commit') continue;
    const store = moduleStore(root, path, oid, env, read) ||
      (root !== outer && moduleStore(outer, path, oid, env, read));
    // The cure names the one missing object: the pinned commit, fetched bare from the declared
    // upstream into the common store (c3-enrolment-runbook.md, Before you start, step 4).
    if (!store) {
      throw new Error(`pinned manifests unreadable: ${path} at ${oid} (no store holds that commit; `
        + `provision <common .git>/modules/${path} with brit clone --bare --revision ${oid} `
        + `<its .gitmodules url>, as c3-enrolment-runbook.md "Before you start" step 4 shows)`);
    }
    for (const row of manifestsAt(store, oid, read, cache, {
      outer, visiting: ancestors, observeTree, prefix: `${prefix}${path}/`, folders,
    })) {
      manifests.push({ ...row, path: `${path}/${row.path}` });
    }
  }
  manifests.sort((a, b) => a.path < b.path ? -1 : a.path > b.path ? 1 : 0);
  if (!observeTree) cache.set(key, manifests);
  return manifests;
}
