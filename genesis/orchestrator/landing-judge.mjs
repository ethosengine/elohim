// What may a landing on a receiving device change? (Station F3-ready-off, rule 5.)
//
// Only the documents named here. The list keeps programs, rules and configuration out: those go by the
// ordinary push, because a landing is judged by the ones the receiving device already holds. The list
// says what is allowed, not what is dangerous, because nobody can finish a list of what is dangerous.
// To allow more, add one line and have it reviewed: does any program run or obey such a file?
//
// An allowed document can still have an effect. Gate tests quote some of these documents, and other
// files cite them, so a landing can turn a gate red. Whether the gates still pass is not asked here:
// it is the admission's question.
//
// The changed paths are read from Git's trees, never from a checkout: the pair's own difference, and
// what each commit between the two changed, because some of a push's checks read single commits.
// landing-checks.mjs asks this first, and asks nothing else about a pair that is refused here.
import { isUtf8 } from 'node:buffer';
import { git, gitEnv } from './suite-inventory.mjs';

/** Markdown documents in these directories, or one directory below them, may change. */
export const ALLOWED_AREAS = Object.freeze([
  'genesis/data/timeline/backlog/',
  'genesis/docs/superpowers/plans/',
  'genesis/docs/superpowers/specs/',
]);

// Names without another dot, a space, a quote or an accent: Git, the shell and Python spell them
// alike, and no hidden or governance directory (`.epr-meta`) fits.
const DOCUMENT = /^(?:[A-Za-z0-9_-]+\/)?[A-Za-z0-9_-]+\.md$/;
/** Names that an agent's runtime or a build obeys, wherever they lie. */
const OBEYED = new Set(['claude.md', 'agents.md', 'gemini.md', 'skill.md', 'scripts', 'node_modules']);

/** Why a landing may not change `path`, or null when it may. */
export function judgePath(path) {
  const area = ALLOWED_AREAS.find(dir => path.startsWith(dir));
  if (!area || !DOCUMENT.test(path.slice(area.length))) return 'not one of the documents a landing may change this way';
  return path.split('/').some(part => OBEYED.has(part.toLowerCase())) ? 'a name that agents or builds obey' : null;
}

/** Why one changed entry may not land this way, or null when it may. */
export function judgeEntry({ path, before, after }) {
  if ([before, after].some(mode => mode && mode !== '100644')) return 'not a plain file on both sides (a link, a submodule pin or an executable)';
  return judgePath(path);
}

const OID = /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/;

/** The environment every read here uses: no caller GIT_*, no grafts, replacements or system attributes, no transport. */
export const objectEnv = () => ({ ...gitEnv(), GIT_GRAFT_FILE: '/dev/null', GIT_ATTR_NOSYSTEM: '1', GIT_ALLOW_PROTOCOL: '' });

/** `[{ path, before, after }]`, each side a mode or null, for every entry that differs between the two commits' trees. */
export function changedEntries({ root, predecessor, candidate }) {
  for (const oid of [predecessor, candidate]) {
    if (!OID.test(String(oid))) throw new Error(`not a full commit id: ${oid}`);
    if (git(['cat-file', '-t', oid], { cwd: root, env: objectEnv() }).trim() !== 'commit') throw new Error(`not a commit: ${oid}`);
  }
  const out = git(['diff-tree', '-r', '-z', '--raw', '--no-abbrev', '--no-renames', '--no-ext-diff', '--ignore-submodules=none',
    predecessor, candidate, '--'], { cwd: root, env: objectEnv(), encoding: 'buffer' });
  if (!isUtf8(out)) throw new Error('a changed path is not UTF-8');
  const tokens = out.toString().split('\0');
  if (tokens.pop() !== '' || tokens.length % 2) throw new Error('the tree difference ended inside a record');
  return tokens.flatMap((token, i) => {
    if (i % 2) return [];
    const head = /^:(\d{6}) (\d{6}) [0-9a-f]+ [0-9a-f]+ [A-Z]\d*$/.exec(token);
    if (!head) throw new Error('the tree difference holds a record this reader does not know');
    const [before, after] = head.slice(1).map(mode => (mode === '000000' ? null : mode));
    return [{ path: tokens[i + 1], before, after }];
  });
}

/**
 * `{ entries, paths, refused }` for one pair: what differs between the two, every path that the pair or
 * a commit in it changes, and one line for each change that may not land this way; with such a line
 * `paths` may be short. It throws, and the caller refuses, when the pair cannot be read.
 */
export function judgePair({ root, predecessor, candidate }) {
  const judge = (entries, where = '') => entries.map(entry => [entry.path, judgeEntry(entry)])
    .filter(([, why]) => why).map(([path, why]) => `${where}${path}: ${why}`);
  const entries = changedEntries({ root, predecessor, candidate });
  const refused = judge(entries);
  const paths = new Set(entries.map(entry => entry.path));
  const answer = () => ({ entries, paths: [...paths].sort(), refused });
  if (refused.length) return answer();
  const range = git(['rev-list', '--parents', `${predecessor}..${candidate}`], { cwd: root, env: objectEnv() });
  for (const [commit, ...parents] of range.split('\n').filter(Boolean).map(line => line.split(' '))) {
    const where = `commit ${commit.slice(0, 12)}: `;
    if (parents.length !== 1) {
      refused.push(`${where}not one step from one parent`);
      continue;
    }
    const changed = changedEntries({ root, predecessor: parents[0], candidate: commit });
    for (const { path } of changed) paths.add(path);
    refused.push(...judge(changed, where));
  }
  return answer();
}
