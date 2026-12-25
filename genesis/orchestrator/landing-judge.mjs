// What may a landing on a receiving device change? (Station F3-ready-off, rule 5.)
//
// Only the documents named here, a few at a time. None may go away, and neither may its text: a landing
// may not empty a document, put bytes there that are no text or that steer a terminal, or take away more than half of it. Half is
// counted twice: in bytes, and in letters and digits, where the same one several times in a row counts
// once. So line ends, invisible characters and one repeated letter do not stand in for a text.
// The list keeps programs, rules and configuration out: those go by the ordinary push, because a landing
// is judged by the ones the receiving device already holds. The list says what is allowed, not what is
// dangerous, because nobody can finish a list of what is dangerous.
// To allow more, add one line and have it reviewed: does any program run or obey such a file?
// The backlog is notes that people and agents read. No tag lifts a limit here, `[doc:cut]` neither: a real
// cut goes by the ordinary push. What this cannot see: a text replaced by another one of a like size, be it
// nonsense or one line many times over, and a document that several landings shorten one after the other.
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
]);

/** How many documents one landing may change, counted over all of its commits. */
export const MAX_FILES = 5;
/** How many bytes the documents may grow in one landing. What one of them loses makes no room for another. */
export const MAX_GROWTH = 64 * 1024;

// Names without another dot, a space, a quote or an accent: Git, the shell and Python spell them
// alike, and no hidden or governance directory (`.epr-meta`) fits.
const DOCUMENT = /^(?:[A-Za-z0-9_-]+\/)?[A-Za-z0-9_-]+\.md$/;
/** Names that an agent's runtime or a build obeys, wherever they lie. */
const OBEYED = new Set(['claude.md', 'agents.md', 'gemini.md', 'skill.md', 'scripts', 'node_modules']);

/** A name that is not judged yet, for a terminal: JSON.stringify leaves DEL, U+0080 to U+009F and signs that turn a line round as they are. */
const shown = path => JSON.stringify(path).replace(/[^ -~]/g, unit => `\\u${unit.charCodeAt(0).toString(16).padStart(4, '0')}`);

/** Why a landing may not change `path`, or null when it may. */
export function judgePath(path) {
  const area = ALLOWED_AREAS.find(dir => path.startsWith(dir));
  if (!area || !DOCUMENT.test(path.slice(area.length))) return 'not one of the documents a landing may change this way';
  return path.split('/').some(part => OBEYED.has(part.toLowerCase())) ? 'a name that agents or builds obey' : null;
}

/** Why one changed entry may not land this way, or null when it may. */
export function judgeEntry({ path, before, after }) {
  if ([before, after].some(mode => mode && mode !== '100644')) return 'not a plain file on both sides (a link, a submodule pin or an executable)';
  return judgePath(path) ?? (after ? null : 'it is deleted or renamed, and a landing may only add documents and change them');
}

/** Why this many documents that grow by this many bytes may not land together: no line, or one for each limit. */
function judgeSize(files, bytes, where) {
  return [files > MAX_FILES && `${where} ${files} documents, and a landing may change ${MAX_FILES}`,
    bytes > MAX_GROWTH && `${where} documents that grow by ${bytes} bytes together, and a landing may add ${MAX_GROWTH}`].filter(Boolean);
}

const OID = /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/;

/** The environment every read here uses: no caller GIT_*, no grafts, replacements or system attributes, no transport. */
export const objectEnv = () => ({ ...gitEnv(), GIT_GRAFT_FILE: '/dev/null', GIT_ATTR_NOSYSTEM: '1', GIT_ALLOW_PROTOCOL: '' });

/** `[{ path, before, after, blobs }]`, each side a mode or null and `blobs` the object ids of both, for every entry that differs between the two commits' trees. */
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
    const head = /^:(\d{6}) (\d{6}) ([0-9a-f]+) ([0-9a-f]+) [A-Z]\d*$/.exec(token);
    if (!head) throw new Error('the tree difference holds a record this reader does not know');
    const [before, after] = head.slice(1, 3).map(mode => (mode === '000000' ? null : mode));
    return [{ path: tokens[i + 1], before, after, blobs: head.slice(3) }];
  });
}

const batch = (root, format, oids, options) => git(['cat-file', format], { cwd: root, env: objectEnv(), input: oids.map(oid => `${oid}\n`).join(''), ...options });

/** Each of these allowed entries with `was` and `is`, its sizes in bytes before and after; a new document was 0. */
function withSizes(root, entries) {
  const asked = entries.flatMap(({ before, blobs: [was, is] }) => (before ? [was, is] : [is]));
  const sizes = batch(root, '--batch-check=%(objecttype) %(objectsize)', asked).split('\n').slice(0, -1).map(line => Number(/^blob (\d+)$/.exec(line)?.[1] ?? NaN));
  if (sizes.length !== asked.length || sizes.some(Number.isNaN)) throw new Error('the size of a changed document could not be read');
  return entries.map(entry => ({ ...entry, was: entry.before ? sizes.shift() : 0, is: sizes.shift() }));
}

