// The repository files a Python program loads, read from its text (gate-input-audit.mjs programReads).
//
// A Rust test that runs a Python program names the program alone, and the program imports others: berth
// loads .claude/scripts/_lib/session.py at its first line of work, so a key that holds berth and not
// session.py reuses a green the changed module would have turned red. This follows what a program's
// text names exactly, in the program and in each Python file it reaches:
//   - an `import`, at any depth in the file, to a module beside it or under a directory a program on the way here builds
//     from its own `__file__` (what the tree puts on sys.path);
//   - a path built from `__file__` (`Path(__file__).resolve().parents[2] / 'a/b'`, `os.path.join(ROOT, 'a')`,
//     a name bound once to one), when it is a file.
// It proves nothing about the rest: a path held in data or in a loop, a script inside a string, a
// directory a program walks, and a program in another language are not followed. The Rust statement that
// runs the program declares those (`// gate-reads:`).
import { posix } from 'node:path';

/** Whether a file is a Python program: named one, or an extensionless script whose first line runs one. */
export function isPython(path, text) {
  if (path.endsWith('.py')) return true;
  return !posix.basename(path).includes('.') && /^#![^\n]*\bpython[\d.]*\s*(?:\n|$)/.test(text);
}

const TOKEN = /\\\r?\n|[^\S\n]+|#[^\n]*|(?:[rRuU]|[bB][rR]?|[rR][bB])?(?:'''(?:\\[\s\S]|[^\\])*?'''|"""(?:\\[\s\S]|[^\\])*?"""|'(?:\\[\s\S]|[^'\\\n])*'|"(?:\\[\s\S]|[^"\\\n])*")|[A-Za-z_]\w*|\d+|\n|[\s\S]/gy;

