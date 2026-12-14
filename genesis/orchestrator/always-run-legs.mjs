#!/usr/bin/env node
// Station push-gate-pays-once/CD-always-run: every pre-push leg either has a key, or a change test
// in front of it that the hook still holds, or a written reason, an owner and a retire-when for
// running on every push. always-run-legs.json is the declaration; this reads it against the hook.
// It decides nothing for a push: it is read by always-run-legs.test.mjs and printed by hand.
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export const GUARD_WINDOW_LINES = 150;
const CLASSES = new Set(['path', 'selection', 'always']);
const ALWAYS_FIELDS = ['reason', 'owner', 'retire_when'];

// GATE_READING_LEGS=$'<name>\t<policy>\t<reads>\n…' — the hook's one table of its non-project legs.
export function readingLegs(hookText) {
  const match = /^GATE_READING_LEGS=\$'(.*)'\s*$/m.exec(hookText);
  if (!match) return null;
  return match[1].split('\\n').filter(Boolean).map(row => {
    const [name, policy = '', reads = ''] = row.split('\\t');
    return { name, policy, reads };
  });
}

// Every `gate_step_reading` invocation in the hook text. The text is read as bash reads its words
// (lexShell below): a backslash-newline is removed with nothing put in its place, quotes and
// backslashes are removed from a word, `$'…'` is decoded, and a word's place in its command is
// known (a command word follows a newline, `; & && || | (`, `)`, `{`, `then`, `do`, `else`, `elif`,
// `if`, `while`, `until`, `!`, `time`, an assignment or a redirection). A call is a command word
// that is exactly `gate_step_reading` once quotes are removed and that holds no expansion; its leg,
// the second argument, must be a literal name in the same sense, and it needs a third (the
// outcome). It is reported at the line where its command word starts.
//
// Fail closed: every word, comment and here-document body that holds `gate_step` or `step_reading`
// once quotes, backslashes, `$`, braces and commas are dropped is a call as above or one of these
// shapes, or it is `unparsed`: the one function definition (`gate_step_reading() {`); a call with
// no arguments (the EXIT fill); the assignment that adds it to the exit handlers
// (`NAME="$NAME gate_step_reading"`); the helper's own dynamic fill `<status> "$reading_name"
// skipped` documented above the function; and a full-line comment. So a name bash would join and
// the scan would not (`gate_step_\<newline>reading`), one in an argument, a string, `eval`,
// `command`, `builtin`, a substitution, a variable, a brace expansion or a trailing comment, and a
// text the lexer cannot read to its end, each refuse.
const READING = 'gate_step_reading';
const STEMS = ['gate_step', 'step_reading'];
const LEG_NAME = /^[a-z][a-z0-9-]*$/;
const EXIT_LIST = /^([A-Za-z_][A-Za-z0-9_]*)="\$([A-Za-z_][A-Za-z0-9_]*) gate_step_reading"$/;