/** The bytes that these entries add: the sum over the documents that grow. */
const growth = sized => sized.reduce((sum, { was, is }) => sum + Math.max(0, is - was), 0);

/** How many letters and digits these bytes hold, the same one in a row once. Some letters are invisible, and count nothing. */
const letters = bytes => [...bytes.toString().replace(/[^\p{L}\p{N}]|\p{Default_Ignorable_Code_Point}/gu, '').replace(/(.)\1+/gu, '$1')].length;

/** Why a document may not hold the bytes `after` where it held `before`, or null when it may. Rules, spaces and marks alone are no text. */
function judgeText(before, after) {
  if (after.includes(0) || !isUtf8(after)) return 'it holds a NUL or is not UTF-8, so it is no text';
  // Not by bytes: U+0080 to U+009F are control characters too, and their bytes are also part of other letters.
  if (/[^\P{Cc}\t\n\r]/u.test(after.toString())) return 'it holds a control character, which a terminal that shows the text could obey';
  const is = letters(after);
  if (!is) return 'it would hold no text, and a landing may not empty a document';
  const falls = (was, now, what) => (now * 2 < was ? `it falls from ${was} to ${now} ${what}, and a landing may take away half of a document at most` : null);
  return falls(before.length, after.length, 'bytes') ?? falls(letters(before), is, 'letters and digits, each run of the same one counted once');
}

/** One line for each of these entries that loses its text, or more than half of it. */
function judgeTexts(root, sized, where = '') {
  const said = batch(root, '--batch', sized.flatMap(({ before, blobs: [was, is] }) => (before ? [was, is] : [is])), { encoding: 'buffer' });
  let at = 0;
  const next = (oid, size) => {
    // Git says `<oid> blob <size>`, the bytes and a line end for each.
    const head = `${oid} blob ${size}\n`;
    const from = at + head.length;
    if (said.toString('latin1', at, from) !== head || said[from + size] !== 10) throw new Error('a changed document could not be read');
    at = from + size + 1;
    return said.subarray(from, from + size);
  };
  return sized.flatMap(({ path, before, blobs, was, is }) => {
    const old = before ? next(blobs[0], was) : Buffer.alloc(0);
    const why = judgeText(old, next(blobs[1], is));
    return why ? [`${where}${path}: ${why}`] : [];
  });
}

/**
 * `{ entries, paths, refused }` for one pair: what differs between the two, every path that the pair or
 * a commit in it changes, and one line for each change that may not land this way; with such a line
 * `paths` may be short. It throws, and the caller refuses, when the pair cannot be read.
 */
export function judgePair({ root, predecessor, candidate }) {
  const judge = (entries, where = '') => entries.map(entry => [entry.path, judgeEntry(entry)])
    .filter(([, why]) => why).map(([path, why]) => `${where}${shown(path)}: ${why}`);
  const entries = changedEntries({ root, predecessor, candidate });
  const refused = judge(entries);
  const paths = new Set(entries.map(entry => entry.path));
  const answer = () => ({ entries, paths: [...paths].sort(), refused });
  if (!refused.length) {
    const sized = withSizes(root, entries);
    refused.push(...judgeSize(paths.size, growth(sized), 'the pair changes'));
    // The sizes come first, so a text that grows too much is not read.
    if (!refused.length) refused.push(...judgeTexts(root, sized));
  }
  if (refused.length) return answer();
  let grown = 0;
  const range = git(['rev-list', '--parents', `${predecessor}..${candidate}`], { cwd: root, env: objectEnv() });
  for (const [commit, ...parents] of range.split('\n').filter(Boolean).map(line => line.split(' '))) {
    const where = `commit ${commit.slice(0, 12)}: `;
    if (parents.length !== 1) {
      refused.push(`${where}not one step from one parent`);
      continue;
    }
    const changed = changedEntries({ root, predecessor: parents[0], candidate: commit });
    for (const { path } of changed) paths.add(path);
    const no = judge(changed, where);
    refused.push(...no);
    if (no.length) continue;
    const sized = withSizes(root, changed);
    grown += growth(sized);
    if (grown <= MAX_GROWTH) refused.push(...judgeTexts(root, sized, where));
  }
  // A text that one commit adds and the next takes away stays in the history, so every commit counts.
  if (!refused.length) refused.push(...judgeSize(paths.size, grown, 'its commits change'));
  return answer();
}