/** Python tokens: names, numbers, punctuation, newlines, and strings whole. A formatted string has no value. */
function pythonTokens(text) {
  const out = [];
  let line = 1;
  let depth = 0;
  for (const [raw] of text.matchAll(TOKEN)) {
    const at = line;
    line += raw.split('\n').length - 1;
    if (/^(?:\\\r?\n|[^\S\n]+|#)/.test(raw)) continue;
    if (raw === '\n' && depth) continue;
    if ('([{'.includes(raw)) depth++;
    else if (')]}'.includes(raw)) depth = Math.max(0, depth - 1);
    const string = raw.match(/^([rRuUbB]*)('''|"""|'|")([\s\S]*)\2$/);
    // `f'…'` lexes as the name f and a string: such a string is no literal path.
    const formatted = string && /^(?:[fF][rR]?|[rR][fF])$/.test(out.at(-1)?.text ?? '') && !out.at(-1).string;
    out.push({ text: raw, line: at, string: Boolean(string), value: string && !formatted && !string[3].includes('\\') ? string[3] : undefined });
  }
  return out;
}

/** Repo-relative, or null when it leaves the repository. */
function inside(path) {
  const normal = posix.normalize(path);
  return normal === '..' || normal.startsWith('../') || normal.startsWith('/') ? null : normal;
}

const SAME = new Set(['resolve', 'absolute', 'as_posix', 'expanduser']);
const WRAP = new Set(['Path', 'pathlib.Path', 'str', 'os.fspath', 'os.path.realpath', 'os.path.abspath', 'os.path.normpath']);

/** The path expression at `start`, as `{ path, end }`, or null when it is not built from `__file__` and literals. */
function pathAt(ts, start, file, names) {
  let i = start;
  let value = null;
  const punct = (at, text) => ts[at]?.text === text && !ts[at].string;
  if (punct(i, '(')) {
    const inner = pathAt(ts, i + 1, file, names);
    if (!inner || !punct(inner.end, ')')) return null;
    value = inner.path; i = inner.end + 1;
  } else if (/^[A-Za-z_]\w*$/.test(ts[i]?.text ?? '')) {
    let name = ts[i].text;
    let end = i + 1;
    while (punct(end, '.') && /^[A-Za-z_]\w*$/.test(ts[end + 1]?.text ?? '') && !names.has(name) && name !== '__file__') {
      name += `.${ts[end + 1].text}`; end += 2;
    }
    if (name === '__file__') { value = file; i = end; }
    else if (names.has(name)) { value = names.get(name); i = end; }
    else if (punct(end, '(')) {
      const first = pathAt(ts, end + 1, file, names);
      if (!first) return null;
      value = first.path; i = first.end;
      if (name === 'os.path.join') {
        while (punct(i, ',') && ts[i + 1]?.value !== undefined) { value = posix.join(value, ts[i + 1].value); i += 2; }
      } else if (name === 'os.path.dirname') value = posix.dirname(value);
      else if (!WRAP.has(name)) return null;
      if (punct(i, ',') && punct(i + 1, ')')) i++;
      if (!punct(i, ')')) return null;
      i++;
    } else return null;
  } else return null;
  for (;;) {
    if (value === null || inside(value) === null) return null;
    if (punct(i, '/') && ts[i + 1]?.value !== undefined) {
      if (ts[i + 1].value.startsWith('/')) return null;
      value = posix.join(value, ts[i + 1].value); i += 2;
    } else if (punct(i, '.') && ts[i + 1]?.text === 'parent') { value = posix.dirname(value); i += 2; }
    else if (punct(i, '.') && ts[i + 1]?.text === 'parents' && punct(i + 2, '[') && /^\d+$/.test(ts[i + 3]?.text ?? '') && punct(i + 4, ']')) {
      for (let n = Number(ts[i + 3].text); n >= 0; n--) value = value === '.' ? '..' : posix.dirname(value);
      i += 5;
    } else if (punct(i, '.') && punct(i + 2, '(') && SAME.has(ts[i + 1]?.text) && punct(i + 3, ')')) i += 4;
    else if (punct(i, '.') && punct(i + 2, '(') && ['with_name', 'joinpath'].includes(ts[i + 1]?.text)
      && ts[i + 3]?.value !== undefined && punct(i + 4, ')')) {
      value = posix.join(ts[i + 1].text === 'with_name' ? posix.dirname(value) : value, ts[i + 3].value); i += 5;
    } else return { path: inside(value), end: i };
  }
}

/** `{ paths, imports }` of one Python text: each built path and each imported module, with its line. */
export function pythonReferences(file, text) {
  const ts = pythonTokens(text);
  const statement = i => i === 0 || (!ts[i - 1].string && ['\n', ';', ':'].includes(ts[i - 1].text));
  const names = new Map();
  const dropped = new Set();
  for (let i = 0; i < ts.length; i++) {
    if (!statement(i) || !/^[A-Za-z_]\w*$/.test(ts[i].text) || ts[i + 1]?.text !== '=' || ts[i + 2]?.text === '=') continue;
    const name = ts[i].text;
    const bound = pathAt(ts, i + 2, file, names);
    const whole = bound && (ts[bound.end] === undefined || ['\n', ';'].includes(ts[bound.end].text)) ? bound.path : null;
    // A name bound to two values means neither.
    if (dropped.has(name) || whole === null || (names.has(name) && names.get(name) !== whole)) { dropped.add(name); names.delete(name); }
    else names.set(name, whole);
  }
  const paths = [];
  const imports = [];
  for (let i = 0; i < ts.length; i++) {
    if (statement(i) && ['import', 'from'].includes(ts[i].text)) {
      const line = ts[i].line;
      const dotted = at => {
        let end = at;
        while (ts[end] && !ts[end].string && (ts[end].text === '.' || (/^[A-Za-z_]\w*$/.test(ts[end].text) && ts[end].text !== 'import'
          && (end === at || ts[end - 1].text === '.')))) end++;
        return { module: ts.slice(at, end).map(t => t.text).join(''), end };
      };
      const list = (at, add) => {
        while (ts[at] && !['\n', ';', ')'].includes(ts[at].text)) {
          if (ts[at].text === '(') { at++; continue; }
          const { module, end } = dotted(at);
          if (module) add(module);
          at = Math.max(end, at + 1);
          while (ts[at] && ![',', '\n', ';', ')'].includes(ts[at].text)) at++;
          if (ts[at]?.text === ',') at++;
          while (ts[at]?.text === '\n' && ts[at + 1]?.text === ')') at++;
        }
      };
      if (ts[i].text === 'import') list(i + 1, module => imports.push({ module, line }));
      else {
        const { module, end } = dotted(i + 1);
        if (module && ts[end]?.text === 'import') {
          imports.push({ module, line });
          list(end + 1, name => imports.push({ module: module.endsWith('.') ? module + name : `${module}.${name}`, line }));
        }
      }
      continue;
    }
    if (ts[i].string || (i > 0 && ts[i - 1].text === '.' && !ts[i - 1].string)) continue;
    const built = pathAt(ts, i, file, names);
    if (built && built.end > i + 1) { paths.push({ path: built.path, line: ts[i].line }); i = built.end - 1; }
  }
  return { paths, imports };
}

/**
 * Every repository file the Python program `program` reaches, as `{ file, line, path }` rows (`file` names
 * it, `path` is it), the program itself left out. `read(path)` returns a repository file's text, or null
 * when no file is there. A program that is not Python reaches nothing here.
 */
export function pythonReads(program, read) {
  const text = read(program);
  if (text === null || !isPython(program, text)) return [];
  const rows = [];
  const parsed = new Map();
  // Every directory a reached file names may be on sys.path; the program's own directory always is.
  const dirs = new Set([posix.dirname(program)]);
  const load = (path, by) => {
    if (parsed.has(path)) return;
    const body = read(path);
    if (body === null) return;
    if (by) rows.push({ file: by.file, line: by.line, path });
    parsed.set(path, isPython(path, body) ? pythonReferences(path, body) : { paths: [], imports: [] });
  };
  load(program, null);
  for (let before = -1; before !== parsed.size + dirs.size;) {
    before = parsed.size + dirs.size;
    for (const [file, { paths, imports }] of [...parsed]) {
      for (const { path, line } of paths) {
        if (read(path) === null) dirs.add(path);
        else load(path, { file, line });
      }
      for (const { module, line } of imports) {
        const up = module.match(/^\.*/)[0].length;
        const parts = module.slice(up).split('.').filter(Boolean);
        const bases = up ? [posix.join(posix.dirname(file), ...Array(up - 1).fill('..'))] : [posix.dirname(file), ...dirs];
        for (const base of bases) {
          for (let n = 1; n <= parts.length; n++) {
            const at = posix.join(base, ...parts.slice(0, n));
            for (const found of [`${at}.py`, `${at}/__init__.py`]) if (inside(found) !== null) load(found, { file, line });
          }
        }
      }
    }
  }
  return rows;
}