function holdsStem(text) {
  const loose = text.replace(/[{},$"'\\`]/g, '');
  return STEMS.some(stem => loose.includes(stem));
}

const META = new Set([' ', '\t', '\n', ';', '&', '|', '(', ')', '<', '>']);
const OPERATORS = [';;&', ';;', ';&', '&>>', '<<<', '<<-', '&&', '||', '|&', '&>', '<<', '<>', '<&',
  '>>', '>&', '>|', ';', '&', '|', '<', '>', '(', ')'];
const REDIRECTS = new Set(['<<<', '<<-', '&>>', '&>', '<<', '<>', '<&', '>>', '>&', '>|', '<', '>']);
const COMMAND_AFTER = new Set([';;&', ';;', ';&', '&&', '||', '|&', ';', '&', '|', '(', ')']);
const KEEP_COMMAND = new Set(['if', 'then', 'else', 'elif', 'do', 'while', 'until', '!', '{', 'time']);
const END_COMMAND = new Set(['fi', 'done', 'esac', '}', 'for', 'select', 'function', 'case', 'coproc']);
const ANSI = { a: '\x07', b: '\b', e: '\x1b', E: '\x1b', f: '\f', n: '\n', r: '\r', t: '\t', v: '\v',
  '\\': '\\', "'": "'", '"': '"', '?': '?' };

class ShellReadError extends Error {
  constructor(message, at) {
    super(message);
    this.at = at;
  }
}

// A small bash lexer: enough to find word boundaries, quoting, expansions, comments, here-document
// bodies and command position. It throws ShellReadError on a text it cannot read to its end.
export function lexShell(text) {
  const tokens = [];
  const comments = [];
  const heredocs = [];
  // Past the end of the text inside a construct opened at `open`: refuse at the opening.
  const at = (index, what, open) => {
    if (index >= text.length) throw new ShellReadError(`unterminated ${what}`, open);
  };

  // `'…'` from the opening quote; returns the index after the closing one.
  function single(index) {
    const close = text.indexOf("'", index + 1);
    if (close < 0) throw new ShellReadError('unterminated single quote', index);
    return { end: close + 1, value: text.slice(index + 1, close) };
  }

  // `$'…'` from the `$`.
  function ansi(index) {
    let value = '';
    let i = index + 2;
    for (;;) {
      at(i, "$'…' string", index);
      const c = text[i];
      if (c === "'") return { end: i + 1, value };
      if (c !== '\\') { value += c; i += 1; continue; }
      at(i + 1, "$'…' string", index);
      const e = text[i + 1];
      let match;
      if (e in ANSI) { value += ANSI[e]; i += 2; }
      else if ((match = /^[0-7]{1,3}/.exec(text.slice(i + 1, i + 4)))) {
        value += String.fromCodePoint(parseInt(match[0], 8)); i += 1 + match[0].length;
      } else if (e === 'x' && (match = /^[0-9A-Fa-f]{1,2}/.exec(text.slice(i + 2, i + 4)))) {
        value += String.fromCodePoint(parseInt(match[0], 16)); i += 2 + match[0].length;
      } else if (e === 'u' && (match = /^[0-9A-Fa-f]{1,4}/.exec(text.slice(i + 2, i + 6)))) {
        value += String.fromCodePoint(parseInt(match[0], 16)); i += 2 + match[0].length;
      } else if (e === 'U' && (match = /^[0-9A-Fa-f]{1,8}/.exec(text.slice(i + 2, i + 10)))) {
        value += String.fromCodePoint(parseInt(match[0], 16)); i += 2 + match[0].length;
      } else if (e === 'c' && i + 2 < text.length) {
        value += String.fromCodePoint(text.charCodeAt(i + 2) & 0x1f); i += 3;
      } else { value += `\\${e}`; i += 2; }
    }
  }

  // `` `…` `` from the opening backtick.
  function backtick(index) {
    let i = index + 1;
    for (;;) {
      at(i, 'backtick substitution', index);
      if (text[i] === '\\') { i += 2; continue; }
      if (text[i] === '`') return i + 1;
      i += 1;
    }
  }

  // `$((…))` from the `$`: arithmetic, read to its balancing parenthesis.
  function arithmetic(index) {
    let depth = 2;
    let i = index + 3;
    while (depth > 0) {
      at(i, 'arithmetic expansion', index);
      if (text[i] === '(') depth += 1;
      else if (text[i] === ')') depth -= 1;
      i += 1;
    }
    return i;
  }

  // `${…}` from the `$`.
  function braced(index, inDouble) {
    let depth = 1;
    let i = index + 2;
    for (;;) {
      at(i, 'parameter expansion', index);
      const c = text[i];
      if (c === '\\') { i += 2; continue; }
      if (c === '$' && text[i + 1] === "'") { i = ansi(i).end; continue; }
      if (c === "'" && !inDouble) { i = single(i).end; continue; }
      if (c === '"') { i = double(i).end; continue; }
      if (c === '`') { i = backtick(i); continue; }
      if (c === '$' && text[i + 1] === '(') { i = text[i + 2] === '(' ? arithmetic(i) : lex(i + 2, true); continue; }
      if (c === '$' && text[i + 1] === '{') { depth += 1; i += 2; continue; }
      if (c === '}') { depth -= 1; i += 1; if (depth === 0) return i; continue; }
      i += 1;
    }
  }

  // A `$` expansion that is not `$'…'` or `$"…"`; returns { end, expansion }.
  function dollar(index, inDouble) {
    const next = text[index + 1];
    if (next === '(') return { end: text[index + 2] === '(' ? arithmetic(index) : lex(index + 2, true), expansion: true };
    if (next === '{') return { end: braced(index, inDouble), expansion: true };
    const name = /^(?:[A-Za-z_][A-Za-z0-9_]*|[0-9@*#?$!-])/.exec(text.slice(index + 1));
    if (name) return { end: index + 1 + name[0].length, expansion: true };
    return { end: index + 1, expansion: false };
  }

  // `"…"` (or the `"` of `$"…"`) from the opening quote.
  function double(index) {
    let value = '';
    let expansion = false;
    let i = index + 1;
    for (;;) {
      at(i, 'double quote', index);
      const c = text[i];
      if (c === '"') return { end: i + 1, value, expansion };
      if (c === '\\') {
        at(i + 1, 'double quote', index);
        const e = text[i + 1];
        if (e === '\n') { i += 2; continue; }
        value += '$`"\\'.includes(e) ? e : `\\${e}`;
        i += 2;
        continue;
      }
      if (c === '`') { const end = backtick(i); value += text.slice(i, end); expansion = true; i = end; continue; }
      if (c === '$') {
        const read = dollar(i, true);
        value += text.slice(i, read.end);
        expansion ||= read.expansion;
        i = read.end;
        continue;
      }
      value += c;
      i += 1;
    }
  }

  // One word from `index`; returns the token.
  function word(index) {
    let value = '';
    let loose = '';
    let expansion = false;
    let i = index;
    while (i < text.length && !META.has(text[i])) {
      const c = text[i];
      if (c === '\\') {
        if (text[i + 1] === '\n') { i += 2; continue; }
        if (i + 1 >= text.length) { value += '\\'; loose += '\\'; i += 1; continue; }
        value += text[i + 1]; loose += text[i + 1]; i += 2;
        continue;
      }
      if (c === "'") { const read = single(i); value += read.value; loose += read.value; i = read.end; continue; }
      if (c === '"') {
        const read = double(i);
        value += read.value; loose += read.value; expansion ||= read.expansion; i = read.end;
        continue;
      }
      if (c === '$' && text[i + 1] === "'") { const read = ansi(i); value += read.value; loose += read.value; i = read.end; continue; }
      if (c === '$' && text[i + 1] === '"') {
        const read = double(i + 1);
        value += read.value; loose += read.value; expansion ||= read.expansion; i = read.end;
        continue;
      }
      if (c === '$') {
        const read = dollar(i, false);
        value += text.slice(i, read.end); loose += text.slice(i, read.end);
        expansion ||= read.expansion; i = read.end;
        continue;
      }
      if (c === '`') { const end = backtick(i); value += text.slice(i, end); loose += text.slice(i, end); expansion = true; i = end; continue; }
      value += c; loose += c; i += 1;
    }
    return { kind: 'word', raw: text.slice(index, i), value, loose, literal: !expansion, start: index, end: i };
  }

  // Tokens from `index` to the end of the text, or (nested) to the `)` that closes a `$(`; a nested
  // read keeps no tokens and returns the index after its `)`.
  function lex(index, nested) {
    const sink = nested ? [] : tokens;
    let i = index;
    let command = true;
    let redirect = false;
    let depth = 0;
    let cases = 0;
    let expectIn = false;
    const pending = [];
    for (;;) {
      if (i >= text.length) {
        if (nested) throw new ShellReadError('unterminated command substitution', index);
        return i;
      }
      const c = text[i];
      if (c === ' ' || c === '\t') { i += 1; continue; }
      if (c === '\\' && text[i + 1] === '\n') { i += 2; continue; }
      if (c === '\n') {
        sink.push({ kind: 'op', op: '\n', start: i, end: i + 1 });
        i += 1;
        command = true;
        for (const doc of pending.splice(0)) {
          const bodyStart = i;
          for (;;) {
            if (i >= text.length) throw new ShellReadError(`unterminated here-document ${doc.delimiter}`, bodyStart);
            const eol = text.indexOf('\n', i);
            const lineEnd = eol < 0 ? text.length : eol;
            const line = text.slice(i, lineEnd);
            i = eol < 0 ? text.length : eol + 1;
            if ((doc.strip ? line.replace(/^\t+/, '') : line) === doc.delimiter) break;
          }
          if (!nested) heredocs.push({ start: bodyStart, text: text.slice(bodyStart, i) });
        }
        continue;
      }
      if (c === '#') {
        const eol = text.indexOf('\n', i);
        const end = eol < 0 ? text.length : eol;
        if (!nested) {
          const lineStart = text.lastIndexOf('\n', i - 1) + 1;
          comments.push({ start: i, text: text.slice(i, end), fullLine: text.slice(lineStart, i).trim() === '' });
        }
        i = end;
        continue;
      }
      if ((c === '<' || c === '>') && text[i + 1] === '(') {
        const end = lex(i + 2, true);
        sink.push({ kind: 'word', raw: text.slice(i, end), value: text.slice(i, end), loose: text.slice(i, end), literal: false, start: i, end, command: false, redirect });
        redirect = false;
        command = false;
        i = end;
        continue;
      }
      const op = OPERATORS.find(candidate => text.startsWith(candidate, i));
      if (op) {
        if (op === ')' && nested && depth === 0 && cases === 0) return i + 1;
        if (op === '(') depth += 1;
        if (op === ')' && depth > 0) depth -= 1;
        sink.push({ kind: 'op', op, start: i, end: i + op.length });
        i += op.length;
        if (op === '<<' || op === '<<-') {
          while (text[i] === ' ' || text[i] === '\t') i += 1;
          const delimiter = word(i);
          pending.push({ delimiter: delimiter.value, strip: op === '<<-' });
          i = delimiter.end;
          continue;
        }
        if (REDIRECTS.has(op)) redirect = true;
        else if (COMMAND_AFTER.has(op)) command = true;
        continue;
      }
      const token = word(i);
      const fd = /^[0-9]+$/.test(token.raw) && (text[token.end] === '<' || text[token.end] === '>');
      sink.push({ ...token, command: command && !redirect && !fd, redirect, fd });
      i = token.end;
      if (redirect) { redirect = false; continue; }
      if (fd) continue;
      const bare = token.literal && token.raw === token.value;
      if (expectIn && bare && token.value === 'in') { expectIn = false; command = true; continue; }
      if (!command) continue;
      if (bare && token.value === 'case') { cases += 1; expectIn = true; command = false; continue; }
      if (bare && token.value === 'esac') { cases = Math.max(0, cases - 1); command = false; continue; }
      if (bare && KEEP_COMMAND.has(token.value)) continue;
      if (bare && END_COMMAND.has(token.value)) { command = false; continue; }
      if (/^[A-Za-z_][A-Za-z0-9_]*(?:\[[^\]]*\])?\+?=/.test(token.raw)) continue;
      command = false;
    }
  }

  lex(0, false);
  return { tokens, comments, heredocs };
}

export function scanReadingCalls(hookText) {
  const calls = [];
  const unparsed = [];
  const lineStarts = [0];
  for (let i = 0; i < hookText.length; i += 1) if (hookText[i] === '\n') lineStarts.push(i + 1);
  const lineOf = offset => {
    let low = 0;
    let high = lineStarts.length - 1;
    while (low < high) {
      const mid = (low + high + 1) >> 1;
      if (lineStarts[mid] <= offset) low = mid; else high = mid - 1;
    }
    return low + 1;
  };
  const textOf = (start, end) => {
    const first = lineOf(start);
    const last = lineOf(Math.max(start, end - 1));
    return hookText.split('\n').slice(first - 1, last).map(line => line.trim()).join(' ');
  };
  const refuse = (start, end, why) => unparsed.push({ line: lineOf(start), text: textOf(start, end), why });

  let lexed;
  try {
    lexed = lexShell(hookText);
  } catch (error) {
    if (!(error instanceof ShellReadError)) throw error;
    refuse(error.at, error.at + 1, `the scan could not read the hook to its end (${error.message})`);
    return { calls, unparsed };
  }
  const { tokens, comments, heredocs } = lexed;
  let definitions = 0;
  for (let index = 0; index < tokens.length; index += 1) {
    const token = tokens[index];
    if (token.kind !== 'word' || !holdsStem(token.loose)) continue;
    if (!(token.command && token.literal && token.value === READING)) {
      if (!EXIT_LIST.test(token.raw) || EXIT_LIST.exec(token.raw)[1] !== EXIT_LIST.exec(token.raw)[2]) {
        refuse(token.start, token.end, 'not a command word that names the function and nothing else');
      }
      continue;
    }
    const next = tokens[index + 1];
    if (next?.kind === 'op' && next.op === '(' && tokens[index + 2]?.op === ')') {
      definitions += 1;
      if (definitions > 1) refuse(token.start, token.end, 'a second definition of the function');
      continue;
    }
    const args = [];
    let end = token.end;
    for (let at = index + 1; at < tokens.length; at += 1) {
      const arg = tokens[at];
      if (arg.kind === 'op' && !REDIRECTS.has(arg.op)) break;
      end = arg.end;
      if (arg.kind === 'word' && !arg.redirect && !arg.fd) args.push(arg);
    }
    if (args.length === 0) continue;
    const [, leg, outcome] = args;
    if (leg && outcome && leg.literal && LEG_NAME.test(leg.value)) {
      calls.push({ name: leg.value, outcome: outcome.literal ? outcome.value : outcome.raw, line: lineOf(token.start) });
    } else if (!(leg?.raw === '"$reading_name"' && outcome?.literal && outcome.value === 'skipped')) {
      refuse(token.start, end, 'its leg is not a literal name, or it has no outcome');
    }
  }
  for (const comment of comments) {
    if (!comment.fullLine && holdsStem(comment.text)) refuse(comment.start, comment.start + comment.text.length, 'named in a trailing comment');
  }
  for (const doc of heredocs) {
    if (holdsStem(doc.text)) refuse(doc.start, doc.start + doc.text.length, 'named in a here-document');
  }
  unparsed.sort((a, b) => a.line - b.line);
  return { calls, unparsed };
}

// Each `gate_step_reading <status> <leg> <outcome> …` call whose leg is a literal name, with its
// 1-based line.
export function readingCalls(hookText) {
  return scanReadingCalls(hookText).calls;
}

export function habitIds(habitsYaml) {
  return new Set([...habitsYaml.matchAll(/^\s*- id:\s*(\S+)\s*$/gm)].map(match => match[1]));
}

// The guard stands within GUARD_WINDOW_LINES before the leg's first call that is not a fill of
// `skipped`, so a guard deleted, or moved away from its leg, no longer covers it.
function guardHolds(lines, guard, callLine) {
  for (let line = callLine - 1; line >= Math.max(1, callLine - GUARD_WINDOW_LINES); line -= 1) {
    if (lines[line - 1].includes(guard)) return true;
  }
  return false;
}

export function checkAlwaysRunLegs({ hookText, registry, habits }) {
  const findings = [];
  const table = readingLegs(hookText);
  if (!table) return { findings: ['the hook has no GATE_READING_LEGS table'], legs: [] };
  const rows = registry?.legs && typeof registry.legs === 'object' ? registry.legs : {};
  const { calls, unparsed } = scanReadingCalls(hookText);
  for (const bad of unparsed) {
    findings.push(`unparsed gate_step_reading invocation at line ${bad.line}: ${bad.text} (${bad.why})`);
  }
  const lines = hookText.split('\n');
  const tabled = new Map(table.map(leg => [leg.name, leg]));

  for (const call of calls) {
    if (!tabled.has(call.name)) {
      findings.push(`${call.name} (line ${call.line}): a leg the hook reads that GATE_READING_LEGS does not name has neither a key nor a reason`);
      tabled.set(call.name, { name: call.name, policy: 'none', reads: '' });
    }
  }

  const legs = [];
  for (const leg of tabled.values()) {
    const keyed = leg.policy !== '' && leg.policy !== 'none';
    const row = rows[leg.name];
    const first = calls.find(call => call.name === leg.name && call.outcome !== 'skipped')
      || calls.find(call => call.name === leg.name);
    if (keyed) {
      if (row) findings.push(`${leg.name}: has a key (policy ${leg.policy}); retire its row`);
      legs.push({ name: leg.name, class: 'keyed' });
      continue;
    }
    if (!row) {
      findings.push(`${leg.name}: neither a key nor a reason — add a row to always-run-legs.json`);
      continue;
    }
    if (!CLASSES.has(row.class)) {
      findings.push(`${leg.name}: class ${JSON.stringify(row.class)} is not path, selection or always`);
      continue;
    }
    if (row.class === 'always') {
      for (const field of ALWAYS_FIELDS) {
        const value = row[field];
        if (typeof value !== 'string' || value.trim() === '' || value !== value.trim() || /[\r\n]/.test(value)) {
          findings.push(`${leg.name}: runs with no change test in front of it and has no one-line ${field}`);
        }
      }
      if (typeof row.owner === 'string' && row.owner.trim()) {
        const id = /^habit:([a-z0-9-]+)$/.exec(row.owner)?.[1];
        if (!id) findings.push(`${leg.name}: owner ${row.owner} is not habit:<id>`);
        else if (habits && !habits.has(id)) findings.push(`${leg.name}: owner ${row.owner} names no habit in the register`);
      }
      if ('guard' in row) findings.push(`${leg.name}: an always row carries no guard; class it path or selection`);
    } else {
      if (typeof row.guard !== 'string' || row.guard === '') {
        findings.push(`${leg.name}: a ${row.class} row names the guard that stands in front of it`);
      } else if (!first) {
        findings.push(`${leg.name}: the hook writes no reading for it, so its guard cannot be placed`);
      } else if (!guardHolds(lines, row.guard, first.line)) {
        findings.push(`${leg.name}: its ${row.class} guard is not within ${GUARD_WINDOW_LINES} lines before line ${first.line}; it runs with no change test, so give it a reason, an owner and a retire-when`);
      }
      for (const field of ALWAYS_FIELDS) {
        if (field in row) findings.push(`${leg.name}: a ${row.class} row carries no ${field}`);
      }
    }
    legs.push({ name: leg.name, class: row.class, line: first?.line ?? null, ...row });
  }

  for (const name of Object.keys(rows)) {
    if (!tabled.has(name)) findings.push(`${name}: a row that names no leg of the hook; retire it`);
  }
  return { findings, legs };
}

export function loadRepository(root) {
  const registry = JSON.parse(readFileSync(resolve(root, 'genesis/orchestrator/always-run-legs.json'), 'utf8'));
  return {
    registry,
    hookText: readFileSync(resolve(root, registry.hook || '.husky/pre-push.bash'), 'utf8'),
    habits: habitIds(readFileSync(resolve(root, 'genesis/manifests/habits.yaml'), 'utf8')),
  };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const root = resolve(fileURLToPath(new URL('../..', import.meta.url)));
  const { findings, legs } = checkAlwaysRunLegs(loadRepository(root));
  for (const leg of legs.filter(entry => entry.class === 'always')) {
    console.log(`${leg.name}\t${leg.owner}\t${leg.reason}\tretire: ${leg.retire_when}`);
  }
  const counts = ['always', 'path', 'selection', 'keyed']
    .map(kind => `${legs.filter(entry => entry.class === kind).length} ${kind}`).join(', ');
  console.error(`[always-run-legs] ${legs.length} legs: ${counts}; ${findings.length} findings`);
  for (const finding of findings) console.error(`[always-run-legs] ${finding}`);
  process.exitCode = findings.length ? 1 : 0;
}
